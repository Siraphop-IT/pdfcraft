//! Tesseract (Apache-2.0) as an external process, for the languages neither the ocrs models nor
//! Windows read: Thai first. BMU PDF's Windows packages ship `tesseract\tesseract.exe` beside
//! `pdfcraft.exe` (a static build, `packaging/windows/build-tesseract.ps1`), and its Thai data
//! ([`crate::THAI_DATA`]) in the `models\` folder with the other OCR models (`cargo xtask models`,
//! ATTRIBUTION.toml); elsewhere an installed `tesseract` on the PATH is used.
//!
//! The program is never linked and only ever run by path, with a fixed argument list: the page
//! goes to a private temporary folder as a greyscale PGM, Tesseract writes its TSV and plain-text
//! readings of it there, and the folder is removed afterwards. A run is killed after
//! [`TIMEOUT`], and what it wrote is read only up to [`MAX_OUTPUT`].
//!
//! Tesseract's TSV gives every Thai letter and mark as a word of its own; its plain text, from
//! the same reading, has the spaces between words. [`lines_from`] walks the two together to put
//! each word back together with its box, and writes SARA AM, which Tesseract gives as NIKHAHIT
//! then SARA AA, as the one character (U+0E33) that text search and copy expect.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::{Line, OcrError, Word};

/// The languages read through Tesseract: `(code, Tesseract's name for it, the language's name)`.
/// Only these names ever reach the program.
pub const LANGUAGES: &[(&str, &str, &str)] = &[("th", "tha", "ไทย")];

/// How long one page may take before the run is stopped.
const TIMEOUT: Duration = Duration::from_secs(180);
/// How long `--list-langs` may take.
const LIST_TIMEOUT: Duration = Duration::from_secs(15);
/// The most of each output file that is read.
const MAX_OUTPUT: u64 = 64 * 1024 * 1024;
/// The most words one page gives: corrupt or runaway output must not become unbounded memory.
const MAX_WORDS: usize = 100_000;
/// A word read with less confidence than this (Tesseract's 0–100) is left out: specks and
/// smudges come back as a letter or two at single-digit confidence, real words at 80 and up.
const MIN_CONFIDENCE: f32 = 20.0;
/// A small word is left out below this confidence: a mark cut off below or above its line (the
/// SARA UU of ผู้, say) comes back as a letter of its own at 20–40.
const SMALL_CONFIDENCE: f32 = 50.0;
/// Small: less tall than this share of the page's median word.
const SMALL_HEIGHT: f32 = 0.4;

/// A Tesseract program and the folder its language data is in (`None`: its own default).
#[derive(Clone, Debug, PartialEq)]
pub struct Install {
    pub program: PathBuf,
    pub tessdata: Option<PathBuf>,
    /// Tesseract's names of the languages it has data for, among [`LANGUAGES`].
    pub languages: Vec<String>,
}

