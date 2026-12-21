// Own flyouts instead of the stock Windows ones: Start (search + all apps + power), Wi-Fi, volume, battery
// (+ brightness), calendar. One popup window; what it shows depends on `Kind`.
mod appicons;
mod start;
mod radio;
mod calendar;
mod tiles;
mod menus;
mod draw;
mod bench; // `--bench start`: Start's frames timed off screen
mod sprites; // icons and labels drawn once, blended every frame
mod frames; // the frame clock: one frame per refresh of the screen while something moves
use frames::*;
use sprites::*;
pub(crate) use bench::bench;
pub(crate) use start::{card_palette, card_tint, clear_group_colors, group_color_count, start_icon_px};
use bench::*;
mod resize; // Start resized by its edges and Ctrl+arrows
mod start_menu; // Start's own right-click menu
mod wsearch; // text inside files, through Windows Search
mod files; // files, folders and text hits in Start's search
mod notes; // the notifications under the calendar
pub(crate) mod art; // the music card's cover: read from the player's media session, decoded and blended
use start_menu::*;
pub(crate) use appicons::*;
pub(crate) use start::*;
use radio::*;
use resize::*;
use calendar::*;
use tiles::*;
pub(crate) use menus::*;
use draw::{back_pixels, cached_icon, free_back, light_frame, light_into, paint, render, render_parts}; // ours, not the bar's of the same name
use super::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{
    Condvar, Mutex, OnceLock, mpsc,
    atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::{Acquire, Relaxed, Release}},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Quick,
    Wifi,
    Cal,
    Start,
    Menu, // right-click menu of the bar
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    VolSlide,
    Outputs,
    BrightSlide,
    Mute,
    WifiSwitch,
    WifiScan, // look for networks again
    Tile(u8),
    WifiMore,
    Net(usize),
    NetOff, // the connected network's Disconnect button (shown on hover)
    Ctx(u8), // an item of the Wi-Fi panel's right-click menu
    Settings(&'static str),
    Menu(u8),
    MenuClose(u8), // the × of a closable menu row
    CalPrev,
    CalNext,
    CalToday,
    CalDay(i32), // a day of the shown month: the reminders below are for it
    RemAdd,
    RemDel(usize), // the picked day's reminder, by row
    Note(u32), // dismiss this notification
    NoteOpen(u32), // open the app that sent it (or show all of its text)
    NoteClear,
    NoteText(u32),      // a card's ˅: all of its text, or two lines again
    NoteGroup(u64),     // an app's stack opens, or its open group closes (by notif::key_hash)
    NoteGroupClear(u64), // the × of a stack or an open group: all of that app's
    NoteMenu(u8),       // a row of a notification's right-click menu
    NoteUndo,           // "Undo" after turning an app's notifications off
    NoteThumb,          // the list's scrollbar
    App(usize), // index into the filtered list
    PinItem(usize), // top-level Pinned Start App or Pinned Group index
    PinGroupBackdrop, // dimmed area behind an open Pinned Group card
    PinGroupCard, // empty area inside an open Pinned Group card
    PinGroupTitle, // editable group title inside an open Pinned Group card
    PinGroupMember(usize), // member tile inside an open Pinned Group card
    PinSlot(usize), // an app tile under a group's heading (sections style): index into start::pin_slots()
    AllPage, // "All apps ›" / "‹ Back" on a section heading: switches between the Pinned and the A-Z page
    GroupHead(usize), // a group's heading in the sections style (`items` index): grab it to move the whole group
    Power(u8),  // 0 lock, 1 sleep, 2 restart, 3 shut down
    Media(u8),  // the music card: 0 previous, 1 play / pause, 2 next, 6 the progress bar, 7 the player in front, 8 / 9 the previous / next player
    Keyboard,   // the on-screen keyboard button in the Start search field
    Store,      // the mod store banner, always at the top of Start
    SMenu(u8, u16, u8), // Start's right-click menu: panel (0 the menu, 1 its submenu), row, colour cell (0: the row)
    SMenuOff,           // all of Start beside the open menu: a click there only closes it
    File(usize),        // a search's file, folder or text hit: index into files::file_rows
    More(u8),           // "More" under a search section (0 apps, 1 files, 2 folders, 3 inside files)
}

#[derive(Clone, Copy)]
struct OpenPinGroup {
    idx: usize,
    from: RECT,
    t0: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PinDragSrc {
    Top(usize),
    Member { group: usize, member: usize },
}

#[derive(Clone, Copy)]
struct PinDrag {
    src: PinDragSrc,
    down: (i32, i32),
    cur: (i32, i32),
    active: bool,
    dirty: bool,
}

struct Net {
    ssid: String,
    q: i32,
    secure: bool,
    profile: Option<String>,
    connected: bool,
    auth: i32,
    g: windows_sys::core::GUID, // the adapter that sees it
}

struct Conn {
    ssid: String,
    auth: i32,
    q: i32,
    rx: u32, // Mbps
    tx: u32,
    phy: &'static str,
}

#[derive(Clone)]
struct AppEntry {
    name: String,
    lower: String,
    path: Vec<u16>,
    path_str: String,
    is_store: bool,
    is_group: bool,
    installed: u64, // when it was installed, unix seconds (0: not known)
}

impl AppEntry {
    fn new(name: String, path: Vec<u16>) -> Self {
        let lower = name.to_lowercase();
        let path_str = wstr(&path);
        let is_store = path_str.starts_with("shell:");
        let is_group = path_str.starts_with(GROUP);
        Self { name, lower, path, path_str, is_store, is_group, installed: 0 }
    }
}

static APPS: Mutex<Vec<AppEntry>> = Mutex::new(Vec::new()); // Start menu shortcuts + precomputed search keys
static APPS_GEN: AtomicU64 = AtomicU64::new(0);
static LAST_APPS_LOAD: AtomicU64 = AtomicU64::new(0);
static APPS_LOADING: AtomicBool = AtomicBool::new(false);
static START_HW: AtomicIsize = AtomicIsize::new(0); // current open Start HWND for background worker notifications
pub static PREVIEW: AtomicBool = AtomicBool::new(false); // `--preview`: stays open without focus
const READS_READY: u32 = WM_APP + 1;
const WIFI_CHANGED: u32 = WM_APP + 2;
const BRIGHTNESS_CHANGED: u32 = WM_APP + 3;
static READ_TARGET: AtomicIsize = AtomicIsize::new(0);
#[cfg(test)]
const ROWS: usize = 10;
const WM_APP_ICON: u32 = WM_APP + 20;
const WM_APP_APPS: u32 = WM_APP + 21;
const ICON_CACHE_CAP: usize = 4096; // every Start entry is pre-warmed now: the cache must hold the whole list

struct IconQueue {
    fifo: VecDeque<(Vec<u16>, i32)>,
    queued: HashSet<Vec<u16>>,
}

static ICON_WORK: OnceLock<(Mutex<IconQueue>, Condvar)> = OnceLock::new();
static ICON_DONE: Mutex<Vec<(Vec<u16>, isize)>> = Mutex::new(Vec::new());

/// Start's height below its app list: a 12 px gap, then the footer line with the power buttons (h - 52 .. h - 12,
/// `footer_hint` and the Power rects). It was 112, which left an empty band of 60 px over the footer.
const START_FOOT: i32 = 64;
const GRID_H: i32 = 82;

/// Tiles per row in Start's grids: the bar's "Tile columns" choice, 6 unless 4..=12 is picked.
fn grid_cols() -> usize {
    match crate::opt(crate::Opt::StartCols) {
        1 => auto_cols(start_w() - if column_mode() { COL_W } else { 0 }, group_tiles(), auto_target(), sections_mode()), // Auto: as many as the pins' width holds
        v => cols_for(v),
    }
}

fn cols_for(v: u32) -> usize {
    if (4..=12).contains(&v) { v as usize } else { 6 }
}

thread_local! {
    static FLY: Cell<Option<Kind>> = const { Cell::new(None) };
    static FH: Cell<HWND> = const { Cell::new(null_mut()) };
    static DEACT: Cell<(Option<Kind>, u64)> = const { Cell::new((None, 0)) }; // panel closed by losing focus, and when
    static HOLD: Cell<Option<(crate::capture_keys::Hold, u64, HWND)>> = const { Cell::new(None) }; // kept open for a screenshot: how far, since when, the desktop
    static CAL: Cell<(i32, i32)> = const { Cell::new((2026, 1)) };
    static SELDAY: Cell<(i32, i32, i32)> = const { Cell::new((0, 0, 0)) }; // the day clicked in the month; 0 = today
    static REM_TEXT: RefCell<String> = const { RefCell::new(String::new()) }; // the reminder being typed
    static REM_PAST: Cell<bool> = const { Cell::new(false) }; // the last Add was refused: that time has passed
    static NETS: RefCell<Vec<Net>> = const { RefCell::new(Vec::new()) };
    static CONN: RefCell<Option<Conn>> = const { RefCell::new(None) };
    static NO_ACCESS: Cell<bool> = const { Cell::new(false) };
    static NET_READY: Cell<bool> = const { Cell::new(false) };
    static BRIGHT: Cell<i32> = const { Cell::new(-1) }; // -1 = no controllable display
    static PASS: RefCell<Option<(usize, String)>> = const { RefCell::new(None) };
    static NOTE: RefCell<String> = const { RefCell::new(String::new()) };
    static CONNECTING: RefCell<Option<(String, u64)>> = const { RefCell::new(None) }; // the network being joined and since when: its row animates
    static CTX: RefCell<Option<(String, i32, i32, u64)>> = const { RefCell::new(None) }; // Wi-Fi right-click menu: network (by name: the list reorders), x, y (px), opened at
    static QUERY: RefCell<String> = const { RefCell::new(String::new()) };
    static QUERY_GEN: Cell<u64> = const { Cell::new(0) };
    static PINNED_GEN: Cell<u64> = const { Cell::new(0) };
    static OPEN_GROUP_GEN: Cell<u64> = const { Cell::new(0) };
    #[allow(clippy::type_complexity)]
    static FILTER_CACHE: RefCell<Option<((u64, u64, u64, u64, u64), Vec<usize>, usize)>> = const { RefCell::new(None) };
    static SCROLL_Y: Cell<i32> = const { Cell::new(0) };
    static SELALL: Cell<bool> = const { Cell::new(false) }; // Ctrl+A in the search: the next key replaces the query
    static ICONS: RefCell<HashMap<Vec<u16>, HICON>> = RefCell::new(HashMap::new()); // by path: the app list is reloaded and reordered
    static ICON_RETRY: RefCell<HashSet<Vec<u16>>> = RefCell::new(HashSet::new()); // paths whose icon failed once: retried once
    static SEL: Cell<usize> = const { Cell::new(0) }; // Start: the row Enter opens (arrow keys move it)
    static OPEN_PIN_GROUP: Cell<Option<OpenPinGroup>> = const { Cell::new(None) };
    static GROUP_RENAME: RefCell<Option<String>> = const { RefCell::new(None) };
    static TILE_RENAME: RefCell<Option<(String, String)>> = const { RefCell::new(None) }; // pinned app (path) being renamed, its new name so far
    static ALL_PAGE: Cell<bool> = const { Cell::new(false) };
    static SEC_DRAG: Cell<Option<SecDrag>> = const { Cell::new(None) }; // a tile or group held in the sections style // with "A-Z on its own page": the A-Z page is showing
    static PIN_DRAG: Cell<Option<PinDrag>> = const { Cell::new(None) };
    static TILE_GLIDE: RefCell<HashMap<String, (f32, f32, u64)>> = RefCell::new(HashMap::new());
    static OVER: Cell<Option<Act>> = const { Cell::new(None) };
    static DRAG: Cell<u8> = const { Cell::new(0) }; // 0 none, 1 volume slider, 2 brightness slider, 3 the song's progress bar
    pub(super) static SEEK_AT: Cell<Option<f64>> = const { Cell::new(None) }; // where the held progress bar points (seconds)
    static MENU_X: Cell<i32> = const { Cell::new(0) };
    static CONFIRM: Cell<i32> = const { Cell::new(-1) };
    static FIN: Cell<(i32, i32)> = const { Cell::new((0, 0)) }; // where the open flyout rests
    static FIN_TOP: Cell<bool> = const { Cell::new(false) }; // fixed top rather than fixed bottom on resize
    static T0: Cell<u64> = const { Cell::new(0) }; // when it started opening
    static JUST: RefCell<(String, u64)> = const { RefCell::new((String::new(), 0)) }; // the app pinned last and when: its row pulses
    static GHOST: Cell<(HWND, u64, (i32, i32))> = const { Cell::new((null_mut(), 0, (0, 0))) }; // the closing flyout: window, start, position
    static READ_GENERATION: Cell<u64> = const { Cell::new(0) };
    static SCAN_NETWORKS: Cell<bool> = const { Cell::new(false) };
    static SCAN_SPIN: Cell<u64> = const { Cell::new(0) }; // when the refresh button was pressed
    static NET_READ: RefCell<ReadSlot<NetworkSnapshot>> = const { RefCell::new(ReadSlot::new()) };
    static QUICK_READ: RefCell<ReadSlot<QuickState>> = const { RefCell::new(ReadSlot::new()) };
    static BRIGHT_READ: RefCell<ReadSlot<i32>> = const { RefCell::new(ReadSlot::new()) };
    static QUICK_CACHE: Cell<QuickState> = const { Cell::new(QuickState { access: false, saver: false, night_light: None }) };
}

/// One in-flight query per data source. Opening again or polling while it runs coalesces
/// into one pending read; the UI alone applies replies.
struct ReadSlot<T> {
    requested: bool,
    revision: u64,
    job: Option<ReadJob<T>>,
}

struct ReadJob<T> {
    generation: u64,
    revision: u64,
    rx: mpsc::Receiver<T>,
}

impl<T: Send + 'static> ReadSlot<T> {
    const fn new() -> Self {
        Self { requested: false, revision: 0, job: None }
    }

