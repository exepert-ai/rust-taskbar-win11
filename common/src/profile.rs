//! Settings profiles: this user's WinRust settings in one `.winrust-profile` file, to keep under a name, take to another PC
//! or apply while installing. Every program keeps its settings where it always did; a profile is a copy of those files
//! (`RULES`), with this PC's folders written as `{{TOKENS}}` so pinned apps and paths fit the next PC's user.
//!
//! Left out on purpose: what only fits this machine or is not a setting (use counts, the taskbar's saved state, monitor
//! layout, window places, histories, reminders, logs). Mods are carried, but they run programs: `apply` adds them only
//! when asked to (`Options::mods`).
//!
//! The file is JSON: `{"format":"winrust-profile","version":1,"created":"…","files":[{"root":"APPDATA","path":"…",
//! "text":"…"} | {…,"base64":"…"}]}`. No computer or user name is in it.
use std::path::{Path, PathBuf};

pub const EXT: &str = "winrust-profile";
const FORMAT: &str = "winrust-profile";
const VERSION: u32 = 1;
/// Backups `import` makes before it writes, kept in `WinRust\profile-backups`.
const BACKUPS_KEPT: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Root {
    AppData,
    ProgramData,
}

impl Root {
    fn key(self) -> &'static str {
        match self {
            Root::AppData => "APPDATA",
            Root::ProgramData => "PROGRAMDATA",
        }
    }
    fn parse(s: &str) -> Option<Root> {
        [Root::AppData, Root::ProgramData].into_iter().find(|r| r.key().eq_ignore_ascii_case(s))
    }
}

/// A group of settings files: `pat` in `dir` (one `*` at most).
struct Rule {
    root: Root,
    dir: &'static str,
    pat: &'static str,
    binary: bool,
    mods: bool,
}

const fn rule(root: Root, dir: &'static str, pat: &'static str) -> Rule {
    Rule { root, dir, pat, binary: false, mods: false }
}

const TASKBAR_PINS: &str = r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar";

const RULES: &[Rule] = &[
    rule(Root::AppData, "", "topbar-*.txt"),                       // the bar and Start: options, pins, groups, names, sizes, colours, fonts
    rule(Root::AppData, "topbar-taskband", "unpinned.txt"),        // Windows pins the user took off the bar
    Rule { binary: true, ..rule(Root::AppData, TASKBAR_PINS, "*.lnk") }, // the bar's pinned apps
    rule(Root::AppData, "", "launcher-hotkey.txt"),                // the search card's hotkey
    rule(Root::AppData, "", "winrust-settings-native.txt"),        // Win+I opens Windows' own Settings
    rule(Root::AppData, "WinRust", "search-pins.txt"),
    rule(Root::AppData, "WinRust", "search-exclude.txt"),
    Rule { mods: true, ..rule(Root::AppData, r"WinRust\mods", "*.txt") },
    rule(Root::AppData, "rust-explorer", "*.txt"),                 // the file manager
    rule(Root::AppData, "rtaskmgr", "settings.ini"),               // Task Manager
    rule(Root::ProgramData, "WinRust", "*.txt"),                   // style, colours, saved looks, language, clock, bar size…
];

/// Matched by a rule but not settings: this machine's state, or data.
const SKIP: &[&str] = &["topbar-usage.txt", "topbar-taskbar-state.txt", "topbar-tray-monitors.txt", "topbar-reminders.txt", r"rust-explorer\window.txt"];

fn glob(pat: &str, name: &str) -> bool {
    let (pat, name) = (pat.to_ascii_lowercase(), name.to_ascii_lowercase());
    match pat.split_once('*') {
        Some((a, b)) => name.len() >= a.len() + b.len() && name.starts_with(a) && name.ends_with(b),
        None => pat == name,
    }
}

/// The rule a settings file falls under (`rel` from its root, `\` between folders); None = not part of a profile.
fn rule_of(root: Root, rel: &str) -> Option<&'static Rule> {
    if rel.is_empty() || rel.contains("..") || rel.contains(':') || rel.contains('/') || rel.starts_with('\\') || SKIP.iter().any(|s| s.eq_ignore_ascii_case(rel)) {
        return None;
    }
    let (dir, name) = rel.rsplit_once('\\').unwrap_or(("", rel));
    RULES.iter().find(|r| r.root == root && r.dir.eq_ignore_ascii_case(dir) && glob(r.pat, name))
}

