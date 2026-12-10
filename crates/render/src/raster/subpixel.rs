//! Subpixel (LCD) text for rasters shown on screen ([`super::SUBPIXEL_TAG`]).
//!
//! An LCD pixel is three stripes, red, green and blue from left to right on almost every
//! monitor, so text can be placed three times more finely across than whole pixels allow. This
//! is how Windows (ClearType) and Chrome's PDF viewer draw text, which is why the same page
//! looks crisper there at 100 % on a 1× display than in a viewer that anti-aliases in grey.
//!
//! The page is rendered three times as wide (one sample per stripe) with a pixel of margin on
//! each side, and once more as a mask of where its text is (`RenderSettings::text_only`). Near
//! text each channel of a pixel is read from its own stripe through FreeType's default LCD
//! filter (weights 8, 77, 86, 77, 8 over five stripes, which keeps colour fringes faint);
//! elsewhere the three stripes are averaged, which is what an ordinary render computes, so
//! lines, rules and images keep their neutral grey edges. Text only changes how its pixels are
//! filtered, never what is drawn: text a picture covers stays covered.

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::page::Page;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{RenderCache, RenderSettings, render_into, render_size};

use super::MAX_PIXELS;
use crate::Pixels;

/// Stripe samples of margin on each side of the wide render: the filter reaches two stripes
/// beyond a pixel's own three, so the first and last pixels read rendered content.
const MARGIN: usize = 3;

/// FreeType's default LCD filter (`FT_LCD_FILTER_DEFAULT`), in 256ths, over five stripes.
const FILTER: [u32; 5] = [8, 77, 86, 77, 8];

/// `page` rendered with `rs` (which must give the width and height `w` × `h`) with subpixel
/// text, or `None` when it has no text there, or the wide render would pass the renderer's
/// pixel limit or can't be allocated: the caller then renders it as usual.
pub(super) fn render<'a>(
    page: &'a Page<'a>,
    cache: &RenderCache<'a>,
    settings: &InterpreterSettings,
    rs: &RenderSettings,
    (w, h): (u16, u16),
) -> Option<Pixels> {
    let wide = usize::from(w).checked_mul(3)?.checked_add(2 * MARGIN)?;
    let wide_u16 = u16::try_from(wide).ok()?;
    if (wide as u64).checked_mul(u64::from(h))? > MAX_PIXELS as u64 {
        return None;
    }
    // Three columns make a pixel, so line widths and stroke adjustment still count pixels.
    let full_rs = RenderSettings {
        x_scale: rs.x_scale * 3.0,
        width: Some(wide_u16),
        height: Some(h),
        x_offset: rs.x_offset * 3.0 - MARGIN as f32,
        columns_per_pixel: 3,
        ..*rs
    };
    if render_size(page, &full_rs) != (wide_u16, h) {
        return None;
    }
    let mask_rs = RenderSettings { bg_color: WHITE, color_replacement: None, text_only: true, ..full_rs };
    // The mask first: it draws text alone, so it is cheap, and a page without text (a scan, a
    // drawing) is then rendered as usual instead of three times as wide for nothing.
    let mut mask = Pixels::zeroed(wide, h.into())?;
    render_into(page, cache, settings, &mask_rs, mask.bytes_mut());
    if mask.as_chunks::<4>().0.iter().all(|sample| sample[1] == 255) {
        return None;
    }
    let mut full = Pixels::zeroed(wide, h.into())?;
    render_into(page, cache, settings, &full_rs, full.bytes_mut());
    let mut out = Pixels::zeroed(w.into(), h.into())?;
    filter(&full, &mask, w.into(), out.bytes_mut());
    Some(out)
}