    fn invalidate(&mut self) {
        self.revision += 1;
    }

    fn take(&mut self, generation: u64) -> Option<T> {
        let job = self.job.as_ref()?;
        let reply = job.rx.try_recv();
        if matches!(reply, Err(mpsc::TryRecvError::Empty)) {
            return None;
        }
        let current = job.generation == generation && job.revision == self.revision;
        self.job = None;
        if current { reply.ok() } else { None }
    }

    fn start(&mut self, generation: u64, read: impl FnOnce() -> T + Send + 'static) -> bool {
        if self.job.is_some() || !self.requested {
            return false;
        }
        self.requested = false;
        let (tx, rx) = mpsc::channel();
        self.job = Some(ReadJob { generation, revision: self.revision, rx });
        thread::spawn(move || {
            if tx.send(read()).is_ok() {
                wake_reads(READS_READY);
            }
        });
        true
    }
}

fn wake_reads(msg: u32) {
    let hw = READ_TARGET.load(Relaxed) as HWND;
    if !hw.is_null() {
        unsafe { PostMessageW(hw, msg, 0, 0); }
    }
}

fn quick_changed() {
    QUICK_READ.with_borrow_mut(|slot| {
        slot.invalidate();
        slot.requested = true;
    });
    wake_reads(READS_READY);
}

fn networks_changed() {
    NET_READ.with_borrow_mut(|slot| {
        slot.invalidate();
        slot.requested = true;
    });
    wake_reads(READS_READY);
}

/// A radio operation has finished. Ask the current panel for a fresh list, never publish old data.
pub(crate) fn wifi_changed() { wake_reads(WIFI_CHANGED); }

unsafe fn deliver_reads(hw: HWND, k: Kind) {
    let generation = READ_GENERATION.get();
    let quick = QUICK_READ.with_borrow_mut(|slot| slot.take(generation));
    let network = NET_READ.with_borrow_mut(|slot| slot.take(generation));
    let bright = BRIGHT_READ.with_borrow_mut(|slot| slot.take(generation));
    let mut redraw = false;
    if k == Kind::Quick {
        if let Some(s) = quick {
            QUICK_CACHE.set(s);
            redraw = true;
        }
        if let Some(v) = bright.filter(|_| DRAG.get() != 2) {
            BRIGHT.set(v);
            redraw = true;
        }
    }
    if matches!(k, Kind::Quick | Kind::Wifi) && PASS.with_borrow(|p| p.is_none()) {
        if let Some(n) = network {
            apply_networks(n);
            redraw = true;
        }
    }
    if redraw {
        resize_state_panel(hw, k);
        InvalidateRect(hw, null(), 0);
    }

    if k == Kind::Quick {
        QUICK_READ.with_borrow_mut(|slot| slot.start(generation, QuickState::read));
        if DRAG.get() != 2 {
            BRIGHT_READ.with_borrow_mut(|slot| slot.start(generation, read_brightness));
        }
    }
    if matches!(k, Kind::Quick | Kind::Wifi) && PASS.with_borrow(|p| p.is_none()) {
        let scan = SCAN_NETWORKS.get();
        if NET_READ.with_borrow_mut(|slot| slot.start(generation, move || unsafe { read_nets(scan) })) {
            SCAN_NETWORKS.set(false);
        }
    }
}

// ---------- data ----------

const GROUP: &str = "group:";
static OPEN_GROUP: Mutex<String> = Mutex::new(String::new());

const EN_CHARS: [char; 33] = [
    'q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p', '[', ']', 'a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l', ';', '\'', 'z', 'x', 'c', 'v', 'b', 'n', 'm', ',', '.', '`',
];
const RU_CHARS: [char; 33] = [
    'й', 'ц', 'у', 'к', 'е', 'н', 'г', 'ш', 'щ', 'з', 'х', 'ъ', 'ф', 'ы', 'в', 'а', 'п', 'р', 'о', 'л', 'д', 'ж', 'э', 'я', 'ч', 'с', 'м', 'и', 'т', 'ь', 'б', 'ю', 'ё',
];

/// The same keys typed in the other layout: "сркщьу" -> "chrome", "ntktuhfv" -> "телеграм".
fn flip_layout(q: &str) -> String {
    q.chars()
        .map(|c| EN_CHARS.iter().position(|&x| x == c).map(|i| RU_CHARS[i]).or_else(|| RU_CHARS.iter().position(|&x| x == c).map(|i| EN_CHARS[i])).unwrap_or(c))
        .collect()
}

// ---------- apps pinned to the Start panel (empty at first; added from right-click menus) ----------

static PIN_LAYOUT: Mutex<crate::start_pins::PinLayout> = Mutex::new(crate::start_pins::PinLayout { items: Vec::new() });

fn wstr(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())])
}

pub fn is_open(k: Kind) -> bool {
    FLY.get() == Some(k)
}

pub fn has_text_input() -> bool {
    matches!(FLY.get(), Some(Kind::Start)) || FLY.get() == Some(Kind::Wifi) && PASS.with_borrow(|pass| pass.is_some())
}

pub fn any_open() -> bool {
    FLY.get().is_some()
}

/// The timer of a flyout kept open for a screenshot (`hold_tick`).
const HOLD_TIMER: usize = 9;

/// Another app's screenshot key went to the desktop `shell` (handoff.rs): the open flyout stays on screen without the
/// focus, so the shot has it, and closes once the capture is over (capture_keys::hold_step).
pub(crate) unsafe fn hold_for_capture(shell: HWND) {
    let h = FH.get();
    if h.is_null() || FLY.get().is_none() {
        return;
    }
    HOLD.set(Some((crate::capture_keys::Hold::Waiting, now_ms(), shell)));
    SetTimer(h, HOLD_TIMER, 100, None);
}

fn holding() -> bool {
    HOLD.get().is_some()
}

unsafe fn hold_tick(hw: HWND) {
    use crate::capture_keys::{Step, hold_step};
    let Some((h, since, shell)) = HOLD.get() else {
        KillTimer(hw, HOLD_TIMER);
        return;
    };
    let fg = GetForegroundWindow();
    let mut pid = 0;
    GetWindowThreadProcessId(fg, &mut pid);
    let own = !fg.is_null() && fg != hw && pid == std::process::id();
    let (mut pt, mut r): (POINT, RECT) = (zeroed(), zeroed());
    GetCursorPos(&mut pt);
    GetWindowRect(hw, &mut r);
    let click = GetAsyncKeyState(VK_LBUTTON as i32) < 0 && PtInRect(&r, pt) == 0;
    match hold_step(h, fg as usize, shell as usize, hw as usize, own, click, now_ms().saturating_sub(since)) {
        Step::Keep(h) => HOLD.set(Some((h, since, shell))),
        Step::Release => {
            HOLD.set(None);
            KillTimer(hw, HOLD_TIMER);
        }
        Step::Close => {
            HOLD.set(None);
            KillTimer(hw, HOLD_TIMER);
            close();
        }
    }
}

pub(super) unsafe fn invalidate() {
    let h = FH.get();
    if !h.is_null() { InvalidateRect(h, null(), 0); }
}

/// Short status line shown at the bottom of the open panel (Start: "Added to Start: ...").
pub fn note(s: &str) {
    NOTE.set(s.to_string());
}


struct NetworkSnapshot {
    nets: Vec<Net>,
    conn: Option<Conn>,
    denied: bool,
}

// ---------- geometry ----------

const CAL_H: i32 = 340; // the month
const REM_ROWS: usize = 3; // the reminders of the picked day that fit under the month (rem_h: the room they take)

/// Wi-Fi panel rows in logical px: (top, bottom) per network (the connected one is a taller card),
/// y of the "Other networks" label, and the panel height.
/// How long the refresh arrow turns: a scan has reported its networks by then.
const SCAN_MS: u64 = 4000;

/// Quick settings: how many slider rows (volume, plus brightness on a laptop).
const TILES: u8 = 9; // a 3x3 grid

// the tiles can be dragged into another order (#166)
thread_local! {
    static ORDER: Cell<Option<[u8; TILES as usize]>> = const { Cell::new(None) }; // tile ids by place, read on first use
    // the tile the button went down on, where it went down and where the pointer is now (client px)
    static TILE_GRAB: Cell<Option<(u8, (i32, i32), (i32, i32))>> = const { Cell::new(None) };
    static TILE_POS: Cell<[(f32, f32); TILES as usize]> = const { Cell::new([(0.0, 0.0); TILES as usize]) }; // where each is drawn, unscaled
    static TILE_T: Cell<u64> = const { Cell::new(0) }; // when they were last drawn
}

// One quick-settings tile: 104 x 84, and the 8 px gap between tiles.
const TILE_W: i32 = 104;
const TILE_H: i32 = 84;
const TILE_DX: i32 = TILE_W + 8;
const TILE_DY: i32 = TILE_H + 8;

const SL_TOP: i32 = 16 + TILE_DY * 3 + 4; // the sliders' first row, under the tiles
const SL_PCT_W: i32 = 46; // room at the right end of a slider row for its percentage label
const OUTPUT_H: i32 = 36;
const MEDIA_H: i32 = 154; // the music card (and its gap) under the sliders: cover and lines, progress, buttons

/// Hover keys of Start's elements (each one's fade in HV): every kind has a range of its own, so no two elements share a
/// fade (the right-click menu's rows once took the A-Z rows' keys: neither lit up). All of them are flyout keys
/// (>= 1_000_000, cleared when a flyout opens); the bar's own stay below that.
pub(super) const HK_PIN: i32 = 2_000_000; // + the pin's index (tiles style)
pub(super) const HK_ROW: i32 = 3_000_000; // + the A-Z row
pub(super) const HK_SLOT: i32 = 4_000_000; // + the tile's slot (sections style)
pub(super) const HK_PAGE: i32 = 5_000_000; // the page switch
pub(super) const HK_HEAD: i32 = 6_000_000; // + the group heading's item
pub(super) const HK_MEMBER: i32 = 7_000_000; // + the member of the open folder card
pub(super) const HK_CHROME: i32 = 8_000_000; // + 0 keyboard, 1 Mod store, 2 folder card title, 10 + n footer button n
pub(super) const HK_FILE: i32 = 9_000_000; // + a search's file row; 900_000 + n: its "More" row n

const CTX_W: i32 = 196; // right-click menu width, logical px
const CTX_ROW: i32 = 34;

