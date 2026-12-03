//! BMU PDF: the face Thai is drawn in where the standard fonts would write `?`: page marks
//! (headers, footers, watermarks) and form fields. The same installed face comments and Fill &
//! Sign text use ([`crate::system_face`]), else the Thai face built in from craft-fonts.

use std::collections::HashMap;

use pdfcraft_cos::{Dict, Document};
use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, GlyphId, MetadataProvider};

use crate::source_shaping::{ShapedRun, shape_lenient};

/// Whether `c` is a Thai character.
pub fn is_thai(c: char) -> bool {
    matches!(c, '\u{0E01}'..='\u{0E3A}' | '\u{0E3F}'..='\u{0E5B}')
}

/// A complete face that draws Thai.
#[derive(Clone, Copy)]
pub struct ThaiFace {
    bytes: &'static [u8],
    family: &'static str,
}

impl std::fmt::Debug for ThaiFace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("ThaiFace").field(&self.family).finish()
    }
}

impl PartialEq for ThaiFace {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.bytes, other.bytes)
    }
}

/// The face for `text`, when it has Thai and the standard fonts can't draw it: one with a glyph for
/// every character of it. `None` for text without Thai, and where no face here has all of it.
pub fn for_text(text: &str) -> Option<ThaiFace> {
    if !text.chars().any(is_thai) || text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
        return None;
    }
    let text = text.replace('\t', " ");
    crate::system_face::for_text(&text).map(|f| ThaiFace { bytes: f.bytes.as_slice(), family: &f.family }).or_else(|| {
        let face = crate::document_thai_font().filter(|f| crate::embedding::covers(f.bytes, &text))?;
        Some(ThaiFace { bytes: face.bytes, family: face.family })
    })
}

impl ThaiFace {
    /// One line shaped in this face (a tab or a line break left in it is a space).
    pub fn shape(&self, line: &str) -> Option<ShapedRun> {
        shape_lenient(self.bytes, &line.replace(['\t', '\n', '\r'], " ")).ok()
    }

    /// The width of `s` at `size`: its characters' own advances. Thai marks have none, and
    /// positioning them moves no other letter, so this is the shaped width without shaping.
    pub fn width(&self, s: &str, size: f64) -> f64 {
        let Ok(font) = FontRef::new(self.bytes) else { return 0.0 };
        let metrics = font.glyph_metrics(Size::unscaled(), LocationRef::default());
        let em = f64::from(font.metrics(Size::unscaled(), LocationRef::default()).units_per_em.max(1));
        let charmap = font.charmap();
        let advance = |c: char| {
            let c = if matches!(c, '\t' | '\n' | '\r') { ' ' } else { c };
            charmap.map(c).and_then(|g| metrics.advance_width(g)).map_or(0.0, f64::from)
        };
        s.chars().map(advance).sum::<f64>() / em * size
    }

    /// How far the ink of `line` reaches below (negative) and above its baseline, in ems: stacked
    /// Thai vowels and tone marks rise above a Latin capital, and some letters have descenders.
    pub fn reach(&self, line: &str) -> Option<[f64; 2]> {
        let run = self.shape(line)?;
        let font = FontRef::new(self.bytes).ok()?;
        let metrics = font.glyph_metrics(Size::unscaled(), LocationRef::default());
        let em = f64::from(font.metrics(Size::unscaled(), LocationRef::default()).units_per_em.max(1));
        run.glyphs
            .iter()
            .filter_map(|g| metrics.bounds(g.id).map(|b| [g.position[1] + f64::from(b.y_min) / em, g.position[1] + f64::from(b.y_max) / em]))
            .reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
    }
}

