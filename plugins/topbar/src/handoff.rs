//! topbar: screenshot keys while a window of the bar has the keyboard (Start, Bar settings); `capture_keys.rs` says why
//! they need help. The hook takes such a key (`on_key`), the bar gives the desktop the focus and presses the key again
//! there (`begin`), and an open flyout stays on screen for the shot (`fly::hold_for_capture`). Bar settings also lets the
//! user add keys by pressing them (`RECORDING`).
use super::*;
use crate::capture_keys::{self as ck, Combo};
use std::{
    path::Path,
    sync::{RwLock, atomic::AtomicU32},
    time::SystemTime,
};

/// Marks the keys `inject` presses: the bar's own hook lets them through to the app below.
pub(crate) const MARK: usize = 0x5752_4B48;

static KEYS: RwLock<Vec<Combo>> = RwLock::new(Vec::new()); // the user's and Rustshot's (PrtSc is always one)
type Stamps = (Option<SystemTime>, Option<SystemTime>);
static STAMP: Mutex<Option<Stamps>> = Mutex::new(None); // the two files' times at the last read; None = never read
static TAKEN: AtomicU32 = AtomicU32::new(0); // the key the hook took: its repeats and release go nowhere
pub(crate) static RECORDING: AtomicBool = AtomicBool::new(false); // Bar settings waits for a key to add
pub(crate) static REFUSED: Mutex<String> = Mutex::new(String::new()); // the last key pressed there that cannot be one

pub(crate) fn list_file() -> PathBuf {
    appdata_file("topbar-capture-keys.txt")
}

fn rustshot_file() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"rustshot\config.toml"))
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// The keys the user added in Bar settings.
pub(crate) fn own_keys() -> Vec<Combo> {
    ck::parse_list(&std::fs::read_to_string(list_file()).unwrap_or_default())
}

/// The hotkeys set in Rustshot, when it is there.
pub(crate) fn rustshot_keys() -> Vec<Combo> {
    rustshot_file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| ck::rustshot(&t)).unwrap_or_default()
}

/// Reads the keys again when either file changed. Cheap: it runs with the bar's once-a-second refresh.
pub(crate) fn refresh() {
    let now = (mtime(&list_file()), rustshot_file().and_then(|f| mtime(&f)));
    let mut st = STAMP.lock().unwrap();
    if *st == Some(now) {
        return;
    }
    *st = Some(now);
    let mut keys = own_keys();
    for c in rustshot_keys() {
        if !keys.contains(&c) {
            keys.push(c);
        }
    }
    *KEYS.write().unwrap() = keys;
}

fn save(keys: &[Combo]) {
    let f = list_file();
    let _ = if keys.is_empty() { std::fs::remove_file(f) } else { std::fs::write(f, ck::write_list(keys)) };
    *STAMP.lock().unwrap() = None;
    refresh();
}

pub(crate) fn remove(c: Combo) {
    save(&own_keys().into_iter().filter(|&k| k != c).collect::<Vec<_>>());
}

fn is_modifier(vk: u32) -> bool {
    matches!(vk as u16, VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN)
}

unsafe fn held(vk: u16) -> bool {
    GetAsyncKeyState(vk as i32) < 0
}

unsafe fn held_mods() -> u32 {
    let mut m = 0;
    for (bit, vk) in [(ck::ALT, VK_MENU), (ck::CTRL, VK_CONTROL), (ck::SHIFT, VK_SHIFT), (ck::WIN, VK_LWIN), (ck::WIN, VK_RWIN)] {
        if held(vk) {
            m |= bit;
        }
    }
    m
}