fn rects(k: Kind) -> Vec<(RECT, Act)> {
    let (w, h) = size(k);
    match k {
        Kind::Quick => {
            // a 3x3 grid of tiles; Wi-Fi, Bluetooth and the hotspot have a round "more" button in the corner (found first: act_at searches backwards)
            let mut v = vec![];
            for i in 0..TILES {
                let (tl, tt) = tile_at(i);
                v.push((r(tl, tt, tl + TILE_W, tt + TILE_H), Act::Tile(i)));
                if let Some(a) = more(i) {
                    v.push((r(tl + 66, tt + 8, tl + 96, tt + 38), a));
                }
            }
            // the music card: the cover and title open the player, the arrows switch players, the bar seeks
            let mp = media_parts(w);
            let shown = crate::quick::MEDIA.lock().unwrap().as_ref().map(|m| (m.can_seek, m.players.len()));
            if let Some((seek, players)) = shown {
                v.push((RECT { right: mp.title.right, ..mp.art }, Act::Media(7)));
                if seek {
                    v.push((mp.track, Act::Media(6)));
                }
                if players > 1 {
                    v.push((mp.arrows[0], Act::Media(8)));
                    v.push((mp.arrows[1], Act::Media(9)));
                }
            }
            for j in 0..3u8 {
                v.push((mp.buttons[j as usize], Act::Media(j)));
            }
            let mut y = SL_TOP;
            if BRIGHT.get() >= 0 {
                v.push((r(64, y, w - 24, y + 40), Act::BrightSlide));
                y += 44;
            }
            v.push((r(24, y, 60, y + 40), Act::Mute));
            v.push((r(64, y, w - 24, y + 40), Act::VolSlide));
            v.push((r(24, y + 44, w - 24, y + 44 + OUTPUT_H), Act::Outputs));
            v.push((r(w - 54, h - 50, w - 14, h - 10), Act::Settings("ms-settings:")));
            v
        }
        Kind::Cal => {
            let mut v = vec![(r(w - 84, 10, w - 52, 42), Act::CalPrev), (r(w - 48, 10, w - 16, 42), Act::CalNext), (r(16, 10, w - 100, 42), Act::CalToday)];
            let (y, m) = CAL.get();
            let (first, dim) = cal_grid(y, m);
            v.extend((1..=dim).map(|d| {
                let (col, row) = ((first + d - 1) % 7, (first + d - 1) / 7);
                (r(18 + 42 * col, 84 + 40 * row, 60 + 42 * col, 120 + 40 * row), Act::CalDay(d))
            }));
            v.push((rem_add(w), Act::RemAdd));
            v.extend((0..crate::rem::on_day(pick_day()).len().min(REM_ROWS)).map(|i| (rem_del(w, i as i32), Act::RemDel(i))));
            v.extend(notes::rects(w));
            v
        }
        Kind::Wifi => {
            let rows = wifi_rows().0;
            let mut v: Vec<_> = rows.iter().enumerate().map(|(i, &(t, b))| (r(12, t, w - 12, b), Act::Net(i))).collect();
            if let Some(i) = NETS.with_borrow(|n| n.iter().position(|n| n.connected)) {
                let (t, b) = rows[i];
                v.push((r(w - 12 - 108, t + 14, w - 24, b - 14), Act::NetOff));
            }
            v.push((r(w - 58, 18, w - 16, 42), Act::WifiSwitch));
            if NETS.with_borrow(|n| !n.is_empty()) || WIFI.get() >= 0 {
                v.push((r(w - 96, 14, w - 64, 46), Act::WifiScan));
            }
            v.push((r(12, h - 44, w - 84, h - 8), Act::Settings("ms-settings:network-wifi")));
            v.push((r(w - 80, h - 44, w - 12, h - 8), Act::Settings("ms-settings:network-vpn"))); // #340
            v.extend(ctx_rects()); // last: on top of the rows
            v
        }
        Kind::Menu => {
            let rows = menu_rows().0;
            let mut v: Vec<_> = rows.iter().enumerate().map(|(i, &(t, b))| (r(6, t, w - 6, b), Act::Menu(i as u8))).collect();
            // after the rows: the × wins over the row it sits on
            MITEMS.with_borrow(|m| {
                let closable = rows.iter().enumerate().filter(|(i, _)| m.get(*i).is_some_and(|it| it.close));
                v.extend(closable.map(|(i, &(t, b))| (close_box(w, t, b), Act::MenuClose(i as u8))));
            });
            v
        }
        Kind::Start => {
            let layout = FRAME_LAYOUT.with_borrow(|l| l.clone()).unwrap_or_else(|| std::rc::Rc::new(start_layout(w)));
            let sy = SCROLL_Y.get();
            let query_empty = QUERY.with_borrow(|q| q.is_empty());
            let mut v = Vec::with_capacity(layout.nodes.len() + 16);
            // the viewport and the list's top once, not for every node (the hover's hit test runs on every mouse move)
            let (ly, vp_top, vp_bot) = (list_y(), sc(list_y()), sc(start_vp_bottom()));
            let place = |left: i32, top: i32, right: i32, bottom: i32, scroll: i32| {
                let (dy, rc) = (ly - scroll, r(left, 0, right, 0));
                let (top, bottom) = (sc(top + dy).max(vp_top), sc(bottom + dy).min(vp_bot));
                (bottom > top).then_some(RECT { top, bottom, ..rc })
            };
            for node in &layout.nodes {
                match *node {
                    StartNode::PinTile { idx, left, top, right, bottom } => {
                        if let Some(rc) = place(left, top, right, bottom, sy) {
                            v.push((rc, Act::PinItem(idx)));
                        }
                    }
                    StartNode::AppRow { idx, left, top, right, bottom, .. } => {
                        if let Some(rc) = place(left, top, right, bottom, pane_sy(layout.split, left)) {
                            v.push((rc, Act::App(idx)));
                        }
                    }
                    StartNode::SectionTile { slot, left, top, right, bottom, .. } => {
                        if let Some(rc) = place(left, top, right, bottom, sy) {
                            v.push((rc, Act::PinSlot(slot)));
                        }
                    }
                    StartNode::PageSwitch { top, bottom, .. } => {
                        if let Some(rc) = place(w - 24 - PAGE_SWITCH_W, top, w - 16, bottom, sy) {
                            v.push((rc, Act::AllPage));
                        }
                    }
                    StartNode::GroupHeader { item, left, top, right, bottom, .. } => {
                        if let Some(rc) = place(left, top, right, bottom, sy) {
                            v.push((rc, Act::GroupHead(item)));
                        }
                    }
                    StartNode::FileRow { fi, left, top, right, bottom, .. } => {
                        if let Some(rc) = place(left, top, right, bottom, sy) {
                            v.push((rc, Act::File(fi)));
                        }
                    }
                    StartNode::MoreRow { section, left, top, right, bottom, .. } => {
                        if let Some(rc) = place(left, top, right, bottom, sy) {
                            v.push((rc, Act::More(section)));
                        }
                    }
                    StartNode::SectionHeader { .. } | StartNode::LetterHeader { .. } | StartNode::Note { .. } => {}
                }
            }
            if crate::opt(crate::Opt::StartStore) != 0 {
                v.push((r(20, 66, w - 20, 118), Act::Store));
            }
            let keys = footer_power();
            let n = keys.len() as i32;
            v.extend(keys.iter().enumerate().map(|(i, &p)| (r(w - 16 - n * 44 + 44 * i as i32, h - 52, w - 16 - n * 44 + 44 * (i as i32 + 1) - 4, h - 12), Act::Power(p))));
            v.push((r(w - 58, 24, w - 26, 52), Act::Keyboard)); // inside the search field, at its right end
            if query_empty {
                if let Some((_, _, members)) = open_group_snapshot() {
                    let card = group_card_rect(w, h, members.len());
                    v.push((r(0, 0, w, h), Act::PinGroupBackdrop));
                    v.push((card, Act::PinGroupCard));
                    v.push((group_title_rect(card), Act::PinGroupTitle));
                    for j in 0..members.len() {
                        let mrc = group_member_rect(card, j);
                        if mrc.bottom <= card.bottom {
                            v.push((mrc, Act::PinGroupMember(j)));
                        }
                    }
                }
            }
            v.extend(menu_rects()); // the right-click menu over everything
            v
        }
    }
}

/// Typing while a pinned app is being renamed (its name shows in the search field): Enter keeps it, Esc drops it, an
/// empty name goes back to the app's own.
fn handle_tile_rename_char(c: u32) {
    match c {
        27 => TILE_RENAME.set(None),
        13 => {
            if let Some((path, name)) = TILE_RENAME.take() {
                match group_rename_of(&path) {
                    Some((item, old)) => rename_group_at(item, &old, &name), // a group's heading (an empty name keeps it)
                    None => set_custom_name(&path, &name),
                }
                PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
            }
        }
        8 => _ = TILE_RENAME.with_borrow_mut(|r| r.as_mut().and_then(|(_, b)| b.pop())),
        _ => if let Some(ch) = char::from_u32(c).filter(|&ch| c >= 32 && ch != '\t') {
            TILE_RENAME.with_borrow_mut(|r| if let Some((_, buf)) = r.as_mut() {
                if buf.chars().count() < 40 {
                    buf.push(ch);
                }
            });
        },
    }
}

fn handle_group_rename_char(c: u32) {
    match c {
        27 => GROUP_RENAME.set(None), // Esc cancels rename without closing the group card
        13 => commit_group_rename(),
        8 => _ = GROUP_RENAME.with_borrow_mut(|r| r.as_mut().and_then(String::pop)),
        127 => GROUP_RENAME.with_borrow_mut(|r| if let Some(buf) = r.as_mut() {
            let t = buf.trim_end().len();
            buf.truncate(buf[..t].rfind(' ').map_or(0, |i| i + 1));
        }),
        _ => if let Some(ch) = char::from_u32(c).filter(|&ch| c >= 32 && !matches!(ch, '[' | ']')) {
            GROUP_RENAME.with_borrow_mut(|r| if let Some(buf) = r.as_mut() {
                if buf.chars().count() < 40 {
                    buf.push(ch);
                }
            });
        },
    }
}

fn act_at(k: Kind, x: i32, y: i32) -> Option<(RECT, Act)> {
    hit(&rects(k), x, y)
}

/// The element of `v` at (x, y): the last one there (found backwards, as later ones are on top).
fn hit(v: &[(RECT, Act)], x: i32, y: i32) -> Option<(RECT, Act)> {
    v.iter().rev().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).copied()
}

/// The hit rectangles for the hover. Start's take the layout of the frame on screen (when it is for this width): a
/// mouse move no longer lays all of Start out again. Clicks and drags still do.
fn hover_rects(k: Kind) -> Vec<(RECT, Act)> {
    let w = size(k).0;
    let last = if k == Kind::Start { LAST_LAYOUT.with_borrow(|l| l.as_ref().filter(|(lw, _)| *lw == w).map(|(_, l)| l.clone())) } else { None };
    let kept = last.is_some();
    if kept {
        FRAME_LAYOUT.set(last);
    }
    let v = rects(k);
    if kept {
        FRAME_LAYOUT.set(None);
    }
    v
}

/// What the pointer is over, for the hover.
fn hover_at(k: Kind, x: i32, y: i32) -> Option<Act> {
    hit(&hover_rects(k), x, y).map(|a| a.1)
}

/// The line at the bottom left of Start that names what the pointer is on (a power button, a tile without its name).
pub(super) fn footer_hint(w: i32, h: i32) -> RECT {
    r(24, h - 52, w - 24 - 44 * footer_power().len() as i32, h - 12)
}

/// Where Start shows a hover moving from `old` to `new` (client px, in hit rectangles `rs`): the two elements, the
/// footer line that names some of them, and the right-click menu's panels when it is open. None: it shows elsewhere
/// too, and the whole frame is drawn again.
fn hover_places(rs: &[(RECT, Act)], old: Option<Act>, new: Option<Act>) -> Option<Vec<RECT>> {
    let mut v = menu_places();
    let (w, h) = size(Kind::Start);
    for a in [old, new].into_iter().flatten() {
        match a {
            Act::PinSlot(_) | Act::PinItem(_) | Act::App(_) | Act::File(_) | Act::More(_) | Act::GroupHead(_) | Act::AllPage | Act::Keyboard | Act::Store | Act::Power(_) | Act::PinGroupMember(_) | Act::PinGroupTitle => {
                // the element where it is now (a margin for its edges); one gone from view shows nowhere
                if let Some((rc, _)) = rs.iter().rev().find(|(_, b)| *b == a) {
                    v.push(RECT { left: rc.left - sc(2), top: rc.top - sc(2), right: rc.right + sc(2), bottom: rc.bottom + sc(2) });
                }
                // the footer names a power button, and a tile when tiles show no names
                if matches!(a, Act::Power(_)) || matches!(a, Act::PinSlot(_)) && crate::opt(crate::Opt::StartNoLabels) != 0 {
                    v.push(footer_hint(w, h));
                }
            }
            // nothing lights up on these
            Act::PinGroupBackdrop | Act::PinGroupCard | Act::SMenu(..) | Act::SMenuOff => {}
            _ => return None,
        }
    }
    Some(v)
}

// ---------- open / close ----------

pub fn init(hi: HINSTANCE) {
    pinned_load();
    unsafe {
        let class = wide("topbar_fly");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() };
        RegisterClassW(&wc);
    }
}

/// One row of a menu flyout: a label (with a window's icon when it stands for a window), a dim keyboard hint on the right,
/// a dot when it is the current choice, red when it destroys something, a separator line above it when `sep`.
pub struct MItem {
    pub icon: HICON,
    pub label: String,
    pub hint: std::borrow::Cow<'static, str>,
    pub on: bool,
    pub danger: bool,
    pub sep: bool,
    pub close: bool, // a window's row: a × on hover (and a middle click) closes that window only (#401)
}

impl MItem {
    pub fn new(label: impl Into<String>) -> Self {
        MItem { icon: null_mut(), label: label.into(), hint: "".into(), on: false, danger: false, sep: false, close: false }
    }
    pub fn closable(mut self) -> Self {
        self.close = true;
        self
    }
    pub fn hint(mut self, h: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        self.hint = h.into();
        self
    }
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn sep(mut self) -> Self {
        self.sep = true;
        self
    }
}

