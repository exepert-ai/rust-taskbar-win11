//! "Run as administrator" from the bar. The bar itself runs elevated, so its own `runas` passes without a UAC prompt, and a
//! program planted behind a shortcut the user can write would get admin rights silently. A copy of the bar with the desktop
//! user's token asks instead, so Windows always shows the prompt. (From WinRust 5b0145bb.)

use super::*;

const FLAG: &str = "--runas";

/// Runs `file` (a program or a shortcut) as administrator, after the UAC prompt.
pub(crate) unsafe fn runas(file: &str) {
    AllowSetForegroundWindow(u32::MAX); // else the prompt only flashes behind other windows
    // no fallback to the bar's own `runas`: nothing starting is better than starting without a prompt
    if let Ok(me) = std::env::current_exe() {
        winrust_common::launch::executable_args(&me, &[FLAG, file]);
    }
}

fn asked(mut args: impl Iterator<Item = std::ffi::OsString>) -> Option<String> {
    if args.next()? != FLAG {
        return None;
    }
    args.next()?.into_string().ok()
}

/// The copy's side (`topbar --runas <file>`): false when this process was not started for it.
pub(crate) fn run_child() -> bool {
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
    let Some(file) = asked(std::env::args_os().skip(1)) else { return false };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let (verb, file) = (wide("runas"), wide(&file));
        let mut info: SHELLEXECUTEINFOW = zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOASYNC; // this process ends right after
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        ShellExecuteExW(&mut info);
    }
    true
}

#[test]
fn the_copy_acts_only_on_its_own_flag() {
    let args = |v: &[&str]| asked(v.iter().map(std::ffi::OsString::from));
    assert_eq!(args(&["--runas", r"C:\a b\x.lnk"]).as_deref(), Some(r"C:\a b\x.lnk"));
    assert_eq!(args(&["--runas"]), None);
    assert_eq!(args(&["--restore", "--runas"]), None);
    assert_eq!(args(&[]), None);
}
