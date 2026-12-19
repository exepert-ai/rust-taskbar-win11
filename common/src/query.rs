//! The search language shared by Start, the search card (rs-launcher) and the index service (rs --serve): what can be
//! typed, how a file name matches it, and the line a query travels in to the service.
//!
//! Typed, space separated (all must match):
//! - `word`: in the name, best as the whole name, then at its start, then at the start of a word in it, then as the
//!   word initials ("vsc" for Visual Studio Code). Words of one or two letters match at a word start only, unless that
//!   finds nothing (`Query::strict`), so "ic" no longer finds "music".
//! - `"two words"`: exactly that, anywhere. `-word` or `!word`: not in the name. `a|b`: either. `*` and `?`: the
//!   whole name, as in Explorer (`*.pdf`, `IC*`).
//! - `folder\name`: the last part is the name; each part before it is in a folder above, in order (`akmal\ic`).
//!   `C:\Projects\` (ending in `\`): under that folder.
//! - `ext:pdf;docx`, `kind:doc|pic|video|audio|archive|code|app|font|3d`, `file:`, `folder:`, `in:downloads` (or
//!   documents, desktop, pictures, videos, music, home, or a path), `size:>100mb` (`<1kb`, `10mb..1gb`, `empty`, `tiny`,
//!   `small`, `medium`, `large`, `huge`, `gigantic`), `dm:today` (`yesterday`, `week`, `month`, `year`, `7d`, `2w`,
//!   `3m`, `1y`, `2026`, `2026-11`, `2026-11-05`, `a..b`, `>2026-01-01`), `sort:new|old|big|small|name`,
//!   `content:"text"` (inside documents, through Windows Search; Start only).
//!
//! The ideas of match classes before usage, distinct-name prefilters and Everything-style filters come from studying
//! rustyfiles (MIT) and Arke; this code is our own.

/// How well a name matches one term, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    Exact,
    Prefix,
    WordStart,
    Initials,
    Inside,
}

/// One way a term may match, already folded to lower case.
#[derive(Clone, Debug, PartialEq)]
pub enum Pat {
    Word(String),
    Phrase(String),
    Glob(String),
}

/// A term: any of its patterns (`a|b`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Term {
    pub alts: Vec<Pat>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum What {
    #[default]
    Any,
    Files,
    Folders,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Best,
    New,
    Old,
    Big,
    Small,
    Name,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Query {
    pub terms: Vec<Term>,
    pub not: Vec<Term>,
    pub ext: Vec<String>,
    pub not_ext: Vec<String>,
    pub what: What,
    /// Folders the result is under: as typed until `resolve_in`, then absolute, lower case, ending in `\`.
    pub within: Vec<String>,
    /// Terms for folders above the name, outermost first (`akmal\ic`: [akmal]).
    pub path: Vec<Term>,
    /// Bytes, both ends included.
    pub size: Option<(u64, u64)>,
    /// Modified, unix seconds, from included, to excluded.
    pub modified: Option<(u64, u64)>,
    pub sort: Sort,
    /// Words to find inside documents (Windows Search).
    pub content: Vec<String>,
    /// Short words only at a word start (true unless that found nothing).
    pub strict: bool,
}

/// "Now" for `dm:`: unix seconds and the local time's offset from UTC, in seconds.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    pub unix: u64,
    pub offset: i64,
}

// ---------- folding and words ----------

/// Lower case, one char for one char (what matching compares).
pub fn fold(s: &str) -> String {
    s.chars().map(fold_char).collect()
}

fn fold_char(c: char) -> char {
    if c.is_ascii() { c.to_ascii_lowercase() } else { c.to_lowercase().next().unwrap_or(c) }
}

/// A word starts at `i` of `name` (its chars): the first char, after a char that is not a letter or digit, a capital
/// after a small letter (camelCase), or where letters and digits meet.
fn boundary(prev: Option<char>, cur: char) -> bool {
    match prev {
        None => true,
        Some(p) if !p.is_alphanumeric() => true,
        Some(p) => (p.is_lowercase() && cur.is_uppercase()) || (p.is_numeric() != cur.is_numeric() && cur.is_alphanumeric()),
    }
}

/// Bits for the letters and digits in `s` (a name passes a query only if it has all of the query's).
pub fn mask(s: &str) -> u32 {
    let mut m = 0u32;
    for c in s.chars() {
        let c = fold_char(c);
        m |= match c {
            'a'..='z' => 1 << (c as u32 - 'a' as u32),
            '0'..='9' => 1 << 26,
            c if c.is_alphanumeric() => 1 << 27,
            _ => 0,
        };
    }
    m
}

// ---------- matching one pattern ----------

/// How `name` matches `pat`; `strict`: a word of one or two letters only at a word start.
pub fn class(name: &str, pat: &Pat, strict: bool) -> Option<Class> {
    match pat {
        Pat::Glob(g) => glob(&fold(name), g).then_some(Class::Exact),
        Pat::Word(t) => word_class(name, t, strict && t.chars().count() <= 2, true),
        Pat::Phrase(t) => word_class(name, t, false, false),
    }
}

/// The best place `t` (folded) is in `name`. `short_strict`: not inside a word. `initials`: may match the initials.
fn word_class(name: &str, t: &str, short_strict: bool, initials: bool) -> Option<Class> {
    if t.is_empty() {
        return Some(Class::Exact);
    }
    if name.is_ascii() && t.is_ascii() {
        return word_class_ascii(name.as_bytes(), t.as_bytes(), short_strict, initials);
    }
    let orig: Vec<char> = name.chars().collect();
    let low: Vec<char> = orig.iter().map(|&c| fold_char(c)).collect();
    let tv: Vec<char> = t.chars().collect();
    let stem = low.iter().rposition(|&c| c == '.').filter(|&p| p > 0).unwrap_or(low.len());
    if low == tv || low[..stem] == tv[..] {
        return Some(Class::Exact);
    }
    let mut best: Option<Class> = None;
    if tv.len() <= low.len() {
        for i in 0..=low.len() - tv.len() {
            if low[i..i + tv.len()] == tv[..] {
                let c = if i == 0 { Class::Prefix } else if boundary(Some(orig[i - 1]), orig[i]) { Class::WordStart } else { Class::Inside };
                best = Some(best.map_or(c, |b| b.min(c)));
                if c == Class::Prefix {
                    break;
                }
            }
        }
    }
    if best.is_none_or(|b| b > Class::Initials) && initials && tv.len() >= 2 && tv.iter().all(|c| c.is_alphanumeric()) {
        let ini: Vec<char> = (0..orig.len()).filter(|&i| orig[i].is_alphanumeric() && boundary(i.checked_sub(1).map(|j| orig[j]), orig[i])).map(|i| low[i]).collect();
        if ini.starts_with(&tv) {
            best = Some(Class::Initials);
        }
    }
    best.filter(|&b| !(short_strict && b == Class::Inside))
}