/// Where this user's folders are. `current()` normally; tests and the installer (for another admin's UAC) pass their own.
#[derive(Clone, Debug, Default)]
pub struct Dirs {
    pub appdata: PathBuf,
    pub programdata: PathBuf,
    pub userprofile: PathBuf,
    pub localappdata: PathBuf,
    pub program_files: PathBuf,
    pub program_files_x86: PathBuf,
}

impl Dirs {
    /// This process's user, or the signed-in user the installer named in WINRUST_SID (its folders from that user's hive).
    pub fn current() -> Dirs {
        let env = |k: &str| std::env::var_os(k).map(PathBuf::from).unwrap_or_default();
        let mut d = Dirs {
            appdata: env("APPDATA"),
            programdata: env("ProgramData"),
            userprofile: env("USERPROFILE"),
            localappdata: env("LOCALAPPDATA"),
            program_files: env("ProgramW6432"),
            program_files_x86: env("ProgramFiles(x86)"),
        };
        if d.program_files.as_os_str().is_empty() {
            d.program_files = env("ProgramFiles");
        }
        if let Some(sid) = std::env::var(crate::reg::SID_ENV).ok().filter(|s| crate::reg::valid_sid(s)) {
            let folders = format!(r"HKU\{sid}\Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders");
            let home = crate::reg::get_text(&format!(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{sid}"), "ProfileImagePath");
            if let (Some(a), Some(l), Some(h)) = (crate::reg::get_text(&folders, "AppData"), crate::reg::get_text(&folders, "Local AppData"), home) {
                (d.appdata, d.localappdata, d.userprofile) = (a.into(), l.into(), h.into());
            }
        }
        d
    }

    fn root(&self, r: Root) -> &Path {
        match r {
            Root::AppData => &self.appdata,
            Root::ProgramData => &self.programdata,
        }
    }

    /// Token and folder, longest folder first (APPDATA before USERPROFILE: it lies inside it).
    fn tokens(&self) -> Vec<(&'static str, String)> {
        let mut v: Vec<(&'static str, String)> = [
            ("{{APPDATA}}", &self.appdata),
            ("{{LOCALAPPDATA}}", &self.localappdata),
            ("{{USERPROFILE}}", &self.userprofile),
            ("{{PROGRAMDATA}}", &self.programdata),
            ("{{PROGRAMFILESX86}}", &self.program_files_x86),
            ("{{PROGRAMFILES}}", &self.program_files),
        ]
        .into_iter()
        .map(|(t, p)| (t, p.to_string_lossy().trim_end_matches('\\').to_string()))
        .filter(|(_, p)| p.len() > 3) // never a bare drive: "C:\" would swallow every path
        .collect();
        v.sort_by_key(|(_, p)| std::cmp::Reverse(p.len()));
        v
    }

    /// Where profiles are kept under a name.
    pub fn saved_dir(&self) -> PathBuf {
        self.appdata.join(r"WinRust\profiles")
    }

    fn backup_dir(&self) -> PathBuf {
        self.appdata.join(r"WinRust\profile-backups")
    }
}

/// Every place one of this PC's folders starts in `text` (followed by `\` or the end of a path), ignoring case.
pub fn tokenize(text: &str, tokens: &[(&str, String)]) -> String {
    let lower = text.to_ascii_lowercase();
    let dirs: Vec<(&str, String)> = tokens.iter().map(|(t, d)| (*t, d.to_ascii_lowercase())).collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    'outer: while i < text.len() {
        for (tok, d) in &dirs {
            if lower[i..].starts_with(d.as_str()) {
                let next = lower[i + d.len()..].chars().next();
                if matches!(next, None | Some('\\' | '"' | '\'' | '\t' | '\r' | '\n' | ' ' | ';' | '|' | ',')) {
                    out.push_str(tok);
                    i += d.len();
                    continue 'outer;
                }
            }
        }
        let c = text[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out
}

pub fn expand(text: &str, tokens: &[(&str, String)]) -> String {
    tokens.iter().fold(text.to_string(), |t, (tok, dir)| t.replace(tok, dir))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Data {
    Text(String),
    Binary(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub root: Root,
    pub rel: String,
    pub data: Data,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Profile {
    pub created: String,
    pub files: Vec<Entry>,
}

impl Profile {
    /// The mods in it (file names): they run programs, so the user is asked before they are added.
    pub fn mods(&self) -> Vec<String> {
        self.files.iter().filter(|e| rule_of(e.root, &e.rel).is_some_and(|r| r.mods)).map(|e| e.rel.rsplit('\\').next().unwrap_or(&e.rel).to_string()).collect()
    }
}

fn now_text() -> String {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// The settings files on this PC now, text ones with this PC's folders as tokens.
pub fn collect(d: &Dirs) -> Profile {
    let tokens = d.tokens();
    let mut files = Vec::new();
    for r in RULES {
        let dir = d.root(r.root).join(r.dir);
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut names: Vec<String> = rd.flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        for name in names {
            let rel = if r.dir.is_empty() { name.clone() } else { format!(r"{}\{name}", r.dir) };
            if !rule_of(r.root, &rel).is_some_and(|x| std::ptr::eq(x, r)) {
                continue;
            }
            let Ok(bytes) = std::fs::read(dir.join(&name)) else { continue };
            let data = if r.binary {
                Data::Binary(bytes)
            } else {
                match String::from_utf8(bytes) {
                    Ok(t) => Data::Text(tokenize(&t, &tokens)),
                    Err(e) => Data::Binary(e.into_bytes()), // a settings file in another encoding goes over as it is
                }
            };
            files.push(Entry { root: r.root, rel, data });
        }
    }
    Profile { created: now_text(), files }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Add the profile's mods too (they can run programs).
    pub mods: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub written: usize,
    pub removed: usize,
    /// Pinned apps whose program is not on this PC (the pin stays, with a blank icon, until it is installed).
    pub missing: Vec<String>,
    pub mods_skipped: Vec<String>,
    pub failed: Vec<String>,
}

/// Pinned paths in Start's pin file that do not exist here.
fn missing_pins(start_txt: &str) -> Vec<String> {
    start_txt
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('[') && l.len() > 3 && l.as_bytes()[1] == b':' && l.as_bytes()[2] == b'\\')
        .filter(|l| !Path::new(l).exists())
        .map(String::from)
        .collect()
}

/// Makes this PC's settings what the profile says. A group of files the profile has (the bar's options, its pins…)
/// replaces that group here, so a setting left at its default there is at its default here too; groups the profile
/// does not have are left alone.
pub fn apply(p: &Profile, d: &Dirs, o: Options) -> Report {
    let tokens = d.tokens();
    let mut rep = Report::default();
    let mut groups: Vec<*const Rule> = Vec::new();
    let mut wanted: Vec<String> = Vec::new();
    for e in &p.files {
        let Some(r) = rule_of(e.root, &e.rel) else {
            rep.failed.push(e.rel.clone()); // not a settings file: a profile may only write those
            continue;
        };
        if r.mods && !o.mods {
            rep.mods_skipped.push(e.rel.rsplit('\\').next().unwrap_or(&e.rel).to_string());
            continue;
        }
        let path = d.root(e.root).join(&e.rel);
        let bytes = match &e.data {
            Data::Text(t) => {
                let t = expand(t, &tokens);
                if e.rel.eq_ignore_ascii_case("topbar-start.txt") {
                    rep.missing = missing_pins(&t);
                }
                t.into_bytes()
            }
            Data::Binary(b) => b.clone(),
        };
        let ok = path.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok()) && std::fs::write(&path, bytes).is_ok();
        if ok {
            rep.written += 1;
            if !groups.contains(&(r as *const Rule)) {
                groups.push(r);
            }
            wanted.push(format!("{}\\{}", e.root.key(), e.rel).to_ascii_lowercase());
        } else {
            rep.failed.push(e.rel.clone());
        }
    }
    // what the profile left at its default: the files of the same groups that it does not have
    for r in RULES.iter().filter(|r| groups.contains(&(*r as *const Rule))) {
        let dir = d.root(r.root).join(r.dir);
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|f| f.path().is_file()) {
            let name = f.file_name().to_string_lossy().into_owned();
            let rel = if r.dir.is_empty() { name } else { format!(r"{}\{name}", r.dir) };
            let key = format!("{}\\{rel}", r.root.key()).to_ascii_lowercase();
            if rule_of(r.root, &rel).is_some_and(|x| std::ptr::eq(x, r)) && !wanted.contains(&key) && std::fs::remove_file(f.path()).is_ok() {
                rep.removed += 1;
            }
        }
    }
    rep
}

// ---------- the file ----------

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn to_json(p: &Profile) -> String {
    let mut s = format!("{{\n  \"format\": {},\n  \"version\": {VERSION},\n  \"created\": {},\n  \"files\": [", esc(FORMAT), esc(&p.created));
    for (i, e) in p.files.iter().enumerate() {
        let (k, v) = match &e.data {
            Data::Text(t) => ("text", esc(t)),
            Data::Binary(b) => ("base64", esc(&b64_encode(b))),
        };
        s.push_str(if i == 0 { "\n" } else { ",\n" });
        s.push_str(&format!("    {{\"root\": {}, \"path\": {}, \"{k}\": {v}}}", esc(e.root.key()), esc(&e.rel)));
    }
    s.push_str("\n  ]\n}\n");
    s
}

#[derive(Debug, PartialEq)]
enum J {
    Str(String),
    Num(f64),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
    Lit, // true, false, null: nothing here needs them
}

impl J {
    fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Obj(v) => v.iter().find(|(n, _)| n == k).map(|(_, j)| j),
            _ => None,
        }
    }
    fn str(&self) -> Option<&str> {
        match self {
            J::Str(s) => Some(s),
            _ => None,
        }
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> Option<()> {
        self.ws();
        (self.s.get(self.i) == Some(&c)).then(|| self.i += 1)
    }
    fn value(&mut self, depth: u32) -> Option<J> {
        if depth > 16 {
            return None;
        }
        self.ws();
        match *self.s.get(self.i)? {
            b'"' => self.string().map(J::Str),
            b'{' => {
                self.i += 1;
                let mut v = Vec::new();
                if self.eat(b'}').is_some() {
                    return Some(J::Obj(v));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    self.eat(b':')?;
                    v.push((k, self.value(depth + 1)?));
                    if self.eat(b',').is_none() {
                        self.eat(b'}')?;
                        return Some(J::Obj(v));
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                if self.eat(b']').is_some() {
                    return Some(J::Arr(v));
                }
                loop {
                    v.push(self.value(depth + 1)?);
                    if self.eat(b',').is_none() {
                        self.eat(b']')?;
                        return Some(J::Arr(v));
                    }
                }
            }
            b't' | b'f' | b'n' => {
                let w = [&b"true"[..], &b"false"[..], &b"null"[..]].into_iter().find(|w| self.s[self.i..].starts_with(w))?;
                self.i += w.len();
                Some(J::Lit)
            }
            _ => {
                let st = self.i;
                while self.s.get(self.i).is_some_and(|c| matches!(c, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')) {
                    self.i += 1;
                }
                std::str::from_utf8(&self.s[st..self.i]).ok()?.parse().ok().map(J::Num)
            }
        }
    }
    fn string(&mut self) -> Option<String> {
        if self.s.get(self.i) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => {
                            let mut u = self.hex4()?;
                            if (0xD800..0xDC00).contains(&u) && self.s[self.i..].starts_with(b"\\u") {
                                self.i += 2;
                                let lo = self.hex4()?;
                                u = 0x10000 + ((u - 0xD800) << 10) + (lo.checked_sub(0xDC00)? & 0x3FF);
                            }
                            char::from_u32(u)?
                        }
                        _ => return None,
                    };
                    let mut b = [0; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes());
                }
                c => out.push(c),
            }
        }
    }
    fn hex4(&mut self) -> Option<u32> {
        let h = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }
}

/// Reads a profile file's text. Entries that are not settings files are dropped here already.
pub fn from_json(text: &str) -> Result<Profile, String> {
    let text = text.trim_start_matches('\u{FEFF}');
    let mut p = Parser { s: text.as_bytes(), i: 0 };
    let j = p.value(0).ok_or("not a profile: the file is not JSON")?;
    if j.get("format").and_then(J::str) != Some(FORMAT) {
        return Err("not a WinRust profile".into());
    }
    match j.get("version") {
        Some(J::Num(v)) if *v as u32 <= VERSION => {}
        _ => return Err("made by a newer WinRust: update this one first".into()),
    }
    let mut files = Vec::new();
    if let Some(J::Arr(a)) = j.get("files") {
        for f in a {
            let (Some(root), Some(rel)) = (f.get("root").and_then(J::str).and_then(Root::parse), f.get("path").and_then(J::str)) else { continue };
            if rule_of(root, rel).is_none() {
                continue;
            }
            let data = if let Some(t) = f.get("text").and_then(J::str) {
                Data::Text(t.to_string())
            } else if let Some(b) = f.get("base64").and_then(J::str).and_then(b64_decode) {
                Data::Binary(b)
            } else {
                continue;
            };
            files.push(Entry { root, rel: rel.to_string(), data });
        }
    }
    Ok(Profile { created: j.get("created").and_then(J::str).unwrap_or("").to_string(), files })
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(b: &[u8]) -> String {
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            o.push(if k <= c.len() { B64[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    o
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let v: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    let mut o = Vec::with_capacity(v.len() * 3 / 4);
    for c in v.chunks(4) {
        let mut n = 0u32;
        for (k, ch) in c.iter().enumerate() {
            n |= (B64.iter().position(|b| b == ch)? as u32) << (18 - 6 * k);
        }
        o.extend_from_slice(&n.to_be_bytes()[1..c.len()]);
    }
    Some(o)
}

// ---------- files on disk ----------

pub fn export(dest: &Path, d: &Dirs) -> std::io::Result<usize> {
    let p = collect(d);
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(dest, to_json(&p))?;
    Ok(p.files.len())
}

pub fn read(src: &Path) -> Result<Profile, String> {
    from_json(&std::fs::read_to_string(src).map_err(|e| e.to_string())?)
}

/// Applies the profile in `src`, after keeping today's settings as a backup profile (the last few are kept).
pub fn import(src: &Path, d: &Dirs, o: Options) -> Result<Report, String> {
    let p = read(src)?;
    backup(d);
    Ok(apply(&p, d, o))
}

fn backup(d: &Dirs) {
    let dir = d.backup_dir();
    let name = now_text().replace(':', "-");
    let _ = export(&dir.join(format!("{name}.{EXT}")), d);
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == EXT)).collect();
    old.sort();
    for p in old.iter().take(old.len().saturating_sub(BACKUPS_KEPT)) {
        let _ = std::fs::remove_file(p);
    }
}

/// The profiles kept under a name, by name.
pub fn saved(d: &Dirs) -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(d.saved_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(EXT)))
        .filter_map(|p| Some((p.file_stem()?.to_string_lossy().into_owned(), p)))
        .collect();
    v.sort_by_key(|(n, _)| n.to_lowercase());
    v
}

/// A file name for a profile called `name` (what Windows does not allow in one becomes `_`).
pub fn file_name(name: &str) -> String {
    let n: String = name.trim().chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
    format!("{}.{EXT}", if n.trim_matches(['.', ' ']).is_empty() { "Profile".into() } else { n })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs(root: &Path) -> Dirs {
        Dirs {
            appdata: root.join(r"Users\amy\AppData\Roaming"),
            programdata: root.join("ProgramData"),
            userprofile: root.join(r"Users\amy"),
            localappdata: root.join(r"Users\amy\AppData\Local"),
            program_files: root.join("Program Files"),
            program_files_x86: root.join("Program Files (x86)"),
        }
    }

    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("winrust-profile-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    #[test]
    fn picks_settings_files_only() {
        assert!(rule_of(Root::AppData, "topbar-start.txt").is_some());
        assert!(rule_of(Root::AppData, "TOPBAR-NO-SNIP.TXT").is_some());
        assert!(rule_of(Root::AppData, "topbar-usage.txt").is_none());
        assert!(rule_of(Root::AppData, "topbar-taskbar-state.txt").is_none());
        assert!(rule_of(Root::AppData, r"topbar-taskband\unpinned.txt").is_some());
        assert!(rule_of(Root::AppData, r"topbar-taskband\pins.log").is_none());
        assert!(rule_of(Root::AppData, &format!(r"{TASKBAR_PINS}\Chrome.lnk")).is_some_and(|r| r.binary));
        assert!(rule_of(Root::AppData, r"WinRust\mods\quick.txt").is_some_and(|r| r.mods));
        assert!(rule_of(Root::AppData, r"rust-explorer\sort.txt").is_some());
        assert!(rule_of(Root::AppData, r"rust-explorer\window.txt").is_none());
        assert!(rule_of(Root::AppData, r"rtaskmgr\history.csv").is_none());
        assert!(rule_of(Root::ProgramData, r"WinRust\style.txt").is_some());
        assert!(rule_of(Root::ProgramData, "topbar-start.txt").is_none());
        assert!(rule_of(Root::AppData, r"..\topbar-start.txt").is_none());
        assert!(rule_of(Root::AppData, r"C:\topbar-start.txt").is_none());
        assert!(rule_of(Root::AppData, "WinRust/../topbar-x.txt").is_none());
    }

    #[test]
    fn folders_become_tokens_and_back() {
        let a = dirs(Path::new(r"C:\"));
        let b = dirs(Path::new(r"D:\"));
        let text = "[Tools]\n  C:\\Users\\amy\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\scrcpy.lnk\n  c:\\program files (x86)\\Steam\\Steam.exe\n  C:\\Program Files\\Git\\git.exe\n  C:\\Users\\amyX\\keep.exe\n  shell:AppsFolder\\Calc!App\n";
        let t = tokenize(text, &a.tokens());
        assert!(t.contains("{{APPDATA}}\\Microsoft"), "{t}");
        assert!(t.contains("{{PROGRAMFILESX86}}\\Steam"), "{t}");
        assert!(t.contains("{{PROGRAMFILES}}\\Git"), "{t}");
        assert!(t.contains("C:\\Users\\amyX\\keep.exe"), "a longer name is not the folder: {t}");
        let back = expand(&t, &b.tokens());
        assert!(back.contains("D:\\Users\\amy\\AppData\\Roaming\\Microsoft"), "{back}");
        assert!(back.contains("D:\\Program Files (x86)\\Steam"), "{back}");
        assert_eq!(expand(&t, &a.tokens()).replace("c:\\program files (x86)", "C:\\Program Files (x86)"), text.replace("c:\\program files (x86)", "C:\\Program Files (x86)"));
    }

    #[test]
    fn json_round_trip() {
        let p = Profile {
            created: "2026-12-21T10:00:00".into(),
            files: vec![
                Entry { root: Root::AppData, rel: "topbar-start.txt".into(), data: Data::Text("[Ünïcode \"q\" ✓ 😀]\n\ttab\r\n{{APPDATA}}\\x\u{1}".into()) },
                Entry { root: Root::AppData, rel: format!(r"{TASKBAR_PINS}\a.lnk"), data: Data::Binary((0..=255u8).collect()) },
                Entry { root: Root::ProgramData, rel: r"WinRust\style.txt".into(), data: Data::Text(String::new()) },
            ],
        };
        assert_eq!(from_json(&to_json(&p)).unwrap(), p);
        for n in 0..5 {
            let b: Vec<u8> = (0..n).collect();
            assert_eq!(b64_decode(&b64_encode(&b)).unwrap(), b);
        }
        assert_eq!(b64_encode(b"Man"), "TWFu");
        assert_eq!(b64_encode(b"Ma"), "TWE=");
    }

    #[test]
    fn refuses_other_files_and_formats() {
        assert!(from_json("{}").is_err());
        assert!(from_json("not json").is_err());
        assert!(from_json(r#"{"format":"winrust-profile","version":99,"files":[]}"#).is_err());
        let p = from_json(r#"{"format":"winrust-profile","version":1,"files":[{"root":"APPDATA","path":"..\\evil.exe","text":"x"},{"root":"APPDATA","path":"topbar-x.txt","text":"1"},{"root":"SYSTEM","path":"topbar-y.txt","text":"1"}]}"#).unwrap();
        assert_eq!(p.files.len(), 1);
        assert_eq!(p.files[0].rel, "topbar-x.txt");
    }

    #[test]
    fn export_then_import_on_another_pc() {
        let (src, dst) = (temp("src"), temp("dst"));
        let (a, b) = (dirs(&src), dirs(&dst));
        let w = |p: PathBuf, t: &[u8]| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        let pin = a.appdata.join(r"Microsoft\Windows\Start Menu\Programs\scrcpy.lnk");
        w(a.appdata.join("topbar-start.txt"), format!("[Tools]\n  {}\n  {}\n", pin.display(), a.program_files.join(r"Git\git.exe").display()).as_bytes());
        w(a.appdata.join("topbar-no-snip.txt"), b"1");
        w(a.appdata.join("topbar-usage.txt"), b"chrome\t40\n");
        w(a.appdata.join(TASKBAR_PINS).join("Chrome.lnk"), &[0x4c, 0, 0, 0, 0xff]);
        w(a.appdata.join(r"WinRust\mods\term.txt"), b"hotkey Win+Shift+T = wt.exe\n");
        w(a.programdata.join(r"WinRust\style.txt"), b"ruby");
        // the other PC: an option the profile has at its default, and a pin of its own
        w(b.appdata.join("topbar-island.txt"), b"1");
        w(b.appdata.join(TASKBAR_PINS).join("Edge.lnk"), b"x");
        w(b.appdata.join("topbar-usage.txt"), b"edge\t3\n");

        let file = src.join(format!("Home.{EXT}"));
        assert_eq!(export(&file, &a).unwrap(), 5);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains(&*src.to_string_lossy().replace('\\', "\\\\")), "this PC's folders must not be in the file");
        assert_eq!(read(&file).unwrap().mods(), vec!["term.txt".to_string()]);

        let rep = import(&file, &b, Options::default()).unwrap();
        assert_eq!(rep.mods_skipped, vec!["term.txt".to_string()]);
        assert!(rep.failed.is_empty(), "{rep:?}");
        let start = std::fs::read_to_string(b.appdata.join("topbar-start.txt")).unwrap();
        assert!(start.contains(&*b.appdata.join(r"Microsoft\Windows\Start Menu\Programs\scrcpy.lnk").to_string_lossy()), "{start}");
        assert!(start.contains(&*b.program_files.join(r"Git\git.exe").to_string_lossy()), "{start}");
        assert_eq!(rep.missing.len(), 2); // neither program is installed on the test PC
        assert_eq!(std::fs::read(b.appdata.join(TASKBAR_PINS).join("Chrome.lnk")).unwrap(), [0x4c, 0, 0, 0, 0xff]);
        assert_eq!(std::fs::read_to_string(b.programdata.join(r"WinRust\style.txt")).unwrap(), "ruby");
        assert!(!b.appdata.join("topbar-island.txt").exists(), "an option at its default in the profile goes back to its default");
        assert!(!b.appdata.join(TASKBAR_PINS).join("Edge.lnk").exists(), "the profile's pins replace this PC's");
        assert_eq!(std::fs::read_to_string(b.appdata.join("topbar-usage.txt")).unwrap(), "edge\t3\n", "machine data stays");
        assert!(!b.appdata.join(r"WinRust\mods\term.txt").exists());
        assert_eq!(std::fs::read_dir(b.backup_dir()).unwrap().count(), 1, "the settings before the import are kept");

        let rep = import(&file, &b, Options { mods: true }).unwrap();
        assert!(rep.mods_skipped.is_empty());
        assert!(b.appdata.join(r"WinRust\mods\term.txt").exists());

        std::fs::create_dir_all(b.saved_dir()).unwrap();
        std::fs::copy(&file, b.saved_dir().join(file_name("Home"))).unwrap();
        assert_eq!(saved(&b).iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["Home"]);
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    #[test]
    fn backups_are_capped() {
        let r = temp("bk");
        let d = dirs(&r);
        std::fs::create_dir_all(d.backup_dir()).unwrap();
        for i in 0..8 {
            std::fs::write(d.backup_dir().join(format!("2026-01-0{i}T00-00-00.{EXT}")), "{}").unwrap();
        }
        backup(&d);
        assert_eq!(std::fs::read_dir(d.backup_dir()).unwrap().count(), BACKUPS_KEPT);
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_name("Home"), "Home.winrust-profile");
        assert_eq!(file_name("Work: 2/3"), "Work_ 2_3.winrust-profile");
        assert_eq!(file_name("  "), "Profile.winrust-profile");
        assert_eq!(file_name(".."), "Profile.winrust-profile");
    }
}
