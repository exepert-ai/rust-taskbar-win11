//! The notifications under the calendar (#126): Windows keeps them, UserNotificationListener reads and dismisses them.
//! The calls wait, so they run in a thread; the flyout paints the last answer.
//!
//! Each one keeps its app (name and app id: the icon, the group, "open the app"), its title and body, and when it came.
//! The bar counts the ones not seen yet on its clock: Windows' own count went with its taskbar.
use std::collections::HashSet;
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicBool, Ordering::Relaxed},
};
use windows::UI::Notifications::{KnownNotificationBindings, Management::UserNotificationListener, Management::UserNotificationListenerAccessStatus, NotificationKinds, UserNotification};
use winrust_common::query::{self, Now};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    /// The app's id (AUMID): its icon and "open the app". Empty when Windows does not say.
    pub aumid: String,
    pub title: String,
    /// The rest of the toast's text, a paragraph a line.
    pub body: String,
    /// When it came, unix seconds (0: not known).
    pub at: u64,
}

impl Note {
    /// What groups it: the app's id, else its name.
    pub fn key(&self) -> &str {
        if self.aumid.is_empty() { &self.app } else { &self.aumid }
    }

    /// Title and body as one text (Copy text, the bar's pop-up).
    pub fn text(&self) -> String {
        match (self.title.is_empty(), self.body.is_empty()) {
            (false, false) => format!("{}\n{}", self.title, self.body),
            (false, true) => self.title.clone(),
            _ => self.body.clone(),
        }
    }
}

/// How many the bar's pop-up shows at once.
pub const ROWS: usize = 3;

/// None: not read yet or Windows does not let us.
pub static LIST: Mutex<Option<Vec<Note>>> = Mutex::new(None);
/// Windows said no (Settings › Privacy › Notifications): the list says so and offers the setting.
pub static DENIED: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);

/// Made-up notifications instead of this PC's (TOPBAR_DEMO_NOTES=1): for screenshots and the off-screen probe. Nothing
/// then reaches Windows: no dismissing, no app opened, no setting changed. "0" lists none, "n" (2 or more) the first n,
/// "denied" shows the list as when Windows does not share notifications.
pub fn demo_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TOPBAR_DEMO_NOTES").is_some())
}

