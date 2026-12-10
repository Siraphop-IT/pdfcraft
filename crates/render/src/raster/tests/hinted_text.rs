//! Small text in an embedded TrueType program is fitted to the pixel grid at the size it is
//! drawn (vendored hayro patch 28 and hayro-interpret patch 75, #730). Glyph outlines used to be
//! filled as they are at 1000 units per em, so a baseline or the top of a stem between two pixel
//! rows came out as two grey rows: 10 pt text at 96 dpi looked soft next to the same page in a
//! browser, its thin strokes grey, and each line differed from the next with where its baseline
//! fell.
//!
//! "HHH" in Inter (a simple TrueType font and a Type 0 CIDFontType2 font, the form documents with
//! Thai or other non-Latin text use) is drawn at 10 pt, 96 dpi, with its baseline a quarter, a
//! half and three quarters of a pixel off the grid. Down the middle of an `H`'s stem the first and
//! last inked rows are then whole: unhinted, the baseline's row was a quarter, half or three
//! quarters inked.

use super::*;
use skrifa::MetadataProvider as _;

/// 10 pt at 96 dpi: 13.33 pixels per em.
const SCALE: f32 = 96.0 / 72.0;
/// The page is 40 pt tall.
const PAGE_HEIGHT: f32 = 40.0;

const INTER: &[u8] = include_bytes!("../../../../../assets/fonts/Inter-Regular.ttf");

/// How the test font is put in the page.
#[derive(Clone, Copy)]
enum Font {
    /// A simple `/TrueType` font showing one-byte codes.
    Simple,
    /// A Type 0 font over a CIDFontType2 with `/Identity-H` (or `-V` when `vertical`), showing
    /// two-byte glyph ids.
    Cid { vertical: bool },
}

/// A page `width` by `height` showing "HHH" at 10 pt in Inter, its baseline `baseline` points
/// from the bottom, with the text matrix `matrix` and `operators` (a render mode, a line width)
/// before the show.
fn page(font: Font, width: f32, height: f32, x: f32, baseline: f32, matrix: &str, operators: &str) -> Vec<u8> {
    let h = skrifa::FontRef::new(INTER).expect("Inter reads").charmap().map('H').expect("Inter has H").to_u32();
    let (text, font_dict) = match font {
        Font::Simple => (
            "(HHH)".to_string(),
            "<< /Type /Font /Subtype /TrueType /BaseFont /Test /FirstChar 72 /LastChar 72 /Widths [740] /FontDescriptor 7 0 R >>".to_string(),
        ),
        Font::Cid { vertical } => {
            let encoding = if vertical { "Identity-V" } else { "Identity-H" };
            (
                format!("<{h:04X}{h:04X}{h:04X}>"),
                format!("<< /Type /Font /Subtype /Type0 /BaseFont /Test /Encoding /{encoding} /DescendantFonts [6 0 R] >>"),
            )
        }
    };
    let content = format!("BT /F1 10 Tf {operators} {matrix} {x} {baseline} Tm {text} Tj ET");
    let mut out = format!(
        "%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >> endobj
4 0 obj << /Length {} >> stream
{content}
endstream endobj
5 0 obj {font_dict} endobj
6 0 obj << /Type /Font /Subtype /CIDFontType2 /BaseFont /Test /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >>
  /FontDescriptor 7 0 R /CIDToGIDMap /Identity /DW 1000 >> endobj
7 0 obj << /Type /FontDescriptor /FontName /Test /Flags 32 /FontBBox [0 -250 1000 950] /ItalicAngle 0 /Ascent 900 /Descent -250 /CapHeight 700 /StemV 80 /FontFile2 8 0 R >> endobj
8 0 obj << /Length {} >> stream
",
        content.len(),
        INTER.len()
    )
    .into_bytes();
    out.extend_from_slice(INTER);
    out.extend_from_slice(b"\nendstream endobj\ntrailer << /Root 1 0 R >>\n%%EOF");
    out
}

/// The 60 by 40 pt test page with "HHH" from x = 5 pt.
fn hhh(font: Font, baseline: f32, matrix: &str, operators: &str) -> Vec<u8> {
    page(font, 60.0, PAGE_HEIGHT, 5.0, baseline, matrix, operators)
}

/// `pdf`'s page as PdfCraft renders it at [`SCALE`].
fn render(pdf: Vec<u8>) -> RenderedPage {
    let mut renderer = PageRenderer::new(Arc::new(pdf), RenderConfig::default());
    let out = renderer.render(RenderRequest { page: 0, kind: RequestKind::Pixels, tile: None, scale: SCALE, tag: 0, preview: false });
    assert!(out.error.is_none(), "{:?}", out.error);
    out
}

/// `pdf`'s page as hayro renders it at [`SCALE`], with or without hinting.
fn render_hayro(pdf: Vec<u8>, hint_text: bool) -> Vec<u8> {
    let parsed = Pdf::new(Arc::new(pdf)).expect("the test PDF parses");
    let settings = RenderConfig::default().settings();
    let rs = RenderSettings { x_scale: SCALE, y_scale: SCALE, bg_color: WHITE, hint_text, ..Default::default() };
    hayro::render(&parsed.pages()[0], &RenderCache::new(), &settings, &rs).data_as_u8_slice().to_vec()
}