impl Install {
    /// The Tesseract BMU PDF uses, found once: the program is `$PDFCRAFT_TESSERACT`, else
    /// `tesseract\tesseract.exe` beside the executable (the Windows packages), else a `tesseract` on
    /// the PATH; its data is in `$PDFCRAFT_TESSDATA`, else the first of a `tessdata` folder beside
    /// the program and the OCR models' folders ([`crate::Models::search_dirs`]) that holds data for
    /// a language in [`LANGUAGES`], else wherever the program keeps its own. `None` when there is no
    /// program, or it has data for none of [`LANGUAGES`].
    pub fn get() -> Option<&'static Install> {
        static FOUND: OnceLock<Option<Install>> = OnceLock::new();
        FOUND.get_or_init(Install::find).as_ref()
    }

    /// [`Install::get`] without the cache.
    pub fn find() -> Option<Install> {
        let configured = std::env::var_os("PDFCRAFT_TESSERACT").map(PathBuf::from);
        // An explicit setting is used or nothing is: it never falls through to a search.
        let program = match configured {
            Some(program) => program,
            None => {
                let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("tesseract").join(program_name())));
                beside.filter(|p| p.is_file()).or_else(path_search)?
            }
        };
        let tessdata = match std::env::var_os("PDFCRAFT_TESSDATA") {
            Some(dir) => Some(PathBuf::from(dir)),
            None => {
                let mut dirs: Vec<PathBuf> = program.parent().map(|d| d.join("tessdata")).into_iter().collect();
                dirs.extend(crate::Models::search_dirs());
                dirs.into_iter().find(|d| LANGUAGES.iter().any(|(_, t, _)| d.join(format!("{t}.traineddata")).is_file()))
            }
        };
        Install::at(program, tessdata)
    }

    /// The install at `program`, reading `tessdata` (or, when `None`, asking the program which
    /// languages it has), if it has data for at least one of [`LANGUAGES`].
    fn at(program: PathBuf, tessdata: Option<PathBuf>) -> Option<Install> {
        if !program.is_absolute() || !program.is_file() {
            return None;
        }
        let have: Vec<String> = match &tessdata {
            Some(dir) => LANGUAGES.iter().map(|(_, t, _)| *t).filter(|t| dir.join(format!("{t}.traineddata")).is_file()).map(String::from).collect(),
            None => {
                let listed = list_languages(&program);
                LANGUAGES.iter().map(|(_, t, _)| *t).filter(|t| listed.iter().any(|l| l == t)).map(String::from).collect()
            }
        };
        (!have.is_empty()).then_some(Install { program, tessdata, languages: have })
    }

    /// Tesseract's name for `code` (a code from [`LANGUAGES`], or a tag such as `th-TH`), when this
    /// install reads it.
    pub fn reads(&self, code: &str) -> Option<&'static str> {
        let primary = code.split(['-', '_']).next().unwrap_or(code);
        LANGUAGES.iter().find(|(c, _, _)| c.eq_ignore_ascii_case(primary)).map(|(_, t, _)| *t).filter(|t| self.languages.iter().any(|l| l == t))
    }

    /// The languages this install reads, `(code, name)`.
    pub fn offered(&self) -> Vec<(String, String)> {
        LANGUAGES.iter().filter(|(_, t, _)| self.languages.iter().any(|l| l == t)).map(|(c, _, n)| ((*c).to_string(), (*n).to_string())).collect()
    }
}

fn program_name() -> &'static str {
    if cfg!(windows) { "tesseract.exe" } else { "tesseract" }
}

/// The first `tesseract` in an absolute PATH directory (a relative entry would depend on the
/// working directory, which is no place to find a program).
fn path_search() -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).filter(|d| d.is_absolute()).map(|d| d.join(program_name())).find(|p| p.is_file())
}

/// The languages `program --list-langs` names (empty when it can't be asked).
fn list_languages(program: &Path) -> Vec<String> {
    let Ok(dir) = TempDir::new() else { return Vec::new() };
    let out = dir.path.join("langs.txt");
    let Ok(file) = std::fs::File::create(&out) else { return Vec::new() };
    let mut cmd = Command::new(program);
    cmd.arg("--list-langs").stdin(Stdio::null()).stdout(file).stderr(Stdio::null());
    if run(cmd, LIST_TIMEOUT).is_err() {
        return Vec::new();
    }
    read_capped(&out).map(|text| text.lines().skip(1).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()).unwrap_or_default()
}

/// A recogniser for one language through an [`Install`].
pub struct Tesseract {
    install: Install,
    language: &'static str,
}

impl Tesseract {
    /// The recogniser for `code`, if the install found reads it.
    pub fn new(code: &str) -> Option<Tesseract> {
        let install = Install::get()?;
        let language = install.reads(code)?;
        Some(Tesseract { install: install.clone(), language })
    }

