use super::{Arc, BTreeMap, Color32, FontFamily, FontId, LineEditor, Rect};

/// The look shown for a paragraph: the family and weight guessed from its PDF font name.
pub(super) fn source_look(base_font: &str, size: f64, color: [f64; 3], detected_bold: bool, detected_italic: bool) -> pdfcraft_engine::AddedText {
    use pdfcraft_engine::FontFamily as F;
    let name = base_font.to_ascii_lowercase();
    let family = if ["courier", "mono", "consolas", "menlo", "monaco", "lucida console"].iter().any(|s| name.contains(s)) {
        F::Courier
    } else if !name.contains("sans") && ["times", "serif", "roman", "cambria", "georgia", "palatino", "garamond"].iter().any(|s| name.contains(s)) {
        F::Times
    } else {
        F::Helvetica
    };
    pdfcraft_engine::AddedText {
        family,
        bold: detected_bold || ["bold", "black", "heavy", "semibold", "demi"].iter().any(|s| name.contains(s)),
        italic: detected_italic || ["italic", "oblique", "slanted"].iter().any(|s| name.contains(s)),
        size: (size * 10.0).round() / 10.0,
        color,
        ..Default::default()
    }
}

pub(super) fn look_of(b: &pdfcraft_engine::TextBlock) -> pdfcraft_engine::AddedText {
    source_look(&b.base_font, b.size, b.color, b.bold, b.italic)
}

pub(crate) fn editor_font(look: &pdfcraft_engine::AddedText, size: f32) -> FontId {
    let family = match (look.family, look.bold) {
        (pdfcraft_engine::FontFamily::Courier, _) => FontFamily::Monospace,
        (_, true) => FontFamily::Name("semibold".into()),
        (_, false) => FontFamily::Proportional,
    };
    FontId::new(size, family)
}