fn word_class_ascii(h: &[u8], t: &[u8], short_strict: bool, initials: bool) -> Option<Class> {
    let eq = |a: &[u8]| a.len() == t.len() && a.iter().zip(t).all(|(x, y)| x.to_ascii_lowercase() == *y);
    let stem = h.iter().rposition(|&c| c == b'.').filter(|&p| p > 0).unwrap_or(h.len());
    if eq(h) || eq(&h[..stem]) {
        return Some(Class::Exact);
    }
    let bnd = |i: usize| i == 0 || boundary_ascii(h[i - 1], h[i]);
    let mut best: Option<Class> = None;
    if t.len() <= h.len() {
        'at: for i in 0..=h.len() - t.len() {
            if h[i].to_ascii_lowercase() != t[0] {
                continue;
            }
            for j in 1..t.len() {
                if h[i + j].to_ascii_lowercase() != t[j] {
                    continue 'at;
                }
            }
            let c = if i == 0 { Class::Prefix } else if bnd(i) { Class::WordStart } else { Class::Inside };
            best = Some(best.map_or(c, |b| b.min(c)));
            if c <= Class::WordStart {
                break; // a prefix is found first; a word start beats anything after it
            }
        }
    }
    if best.is_none_or(|b| b > Class::Initials) && initials && t.len() >= 2 && t.iter().all(u8::is_ascii_alphanumeric) {
        let mut k = 0;
        for i in 0..h.len() {
            if h[i].is_ascii_alphanumeric() && bnd(i) {
                if h[i].to_ascii_lowercase() != t[k] {
                    break;
                }
                k += 1;
                if k == t.len() {
                    best = Some(Class::Initials);
                    break;
                }
            }
        }
    }
    best.filter(|&b| !(short_strict && b == Class::Inside))
}

fn boundary_ascii(p: u8, c: u8) -> bool {
    !p.is_ascii_alphanumeric() || (p.is_ascii_lowercase() && c.is_ascii_uppercase()) || (p.is_ascii_digit() != c.is_ascii_digit() && c.is_ascii_alphanumeric())
}

/// Explorer's wildcards over a whole folded name: `*` any run, `?` one char.
pub fn glob(name: &str, pat: &str) -> bool {
    let (n, p): (Vec<char>, Vec<char>) = (name.chars().collect(), pat.chars().collect());
    let (mut i, mut j, mut star, mut mark) = (0, 0, None, 0);
    while i < n.len() {
        if j < p.len() && (p[j] == '?' || p[j] == n[i]) {
            i += 1;
            j += 1;
        } else if j < p.len() && p[j] == '*' {
            star = Some(j);
            mark = i;
            j += 1;
        } else if let Some(s) = star {
            j = s + 1;
            mark += 1;
            i = mark;
        } else {
            return false;
        }
    }
    p[j..].iter().all(|&c| c == '*')
}

// ---------- a whole name against a query ----------

/// How a name matches a query's terms: compared as a number, smaller is better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NameScore {
    /// The worst class among the terms: a name is as good as its weakest word.
    pub worst: Class,
    /// The words come in the typed order, side by side ("IC AKMAL ALIF" for "ic akmal"): false sorts first.
    pub apart: bool,
    /// Words that matched only the start of a longer word ("code" in "codex"): fewer sorts first.
    pub partial: u8,
    /// All classes added up.
    pub sum: u8,
}

impl NameScore {
    /// One number, smaller is better (what the service sends; the place and the date come after it).
    pub fn key(self) -> u32 {
        (self.worst as u32) << 12 | (self.apart as u32) << 11 | (self.partial.min(7) as u32) << 8 | self.sum as u32
    }
}

/// `t` (folded) is a whole word of `name`: it starts a word and the word ends with it ("code" in "Visual_Studio_Code",
/// not in "codex").
fn whole_word(name: &str, t: &str) -> bool {
    if t.is_empty() {
        return true;
    }
    if name.is_ascii() && t.is_ascii() {
        let (h, n) = (name.as_bytes(), t.as_bytes());
        if n.len() > h.len() {
            return false;
        }
        return (0..=h.len() - n.len()).any(|i| {
            h[i..i + n.len()].iter().zip(n).all(|(a, b)| a.to_ascii_lowercase() == *b)
                && (i == 0 || boundary_ascii(h[i - 1], h[i]))
                && (i + n.len() == h.len() || !h[i + n.len()].is_ascii_alphanumeric() || boundary_ascii(h[i + n.len() - 1], h[i + n.len()]))
        });
    }
    let orig: Vec<char> = name.chars().collect();
    let low: Vec<char> = orig.iter().map(|&c| fold_char(c)).collect();
    let tv: Vec<char> = t.chars().collect();
    tv.len() <= low.len()
        && (0..=low.len() - tv.len()).any(|i| {
            let end = i + tv.len();
            low[i..end] == tv[..] && boundary(i.checked_sub(1).map(|j| orig[j]), orig[i]) && (end == orig.len() || !orig[end].is_alphanumeric() || boundary(Some(orig[end - 1]), orig[end]))
        })
}

/// A query made ready to test many names: its letters' mask and folded words.
pub struct Matcher<'a> {
    pub q: &'a Query,
    pub need: u32,
    phrase: Vec<String>, // the single-word terms, in order, for the side-by-side test
}

impl<'a> Matcher<'a> {
    pub fn new(q: &'a Query) -> Self {
        let mut need = 0;
        for t in &q.terms {
            if let [Pat::Word(w) | Pat::Phrase(w)] = t.alts.as_slice() {
                need |= mask(w);
            }
        }
        let phrase = q.terms.iter().filter_map(|t| if let [Pat::Word(w)] = t.alts.as_slice() { Some(w.clone()) } else { None }).collect();
        Matcher { q, need, phrase }
    }

