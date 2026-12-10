//! Subpixel (LCD) text on screen ([`SUBPIXEL_TAG`], `raster::subpixel`): text drawn with
//! ClearType-style colour fringes, as Chrome's PDF viewer draws it, while lines keep their
//! neutral grey edges and every raster that is not shown on screen stays grey.

use super::*;

/// A 120 × 40 pt page with 10 pt Helvetica text on the left and a vertical rule, half a point
/// wide and off the pixel grid, on the right.
fn page() -> Vec<u8> {
    let content = "BT /F1 10 Tf 5 15 Td (Sharp text) Tj ET\n0.5 w 100.3 5 m 100.3 35 l S\n";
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

fn render(config: RenderConfig, tag: u64, tile: Option<Tile>) -> RenderedPage {
    let mut r = PageRenderer::new(Arc::new(page()), config);
    let out = r.render(RenderRequest { page: 0, kind: RequestKind::Pixels, tile, scale: SCALE, tag, preview: false });
    assert!(out.error.is_none(), "{:?}", out.error);
    out
}

/// The largest difference between a pixel's red and blue in the columns `x0..x1`.
fn fringe(page: &RenderedPage, x0: u32, x1: u32) -> u8 {
    let mut most = 0;
    for y in 0..page.height {
        for x in x0..x1.min(page.width) {
            let at = ((y * page.width + x) * 4) as usize;
            most = most.max(page.rgba[at].abs_diff(page.rgba[at + 2]));
        }
    }
    most
}

/// The text's columns (5 pt to about 60 pt) and the rule's (100 pt), in pixels.
const TEXT: (u32, u32) = (0, 85);
const RULE: (u32, u32) = (128, 140);

#[test]
fn text_on_screen_is_drawn_on_the_stripes() {
    let page = render(RenderConfig::default(), SUBPIXEL_TAG, None);
    assert!(fringe(&page, TEXT.0, TEXT.1) > 40, "the text has colour fringes: {}", fringe(&page, TEXT.0, TEXT.1));
}

/// A rule away from text keeps neutral grey edges: an LCD filter over the whole page coloured
/// every table line and image edge.
#[test]
fn lines_away_from_text_stay_grey() {
    let page = render(RenderConfig::default(), SUBPIXEL_TAG, None);
    let plain = render(RenderConfig::default(), 0, None);
    assert!(fringe(&plain, RULE.0, RULE.1) == 0, "the rule is grey without subpixel text");
    assert!(fringe(&page, RULE.0, RULE.1) <= 2, "the rule stays grey: {}", fringe(&page, RULE.0, RULE.1));
}

/// Without the tag, in a print preview and on a transparent raster, text stays grey: those are
/// printed, composited or not shown pixel for pixel.
#[test]
fn only_tagged_opaque_screen_rasters_use_the_stripes() {
    for (name, config, tag) in [
        ("untagged", RenderConfig::default(), 0),
        ("print preview", RenderConfig::default(), SUBPIXEL_TAG | PRINT_TAG),
        ("transparent", RenderConfig { transparent: true, ..RenderConfig::default() }, SUBPIXEL_TAG),
    ] {
        let page = render(config, tag, None);
        assert!(fringe(&page, TEXT.0, TEXT.1) == 0, "{name}: text must stay grey");
    }
}

/// A tile is drawn as the same part of the whole page, its edges included: the wide render of a
/// tile reads the stripes beyond it as the whole page's does.
#[test]
fn a_tile_matches_the_whole_page() {
    let full = render(RenderConfig::default(), SUBPIXEL_TAG, None);
    let tile = Tile { x: 20, y: 10, w: 50, h: 30 };
    let part = render(RenderConfig::default(), SUBPIXEL_TAG, Some(tile));
    for y in 0..tile.h {
        for x in 0..tile.w {
            let a = &full.rgba[(((y + tile.y) * full.width + x + tile.x) * 4) as usize..][..4];
            let b = &part.rgba[((y * tile.w + x) * 4) as usize..][..4];
            assert_eq!(a, b, "pixel {},{}", x + tile.x, y + tile.y);
        }
    }
}
