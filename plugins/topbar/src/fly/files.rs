//! Files, folders and text hits in Start's search. The typed text is parsed once (common's query language), the index
//! service is asked on a worker thread (`ask_all_v2`, 60 ms after the last key), then Windows Search for text inside
//! files (`wsearch`); each answer is posted back to Start, which lays the rows out under the apps.
use super::*;
use std::sync::atomic::AtomicU64;
use std::time::Duration;
use winrust_common::query::{self, Now, Query};

/// One row of a file section.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct FileHit {
    pub path: String,
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub modified: u64,
    /// Found by its text (Windows Search), not its name.
    pub text: bool,
}

/// What the workers found for one typed text.
#[derive(Clone, Debug, Default)]
pub(super) struct Found {
    pub text: String,
    pub names: Vec<FileHit>,
    pub total: usize,
    pub inside: Vec<FileHit>,
    /// The index service answered (else: file search is off).
    pub service: bool,
    /// Windows Search failed or is off, and why (shown only for `content:`).
    pub inside_err: Option<String>,
}

static FOUND: Mutex<Option<Found>> = Mutex::new(None);
static FOUND_GEN: AtomicU64 = AtomicU64::new(0);
static REQ_GEN: AtomicU64 = AtomicU64::new(0);
static WORK: OnceLock<(Mutex<Option<(u64, String, isize)>>, Condvar)> = OnceLock::new();

/// Rows a section shows before its "More" row; and with "More".
pub(super) const SHOW_APPS: usize = 6;
pub(super) const SHOW_FILES: usize = 8;
pub(super) const SHOW_FOLDERS: usize = 4;
pub(super) const SHOW_INSIDE: usize = 6;
pub(super) const SHOW_MORE: usize = 40;

/// "Now" for `dm:` and the dates in the rows.
pub(super) fn now_local() -> Now {
    winrust_common::search::now_local()
}

/// The typed text as a query, with `in:` names made the user's own folders.
pub(super) fn parse_typed(text: &str) -> Query {
    winrust_common::search::parse_typed(text)
}

/// Whether a query is about files (a filter only files have): then no apps are listed for it.
pub(super) fn files_only(q: &Query) -> bool {
    !q.ext.is_empty() || !q.not_ext.is_empty() || q.what != query::What::Any || !q.within.is_empty() || !q.path.is_empty() || q.size.is_some() || q.modified.is_some() || !q.content.is_empty()
}

fn name_of(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_string()
}

/// Asks for files for what is typed now (after a short pause; a newer text replaces an older one in the queue).
pub(super) fn find_files(hw: HWND) {
    let text = QUERY.with_borrow(|q| q.trim().to_string());
    let req = REQ_GEN.fetch_add(1, Relaxed) + 1;
    if text.is_empty() || crate::opt(crate::Opt::StartNoFiles) != 0 {
        *FOUND.lock().unwrap() = None;
        return;
    }
    let (lock, cvar) = WORK.get_or_init(|| {
        std::thread::spawn(worker);
        (Mutex::new(None), Condvar::new())
    });
    *lock.lock().unwrap() = Some((req, text, hw as isize));
    cvar.notify_one();
}

fn worker() {
    let (lock, cvar) = loop {
        if let Some(w) = WORK.get() {
            break w;
        }
        std::thread::yield_now();
    };
    let mut last = 0u64;
    loop {
        let (req, text, hw) = {
            let mut g = lock.lock().unwrap();
            loop {
                if let Some((gn, ref t, h)) = *g {
                    if gn != last {
                        break (gn, t.clone(), h);
                    }
                }
                g = cvar.wait(g).unwrap();
            }
        };
        // a short pause: the next key usually comes, and then this text is never asked
        let pause = |ms: u64| {
            let (g, _) = cvar.wait_timeout_while(lock.lock().unwrap(), Duration::from_millis(ms), |r| r.as_ref().is_none_or(|(gn, ..)| *gn == req)).unwrap();
            g.as_ref().is_some_and(|(gn, ..)| *gn != req)
        };
        if pause(60) {
            continue;
        }
        last = req;
        let q = parse_typed(&text);
        let mut found = Found { text: text.clone(), ..Found::default() };
        if q.wants_names() {
            let id = format!("topbar-{}:{req}", std::process::id());
            let f = winrust_common::search::ask_all_v2(&q, &text, &id, SHOW_MORE * 2);
            if REQ_GEN.load(Relaxed) != req {
                continue; // typed on meanwhile
            }
            found.service = f.answered;
            found.total = f.total;
            found.names = f.hits.into_iter().map(|h| FileHit { name: name_of(&h.path), path: h.path, dir: h.dir, size: h.size, modified: h.modified, text: false }).collect();
        }
        post(found.clone(), hw);
        // then text inside files: `content:` words, or the plain words of a search of 3 letters or more
        let words: Vec<String> = if q.content.is_empty() {
            let plain: Vec<String> = q.terms.iter().filter_map(|t| match t.alts.as_slice() {
                [query::Pat::Word(w)] => Some(w.clone()),
                _ => None,
            }).collect();
            if plain.iter().map(|w| w.chars().count()).sum::<usize>() >= 3 && !files_only(&q) { plain } else { Vec::new() }
        } else {
            q.content.clone()
        };
        if words.is_empty() || crate::opt(crate::Opt::StartNoContent) != 0 || pause(190) {
            continue;
        }
        let name_words: Vec<String> = if q.content.is_empty() {
            Vec::new()
        } else {
            q.terms.iter().filter_map(|t| match t.alts.as_slice() {
                [query::Pat::Word(w)] => Some(w.clone()),
                _ => None,
            }).collect()
        };
        let stale = || REQ_GEN.load(Relaxed) != req;
        match crate::fly::wsearch::content_search(&words, &name_words, &q.within, SHOW_MORE, &stale) {
            Ok(hits) => found.inside = hits.into_iter().map(|h| FileHit { name: name_of(&h.path), path: h.path, dir: false, size: h.size, modified: h.modified, text: true }).collect(),
            Err(e) => found.inside_err = Some(e),
        }
        if !stale() {
            post(found, hw);
        }
    }
}