/// How much of the pixel at `(x, y)` is inked, from 0 to 1, on white.
fn ink(page: &RenderedPage, x: u32, y: u32) -> f32 {
    let at = ((y * page.width + x) * 4) as usize;
    1.0 - f32::from(page.rgba[at]) / 255.0
}

/// The ink of the first and last inked rows down the most inked column (the middle of a stem).
fn stem_ends(page: &RenderedPage) -> (f32, f32) {
    let column = (0..page.width)
        .max_by(|a, b| {
            let sum = |x| (0..page.height).map(|y| ink(page, x, y)).sum::<f32>();
            sum(*a).total_cmp(&sum(*b))
        })
        .expect("the page has columns");
    let inked: Vec<u32> = (0..page.height).filter(|&y| ink(page, column, y) > 0.05).collect();
    let (first, last) = (inked.first().copied().expect("the text draws ink"), inked.last().copied().expect("the text draws ink"));
    (ink(page, column, first), ink(page, column, last))
}

/// A baseline `offset` pixels below a pixel boundary, 25 rows from the top, in points from the
/// bottom of the page.
fn baseline_off_grid(offset: f32) -> f32 {
    PAGE_HEIGHT - (25.0 + offset) / SCALE
}

/// Draws "HHH" with its baseline off the pixel grid by a quarter, a half and three quarters of a
/// pixel, and checks the stem starts and ends on whole rows.
fn assert_stems_end_on_whole_rows(name: &str, font: Font) {
    for offset in [0.25, 0.5, 0.75] {
        let page = render(hhh(font, baseline_off_grid(offset), "1 0 0 1", ""));
        let (top, bottom) = stem_ends(&page);
        assert!(
            top >= 0.9 && bottom >= 0.9,
            "{name}, baseline {offset} px off the grid: the stem's first and last rows are {top:.2} and {bottom:.2} inked"
        );
    }
}

#[test]
fn an_embedded_truetype_font_ends_its_stems_on_whole_rows() {
    assert_stems_end_on_whole_rows("simple TrueType", Font::Simple);
}

#[test]
fn an_embedded_cid_truetype_font_ends_its_stems_on_whole_rows() {
    assert_stems_end_on_whole_rows("CIDFontType2", Font::Cid { vertical: false });
}

/// Text turned a quarter draws as it did: its glyphs' vertical axis lies along the line, and the
/// hinter fits outlines only vertically.
#[test]
fn turned_text_draws_as_before() {
    let pdf = hhh(Font::Simple, 20.3, "0 1 -1 0", "");
    let (plain, hinted) = (render_hayro(pdf.clone(), false), render_hayro(pdf, true));
    assert!(plain.as_chunks::<4>().0.iter().any(|pixel| pixel[0] < 128), "the text draws ink");
    assert!(plain == hinted, "turned text must draw exactly as unhinted");
}

/// A vertical-writing font's glyphs draw as they did. Their column advances down the page, so
/// putting each glyph's origin on a whole pixel would move it along the column and make the gaps
/// between characters alternate by a pixel.
#[test]
fn vertical_writing_draws_as_before() {
    let pdf = page(Font::Cid { vertical: true }, 60.0, 60.0, 30.0, 55.3, "1 0 0 1", "");
    let (plain, hinted) = (render_hayro(pdf.clone(), false), render_hayro(pdf, true));
    assert!(plain.as_chunks::<4>().0.iter().filter(|pixel| pixel[0] < 128).count() > 40, "the column draws its letters");
    assert!(plain == hinted, "vertical text must draw exactly as unhinted");
}

/// Text filled then stroked (render mode 2, a faux bold) is stroked along the edges its fill was
/// fitted to: down the middle of a stem, a one-pixel stroke half inks the row above the stem's
/// top and the row below its foot. Stroked along the unhinted outline, which lies between rows
/// where the fill doesn't, it would ink those rows unevenly.
#[test]
fn text_filled_then_stroked_is_stroked_along_its_fitted_edges() {
    for offset in [0.25, 0.5, 0.75] {
        // 0.75 pt is one pixel at 96 dpi.
        let page = render(hhh(Font::Simple, baseline_off_grid(offset), "1 0 0 1", "2 Tr 0.75 w"));
        let (top, bottom) = stem_ends(&page);
        assert!(
            (0.35..=0.65).contains(&top) && (0.35..=0.65).contains(&bottom),
            "baseline {offset} px off the grid: the stroke inks the rows outside the stem {top:.2} and {bottom:.2}"
        );
    }
}