    /// Recognise the text in an RGBA, RGB or grey image, `width` × `height` pixels.
    pub fn recognize(&self, pixels: &[u8], width: u32, height: u32) -> Result<Vec<Line>, OcrError> {
        let pgm = pgm(pixels, width, height).ok_or(OcrError::EmptyImage)?;
        let err = |what: &str, e: &dyn std::fmt::Display| OcrError::Recognize(format!("Tesseract: {what}: {e}"));
        let dir = TempDir::new().map_err(|e| err("temporary folder", &e))?;
        let image = dir.path.join("page.pgm");
        std::fs::write(&image, pgm).map_err(|e| err("writing the page image", &e))?;
        let base = dir.path.join("page");
        let log = std::fs::File::create(dir.path.join("log.txt")).map_err(|e| err("log file", &e))?;
        let mut cmd = Command::new(&self.install.program);
        cmd.arg(&image).arg(&base);
        if let Some(tessdata) = &self.install.tessdata {
            cmd.arg("--tessdata-dir").arg(tessdata);
        }
        // Set variables rather than name config files, which the tessdata folder need not hold.
        cmd.args(["-l", self.language, "--psm", "3", "-c", "tessedit_create_tsv=1", "-c", "tessedit_create_txt=1"]);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
        let status = run(cmd, TIMEOUT).map_err(|e| err("running it", &e))?;
        if !status.success() {
            let said = read_capped(&dir.path.join("log.txt")).unwrap_or_default();
            let said = said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no message").trim().to_string();
            return Err(err(&format!("it stopped with {status}"), &said));
        }
        let tsv = read_capped(&dir.path.join("page.tsv")).map_err(|e| err("reading its TSV", &e))?;
        let txt = read_capped(&dir.path.join("page.txt")).map_err(|e| err("reading its text", &e))?;
        Ok(lines_from(&tsv, &txt))
    }
}

/// Run `cmd`, stopping it after `timeout`.
fn run(mut cmd: Command, timeout: Duration) -> std::io::Result<std::process::ExitStatus> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes up while a page is read.
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn()?;
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, format!("no answer in {} s", timeout.as_secs())));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// A file's text, up to [`MAX_OUTPUT`] bytes (invalid UTF-8 replaced).
fn read_capped(path: &Path) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(MAX_OUTPUT).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// A folder of its own under the system's temporary folder, removed when dropped.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> std::io::Result<TempDir> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let base = std::env::temp_dir();
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        for _ in 0..16 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("bmu-pdf-ocr-{}-{stamp}-{n}", std::process::id()));
            // create_dir fails on an existing folder, so the folder is ours alone.
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(TempDir { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no free temporary folder name"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// The image as a binary greyscale PGM, from 4 (RGBA), 3 (RGB) or 1 (grey) bytes a pixel; `None`
/// when `pixels` is none of those sizes.
fn pgm(pixels: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let area = usize::try_from(width).ok()?.checked_mul(usize::try_from(height).ok()?).filter(|&a| a > 0)?;
    let channels = [4, 3, 1].into_iter().find(|&c| area.checked_mul(c) == Some(pixels.len()))?;
    let mut out = format!("P5\n{width} {height}\n255\n").into_bytes();
    out.reserve(area);
    if channels == 1 {
        out.extend_from_slice(pixels);
    } else {
        // ITU-R BT.601 luma, in integers: (299 R + 587 G + 114 B) / 1000.
        out.extend(pixels.chunks_exact(channels).map(|p| {
            let (r, g, b) = (u32::from(p[0]), u32::from(p[1]), u32::from(p[2]));
            u8::try_from((299 * r + 587 * g + 114 * b) / 1000).unwrap_or(u8::MAX)
        }));
    }
    Some(out)
}

/// A TSV line's place: page, block, paragraph and line numbers.
type LineId = (u32, u32, u32, u32);

/// One TSV row at word level (5): which line it is on, its box and its text.
struct Glyph<'a> {
    line: LineId,
    rect: [f32; 4],
    conf: f32,
    text: &'a str,
}

/// The word rows of Tesseract's TSV, in reading order.
fn glyphs(tsv: &str) -> Vec<Glyph<'_>> {
    let mut out = Vec::new();
    for row in tsv.lines().skip(1) {
        let f: Vec<&str> = row.split('\t').collect();
        let [level, page, block, par, line, _word, left, top, width, height, conf, text] = f.as_slice() else { continue };
        if *level != "5" || text.trim().is_empty() {
            continue;
        }
        let int = |s: &str| s.trim().parse::<u32>().ok();
        let (Some(page), Some(block), Some(par), Some(line)) = (int(page), int(block), int(par), int(line)) else { continue };
        let (Some(l), Some(t), Some(w), Some(h)) = (int(left), int(top), int(width), int(height)) else { continue };
        let conf = conf.trim().parse::<f32>().ok().filter(|c| c.is_finite()).unwrap_or(0.0);
        let (l, t) = (l as f32, t as f32);
        out.push(Glyph { line: (page, block, par, line), rect: [l, t, l + w as f32, t + h as f32], conf, text });
        if out.len() >= MAX_WORDS {
            break;
        }
    }
    out
}