fn demo_denied() -> bool {
    std::env::var("TOPBAR_DEMO_NOTES").is_ok_and(|v| v == "denied")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn demo() -> Vec<Note> {
    let now = now_secs();
    let n = |id: u32, app: &str, title: &str, body: &str, ago: u64| Note { id, app: app.into(), aumid: format!("demo.{}", app.to_lowercase()), title: title.into(), body: body.into(), at: now.saturating_sub(ago) };
    let count = match std::env::var("TOPBAR_DEMO_NOTES").ok().and_then(|v| v.parse::<usize>().ok()) {
        Some(0) => 0,
        Some(c) if c > 1 => c,
        _ => usize::MAX,
    };
    let mut v = vec![
        n(9001, "Mail", "Lena Park", "Re: Saturday's ride. I'll bring the spare tubes and the pump. Meet at the bridge at seven?", 90),
        n(9002, "Calendar", "Design review in 15 minutes", "Room 4B, with Sam, Priya and Jonas", 600),
        n(9003, "Mail", "Your weekly report is ready", "Your team closed 18 issues this week. Open the report to see what moved, what is waiting on review, and who could use a hand before Friday's release.", 3_700),
        n(9004, "Teams", "Priya Nair", "Can you look at the deck before three?", 5_400),
        n(9005, "Teams", "Sam Ortiz", "Pushed the fix, the checks are green.", 7_300),
        n(9006, "Mail", "Your parcel has shipped", "Order 4471 arrives on Tuesday.", 90_000),
        n(9007, "Photos", "Memories from last year", "", 200_000),
    ];
    v.truncate(count);
    v
}

/// One line out of a toast's text elements.
fn one_line(parts: &[String]) -> String {
    parts.iter().flat_map(|p| p.split_whitespace()).collect::<Vec<_>>().join(" ")
}

/// A toast's text elements: the first is its title, the others its body, a paragraph each. A toast with one text has it
/// as the title.
fn split(parts: &[String]) -> (String, String) {
    let lines: Vec<String> = parts.iter().map(|p| one_line(std::slice::from_ref(p))).filter(|s| !s.is_empty()).collect();
    match lines.split_first() {
        Some((t, rest)) => (t.clone(), rest.join("\n")),
        None => (String::new(), String::new()),
    }
}

fn note(n: &UserNotification) -> windows::core::Result<Note> {
    let texts = n.Notification()?.Visual()?.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?.GetTextElements()?;
    let parts: Vec<String> = texts.into_iter().filter_map(|t| t.Text().ok().map(|s| s.to_string())).collect();
    let (title, body) = split(&parts);
    let info = n.AppInfo().ok();
    let app = info.as_ref().and_then(|a| a.DisplayInfo().ok()).and_then(|d| d.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default();
    let aumid = info.as_ref().and_then(|a| a.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default();
    let at = n.CreationTime().map_or(0, |t| winrust_common::mft::unix_of_filetime(t.UniversalTime.max(0) as u64));
    Ok(Note { id: n.Id()?, app, aumid, title, body, at })
}

/// Newest first: by time, Windows' own order (oldest first) breaking ties.
fn newest_first(mut v: Vec<Note>) -> Vec<Note> {
    v.reverse();
    v.sort_by(|a, b| b.at.cmp(&a.at));
    v
}

fn read() -> windows::core::Result<Option<Vec<Note>>> {
    if demo_on() {
        if demo_denied() {
            DENIED.store(true, Relaxed);
            return Ok(None);
        }
        return Ok(Some(LIST.lock().unwrap().clone().unwrap_or_else(demo)));
    }
    let l = UserNotificationListener::Current()?;
    let allowed = l.GetAccessStatus()? == UserNotificationListenerAccessStatus::Allowed;
    DENIED.store(!allowed, Relaxed);
    if !allowed {
        return Ok(None);
    }
    let all = l.GetNotificationsAsync(NotificationKinds::Toast)?.join()?;
    Ok(Some(newest_first(all.into_iter().filter_map(|n| note(&n).ok()).collect())))
}

/// Takes a new read: the list, what counts as seen, and a word to the bar when its count changed.
fn take(v: Option<Vec<Note>>) {
    let before = unread();
    if let Some(v) = &v {
        remember(&mut SEEN_BY_USER.lock().unwrap(), v, VIEWING.load(Relaxed));
    }
    *LIST.lock().unwrap() = v;
    if unread() != before {
        tell_bar();
    }
}

/// Runs `f` on the listener (if given), then reads the list again. One thread at a time.
fn run(f: Option<Box<dyn FnOnce(&UserNotificationListener) + Send>>) {
    if cfg!(test) {
        return; // tests change the list by hand: never this PC's notifications
    }
    if BUSY.swap(true, Relaxed) && f.is_none() {
        return;
    }
    std::thread::spawn(move || {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        if !demo_on() && let (Some(f), Ok(l)) = (f, UserNotificationListener::Current()) {
            f(&l);
        }
        take(read().ok().flatten());
        BUSY.store(false, Relaxed);
    });
}

pub fn refresh() {
    if demo_on() && LIST.lock().unwrap().is_none() {
        // at once: the flyout opening picks its height from it
        if demo_denied() {
            DENIED.store(true, Relaxed);
        } else {
            take(Some(demo()));
        }
    }
    run(None);
}

// ---------- what the user has seen: the count on the clock ----------

/// The notifications the user has had in front of them: none until the first read, which counts as seen (the bar just
/// started: what was there before is not news).
static SEEN_BY_USER: Mutex<Option<HashSet<u32>>> = Mutex::new(None);
/// The clock's flyout is open: what it lists is being seen.
static VIEWING: AtomicBool = AtomicBool::new(false);

fn remember(seen: &mut Option<HashSet<u32>>, now: &[Note], viewing: bool) {
    match seen {
        None => *seen = Some(now.iter().map(|n| n.id).collect()),
        Some(s) if viewing => s.extend(now.iter().map(|n| n.id)),
        Some(_) => {}
    }
}

fn unseen(seen: &Option<HashSet<u32>>, now: &[Note]) -> usize {
    seen.as_ref().map_or(0, |s| now.iter().filter(|n| !s.contains(&n.id)).count())
}

/// How many came that the user has not looked at.
pub fn unread() -> usize {
    let list = LIST.lock().unwrap();
    unseen(&SEEN_BY_USER.lock().unwrap(), list.as_deref().unwrap_or(&[]))
}

/// The clock's flyout opened (true) or closed: while it is open, everything it lists counts as seen.
pub fn viewing(on: bool) {
    VIEWING.store(on, Relaxed);
    if on {
        let before = unread();
        if let Some(v) = LIST.lock().unwrap().as_deref() {
            remember(&mut SEEN_BY_USER.lock().unwrap(), v, true);
        }
        if before != 0 {
            tell_bar();
        }
    }
}

/// The bar draws its clock again (the count changed). Any thread.
fn tell_bar() {
    let bar = super::BAR.load(Relaxed);
    if bar != 0 {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(bar as _, super::TOAST, 1, 0) };
    }
}

// ---------- pop-ups (when Explorer is not there to show them) ----------

/// Notifications that came since the last look, for the bar's pop-up.
pub static FRESH: Mutex<Vec<Note>> = Mutex::new(Vec::new());
static SEEN: Mutex<Option<Vec<u32>>> = Mutex::new(None);

/// What is new in `now`; the first look only remembers.
fn fresh(seen: &mut Option<Vec<u32>>, now: &[Note]) -> Vec<Note> {
    let old = seen.replace(now.iter().map(|n| n.id).collect());
    old.map(|o| now.iter().filter(|n| !o.contains(&n.id)).cloned().collect()).unwrap_or_default()
}

/// What the bar wants from the watcher, set every second: pop-ups (no Explorer to show them) and the count on the clock.
static WANT_POPUPS: AtomicBool = AtomicBool::new(false);
static WATCHING: AtomicBool = AtomicBool::new(false);

/// The bar's wishes, every second; the first call starts the watcher.
pub fn want(popups: bool) {
    WANT_POPUPS.store(popups, Relaxed);
    if !WATCHING.swap(true, Relaxed) {
        std::thread::spawn(watch);
    }
}

/// Reads the list once: the count on the clock, and (when wanted) the new ones to pop up; nothing pops up over a game, a
/// presentation or in quiet hours.
fn poll_now() {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    if let Ok(Some(v)) = read() {
        let new = fresh(&mut SEEN.lock().unwrap(), &v);
        take(Some(v));
        let mut quns = 0;
        let free = unsafe { windows_sys::Win32::UI::Shell::SHQueryUserNotificationState(&mut quns) } < 0 || quns == 5; // QUNS_ACCEPTS_NOTIFICATIONS
        if WANT_POPUPS.load(Relaxed) && !new.is_empty() && free {
            FRESH.lock().unwrap().extend(new.into_iter().take(ROWS));
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(super::BAR.load(Relaxed) as _, super::TOAST, 0, 0) };
        }
    }
    BUSY.store(false, Relaxed);
}

/// Waits for Windows to note a new notification, then reads the list. Windows writes each app's
/// LastNotificationAddedTime under HKCU\...\Notifications\Settings when one comes; the wait costs nothing. Reading on a
/// timer instead kept Windows' notification service busy: a read of 40 took it about 4 s of work, back to back.
/// The list is read anyway every 10 minutes (one dismissed in Windows' own center changes no value).
fn watch() {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_FAILED};
    use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME, RegNotifyChangeKeyValue, RegOpenKeyExW};
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
    poll_now();
    let path: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings".encode_utf16().chain(Some(0)).collect();
    let mut hk: HKEY = std::ptr::null_mut();
    let ev = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    let opened = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_NOTIFY, &mut hk) } == 0;
    loop {
        let armed = opened && !ev.is_null() && unsafe { RegNotifyChangeKeyValue(hk, 1, REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME, ev, 1) } == 0;
        if armed {
            if unsafe { WaitForSingleObject(ev, 10 * 60_000) } == WAIT_FAILED {
                std::thread::sleep(std::time::Duration::from_secs(60));
            }
        } else {
            std::thread::sleep(std::time::Duration::from_secs(10 * 60)); // no key to watch: the slow read alone
        }
        std::thread::sleep(std::time::Duration::from_millis(400)); // one toast writes a few values: one read for them
        poll_now();
        if demo_on() {
            break;
        }
    }
    if !ev.is_null() {
        unsafe { CloseHandle(ev) };
    }
}