/// From the keyboard hook (its own thread), for a key nobody injected. true: the hook swallows it.
pub(crate) unsafe fn on_key(vk: u32, down: bool) -> bool {
    if is_modifier(vk) {
        return false;
    }
    if !down {
        return TAKEN.compare_exchange(vk, 0, Relaxed, Relaxed).is_ok();
    }
    if TAKEN.load(Relaxed) == vk {
        return true; // its auto-repeat: one shot per press
    }
    if !own_foreground() {
        return false;
    }
    let mods = held_mods();
    let bar = BAR.load(Relaxed) as HWND;
    if RECORDING.swap(false, Relaxed) {
        TAKEN.store(vk, Relaxed);
        PostMessageW(bar, CAPTURE_KEY, vk as usize, mods as isize);
        return true;
    }
    // the bar's own capture (Win+Shift+S, PrtSc without Explorer) has the flyout in its shot already
    if crate::snip::owned(opt(Opt::NoSnip) != 0, EXPLORER_UP.load(Relaxed), vk, true, mods & ck::WIN != 0, mods & ck::SHIFT != 0).is_some() {
        return false;
    }
    if !ck::matches(&KEYS.read().unwrap(), vk, mods) {
        return false;
    }
    TAKEN.store(vk, Relaxed);
    if mods & ck::WIN != 0 {
        WIN_ALONE.store(false, Relaxed);
        keybd_event(0xE8, 0, 0, 0); // a key between Win down and up: no Start menu on its release
        keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
    }
    PostMessageW(bar, CAPTURE_HANDOFF, vk as usize, mods as isize);
    true
}

/// CAPTURE_HANDOFF on the bar's thread: the desktop gets the focus, then the key, and an open flyout waits for the shot.
pub(crate) unsafe fn begin(bar: HWND, vk: u32, mods: u32) {
    let shell = GetShellWindow();
    let mut pid = 0;
    GetWindowThreadProcessId(shell, &mut pid);
    // no shell, or an elevated one: the key would stay where it is. PrtSc still gets the bar's own shot then.
    if shell.is_null() || winrust_common::proc::pid_elevated(pid) == Some(true) {
        if vk == ck::VK_SNAPSHOT {
            screenshot_notice(bar);
        }
        return;
    }
    fly::hold_for_capture(shell);
    SetForegroundWindow(shell);
    thread::spawn(move || {
        thread::sleep(std::time::Duration::from_millis(40)); // the focus has moved before the key comes
        inject(vk, mods);
    });
}

fn key_input(vk: u16, up: bool) -> INPUT {
    // keys of the extended set (E0 prefix); apps that read the scan code tell PrtSc and the Win keys apart by it
    let ext = matches!(vk, VK_SNAPSHOT | VK_LWIN | VK_RWIN | VK_INSERT | VK_DELETE | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_RCONTROL | VK_RMENU);
    let mut i: INPUT = unsafe { zeroed() };
    i.r#type = INPUT_KEYBOARD;
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
    i.Anonymous.ki = KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 } | if ext { KEYEVENTF_EXTENDEDKEY } else { 0 }, time: 0, dwExtraInfo: MARK };
    i
}

/// Presses the combo for the app in front. A modifier the user still holds gets only its press (its real release
/// follows); one already let go is pressed and released, so none is left down.
unsafe fn inject(vk: u32, mods: u32) {
    let (mut seq, mut after) = (Vec::new(), Vec::new());
    for (bit, l, r) in [(ck::CTRL, VK_LCONTROL, VK_RCONTROL), (ck::ALT, VK_LMENU, VK_RMENU), (ck::SHIFT, VK_LSHIFT, VK_RSHIFT), (ck::WIN, VK_LWIN, VK_RWIN)] {
        if mods & bit == 0 {
            continue;
        }
        if held(r) {
            seq.push(key_input(r, false));
        } else if held(l) {
            seq.push(key_input(l, false));
        } else {
            seq.push(key_input(l, false));
            after.push(key_input(l, true));
        }
    }
    seq.push(key_input(vk as u16, false));
    seq.push(key_input(vk as u16, true));
    seq.extend(after.into_iter().rev());
    SendInput(seq.len() as u32, seq.as_ptr(), size_of::<INPUT>() as i32);
}

/// CAPTURE_KEY: the key pressed while Bar settings waited for one. Esc only stops waiting.
pub(crate) fn recorded(vk: u32, mods: u32) {
    let c = Combo { mods, vk };
    let mut refused = REFUSED.lock().unwrap();
    refused.clear();
    if vk == VK_ESCAPE as u32 && mods == 0 {
        return;
    }
    if !ck::accepts(c) {
        *refused = ck::name(c);
        return;
    }
    drop(refused);
    let mut keys = own_keys();
    if !keys.contains(&c) {
        keys.push(c);
        save(&keys);
    }
}