    /// How `name` matches every term and none of the excluded ones (None: it does not). `m`: the name's mask, when kept.
    pub fn name(&self, name: &str, m: Option<u32>) -> Option<NameScore> {
        if m.unwrap_or_else(|| mask(name)) & self.need != self.need {
            return None;
        }
        let (mut worst, mut sum, mut partial) = (Class::Exact, 0u8, 0u8);
        for t in &self.q.terms {
            let c = t.alts.iter().filter_map(|p| class(name, p, self.q.strict)).min()?;
            worst = worst.max(c);
            sum = sum.saturating_add(c as u8);
            let whole = c == Class::Exact || t.alts.iter().any(|p| match p {
                Pat::Word(w) | Pat::Phrase(w) => whole_word(name, w),
                Pat::Glob(_) => true,
            });
            partial += !whole as u8;
        }
        if self.q.not.iter().any(|t| t.alts.iter().any(|p| class(name, p, false).is_some())) {
            return None;
        }
        let apart = self.phrase.len() >= 2 && self.phrase.len() == self.q.terms.len() && !side_by_side(name, &self.phrase);
        Some(NameScore { worst, apart, partial, sum })
    }
}

/// The words come in order at word starts, with only separators between them.
fn side_by_side(name: &str, words: &[String]) -> bool {
    let orig: Vec<char> = name.chars().collect();
    let low: Vec<char> = orig.iter().map(|&c| fold_char(c)).collect();
    let ws: Vec<Vec<char>> = words.iter().map(|w| w.chars().collect()).collect();
    let at = |i: usize, w: &[char]| i + w.len() <= low.len() && low[i..i + w.len()] == *w;
    (0..low.len()).any(|start| {
        if !boundary(start.checked_sub(1).map(|j| orig[j]), orig[start]) || !at(start, &ws[0]) {
            return false;
        }
        let mut j = start + ws[0].len();
        for w in &ws[1..] {
            let skip = j;
            while j < low.len() && !low[j].is_alphanumeric() {
                j += 1;
            }
            if j == skip || !at(j, w) {
                return false; // nothing between them is one word, not two side by side
            }
            j += w.len();
        }
        true
    })
}

/// The extension of a name, folded ("" for none).
pub fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(p) if p > 0 && p + 1 < name.len() => fold(&name[p + 1..]),
        _ => String::new(),
    }
}

impl Query {
    /// Whether a name's extension and kind pass the extension filters (a folder passes `ext:` only when it is asked
    /// for: folders have none).
    pub fn ext_ok(&self, name: &str, dir: bool) -> bool {
        if self.ext.is_empty() && self.not_ext.is_empty() {
            return true;
        }
        let e = if dir { String::new() } else { ext_of(name) };
        (self.ext.is_empty() || self.ext.contains(&e)) && !self.not_ext.contains(&e)
    }

    pub fn what_ok(&self, dir: bool) -> bool {
        match self.what {
            What::Any => true,
            What::Files => !dir,
            What::Folders => dir,
        }
    }

    pub fn size_ok(&self, size: u64) -> bool {
        self.size.is_none_or(|(lo, hi)| size >= lo && size <= hi)
    }

    pub fn modified_ok(&self, unix: u64) -> bool {
        self.modified.is_none_or(|(from, to)| unix >= from && unix < to)
    }

    /// Nothing to match a name with: no words, patterns or filters (an empty search).
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty() && self.ext.is_empty() && self.path.is_empty() && self.within.is_empty() && self.size.is_none() && self.modified.is_none() && self.what == What::Any && self.content.is_empty()
    }

    /// Whether the service has anything to look for (content alone is Windows Search's).
    pub fn wants_names(&self) -> bool {
        !(self.terms.is_empty() && self.ext.is_empty() && self.path.is_empty() && self.within.is_empty() && self.size.is_none() && self.modified.is_none() && self.what == What::Any)
    }
}

/// Whether the folder names above a hit (`folders`, outermost first) hold the query's path terms in order.
pub fn path_ok(q: &Query, folders: &[&str]) -> bool {
    let mut k = 0;
    for f in folders {
        if k == q.path.len() {
            break;
        }
        if q.path[k].alts.iter().any(|p| class(f, p, true).is_some()) {
            k += 1;
        }
    }
    k == q.path.len()
}

/// Whether a full path (folded or not) is under one of the query's folders.
pub fn within_ok(q: &Query, path: &str) -> bool {
    q.within.is_empty() || {
        let p = fold(path);
        q.within.iter().any(|w| p.starts_with(w.as_str()))
    }
}

// ---------- where a file is ----------

/// How a place ranks results, best first: the user's own folders, ordinary ones, the system's, then tool and cache
/// folders nobody looks for files in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Place {
    Mine,
    #[default]
    Plain,
    System,
    Junk,
}

/// Where a folder's walk from the root stands (`Place` plus where in `\Users` it is).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Walk {
    #[default]
    Root,
    Users,
    Profile,
    In(Place),
}

impl Walk {
    pub fn place(self) -> Place {
        match self {
            Walk::In(p) => p,
            _ => Place::Plain,
        }
    }

    /// The walk one folder deeper, into `name`.
    pub fn enter(self, name: &str) -> Walk {
        let n = fold(name);
        if JUNK.contains(&n.as_str()) {
            return Walk::In(Place::Junk);
        }
        match self {
            Walk::Root => match n.as_str() {
                "users" => Walk::Users,
                "windows" | "program files" | "program files (x86)" | "programdata" | "recovery" | "msocache" | "perflogs" => Walk::In(Place::System),
                _ => Walk::In(Place::Plain),
            },
            Walk::Users => Walk::Profile,
            Walk::Profile => match n.as_str() {
                "desktop" | "documents" | "downloads" | "pictures" | "videos" | "music" | "3d objects" | "favorites" => Walk::In(Place::Mine),
                _ if n.starts_with("onedrive") => Walk::In(Place::Mine),
                "appdata" => Walk::In(Place::System),
                _ if n.starts_with('.') => Walk::In(Place::System), // .cargo, .vscode, .npm: tools' own
                _ => Walk::In(Place::Plain),
            },
            Walk::In(p) => Walk::In(p),
        }
    }
}