fn post(f: Found, hw: isize) {
    *FOUND.lock().unwrap() = Some(f);
    FOUND_GEN.fetch_add(1, Release);
    if START_HW.load(Relaxed) == hw {
        unsafe { PostMessageW(hw as HWND, WM_APP_APPS, 0, 0) };
    }
}

/// The sections under the apps, for the text typed now: files, folders and text hits, each a list of rows.
#[derive(Clone, Debug, Default)]
pub(super) struct Shown {
    pub files: Vec<FileHit>,
    pub folders: Vec<FileHit>,
    pub inside: Vec<FileHit>,
    /// More of each than shown (a "More" row).
    pub more: [usize; 3],
    pub service: bool,
    pub inside_err: Option<String>,
    pub asked: bool,
}

thread_local! {
    // which sections show all their rows (a "More" row was clicked), for the text typed now
    pub(super) static EXPANDED: Cell<(u64, [bool; 4])> = const { Cell::new((0, [false; 4])) };
    static SHOWN: RefCell<Option<((u64, u64, u64, [bool; 4]), std::rc::Rc<Shown>)>> = const { RefCell::new(None) };
}

/// Whether section `s` (0 apps, 1 files, 2 folders, 3 inside) shows everything it has.
pub(super) fn expanded(s: usize) -> bool {
    let (req, e) = EXPANDED.get();
    req == QUERY_GEN.get() && e[s]
}

pub(super) fn expand(s: usize) {
    let (req, mut e) = EXPANDED.get();
    if req != QUERY_GEN.get() {
        e = [false; 4];
    }
    e[s] = true;
    EXPANDED.set((QUERY_GEN.get(), e));
}

/// The file rows for the text typed now (built once per answer and text, kept for the frame and the hit tests).
pub(super) fn shown() -> std::rc::Rc<Shown> {
    let text = QUERY.with_borrow(|q| q.trim().to_string());
    let ex = [expanded(0), expanded(1), expanded(2), expanded(3)];
    let key = (FOUND_GEN.load(Acquire), QUERY_GEN.get(), APPS_GEN.load(Acquire), ex);
    if let Some(s) = SHOWN.with_borrow(|c| c.as_ref().filter(|(k, _)| *k == key).map(|(_, s)| s.clone())) {
        return s;
    }
    let found = FOUND.lock().unwrap().clone().filter(|f| f.text == text);
    let mut s = Shown::default();
    if let Some(f) = found {
        s.asked = true;
        s.service = f.service;
        s.inside_err = f.inside_err;
        // apps (Start menu shortcuts and what the A-Z list has) are not files here
        let apps: HashSet<String> = APPS.lock().unwrap().iter().map(|a| a.path_str.to_lowercase()).collect();
        let is_app = |p: &str| {
            let l = p.to_lowercase();
            apps.contains(&l) || (l.ends_with(".lnk") && l.contains("\\start menu\\programs\\"))
        };
        let (mut files, mut folders): (Vec<FileHit>, Vec<FileHit>) = f.names.into_iter().filter(|h| !is_app(&h.path)).partition(|h| !h.dir);
        let named: HashSet<String> = files.iter().map(|h| h.path.to_lowercase()).collect();
        let mut inside: Vec<FileHit> = f.inside.into_iter().filter(|h| !named.contains(&h.path.to_lowercase()) && !is_app(&h.path)).collect();
        let cut = |v: &mut Vec<FileHit>, n: usize, open: bool| {
            let limit = if open { SHOW_MORE } else { n };
            let more = v.len().saturating_sub(limit);
            v.truncate(limit);
            more
        };
        s.more = [cut(&mut files, SHOW_FILES, ex[1]), cut(&mut folders, SHOW_FOLDERS, ex[2]), cut(&mut inside, SHOW_INSIDE, ex[3])];
        (s.files, s.folders, s.inside) = (files, folders, inside);
    }
    let s = std::rc::Rc::new(s);
    SHOWN.set(Some((key, s.clone())));
    s
}

