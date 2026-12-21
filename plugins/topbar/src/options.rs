//! topbar: the settings files and use counters.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(super) static OPT_VALS: std::sync::OnceLock<[std::sync::atomic::AtomicU32; OPTS.len()]> = std::sync::OnceLock::new();

pub(super) fn appdata_file(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(name)
}

/// An option's value until the user picks one (a new install, Reset): its file is missing then. Most are 0; these are
/// on from the start: the touch keyboard button and the wide running-app mark.
pub(crate) const fn default_of(o: Opt) -> u32 {
    match o {
        Opt::Keyboard => 1,
        Opt::IndicatorStyle => 2,
        _ => 0,
    }
}

/// The option's value from its file's text: a number, or `default_of` without a file (or with junk in it).
fn opt_from(o: Opt, text: Option<&str>) -> u32 {
    text.and_then(|s| s.trim().parse().ok()).unwrap_or(default_of(o))
}

pub(super) fn opt_vals() -> &'static [std::sync::atomic::AtomicU32; OPTS.len()] {
    OPT_VALS.get_or_init(|| OPTS.map(|(o, f)| opt_from(o, std::fs::read_to_string(appdata_file(f)).ok().as_deref()).into()))
}

pub(crate) fn opt(o: Opt) -> u32 {
    opt_vals()[o as usize].load(Relaxed)
}

pub(crate) fn uncombine() -> bool {
    opt(Opt::NeverCombine) != 0
}

pub(super) fn show_labels() -> bool {
    uncombine() && !vert()
}

pub(super) fn fit_mode() -> bool {
    fit::keep_natural_widths(opt(Opt::FitContent) != 0, floating_bar()) && !vert()
}

pub(crate) unsafe fn win_title(w: HWND) -> String {
    let mut b = [0u16; 256];
    let n = GetWindowTextW(w, b.as_mut_ptr(), 256).max(0) as usize;
    let t = String::from_utf16_lossy(&b[..n]);
    if !t.trim().is_empty() {
        return t;
    }
    let exe = exe_of(w);
    std::path::Path::new(&exe).file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string()
}

/// The option's value for now, not written (a colour picker's live preview: the last one is written by set_opt).
pub(crate) fn set_opt_live(o: Opt, v: u32) {
    opt_vals()[o as usize].store(v, Relaxed);
}

/// Keeps `v`: the default leaves no file behind, any other value (0 too, when the default is not 0) is written.
pub(crate) fn set_opt(o: Opt, v: u32) {
    opt_vals()[o as usize].store(v, Relaxed);
    let f = appdata_file(OPTS[o as usize].1);
    let _ = if v == default_of(o) { std::fs::remove_file(f) } else { std::fs::write(f, v.to_string()) };
}

pub(super) fn uses(name: &str) -> u32 {
    USAGE
        .lock()
        .unwrap()
        .get_or_insert_with(|| std::fs::read_to_string(appdata_file("topbar-usage.txt")).unwrap_or_default().lines().filter_map(|l| l.rsplit_once('\t')).filter_map(|(k, n)| Some((k.to_string(), n.parse().ok()?))).collect())
        .get(name)
        .copied()
        .unwrap_or(0)
}

/// Counts one launch of the shortcut at `path` (by file name, so the same app pinned and in Start counts together).
pub(super) fn bump(path: &str) {
    bump_name(&std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy());
}

/// Counts one launch of the app called `name` (Start search ranks by it).
pub(super) fn bump_name(name: &str) {
    let name = name.to_lowercase();
    uses(&name); // loads the file first
    let mut g = USAGE.lock().unwrap();
    let m = g.as_mut().unwrap();
    *m.entry(name).or_insert(0) += 1;
    let _ = std::fs::write(appdata_file("topbar-usage.txt"), m.iter().map(|(k, n)| format!("{k}\t{n}\n")).collect::<String>());
}

pub(super) fn lnk_uses(lnk: &std::path::Path) -> u32 {
    uses(&lnk.file_stem().unwrap_or_default().to_string_lossy().to_lowercase())
}

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_install_has_the_keyboard_button_and_the_wide_mark() {
        assert_eq!(opt_from(Opt::Keyboard, None), 1);
        assert_eq!(opt_from(Opt::IndicatorStyle, None), 2, "the wide line under a running app");
        assert_eq!(opt_from(Opt::NoSearch, None), 0, "the rest start at 0");
        // a choice in the file wins, 0 too (it is written now that 0 is not every option's default)
        assert_eq!(opt_from(Opt::Keyboard, Some("0")), 0);
        assert_eq!(opt_from(Opt::IndicatorStyle, Some(" 0\r\n")), 0);
        assert_eq!(opt_from(Opt::IndicatorStyle, Some("junk")), 2, "junk reads as the default");
    }
}
