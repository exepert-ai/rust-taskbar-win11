//! topbar: settings profiles from Bar settings › Profiles (the files themselves: `winrust_common::profile`). Saving one,
//! applying one, and taking one to or from another PC as a file. After an apply the bar starts again: it reads its
//! options once.
use super::*;
use winrust_common::profile::{self, Dirs, EXT, Options};

fn filter() -> Vec<u16> {
    format!("{}\0*.{EXT}\0\0", t!("Профиль WinRust", "WinRust profile")).encode_utf16().collect()
}

/// The Save dialog, starting in `dir` with `name`; the chosen path.
unsafe fn ask_save(owner: HWND, dir: &std::path::Path, name: &str) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW};
    let _ = std::fs::create_dir_all(dir);
    let mut file = [0u16; 1024];
    for (i, c) in name.encode_utf16().take(file.len() - 1).enumerate() {
        file[i] = c;
    }
    let (filter, dir_w, ext) = (filter(), wide(&dir.to_string_lossy()), wide(EXT));
    let mut ofn: OPENFILENAMEW = zeroed();
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.lpstrInitialDir = dir_w.as_ptr();
    ofn.lpstrDefExt = ext.as_ptr();
    ofn.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    (GetSaveFileNameW(&mut ofn) != 0).then(|| PathBuf::from(String::from_utf16_lossy(&file[..file.iter().position(|&c| c == 0).unwrap_or(0)])))
}

unsafe fn ask_open(owner: HWND) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW};
    let mut file = [0u16; 1024];
    let filter = filter();
    let mut ofn: OPENFILENAMEW = zeroed();
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    (GetOpenFileNameW(&mut ofn) != 0).then(|| PathBuf::from(String::from_utf16_lossy(&file[..file.iter().position(|&c| c == 0).unwrap_or(0)])))
}

unsafe fn say(owner: HWND, text: &str, flags: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    MessageBoxW(owner, wide(text).as_ptr(), wide(t!("Профили WinRust", "WinRust profiles")).as_ptr(), flags | MB_SETFOREGROUND)
}

/// Bar settings › "Save these settings as…": into the profiles folder, under the name typed.
pub(crate) unsafe fn save_as(owner: HWND) {
    let d = Dirs::current();
    let Some(path) = ask_save(owner, &d.saved_dir(), t!("Мой профиль", "My profile")) else { return };
    if let Err(e) = profile::export(&path, &d) {
        say(owner, &tf!("Не удалось сохранить профиль: {e}", "Could not save the profile: {e}"), MB_ICONWARNING);
    }
}

/// Bar settings › "Export to a file…": anywhere (a USB stick, a shared folder).
pub(crate) unsafe fn export_file(owner: HWND) {
    let d = Dirs::current();
    let docs = d.userprofile.join("Documents");
    let Some(path) = ask_save(owner, &docs, &format!("WinRust {}", t!("профиль", "profile"))) else { return };
    match profile::export(&path, &d) {
        Ok(n) => say(owner, &tf!("Сохранено: {} ({n} файлов настроек).\nНа другом ПК: Настройки панели › Профили › Импорт, или положите файл рядом с установщиком.", "Saved: {} ({n} settings files).\nOn another PC: Bar settings › Profiles › Import, or put the file next to the installer.", path.display()), MB_ICONINFORMATION),
        Err(e) => say(owner, &tf!("Не удалось сохранить профиль: {e}", "Could not save the profile: {e}"), MB_ICONWARNING),
    };
}

/// Bar settings › "Import from a file…".
pub(crate) unsafe fn import_file(owner: HWND) {
    if let Some(path) = ask_open(owner) {
        apply(owner, &path);
    }
}

pub(crate) fn delete(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
}

/// Applies the profile in `path`: asks about its mods (they run programs), says what happened, starts the bar again.
pub(crate) unsafe fn apply(owner: HWND, path: &std::path::Path) {
    let p = match profile::read(path) {
        Ok(p) => p,
        Err(e) => {
            say(owner, &tf!("Это не профиль WinRust: {e}", "This is not a WinRust profile: {e}"), MB_ICONWARNING);
            return;
        }
    };
    let mods = p.mods();
    let with_mods = !mods.is_empty()
        && say(owner, &tf!("В профиле есть моды: {}.\nМоды запускают программы по сочетаниям клавиш и при входе. Добавить их? Если профиль не ваш, выберите «Нет».", "The profile has mods: {}.\nMods start programs from hotkeys and at sign-in. Add them too? If the profile is not your own, choose No.", mods.join(", ")), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES;
    let rep = match profile::import(path, &Dirs::current(), Options { mods: with_mods }) {
        Ok(r) => r,
        Err(e) => {
            say(owner, &tf!("Не удалось применить профиль: {e}", "Could not apply the profile: {e}"), MB_ICONWARNING);
            return;
        }
    };
    let mut text = tf!("Профиль применён: {} файлов настроек.", "Profile applied: {} settings files.", rep.written);
    if !rep.missing.is_empty() {
        text += &tf!("\n{} закреплённых программ нет на этом ПК: их плитки появятся, когда программы будут установлены.", "\n{} pinned apps are not on this PC: their tiles come alive once the apps are installed.", rep.missing.len());
    }
    if !rep.failed.is_empty() {
        text += &tf!("\nНе записаны: {}", "\nNot written: {}", rep.failed.join(", "));
    }
    text += t!("\nПрежние настройки сохранены в WinRust\\profile-backups.\nПанель перезапустится.", "\nThe settings before are kept in WinRust\\profile-backups.\nThe bar starts again now.");
    say(owner, &text, MB_ICONINFORMATION);
    restart();
}

/// The bar and the search card read their settings when they start: both start again. The new bar waits for this one
/// to go (`--after`), and keeps its administrator rights; the search card runs with the user's own.
unsafe fn restart() {
    let launcher = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join(r"rs-search\rs-launcher.exe")).filter(|p| p.is_file());
    if let Some(l) = launcher {
        winrust_common::proc::pids("rs-launcher.exe").into_iter().for_each(winrust_common::proc::kill);
        winrust_common::launch::program(&l.to_string_lossy());
    }
    if let Ok(me) = std::env::current_exe() {
        let _ = Command::new(me).args(["--after", &std::process::id().to_string()]).creation_flags(0x0800_0000).spawn();
    }
    DestroyWindow(BAR.load(Relaxed) as HWND); // WM_DESTROY gives the strip back and quits
}

/// `--after <pid>`: a restarted bar waits for the one before it to end (at most 15 s), so the single-instance check passes.
pub(crate) unsafe fn wait_for_previous() {
    use windows_sys::Win32::System::Threading::{PROCESS_SYNCHRONIZE, WaitForSingleObject};
    let Some(pid) = std::env::args().skip_while(|a| a != "--after").nth(1).and_then(|p| p.parse::<u32>().ok()) else { return };
    let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
    if !h.is_null() {
        WaitForSingleObject(h, 15_000);
        CloseHandle(h);
    }
}
