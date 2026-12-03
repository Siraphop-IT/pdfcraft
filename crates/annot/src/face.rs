//! BMU PDF: the installed font a person chose for a text box or Fill & Sign text. The whole program
//! is embedded and named by the annotation (`/PCFont`), so the text keeps its font when it is moved,
//! resized, retyped or opened on a machine without it.

use std::borrow::Cow;

use pdfcraft_fonts::system_face::SystemFace;

use super::create::{finite, num_array};
use super::draw::{installed_face, redraw_or_restore};
use super::lookup::{annot_dict, annot_ref};
use super::modify::{border_width_of, rich_text, touch, unlocked};
use super::types::Meta;
use super::{AnnotError, Dict, Document, Object, PdfString, appearance};

/// The embedded program of the chosen font, and its family name (for `/RC` and `/DS`).
const PROGRAM: &[u8] = b"PCFont";
pub(crate) const FAMILY: &[u8] = b"PCFontFamily";
/// Programs past this aren't read back (what can be embedded is no bigger).
const MAX_PROGRAM: usize = 16 << 20;

/// Name `face` (or none) as the font of `d`'s text, its program embedded in `doc`.
pub(crate) fn choose(doc: &mut Document, d: &mut Dict, face: Option<&SystemFace>) -> Result<(), AnnotError> {
    match face {
        Some(face) => {
            let program = pdfcraft_fonts::embedding::embed_program(doc, &face.bytes).map_err(AnnotError::Invalid)?;
            d.set(PROGRAM.to_vec(), program);
            d.set(FAMILY.to_vec(), PdfString::text(&face.family));
        }
        None => {
            d.remove(PROGRAM);
            d.remove(FAMILY);
        }
    }
    Ok(())
}

fn chosen(doc: &Document, d: &Dict) -> Option<SystemFace> {
    let program = doc.resolve(d.get(PROGRAM)?);
    let Object::Stream(s) = program.as_ref() else { return None };
    SystemFace::new(s.decoded_within(MAX_PROGRAM).ok()?).ok()
}

/// The face `d`'s text is drawn in: the chosen one when it has every character, else an installed
/// one for text the standard fonts can't draw (Thai). `None`: the standard fonts draw it.
pub(crate) fn face_for(doc: &Document, d: &Dict) -> Option<Cow<'static, SystemFace>> {
    if d.name(b"Subtype") != Some(b"FreeText") {
        return None;
    }
    let text = d.get(b"Contents").and_then(Object::as_string).map(PdfString::to_text).unwrap_or_default();
    // An installed face lives as long as the program; the chosen one is read from the document.
    let chosen = chosen(doc, d).filter(|f| pdfcraft_fonts::embedding::covers(&f.bytes, &text));
    chosen.map(Cow::Owned).or_else(|| installed_face(d).map(Cow::Borrowed))
}

/// Write a text box's, typewriter text's or callout's text in `face`, or in the standard fonts
/// (`None`). Typewriter text keeps its displayed top-left corner, its box fitted to the new widths.
pub fn set_font(doc: &mut Document, page: usize, index: usize, face: Option<&SystemFace>, meta: &Meta) -> Result<(), AnnotError> {
    let (_, r) = annot_ref(doc, page, index)?;
    unlocked(doc, r)?;
    let before = annot_dict(doc, r);
    if before.name(b"Subtype") != Some(b"FreeText") {
        return Err(AnnotError::Invalid("only text boxes, typewriter text and callouts have a font".into()));
    }
    let mut d = before.clone();
    choose(doc, &mut d, face)?;
    rich_text(&mut d);
    touch(&mut d, meta);
    if d.name(b"IT") == Some(b"FreeTextTypeWriter")
        && let Some(rect) = fitted(doc, &d)
    {
        d.set(b"Rect".to_vec(), num_array(&rect));
        d.remove(b"RD");
    }
    doc.set(r, Object::Dict(d));
    redraw_or_restore(doc, r, before)
}

/// `/Rect` of typewriter text wide enough for each of its lines, up to the width a new one gets.
fn fitted(doc: &Document, d: &Dict) -> Option<[f64; 4]> {
    let v: Vec<f64> = d.get(b"Rect")?.as_array()?.iter().filter_map(Object::as_f64).collect();
    let [a, b, c, e] = <[f64; 4]>::try_from(v).ok().filter(|v| finite(v))?;
    let [x0, y0, x1, y1] = [a.min(c), b.min(e), a.max(c), b.max(e)];
    let turn = appearance::text_turn(d);
    let shown_width = if matches!(turn, 90 | 270) { y1 - y0 } else { x1 - x0 };
    let text = d.get(b"Contents").and_then(Object::as_string).map(PdfString::to_text)?;
    let (_, size) = appearance::parse_da(d);
    let pad = 2.0 + border_width_of(d);
    let face = face_for(doc, d);
    let [w, h] = appearance::text_box_size(&text, size, pad, face.as_deref());
    // A box someone made wider keeps its width.
    let w = w.max(shown_width);
    Some(match turn {
        90 => [x0, y0, x0 + h, y0 + w],
        180 => [x1 - w, y0, x1, y0 + h],
        270 => [x1 - h, y1 - w, x1, y1],
        _ => [x0, y1 - h, x0 + w, y1],
    })
}