/// Fold `full` and `mask`, rows of `3 × width + 2 × MARGIN` RGBA stripe samples, into `out`,
/// rows of `width` RGBA pixels (see the module documentation). Rows that don't fit are left as
/// they are.
pub(super) fn filter(full: &[u8], mask: &[u8], width: usize, out: &mut [u8]) {
    let Some(wide) = width.checked_mul(3).and_then(|n| n.checked_add(2 * MARGIN)) else { return };
    let (Some(wide_row), Some(out_row)) = (wide.checked_mul(4), width.checked_mul(4)) else { return };
    if wide_row == 0 || out_row == 0 {
        return;
    }
    let mut ink = vec![0u8; wide];
    let rows = full.chunks_exact(wide_row).zip(mask.chunks_exact(wide_row)).zip(out.chunks_exact_mut(out_row));
    for ((full, mask), out) in rows {
        // The mask is black text on white: its ink is how far a sample is from white.
        for (ink, sample) in ink.iter_mut().zip(mask.as_chunks::<4>().0) {
            *ink = 255 - sample[1];
        }
        let samples = full.as_chunks::<4>().0;
        for (x, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            // The seven stripe samples the pixel's filter reads: two before its own three, two
            // after. The margin puts them inside the row.
            let first = MARGIN + 3 * x - 2;
            let (Some(window), Some(near)) = (samples.get(first..first + 7), ink.get(first..first + 7)) else { continue };
            let Ok(window) = <&[[u8; 4]; 7]>::try_from(window) else { continue };
            // How much text is near: the most ink over those samples. A glyph's edges are a
            // fraction inked, so the weight is doubled: what is next to ink is text's.
            let weight = (u32::from(near.iter().copied().max().unwrap_or(0)) * 2).min(255);
            let average = |c: usize| (u32::from(window[2][c]) + u32::from(window[3][c]) + u32::from(window[4][c]) + 1) / 3;
            for c in 0..3 {
                let plain = average(c);
                px[c] = if weight == 0 {
                    plain as u8
                } else {
                    // Channel `c` is centred on its own stripe, sample `2 + c` of the window.
                    let lcd = (0..5).map(|k| FILTER[k] * u32::from(window[c + k][c])).sum::<u32>().div_ceil(256).min(255);
                    ((plain * (255 - weight) + lcd * weight + 127) / 255).min(255) as u8
                };
            }
            px[3] = average(3).min(255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of `pixels` pixels as stripe samples: `stripe(s)` gives the grey of sample `s`.
    fn wide_row(pixels: usize, stripe: impl Fn(usize) -> u8) -> Vec<u8> {
        (0..pixels * 3 + 2 * MARGIN).flat_map(|s| [stripe(s), stripe(s), stripe(s), 255]).collect()
    }

    #[test]
    fn a_flat_page_stays_flat() {
        let full = wide_row(4, |_| 200);
        let mask = wide_row(4, |_| 255);
        let mut out = vec![0; 16];
        filter(&full, &mask, 4, &mut out);
        assert!(out.as_chunks::<4>().0.iter().all(|p| *p == [200, 200, 200, 255]), "{out:?}");
    }

    /// Away from text a black line on whole pixels stays black and grey: the stripes are only
    /// averaged, as an ordinary render does.
    #[test]
    fn line_art_keeps_neutral_edges() {
        // Pixel 1 of 3 is black: stripes 3..6 after the margin.
        let full = wide_row(3, |s| if (MARGIN + 3..MARGIN + 6).contains(&s) { 0 } else { 255 });
        let mask = wide_row(3, |_| 255);
        let mut out = vec![0; 12];
        filter(&full, &mask, 3, &mut out);
        assert_eq!(out, [255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 255, 255]);
    }

    /// Near text the channels are read from their own stripes: a dark edge that begins at a
    /// pixel's blue stripe darkens its blue channel and leaves red brighter.
    #[test]
    fn text_edges_use_each_channels_stripe() {
        // Ink from the blue stripe of pixel 1 onwards.
        let full = wide_row(3, |s| if s >= MARGIN + 5 { 0 } else { 255 });
        let mask = full.clone();
        let mut out = vec![0; 12];
        filter(&full, &mask, 3, &mut out);
        let (r, b) = (out[4], out[6]);
        assert!(r > b + 60, "pixel 1 is red {r}, blue {b}");
    }

    #[test]
    fn short_or_empty_input_is_left_alone() {
        let mut out = vec![7; 8];
        filter(&[], &[], 2, &mut out);
        assert_eq!(out, [7; 8]);
        filter(&[1, 2, 3], &[1, 2, 3], 0, &mut out);
        assert_eq!(out, [7; 8]);
    }
}