pub(super) fn color32(color: [f64; 3]) -> Color32 {
    Color32::from_rgb(
        (color[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (color[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (color[2].clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

/// The dark box behind text too pale to read on white.
pub(super) const DARK_EDITOR_FILL: Color32 = Color32::from_gray(0x26);

/// WCAG relative luminance of an sRGB colour.
pub(super) fn luminance(c: Color32) -> f32 {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// WCAG contrast ratio between two colours (1 to 21).
pub(super) fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// The inline editor's background for text drawn in `text`: white, or a dark box when the text
/// reads better on that (white or pale text, which would vanish on white).
pub(crate) fn editor_fill(text: Color32) -> Color32 {
    if contrast(text, Color32::WHITE) >= contrast(text, DARK_EDITOR_FILL) { Color32::WHITE } else { DARK_EDITOR_FILL }
}

/// One TextEdit lays out all source runs; its caret and selection span the whole region.
pub(crate) fn install_source_fonts(ctx: &egui::Context, doc: &pdfcraft_engine::Document, page: usize) -> BTreeMap<String, String> {
    let programs = doc.text_editor_fonts(page);
    let mut definitions = ctx.fonts(|f| f.definitions().clone());
    // Only the current editor's document fonts live in the atlas. Never accumulate the
    // programs of previously opened files or add them to the interface's default families.
    definitions.font_data.retain(|name, _| !name.starts_with("pdf-source-"));
    definitions.families.retain(|family, _| !matches!(family, FontFamily::Name(name) if name.starts_with("pdf-source-")));
    let mut families = BTreeMap::new();
    for (index, program) in programs.iter().enumerate() {
        let name = format!("pdf-source-{index}");
        definitions.font_data.insert(name.clone(), Arc::new(egui::FontData::from_owned(program.bytes.clone())));
        families.insert(program.resource.clone(), name);
    }
    for program in &programs {
        let Some(name) = families.get(&program.resource) else { continue };
        let complete_thai = thai_subset_needs_layout(&program.bytes, &program.face);
        // Word-created PDFs often split one face into several subsets. Use all of the
        // document's matching subsets before falling back for newly inserted characters.
        let mut stack = vec![name.clone()];
        stack.extend(
            programs
                .iter()
                .filter(|p| {
                    p.resource != program.resource
                        && (pdfcraft_fonts::embedding::face_key(&p.face) == pdfcraft_fonts::embedding::face_key(&program.face)
                            || complete_thai && p.resource.starts_with("PCApproved") && matching_thai_face(&p.face))
                })
                .filter_map(|p| families.get(&p.resource).cloned()),
        );
        // BMU PDF: a Thai subset can contain every typed character while lacking the layout
        // tables that raise tone marks above vowels/Sara Am. It would win ordinary glyph fallback
        // and keep those marks on one level. Prefer only its approved complete matching face;
        // a complete source with usable tables, and every other family, keeps the existing order.
        if complete_thai {
            let approved: Vec<_> = programs
                .iter()
                .filter(|p| p.resource.starts_with("PCApproved") && matching_thai_face(&p.face))
                .filter_map(|p| families.get(&p.resource))
                .collect();
            stack.sort_by_key(|name| !approved.contains(&name));
        }
        if let Some(fallback) = definitions.families.get(&FontFamily::Proportional) {
            stack.extend(fallback.iter().cloned());
        }
        definitions.families.insert(FontFamily::Name(name.clone().into()), stack);
    }
    if !families.is_empty() {
        ctx.set_fonts(definitions);
    }
    families
}

pub(super) fn thai_subset_needs_layout(bytes: &[u8], face: &str) -> bool {
    use skrifa::MetadataProvider;
    if !matching_thai_face(face) {
        return false;
    }
    let Some(thai) = pdfcraft_fonts::document_thai_font() else { return false };
    let (Ok(source), Ok(full)) = (skrifa::FontRef::new(bytes), skrifa::FontRef::new(thai.bytes)) else { return true };
    // New marks must be shaped with their base in one face, not picked individually from
    // the fallback stack. A complete source keeps priority; an incomplete Thai cmap does not.
    !pdfcraft_fonts::source_shaping::has_thai_layout(bytes)
        || !full
            .charmap()
            .mappings()
            .filter(|(cp, _)| matches!(*cp, 0x0e00..=0x0e7f))
            .all(|(cp, _)| source.charmap().map(cp).is_some_and(|g| g.to_u32() != 0))
}

fn matching_thai_face(face: &str) -> bool {
    let Some(thai) = pdfcraft_fonts::document_thai_font() else { return false };
    pdfcraft_fonts::embedding::matching_faces(face).iter().any(|f| std::ptr::eq(*f, thai))
}

/// BMU PDF: user space turned as the page is shown (its `/Rotate`), in points with y up. The
/// inline editor lays a paragraph out in this frame: a landscape form drawn turned on a page shown
/// turned (a ภ.ง.ด. attachment) has rows that run up user space, so measured there a row's width
/// is its height and its digits are squeezed into it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ShownFrame {
    pub(super) rotation: u16,
    pub(super) crop: [f64; 4],
}

impl ShownFrame {
    pub(crate) fn of(info: &pdfcraft_render::DocInfo, page: usize) -> Self {
        info.pages.get(page).map_or_else(Self::default, |p| Self { rotation: p.rotation % 360, crop: p.crop.map(f64::from) })
    }

    /// A point in user space, in the frame. An upright page's user space is the frame itself.
    pub(crate) fn point(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let [cx0, cy0, cx1, cy1] = self.crop;
        match self.rotation {
            90 => [y - cy0, cx1 - x],
            180 => [cx1 - x, cy1 - y],
            270 => [cy1 - y, x - cx0],
            _ => [x, y],
        }
    }

    /// A user-space rectangle `[x0, y0, x1, y1]`, in the frame.
    pub(crate) fn rect(&self, r: [f64; 4]) -> [f64; 4] {
        let ([ax, ay], [bx, by]) = (self.point([r[0], r[1]]), self.point([r[2], r[3]]));
        [ax.min(bx), ay.min(by), ax.max(bx), ay.max(by)]
    }

    pub(crate) fn rect_f32(&self, r: [f32; 4]) -> [f32; 4] {
        self.rect(r.map(f64::from)).map(|v| v as f32)
    }
}

/// BMU PDF: the smallest a stand-in face is drawn, as a share of the paragraph's size, to fit
/// the source width (see [`editor_job`]).
const MIN_STAND_IN_FIT: f32 = 0.6;

pub(super) fn editor_job(ui: &egui::Ui, ed: &LineEditor, text: &str, scale: f32, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    // An unchanged PDF row already has an authoritative line break. Do not rewrap it
    // because font rounding or a fallback face measures a fraction of a pixel wider.
    job.wrap.max_width = if text == ed.original && ed.look == ed.look0 && ed.extras == ed.extras0 { f32::INFINITY } else { width };
    if let Some((block, lines)) = &ed.source {
        let frame = ed.frame;
        let block_rect = frame.rect(block.rect);
        let lefts: Vec<_> = block.rows.iter().filter_map(|r| r.first().and_then(|i| lines.get(*i)).map(|l| frame.rect(l.rect)[0])).collect();
        let left_span = lefts.iter().copied().fold(f64::NEG_INFINITY, f64::max) - lefts.iter().copied().fold(f64::INFINITY, f64::min);
        let centered = block.rows.len() > 1
            && left_span > block.size * 0.5
            && block.rows.iter().all(|row| {
                let rect = row
                    .iter()
                    .filter_map(|i| lines.get(*i))
                    .map(|l| frame.rect(l.rect))
                    .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]);
                rect.is_some_and(|r| ((r[0] + r[2] - block_rect[0] - block_rect[2]) / 2.0).abs() < block.size)
            });
        if centered {
            job.halign = egui::Align::Center;
        }
        for (range, index) in block.edited_spans(text) {
            let Some(line) = lines.get(index) else { continue };
            let mut look = source_look(&line.base_font, line.size, line.color, line.bold, line.italic);
            look.size = line.size;
            if ed.look.family != ed.look0.family || ed.family_chosen {
                look.family = ed.look.family;
            }
            if ed.look.bold != ed.look0.bold {
                look.bold = ed.look.bold;
            }
            if ed.look.italic != ed.look0.italic {
                look.italic = ed.look.italic;
            }
            if ed.look.color != ed.look0.color {
                look.color = ed.look.color;
            }
            if ed.look.size != ed.look0.size {
                look.size = ed.look.size;
            }
            let mut font = editor_font(&look, (look.size as f32 * scale).clamp(1.0, 300.0));
            let original_face =
                ed.look.family == ed.look0.family && !ed.family_chosen && ed.look.bold == ed.look0.bold && ed.look.italic == ed.look0.italic;
            let embedded = original_face && ed.fonts.contains_key(&line.font);
            if embedded && let Some(name) = ed.fonts.get(&line.font) {
                font.family = FontFamily::Name(name.clone().into());
            }
            let mut native_width = ui.fonts_mut(|f| f.layout_no_wrap(line.text.clone(), font.clone(), Color32::BLACK).size().x);
            let shown = frame.rect(line.rect);
            let target_width = ((shown[2] - shown[0]) * look.size / line.size.max(0.01)) as f32 * scale;
            // BMU PDF: a stand-in for a face the editor can't load (an iText TH Sarabun subset
            // without a cmap) can be far wider than it. Pulling its glyphs back onto each other
            // to fit the source width made them unreadable; it is drawn smaller instead, down to
            // `MIN_STAND_IN_FIT` of the size, and only what that leaves is taken up by spacing.
            if original_face && !embedded && native_width > target_width && native_width > 0.0 && target_width > 0.0 {
                let fit = (target_width / native_width).clamp(MIN_STAND_IN_FIT, 1.0);
                font.size = (font.size * fit).max(1.0);
                native_width *= fit;
            }
            let spacing = if original_face { (target_width - native_width) / line.text.chars().count().saturating_sub(1).max(1) as f32 } else { 0.0 };
            job.append(
                text.get(range).unwrap_or_default(),
                0.0,
                egui::TextFormat {
                    font_id: font,
                    extra_letter_spacing: spacing + ed.extras.char_spacing as f32 * scale,
                    color: color32(look.color),
                    italics: look.italic && !embedded,
                    ..Default::default()
                },
            );
        }
    } else {
        job.append(
            text,
            0.0,
            egui::TextFormat {
                font_id: editor_font(&ed.look, ed.size),
                color: color32(ed.look.color),
                italics: ed.look.italic,
                ..Default::default()
            },
        );
    }
    job
}

/// `galley` drawn in no colour: its rows still place the caret and the selection.
pub(super) fn unseen(mut galley: Arc<egui::Galley>) -> Arc<egui::Galley> {
    for placed in &mut Arc::make_mut(&mut galley).rows {
        for vertex in &mut Arc::make_mut(&mut placed.row).visuals.mesh.vertices {
            vertex.color = Color32::TRANSPARENT;
        }
    }
    galley
}

/// Align the editable galley's baselines to the source rows instead of egui's interface
/// leading. Glyphs, meshes, caret and selection receive the same transform.
pub(super) fn editor_galley(ui: &egui::Ui, ed: &LineEditor, text: &str, scale: f32, width: f32) -> Arc<egui::Galley> {
    let mut job = editor_job(ui, ed, text, scale, width);
    let centered = job.halign == egui::Align::Center;
    job.halign = egui::Align::LEFT;
    let mut galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let Some((block, lines)) = &ed.source else { return galley };
    let frame = ed.frame;
    let block_rect = frame.rect(block.rect);
    let sources: Vec<_> = block
        .rows
        .iter()
        .filter_map(|row| {
            let first = row.first().and_then(|i| lines.get(*i))?;
            let rect = row
                .iter()
                .filter_map(|i| lines.get(*i))
                .map(|l| frame.rect(l.rect))
                .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])?;
            Some((frame.point(first.baseline())[1], rect))
        })
        .collect();
    let Some((first_baseline, first_rect)) = sources.first().copied() else { return galley };
    let leading = if ed.extras.line_spacing > 0.0 {
        ed.extras.line_spacing * ed.look.size
    } else {
        let fallback = if block.lines.len() == 1 && !text.contains('\n') {
            block.lines.first().and_then(|i| lines.get(*i)).map_or(block.size * 1.2, |line| line.wrap_leading())
        } else {
            block.size * 1.5
        };
        sources.windows(2).map(|r| (r[0].0 - r[1].0).abs()).rfind(|v| *v > 0.0).unwrap_or(fallback)
    };
    let g = Arc::make_mut(&mut galley);
    // Which line of the text (between `\n`s) each row is on: rows aligned on their own go where
    // the rewrite will put them, in the paragraph's width.
    let mut line = 0usize;
    for (index, placed) in g.rows.iter_mut().enumerate() {
        let own = ed.look.aligns.get(line).copied().flatten();
        if placed.ends_with_newline {
            line = line.saturating_add(1);
        }
        let (last_baseline, last_rect) = sources.last().copied().unwrap_or((first_baseline, first_rect));
        let (baseline, source_rect) = sources
            .get(index)
            .copied()
            .unwrap_or((last_baseline - index.saturating_add(1).saturating_sub(sources.len()) as f64 * leading, last_rect));
        let changed_size = ed.look.size != ed.look0.size;
        let ratio = if changed_size { ed.look.size / ed.look0.size.max(0.01) } else { 1.0 };
        let ascent = (source_rect[3] - sources.get(index).map_or(last_baseline, |s| s.0)) as f32 * scale * ratio as f32;
        let descent = (sources.get(index).map_or(last_baseline, |s| s.0) - source_rect[1]) as f32 * scale * ratio as f32;
        let base_y = (block_rect[3] - baseline) as f32 * scale;
        let row = Arc::make_mut(&mut placed.row);
        placed.pos.y = base_y - ascent;
        let free = (width - row.size.x).max(0.0);
        placed.pos.x = match own {
            Some(pdfcraft_engine::TextAlign::Center) => free / 2.0,
            Some(pdfcraft_engine::TextAlign::Right) => free,
            Some(pdfcraft_engine::TextAlign::Left | pdfcraft_engine::TextAlign::Justify) => 0.0,
            None if centered => (width - row.size.x) / 2.0,
            None => (source_rect[0] - block_rect[0]) as f32 * scale,
        };
        for glyph in &mut row.glyphs {
            let dy = ascent - glyph.pos.y;
            glyph.pos.y = ascent;
            glyph.font_ascent = ascent;
            glyph.font_height = ascent + descent;
            glyph.line_height = ascent + descent;
            if !glyph.uv_rect.is_nothing() {
                for vertex in row.visuals.mesh.vertices.iter_mut().skip(glyph.first_vertex as usize).take(4) {
                    vertex.pos.y += dy;
                }
            }
        }
        row.size.y = (ascent + descent).max(1.0);
    }
    if text == ed.original && ed.look == ed.look0 && ed.extras == ed.extras0 && block.rotation.abs() < 0.5 {
        place_on_source_words(g, block, lines, text, scale);
    }
    let mut bounds = Rect::NOTHING;
    let mut meshes = Rect::NOTHING;
    for placed in &mut g.rows {
        let row = Arc::make_mut(&mut placed.row);
        row.visuals.mesh_bounds = row.visuals.mesh.vertices.iter().fold(Rect::NOTHING, |r, v| r.union(Rect::from_min_max(v.pos, v.pos)));
        bounds = bounds.union(Rect::from_min_size(placed.pos, row.size));
        meshes = meshes.union(row.visuals.mesh_bounds.translate(placed.pos.to_vec2()));
    }
    g.rect = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(bounds.right().max(0.0), bounds.bottom().max(0.0)));
    g.mesh_bounds = meshes;
    galley
}

/// While a paragraph is unchanged the page shows its own text, and the editor's galley is drawn
/// unseen: it only places the caret and the selection. Put each source word's glyphs across that
/// word's box on the page, so a click or a drag lands on the word under the pointer. The editor's
/// face is often a stand-in whose advances differ from the PDF's (a font program it can't load, or
/// an OCR layer whose every word has its own size), and stretching each run to its width still let
/// every word boundary drift, so a drag over one word selected another two words along.
///
/// A word takes its `ink` box when the run's words and boxes pair up, else the run's box spans all
/// its words. Within a word the stand-in's proportions are kept; spaces fill the gaps between
/// words. A row with a character this can't place, or with boxes out of reading order, is left as
/// laid out.
fn place_on_source_words(g: &mut egui::Galley, block: &pdfcraft_engine::TextBlock, lines: &[pdfcraft_engine::TextLine], text: &str, scale: f32) {
    let starts: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let chars: Vec<char> = text.chars().collect();
    let x = |user: f64| ((user - block.rect[0]) * f64::from(scale)) as f32;
    // Each character's glyph advance, in the galley's character order (a newline has no glyph).
    let mut advance = vec![0.0f32; chars.len()];
    let mut at = 0usize;
    for placed in &g.rows {
        for (glyph, slot) in placed.row.glyphs.iter().zip(advance.iter_mut().skip(at)) {
            *slot = glyph.advance_width.max(0.0);
        }
        at = at.saturating_add(placed.row.glyphs.len()).saturating_add(usize::from(placed.ends_with_newline));
    }
    if at != chars.len() {
        return;
    }
    // Where each character goes: its left edge and width, in galley coordinates.
    let mut target: Vec<Option<(f32, f32)>> = vec![None; chars.len()];
    let place = |range: std::ops::Range<usize>, left: f32, right: f32, target: &mut [Option<(f32, f32)>]| {
        let natural: f32 = advance.get(range.clone()).map_or(0.0, |a| a.iter().sum());
        let count = range.len().max(1) as f32;
        let mut pos = left;
        for i in range {
            let share = if natural > 0.0 { advance.get(i).copied().unwrap_or(0.0) / natural } else { 1.0 / count };
            let width = ((right - left) * share).max(0.0);
            if let Some(slot) = target.get_mut(i) {
                *slot = Some((pos, width));
            }
            pos += width;
        }
    };
    for (range, index) in &block.spans {
        let Some(line) = lines.get(*index) else { continue };
        let (first, end) = (starts.partition_point(|b| *b < range.start), starts.partition_point(|b| *b < range.end));
        let mut words = Vec::new();
        let mut i = first;
        while i < end {
            if chars.get(i).is_some_and(|c| c.is_whitespace()) {
                i += 1;
                continue;
            }
            let from = i;
            while i < end && chars.get(i).is_some_and(|c| !c.is_whitespace()) {
                i += 1;
            }
            words.push(from..i);
        }
        let (Some(head), Some(tail)) = (words.first().cloned(), words.last().cloned()) else { continue };
        if line.ink.len() == words.len() {
            for (word, ink) in words.iter().zip(&line.ink) {
                place(word.clone(), x(ink[0]), x(ink[2]), &mut target);
            }
        } else {
            place(head.start..tail.end, x(line.rect[0]), x(line.rect[2]), &mut target);
        }
    }
    let mut first = 0usize;
    for placed in &mut g.rows {
        let row = Arc::make_mut(&mut placed.row);
        let range = first..first.saturating_add(row.glyphs.len());
        first = range.end.saturating_add(usize::from(placed.ends_with_newline));
        let Some(mut spots) = target.get(range.clone()).map(<[_]>::to_vec) else { continue };
        let row_chars = chars.get(range).unwrap_or_default();
        // Spaces between two placed characters share the gap between them; at the row's ends
        // they sit against the nearest placed character.
        let mut i = 0;
        while i < spots.len() {
            if spots.get(i).is_some_and(Option::is_some) {
                i += 1;
                continue;
            }
            let from = i;
            while i < spots.len() && spots.get(i).is_some_and(Option::is_none) {
                i += 1;
            }
            if row_chars.get(from..i).is_none_or(|c| !c.iter().all(|c| c.is_whitespace())) {
                break;
            }
            let left = from.checked_sub(1).and_then(|p| spots.get(p).copied().flatten()).map(|(at, w)| at + w);
            let right = spots.get(i).copied().flatten().map(|(at, _)| at);
            let (left, right) = match (left, right) {
                (Some(l), Some(r)) => (l, r.max(l)),
                (Some(l), None) => (l, l),
                (None, Some(r)) => (r, r),
                (None, None) => break,
            };
            let width = (right - left) / (i - from) as f32;
            for (k, spot) in spots.iter_mut().enumerate().take(i).skip(from) {
                *spot = Some((left + width * (k - from) as f32, width));
            }
        }
        let placed_all: Option<Vec<(f32, f32)>> = spots.into_iter().collect();
        let Some(spots) = placed_all else { continue };
        if spots.iter().any(|(at, w)| !at.is_finite() || !w.is_finite()) || spots.windows(2).any(|p| p[1].0 + 0.01 < p[0].0) {
            continue;
        }
        for (glyph, (at, width)) in row.glyphs.iter_mut().zip(spots) {
            let new_x = at - placed.pos.x;
            let dx = new_x - glyph.pos.x;
            glyph.pos.x = new_x;
            glyph.advance_width = width;
            if !glyph.uv_rect.is_nothing() {
                for vertex in row.visuals.mesh.vertices.iter_mut().skip(glyph.first_vertex as usize).take(4) {
                    vertex.pos.x += dx;
                }
            }
        }
        row.size.x = row.glyphs.iter().map(|g| g.pos.x + g.advance_width).fold(row.size.x.min(0.0), f32::max);
    }
}

/// Caret colour that stays visible on a field filled with `fill`: black on light fills, white on dark ones.
pub(crate) fn caret_color_on(fill: Color32) -> Color32 {
    let luma = 299 * u32::from(fill.r()) + 587 * u32::from(fill.g()) + 114 * u32::from(fill.b());
    if luma > 127_500 { Color32::BLACK } else { Color32::WHITE }
}
