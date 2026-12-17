//! topbar: Start's fonts. Three roles each take a family, a size and a weight: the headings (group headings, "Pinned",
//! "All apps"), the app names (tiles, the A-Z list, search results) and Start's own text (the search field, letter
//! headers, the footer). `%APPDATA%\topbar-start-fonts.txt` holds "role<TAB>family<TAB>size<TAB>weight" lines; a role
//! without one keeps the theme's font. The file's format and the sizes are pure and tested.

use super::*;
use std::sync::atomic::AtomicU64;

/// A family, a size (logical px) and a weight (400, 600, 700).
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct FontPick {
    pub(crate) family: String,
    pub(crate) size: i32,
    pub(crate) weight: i32,
}

pub(crate) const HEADINGS: usize = 0;
pub(crate) const APPS: usize = 1;
pub(crate) const TEXT: usize = 2;
pub(crate) const ROLE_KEYS: [&str; 3] = ["headings", "apps", "text"];
pub(crate) const SIZE_MIN: i32 = 9;
pub(crate) const SIZE_MAX: i32 = 28;

/// Fonts that read well on screen, offered first when installed.
pub(crate) const RECOMMENDED: [&str; 11] = ["Segoe UI Variable Text", "Segoe UI Variable Display", "Segoe UI", "Inter", "Bahnschrift", "Calibri", "Verdana", "Tahoma", "Cascadia Code", "Consolas", "Georgia"];

/// The roles' fonts from the file's text (a line it cannot read is skipped).
pub(crate) fn parse(text: &str) -> [Option<FontPick>; 3] {
    let mut out: [Option<FontPick>; 3] = [None, None, None];
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() != 4 {
            continue;
        }
        let Some(role) = ROLE_KEYS.iter().position(|k| *k == f[0].trim()) else { continue };
        let (Ok(size), Ok(weight)) = (f[2].trim().parse::<i32>(), f[3].trim().parse::<i32>()) else { continue };
        let family = f[1].trim();
        if family.is_empty() {
            continue;
        }
        out[role] = Some(FontPick { family: family.to_string(), size: size.clamp(SIZE_MIN, SIZE_MAX), weight: weight.clamp(100, 900) });
    }
    out
}

pub(crate) fn serialize(p: &[Option<FontPick>; 3]) -> String {
    p.iter().enumerate().filter_map(|(i, f)| f.as_ref().map(|f| format!("{}\t{}\t{}\t{}\n", ROLE_KEYS[i], f.family, f.size, f.weight))).collect()
}

/// A line of text in a font `size` px tall, logical px.
pub(crate) fn line_h(size: i32) -> i32 {
    (size * 4 + 2) / 3 + 2
}

pub(crate) fn weight_name(w: i32) -> &'static str {
    match w {
        ..=500 => t!("Обычный", "Regular", ja: "標準"),
        501..=650 => t!("Полужирный", "Semibold", ja: "やや太字"),
        _ => t!("Жирный", "Bold", ja: "太字"),
    }
}

static CFG: Mutex<Option<[Option<FontPick>; 3]>> = Mutex::new(None);
static GEN: AtomicU64 = AtomicU64::new(1); // changes with the fonts: what was made from them is made again

fn file() -> std::path::PathBuf {
    appdata_file("topbar-start-fonts.txt")
}

fn with_cfg<R>(f: impl FnOnce(&mut [Option<FontPick>; 3]) -> R) -> R {
    let mut g = CFG.lock().unwrap();
    let c = g.get_or_insert_with(|| parse(&std::fs::read_to_string(file()).unwrap_or_default()));
    f(c)
}

/// The font chosen for `role`, if any.
pub(crate) fn pick(role: usize) -> Option<FontPick> {
    with_cfg(|c| c[role].clone())
}

/// Sets (or, None, clears) `role`'s font; `save` writes the file (a picker previewing does not).
pub(crate) fn set_pick(role: usize, p: Option<FontPick>, save: bool) {
    let text = with_cfg(|c| {
        c[role] = p;
        serialize(c)
    });
    GEN.fetch_add(1, Relaxed);
    if save {
        let _ = if text.is_empty() { std::fs::remove_file(file()) } else { std::fs::write(file(), text) };
    }
}

pub(crate) fn reset_all() {
    for r in 0..3 {
        set_pick(r, None, true);
    }
}

/// Changes whenever a role's font does.
pub(crate) fn generation() -> u64 {
    GEN.load(Relaxed)
}

/// "Segoe UI · 14 · Semibold", or "Theme font".
pub(crate) fn summary(role: usize) -> String {
    match pick(role) {
        Some(f) => format!("{} · {} · {}", f.family, f.size, weight_name(f.weight)),
        None => t!("Шрифт темы", "Theme font", ja: "テーマのフォント").to_string(),
    }
}

/// Every font family on this PC, sorted (no vertical "@" faces).
pub(crate) fn installed() -> Vec<String> {
    use windows_sys::Win32::Graphics::Gdi::{DEFAULT_CHARSET, EnumFontFamiliesExW, LOGFONTW, TEXTMETRICW};
    unsafe extern "system" fn each(lf: *const LOGFONTW, _tm: *const TEXTMETRICW, _kind: u32, lp: LPARAM) -> i32 {
        let out = &mut *(lp as *mut Vec<String>);
        let name = &(*lf).lfFaceName;
        let n = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        let s = String::from_utf16_lossy(&name[..n]);
        if !s.is_empty() && !s.starts_with('@') {
            out.push(s);
        }
        1
    }
    let mut v: Vec<String> = Vec::new();
    unsafe {
        let dc = GetDC(null_mut());
        let mut lf: LOGFONTW = zeroed();
        lf.lfCharSet = DEFAULT_CHARSET as u8;
        EnumFontFamiliesExW(dc, &lf, Some(each), &mut v as *mut Vec<String> as LPARAM, 0);
        ReleaseDC(null_mut(), dc);
    }
    v.sort_by_key(|s| s.to_lowercase());
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_round_trips_and_skips_what_it_cannot_read() {
        let text = "headings\tSegoe UI Variable Display\t16\t600\napps\tInter\t13\t400\nbogus\tX\t1\t1\ntext\t\t12\t400\napps\tBroken\tx\t400\n";
        let p = parse(text);
        assert_eq!(p[HEADINGS], Some(FontPick { family: "Segoe UI Variable Display".into(), size: 16, weight: 600 }));
        assert_eq!(p[APPS].as_ref().map(|f| f.family.as_str()), Some("Inter"));
        assert_eq!(p[TEXT], None, "no family: the theme's");
        assert_eq!(parse(&serialize(&p)), p);
        assert_eq!(parse("text\tArial\t99\t400\n")[TEXT].as_ref().map(|f| f.size), Some(SIZE_MAX), "sizes stay in range");
    }

    #[test]
    fn lines_grow_with_the_size() {
        assert_eq!(line_h(12), 18);
        assert!(line_h(20) > line_h(14));
        assert_eq!(weight_name(400), "Обычный");
        assert_eq!(weight_name(700), "Жирный");
    }
}
