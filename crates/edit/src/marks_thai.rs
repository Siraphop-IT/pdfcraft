//! BMU PDF: Thai in page marks (headers, footers, text watermarks). Lines the standard fonts can't
//! draw are shaped in the face comments use ([`thai_face`]), embedded once for every page the mark
//! goes on; the other lines keep the mark's own face.

use pdfcraft_fonts::thai_face::{self, FaceGlyphs, ThaiFace, is_thai};

use super::place::{page_fonts, page_list};
use super::{Dict, Document, EditError, Object, n};

/// The start of the page resource names these fonts get. Not `PCFull`: that would send every
/// paragraph edit on the page down the path for fonts a person chose.
const NAME: &str = "PCThai";

/// The face for the lines of a mark that the standard fonts can't draw: `Ok(None)` when they draw
/// all of them, and the character to refuse when nothing here can draw a line. `tokens` asks for
/// the digits and letters page numbers, dates and Bates numbers expand to as well.
pub(crate) fn face_for<'a>(lines: impl Iterator<Item = &'a str>, tokens: bool) -> Result<Option<ThaiFace>, char> {
    let mut text = lines.filter(|l| pdfcraft_fonts::first_non_win_ansi(l).is_some()).collect::<Vec<_>>().join("\n");
    let Some(first) = pdfcraft_fonts::first_undrawable(&text).or(text.contains('\r').then_some('\r')) else { return Ok(None) };
    // A lone carriage return is drawn by nothing: it isn't a line break here.
    let refused = text.chars().find(|c| *c != '\n' && !is_thai(*c) && pdfcraft_fonts::first_non_win_ansi(c.encode_utf8(&mut [0; 4])).is_some());
    if text.contains('\r') {
        return Err(refused.unwrap_or('\r'));
    }
    if tokens {
        text.extend('0'..='9');
        text.extend('A'..='Z');
        text.extend('a'..='z');
        text.push_str(" ,./-");
    }
    thai_face::for_text(&text).map(Some).ok_or(refused.unwrap_or(first))
}

/// The face a mark's Thai lines are drawn in, with the font embedded for their glyphs.
pub(crate) struct MarkFace {
    face: ThaiFace,
    glyphs: FaceGlyphs,
    font: Object,
}

impl MarkFace {
    /// Embed `face` with the glyphs of those `lines` it draws. A font program an earlier mark on
    /// `page` embedded is used again.
    pub(crate) fn new<'a>(
        doc: &mut Document,
        page: &pdfcraft_model::Page,
        face: ThaiFace,
        lines: impl Iterator<Item = &'a str>,
    ) -> Result<Self, EditError> {
        let mut glyphs = FaceGlyphs::default();
        for line in lines.filter(|l| draws(l)) {
            glyphs.add(&face.shape(line).ok_or_else(unshaped)?);
        }
        let mut fonts = Dict::new();
        for (i, (_, font)) in page_fonts(doc, page).iter().filter(|(k, _)| k.starts_with(NAME.as_bytes())).enumerate() {
            fonts.set(format!("PCFull{i}").into_bytes(), font.clone());
        }
        let name = glyphs.embed(doc, &mut fonts, face).map_err(EditError::Invalid)?;
        let font = fonts.get(name.as_bytes()).cloned().ok_or_else(unshaped)?;
        Ok(Self { face, glyphs, font })
    }

    /// The name of the font in page `index`'s own resources, adding it when it isn't there.
    pub(crate) fn resource(&self, doc: &mut Document, index: usize) -> Result<String, EditError> {
        let pages = page_list(doc);
        let page = pages.get(index).ok_or(EditError::NoSuchPage(index))?;
        let mut fonts = page_fonts(doc, page);
        let name = (0..=fonts.len())
            .map(|k| format!("{NAME}{k}"))
            .find(|name| fonts.get(name.as_bytes()).is_none_or(|f| *f == self.font))
            .ok_or_else(unshaped)?;
        if !fonts.contains(name.as_bytes()) {
            fonts.set(name.clone().into_bytes(), self.font.clone());
            let mut res = page.dict.get(b"Resources").map(|r| doc.resolve(r)).and_then(|r| r.as_dict().cloned()).unwrap_or_default();
            res.set(b"Font".to_vec(), Object::Dict(fonts));
            doc.update_dict(page.obj, |d| d.set(b"Resources".to_vec(), Object::Dict(res)))?;
        }
        Ok(name)
    }

    /// Show `line` from (`x`, `y`) at `size` in the font `resource` names, then select `back` again.
    pub(crate) fn show(&mut self, out: &mut Vec<u8>, line: &str, at: [f64; 2], size: f64, resource: &str, back: &str) -> Result<(), EditError> {
        let run = self.face.shape(line).ok_or_else(unshaped)?;
        out.extend(format!("/{resource} {} Tf\n", n(size)).bytes());
        self.glyphs.show(out, &run, at[0], at[1], size);
        out.extend(format!("/{back} {} Tf\n", n(size)).bytes());
        Ok(())
    }
}

/// Whether a mark draws `line` in the Thai face rather than its own.
pub(crate) fn draws(line: &str) -> bool {
    pdfcraft_fonts::first_non_win_ansi(line).is_some()
}

/// The width of `line`: in the Thai face when that draws it, else by `standard`.
pub(crate) fn width(face: Option<ThaiFace>, line: &str, size: f64, standard: impl Fn(&str, f64) -> f64) -> f64 {
    match face {
        Some(face) if draws(line) => face.width(line, size),
        _ => standard(line, size),
    }
}

fn unshaped() -> EditError {
    EditError::Invalid("the installed Thai font can't lay out this text".into())
}