// ---------- groups and times, for the list ----------

/// One app's notifications, newest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub key: String,
    pub app: String,
    pub aumid: String,
    pub notes: Vec<Note>,
}

/// The list (newest first) by app, the app whose latest came last at the bottom.
pub fn groups(list: &[Note]) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    for n in list {
        match out.iter_mut().find(|g| g.key == n.key()) {
            Some(g) => g.notes.push(n.clone()),
            None => out.push(Group { key: n.key().to_string(), app: n.app.clone(), aumid: n.aumid.clone(), notes: vec![n.clone()] }),
        }
    }
    out
}

/// A stable number for a group (its key), for the flyout's actions.
pub fn key_hash(key: &str) -> u64 {
    key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// How long ago: "now", "5 min", "2 h" (today), "Yesterday", a weekday this week, "4 Dec", "4 Dec 2025".
pub fn ago(at: u64, now: Now) -> String {
    if at == 0 {
        return String::new();
    }
    let d = now.unix.saturating_sub(at);
    if d < 60 {
        return t!("сейчас", "now", ja: "今", pt: "agora", zh: "刚刚", es: "ahora", de: "jetzt", fr: "maintenant", tr: "şimdi", tw: "剛剛").into();
    }
    if d < 3600 {
        return format!("{} {}", d / 60, t!("мин", "min", ja: "分", pt: "min", zh: "分钟", es: "min", de: "Min.", fr: "min", tr: "dk", tw: "分鐘"));
    }
    let (day, today) = ((at as i64 + now.offset).div_euclid(86400), (now.unix as i64 + now.offset).div_euclid(86400));
    if day == today {
        return format!("{} {}", d / 3600, t!("ч", "h", ja: "時間", pt: "h", zh: "小时", es: "h", de: "Std.", fr: "h", tr: "sa", tw: "小時"));
    }
    if day == today - 1 {
        return t!("Вчера", "Yesterday", ja: "昨日", pt: "Ontem", zh: "昨天", es: "Ayer", de: "Gestern", fr: "Hier", tr: "Dün", tw: "昨天").into();
    }
    if today - day < 7 {
        let names = [
            t!("Пн", "Mon", ja: "月", pt: "seg", zh: "周一", es: "lun", de: "Mo", fr: "lun", tr: "Pzt", tw: "週一"),
            t!("Вт", "Tue", ja: "火", pt: "ter", zh: "周二", es: "mar", de: "Di", fr: "mar", tr: "Sal", tw: "週二"),
            t!("Ср", "Wed", ja: "水", pt: "qua", zh: "周三", es: "mié", de: "Mi", fr: "mer", tr: "Çar", tw: "週三"),
            t!("Чт", "Thu", ja: "木", pt: "qui", zh: "周四", es: "jue", de: "Do", fr: "jeu", tr: "Per", tw: "週四"),
            t!("Пт", "Fri", ja: "金", pt: "sex", zh: "周五", es: "vie", de: "Fr", fr: "ven", tr: "Cum", tw: "週五"),
            t!("Сб", "Sat", ja: "土", pt: "sáb", zh: "周六", es: "sáb", de: "Sa", fr: "sam", tr: "Cmt", tw: "週六"),
            t!("Вс", "Sun", ja: "日", pt: "dom", zh: "周日", es: "dom", de: "So", fr: "dim", tr: "Paz", tw: "週日"),
        ];
        return names[(day + 3).rem_euclid(7) as usize].into(); // 1 Jan 1970 was a Thursday
    }
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let ((y, m, dd), (ty, _, _)) = (query::civil_from_days(day), query::civil_from_days(today));
    let mon = MONTHS[(m as usize).saturating_sub(1).min(11)];
    if y == ty { format!("{dd} {mon}") } else { format!("{dd} {mon} {y}") }
}

// ---------- what the list does ----------

pub fn find(id: u32) -> Option<Note> {
    LIST.lock().unwrap().iter().flatten().find(|n| n.id == id).cloned()
}

/// Brings the app that sent it forward (by its app id) and lets the notification go, as Windows does on a click.
/// False when there is no app to open (no app id, or the made-up list): the caller shows the whole text instead.
pub fn open_app(id: u32) -> bool {
    let Some(n) = find(id) else { return false };
    if n.aumid.is_empty() || demo_on() {
        return false;
    }
    let path: Vec<u16> = format!(r"shell:AppsFolder\{}", n.aumid).encode_utf16().chain(Some(0)).collect();
    unsafe { super::activate::open(&path) };
    dismiss(id);
    true
}

pub fn dismiss(id: u32) {
    dismiss_many(vec![id]);
}

/// Lets these notifications go: they leave the list at once; the read after corrects it.
pub fn dismiss_many(ids: Vec<u32>) {
    if let Some(v) = LIST.lock().unwrap().as_mut() {
        v.retain(|n| !ids.contains(&n.id));
    }
    run(Some(Box::new(move |l| {
        for id in ids {
            let _ = l.RemoveNotification(id);
        }
    })));
}

pub fn clear() {
    let ids: Vec<u32> = LIST.lock().unwrap().as_mut().map(|v| v.drain(..).map(|n| n.id).collect()).unwrap_or_default();
    run(Some(Box::new(move |l| {
        let _ = l.ClearNotifications(); // fails for an unpackaged app like this one: they came back on the next look (#315)
        for id in ids {
            let _ = l.RemoveNotification(id);
        }
    })));
}

// ---------- an app's notifications on or off (Windows' own setting) ----------

fn settings_key(aumid: &str) -> Vec<u16> {
    format!(r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\{aumid}").encode_utf16().chain(Some(0)).collect()
}

/// The app's "Enabled" value as it is (None: not set), or Err when the key cannot be opened.
fn enabled_value(aumid: &str) -> Result<Option<u32>, ()> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let (mut v, mut n) = (0u32, 4u32);
    let name: Vec<u16> = "Enabled\0".encode_utf16().collect();
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, settings_key(aumid).as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut v as *mut u32 as _, &mut n) };
    match r {
        0 => Ok(Some(v)),
        2 => Ok(None), // ERROR_FILE_NOT_FOUND: the key or the value is not there
        _ => Err(()),
    }
}

