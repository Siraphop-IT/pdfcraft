//! PdfCraft patch (75): TrueType outlines fitted to the pixel grid at the size they are drawn
//! (storytold/pdfcraft#730, the approach of storytold/pdfcraft#7491 on skrifa 0.47).
//!
//! An outline is otherwise read once at 1000 units per em and filled at whatever size the page
//! shows it, so baselines, x-heights and horizontal stems land between device pixels: at 100 %
//! on a 1× display small text comes out soft and grey, where viewers that hint (Chrome's,
//! Acrobat) draw it crisp. Here a `glyf` outline is read hinted for the size it is drawn, with
//! the light target, which moves points only vertically and keeps the advances, so where a
//! glyph sits along the line stays as the PDF says. The automatic hinter fits it, because the
//! instructions of an embedded subset are often broken; a font that needs its instructions to
//! draw correct contours (`require_interpreter`) still runs them.
//!
//! The hinted outline is scaled back to 1000 units per em, so it is drawn with the transform the
//! unhinted one would have been drawn with; the renderer decides when that transform allows it.
//! [`plausible`] keeps the unhinted outline when the two disagree by more than hinting moves.

use crate::font::UNITS_PER_EM;
use crate::font::outline::OutlinePath;
use kurbo::{BezPath, Shape};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{
    DrawSettings, Engine, HintingInstance, HintingOptions, SmoothMode, Target,
};
use skrifa::{GlyphId, OutlineGlyphCollection};
use std::sync::{Mutex, PoisonError};

/// The smallest size, in device pixels per em, that is hinted. Below it a glyph is a few pixels
/// tall and fitting it to the grid would close its counters.
pub const MIN_HINTED_PPEM: f32 = 4.0;

/// The largest size, in device pixels per em, that is hinted. Above it the softness of an
/// unhinted edge is a small part of a stem, and every zoom level would set up hinting for its
/// own sizes for nothing.
pub const MAX_HINTED_PPEM: f32 = 64.0;

/// Sizes hinted per font that are kept set up. A page uses a few sizes of each font (body text,
/// headings, notes, sub- and superscripts, a table's), drawn in whatever order its content has,
/// and setting up a size runs the hinter's analysis of the font again, so a page's sizes should
/// all fit.
const KEPT_SIZES: usize = 12;

/// Hinting instances of one font, for the sizes drawn last, most recent first, by the size's
/// bits. `None` for a size that could not be set up, so it is not tried again.
#[derive(Default)]
pub(crate) struct Hinter {
    instances: Mutex<Vec<(u32, Option<HintingInstance>)>>,
}

impl std::fmt::Debug for Hinter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hinter").finish_non_exhaustive()
    }
}

impl Hinter {
    /// The outline of `glyph` in `outlines` fitted to the grid at `ppem` device pixels per em,
    /// in units of 1/1000 em like the unhinted outline. `None` when the size isn't hinted, or
    /// the glyph can't be read or hinted; the unhinted outline is drawn then.
    pub(crate) fn outline(
        &self,
        outlines: &OutlineGlyphCollection<'_>,
        glyph: GlyphId,
        ppem: f32,
    ) -> Option<BezPath> {
        if !(MIN_HINTED_PPEM..=MAX_HINTED_PPEM).contains(&ppem) {
            return None;
        }
        let outline = outlines.get(glyph)?;
        let mut instances = self
            .instances
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let key = ppem.to_bits();
        match instances.iter().position(|(size, _)| *size == key) {
            Some(0) => {}
            Some(at) => {
                let kept = instances.remove(at);
                instances.insert(0, kept);
            }
            None => {
                let engine = if outlines.require_interpreter() {
                    Engine::Interpreter
                } else {
                    Engine::Auto(None)
                };
                let options = HintingOptions {
                    engine,
                    target: Target::Smooth {
                        mode: SmoothMode::Light,
                        symmetric_rendering: true,
                        preserve_linear_metrics: true,
                    },
                };
                let instance =
                    HintingInstance::new(outlines, Size::new(ppem), LocationRef::default(), options)
                        .ok();
                instances.insert(0, (key, instance));
                instances.truncate(KEPT_SIZES);
            }
        }
        let instance = instances.first()?.1.as_ref()?;
        let mut path = OutlinePath::new();
        outline
            .draw(DrawSettings::hinted(instance, false), &mut path)
            .ok()?;
        let scale = f64::from(UNITS_PER_EM / ppem);
        let mut path = path.take();
        path.apply_affine(kurbo::Affine::scale(scale));
        Some(path)
    }
}

/// Whether `hinted` can stand in for `unhinted` at `ppem`: both have ink or neither has, and
/// each edge of the hinted outline's bounds lies within two device pixels of the unhinted one's.
///
/// The hinters move an edge by a pixel at most. A larger difference means the hints went wrong,
/// and then the unhinted outline is drawn: a glyph slightly soft is better than a wrong one.
pub(crate) fn plausible(hinted: &BezPath, unhinted: &BezPath, ppem: f32) -> bool {
    let inked = |path: &BezPath| path.elements().len() > 1;
    match (inked(hinted), inked(unhinted)) {
        (false, false) => return true,
        (true, true) => {}
        _ => return false,
    }
    let (h, u) = (hinted.bounding_box(), unhinted.bounding_box());
    let reach = 2.0 * f64::from(UNITS_PER_EM / ppem);
    [h.x0 - u.x0, h.y0 - u.y0, h.x1 - u.x1, h.y1 - u.y1]
        .iter()
        .all(|d| d.is_finite() && d.abs() <= reach)
}