/// Whether `c` is a Thai mark that sits on the letter before it (never a word's first character).
fn thai_mark(c: char) -> bool {
    matches!(c, '\u{0E31}' | '\u{0E34}'..='\u{0E3A}' | '\u{0E47}'..='\u{0E4E}')
}

/// Which glyphs start a word: the plain text from the same reading has whitespace before them.
/// `None` when the two don't agree (the text is not the glyphs' letters in order).
fn starts_from_text(glyphs: &[Glyph], txt: &str) -> Option<Vec<bool>> {
    let mut text = txt.chars().peekable();
    let mut starts = Vec::with_capacity(glyphs.len());
    for g in glyphs {
        let mut space = false;
        while text.peek().is_some_and(|c| c.is_whitespace()) {
            space = true;
            text.next();
        }
        starts.push(space);
        for want in g.text.chars() {
            if text.next()? != want {
                return None;
            }
        }
    }
    Some(starts)
}

/// Which glyphs start a word, from the gaps between them when the plain text can't say: a gap
/// wider than a quarter of the line's median glyph height.
fn starts_from_gaps(glyphs: &[Glyph]) -> Vec<bool> {
    let mut starts = Vec::with_capacity(glyphs.len());
    let mut i = 0;
    while i < glyphs.len() {
        let line = glyphs.get(i).map(|g| g.line);
        let end = glyphs.iter().skip(i).position(|g| Some(g.line) != line).map_or(glyphs.len(), |n| i + n);
        let mut heights: Vec<f32> = glyphs.get(i..end).unwrap_or_default().iter().map(|g| g.rect[3] - g.rect[1]).collect();
        heights.sort_by(f32::total_cmp);
        let gap = 0.25 * heights.get(heights.len() / 2).copied().unwrap_or(0.0);
        let mut right = f32::NEG_INFINITY;
        for g in glyphs.get(i..end).unwrap_or_default() {
            starts.push(g.rect[0] - right > gap);
            right = right.max(g.rect[2]);
        }
        i = end;
    }
    starts
}