/// The text each glyph of `run` stands for. Shaping draws sara am as two glyphs of its letter's
/// cluster, whose text is all on the letter: the second one, which has the vowel's width, takes the
/// vowel, or readers see a word gap after it ("สำ นักงาน").
pub fn texts(run: &ShapedRun) -> Vec<String> {
    const SARA_AM: char = 'ำ';
    let mut texts: Vec<String> = run.glyphs.iter().map(|g| g.text.clone()).collect();
    let mut head = 0;
    for i in 0..texts.len() {
        if texts.get(i).is_some_and(|t| !t.is_empty()) {
            head = i;
        }
        let ends = texts.get(i + 1).is_none_or(|next| !next.is_empty());
        if !ends || i == head {
            continue;
        }
        let letter = texts.get(head).and_then(|t| t.strip_suffix(SARA_AM)).filter(|l| !l.is_empty()).map(str::to_owned);
        let Some(letter) = letter else { continue };
        if let Some(t) = texts.get_mut(head) {
            *t = letter;
        }
        if let Some(t) = texts.get_mut(i) {
            t.push(SARA_AM);
        }
    }
    texts
}

/// The glyphs lines drawn in one [`ThaiFace`] use, numbered for one embedded font they share.
#[derive(Clone, Debug, Default)]
pub struct FaceGlyphs {
    mappings: Vec<(String, GlyphId)>,
    codes: HashMap<(String, GlyphId), usize>,
}

impl FaceGlyphs {
    /// The code of a glyph that stands for `text` (`embed_mapping` numbers them 1, 2, … in order).
    fn code(&mut self, text: &str, id: GlyphId) -> usize {
        let mappings = &mut self.mappings;
        *self.codes.entry((text.to_owned(), id)).or_insert_with(|| {
            mappings.push((text.to_owned(), id));
            mappings.len()
        })
    }

    /// No glyph has been shown.
    pub fn is_empty(&self) -> bool {
        self.mappings.is_empty()
    }

    /// Number the glyphs of `run`, for an embedding made before it is shown.
    pub fn add(&mut self, run: &ShapedRun) {
        for (g, text) in run.glyphs.iter().zip(texts(run)) {
            self.code(&text, g.id);
        }
    }

    /// The text operators that show `run` from (`x`, `y`) at `size`, the font already selected.
    pub fn show(&mut self, out: &mut Vec<u8>, run: &ShapedRun, x: f64, y: f64, size: f64) {
        for (g, text) in run.glyphs.iter().zip(texts(run)) {
            let code = self.code(&text, g.id);
            let (gx, gy) = (x + g.position[0] * size, y + g.position[1] * size);
            out.extend(format!("1 0 0 1 {gx:.3} {gy:.3} Tm <{code:04X}> Tj\n").bytes());
        }
    }

    /// Embed `face` with these glyphs: the name of its resource in `fonts`.
    pub fn embed(&self, doc: &mut Document, fonts: &mut Dict, face: ThaiFace) -> Result<String, String> {
        crate::embedding::embed_mapping(doc, fonts, face.bytes, face.family, &self.mappings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text without Thai keeps the standard fonts' answer, whatever is installed here.
    #[test]
    fn only_thai_text_takes_the_thai_face() {
        for text in ["", "Invoice", "Ελληνικά", "机密", "ก\u{1}"] {
            assert!(for_text(text).is_none(), "{text:?}");
        }
    }

    /// The width measured without shaping is the shaped one, so a centred line is centred.
    #[test]
    fn the_unshaped_width_is_the_shaped_one() {
        for text in ["สำนักงานเขต บุญฤทธิ์ ปั้น 123", "น้ำ ฎู Draft"] {
            let Some(face) = for_text(text) else { continue };
            let (shaped, plain) = (face.shape(text).unwrap().advance, face.width(text, 1.0));
            assert!((shaped - plain).abs() < 0.02 * shaped, "{face:?} {text}: {shaped} {plain}");
        }
    }

    /// Stacked marks rise above a capital's height and descenders go below Helvetica's.
    #[test]
    fn the_reach_covers_stacked_marks() {
        let Some(face) = for_text("ปั้นฎู") else { return };
        let [lo, hi] = face.reach("ปั้นฎู").unwrap();
        assert!(hi > 0.75 && lo < -0.15, "{face:?}: {lo} {hi}");
    }
}
