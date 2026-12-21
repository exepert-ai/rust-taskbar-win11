//! A settings profile (`winrust_common::profile`) applied by the installer: the file `--profile` names, or one put next
//! to the installer. It is written before the components are installed, since the bar reads its settings as it starts.
//! Mods are left out unless asked for (`--with-mods`): they run programs, and a profile may come from someone else.
use crate::*;
use std::sync::atomic::AtomicBool;
use winrust_common::profile::{self as wp, Dirs, EXT, Options};

/// The first page's tick: apply the profile found next to the installer.
pub(crate) static USE: AtomicBool = AtomicBool::new(true);

/// The profile next to the installer, looked for once.
pub(crate) fn found() -> Option<&'static PathBuf> {
    static FOUND: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FOUND.get_or_init(beside_exe).as_ref()
}

/// The first `*.winrust-profile` in the installer's own folder, by name.
fn beside_exe() -> Option<PathBuf> {
    let dir = env::current_exe().ok()?.parent()?.to_path_buf();
    let mut v: Vec<PathBuf> = fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case(EXT))).collect();
    v.sort();
    v.into_iter().next()
}

pub(crate) fn name(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Writes the profile's settings for the signed-in user. The text says what happened (the log, the done page).
pub(crate) fn apply(path: &Path, mods: bool) -> Result<String, String> {
    init()?; // the signed-in user (WINRUST_SID): their folders, not those of the administrator who answered UAC
    let rep = wp::import(path, &Dirs::current(), Options { mods }).map_err(|e| tf!("профиль {}: {e}", "profile {}: {e}", name(path)))?;
    let mut m = tf!("Профиль «{}» применён: файлов настроек {}.", "Settings profile “{}” applied: {} settings files.", name(path), rep.written);
    if !rep.mods_skipped.is_empty() {
        m += &tf!(" Моды не добавлены ({}): добавьте их с --with-mods или в настройках панели.", " Mods left out ({}): add them with --with-mods or from Bar settings.", rep.mods_skipped.join(", "));
    }
    if !rep.missing.is_empty() {
        m += &tf!(" Закреплённых программ нет на этом ПК: {}.", " Pinned apps not on this PC: {}.", rep.missing.len());
    }
    if !rep.failed.is_empty() {
        m += &tf!(" Не записаны: {}.", " Not written: {}.", rep.failed.join(", "));
    }
    log(&m);
    Ok(m)
}

/// `plugin-launcher profile export <file>`: this user's settings into a file.
pub(crate) fn export(path: &Path) -> Result<String, String> {
    init()?;
    let n = wp::export(path, &Dirs::current()).map_err(|e| e.to_string())?;
    Ok(tf!("Сохранено: {} (файлов настроек {n})", "Saved: {} ({n} settings files)", path.display()))
}