/// A glyph across a tile's edge is drawn in the tile as in the whole page, its baseline on a half
/// pixel included: rounding halves away from zero would put a baseline at row 20.5 on row 21 in
/// the page and, at -0.5 in a tile starting at row 21, on row 20 there.
#[test]
fn a_glyph_across_a_tile_edge_on_a_half_pixel_baseline_matches_the_whole_page() {
    // At scale 1 a baseline 19.5 pt from the bottom of a 40 pt page is at row 20.5 from the top;
    // the H's stems reach from there to above row 21.
    let pdf = page(Font::Simple, 60.0, 40.0, 5.0, 19.5, "1 0 0 1", "");
    let mut r = PageRenderer::new(Arc::new(pdf), RenderConfig::default());
    let full = r.render(RenderRequest { page: 0, kind: RequestKind::Pixels, tile: None, scale: 1.0, tag: 0, ..Default::default() });
    let tile = Tile { x: 0, y: 12, w: 60, h: 28 };
    let part = r.render(RenderRequest { page: 0, kind: RequestKind::Pixels, tile: Some(tile), scale: 1.0, tag: 0, ..Default::default() });
    assert!(full.error.is_none() && part.error.is_none(), "{:?} {:?}", full.error, part.error);
    assert!(part.rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[0] < 128), "the letters reach into the tile");
    for y in 0..28u32 {
        for x in 0..60u32 {
            let a = &full.rgba[(((y + 12) * full.width + x) * 4) as usize..][..4];
            let b = &part.rgba[((y * 60 + x) * 4) as usize..][..4];
            assert_eq!(a, b, "pixel {x},{} of the page", y + 12);
        }
    }
}

/// Hinting off renders as before the patch: hayro's default leaves glyph outlines as they are.
#[test]
fn hayro_hints_only_when_asked() {
    let pdf = hhh(Font::Simple, 20.3, "1 0 0 1", "");
    assert!(render_hayro(pdf.clone(), false) != render_hayro(pdf, true), "hinting moves the text's edges");
    assert!(!RenderSettings::default().hint_text, "hayro leaves glyphs unhinted unless asked");
}

/// `pdf`'s page at `scale` with `config`.
fn render_with(pdf: Vec<u8>, config: RenderConfig, scale: f32) -> RenderedPage {
    let mut renderer = PageRenderer::new(Arc::new(pdf), config);
    let out = renderer.render(RenderRequest { page: 0, kind: RequestKind::Pixels, tile: None, scale, tag: 0, preview: false });
    assert!(out.error.is_none(), "{:?}", out.error);
    out
}

/// The page's ink, summed over every pixel.
fn total_ink(page: &RenderedPage) -> f32 {
    (0..page.height).flat_map(|y| (0..page.width).map(move |x| (x, y))).map(|(x, y)| ink(page, x, y)).sum()
}

/// Small text on screen is thickened (vendored hayro patch 29): at 10 pt and 96 dpi a stem of a
/// light face covers no pixel fully, so the line read grey next to the same page in a browser.
/// The viewer's rasters ink noticeably more, and the darkest pixel of a stem is solid.
#[test]
fn small_text_on_screen_is_darker() {
    let pdf = hhh(Font::Cid { vertical: false }, baseline_off_grid(0.5), "1 0 0 1", "");
    let plain = render_with(pdf.clone(), RenderConfig::default(), SCALE);
    let screen = render_with(pdf, RenderConfig::default().on_screen(), SCALE);
    let (a, b) = (total_ink(&plain), total_ink(&screen));
    assert!(b > a * 1.15, "on screen the text inks {b:.1}, unthickened {a:.1}");
}

/// Exports, printing and OCR draw the font's own weight: only `on_screen` thickens text.
#[test]
fn only_on_screen_rasters_thicken_text() {
    assert!(!RenderConfig::default().darken_text, "the document's own configuration draws the font's weight");
    assert!(RenderConfig::default().on_screen().darken_text, "on-screen rasters thicken small text");
    assert!(!RenderSettings::default().darken_text, "hayro thickens nothing unless asked");
}

/// Large text and translucent text draw as they would without thickening: a heading's stems
/// are many pixels wide already, and a translucent glyph drawn twice would darken where the
/// stroke overlaps the fill.
#[test]
fn large_or_translucent_text_is_not_thickened() {
    let large = page(Font::Simple, 200.0, 80.0, 5.0, 20.0, "4 0 0 4", "");
    let translucent = b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 60 40] /Contents 4 0 R /Resources << /ExtGState << /G << /ca 0.5 >> >> /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >> >> endobj\n4 0 obj << /Length 40 >> stream\n/G gs BT /F1 10 Tf 5 15 Td (HHH) Tj ET \nendstream endobj\ntrailer << /Root 1 0 R >>\n%%EOF"
        .to_vec();
    for (name, pdf) in [("40 pt text", large), ("translucent text", translucent)] {
        let plain = render_with(pdf.clone(), RenderConfig::default(), SCALE);
        let screen = render_with(pdf, RenderConfig::default().on_screen(), SCALE);
        assert!(plain.rgba.as_chunks::<4>().0.iter().any(|p| p[0] < 200), "{name} draws ink");
        assert!(plain.rgba[..] == screen.rgba[..], "{name} must draw as unthickened");
    }
}