/// Sets the app's "Enabled" value (Some) or takes it away (None), as Windows' Settings › Notifications does.
fn set_enabled(aumid: &str, v: Option<u32>) -> bool {
    use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW};
    let name: Vec<u16> = "Enabled\0".encode_utf16().collect();
    let mut hk: HKEY = std::ptr::null_mut();
    unsafe {
        if RegCreateKeyExW(HKEY_CURRENT_USER, settings_key(aumid).as_ptr(), 0, std::ptr::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, std::ptr::null(), &mut hk, std::ptr::null_mut()) != 0 {
            return false;
        }
        let r = match v {
            Some(v) => RegSetValueExW(hk, name.as_ptr(), 0, REG_DWORD, &v as *const u32 as _, 4),
            None => match RegDeleteValueW(hk, name.as_ptr()) {
                2 => 0, // not there: nothing to take away
                r => r,
            },
        };
        RegCloseKey(hk);
        r == 0
    }
}

/// Turns the app's notifications off. Some(what the value was), for Undo; None when it could not be changed.
pub fn turn_off(aumid: &str) -> Option<Option<u32>> {
    if demo_on() {
        return Some(None);
    }
    let was = enabled_value(aumid).ok()?;
    set_enabled(aumid, Some(0)).then_some(was)
}

