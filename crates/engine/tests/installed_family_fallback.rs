//! BMU PDF: an amount typed into a subset that lacks its digits (a statement printed from Chrome
//! embeds only the digits it used, in Tahoma) is written in the same family installed on this
//! machine, not in Helvetica, which looks out of place beside the rest of the table. Synthetic
//! PDF; the installed-family cases skip where Tahoma is missing.

use pdfcraft_engine::{BlockStyle, Edit, Session};

/// A page with `text` in a Type 0 font named `base_font` with no font program: its codes map to
/// `text`'s characters only (by a ToUnicode CMap), as a subset holds only what it drew.
fn subset_page(base_font: &str, text: &str) -> Vec<u8> {
    let mut chars: Vec<char> = text.chars().collect();
    chars.sort_unstable();
    chars.dedup();
    let code = |c: char| chars.iter().position(|x| *x == c).map_or(0, |i| i + 1);
    let codes: String = text.chars().map(|c| format!("{:04X}", code(c))).collect();
    let content = format!("BT /F1 12 Tf 400 700 Td <{codes}> Tj ET");
    let bfchar: String = chars.iter().enumerate().map(|(i, c)| format!("<{:04X}> <{:04X}>\n", i + 1, u32::from(*c))).collect();
    let cmap = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /T def /CMapType 2 def 1 begincodespacerange <0000> <FFFF> endcodespacerange {} beginbfchar\n{bfchar}endbfchar endcmap CMapName currentdict /CMap defineresource pop end end",
        chars.len()
    );
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        format!("<< /Type /Font /Subtype /Type0 /BaseFont /{base_font} /Encoding /Identity-H /DescendantFonts [6 0 R] /ToUnicode 7 0 R >>"),
        format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{base_font} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /DW 556 >>"
        ),
        format!("<< /Length {} >>\nstream\n{cmap}\nendstream", cmap.len()),
    ];
    let mut pdf = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).into_bytes());
    }
    let xref = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
    for o in offsets {
        pdf.extend(format!("{o:010} 00000 n \n").into_bytes());
    }
    pdf.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).into_bytes());
    pdf
}

/// Apply `edit` to a page showing "100.00" in `base_font`, and read back the text and the font of
/// each line.
fn edited(base_font: &str, edit: Edit) -> Vec<(String, String)> {
    let mut s = Session::new();
    let id = s.open("amount.pdf", None, std::sync::Arc::new(subset_page(base_font, "100.00")), None).unwrap();
    let before = s.get(id).unwrap().text_lines(0);
    assert_eq!(before.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["100.00"], "the synthetic page reads as the amount");
    s.apply(id, edit).unwrap();
    s.get(id).unwrap().text_lines(0).into_iter().map(|l| (l.text, pdfcraft_edit::strip_subset_tag(&l.base_font).to_owned())).collect()
}

fn tahoma_installed() -> bool {
    let here = ["/System/Library/Fonts/Supplemental/Tahoma.ttf", "C:\\Windows\\Fonts\\tahoma.ttf"].iter().any(|p| std::path::Path::new(p).exists());
    if !here {
        eprintln!("skipping: Tahoma is not installed here");
    }
    here
}

const AMOUNT: &str = "1,234.50";

#[test]
fn an_amount_typed_into_one_line_takes_the_installed_family() {
    if !tahoma_installed() {
        return;
    }
    let lines = edited("ABCDEF+Tahoma", Edit::EditTextLine { page: 0, line: 0, text: AMOUNT.into() });
    assert_eq!(lines, [(AMOUNT.to_owned(), "Tahoma".to_owned())]);
}

#[test]
fn an_amount_typed_into_a_paragraph_takes_the_installed_family() {
    if !tahoma_installed() {
        return;
    }
    let lines = edited("ABCDEF+Tahoma", Edit::EditTextBlock { page: 0, block: 0, text: AMOUNT.into(), style: BlockStyle::default() });
    assert_eq!(lines, [(AMOUNT.to_owned(), "Tahoma".to_owned())]);
}

/// A bold total stays bold: the family's installed bold face is taken before its regular one (a
/// chosen face draws as it is; the edit has no bold of its own to add).
#[test]
fn a_bold_amount_takes_the_installed_bold_face() {
    if !tahoma_installed()
        || !["/System/Library/Fonts/Supplemental/Tahoma Bold.ttf", "C:\\Windows\\Fonts\\tahomabd.ttf"]
            .iter()
            .any(|p| std::path::Path::new(p).exists())
    {
        return;
    }
    let lines = edited("ABCDEF+Tahoma-Bold", Edit::EditTextLine { page: 0, line: 0, text: AMOUNT.into() });
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].0, AMOUNT);
    assert!(lines[0].1.starts_with("Tahoma") && lines[0].1.contains("Bold"), "{lines:?}");
}

/// A family that isn't installed keeps the standard font it took before.
#[test]
fn an_amount_in_a_family_not_installed_here_still_takes_helvetica() {
    let lines = edited("ABCDEF+NoSuchFace", Edit::EditTextLine { page: 0, line: 0, text: AMOUNT.into() });
    assert_eq!(lines, [(AMOUNT.to_owned(), "Helvetica".to_owned())]);
}

/// A font chosen for the paragraph is kept, even when the source family is installed.
#[test]
fn a_font_chosen_for_the_paragraph_is_kept() {
    let style = BlockStyle { family: Some((pdfcraft_edit::Family::Times, false, false)), ..BlockStyle::default() };
    let lines = edited("ABCDEF+Tahoma", Edit::EditTextBlock { page: 0, block: 0, text: AMOUNT.into(), style });
    assert_eq!(lines, [(AMOUNT.to_owned(), "Times-Roman".to_owned())]);
}