/// SARA AM as the one character: Tesseract writes NIKHAHIT then SARA AA (with a tone mark between
/// them when the word has one), which search and copy would not find as "ำ".
pub fn compose_sara_am(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let next = chars.get(i + 1).copied();
        let after = chars.get(i + 2).copied();
        match (c, next, after) {
            ('\u{0E4D}', Some('\u{0E32}'), _) => {
                out.push('\u{0E33}');
                i += 2;
            }
            ('\u{0E4D}', Some(tone @ '\u{0E48}'..='\u{0E4B}'), Some('\u{0E32}')) => {
                out.push(tone);
                out.push('\u{0E33}');
                i += 3;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// The lines and words of a reading, from Tesseract's TSV and the plain text it wrote with it:
/// glyphs joined into words (with the union of their boxes), SARA AM composed, and words read with
/// less than [`MIN_CONFIDENCE`] left out.
pub fn lines_from(tsv: &str, txt: &str) -> Vec<Line> {
    /// A word being put together from glyphs.
    struct Pending {
        line: LineId,
        text: String,
        rect: [f32; 4],
        conf_sum: f32,
        glyphs: u32,
    }
    let glyphs = glyphs(tsv);
    let starts = starts_from_text(&glyphs, txt).unwrap_or_else(|| starts_from_gaps(&glyphs));
    let mut words: Vec<Pending> = Vec::new();
    for (g, start) in glyphs.iter().zip(starts) {
        let joins = words.last().is_some_and(|w| w.line == g.line) && (!start || g.text.chars().next().is_some_and(thai_mark));
        match words.last_mut() {
            Some(w) if joins => {
                w.text.push_str(g.text);
                w.rect = [w.rect[0].min(g.rect[0]), w.rect[1].min(g.rect[1]), w.rect[2].max(g.rect[2]), w.rect[3].max(g.rect[3])];
                w.conf_sum += g.conf;
                w.glyphs = w.glyphs.saturating_add(1);
            }
            _ => words.push(Pending { line: g.line, text: g.text.to_string(), rect: g.rect, conf_sum: g.conf, glyphs: 1 }),
        }
    }
    let mut heights: Vec<f32> = words.iter().map(|w| w.rect[3] - w.rect[1]).filter(|h| h.is_finite()).collect();
    heights.sort_by(f32::total_cmp);
    let small = SMALL_HEIGHT * heights.get(heights.len() / 2).copied().unwrap_or(0.0);
    let mut lines: Vec<(LineId, Line)> = Vec::new();
    for w in words {
        let mean = w.conf_sum / w.glyphs.max(1) as f32;
        let text = compose_sara_am(w.text.trim());
        let speck = mean < SMALL_CONFIDENCE && w.rect[3] - w.rect[1] < small;
        if !mean.is_finite() || mean < MIN_CONFIDENCE || speck || text.is_empty() {
            continue;
        }
        let word = Word { text, rect: w.rect };
        match lines.last_mut() {
            Some((l, line)) if *l == w.line => line.words.push(word),
            _ => lines.push((w.line, Line { words: vec![word] })),
        }
    }
    lines.into_iter().map(|(_, l)| l).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n";

    fn row(line: u32, word: u32, left: u32, width: u32, conf: f32, text: &str) -> String {
        format!("5\t1\t1\t1\t{line}\t{word}\t{left}\t100\t{width}\t40\t{conf}\t{text}\n")
    }

    /// Tesseract's TSV of "ประจำ เดือน" as `tha` gives it: a word per letter or mark, with SARA AM
    /// as NIKHAHIT then SARA AA.
    fn thai_tsv() -> String {
        let mut tsv = HEADER.to_string();
        tsv += "4\t1\t1\t1\t1\t0\t10\t100\t300\t40\t-1\t\n";
        let glyphs =
            [("ป", 10), ("ร", 30), ("ะ", 50), ("จ", 70), ("\u{0E4D}", 85), ("า", 90), ("เ", 160), ("ด", 180), ("ื", 182), ("อ", 200), ("น", 220)];
        for (i, (t, x)) in glyphs.iter().enumerate() {
            tsv += &row(1, i as u32 + 1, *x, 18, 93.0, t);
        }
        tsv
    }

    #[test]
    fn thai_letters_become_words_split_where_the_text_has_spaces() {
        let lines = lines_from(&thai_tsv(), "ประจ\u{0E4D}า เดือน\n\n\u{000C}");
        assert_eq!(lines.len(), 1);
        let words: Vec<&str> = lines[0].words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(words, ["ประจำ", "เดือน"]);
        // A word's box covers all of its letters.
        assert_eq!(lines[0].words[0].rect, [10.0, 100.0, 108.0, 140.0]);
        assert_eq!(lines[0].words[1].rect, [160.0, 100.0, 238.0, 140.0]);
    }

    #[test]
    fn without_matching_text_words_split_at_wide_gaps() {
        let lines = lines_from(&thai_tsv(), "something else");
        let words: Vec<&str> = lines[0].words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(words, ["ประจำ", "เดือน"]);
    }

    #[test]
    fn a_mark_never_starts_a_word() {
        // Even when the text puts a space before it.
        let mut tsv = HEADER.to_string();
        tsv += &row(1, 1, 10, 18, 90.0, "น");
        tsv += &row(1, 2, 60, 18, 90.0, "\u{0E49}");
        let lines = lines_from(&tsv, "น \u{0E49}");
        assert_eq!(lines[0].words.len(), 1);
        assert_eq!(lines[0].words[0].text, "น\u{0E49}");
    }

    #[test]
    fn sara_am_is_composed() {
        assert_eq!(compose_sara_am("ประจ\u{0E4D}า"), "ประจำ");
        // น้ำ as Tesseract may give it: NIKHAHIT, the tone mark, then SARA AA.
        assert_eq!(compose_sara_am("น\u{0E4D}\u{0E49}า"), "น\u{0E49}ำ");
        assert_eq!(compose_sara_am("น\u{0E49}\u{0E4D}า"), "น\u{0E49}ำ");
        // A lone NIKHAHIT and other text are left as they are.
        assert_eq!(compose_sara_am("\u{0E4D}"), "\u{0E4D}");
        assert_eq!(compose_sara_am("abc ๑๒"), "abc ๑๒");
    }

    #[test]
    fn specks_read_with_little_confidence_are_left_out() {
        let mut tsv = thai_tsv();
        tsv += &row(2, 1, 400, 10, 6.3, "ข่");
        let lines = lines_from(&tsv, "ประจ\u{0E4D}า เดือน\n\nข่\n");
        assert_eq!(lines.len(), 1, "{lines:?}");
    }

    #[test]
    fn a_small_mark_cut_off_its_line_is_left_out() {
        // The SARA UU of ผู้, cut off below its line and read as "ข่" at 28: a box a quarter as
        // tall as the words. A small word read with confidence stays (a full stop, say).
        let mut tsv = thai_tsv();
        tsv += "5\t1\t2\t1\t1\t1\t448\t146\t15\t11\t28.3\tข่\n";
        tsv += "5\t1\t3\t1\t1\t1\t500\t146\t8\t8\t91.0\t.\n";
        let lines = lines_from(&tsv, "ประจ\u{0E4D}า เดือน\n\nข่\n\n.\n");
        let text: Vec<String> = lines.iter().map(Line::text).collect();
        assert_eq!(text, ["ประจำ เดือน", "."]);
    }

    #[test]
    fn lines_follow_the_tsv() {
        let mut tsv = HEADER.to_string();
        tsv += &row(1, 1, 10, 30, 95.0, "1,234.50");
        tsv += &row(1, 2, 60, 30, 95.0, "บาท");
        tsv += &row(2, 1, 10, 30, 95.0, "ok");
        let lines = lines_from(&tsv, "1,234.50 บาท\nok\n");
        let text: Vec<String> = lines.iter().map(Line::text).collect();
        assert_eq!(text, ["1,234.50 บาท", "ok"]);
    }

    #[test]
    fn malformed_output_gives_no_words_and_no_panic() {
        for tsv in ["", "garbage", "5\t1", "5\tx\t1\t1\t1\t1\t0\t0\t9\t9\t90\tก\n", &format!("{HEADER}5\t1\t1\t1\t1\t1\t-5\t0\t9\t9\tNaN\tก\n")] {
            let _ = lines_from(tsv, "ก");
        }
        assert!(lines_from(HEADER, "").is_empty());
    }

    #[test]
    fn pgm_takes_rgba_rgb_and_grey() {
        let rgba = [255, 0, 0, 255, 0, 0, 255, 255];
        let out = pgm(&rgba, 2, 1).unwrap();
        assert_eq!(out, b"P5\n2 1\n255\n\x4c\x1d");
        assert_eq!(pgm(&[1, 2, 3], 1, 1).unwrap().last(), Some(&1));
        assert_eq!(pgm(&[7, 8], 2, 1).unwrap(), b"P5\n2 1\n255\n\x07\x08");
        assert!(pgm(&[1, 2, 3, 4, 5], 2, 1).is_none());
        assert!(pgm(&[], 0, 0).is_none());
    }

    #[test]
    fn the_thai_data_file_is_the_one_attributed() {
        let tha = LANGUAGES.iter().find(|(code, _, _)| *code == "th").map(|(_, t, _)| *t);
        assert_eq!(tha.map(|t| format!("{t}.traineddata")).as_deref(), Some(crate::THAI_DATA));
    }

    #[test]
    fn tags_and_codes_map_to_tesseract_names() {
        let install = Install { program: PathBuf::from("/t"), tessdata: None, languages: vec!["tha".into()] };
        assert_eq!(install.reads("th"), Some("tha"));
        assert_eq!(install.reads("th-TH"), Some("tha"));
        assert_eq!(install.reads("TH"), Some("tha"));
        assert_eq!(install.reads("en"), None);
        assert_eq!(install.offered(), [("th".to_string(), "ไทย".to_string())]);
        let none = Install { languages: Vec::new(), ..install };
        assert_eq!(none.reads("th"), None);
    }
}
