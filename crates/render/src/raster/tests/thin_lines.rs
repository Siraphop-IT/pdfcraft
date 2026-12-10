//! Thin lines fitted to the pixel grid (stroke adjustment, ISO 32000-2 §10.7.5; hayro patch
//! 30): a horizontal or vertical hairline is one solid row or column of pixels, as PDF viewers
//! draw it, instead of two grey ones that read as blurred. Only on screen
//! ([`RenderConfig::fit_lines`]): exports, printing and print previews keep them as they were.

use super::*;

/// A 120 × 40 pt page with thin lines off the pixel grid: a horizontal rule half a point wide,
/// a vertical one a quarter point wide, a dashed rule, a slanted line and, so the subpixel path
/// renders it, a word of text in the corner. The slanted line is drawn as before (it can't lie
/// on a row or column).
fn page() -> Vec<u8> {
    let content = "BT /F1 6 Tf 2 2 Td (x) Tj ET
0.5 w 10 20.3 m 110 20.3 l S
0.25 w 60.3 5 m 60.3 35 l S
0.5 w [2 2] 0 d 10 30.3 m 110 30.3 l S [] 0 d
0.5 w 70 5 m 100 15 l S
";
    format!(
        "%PDF-1.7
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 120 40] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >> endobj
4 0 obj << /Length {} >> stream
{content}endstream endobj
5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj
trailer << /Root 1 0 R >>
%%EOF",
        content.len()
    )
    .into_bytes()
}

const SCALE: f32 = 96.0 / 72.0;

fn render(tag: u64, tile: Option<Tile>) -> RenderedPage {
    render_with(RenderConfig::default().on_screen(), tag, tile)
}

fn render_with(config: RenderConfig, tag: u64, tile: Option<Tile>) -> RenderedPage {
    let mut r = PageRenderer::new(Arc::new(page()), config);
    let out = r.render(RenderRequest { page: 0, kind: RequestKind::Pixels, tile, scale: SCALE, tag, preview: false });
    assert!(out.error.is_none(), "{:?}", out.error);
    out
}

fn grey(page: &RenderedPage, x: u32, y: u32) -> u8 {
    let at = ((y * page.width + x) * 4) as usize;
    let px = &page.rgba[at..at + 3];
    ((u32::from(px[0]) + u32::from(px[1]) + u32::from(px[2])) / 3) as u8
}

/// The pixels a line crossing `pixels` covers: (how many are inked, the darkest).
fn across(pixels: impl Iterator<Item = u8>) -> (usize, u8) {
    pixels.fold((0, 255), |(n, darkest), g| (n + usize::from(g < 250), darkest.min(g)))
}

/// A pixel row and column in points.
fn px(pt: f32) -> u32 {
    (pt * SCALE) as u32
}

/// Down the column at `x` pt, over the rows of the horizontal rule `y` pt high.
fn horizontal_rule(page: &RenderedPage, x: f32, y: f32) -> (usize, u8) {
    let row = px(40.0 - y);
    across((row - 3..row + 4).map(|r| grey(page, px(x), r)))
}

/// Along the row at 12 pt high, over the vertical rule's columns (60.3 pt).
fn vertical_rule(page: &RenderedPage) -> (usize, u8) {
    let column = px(60.3);
    across((column - 3..column + 4).map(|c| grey(page, c, px(40.0 - 12.0))))
}

#[test]
fn a_thin_horizontal_rule_is_one_solid_row() {
    for tag in [0, SUBPIXEL_TAG] {
        let page = render(tag, None);
        assert_eq!(horizontal_rule(&page, 30.0, 20.3), (1, 0), "tag {tag:x}");
    }
}

#[test]
fn a_thin_vertical_rule_is_one_solid_column() {
    // In the subpixel render three device columns make a pixel: a rule one column wide was a
    // third of a pixel, folded into one light grey pixel.
    for tag in [0, SUBPIXEL_TAG] {
        let page = render(tag, None);
        assert_eq!(vertical_rule(&page), (1, 0), "tag {tag:x}");
    }
}

/// Only the coordinate across a line moves: a dashed rule keeps its dashes where they were.
#[test]
fn a_dashed_rule_keeps_its_dashes() {
    let page = render(0, None);
    let row =
        (px(40.0 - 30.3) - 3..px(40.0 - 30.3) + 4).min_by_key(|&r| (px(10.0)..px(110.0)).map(|x| u32::from(grey(&page, x, r))).sum::<u32>()).unwrap();
    let inked: Vec<bool> = (px(10.0)..px(110.0)).map(|x| grey(&page, x, row) < 128).collect();
    let dashes = inked.windows(2).filter(|w| !w[0] && w[1]).count() + usize::from(inked[0]);
    assert_eq!(dashes, 25, "100 pt of 2 pt dashes and 2 pt gaps");
}

/// A tile is fitted to the same pixels as the whole page. It holds the three straight rules,
/// not the slanted line, whose anti-aliasing isn't the subject here.
#[test]
fn a_tile_matches_the_whole_page() {
    for tag in [0, SUBPIXEL_TAG] {
        let whole = render(tag, None);
        let (x, y, w, h) = (px(50.0), px(5.0), 64, 26);
        let tile = render(tag, Some(Tile { x, y, w, h }));
        for ty in 0..h {
            for tx in 0..w {
                assert_eq!(grey(&tile, tx, ty), grey(&whole, x + tx, y + ty), "tag {tag:x} at {tx},{ty}");
            }
        }
    }
}

/// Exports, printing and OCR (the document's own configuration) and print previews keep the
/// lines where the page puts them: half on one row, half on the next.
#[test]
fn rasters_not_for_the_screen_keep_their_lines() {
    for (name, config, tag) in [("export", RenderConfig::default(), 0), ("print preview", RenderConfig::default().on_screen(), PRINT_TAG)] {
        let page = render_with(config, tag, None);
        let (inked, darkest) = horizontal_rule(&page, 30.0, 20.3);
        assert!(inked >= 2 && darkest > 0, "{name}: the rule is spread over rows: {inked}, {darkest}");
    }
}