/// Folders of tools, caches and the system's stores: what is in them ranks last.
pub const JUNK: &[&str] = &[
    "node_modules", ".git", ".svn", ".hg", "target", "__pycache__", ".cache", "cache", "caches", "temp", "tmp", ".pnpm-store", ".yarn",
    ".gradle", ".m2", ".nuget", "bower_components", ".next", ".nuxt", ".venv", "venv", "site-packages", "winsxs", "windowsapps",
    "installer", "prefetch", "crashdumps", "$recycle.bin", "system volume information", "$windows.~bt", "$windows.~ws", "servicing",
    "softwaredistribution", "driverstore",
];

/// The place of a path (`C:\a\b\file`): its folders walked from the root.
pub fn place_of(path: &str) -> Place {
    let mut parts = path.split('\\').filter(|p| !p.is_empty());
    parts.next(); // the drive
    let parts: Vec<&str> = parts.collect();
    let mut w = Walk::Root;
    for p in &parts[..parts.len().saturating_sub(1)] {
        w = w.enter(p);
    }
    w.place()
}

// ---------- kinds ----------

/// The extensions of a `kind:` (None for an unknown kind).
pub fn kind_exts(kind: &str) -> Option<&'static [&'static str]> {
    let exts: &'static [&'static str] = match fold(kind).as_str() {
        "doc" | "docs" | "document" | "documents" => &["pdf", "doc", "docx", "odt", "rtf", "txt", "md", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp", "epub", "tex", "pages", "key", "numbers"],
        "pic" | "pics" | "picture" | "pictures" | "image" | "images" | "photo" | "photos" => &["jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "heif", "tif", "tiff", "svg", "ico", "raw", "cr2", "cr3", "nef", "arw", "dng", "psd", "ai", "avif", "jxl"],
        "video" | "videos" | "movie" | "movies" => &["mp4", "mkv", "mov", "avi", "wmv", "webm", "m4v", "flv", "mpg", "mpeg", "3gp", "mts", "m2ts"] /* not .ts: TypeScript fills node_modules with millions */,
        "audio" | "music" | "sound" => &["mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "wma", "aiff", "aif", "alac", "mid", "midi"],
        "archive" | "archives" | "zip" => &["zip", "rar", "7z", "tar", "gz", "bz2", "xz", "zst", "iso", "cab", "tgz", "img", "dmg"],
        "code" | "source" => &["rs", "c", "h", "cpp", "hpp", "cc", "cs", "go", "py", "js", "mjs", "ts", "tsx", "jsx", "java", "kt", "swift", "rb", "php", "lua", "sh", "ps1", "json", "toml", "yaml", "yml", "xml", "html", "css", "scss", "sql", "zig", "vue", "svelte"],
        "app" | "apps" | "program" | "programs" | "exe" => &["exe", "lnk", "msi", "appx", "msix", "bat", "cmd", "com", "appref-ms"],
        "font" | "fonts" => &["ttf", "otf", "woff", "woff2", "fon", "ttc"],
        "3d" | "model" | "models" => &["stl", "obj", "fbx", "blend", "gltf", "glb", "3mf", "step", "stp", "gcode", "ply", "dae"],
        _ => return None,
    };
    Some(exts)
}

// ---------- sizes and dates ----------

/// `100mb`, `1.5gb`, `512` (bytes): 1024-based.
pub fn parse_bytes(s: &str) -> Option<u64> {
    let s = fold(s.trim());
    let split = s.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(s.len());
    let (num, unit) = s.split_at(split);
    let n: f64 = num.parse().ok()?;
    let mul = match unit.trim() {
        "" | "b" => 1.0,
        "k" | "kb" => 1024.0,
        "m" | "mb" => 1048576.0,
        "g" | "gb" => 1073741824.0,
        "t" | "tb" => 1099511627776.0,
        _ => return None,
    };
    Some((n * mul) as u64)
}

/// `size:` values: `>x`, `>=x`, `<x`, `<=x`, `x..y`, `x` (at least x) or a named size (Everything's: tiny is up to 10 KB).
pub fn parse_size(v: &str) -> Option<(u64, u64)> {
    const K: u64 = 1024;
    let v = fold(v.trim());
    Some(match v.as_str() {
        "empty" => (0, 0),
        "tiny" => (0, 10 * K),
        "small" => (10 * K + 1, 100 * K),
        "medium" => (100 * K + 1, K * K),
        "large" => (K * K + 1, 16 * K * K),
        "huge" => (16 * K * K + 1, 128 * K * K),
        "gigantic" => (128 * K * K + 1, u64::MAX),
        _ => {
            if let Some((a, b)) = v.split_once("..") {
                (if a.is_empty() { 0 } else { parse_bytes(a)? }, if b.is_empty() { u64::MAX } else { parse_bytes(b)? })
            } else if let Some(x) = v.strip_prefix(">=") {
                (parse_bytes(x)?, u64::MAX)
            } else if let Some(x) = v.strip_prefix('>') {
                (parse_bytes(x)?.saturating_add(1), u64::MAX)
            } else if let Some(x) = v.strip_prefix("<=") {
                (0, parse_bytes(x)?)
            } else if let Some(x) = v.strip_prefix('<') {
                (0, parse_bytes(x)?.saturating_sub(1))
            } else {
                (parse_bytes(&v)?, u64::MAX)
            }
        }
    })
}

/// Days since 1970-01-01 of a date (proleptic Gregorian).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The date of a day since 1970-01-01: (year, month, day).
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

/// `dm:` values as [from, to) unix seconds, in local days.
pub fn parse_date(v: &str, now: Now) -> Option<(u64, u64)> {
    let v = fold(v.trim());
    let local_day = (now.unix as i64 + now.offset).div_euclid(86400);
    let day_start = |d: i64| (d * 86400 - now.offset).max(0) as u64;
    let end = u64::MAX;
    // one point in time: a date, a month, a year
    let span = |s: &str| -> Option<(u64, u64)> {
        let parts: Vec<&str> = s.split('-').collect();
        let y: i64 = parts.first()?.parse().ok().filter(|y| (1970..=2200).contains(y))?;
        match parts.len() {
            1 => Some((day_start(days_from_civil(y, 1, 1)), day_start(days_from_civil(y + 1, 1, 1)))),
            2 => {
                let m: u32 = parts[1].parse().ok().filter(|m| (1..=12).contains(m))?;
                let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                Some((day_start(days_from_civil(y, m, 1)), day_start(days_from_civil(ny, nm, 1))))
            }
            3 => {
                let m: u32 = parts[1].parse().ok().filter(|m| (1..=12).contains(m))?;
                let d: u32 = parts[2].parse().ok().filter(|d| (1..=31).contains(d))?;
                let day = days_from_civil(y, m, d);
                Some((day_start(day), day_start(day + 1)))
            }
            _ => None,
        }
    };
    let (y, m, _) = civil_from_days(local_day);
    let weekday = (local_day + 3).rem_euclid(7); // 1970-01-01 was a Thursday: Monday is 0
    Some(match v.as_str() {
        "today" => (day_start(local_day), end),
        "yesterday" => (day_start(local_day - 1), day_start(local_day)),
        "week" | "thisweek" => (day_start(local_day - weekday), end),
        "month" | "thismonth" => (day_start(days_from_civil(y, m, 1)), end),
        "year" | "thisyear" => (day_start(days_from_civil(y, 1, 1)), end),
        _ => {
            if let Some((a, b)) = v.split_once("..") {
                (if a.is_empty() { 0 } else { span(a)?.0 }, if b.is_empty() { end } else { span(b)?.1 })
            } else if let Some(x) = v.strip_prefix(">=").or_else(|| v.strip_prefix('>')) {
                (span(x)?.0, end)
            } else if let Some(x) = v.strip_prefix("<=").or_else(|| v.strip_prefix('<')) {
                (0, span(x)?.1)
            } else if let Some(n) = v.strip_suffix('d').and_then(|n| n.parse::<i64>().ok()) {
                (day_start(local_day - n + 1), end)
            } else if let Some(n) = v.strip_suffix('w').and_then(|n| n.parse::<i64>().ok()) {
                (day_start(local_day - 7 * n + 1), end)
            } else if let Some(n) = v.strip_suffix('m').and_then(|n| n.parse::<i64>().ok()) {
                (day_start(local_day - 30 * n + 1), end)
            } else if let Some(n) = v.strip_suffix('y').and_then(|n| n.parse::<i64>().ok()) {
                (day_start(local_day - 365 * n + 1), end)
            } else {
                span(&v)?
            }
        }
    })
}

// ---------- parsing what was typed ----------

/// The typed text split at spaces, a quoted part kept whole (`content:"two words"`, `-"a b"`).
fn tokens(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted) = (Vec::new(), String::new(), false);
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                cur.push(c);
            }
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn unquote(s: &str) -> (&str, bool) {
    match s.strip_prefix('"') {
        Some(r) => (r.strip_suffix('"').unwrap_or(r), true),
        None => (s, false),
    }
}

/// One typed word as a term: `a|b` alternatives, quotes, wildcards.
fn term(s: &str) -> Option<Term> {
    let alts: Vec<Pat> = s
        .split('|')
        .filter_map(|a| {
            let (a, quoted) = unquote(a);
            let a = fold(a);
            if a.is_empty() {
                None
            } else if quoted {
                Some(Pat::Phrase(a))
            } else if a.contains(['*', '?']) {
                Some(Pat::Glob(a))
            } else {
                Some(Pat::Word(a))
            }
        })
        .collect();
    (!alts.is_empty()).then_some(Term { alts })
}

fn list(v: &str) -> Vec<String> {
    v.split([';', ',', '|']).map(|e| fold(e.trim().trim_start_matches("*.").trim_start_matches('.'))).filter(|e| !e.is_empty()).collect()
}

/// What was typed, as a query. `in:` keeps its words (see `resolve_in`); `dm:` is worked out against `now`.
pub fn parse(text: &str, now: Now) -> Query {
    let mut q = Query { strict: true, ..Query::default() };
    for tok in tokens(text) {
        let (neg, body) = match tok.strip_prefix(['-', '!']) {
            Some(rest) if !rest.is_empty() => (true, rest),
            _ => (false, tok.as_str()),
        };
        // key:value, but not a drive (c:\x) and not a quoted phrase with a colon in it
        let kv = body.split_once(':').filter(|(k, _)| k.len() > 1 && !k.starts_with('"') && k.chars().all(|c| c.is_ascii_alphabetic()));
        if let Some((k, v)) = kv {
            let (v, _) = unquote(v);
            let handled = match fold(k).as_str() {
                "ext" => {
                    if neg { q.not_ext.extend(list(v)) } else { q.ext.extend(list(v)) }
                    true
                }
                "kind" | "type" => match kind_exts(v) {
                    Some(exts) => {
                        let exts = exts.iter().map(|e| e.to_string());
                        if neg { q.not_ext.extend(exts) } else { q.ext.extend(exts) }
                        true
                    }
                    None if matches!(fold(v).as_str(), "folder" | "folders" | "dir") => {
                        q.what = What::Folders;
                        true
                    }
                    None => false,
                },
                "file" | "files" => {
                    q.what = What::Files;
                    q.terms.extend(term(v));
                    true
                }
                "folder" | "folders" | "dir" => {
                    q.what = What::Folders;
                    q.terms.extend(term(v));
                    true
                }
                "in" | "under" => {
                    if !v.is_empty() {
                        q.within.push(v.to_string());
                    }
                    true
                }
                "size" => {
                    q.size = parse_size(v).or(q.size);
                    true
                }
                "dm" | "date" | "modified" | "datemodified" => {
                    q.modified = parse_date(v, now).or(q.modified);
                    true
                }
                "sort" => {
                    q.sort = match fold(v).as_str() {
                        "new" | "newest" | "date" => Sort::New,
                        "old" | "oldest" => Sort::Old,
                        "big" | "biggest" | "size" | "large" => Sort::Big,
                        "small" | "smallest" => Sort::Small,
                        "name" => Sort::Name,
                        _ => Sort::Best,
                    };
                    true
                }
                "content" | "text" => {
                    q.content.extend(v.split_whitespace().map(fold));
                    true
                }
                _ => false,
            };
            if handled {
                continue;
            }
        }
        if body.contains('\\') && !body.starts_with('"') {
            // a path: `akmal\ic`, `C:\Projects\`, `downloads\documents\ic`
            let drive = body.len() >= 2 && body.as_bytes()[1] == b':' && body.as_bytes()[0].is_ascii_alphabetic();
            let parts: Vec<&str> = body.split('\\').filter(|p| !p.is_empty()).collect();
            let (folders, name) = if body.ends_with('\\') { (&parts[..], None) } else { parts.split_last().map(|(n, f)| (f, Some(*n))).unwrap_or((&[][..], None)) };
            if drive {
                let mut w = fold(&folders.join("\\"));
                w.push('\\');
                q.within.push(w);
            } else {
                q.path.extend(folders.iter().filter_map(|f| term(f)));
            }
            if let Some(t) = name.and_then(term) {
                if neg { q.not.push(t) } else { q.terms.push(t) }
            }
            continue;
        }
        if let Some(t) = term(body) {
            if neg { q.not.push(t) } else { q.terms.push(t) }
        }
    }
    q.ext.sort();
    q.ext.dedup();
    q
}

impl Query {
    /// `in:` words made absolute, lower case, ending in `\`: `known` names a user folder ("downloads" ->
    /// `C:\Users\me\Downloads`); a path stays a path; anything else becomes a folder term above the name.
    pub fn resolve_in(&mut self, known: impl Fn(&str) -> Option<String>) {
        let mut out = Vec::new();
        for w in std::mem::take(&mut self.within) {
            let is_path = w.len() >= 2 && w.as_bytes()[1] == b':';
            let abs = if is_path { Some(w.clone()) } else { known(&fold(&w)) };
            match abs {
                Some(a) => {
                    let mut a = fold(&a.replace('/', "\\"));
                    if !a.ends_with('\\') {
                        a.push('\\');
                    }
                    out.push(a);
                }
                None => self.path.extend(term(&w)),
            }
        }
        self.within = out;
    }
}

// ---------- on the wire ----------

/// The first line of a query sent in this form (older clients send the typed text alone).
pub const WIRE: &str = "\u{2}v2";

fn pat_wire(p: &Pat) -> String {
    match p {
        Pat::Word(s) => format!("w{s}"),
        Pat::Phrase(s) => format!("p{s}"),
        Pat::Glob(s) => format!("g{s}"),
    }
}

fn pat_unwire(s: &str) -> Option<Pat> {
    let (k, rest) = s.split_at(s.char_indices().nth(1).map_or(s.len(), |(i, _)| i));
    Some(match k {
        "w" => Pat::Word(rest.to_string()),
        "p" => Pat::Phrase(rest.to_string()),
        "g" => Pat::Glob(rest.to_string()),
        _ => return None,
    })
}

fn term_wire(t: &Term) -> String {
    t.alts.iter().map(pat_wire).collect::<Vec<_>>().join("\u{1}")
}

fn term_unwire(s: &str) -> Option<Term> {
    let alts: Vec<Pat> = s.split('\u{1}').filter_map(pat_unwire).collect();
    (!alts.is_empty()).then_some(Term { alts })
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

impl Query {
    /// One line for the service: `WIRE`, then `key=value` fields split by tabs (`in:` resolved first). `id`: the client
    /// and its request number, so a newer request stops an older one; `max`: the most results wanted.
    pub fn to_wire(&self, id: &str, max: usize) -> String {
        let mut f = vec![WIRE.to_string(), format!("id={}", clean(id)), format!("max={max}")];
        f.extend(self.terms.iter().map(|t| format!("t={}", clean(&term_wire(t)))));
        f.extend(self.not.iter().map(|t| format!("n={}", clean(&term_wire(t)))));
        f.extend(self.path.iter().map(|t| format!("a={}", clean(&term_wire(t)))));
        if !self.ext.is_empty() {
            f.push(format!("x={}", self.ext.join(",")));
        }
        if !self.not_ext.is_empty() {
            f.push(format!("X={}", self.not_ext.join(",")));
        }
        f.extend(self.within.iter().map(|w| format!("i={}", clean(w))));
        match self.what {
            What::Files => f.push("k=f".into()),
            What::Folders => f.push("k=d".into()),
            What::Any => {}
        }
        if let Some((a, b)) = self.size {
            f.push(format!("s={a}..{b}"));
        }
        if let Some((a, b)) = self.modified {
            f.push(format!("m={a}..{b}"));
        }
        let sort = match self.sort {
            Sort::Best => "",
            Sort::New => "new",
            Sort::Old => "old",
            Sort::Big => "big",
            Sort::Small => "small",
            Sort::Name => "name",
        };
        if !sort.is_empty() {
            f.push(format!("o={sort}"));
        }
        if !self.strict {
            f.push("loose=1".into());
        }
        f.join("\t")
    }

    /// A line made by `to_wire`: the query, its id and how many results are wanted. None: not that form.
    pub fn from_wire(line: &str) -> Option<(Query, String, usize)> {
        let mut it = line.split('\t');
        if it.next()? != WIRE {
            return None;
        }
        let (mut q, mut id, mut max) = (Query { strict: true, ..Query::default() }, String::new(), 100);
        let range = |v: &str| v.split_once("..").and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
        for field in it {
            let Some((k, v)) = field.split_once('=') else { continue };
            match k {
                "id" => id = v.to_string(),
                "max" => max = v.parse().unwrap_or(100).clamp(1, 5000),
                "t" => q.terms.extend(term_unwire(v)),
                "n" => q.not.extend(term_unwire(v)),
                "a" => q.path.extend(term_unwire(v)),
                "x" => q.ext = v.split(',').map(String::from).collect(),
                "X" => q.not_ext = v.split(',').map(String::from).collect(),
                "i" => q.within.push(v.to_string()),
                "k" => q.what = if v == "d" { What::Folders } else { What::Files },
                "s" => q.size = range(v),
                "m" => q.modified = range(v),
                "o" => {
                    q.sort = match v {
                        "new" => Sort::New,
                        "old" => Sort::Old,
                        "big" => Sort::Big,
                        "small" => Sort::Small,
                        "name" => Sort::Name,
                        _ => Sort::Best,
                    }
                }
                "loose" => q.strict = v != "1",
                _ => {}
            }
        }
        Some((q, id, max))
    }
}

/// One result in the service's v2 reply: `path \t d|f \t size \t modified \t rank`.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: String,
    pub dir: bool,
    pub size: u64,
    pub modified: u64,
    /// Smaller is better: the name's match (`NameScore::key`) above the place.
    pub rank: u32,
}

impl Hit {
    pub fn line(&self) -> String {
        format!("{}\t{}\t{}\t{}\t{}", self.path, if self.dir { 'd' } else { 'f' }, self.size, self.modified, self.rank)
    }

    pub fn parse(l: &str) -> Option<Hit> {
        let mut it = l.split('\t');
        let path = it.next()?.to_string();
        let dir = it.next()? == "d";
        Some(Hit { path, dir, size: it.next()?.parse().ok()?, modified: it.next()?.parse().ok()?, rank: it.next()?.parse().ok()? })
    }
}

/// A hit's rank from its name's match and its place: the match first, the place inside it.
pub fn rank(name: NameScore, place: Place) -> u32 {
    name.key() << 4 | place as u32
}

/// Where the query's words are in `name` (char ranges, for tinting them in a result): each term's best match.
pub fn highlights(name: &str, q: &Query) -> Vec<(usize, usize)> {
    let low: Vec<char> = name.chars().map(fold_char).collect();
    let orig: Vec<char> = name.chars().collect();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for t in &q.terms {
        for p in &t.alts {
            let w: Vec<char> = match p {
                Pat::Word(w) | Pat::Phrase(w) => w.chars().collect(),
                Pat::Glob(_) => continue,
            };
            if w.is_empty() || w.len() > low.len() {
                continue;
            }
            let at = |i: usize| low[i..i + w.len()] == w[..];
            let starts: Vec<usize> = (0..=low.len() - w.len()).filter(|&i| at(i)).collect();
            let best = starts.iter().copied().find(|&i| boundary(i.checked_sub(1).map(|j| orig[j]), orig[i])).or(starts.first().copied());
            if let Some(i) = best {
                out.push((i, i + w.len()));
                break;
            }
        }
    }
    out.sort_unstable();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Now = Now { unix: 1_797_724_800, offset: 8 * 3600 }; // 2026-12-20 00:00 UTC, in UTC+8

    fn q(s: &str) -> Query {
        parse(s, NOW)
    }

    fn order(query: &str, names: &[&str]) -> Vec<String> {
        let qq = q(query);
        let m = Matcher::new(&qq);
        let mut v: Vec<(NameScore, usize, &str)> = names.iter().filter_map(|n| Some((m.name(n, None)?, n.len(), *n))).collect();
        v.sort();
        v.into_iter().map(|x| x.2.to_string()).collect()
    }

    #[test]
    fn the_owners_ic_akmal_comes_out_in_order() {
        let names = [
            "akmalalif.com music",
            "Certification Course Fee_Akmal Alif.doc",
            "Akmal (IC Contract).pdf",
            "IC AKMAL ALIF.pdf",
            "INVOICE-0001-Akmal-26.6.2026.pdf",
            "AKMAL IC.pdf",
        ];
        let got = order("ic akmal", &names);
        assert_eq!(got[0], "IC AKMAL ALIF.pdf", "the words side by side, in order: first");
        assert_eq!(got.len(), 3, "\"ic\" inside music, Certification and INVOICE is no match: {got:?}");
        assert!(got.contains(&"AKMAL IC.pdf".to_string()) && got.contains(&"Akmal (IC Contract).pdf".to_string()));
    }

    #[test]
    fn short_words_inside_a_word_count_only_when_asked() {
        let mut loose = q("ic");
        assert!(Matcher::new(&loose).name("music.mp3", None).is_none());
        loose.strict = false;
        assert_eq!(Matcher::new(&loose).name("music.mp3", None).map(|s| s.worst), Some(Class::Inside));
        // a quoted short word is exactly that, anywhere
        assert!(Matcher::new(&q("\"ic\"")).name("music.mp3", None).is_some());
    }

    #[test]
    fn classes_from_exact_to_inside() {
        let c = |n: &str, t: &str| class(n, &Pat::Word(t.into()), true);
        assert_eq!(c("Report.pdf", "report"), Some(Class::Exact), "the stem");
        assert_eq!(c("Reports 2024.pdf", "report"), Some(Class::Prefix));
        assert_eq!(c("Annual report.pdf", "report"), Some(Class::WordStart));
        assert_eq!(c("AnnualReport.pdf", "report"), Some(Class::WordStart), "camelCase");
        assert_eq!(c("file_v2final.txt", "final"), Some(Class::WordStart), "letters after digits");
        assert_eq!(c("Visual Studio Code.lnk", "vsc"), Some(Class::Initials));
        assert_eq!(c("misreported.txt", "report"), Some(Class::Inside));
        assert_eq!(c("Ünïcode Résumé.pdf", "résumé"), Some(Class::WordStart), "not ASCII");
    }

    #[test]
    fn whole_words_beat_the_start_of_a_longer_word() {
        let got = order("visual code", &["codex-structured-real-cli-visuals.test.ts", "Visual_Studio_Code.py"]);
        assert_eq!(got[0], "Visual_Studio_Code.py");
        assert!(whole_word("Visual_Studio_Code.py", "code") && !whole_word("codex.ts", "code"));
        assert!(whole_word("AnnualReport.pdf", "annual") && whole_word("Résumé final.pdf", "résumé"));
    }

    #[test]
    fn every_word_must_match_and_excluded_words_must_not() {
        let names = ["Visual Studio Code.lnk", "Visual Basic.lnk", "Code Notes.txt"];
        assert_eq!(order("visual code", &names), ["Visual Studio Code.lnk"]);
        assert_eq!(order("visual -basic", &names), ["Visual Studio Code.lnk"]);
        assert_eq!(order("basic|notes", &names).len(), 2);
    }

    #[test]
    fn wildcards_match_the_whole_name() {
        assert!(glob("ic akmal alif.pdf", "*.pdf"));
        assert!(glob("ic akmal alif.pdf", "ic*"));
        assert!(!glob("ic akmal alif.pdf", "*.doc"));
        assert!(glob("a.txt", "?.txt"));
        assert_eq!(q("*.pdf").terms[0].alts[0], Pat::Glob("*.pdf".into()));
    }

    #[test]
    fn filters_are_read() {
        let x = q("akmal ext:pdf;docx -ext:lnk kind:audio file: size:>100mb sort:new");
        assert_eq!(x.terms.len(), 1);
        assert!(x.ext.contains(&"pdf".to_string()) && x.ext.contains(&"docx".to_string()) && x.ext.contains(&"mp3".to_string()));
        assert_eq!(x.not_ext, ["lnk"]);
        assert_eq!(x.what, What::Files);
        assert_eq!(x.size, Some((100 * 1048576 + 1, u64::MAX)));
        assert_eq!(x.sort, Sort::New);
        assert!(x.ext_ok("IC.pdf", false) && !x.ext_ok("IC.lnk", false) && !x.ext_ok("IC.txt", false));
        let f = q("folder:projects");
        assert_eq!(f.what, What::Folders);
        assert_eq!(f.terms.len(), 1);
        assert_eq!(q("content:\"two words\" invoice").content, ["two", "words"]);
    }

    #[test]
    fn sizes() {
        assert_eq!(parse_bytes("1.5kb"), Some(1536));
        assert_eq!(parse_size("<1kb"), Some((0, 1023)));
        assert_eq!(parse_size("10mb..1gb"), Some((10 << 20, 1 << 30)));
        assert_eq!(parse_size("empty"), Some((0, 0)));
        assert_eq!(parse_size("huge").map(|r| r.0), Some((16 << 20) + 1));
        assert_eq!(parse_size("lots"), None);
    }

    #[test]
    fn dates_are_local_days() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(days_from_civil(2026, 12, 20)), (2026, 12, 20));
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        // NOW is 08:00 local on 2026-12-20: today starts at 2026-12-19 16:00 UTC
        let today = parse_date("today", NOW).unwrap();
        assert_eq!(today.0, (days_from_civil(2026, 12, 20) * 86400 - 8 * 3600) as u64);
        let y = parse_date("yesterday", NOW).unwrap();
        assert_eq!(y.1, today.0);
        let nov = parse_date("2026-11", NOW).unwrap();
        assert_eq!(nov.1 - nov.0, 30 * 86400);
        let week = parse_date("week", NOW).unwrap();
        assert_eq!(civil_from_days((week.0 as i64 + 8 * 3600) / 86400), (2026, 12, 14), "Monday");
        assert_eq!(parse_date("7d", NOW).unwrap().0, today.0 - 6 * 86400);
        assert!(parse_date("2025..2026", NOW).unwrap().1 > parse_date("2026-06-01", NOW).unwrap().0);
        assert_eq!(parse_date("someday", NOW), None);
    }

    #[test]
    fn paths_and_folders() {
        let x = q("akmal\\ic");
        assert_eq!(x.terms.len(), 1);
        assert_eq!(x.path.len(), 1);
        assert!(path_ok(&x, &["Users", "Admin", "Akmal stuff"]));
        assert!(!path_ok(&x, &["Users", "Admin", "Downloads"]));
        let d = q("C:\\Projects\\ report");
        assert_eq!(d.within, ["c:\\projects\\"]);
        assert!(within_ok(&d, "C:\\Projects\\a\\report.txt") && !within_ok(&d, "D:\\report.txt"));
        let mut i = q("in:downloads ic");
        i.resolve_in(|k| (k == "downloads").then(|| "C:\\Users\\Admin\\Downloads".to_string()));
        assert_eq!(i.within, ["c:\\users\\admin\\downloads\\"]);
        let mut j = q("in:semester");
        j.resolve_in(|_| None);
        assert!(j.within.is_empty() && j.path.len() == 1, "an unknown name is a folder to find above");
    }

    #[test]
    fn places_rank_user_folders_first_and_tool_folders_last() {
        assert_eq!(place_of("C:\\Users\\Admin\\Downloads\\Documents\\IC.pdf"), Place::Mine);
        assert_eq!(place_of("C:\\Users\\Admin\\OneDrive\\Dokumen\\x.pdf"), Place::Mine);
        assert_eq!(place_of("D:\\Projects\\x.pdf"), Place::Plain);
        assert_eq!(place_of("C:\\Users\\Admin\\AppData\\Local\\x.pdf"), Place::System);
        assert_eq!(place_of("C:\\Program Files\\App\\x.pdf"), Place::System);
        assert_eq!(place_of("D:\\Projects\\web\\node_modules\\pkg\\x.pdf"), Place::Junk);
        assert_eq!(place_of("C:\\Users\\Admin\\Documents\\repo\\.git\\x"), Place::Junk);
        assert!(Place::Mine < Place::Plain && Place::System < Place::Junk);
    }

    #[test]
    fn the_wire_carries_the_query_whole() {
        let mut x = q("ic akmal|alif \"two words\" -music *.pdf akmal\\x ext:pdf -ext:lnk folder: size:<1kb dm:today sort:big in:C:\\Docs");
        x.resolve_in(|_| None);
        let line = x.to_wire("topbar-7:42", 300);
        assert!(!line.contains('\n'));
        let (back, id, max) = Query::from_wire(&line).unwrap();
        assert_eq!(id, "topbar-7:42");
        assert_eq!(max, 300);
        assert_eq!(back.terms, x.terms);
        assert_eq!(back.not, x.not);
        assert_eq!(back.path, x.path);
        assert_eq!((back.ext, back.not_ext, back.what, back.within, back.size, back.modified, back.sort), (x.ext, x.not_ext, x.what, x.within, x.size, x.modified, x.sort));
        assert!(Query::from_wire("ic akmal").is_none(), "the typed text alone is the old form");
        let h = Hit { path: "C:\\a\\IC.pdf".into(), dir: false, size: 414_000, modified: 1_733_000_000, rank: 77 };
        assert_eq!(Hit::parse(&h.line()), Some(h));
    }

    #[test]
    fn masks_reject_names_without_the_letters() {
        let x = q("akmal");
        let m = Matcher::new(&x);
        assert_eq!(m.need, mask("akmal"));
        assert!(m.name("report.pdf", None).is_none());
        assert_eq!(mask("Ab1é") & (1 << 26), 1 << 26);
    }

    #[test]
    fn highlights_find_the_words() {
        let x = q("ic akmal");
        assert_eq!(highlights("IC AKMAL ALIF.pdf", &x), vec![(0, 2), (3, 8)]);
        assert_eq!(highlights("Akmal (IC Contract).pdf", &x), vec![(0, 5), (7, 9)]);
    }

    #[test]
    fn ranks_put_the_match_before_the_place() {
        let good = NameScore { worst: Class::Prefix, apart: false, partial: 0, sum: 1 };
        let worse = NameScore { worst: Class::WordStart, apart: false, partial: 0, sum: 2 };
        assert!(rank(good, Place::Junk) < rank(worse, Place::Mine));
        assert!(rank(good, Place::Mine) < rank(good, Place::Junk));
    }
}
