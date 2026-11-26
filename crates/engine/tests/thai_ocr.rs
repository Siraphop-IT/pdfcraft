//! Recognize Text reads Thai through Tesseract: a page of Thai typed in Tahoma, scanned at
//! 300 dpi, comes back as searchable Thai with SARA AM as the one character. Skipped where
//! Tahoma or a Tesseract with Thai data is missing (BMU PDF's Windows packages ship Tesseract;
//! a source build finds one through PDFCRAFT_TESSERACT and PDFCRAFT_TESSDATA, or on the PATH).

use pdfcraft_engine::ocr::OcrSettings;
use pdfcraft_engine::{AddedText, Edit, Session, TextFont};

fn tahoma() -> Option<Vec<u8>> {
    ["/System/Library/Fonts/Supplemental/Tahoma.ttf", "C:\\Windows\\Fonts\\tahoma.ttf"].iter().find_map(|p| std::fs::read(p).ok())
}

#[test]
fn a_thai_scan_becomes_searchable_thai() {
    if !pdfcraft_engine::ocr::reads_with_tesseract("th") {
        eprintln!("skipping: no Tesseract with Thai data here");
        return;
    }
    let Some(bytes) = tahoma() else {
        eprintln!("skipping: Tahoma is not installed here");
        return;
    };
    assert!(pdfcraft_engine::ocr::languages().iter().any(|(code, _)| code == "th"), "Thai is offered");
    assert!(pdfcraft_engine::ocr::available_for("th"));

    // The page to scan: two lines of Thai, with SARA AM and tone marks.
    let mut s = Session::new();
    let blank = s.create_blank(595.0, 300.0, 1).unwrap();
    let id = s.open("typed.pdf", None, blank, None).unwrap();
    let font = TextFont::new(bytes).expect("Tahoma can be embedded");
    for (i, line) in ["ใบแจ้งหนี้ ประจำเดือนตุลาคม", "จำนวนเงิน 1,234.50 บาท"].iter().enumerate()
    {
        let top = 60.0 + 60.0 * i as f64;
        let text =
            AddedText { rect: [40.0, top, 560.0, top + 40.0], text: (*line).into(), size: 20.0, font: Some(font.clone()), ..Default::default() };
        s.apply(id, Edit::AddText { page: 0, text }).unwrap();
    }
    let png = pdfcraft_engine::export::Exporter::new(s.get(id).unwrap()).png(0, 300.0).unwrap();
    let scan = s.create_from_images(&[("scan.png".into(), png)]).unwrap();
    let mut reader = Session::new();
    let id = reader.open("scan.pdf", None, scan, None).unwrap();
    assert!(reader.get(id).unwrap().text_blocks(0).is_empty(), "the scan has no text of its own");

    let found = reader.recognize_text(id, &[], OcrSettings { language: "th".into(), ..Default::default() }).unwrap();
    let text = found.iter().map(|p| p.text()).collect::<Vec<_>>().join(" ");
    for word in ["ประจำเดือนตุลาคม", "จำนวนเงิน", "1,234.50", "บาท"] {
        assert!(text.contains(word), "{word:?} in {text:?}");
    }
    assert!(!text.contains('\u{0E4D}'), "SARA AM is one character: {text:?}");
    // The words are the page's text now: search and copy find them.
    let page: Vec<String> = reader.get(id).unwrap().text_blocks(0).into_iter().map(|b| b.text).collect();
    assert!(page.join(" ").contains("ประจำเดือน"), "{page:?}");
}

#[test]
fn thai_without_tesseract_says_to_reinstall() {
    if pdfcraft_engine::ocr::reads_with_tesseract("th") || pdfcraft_engine::ocr::available_for("th") {
        eprintln!("skipping: Thai can be read here");
        return;
    }
    let Err(e) = pdfcraft_engine::ocr::Ocr::for_language("th") else { panic!("Thai loaded without Tesseract") };
    assert!(matches!(e, pdfcraft_engine::ocr::OcrError::TesseractMissing(_)), "{e}");
}