/// The rows of every file section in order (what `FileRow.fi` counts in).
pub(super) fn file_rows(s: &Shown) -> Vec<&FileHit> {
    s.files.iter().chain(&s.folders).chain(&s.inside).collect()
}

// ---------- how a row reads ----------

/// A folder as a row's second line: under the user's profile from its first folder ("Downloads › Documents"),
/// else the whole folder.
pub(super) fn short_folder(path: &str) -> String {
    let folder = path.rsplit_once('\\').map_or("", |(f, _)| f);
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let (parts, sep): (Vec<&str>, &str) = match folder.get(..home.len()) {
        Some(h) if !home.is_empty() && h.eq_ignore_ascii_case(&home) && folder[home.len()..].starts_with('\\') => (folder[home.len() + 1..].split('\\').collect(), " › "),
        _ => (folder.split('\\').collect(), "\\"),
    };
    // a deep folder: its first two and last two folders, "…" between
    if parts.len() > 5 {
        format!("{}{sep}…{sep}{}", parts[..2].join(sep), parts[parts.len() - 2..].join(sep))
    } else {
        parts.join(sep)
    }
}

/// Bytes as people read them: 414 KB, 1.2 GB.
pub(super) fn human_size(b: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut i) = (b as f64, 0);
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 || v >= 100.0 { format!("{v:.0} {}", units[i]) } else { format!("{v:.1} {}", units[i]) }
}

/// A modified time as a short date: "Today 21:16", "Yesterday", "4 Dec", "4 Dec 2024" (local days).
pub(super) fn short_date(unix: u64, now: Now) -> String {
    if unix == 0 {
        return String::new();
    }
    let local = unix as i64 + now.offset;
    let (day, today) = (local.div_euclid(86400), (now.unix as i64 + now.offset).div_euclid(86400));
    let (y, m, d) = query::civil_from_days(day);
    let (ty, _, _) = query::civil_from_days(today);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mon = MONTHS[(m as usize).saturating_sub(1).min(11)];
    if day == today {
        let secs = local.rem_euclid(86400);
        format!("{} {:02}:{:02}", t!("Сегодня", "Today", ja: "今日"), secs / 3600, secs % 3600 / 60)
    } else if day == today - 1 {
        t!("Вчера", "Yesterday", ja: "昨日").to_string()
    } else if y == ty {
        format!("{d} {mon}")
    } else {
        format!("{d} {mon} {y}")
    }
}

/// A row's second line: where it is, its size and its date.
pub(super) fn detail(h: &FileHit, now: Now) -> String {
    let mut parts = vec![short_folder(&h.path)];
    if !h.dir && h.size > 0 {
        parts.push(human_size(h.size));
    }
    let date = short_date(h.modified, now);
    if !date.is_empty() {
        parts.push(date);
    }
    parts.retain(|p| !p.is_empty());
    parts.join("  ·  ")
}

// ---------- what a row does ----------

/// Opens a found file or folder (and counts it, so it comes first next time).
pub(super) unsafe fn open_file(path: &str) {
    winrust_common::search::frecency_note(path);
    open(&wide(path));
}

/// Shows a found file in its folder (selected).
pub(super) unsafe fn reveal_file(path: &str) {
    winrust_common::search::frecency_note(path);
    winrust_common::reveal(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_read_short() {
        assert_eq!(human_size(414_000), "404 KB");
        assert_eq!(human_size(1_288_490_189), "1.2 GB");
        assert_eq!(human_size(512), "512 B");
        let now = Now { unix: 1_797_724_800, offset: 8 * 3600 }; // 2026-12-20 08:00 local
        let today = short_date(1_797_724_800 - 3600, now);
        assert!(today.starts_with(t!("Сегодня", "Today", ja: "今日")) && today.ends_with(" 07:00"), "{today}");
        assert_eq!(short_date(1_797_724_800 - 86400, now), t!("Вчера", "Yesterday", ja: "昨日"));
        assert_eq!(short_date(1_733_000_000, now), "1 Dec 2024");
        assert_eq!(short_date(0, now), "");
    }

    #[test]
    fn folders_read_from_the_profile() {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        if !home.is_empty() {
            assert_eq!(short_folder(&format!(r"{home}\Downloads\Documents\IC.pdf")), "Downloads › Documents");
        }
        assert_eq!(short_folder(r"D:\Projects\x.txt"), r"D:\Projects");
        assert_eq!(short_folder(r"K:\Programming\Project Flutter App\app\build\windows\runner\Debug\a.exe"), r"K:\Programming\…\runner\Debug");
    }

    #[test]
    fn file_filters_hide_the_apps() {
        let now = now_local();
        assert!(files_only(&query::parse("akmal ext:pdf", now)));
        assert!(files_only(&query::parse("dm:today", now)));
        assert!(!files_only(&query::parse("visual code", now)));
    }
}