/// Puts the app's setting back as it was before `turn_off`.
pub fn undo_turn_off(aumid: &str, was: Option<u32>) -> bool {
    demo_on() || set_enabled(aumid, was)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(id: u32, app: &str, at: u64) -> Note {
        Note { id, app: app.into(), aumid: if app.is_empty() { String::new() } else { format!("Co.{app}") }, title: format!("t{id}"), body: String::new(), at }
    }

    #[test]
    fn only_what_came_since_the_last_look_is_fresh() {
        let ids = |v: Vec<Note>| v.iter().map(|n| n.id).collect::<Vec<_>>();
        let mut seen = None;
        assert!(fresh(&mut seen, &[n(1, "a", 0), n(2, "a", 0)]).is_empty()); // the bar just started
        assert_eq!(ids(fresh(&mut seen, &[n(3, "a", 0), n(2, "a", 0)])), [3]);
        assert!(fresh(&mut seen, &[n(2, "a", 0)]).is_empty());
    }

    #[test]
    fn toast_lines_become_one() {
        assert_eq!(one_line(&["Title".into(), "two\r\n lines".into(), String::new()]), "Title two lines");
    }

    #[test]
    fn the_first_text_is_the_title_the_rest_the_body() {
        assert_eq!(split(&["  Lena ".into(), "see you\r\n at 7".into(), String::new(), "bring the pump".into()]), ("Lena".into(), "see you at 7\nbring the pump".into()));
        assert_eq!(split(&["only one".into()]), ("only one".into(), String::new()));
        assert_eq!(split(&[]), (String::new(), String::new()));
        let both = Note { title: "T".into(), body: "B".into(), ..Default::default() };
        assert_eq!(both.text(), "T\nB");
        assert_eq!(Note { body: "B".into(), ..Default::default() }.text(), "B");
    }

    #[test]
    fn newest_first_keeps_windows_order_for_the_same_time() {
        let v = newest_first(vec![n(1, "a", 100), n(2, "b", 300), n(3, "a", 100), n(4, "c", 200)]);
        assert_eq!(v.iter().map(|n| n.id).collect::<Vec<_>>(), [2, 4, 3, 1]);
    }

    #[test]
    fn groups_follow_the_newest_and_keep_their_order() {
        let list = [n(5, "Mail", 500), n(4, "Teams", 400), n(3, "Mail", 300), n(2, "", 200), n(1, "Teams", 100)];
        let g = groups(&list);
        assert_eq!(g.iter().map(|g| g.app.as_str()).collect::<Vec<_>>(), ["Mail", "Teams", ""]);
        assert_eq!(g[0].notes.iter().map(|n| n.id).collect::<Vec<_>>(), [5, 3]);
        assert_eq!(g[0].key, "Co.Mail");
        // without an app id the name groups them
        let named = [Note { id: 1, app: "X".into(), ..Default::default() }, Note { id: 2, app: "X".into(), ..Default::default() }];
        assert_eq!(groups(&named).len(), 1);
        assert_eq!(key_hash("Co.Mail"), key_hash("Co.Mail"));
        assert_ne!(key_hash("Co.Mail"), key_hash("Co.Teams"));
    }

    #[test]
    fn unread_counts_what_came_since_the_user_looked() {
        let mut seen = None;
        let first = [n(1, "a", 0), n(2, "a", 0)];
        remember(&mut seen, &first, false);
        assert_eq!(unseen(&seen, &first), 0, "the bar just started: not news");
        let more = [n(3, "a", 0), n(1, "a", 0), n(2, "a", 0)];
        remember(&mut seen, &more, false);
        assert_eq!(unseen(&seen, &more), 1);
        remember(&mut seen, &more, true); // the flyout is open
        assert_eq!(unseen(&seen, &more), 0);
        assert_eq!(unseen(&None, &more), 0, "nothing read yet: no count");
    }

    #[test]
    fn ago_reads_like_a_clock() {
        // 20 Dec 2026 12:00 UTC, a Sunday, UTC+8
        let now = Now { unix: 1_797_768_000, offset: 8 * 3600 };
        assert_eq!(ago(now.unix - 5, now), ago(now.unix - 59, now), "under a minute is now");
        assert!(ago(now.unix - 300, now).starts_with("5 "));
        assert!(ago(now.unix - 2 * 3600 - 30, now).starts_with("2 "));
        let yesterday = t!("Вчера", "Yesterday", ja: "昨日", pt: "Ontem", zh: "昨天", es: "Ayer", de: "Gestern", fr: "Hier", tr: "Dün", tw: "昨天");
        assert_eq!(ago(now.unix - 24 * 3600, now), yesterday);
        // three days back: a weekday name, not a date
        let wd = ago(now.unix - 3 * 86400, now);
        assert!(!wd.chars().any(|c| c.is_ascii_digit()), "{wd}");
        assert_eq!(ago(now.unix - 30 * 86400, now), "20 Nov");
        assert_eq!(ago(now.unix - 400 * 86400, now), "15 Nov 2025");
        assert_eq!(ago(0, now), "");
    }

    // what one read of this PC's list costs: cargo test -p topbar --release read_cost -- --ignored --nocapture
    #[test]
    #[ignore]
    fn read_cost() {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        let cpu = || {
            let (mut c, mut e, mut k, mut u) = (0u64, 0u64, 0u64, 0u64);
            unsafe { windows_sys::Win32::System::Threading::GetThreadTimes(windows_sys::Win32::System::Threading::GetCurrentThread(), &mut c as *mut u64 as _, &mut e as *mut u64 as _, &mut k as *mut u64 as _, &mut u as *mut u64 as _) };
            (k + u) / 10_000
        };
        let n = read().ok().flatten().map_or(0, |v| v.len());
        let (t, c) = (std::time::Instant::now(), cpu());
        for _ in 0..10 {
            let _ = read();
        }
        eprintln!("{n} notifications: a read takes {:?}, {} ms of CPU", t.elapsed() / 10, (cpu() - c) / 10);
        let (t, c) = (std::time::Instant::now(), cpu());
        for _ in 0..10 {
            let l = UserNotificationListener::Current().unwrap();
            let all = l.GetNotificationsAsync(NotificationKinds::Toast).unwrap().join().unwrap();
            let ids: Vec<u32> = all.into_iter().filter_map(|n| n.Id().ok()).collect();
            assert_eq!(ids.len(), n);
        }
        eprintln!("ids only: {:?}, {} ms of CPU", t.elapsed() / 10, (cpu() - c) / 10);
    }

    // writes Windows' per-app notification setting of a made-up app, then removes it:
    // cargo test -p topbar turn_off_then_undo -- --ignored
    #[test]
    #[ignore]
    fn turn_off_then_undo_leaves_the_setting_as_it_was() {
        let app = "WinRust.Test.NotesUndo";
        assert_eq!(enabled_value(app), Ok(None));
        let was = turn_off(app).expect("written");
        assert_eq!(was, None);
        assert_eq!(enabled_value(app), Ok(Some(0)));
        assert!(undo_turn_off(app, was));
        assert_eq!(enabled_value(app), Ok(None));
        // and a value that was there comes back
        assert!(set_enabled(app, Some(1)));
        let was = turn_off(app).unwrap();
        assert_eq!(was, Some(1));
        assert!(undo_turn_off(app, was));
        assert_eq!(enabled_value(app), Ok(Some(1)));
        let key: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\WinRust.Test.NotesUndo".encode_utf16().chain(Some(0)).collect();
        unsafe { windows_sys::Win32::System::Registry::RegDeleteKeyW(windows_sys::Win32::System::Registry::HKEY_CURRENT_USER, key.as_ptr()) };
    }
}