type Pick = Box<dyn FnOnce(usize)>;
thread_local! {
    static MITEMS: RefCell<Vec<MItem>> = const { RefCell::new(Vec::new()) };
    static MHEAD: RefCell<Option<(HICON, &'static str, String, String)>> = const { RefCell::new(None) }; // icon (or a glyph when null), title, subtitle
    static MPICK: RefCell<Option<Pick>> = const { RefCell::new(None) };
    static MCLOSE: RefCell<Option<Pick>> = const { RefCell::new(None) }; // gets the index of a closable row whose × was clicked
    static MKEYS: RefCell<(String, Vec<&'static str>)> = const { RefCell::new((String::new(), Vec::new())) };
}
const MW: i32 = 272; // menu width
const MROW: i32 = 38;
const MHEAD_H: i32 = 58;

/// Starts the fade-out of the open flyout (it stays as a ghost window until the fade ends).
pub fn close() {
    free_back();
    close_menu();
    SEC_DRAG.set(None);
    SEEK_AT.set(None);
    OPEN_PIN_GROUP.set(None);
    GROUP_RENAME.set(None);
    TILE_RENAME.set(None);
    PIN_DRAG.set(None);
    clear_tile_glide();
    let h = FH.replace(null_mut());
    if HOLD.take().is_some() && !h.is_null() {
        unsafe { KillTimer(h, HOLD_TIMER) };
    }
    match FLY.replace(None) {
        Some(Kind::Start) => start_changed(),
        Some(Kind::Cal) => crate::notif::viewing(false),
        _ => {}
    }
    START_HW.store(0, Relaxed);
    READ_TARGET.store(0, Relaxed);
    if h.is_null() {
        return;
    }
    unsafe {
        repaint_bar(); // the search pill drops the typed text
        kill_ghost();
        GHOST.set((h, now_ms(), FIN.get()));
        KillTimer(h, 1);
        KillTimer(h, 2);
        request_frame(h); // the fade out, one step a refresh
    }
}

/// Closes without the fade (another flyout replaces it, or a fullscreen app needs the screen).
pub fn close_now() {
    close();
    unsafe { kill_ghost() };
}

unsafe fn kill_ghost() {
    let (g, _, _) = GHOST.replace((null_mut(), 0, (0, 0)));
    if !g.is_null() {
        DestroyWindow(g);
    }
}

fn opening_opacity(now: u64) -> f32 {
    let t = (now.saturating_sub(T0.get()) as f32 / 220.0).min(1.0);
    1.0 - (1.0 - t).powi(3)
}

/// One frame of a flyout fade: opening rises up from the bar while fading in, closing fades out while sinking back down.
/// True while it still moves.
unsafe fn anim_step(hw: HWND) -> bool {
    let now = now_ms();
    let (g, gt0, gpos) = GHOST.get();
    if hw == g {
        let t = (now.saturating_sub(gt0) as f32 / 150.0).min(1.0);
        let q = t * t;
        SetLayeredWindowAttributes(hw, 0, ((1.0 - q) * 255.0) as u8, LWA_ALPHA);
        SetWindowPos(hw, null_mut(), gpos.0, gpos.1 + (q * sc(10) as f32) as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        if t >= 1.0 {
            kill_ghost();
            return false;
        }
        true
    } else if hw == FH.get() {
        let p = opening_opacity(now);
        SetLayeredWindowAttributes(hw, 0, (p * 255.0) as u8, LWA_ALPHA);
        let (x, y) = FIN.get();
        SetWindowPos(hw, null_mut(), x, y + ((1.0 - p) * sc(14) as f32) as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        if now.saturating_sub(T0.get()) >= 220 {
            KillTimer(hw, 3);
            return false;
        }
        true
    } else {
        KillTimer(hw, 3);
        false
    }
}

/// toggle() for a click on the panel's own bar button. The click can deactivate the panel first (closing it), and a
/// plain toggle then opened it again with its animation (#140): a panel of this kind closed that way just now stays closed.
pub fn toggle_click(k: Kind) {
    let (dk, t) = DEACT.replace((None, 0));
    if dk == Some(k) && unsafe { now_ms() }.saturating_sub(t) < 400 {
        return;
    }
    toggle(k);
}

/// What is typed into Start's search while it is open: the bar's search pill shows it (#228).
pub(crate) fn typed() -> Option<String> {
    (FLY.get() == Some(Kind::Start)).then(|| QUERY.with_borrow(|q| q.clone()))
}

/// Puts the just opened Start panel over the bar's search pill, its left edge at screen `x` (#228).
pub(crate) fn move_over_pill(x: i32) {
    let x = x.min(unsafe { GetSystemMetrics(SM_CXSCREEN) } - sc(size(Kind::Start).0) - sc(8)).max(sc(8));
    let y = FIN.get().1;
    FIN.set((x, y));
    START_ANCHOR.set(Anchor::Left); // its left edge on the pill's
    unsafe { SetWindowPos(FH.get(), null_mut(), x, y + sc(14), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
}

/// Start's window while it is open (null otherwise).
pub(crate) fn start_hwnd() -> HWND {
    if FLY.get() == Some(Kind::Start) { FH.get() } else { null_mut() }
}

/// Start draws again (a colour changed elsewhere).
pub(crate) fn repaint_start() {
    let h = start_hwnd();
    if !h.is_null() {
        unsafe { InvalidateRect(h, null(), 0) };
    }
}

// Re-evaluate visibility after the flyout transition, even if the fullscreen poll is asleep.
fn start_changed() {
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() {
        unsafe { PostMessageW(bar, START_CHANGED, 0, 0) };
    }
}

unsafe fn repaint_bar() {
    InvalidateRect(crate::BAR.load(Relaxed) as HWND, null(), 0);
}

/// Moves the just opened panel next to another monitor's bar (`bar`, screen coordinates).
pub(crate) fn move_to_bar(k: Kind, bar: RECT, top: bool) {
    if !is_open(k) {
        return;
    }
    let (w, h) = (sc(size(k).0), sc(size(k).1));
    let x = if k == Kind::Start { (bar.left + bar.right - w) / 2 } else { bar.right - w - sc(8) };
    let y = if top { bar.bottom + sc(8) } else { bar.top - sc(8) - h };
    // a shorter monitor than the main one: keep the top (Start's search field) on it, the bar may cover the bottom (#474)
    let mut mi: MONITORINFO = unsafe { zeroed() };
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let y = if unsafe { GetMonitorInfoW(MonitorFromRect(&bar, MONITOR_DEFAULTTONEAREST), &mut mi) } != 0 { y.max(mi.rcMonitor.top + sc(8)) } else { y };
    FIN.set((x, y));
    if k == Kind::Start {
        set_anchor(x, w, false, false); // centred on that bar
    }
    FIN_TOP.set(top);
    unsafe { SetWindowPos(FH.get(), null_mut(), x, y + sc(14), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
}

/// Preserve the monitor and the edge the flyout was attached to, including during its slide-in.
unsafe fn resize_state_panel(hw: HWND, k: Kind) {
    let (w, h) = (sc(size(k).0), sc(size(k).1));
    let mut r: RECT = zeroed();
    if GetClientRect(hw, &mut r) == 0 || (r.right, r.bottom) == (w, h) { return; }
    let (x, y) = FIN.get();
    let y = if FIN_TOP.get() { y } else { y + r.bottom - h };
    let x = if k == Kind::Start { anchored_x(x, w) } else { x }; // Start keeps its anchored side (resizing)
    FIN.set((x, y));
    let offset = ((1.0 - opening_opacity(now_ms())) * sc(14) as f32) as i32;
    SetWindowPos(hw, null_mut(), x, y + offset, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    SetWindowRgn(hw, CreateRoundRectRgn(0, 0, w + 1, h + 1, rr(16), rr(16)), 1);
}

unsafe fn begin_state_reads(hw: HWND, k: Kind) {
    if !matches!(k, Kind::Quick | Kind::Wifi) {
        return;
    }
    READ_GENERATION.set(READ_GENERATION.get() + 1);
    READ_TARGET.store(hw as isize, Relaxed);
    SCAN_NETWORKS.set(k == Kind::Wifi);
    NET_READ.with_borrow_mut(|slot| slot.requested = true);
    QUICK_READ.with_borrow_mut(|slot| slot.requested = k == Kind::Quick);
    BRIGHT_READ.with_borrow_mut(|slot| slot.requested = k == Kind::Quick);
    deliver_reads(hw, k);
}

pub fn toggle(k: Kind) {
    // The panel counts as open only while its window is alive: Alt+F4 (or anything else destroying the window behind our
    // back) leaves the state saying "open", and then every Win press would only "close" a dead window and never open a new
    // one — the button looks dead until the bar restarts.
    if FLY.get() == Some(k) && unsafe { IsWindow(FH.get()) } != 0 {
        return close();
    }
    // No debounce here: a Win press right after the panel closed (or while it is still fading out) must open it. The bar is
    // WS_EX_NOACTIVATE, so the click that closes the panel never comes back as a second toggle of its own.
    close();
    unsafe {
        HV.with_borrow_mut(|m| m.retain(|k, _| *k < 1_000_000)); // flyout keys are >= 1_000_000: no stale glow from the last panel
        CTX.set(None);
        QUERY.set(String::new());
        QUERY_GEN.set(QUERY_GEN.get().wrapping_add(1));
        SELALL.set(false);
        SCROLL_Y.set(0);
        SCROLL_LIST.set(0);
        SEL.set(0);
        PASS.set(None);
        NOTE.set(String::new());
        CONFIRM.set(-1);
        OVER.set(None);
        let t = display_now();
        CAL.set((t.wYear as i32, t.wMonth as i32));
        SELDAY.set((0, 0, 0)); // each opening starts on today
        REM_TEXT.set(String::new());
        REM_PAST.set(false);
        match k {
            Kind::Wifi => {
                // Until the first reply, do not offer an adapter/network from a previous opening.
                NETS.set(Vec::new());
                CONN.set(None);
                NO_ACCESS.set(false);
                NET_READY.set(false);
            }
            Kind::Quick => {
                read_volume();
                crate::quick::refresh();
            }
            Kind::Cal => {
                crate::notif::refresh();
                notes::reset(); // the list from the top, and the flyout's height for what there is now
                crate::notif::viewing(true);
            }
            Kind::Start => {
                pinned_load(); // the search card (rs-launcher) can add to this list from another process
                names_load();
                sizes_load();
                collapsed_load();
                group_colors_load();
                sec_seen_clear();
                OPEN_PIN_GROUP.set(None);
                GROUP_RENAME.set(None);
                TILE_RENAME.set(None);
                close_menu();
                ALL_PAGE.set(false);
                PIN_DRAG.set(None);
                clear_tile_glide();
                let empty = APPS.lock().unwrap().is_empty();
                let stale = now_ms().saturating_sub(LAST_APPS_LOAD.load(Relaxed)) >= 60_000;
                if empty || stale {
                    std::thread::spawn(load_apps); // refresh at most once a minute, never blocking Start open
                }
            }
            _ => {}
        }
        let (w, h) = (sc(size(k).0), sc(size(k).1));
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let x = if vert() { side_x(w) } else { match k {
            Kind::Start => if i18n::style::start_left() || i18n::style::align_left() { sc(8) } else { (sw - w) / 2 },
            Kind::Menu => MENU_X.get().min(sw - w - sc(8)).max(sc(8)),
            _ => sw - w - sc(8),
        } };
        let class = wide("topbar_fly");
        // min/max, not clamp: a page taller than the screen (the bar page at 150 %) made clamp panic and the menu never
        // showed on a side bar (#271)
        let fy = if vert() && k == Kind::Menu { (MENU_X.get() - h / 2).min(GetSystemMetrics(SM_CYSCREEN) - h - sc(8)).max(sc(8)) } else { pop_y(h) }; // above the bar (below it at the top of the screen)
        let hw = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED, class.as_ptr(), null(), WS_POPUP, x, fy + sc(14), w, h, null_mut(), null_mut(), GetModuleHandleW(null()), null());
        if hw.is_null() { return; }
        SetLayeredWindowAttributes(hw, 0, 0, LWA_ALPHA); // starts invisible, anim_step fades it in
        if k == Kind::Cal {
            START_HW.store(hw as isize, Relaxed); // the icons of the notifications' apps arrive here too
        }
        if k == Kind::Start {
            // accept file drops (an app dragged onto the panel is added to Start); the bar may be elevated, so lift UIPI for them
            DragAcceptFiles(hw, 1);
            for m in [WM_DROPFILES, 0x49 /* WM_COPYGLOBALDATA */, WM_COPYDATA] {
                ChangeWindowMessageFilterEx(hw, m, MSGFLT_ALLOW, null_mut());
            }
            START_HW.store(hw as isize, Relaxed);
            drain_ready_icons(); // absorb any icons pre-warmed at startup before the first paint
            enqueue_missing_icons(); // ...and warm whatever is left, so a scroll never shows a blank row
        }
        FIN.set((x, fy));
        FIN_TOP.set(at_top());
        if k == Kind::Start {
            let left_bar = i18n::style::side() == i18n::style::Side::Left;
            set_anchor(x, w, if vert() { left_bar } else { i18n::style::start_left() || i18n::style::align_left() }, vert() && !left_bar);
            START_LIVE.set(None);
        }
        T0.set(now_ms());
        SetWindowRgn(hw, CreateRoundRectRgn(0, 0, w + 1, h + 1, rr(16), rr(16)), 1);
        FH.set(hw);
        FLY.set(Some(k));
        if k == Kind::Start {
            start_changed();
        }
        begin_state_reads(hw, k);
        ShowWindow(hw, SW_SHOW);
        if k == Kind::Start {
            // The fade changes only opacity and position. Draw Start before it begins.
            RedrawWindow(hw, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
        }
        force_fg(hw);
        if matches!(k, Kind::Quick | Kind::Wifi | Kind::Cal) {
            SetTimer(hw, 1, 1000, None);
        }
        request_frame(hw); // the fade in, one step a refresh
    }
}

// ---------- actions ----------

unsafe fn slide(a: Act, x: i32, rect: RECT) {
    if a == Act::Media(6) {
        // the song's progress: shown where the pointer is, sought when the button comes up
        let end = crate::quick::MEDIA.lock().unwrap().as_ref().map_or(0.0, |m| m.end);
        SEEK_AT.set(Some(crate::player::seek_to(x, rect.left, rect.right, end)));
        return;
    }
    let (left, len) = (rect.left + sc(8), rect.right - rect.left - sc(16 + SL_PCT_W));
    let f = ((x - left) as f32 / len as f32).clamp(0.0, 1.0);
    if a == Act::VolSlide {
        set_volume((f * 100.0).round() as i32);
    } else {
        // the screen follows the drag, not only the release: write each level the pointer passes (#558)
        let (v, write) = crate::slider::brightness_at(BRIGHT.get(), x, left, len);
        BRIGHT.set(v);
        if let Some(v) = write {
            set_brightness(v);
        }
    }
}

/// Starts the i-th app of the filtered Start list and counts the launch (search ranks by it). false = no such row.
unsafe fn launch(i: usize) -> bool {
    let Some(app) = filtered().get(i).and_then(|&ai| APPS.lock().unwrap().get(ai).cloned()) else { return false };
    if let Some(g) = app.path_str.strip_prefix(GROUP) {
        let mut open = OPEN_GROUP.lock().unwrap();
        *open = if *open == g { String::new() } else { g.to_string() };
        drop(open);
        OPEN_GROUP_GEN.set(OPEN_GROUP_GEN.get().wrapping_add(1));
        clamp_start_scroll(size(Kind::Start).0);
        InvalidateRect(FH.get(), null(), 0);
        return false; // the panel stays
    }
    if app.is_store {
        bump_name(&app.name); // open() counts only .lnk files
    }
    open(&app.path);
    true
}

unsafe fn run_act(a: Act, rect: RECT, x: i32) {
    match a {
        Act::VolSlide | Act::BrightSlide => {
            if a == Act::BrightSlide {
                BRIGHT_READ.with_borrow_mut(ReadSlot::invalidate);
            }
            DRAG.set(if a == Act::VolSlide { 1 } else { 2 });
            SetCapture(FH.get());
            slide(a, x, rect);
        }
        Act::WifiMore => toggle(Kind::Wifi),
        Act::WifiScan => {
            SCAN_SPIN.set(now_ms());
            SCAN_NETWORKS.set(true);
            NET_READ.with_borrow_mut(|slot| slot.requested = true);
            deliver_reads(FH.get(), Kind::Wifi); // the 1 s timer then shows what the scan finds
            InvalidateRect(FH.get(), null(), 0);
        }
        Act::WifiSwitch => wifi_radio(WIFI.get() < 0 && NETS.with_borrow(|n| n.is_empty())),
        Act::Tile(i) => match i {
            0 => wifi_radio(WIFI.get() < 0),
            5 => {
                close();
                keys(&[VK_LWIN, VK_CONTROL, b'L' as u16]); // live captions
            }
            1 => match crate::quick::bluetooth() {
                Some(on) => crate::quick::set(false, !on),
                None => {
                    // no answer from the radio list (still reading, or Windows hides it from us): do not sit silent, show Windows' page
                    crate::quick::refresh();
                    NOTE.set(t!("Нет данных о Bluetooth, открываю параметры", "No Bluetooth state, opening Settings", ja: "Bluetooth の状態を取得できません。設定を開きます", pt: "Sem estado do Bluetooth, abrindo as Configurações", zh: "无法获取蓝牙状态，正在打开设置", es: "Sin estado de Bluetooth; abriendo Configuración", de: "Kein Bluetooth-Status, Einstellungen werden geöffnet", fr: "État Bluetooth indisponible, ouverture des Paramètres", tr: "Bluetooth durumu alınamadı, Ayarlar açılıyor", tw: "無法取得藍牙狀態，正在開啟設定").into());
                    open(&wide("ms-settings:bluetooth"));
                    close();
                }
            },
            2 => {
                NET_READ.with_borrow_mut(ReadSlot::invalidate);
                crate::quick::set(true, !crate::quick::airplane().unwrap_or(false));
            }
            3 => {
                let mut pt: POINT = zeroed();
                GetCursorPos(&mut pt);
                let (nar, mag) = (crate::quick::running("Narrator.exe"), crate::quick::running("Magnify.exe"));
                let (sticky, filter) = (crate::quick::sticky_keys(), crate::quick::filter_keys());
                let items = vec![
                    MItem::new(t!("Экранный диктор", "Narrator", ja: "ナレーター", pt: "Narrador", zh: "讲述人", es: "Narrador", de: "Sprachausgabe", fr: "Narrateur", tr: "Ekran Okuyucusu", tw: "朗讀程式")).hint("Win+Ctrl+Enter").on(nar),
                    MItem::new(t!("Экранная лупа", "Magnifier", ja: "拡大鏡", pt: "Lupa", zh: "放大镜", es: "Lupa", de: "Bildschirmlupe", fr: "Loupe", tr: "Büyüteç", tw: "放大鏡")).hint("Win +/Esc").on(mag),
                    MItem::new(t!("Залипание клавиш", "Sticky keys", ja: "固定キー機能", pt: "Teclas de Aderência", zh: "粘滞键", es: "Teclas especiales", de: "Einrastfunktion", fr: "Touches rémanentes", tr: "Yapışkan Tuşlar", tw: "相黏鍵")).on(sticky).sep(),
                    MItem::new(t!("Фильтрация ввода", "Filter keys", ja: "フィルター キー機能", pt: "Teclas de Filtro", zh: "筛选键", es: "Teclas filtro", de: "Anschlagverzögerung", fr: "Touches filtres", tr: "Filtre Tuşları", tw: "篩選鍵")).on(filter),
                ];
                menu(pt.x, None, items, move |i| match i {
                    0 => keys(&[VK_LWIN, VK_CONTROL, VK_RETURN]),
                    1 => keys(if mag { &[VK_LWIN, VK_ESCAPE] } else { &[VK_LWIN, VK_OEM_PLUS] }),
                    2 => crate::quick::set_keys(false, !sticky),
                    _ => crate::quick::set_keys(true, !filter),
                });
            }
            4 => {
                crate::quick::set_energy_saver(!crate::quick::energy_saver());
                quick_changed();
            }
            6 => match crate::quick::hotspot() {
                Some(on) => crate::quick::set_hotspot(!on),
                None => {
                    NOTE.set(t!("Нет подключения к интернету для раздачи, открываю параметры", "No internet connection to share, opening Settings", ja: "共有できるインターネット接続がありません。設定を開きます", pt: "Sem conexão com a internet para compartilhar, abrindo as Configurações", zh: "没有可共享的互联网连接，正在打开设置", es: "No hay conexión a internet para compartir, abriendo Configuración", de: "Keine Internetverbindung zum Teilen, Einstellungen werden geöffnet", fr: "Aucune connexion Internet à partager, ouverture des Paramètres", tr: "Paylaşılacak internet bağlantısı yok, Ayarlar açılıyor", tw: "沒有可分享的網際網路連線，正在開啟設定").into());
                    open(&wide("ms-settings:network-mobilehotspot"));
                    close();
                }
            },
            7 => {
                if !crate::quick::set_night_light(!crate::quick::night_light().unwrap_or(false)) {
                    open(&wide("ms-settings:nightlight")); // no state of its own yet (never set up) or an unknown layout
                    close();
                } else {
                    quick_changed();
                }
            }
            8 => {
                close();
                let _ = std::process::Command::new("DisplaySwitch.exe").spawn(); // Win+P's own panel; it needs no Explorer
            }
            _ => {}
        },
        Act::Media(6) => {
            DRAG.set(3);
            SetCapture(FH.get());
            slide(a, x, rect);
        }
        Act::Media(7) => {
            let app = crate::quick::MEDIA.lock().unwrap().as_ref().map(|m| m.app_id.clone()).unwrap_or_default();
            if tiles::open_player(&app) {
                close();
            }
        }
        Act::Media(j @ (8 | 9)) => crate::quick::switch_player(if j == 9 { 1 } else { -1 }),
        Act::Media(j) => {
            if crate::quick::MEDIA.lock().unwrap().is_some() {
                crate::quick::media(j);
            }
        }
        Act::Mute => toggle_mute(),
        Act::Outputs => output_menu(),
        Act::Menu(i) => {
            close();
            if let Some(pick) = MPICK.take() {
                pick(i as usize);
            }
        }
        Act::MenuClose(i) => {
            close();
            MPICK.take();
            if let Some(shut) = MCLOSE.take() {
                shut(i as usize);
            }
        }
        Act::Settings(u) => {
            open(&wide(u));
            close();
        }
        Act::Keyboard => touch_keyboard(), // the panel stays open: the keys go to its search field
        Act::SMenu(..) | Act::SMenuOff => {} // Start's right-click menu takes its own clicks (WM_LBUTTONDOWN)
        Act::Store => {
            if open_store() {
                close();
            } else {
                note(t!("Магазин модов работает вместе с поиском rust-search: установите его в WinRust", "The mod store comes with rust-search: install it from WinRust", ja: "MOD ストアは rust-search と一緒に動作します: WinRust でインストールしてください", pt: "A loja de mods vem com o rust-search: instale-o pela WinRust", zh: "模组商店需要 rust-search：请在 WinRust 中安装", es: "La tienda de mods viene con rust-search: instálalo desde WinRust", de: "Der Mod-Store gehört zu rust-search: Installieren Sie es über WinRust", fr: "La boutique de mods est fournie avec rust-search : installez-le depuis WinRust", tr: "Mod mağazası rust-search ile gelir; WinRust üzerinden yükle", tw: "模組商店隨附於 rust-search：請從 WinRust 安裝"));
            }
        }
        Act::CalPrev | Act::CalNext => {
            let (mut y, mut m) = CAL.get();
            m += if a == Act::CalNext { 1 } else { -1 };
            (y, m) = if m < 1 { (y - 1, 12) } else if m > 12 { (y + 1, 1) } else { (y, m) };
            CAL.set((y, m));
        }
        Act::Note(id) => notes::dismiss(id, size(Kind::Cal).0),
        Act::NoteOpen(id) => {
            if crate::notif::open_app(id) {
                close();
                return;
            }
            notes::toggle_text(id); // no app to open: all of its text instead
        }
        Act::NoteClear => notes::clear_all(size(Kind::Cal).0),
        Act::NoteText(id) => notes::toggle_text(id),
        Act::NoteGroup(g) => notes::toggle_group(g, size(Kind::Cal).0),
        Act::NoteGroupClear(g) => notes::clear_group(g, size(Kind::Cal).0),
        Act::NoteMenu(j) => {
            if notes::menu_pick(j, size(Kind::Cal).0) {
                close(); // an app opened, or Windows' settings
            }
        }
        Act::NoteUndo => notes::undo(),
        Act::NoteThumb => {} // held in WM_LBUTTONDOWN
        Act::CalToday => {
            let t = display_now();
            CAL.set((t.wYear as i32, t.wMonth as i32));
            SELDAY.set((0, 0, 0));
        }
        Act::CalDay(d) => {
            let (y, m) = CAL.get();
            SELDAY.set((y, m, d));
        }
        Act::RemAdd => {
            REM_PAST.set(false);
            rem_commit();
        }
        Act::RemDel(i) => {
            if let Some(r) = crate::rem::on_day(pick_day()).get(i) {
                crate::rem::remove(r);
            }
        }
        Act::Net(i) => {
            let n = NETS.with_borrow(|n| n.get(i).map(|n| (n.connected, n.profile.clone(), n.auth, n.secure, n.ssid.clone(), n.g)));
            let Some((connected, profile, auth, secure, ssid, iface)) = n else { return };
            if connected {
                // the card is information; its Disconnect button is the action
            } else if let Some(p) = profile {
                wifi_connect(&p, &iface);
                start_connecting(&ssid);
            } else if !secure {
                NETS.with_borrow(|l| wifi_join(&l[i], ""));
            } else if matches!(auth, 4 | 7 | 8 | 9) {
                PASS.set(Some((i, String::new())));
            } else {
                open(&wide("ms-settings:network-wifi"));
                close();
            }
        }
        Act::NetOff => {
            for_each_wlan(|h, g| _ = WlanDisconnect(h, g, null()));
            CONNECTING.set(None);
            NOTE.set(t!("Отключено", "Disconnected", ja: "切断", pt: "Desconectado", zh: "已断开", es: "Desconectado", de: "Getrennt", fr: "Déconnecté", tr: "Bağlı değil", tw: "已中斷連線").into());
            networks_changed();
        }
        Act::Ctx(j) => {
            let Some((ssid, ..)) = CTX.take() else { return };
            match ctx_items(&ssid).get(j as usize).map(|i| i.1) {
                Some(0) => {
                    if let Some(i) = NETS.with_borrow(|n| n.iter().position(|n| n.ssid == ssid)) {
                        run_act(Act::Net(i), rect, x);
                    }
                }
                Some(1) => run_act(Act::NetOff, rect, x),
                Some(2) => forget(&ssid),
                Some(3) => {
                    open(&wide("ms-settings:network-wifisettings"));
                    close();
                }
                _ => {}
            }
        }
        Act::App(i) => {
            if launch(i) {
                close();
            }
        }
        Act::File(i) => {
            let sh = files::shown();
            if let Some(h) = files::file_rows(&sh).get(i) {
                // Ctrl+click: where it is
                if GetKeyState(VK_CONTROL as i32) < 0 { files::reveal_file(&h.path) } else { files::open_file(&h.path) }
                close();
            }
        }
        Act::More(s) => {
            files::expand(s as usize);
            InvalidateRect(FH.get(), null(), 0);
        }
        Act::PinGroupBackdrop => {
            commit_group_rename();
            OPEN_PIN_GROUP.set(None);
            GROUP_RENAME.set(None);
        }
        Act::PinGroupCard => {
            commit_group_rename();
        }
        Act::PinGroupTitle => {
            start_group_rename();
        }
        Act::PinItem(_) | Act::PinGroupMember(_) | Act::GroupHead(_) => {} // these act through their drags
        Act::PinSlot(i) => {
            if let Some(path) = pin_slots().get(i).cloned() {
                launch_path(&path);
                close();
            }
        }
        Act::AllPage => {
            ALL_PAGE.set(!ALL_PAGE.get());
            SCROLL_Y.set(0);
            SEL.set(0);
        }
        Act::Power(p) => {
            if p >= 2 && CONFIRM.get() != p as i32 {
                CONFIRM.set(p as i32); // first click only arms it
                return;
            }
            close();
            match p {
                0 => {
                    let _ = Command::new("rundll32.exe").args(["user32.dll,LockWorkStation"]).creation_flags(NO_WINDOW).spawn();
                }
                1 => {
                    // on its own thread: the call returns only after wake-up
                    std::thread::spawn(sleep_now);
                }
                2 => {
                    let _ = Command::new("shutdown").args(["/r", "/t", "0"]).creation_flags(NO_WINDOW).spawn();
                }
                POWER_HIBERNATE => {
                    let _ = Command::new("shutdown").arg("/h").creation_flags(NO_WINDOW).spawn();
                }
                _ => {
                    let _ = Command::new("shutdown").args(["/s", "/t", "0"]).creation_flags(NO_WINDOW).spawn();
                }
            }
        }
    }
}

pub use winrust_common::power::sleep_now;

/// Start's footer button for Hibernate (`Act::Power`: 0 Lock, 1 Sleep, 2 Restart, 3 Shut down, 4 Hibernate).
pub(super) const POWER_HIBERNATE: u8 = 4;

/// The footer's power buttons from left to right: Hibernate sits after Sleep when Windows has it switched on.
pub(super) fn footer_power() -> Vec<u8> {
    footer_power_for(crate::hibernate_available())
}

pub(super) fn footer_power_for(hibernate: bool) -> Vec<u8> {
    if hibernate { vec![0, 1, POWER_HIBERNATE, 2, 3] } else { vec![0, 1, 2, 3] }
}

/// Segoe glyph of a footer button.
pub(super) fn footer_glyph(p: u8) -> &'static str {
    match p {
        0 => "\u{E72E}",
        1 => "\u{E708}",
        2 => "\u{E777}",
        POWER_HIBERNATE => "\u{E823}",
        _ => "\u{E7E8}",
    }
}

// ---------- painting ----------

/// A slider: a thick rounded track filled in the accent up to `frac`, and a white knob with a soft shadow.
unsafe fn track(dc: HDC, rc: RECT, frac: f32) {
    let (l, rr, m, th) = (rc.left + sc(10), rc.right - sc(10 + SL_PCT_W), (rc.top + rc.bottom) / 2, sc(3));
    fill(dc, RECT { left: l, top: m - th, right: rr, bottom: m + th }, mix(card(), pal().text, 0.12), 2 * th);
    let x = l + ((rr - l) as f32 * frac.clamp(0.0, 1.0)) as i32;
    fill(dc, RECT { left: l, top: m - th, right: x.max(l + 2 * th), bottom: m + th }, pal().accent, 2 * th);
    let kr = sc(10);
    fill(dc, RECT { left: x - kr - 1, top: m - kr, right: x + kr + 1, bottom: m + kr + sc(2) }, mix(card(), 0, 0.22), 2 * kr + 2);
    fill(dc, RECT { left: x - kr, top: m - kr, right: x + kr, bottom: m + kr }, if style().light() { rgb(255, 255, 255) } else { mix(pal().text, card(), 0.04) }, 2 * kr);
}

#[derive(Clone, Copy)]
struct QuickState {
    access: bool,
    saver: bool,
    night_light: Option<bool>,
}

impl QuickState {
    fn read() -> Self {
        use crate::quick;
        Self {
            access: quick::accessibility_on(),
            saver: quick::energy_saver(),
            night_light: quick::night_light(),
        }
    }
}

// ---------- window proc ----------

unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_TIMER && wp == 3 {
        anim_step(hw); // also for the fading-out ghost window
        return 0;
    }
    if msg == WM_APP_FRAME {
        // a refresh of the screen: the opening (or closing) fade moves on, and what asked for a frame is drawn now
        if anim_step(hw) {
            request_frame(hw);
        }
        if hw == FH.get() && PAINT_NEXT.replace(false) {
            RECTS_NEXT.set(Vec::new());
            RedrawWindow(hw, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
        } else if hw == FH.get() && RECTS_NEXT.with_borrow(|v| !v.is_empty()) {
            // only some places move (a hover fading, the menu opening): those alone (render_in)
            for rc in RECTS_NEXT.take() {
                InvalidateRect(hw, &rc, 0);
            }
            UpdateWindow(hw);
        } else if hw == FH.get() && LIGHT_NEXT.get() {
            // RGB lighting alone: its edges over the last frame, 60 times a second (anything else waiting: a full frame)
            if now_ms().saturating_sub(LAST_LIGHT.get()) >= 16 {
                LAST_LIGHT.set(now_ms());
                if GetUpdateRect(hw, null_mut(), 0) != 0 {
                    RedrawWindow(hw, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
                } else {
                    light_frame(hw);
                }
            }
            if LIGHT_NEXT.get() {
                request_frame(hw);
            }
        }
        return 0;
    }
    if hw != FH.get() {
        return DefWindowProcW(hw, msg, wp, lp); // ghost or a window still being created
    }
    let Some(k) = FLY.get() else { return DefWindowProcW(hw, msg, wp, lp) };
    let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16 & 0xffff) as i16 as i32);
    match msg {
        READS_READY => deliver_reads(hw, k),
        WIFI_CHANGED if matches!(k, Kind::Quick | Kind::Wifi) => networks_changed(),
        BRIGHTNESS_CHANGED if k == Kind::Quick => {
            BRIGHT_READ.with_borrow_mut(|slot| {
                slot.invalidate();
                slot.requested = true;
            });
            deliver_reads(hw, k);
        }
        WM_PAINT => paint(hw, k),
        WM_ERASEBKGND => return 1,
        WM_APP_ICON => {
            if drain_ready_icons() {
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_APP_APPS => {
            InvalidateRect(hw, null(), 0);
        }
        // a screenshot key went to the desktop (handoff.rs): the flyout stays for the shot, and is itself again once clicked
        WM_ACTIVATE if wp & 0xffff == 0 && holding() => {}
        WM_ACTIVATE if holding() => {
            HOLD.set(None);
            KillTimer(hw, HOLD_TIMER);
            return DefWindowProcW(hw, msg, wp, lp);
        }
        WM_TIMER if wp == HOLD_TIMER => hold_tick(hw),
        // the colour picker opened from Start takes the focus: Start stays open beside it
        WM_ACTIVATE if wp & 0xffff == 0 && crate::color_picker::owns(lp as HWND) => {}
        WM_ACTIVATE if wp & 0xffff == 0 && !PREVIEW.load(Relaxed) => {
            // A file drag that began elsewhere (desktop icon, folder window) deactivates this panel with the button still
            // down: keep Start open so the drop can land on it, and close once the button is up (timer 6).
            if k == Kind::Start && GetAsyncKeyState(VK_LBUTTON as i32) < 0 {
                SetTimer(hw, 6, 150, None);
            } else {
                DEACT.set((Some(k), now_ms()));
                close();
            }
        }
        WM_TIMER if wp == 8 && k == Kind::Start => menu_timer(hw),
        // the right-click menu is open: a click picks in it, or only closes it
        WM_LBUTTONDOWN if k == Kind::Start && menu_open() => {
            if menu_click(hw, act_at(k, x, y).map(|a| a.1)) {
                close();
                return 0;
            }
            InvalidateRect(hw, null(), 0);
        }
        WM_RBUTTONDOWN if k == Kind::Start && menu_open() => {
            if !matches!(act_at(k, x, y), Some((_, Act::SMenu(..)))) {
                close_menu(); // the button coming up opens it again where it is now
            }
            InvalidateRect(hw, null(), 0);
        }
        WM_TIMER if wp == 7 => {
            KillTimer(hw, 7); // the size badge after Ctrl+arrows goes
            InvalidateRect(hw, null(), 0);
        }
        WM_SETCURSOR if k == Kind::Start && (lp & 0xFFFF) as u32 == HTCLIENT => {
            if resize_cursor(hw) {
                return 1;
            }
            return DefWindowProcW(hw, msg, wp, lp);
        }
        WM_MOUSEMOVE if resizing() => drag(hw),
        WM_LBUTTONUP if resizing() => finish(hw),
        WM_LBUTTONDOWN if k == Kind::Start && start_edge(x, y).is_some() => {
            if let Some(e) = start_edge(x, y) {
                begin(hw, e);
            }
        }
        WM_TIMER if wp == 6 => {
            if GetAsyncKeyState(VK_LBUTTON as i32) >= 0 {
                KillTimer(hw, 6);
                if GetForegroundWindow() != hw {
                    close();
                }
            }
        }
        WM_DROPFILES => on_files(hw, wp as HDROP),
        WM_TIMER if wp == 2 => {
            InvalidateRect(hw, null(), 0);
        }
        WM_TIMER => {
            if k == Kind::Cal {
                // the list is read when the flyout opens and when Windows notes a new one (notif::watch), not every second:
                // each read keeps Windows' notification service busy for a while
                if notes::refit() {
                    resize_state_panel(hw, k); // opened before the list was read: now it fits what there is
                }
            }
            if k == Kind::Quick {
                QUICK_READ.with_borrow_mut(|slot| slot.requested = true);
            }
            if k == Kind::Wifi && PASS.with_borrow(|p| p.is_none()) {
                NET_READ.with_borrow_mut(|slot| slot.requested = true);
            }
            if matches!(k, Kind::Quick | Kind::Wifi) {
                deliver_reads(hw, k);
            }
            InvalidateRect(hw, null(), 0);
        }
        WM_CAPTURECHANGED => {
            notes::thumb_up();
            if resizing() {
                finish(hw); // the capture went elsewhere: keep the size reached
            }
            if PIN_DRAG.take().is_some_and(|d| d.dirty) {
                let layout = PIN_LAYOUT.lock().unwrap();
                save_pins(&layout);
            }
            InvalidateRect(hw, null(), 0);
        }
        WM_MOUSEMOVE => {
            if notes::thumb_held() {
                notes::thumb_move(y, size(k).0);
                InvalidateRect(hw, null(), 0);
            }
            if let Some((t, down, _)) = TILE_GRAB.get() {
                TILE_GRAB.set(Some((t, down, (x, y))));
                InvalidateRect(hw, null(), 0);
            }
            if let Some(mut d) = SEC_DRAG.get() {
                if !d.active && (wp & 1) == 0 /* MK_LBUTTON */ {
                    SEC_DRAG.set(None);
                } else {
                    d.cur = (x, y);
                    if !d.active && drag_crossed(d.down, d.cur) {
                        d.active = true;
                        SetCapture(hw);
                    }
                    SEC_DRAG.set(Some(d));
                    if d.active {
                        InvalidateRect(hw, null(), 0);
                    }
                }
            }
            if let Some(mut d) = PIN_DRAG.get() {
                if !d.active && (wp & 1) == 0 /* MK_LBUTTON */ {
                    PIN_DRAG.set(None);
                } else {
                    d.cur = (x, y);
                    if !d.active && drag_crossed(d.down, d.cur) {
                        d.active = true;
                        SetCapture(hw);
                    }
                    if d.active {
                        live_pin_drag(&mut d);
                    }
                    PIN_DRAG.set(Some(d));
                    if d.active {
                        InvalidateRect(hw, null(), 0);
                    }
                }
            }
            if DRAG.get() != 0 {
                let want = match DRAG.get() {
                    1 => Act::VolSlide,
                    2 => Act::BrightSlide,
                    _ => Act::Media(6),
                };
                if let Some((rc, a)) = rects(k).into_iter().find(|(_, a)| *a == want) {
                    slide(a, x, rc);
                }
            }
            let rs = hover_rects(k);
            let o = hit(&rs, x, y).map(|a| a.1);
            let old = OVER.replace(o);
            if old != o || DRAG.get() != 0 {
                if k == Kind::Start && menu_open() {
                    menu_hover(hw);
                }
                // in Start only where the hover changed; drawn at the next refresh even while the mouse keeps moving
                // (WM_PAINT waits for every pending input message, the frame clock's message does not)
                match if k == Kind::Start && DRAG.get() == 0 { hover_places(&rs, old, o) } else { None } {
                    Some(places) => {
                        for rc in &places {
                            InvalidateRect(hw, rc, 0);
                        }
                        RECTS_NEXT.with_borrow_mut(|v| v.extend(places));
                    }
                    None => {
                        InvalidateRect(hw, null(), 0);
                        PAINT_NEXT.set(true);
                    }
                }
                request_frame(hw);
            }
        }
        WM_LBUTTONDOWN => {
            let hit = act_at(k, x, y);
            if CTX.with_borrow(|c| c.is_some()) && !matches!(hit, Some((_, Act::Ctx(_)))) {
                CTX.set(None); // a click beside the open menu only closes it
            } else if k == Kind::Cal && notes::menu_open() && !matches!(hit, Some((_, Act::NoteMenu(_)))) {
                notes::close_menu(); // the same for a notification's menu
            } else if let Some((_, Act::NoteThumb)) = hit {
                notes::thumb_down(y);
                SetCapture(hw);
            } else if let Some((rc, a)) = hit {
                // a tile acts when the button comes up: until then it may be a drag
                if let Act::Tile(i) = a {
                    TILE_GRAB.set(Some((i, (x, y), (x, y))));
                    SetCapture(hw);
                } else if let Act::PinSlot(slot) = a {
                    SEC_DRAG.set(Some(SecDrag { src: SecSrc::Tile(slot), down: (x, y), cur: (x, y), active: false }));
                } else if let Act::GroupHead(item) = a {
                    SEC_DRAG.set(Some(SecDrag { src: SecSrc::Group(item), down: (x, y), cur: (x, y), active: false }));
                } else if let Act::PinItem(idx) = a {
                    PIN_DRAG.set(Some(PinDrag { src: PinDragSrc::Top(idx), down: (x, y), cur: (x, y), active: false, dirty: false }));
                } else if let Act::PinGroupMember(member) = a {
                    commit_group_rename();
                    if let Some(og) = OPEN_PIN_GROUP.get() {
                        PIN_DRAG.set(Some(PinDrag { src: PinDragSrc::Member { group: og.idx, member }, down: (x, y), cur: (x, y), active: false, dirty: false }));
                    }
                } else {
                    run_act(a, rc, x);
                }
            }
            if FLY.get().is_some() {
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_RBUTTONUP if k == Kind::Start && menu_open() => {} // on the menu itself: nothing
        WM_RBUTTONUP => {
            let hit = act_at(k, x, y);
            if k == Kind::Start && !matches!(hit, Some((_, Act::Power(1 | 2)))) {
                // Start's own menu: an app's, a group heading's, or the empty space's
                let (lx, ly) = ((x as f32 / SCALE.get()) as i32, (y as f32 / SCALE.get()) as i32);
                commit_group_rename();
                if let Some(t) = target_of(hit.map(|a| a.1), ly) {
                    open_menu(hw, t, (lx, ly));
                }
                InvalidateRect(hw, null(), 0);
                return 0;
            }
            match (k, hit) {
                (Kind::Start, Some((_, Act::Power(1)))) => {
                    let mut at = POINT { x, y };
                    ClientToScreen(hw, &mut at);
                    crate::sleep_menu(if vert() { at.y } else { at.x });
                    return 0;
                }
                (Kind::Start, Some((_, Act::Power(2)))) => {
                    let mut at = POINT { x, y };
                    ClientToScreen(hw, &mut at);
                    crate::restart_menu(if vert() { at.y } else { at.x });
                    return 0;
                }
                (Kind::Cal, Some((_, Act::NoteOpen(id) | Act::Note(id) | Act::NoteText(id)))) => notes::open_menu(id, x, y, size(k).0),
                (Kind::Cal, Some((_, Act::NoteGroup(g) | Act::NoteGroupClear(g)))) => notes::open_menu_group(g, x, y, size(k).0),
                (Kind::Wifi, Some((_, Act::Net(_) | Act::NetOff))) if PASS.with_borrow(|p| p.is_none()) => {
                    let i = if let Some((_, Act::Net(i))) = act_at(k, x, y) { i } else { NETS.with_borrow(|n| n.iter().position(|n| n.connected)).unwrap_or(0) };
                    if let Some(ssid) = NETS.with_borrow(|n| n.get(i).map(|n| n.ssid.clone())) {
                        // keep the menu inside the panel
                        let (pw, ph) = (sc(size(k).0), sc(size(k).1));
                        let mh = sc(12 + CTX_ROW * ctx_items(&ssid).len() as i32);
                        CTX.set(Some((ssid, x.min(pw - sc(CTX_W) - sc(8)).max(sc(8)), y.min(ph - mh - sc(8)).max(sc(8)), now_ms())));
                    }
                }
                _ => {}
            }
            InvalidateRect(hw, null(), 0);
        }
        // a middle click on a window's row closes that window, as on a bar button (#401)
        WM_MBUTTONUP if k == Kind::Menu => {
            if let Some((rc, Act::Menu(i) | Act::MenuClose(i))) = act_at(k, x, y) {
                if MITEMS.with_borrow(|m| m.get(i as usize).is_some_and(|it| it.close)) {
                    run_act(Act::MenuClose(i), rc, x);
                }
            }
        }
        WM_LBUTTONUP => {
            if notes::thumb_held() {
                notes::thumb_up();
                ReleaseCapture();
            }
            if let Some(d) = SEC_DRAG.take() {
                if d.active {
                    ReleaseCapture();
                }
                if finish_sec_drag(size(Kind::Start).0, d, x, y) {
                    close();
                    return 0;
                }
                InvalidateRect(hw, null(), 0);
            }
            if let Some(d) = PIN_DRAG.take() {
                finish_pin_drag(hw, d, x, y);
            }
            if let Some(g) = TILE_GRAB.take() {
                ReleaseCapture();
                match tile_under(x, y) {
                    // not moved: a click (a drag that came back to its own place does nothing)
                    Some(i) if i == g.0 && !dragging((g.0, g.1, (x, y))) => {
                        let (l, t) = tile_at(i);
                        run_act(Act::Tile(i), r(l, t, l + TILE_W, t + TILE_H), x);
                    }
                    Some(i) if i != g.0 => set_order(moved(order(), g.0, i)),
                    _ => {}
                }
                if FLY.get().is_some() {
                    InvalidateRect(hw, null(), 0);
                }
            }
            let d = DRAG.replace(0);
            if d != 0 {
                ReleaseCapture();
                if d == 2 {
                    set_brightness(BRIGHT.get());
                }
                if let Some(at) = SEEK_AT.take().filter(|_| d == 3) {
                    crate::quick::seek(at);
                    InvalidateRect(hw, null(), 0);
                }
            }
        }
        WM_MOUSEWHEEL if k == Kind::Start && menu_open() => {
            let mut pt = POINT { x, y };
            ScreenToClient(hw, &mut pt);
            menu_wheel(hw, (wp >> 16) as i16 > 0, ((pt.x as f32 / SCALE.get()) as i32, (pt.y as f32 / SCALE.get()) as i32));
        }
        WM_MOUSEWHEEL if k == Kind::Cal => {
            let mut pt = POINT { x, y };
            ScreenToClient(hw, &mut pt);
            if notes::wheel((wp >> 16) as i16 > 0, (pt.x, pt.y), size(k).0) {
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_MOUSEWHEEL => {
            if k == Kind::Start && OPEN_PIN_GROUP.get().is_none() {
                let up = (wp >> 16) as i16 > 0;
                let layout = start_layout(size(Kind::Start).0);
                // with the A-Z column, the pane under the pointer scrolls
                let mut pt = POINT { x, y };
                ScreenToClient(hw, &mut pt);
                let (scroll, content) = match layout.split {
                    Some(s) if pt.x < sc(s) => (&SCROLL_LIST, layout.list_h),
                    _ => (&SCROLL_Y, layout.content_h),
                };
                let max_y = max_scroll_y(content);
                let cur = scroll.get();
                scroll.set(if up { (cur - WHEEL_STEP).max(0) } else { (cur + WHEEL_STEP).min(max_y) });
                clear_tile_glide();
                InvalidateRect(hw, null(), 0);
            }
        }
        // the notifications: arrows, Enter, Delete, Esc, and their menu's keys
        WM_KEYDOWN if k == Kind::Cal => {
            if let Some(close_it) = notes::key(wp as u16, size(k).0) {
                if close_it {
                    close();
                    return 0;
                }
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_CONTEXTMENU if k == Kind::Cal && lp == -1 => {
            if notes::menu_for_focus(size(k).0) {
                InvalidateRect(hw, null(), 0);
            }
        }
        // the right-click menu has the keyboard while it is open
        WM_KEYDOWN | WM_SYSKEYDOWN if k == Kind::Start && menu_open() => menu_key(hw, wp as u16),
        WM_CHAR if k == Kind::Start && menu_open() => {
            if menu_char(hw, wp as u32) {
                close();
                return 0;
            }
        }
        // Shift+F10 or the menu key: the menu of what the keyboard is on (lParam -1: not from the mouse)
        WM_CONTEXTMENU if k == Kind::Start && lp == -1 => open_for_selection(hw),
        // Ctrl+arrows resize Start, as in Windows 10
        WM_KEYDOWN if k == Kind::Start && GetKeyState(VK_CONTROL as i32) < 0 && matches!(wp as u16, VK_DOWN | VK_UP | VK_LEFT | VK_RIGHT) && GROUP_RENAME.with_borrow(|r| r.is_none()) && TILE_RENAME.with_borrow(|r| r.is_none()) => {
            key_step(hw, wp as u16);
        }
        WM_KEYDOWN if k == Kind::Start && OPEN_PIN_GROUP.get().is_none() && matches!(wp as u16, VK_DOWN | VK_UP | VK_LEFT | VK_RIGHT) => {
            if move_start_sel(size(Kind::Start).0, wp) {
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_CHAR if k == Kind::Cal && notes::skip_char() => {} // Enter / Esc the notifications took
        WM_CHAR => {
            let c = wp as u32;
            if k == Kind::Cal && c != 27 {
                // typing in the calendar goes to the reminder field (and the notifications let go of the keys)
                notes::blur();
                REM_PAST.set(false);
                match c {
                    13 => rem_commit(),
                    8 => _ = REM_TEXT.with_borrow_mut(|t| t.pop()),
                    _ => if let Some(ch) = char::from_u32(c).filter(|_| c >= 32) { REM_TEXT.with_borrow_mut(|t| if t.chars().count() < 80 { t.push(ch) }) },
                }
            } else if k == Kind::Cal && REM_TEXT.with_borrow(|t| !t.is_empty()) {
                REM_TEXT.set(String::new()); // Esc clears the field first, the next one closes
            } else if k == Kind::Start && GROUP_RENAME.with_borrow(|r| r.is_some()) {
                handle_group_rename_char(c);
            } else if k == Kind::Start && TILE_RENAME.with_borrow(|r| r.is_some()) {
                handle_tile_rename_char(c);
            } else if c == 27 && resizing() {
                cancel(hw); // Esc puts Start back to the size it had
            } else if c == 27 && SEC_DRAG.get().is_some_and(|d| d.active) {
                SEC_DRAG.set(None);
                ReleaseCapture();
                InvalidateRect(hw, null(), 0);
            } else if c == 27 {
                if CTX.with_borrow(|c| c.is_some()) {
                    CTX.set(None);
                } else if PASS.with_borrow(|p| p.is_some()) {
                    PASS.set(None);
                } else if k == Kind::Start && OPEN_PIN_GROUP.get().is_some() {
                    OPEN_PIN_GROUP.set(None); // Esc closes the group card without closing Start
                } else if k == Kind::Start && QUERY.with_borrow(|q| !q.is_empty()) {
                    QUERY.set(String::new()); // Esc clears the search first, the next one closes
                    QUERY_GEN.set(QUERY_GEN.get().wrapping_add(1));
                    SCROLL_Y.set(0);
                    SEL.set(0);
                } else {
                    close();
                    return 0;
                }
            } else if k == Kind::Wifi && PASS.with_borrow(|p| p.is_some()) {
                if c == 13 {
                    if let Some((i, p)) = PASS.take() {
                        NETS.with_borrow(|n| wifi_join(&n[i], &p));
                    }
                } else if let Some(p) = PASS.with_borrow_mut(|p| p.as_mut().map(|p| &mut p.1 as *mut String)) {
                    let p = &mut *p;
                    if c == 8 {
                        p.pop();
                    } else if let Some(ch) = char::from_u32(c).filter(|_| c >= 32) {
                        p.push(ch);
                    }
                }
            } else if k == Kind::Menu {
                let ch: String = char::from_u32(c).into_iter().flat_map(char::to_lowercase).collect();
                let hit = MKEYS.with_borrow_mut(|(typed, keys)| {
                    typed.push_str(&if ch.is_ascii() { ch } else { flip_layout(&ch) });
                    let hit = keys.iter().position(|k| *k == typed.as_str());
                    if !keys.iter().any(|k| k.starts_with(typed.as_str())) {
                        typed.clear();
                    }
                    hit
                });
                if let Some(i) = hit {
                    close();
                    if let Some(pick) = MPICK.take() {
                        pick(i);
                    }
                    return 0;
                }
            } else if k == Kind::Start {
                if c == 13 {
                    if OPEN_PIN_GROUP.get().is_none() && activate_start_sel(size(Kind::Start).0) {
                        close();
                        return 0;
                    }
                } else if c == 10 && QUERY.with_borrow(|q| !q.is_empty()) {
                    // Ctrl+Enter: the selected result's folder, the result picked in it
                    if reveal_start_sel(size(Kind::Start).0) {
                        close();
                        return 0;
                    }
                } else if c == 9 && QUERY.with_borrow(|q| !q.is_empty()) {
                    next_section(size(Kind::Start).0); // Tab: the first row of the next section
                } else {
                    let mut changed = false;
                    QUERY.with_borrow_mut(|q| {
                        let all = SELALL.replace(false);
                        if c == 1 {
                            SELALL.set(!q.is_empty()); // Ctrl+A
                        } else if c == 127 {
                            // Ctrl+Backspace: the last word
                            if all { q.clear() } else { let t = q.trim_end().len(); q.truncate(q[..t].rfind(' ').map_or(0, |i| i + 1)); }
                            changed = true;
                        } else if c == 8 {
                            if all { q.clear() } else { q.pop(); }
                            changed = true;
                        } else if let Some(ch) = char::from_u32(c).filter(|_| c >= 32) {
                            if all { q.clear() }
                            q.push(ch);
                            changed = true;
                        }
                    });
                    if changed {
                        OPEN_PIN_GROUP.set(None);
                        GROUP_RENAME.set(None);
                        if PIN_DRAG.take().is_some_and(|d| d.dirty) {
                            let layout = PIN_LAYOUT.lock().unwrap();
                            save_pins(&layout);
                        }
                        clear_tile_glide();
                        QUERY_GEN.set(QUERY_GEN.get().wrapping_add(1));
                        SCROLL_Y.set(0);
                        SEL.set(0);
                        files::find_files(hw);
                    }
                }
            }
            InvalidateRect(hw, null(), 0);
            repaint_bar();
        }
        _ => return DefWindowProcW(hw, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tile_glide_tests {
    #[test]
    fn glides_reach_their_place() {
        let mut x = 0.0;
        for _ in 0..10 {
            x = super::glide(x, 100.0, 16.0);
        }
        assert!(x > 85.0 && x < 100.0, "{x}");
        assert_eq!(super::glide(0.0, 100.0, 500.0), 100.0); // the panel just opened: no glide
    }
}

#[cfg(test)]
mod group_tests {
    #[test]
    fn folders_keep_their_apps_until_opened() {
        let p = |s: &str| format!(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\{s}");
        assert_eq!(super::group_of(&p(r"Git\Git Bash.lnk")), Some("Git"));
        assert_eq!(super::group_of(&p("Paint.lnk")), None);
        let paths = vec!["group:Git".to_string(), p(r"Git\Git Bash.lnk"), p(r"Git\Git GUI.lnk"), p("Paint.lnk"), p(r"Solo\Solo.lnk")];
        assert_eq!(super::grouped(&paths, vec![], ""), [0, 3, 4]); // a folder with one app has no row: the app is listed
        assert_eq!(super::grouped(&paths, vec![], "Git"), [0, 1, 2, 3, 4]);
        assert_eq!(super::grouped(&paths, vec![3], ""), [3, 0, 4]);
    }
}

#[cfg(test)]
mod state_read_tests {
    use super::*;

    #[test]
    fn only_replies_for_this_opening_and_revision_are_accepted() {
        let ready = |generation, revision| {
            let (tx, rx) = mpsc::channel();
            tx.send(42).unwrap();
            ReadSlot { job: Some(ReadJob { generation, revision, rx }), revision: 3, ..ReadSlot::new() }
        };
        assert_eq!(ready(6, 3).take(7), None);
        assert_eq!(ready(7, 2).take(7), None);
        assert_eq!(ready(7, 3).take(7), Some(42));
    }

    #[test]
    fn a_refresh_can_wait_behind_an_in_flight_read() {
        let (tx, rx) = mpsc::channel();
        let mut slot = ReadSlot { job: Some(ReadJob { generation: 1, revision: 0, rx }), ..ReadSlot::new() };
        slot.requested = true;
        assert_eq!(slot.take(2), None); // the previous opening is still reading
        assert!(!slot.start(2, || 9));
        assert!(slot.requested);
        tx.send(1).unwrap();
        assert_eq!(slot.take(2), None); // old reply is discarded and frees the worker slot
        assert!(slot.start(2, || 9));
        assert!(!slot.requested);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn search_exe_suffix_handles_unicode_paths() {
        for path in ["", "exe", "微", "微信", "游戏库", "文件.gz", "工具.exe备份", "🙂中文"] {
            assert!(!super::has_exe_suffix(path));
        }
        assert!(super::has_exe_suffix(r"C:\程序\微信.ExE"));
        assert!(super::has_exe_suffix("tool.exe"));
    }

    use super::{flip_layout, score, init, is_open, toggle, close_now, Kind, FLY, FH, GetModuleHandleW, GetUpdateRect, SetProcessDPIAware, null, null_mut, DestroyWindow, IsWindow};

    #[test]
    fn outputs_mark_the_default_and_distinguish_identical_names() {
        use winrust_common::audio::Dev;
        let devices = ["LG", "USB", "LG"].map(|name| name.to_string());
        let devices: Vec<_> = devices.into_iter().enumerate().map(|(i, name)| Dev { name, id: i.to_string(), default: i == 2 }).collect();
        let items = super::output_items(&devices);
        assert_eq!(items.iter().map(|it| (it.label.as_str(), it.on)).collect::<Vec<_>>(), [("1. LG", false), ("USB", false), ("2. LG", true)]);
    }

    #[test]
    fn start_keeps_its_rows_on_a_short_screen() {
        use super::{rows_in, ROWS, START_FOOT};
        assert_eq!(rows_in(640, 128), ROWS); // the usual panel: ten rows under the store banner
        assert_eq!(rows_in(640, 66), ROWS, "no banner: still ten, the panel keeps its size");
        assert_eq!(rows_in(480, 128), 7); // 1600x1200 at 200 %: a shorter panel, the search field stays on screen
        assert_eq!(rows_in(128 + START_FOOT + 3 * 40, 128), 3);
        assert_eq!(rows_in(100, 128), 0, "nonsense in, nothing out");
    }

    /// A window's row in an app's menu has a × of its own, inside the row and on top of it; other rows have none (#401).
    #[test]
    fn a_window_row_has_its_own_close_box() {
        use super::{act_at, rects, Act, MItem, MHEAD, MITEMS};
        MHEAD.set(None);
        MITEMS.set(vec![MItem::new("Edge – a").closable(), MItem::new("Edge – b").closable(), MItem::new("New window").sep()]);
        let rs = rects(Kind::Menu);
        let at = |a: Act| rs.iter().find(|(_, b)| *b == a).map(|(r, _)| *r);
        for i in 0..2u8 {
            let (row, x) = (at(Act::Menu(i)).unwrap(), at(Act::MenuClose(i)).unwrap());
            assert!(x.left > row.left && x.right <= row.right && x.top >= row.top && x.bottom <= row.bottom, "inside its row");
            let hit = act_at(Kind::Menu, (x.left + x.right) / 2, (x.top + x.bottom) / 2).map(|a| a.1);
            assert!(hit == Some(Act::MenuClose(i)), "a click on the × closes, it does not activate");
            let hit = act_at(Kind::Menu, row.left + 4, (row.top + row.bottom) / 2).map(|a| a.1);
            assert!(hit == Some(Act::Menu(i)), "the rest of the row still activates the window");
        }
        assert!(at(Act::MenuClose(2)).is_none(), "only window rows");
        MITEMS.set(Vec::new());
    }

    #[test]
    fn layout_flip_both_ways() {
        assert_eq!(flip_layout("сркщьу"), "chrome");
        assert_eq!(flip_layout("ntktuhfv"), "телеграм");
        assert_eq!(flip_layout("vs code"), "мы сщву");
    }

    #[test]
    fn wheel_only_scrolls_the_start_flyout() {
        use super::*;
        unsafe {
            let hwnd = CreateWindowExW(WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), null(), WS_POPUP | WS_VISIBLE, -32000, -32000, 100, 100, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            assert!(!hwnd.is_null());
            FH.set(hwnd);
            FLY.set(Some(Kind::Quick));
            SCROLL_Y.set(80);
            ValidateRect(hwnd, null());
            proc(hwnd, WM_MOUSEWHEEL, 120 << 16, 0);
            assert_eq!(SCROLL_Y.get(), 80);
            assert_eq!(GetUpdateRect(hwnd, null_mut(), 0), 0);

            FLY.set(Some(Kind::Start));
            proc(hwnd, WM_MOUSEWHEEL, 120 << 16, 0);
            assert_eq!(SCROLL_Y.get(), 0);
            assert_ne!(GetUpdateRect(hwnd, null_mut(), 0), 0);
            FH.set(null_mut());
            FLY.set(None);
            DestroyWindow(hwnd);
        }
    }

    /// The Win button always opens Start: a press right after a close is not dropped, and a state left saying "open" with no
    /// window behind it (CreateWindowExW failed) does not turn the button into a close-only no-op.
    #[test]
    fn win_button_always_opens_start() {
        unsafe {
            SetProcessDPIAware();
            init(GetModuleHandleW(null()));
            toggle(Kind::Start);
            assert!(is_open(Kind::Start), "the first press opens Start");
            assert_eq!(GetUpdateRect(FH.get(), null_mut(), 0), 0, "Start paints before returning to the message loop");
            toggle(Kind::Start);
            assert!(!is_open(Kind::Start), "the second press closes it");
            toggle(Kind::Start);
            assert!(is_open(Kind::Start), "a press right after the close opens it again");
            let live = FH.get();
            assert!(!live.is_null() && IsWindow(live) != 0);
            DestroyWindow(live);
            close_now();
            // the window is gone but the state still says "open" (what a failed creation or a kill behind our back leaves)
            FLY.set(Some(Kind::Start));
            FH.set(null_mut());
            toggle(Kind::Start);
            assert!(is_open(Kind::Start) && IsWindow(FH.get()) != 0, "the press opens a real panel");
            close_now();
        }
    }

    #[test]
    fn ranking() {
        assert_eq!(score("visual studio code", "vis"), Some(0));
        assert_eq!(score("visual studio code", "cod"), Some(1));
        assert_eq!(score("visual studio code", "vsc"), Some(2));
        assert_eq!(score("calculator", "cul"), Some(3));
        assert_eq!(score("calculator", "xyz"), None);
        assert_eq!(score("calculator", ""), None);
        assert_eq!(score("v", "v"), Some(0)); // one-letter initials do not count, the prefix does
    }
}

#[cfg(test)]
mod tile_tests {
    use super::*;

    #[test]
    fn saved_order_survives_junk_and_moves() {
        assert_eq!(parse_order(""), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(parse_order("2 2 99 x 0"), [2, 0, 1, 3, 4, 5, 6, 7, 8]);
        let o = parse_order("");
        assert_eq!(moved(o, 0, 2), [1, 2, 0, 3, 4, 5, 6, 7, 8]);
        assert_eq!(moved(o, 8, 0), [8, 0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(moved(o, 4, 4), o);
    }
}

#[cfg(test)]
mod hover_key_tests {
    use super::*;

    #[test]
    fn hover_keys_of_different_kinds_never_meet() {
        let mut starts = [HK_PIN, HK_ROW, HK_SLOT, HK_PAGE, HK_HEAD, HK_MEMBER, HK_CHROME, HK_FILE, notes::HK_NOTE, notes::HK_NOTE_G];
        starts.sort();
        for pair in starts.windows(2) {
            assert!(pair[1] - pair[0] >= 1_000_000, "each kind has a million keys of its own");
        }
        assert!(starts[0] >= 1_000_000, "flyout keys: cleared when a flyout opens");
    }
}
