//! BMU PDF: Fill & Sign text written in a chosen font keeps it through moves, resizes, retyping and a
//! reopened file, and reads back as typed.

use pdfcraft_engine::{DocId, Edit, NewAnnotation, Session, Shape, Style, SystemFace};

fn inter() -> SystemFace {
    SystemFace::new(include_bytes!("../../../assets/fonts/Inter-Regular.ttf").to_vec()).unwrap()
}

fn typed(text: &str, font: Option<SystemFace>) -> (Session, DocId) {
    let mut s = Session::new();
    let bytes = s.create_blank(400.0, 300.0, 1).unwrap();
    let id = s.open("blank.pdf", None, bytes, None).unwrap();
    let shape = Shape::Typewriter { rect: [40.0, 200.0, 160.0, 218.0], font_size: 12.0 };
    let style = Style { font, ..Style::default_for(&shape) };
    s.apply(id, Edit::AddAnnotation(NewAnnotation { page: 0, shape, style, contents: text.into(), author: "BMU".into() })).unwrap();
    (s, id)
}

/// The font the first annotation's appearance shows its text in.
fn drawn_in(s: &Session, id: DocId) -> String {
    let doc = pdfcraft_cos::Document::open(s.save_bytes(id).unwrap()).unwrap();
    let page = pdfcraft_model::pages(&doc).remove(0);
    let annots = doc.resolve(page.dict.get(b"Annots").unwrap());
    let d = doc.dict(&annots.as_array().unwrap()[0]).unwrap();
    let ap = doc.dict(d.get(b"AP").unwrap()).unwrap();
    let stream = doc.resolve(ap.get(b"N").unwrap());
    let pdfcraft_cos::Object::Stream(n) = stream.as_ref() else { panic!("no appearance") };
    let res = doc.dict(n.dict.get(b"Resources").unwrap()).unwrap();
    let fonts = doc.dict(res.get(b"Font").unwrap()).unwrap();
    let font = fonts.get(b"PCFull0").or_else(|| fonts.get(b"Helv")).unwrap();
    String::from_utf8_lossy(doc.dict(font).unwrap().name(b"BaseFont").unwrap()).into_owned()
}

fn viewer_text(s: &Session, id: DocId) -> String {
    let request = pdfcraft_render::RenderRequest { page: 0, kind: pdfcraft_render::RequestKind::Text, scale: 1.0, ..Default::default() };
    let shot = pdfcraft_render::PageRenderer::new(s.get(id).unwrap().bytes.clone(), Default::default()).render(request);
    shot.text.map(|t| t.plain_text().trim().to_string()).unwrap_or_default()
}

#[test]
fn typed_text_keeps_its_font_through_edits_and_a_reopened_file() {
    let (s, id) = typed("Ada Lovelace", Some(inter()));
    assert_eq!(drawn_in(&s, id), "Inter");
    let mut again = Session::new();
    let id = again.open("again.pdf", None, s.save_bytes(id).unwrap(), None).unwrap();
    for edit in [
        Edit::MoveAnnotation { page: 0, index: 0, dx: 10.0, dy: -10.0 },
        Edit::FontSizeAnnotation { page: 0, index: 0, size: 20.0 },
        Edit::SetAnnotationContents { page: 0, index: 0, text: "Grace Hopper".into() },
    ] {
        again.apply(id, edit.clone()).unwrap();
        assert_eq!(drawn_in(&again, id), "Inter", "{edit:?}");
    }
    again.apply(id, Edit::FlattenFillSign).unwrap();
    assert!(viewer_text(&again, id).contains("Grace"), "{}", viewer_text(&again, id));
}

#[test]
fn the_font_of_placed_text_can_be_changed_and_undone() {
    let (mut s, id) = typed("Ada Lovelace and Grace Hopper", None);
    assert_eq!(drawn_in(&s, id), "Helvetica");
    s.apply(id, Edit::FontAnnotation { page: 0, index: 0, font: Some(inter()) }).unwrap();
    assert_eq!(drawn_in(&s, id), "Inter");
    let rect = s.get(id).unwrap().info.annotations[0].rect;
    assert!(rect[2] - rect[0] > 121.0, "the box fits the text on one line: {rect:?}");
    assert!((rect[0] - 40.0).abs() < 0.1 && (rect[3] - 218.0).abs() < 0.1, "its top-left corner stays: {rect:?}");
    s.undo(id).unwrap();
    assert_eq!(drawn_in(&s, id), "Helvetica");
    s.redo(id).unwrap();
    s.apply(id, Edit::FontAnnotation { page: 0, index: 0, font: None }).unwrap();
    assert_eq!(drawn_in(&s, id), "Helvetica");
}

/// A chosen font without Thai doesn't turn Thai into `?`: an installed face draws it, and a word
/// with sara am reads back (and is found) as one word.
#[test]
fn thai_in_a_font_without_it_is_drawn_and_found() {
    const THAI: &str = "สำนักงาน";
    if pdfcraft_fonts::system_face::for_text(THAI).is_none() {
        eprintln!("skipping: no installed Thai face here");
        return;
    }
    let (mut s, id) = typed(THAI, Some(inter()));
    assert!(!["Inter", "Helvetica"].contains(&drawn_in(&s, id).as_str()));
    s.apply(id, Edit::FlattenFillSign).unwrap();
    assert_eq!(viewer_text(&s, id), THAI);
}

/// The box of new text is measured in the face that draws it, not in a chosen one without Thai
/// (which cut the text off).
#[test]
fn a_box_is_measured_in_the_face_that_draws_its_text() {
    const THAI: &str = "สำนักงาน ก้าวหน้า";
    if pdfcraft_fonts::system_face::for_text(THAI).is_none() {
        eprintln!("skipping: no installed Thai face here");
        return;
    }
    let inter = inter();
    let size = |font| pdfcraft_engine::annot_text::text_box_size(THAI, 18.0, 2.0, font);
    assert_eq!(size(Some(&inter)), size(None));
    assert!(size(None)[0] > 100.0, "{:?}", size(None));
}
