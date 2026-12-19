//! topbar flyouts: Start: the app list, groups, search scoring and pins.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

/// Start's banner: the mod store lives in the search card (rs-launcher), opened on its "mods" page (hotkey id 3).
pub(super) unsafe fn open_store() -> bool {
    let h = FindWindowW(wide("rs_launcher").as_ptr(), null());
    if h.is_null() {
        return false;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    AllowSetForegroundWindow(pid); // the card must take the keyboard
    PostMessageW(h, WM_HOTKEY, 3, 0);
    true
}

/// The touch keyboard (TabTip), else the classic on-screen keyboard. Windows opens it by itself only for the Explorer shell.
pub fn touch_keyboard() {
    let tip = std::env::var_os("CommonProgramFiles").map(|p| std::path::PathBuf::from(p).join(r"microsoft shared\ink\TabTip.exe"));
    let exe = tip.filter(|p| p.is_file()).unwrap_or_else(|| "osk.exe".into());
    let _ = std::process::Command::new(exe).spawn();
}

pub(super) const START_HEADER_H: i32 = 34;
pub(super) const PIN_H: i32 = 86; // a tile's height with icons up to 32 px (pin_h(): taller for bigger icons)

/// The pinned icons' size in Start, logical px (Bar settings, "Icons on tiles"): 0 32, 1 24, 2 40, 3 48, 4 64.
pub(crate) fn start_icon_logical() -> i32 {
    match crate::opt(crate::Opt::StartIconSize) {
        1 => 24,
        2 => 40,
        3 => 48,
        4 => 64,
        _ => 32,
    }
}

/// The size Start loads and draws its icons at, px.
pub(crate) fn start_icon_px() -> i32 {
    sc(start_icon_logical())
}

/// A tile's height for icons `icon` logical px: room for the icon, its name and air around them.
#[cfg(test)]
pub(super) fn tile_h_for(icon: i32) -> i32 {
    tile_h_with(icon, 16)
}

/// A tile's height for icons `icon` and names `line` logical px tall.
pub(super) fn tile_h_with(icon: i32, line: i32) -> i32 {
    PIN_H.max(icon + 38 + line)
}

/// A pinned tile's height now, logical px (the icons' size and the app names' font).
pub(super) fn pin_h() -> i32 {
    tile_h_with(start_icon_logical(), crate::fonts::pick(crate::fonts::APPS).map_or(16, |f| crate::fonts::line_h(f.size)))
}

/// A row of the A-Z list, logical px: taller for a bigger app names font.
pub(super) fn list_h() -> i32 {
    LIST_H.max(crate::fonts::pick(crate::fonts::APPS).map_or(0, |f| crate::fonts::line_h(f.size) + 18))
}
pub(super) const LIST_H: i32 = 40;
pub(super) const LETTER_H: i32 = 24;
pub(super) const SECTION_GAP: i32 = 20;
pub(super) const WHEEL_STEP: i32 = 80;
pub(super) const GROUP_COLS: usize = 4;
pub(super) const GROUP_CARD_W: i32 = 400;
pub(super) const GROUP_TITLE_H: i32 = 48;
pub(super) const GROUP_ANIM_MS: f32 = 140.0;
pub(super) const TILE_GLIDE_MS: f32 = 150.0;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum StartNode {
    SectionHeader { text: &'static str, left: i32, right: i32, top: i32, bottom: i32 },
    LetterHeader { label: String, left: i32, right: i32, top: i32, bottom: i32 },
    /// A group's name over its apps (sections style); `item` is the group's index in `PinLayout.items`.
    /// `top..bottom` is the heading's line; `end` is the bottom of the whole group (its card) as shown now, folding
    /// included, and `folded` whether it is folded (or folding).
    /// `card` is the card's (left, top, right): under the heading, or around it.
    GroupHeader { item: usize, label: String, left: i32, top: i32, right: i32, bottom: i32, end: i32, folded: bool, card: (i32, i32, i32) },
    /// One app of the Pinned section in the sections style; `slot` indexes `pin_slots()`, `src` says where it sits.
    SectionTile { slot: usize, src: crate::start_pins::AppRef, size: TileSize, left: i32, top: i32, right: i32, bottom: i32 },
    /// "All apps ›" (to_all) or "‹ Back" at the right end of a section heading.
    PageSwitch { to_all: bool, top: i32, bottom: i32 },
    PinTile { idx: usize, left: i32, top: i32, right: i32, bottom: i32 },
    /// An app in the A-Z list or a search's results; `big`: the search's best match (a taller row with what it is).
    AppRow { idx: usize, left: i32, top: i32, right: i32, bottom: i32, tile: bool, big: bool },
    /// A file, folder or text hit of a search; `fi` counts in `files::file_rows`.
    FileRow { fi: usize, left: i32, top: i32, right: i32, bottom: i32, big: bool },
    /// "More" under a search section (0 apps, 1 files, 2 folders, 3 inside files): shows the rest of it.
    MoreRow { section: u8, more: usize, left: i32, top: i32, right: i32, bottom: i32 },
    /// A dim line in a search's results (file search is off, Windows Search failed).
    Note { text: String, left: i32, top: i32, right: i32, bottom: i32 },
}

/// A file row's height (two lines), and a best match's.
pub(super) fn file_h() -> i32 {
    list_h() + 14
}
pub(super) fn best_h() -> i32 {
    list_h() + 26
}

/// The A-Z column's width beside the pinned groups (Start11's layout), logical px.
pub(super) const COL_W: i32 = 300;

thread_local! {
    // how far the A-Z column is scrolled (it scrolls on its own beside the pins)
    pub(super) static SCROLL_LIST: Cell<i32> = const { Cell::new(0) };
    // how many apps at the top of the list are the recently installed ones
    pub(super) static RECENT_N: Cell<usize> = const { Cell::new(0) };
}

/// The A-Z list as a column at the left of the pinned groups (Bar settings: All apps list, sections style only).
pub(super) fn column_mode() -> bool {
    crate::opt(crate::Opt::StartAllPage) == 2 && sections_mode() && QUERY.with_borrow(|q| q.is_empty())
}

/// The scroll of the pane a node at logical x `left` is in: the A-Z column's left of `split`, the rest's.
pub(super) fn pane_sy(split: Option<i32>, left: i32) -> i32 {
    if split.is_some_and(|s| left < s) { SCROLL_LIST.get() } else { SCROLL_Y.get() }
}

/// The apps installed in the last `days` days before `now` (unix seconds), newest first, at most `max`: (index, when).
pub(super) fn pick_recent(entries: &[(usize, u64)], now: u64, days: u64, max: usize) -> Vec<usize> {
    let since = now.saturating_sub(days * 86_400);
    let mut v: Vec<(usize, u64)> = entries.iter().copied().filter(|&(_, t)| t > since && t <= now + 86_400).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.into_iter().take(max).map(|(i, _)| i).collect()
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// When each Store package was installed (its key's last write), by lower-case family name.
fn store_install_times() -> HashMap<String, u64> {
    use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW};
    let mut out = HashMap::new();
    unsafe {
        let mut key: HKEY = null_mut();
        let path = wide(r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages");
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return out;
        }
        let mut buf = [0u16; 512];
        for i in 0.. {
            let mut len = buf.len() as u32;
            let mut ft: windows_sys::Win32::Foundation::FILETIME = zeroed();
            if RegEnumKeyExW(key, i, buf.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), &mut ft) != 0 {
                break;
            }
            // Name_Version_Arch_ResourceId_PublisherId -> family Name_PublisherId
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            let parts: Vec<&str> = full.split('_').collect();
            if parts.len() >= 2 {
                let family = format!("{}_{}", parts[0], parts[parts.len() - 1]).to_lowercase();
                let t = ((ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64) / 10_000_000;
                let unix = t.saturating_sub(11_644_473_600);
                let e = out.entry(family).or_insert(0);
                *e = (*e).max(unix);
            }
        }
        RegCloseKey(key);
    }
    out
}

pub(super) struct StartLayout {
    pub(super) nodes: Vec<StartNode>,
    pub(super) content_h: i32,
    pub(super) pin_count: usize,
    pub(super) app_count: usize,
    pub(super) file_count: usize, // a search's file rows, after the apps (the keyboard counts through both)
    pub(super) all_grid: bool,
    pub(super) split: Option<i32>, // with the A-Z column: where the pins begin (logical x)
    pub(super) list_h: i32,        // the A-Z column's own height
}

/// Top of Start's single scrollable viewport under the search bar (and optional store banner) (#352).
pub(super) fn list_y() -> i32 {
    if crate::opt(crate::Opt::StartStore) == 0 { 66 } else { 128 }
}

/// Start's height in logical px: 640, less when that does not fit next to the bar. On 1600x1200 at 175 % (or a bigger
/// scale) the panel began above the top of the screen and the search field was gone (#474). Never under three rows.
pub(super) fn start_h() -> i32 {
    let room = (unsafe { pop_room() } as f32 / SCALE.get()) as i32;
    let want = START_LIVE.get().map_or_else(|| height_of(crate::opt(crate::Opt::StartHeight), room), |s| s.1);
    room.min(want).max(list_y() + LIST_H * 3 + START_FOOT)
}

/// Start's width in logical px: the bar's "Width" choice, never wider than the screen (a portrait one is 1080 px).
pub(super) fn start_w() -> i32 {
    let screen = (unsafe { GetSystemMetrics(SM_CXSCREEN) } as f32 / SCALE.get()) as i32 - 16;
    let want = START_LIVE.get().map_or_else(|| width_of(crate::opt(crate::Opt::StartWidth)), |s| s.0);
    want.min(screen).max(400)
}

/// Width of "All apps ›" / "‹ Back" at the right end of a section heading, logical px.
pub(super) const PAGE_SWITCH_W: i32 = 110;

/// Groups drawn as a heading with their apps under it, instead of folder tiles (the bar's "Pinned groups" choice).
pub(super) fn sections_mode() -> bool {
    crate::opt(crate::Opt::StartGroupStyle) == 1
}

/// "A-Z list on its own page", while nothing is typed: typing still searches everything.
pub(super) fn page_mode() -> bool {
    crate::opt(crate::Opt::StartAllPage) == 1 && QUERY.with_borrow(|q| q.is_empty()) // 2 is the column
}

/// Tiles per row inside one group in the sections style (the bar's "Tiles per group row"): 4 unless 3..=6 is picked.
pub(super) fn group_tiles() -> usize {
    match crate::opt(crate::Opt::StartGroupTiles) {
        v @ 3..=6 => v as usize,
        _ => 4,
    }
}

/// A pinned app's tile in the sections style, Start11 / Windows 10 style. In units of half a Medium tile:
/// Small 1x1 (icon only), Medium 2x2, Wide 4x2, Large 4x4.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum TileSize {
    Small,
    #[default]
    Medium,
    Wide,
    Large,
}

impl TileSize {
    pub(super) const ALL: [TileSize; 4] = [TileSize::Small, TileSize::Medium, TileSize::Wide, TileSize::Large];

    /// (columns, rows) in half-tile units.
    pub(super) fn units(self) -> (usize, usize) {
        match self {
            TileSize::Small => (1, 1),
            TileSize::Medium => (2, 2),
            TileSize::Wide => (4, 2),
            TileSize::Large => (4, 4),
        }
    }

    fn code(self) -> char {
        match self {
            TileSize::Small => 's',
            TileSize::Medium => 'm',
            TileSize::Wide => 'w',
            TileSize::Large => 'l',
        }
    }

    fn from_code(c: &str) -> Option<TileSize> {
        Some(match c.trim() {
            "s" => TileSize::Small,
            "m" => TileSize::Medium,
            "w" => TileSize::Wide,
            "l" => TileSize::Large,
            _ => return None,
        })
    }

    /// The largest size that fits an area `width` units wide (a Large tile in a 2-unit group shows as Medium).
    pub(super) fn fit(self, width: usize) -> TileSize {
        let mut s = self;
        while s.units().0 > width.max(1) {
            s = match s {
                TileSize::Large | TileSize::Wide => TileSize::Medium,
                _ => TileSize::Small,
            };
        }
        s
    }
}

/// Places tiles first-fit, row by row, in an area `width` units wide (as Windows 10 and Start11 pack a group).
/// Returns each tile's (x, y, size as placed) in units and the number of unit rows used.
pub(super) fn pack(sizes: &[TileSize], width: usize) -> (Vec<(usize, usize, TileSize)>, usize) {
    let width = width.max(1);
    let mut used: Vec<Vec<bool>> = Vec::new();
    let mut out = Vec::with_capacity(sizes.len());
    for &want in sizes {
        let size = want.fit(width);
        let (w, h) = size.units();
        let free = |used: &Vec<Vec<bool>>, x: usize, y: usize| (y..y + h).all(|r| (x..x + w).all(|c| used.get(r).is_none_or(|row| !row[c])));
        let mut y = 0;
        let (px, py) = loop {
            if let Some(x) = (0..=width - w).find(|&x| free(&used, x, y)) {
                break (x, y);
            }
            y += 1;
        };
        while used.len() < py + h {
            used.push(vec![false; width]);
        }
        for row in used.iter_mut().skip(py).take(h) {
            row[px..px + w].fill(true);
        }
        out.push((px, py, size));
    }
    (out, used.len())
}

/// Tile sizes by lower-case path; `%APPDATA%\topbar-start-sizes.txt`, `path<TAB>s|m|w|l` per line (missing: Medium).
static SIZES: Mutex<Option<HashMap<String, TileSize>>> = Mutex::new(None);

fn sizes_file() -> PathBuf {
    appdata_file("topbar-start-sizes.txt")
}

pub(super) fn parse_sizes(text: &str) -> HashMap<String, TileSize> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter_map(|(p, c)| Some((p.trim().to_lowercase(), TileSize::from_code(c)?)))
        .filter(|(p, s)| !p.is_empty() && *s != TileSize::Medium)
        .collect()
}

pub(super) fn serialize_sizes(sizes: &HashMap<String, TileSize>) -> String {
    let mut v: Vec<_> = sizes.iter().collect();
    v.sort_by(|a, b| a.0.cmp(b.0));
    v.into_iter().map(|(p, s)| format!("{p}\t{}\n", s.code())).collect()
}

/// Read again each time Start opens.
pub(super) fn sizes_load() {
    *SIZES.lock().unwrap() = Some(parse_sizes(&std::fs::read_to_string(sizes_file()).unwrap_or_default()));
}

pub(super) fn tile_size(path: &str) -> TileSize {
    SIZES.lock().unwrap().as_ref().and_then(|m| m.get(&path.to_lowercase()).copied()).unwrap_or_default()
}

/// Keeps `size` for the pinned app at `path` (Medium is the default and is not written).
pub(super) fn set_tile_size(path: &str, size: TileSize) {
    let mut g = SIZES.lock().unwrap();
    let map = g.get_or_insert_with(HashMap::new);
    if size == TileSize::Medium {
        map.remove(&path.to_lowercase());
    } else {
        map.insert(path.to_lowercase(), size);
    }
    save_later(sizes_file(), serialize_sizes(map));
}

/// Between a heading above its card and the card, logical px.
pub(super) const HEAD_GAP: i32 = 4;

/// Height of a group's heading in the sections style, logical px.
pub(super) const GROUP_HEAD_H: i32 = LETTER_H + 6;
/// Space under a group before the next one in its column.
pub(super) const GROUP_GAP: i32 = 10;

/// Masonry: each group (by height, in order) goes into the column that is least tall so far; ties go left; `gap` px go
/// under each group. Returns (column, top) per group, tops relative to where the groups start.
pub(super) fn masonry(heights: &[i32], cols: usize, gap: i32) -> Vec<(usize, i32)> {
    let mut col_h = vec![0; cols.max(1)];
    heights
        .iter()
        .map(|&h| {
            let c = (0..col_h.len()).min_by_key(|&c| (col_h[c], c)).unwrap_or(0);
            let top = col_h[c];
            col_h[c] += h + gap;
            (c, top)
        })
        .collect()
}

/// How the sections style lays itself out (the bar's Start options), handed to `section_nodes`.
pub(super) struct SecOpts<'a> {
    pub(super) cols: usize,
    pub(super) per_group: usize,
    pub(super) gap: i32,    // under each group and under the loose pins
    pub(super) pad: i32,    // inside a group's card; 0 without cards
    pub(super) head_h: i32, // a heading's line
    pub(super) tile_h: i32, // a Medium tile's height
    pub(super) head_above: bool, // the heading over the card (Start11), not inside it
    pub(super) x0: i32,          // where the groups begin (the A-Z column may come first)
    pub(super) size_of: &'a dyn Fn(&str) -> TileSize,
    pub(super) open_of: &'a dyn Fn(&str) -> f32, // 1 open, 0 folded, between while folding
}

#[cfg(test)]
impl SecOpts<'static> {
    /// No cards, normal spacing and headings, every tile Medium, every group open.
    pub(super) fn plain(cols: usize, per_group: usize) -> SecOpts<'static> {
        SecOpts { cols, per_group, gap: GROUP_GAP, pad: 0, head_h: GROUP_HEAD_H, tile_h: PIN_H, head_above: false, x0: 12, size_of: &|_| TileSize::Medium, open_of: &|_| 1.0 }
    }
}

/// The options as the bar's settings have them now.
pub(super) fn sec_opts_now() -> SecOpts<'static> {
    let gap = match crate::opt(crate::Opt::StartSpacing) {
        1 => 6,
        2 => 18,
        _ => GROUP_GAP,
    };
    let pad = if crate::opt(crate::Opt::StartGroupCards) != 0 { gap.max(8) } else { 0 };
    let head_h = match crate::fonts::pick(crate::fonts::HEADINGS) {
        Some(f) => GROUP_HEAD_H.max(crate::fonts::line_h(f.size) + 14), // the heading's font sets its line
        None => match crate::opt(crate::Opt::StartHeadSize) {
            1 => GROUP_HEAD_H - 4,
            2 => GROUP_HEAD_H + 10,
            _ => GROUP_HEAD_H,
        },
    };
    SecOpts { cols: grid_cols(), per_group: group_tiles(), gap, pad, head_h, tile_h: pin_h(), head_above: crate::opt(crate::Opt::StartHeadAbove) != 0, x0: 12, size_of: &tile_size, open_of: &fold_open }
}

/// Folded groups by lower-case name; `%APPDATA%\topbar-start-collapsed.txt`, one name per line.
static COLLAPSED: Mutex<Option<HashSet<String>>> = Mutex::new(None);
pub(super) const FOLD_MS: f32 = 160.0;

thread_local! {
    // a group folding or unfolding: (from, to, start ms) by lower-case name
    static FOLD: RefCell<HashMap<String, (f32, f32, u64)>> = RefCell::new(HashMap::new());
}

fn collapsed_file() -> PathBuf {
    appdata_file("topbar-start-collapsed.txt")
}

pub(super) fn collapsed_load() {
    let text = std::fs::read_to_string(collapsed_file()).unwrap_or_default();
    *COLLAPSED.lock().unwrap() = Some(text.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect());
}

pub(super) fn is_collapsed(name: &str) -> bool {
    COLLAPSED.lock().unwrap().as_ref().is_some_and(|c| c.contains(&name.to_lowercase()))
}

fn set_collapsed(name: &str, on: bool) {
    let mut g = COLLAPSED.lock().unwrap();
    if NO_SAVE.get() {
        let set = g.get_or_insert_with(HashSet::new);
        if on { set.insert(name.to_lowercase()) } else { set.remove(&name.to_lowercase()) };
        return; // the benchmark: in memory only
    }
    let set = g.get_or_insert_with(HashSet::new);
    if on {
        set.insert(name.to_lowercase());
    } else {
        set.remove(&name.to_lowercase());
    }
    let mut v: Vec<&String> = set.iter().collect();
    v.sort();
    save_later(collapsed_file(), v.into_iter().map(|n| format!("{n}\n")).collect::<String>());
}

/// Start's animations: on unless switched off in the bar's settings or in Windows ("Animation effects").
pub(super) fn animations_on() -> bool {
    thread_local! {
        // asked of Windows at most every half second (every tile asks, every frame)
        static ANIM: Cell<(bool, u64)> = const { Cell::new((true, 0)) };
    }
    let now = unsafe { now_ms() };
    let (on, at) = ANIM.get();
    if at != 0 && now.saturating_sub(at) < 500 {
        return on;
    }
    let mut sys: i32 = 1;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut sys as *mut i32 as *mut _, 0) };
    let on = crate::opt(crate::Opt::StartNoAnim) == 0 && sys != 0;
    ANIM.set((on, now));
    on
}

/// Writes `text` to `path` off the UI thread a moment later (only the last of quick changes): a click never waits for
/// the disk. Nothing is written while benchmarking.
pub(super) fn save_later(path: PathBuf, text: String) {
    use std::sync::{Condvar, OnceLock};
    static Q: OnceLock<(Mutex<HashMap<PathBuf, String>>, Condvar)> = OnceLock::new();
    if NO_SAVE.get() {
        return;
    }
    let (lock, cv) = Q.get_or_init(|| {
        std::thread::spawn(|| {
            let (lock, cv) = Q.get().unwrap();
            loop {
                {
                    let mut q = lock.lock().unwrap();
                    while q.is_empty() {
                        q = cv.wait(q).unwrap();
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
                let batch = std::mem::take(&mut *lock.lock().unwrap());
                for (p, t) in batch {
                    let _ = std::fs::write(p, t);
                }
            }
        });
        (Mutex::new(HashMap::new()), Condvar::new())
    });
    lock.lock().unwrap().insert(path, text);
    cv.notify_one();
}

/// How open a group is right now: 1 open, 0 folded, eased in between while it moves (and asks for another frame).
pub(super) fn fold_open(name: &str) -> f32 {
    let target = if is_collapsed(name) { 0.0 } else { 1.0 };
    let now = unsafe { now_ms() };
    FOLD.with_borrow_mut(|m| match m.get(&name.to_lowercase()).copied() {
        Some((from, to, t0)) => {
            let t = now.saturating_sub(t0) as f32 / FOLD_MS;
            if t >= 1.0 || to != target {
                m.remove(&name.to_lowercase());
                target
            } else {
                BUSY.set(true);
                from + (to - from) * ease_out(t)
            }
        }
        None => target,
    })
}

thread_local! {
    // where each sections tile was at the last paint, by lower-case path (layout px): a move glides from there
    static SEC_SEEN: RefCell<HashMap<String, (i32, i32)>> = RefCell::new(HashMap::new());
}

/// Start opened: the first paint places tiles without gliding.
pub(super) fn sec_seen_clear() {
    SEC_SEEN.with_borrow_mut(HashMap::clear);
}

/// The glide (client px) of a sections tile now at layout (x, y): when it sat elsewhere at the last paint (a drop, a
/// resize, a setting), it glides from there, eased over TILE_GLIDE_MS. While a group folds, the tiles under it follow
/// the fold itself, so no glide starts then.
pub(super) fn sec_glide(path: &str, x: i32, y: i32, now: u64) -> (i32, i32) {
    let key = format!("sec:{}", path.to_lowercase());
    let moved = SEC_SEEN.with_borrow_mut(|m| m.insert(key.clone(), (x, y)).filter(|&old| old != (x, y)));
    let folding = FOLD.with_borrow(|m| !m.is_empty());
    if let Some((ox, oy)) = moved {
        if animations_on() && !folding && !resizing() {
            let (cx, cy) = tile_glide_current(&key, now); // from where it is drawn right now
            TILE_GLIDE.with_borrow_mut(|m| m.insert(key.clone(), (sc(ox - x) as f32 + cx, sc(oy - y) as f32 + cy, now)));
        }
    }
    tile_glide_offset(&key, now)
}

/// Start opening: the `k`-th section (0 = the loose pins) rises 8 px into place, 20 ms after the one before it,
/// over 180 ms. In client px, 0 once in place or with animations off.
pub(super) fn sec_rise(k: usize, now: u64) -> i32 {
    if !animations_on() {
        return 0;
    }
    let t = (now.saturating_sub(T0.get() + 20 * k as u64) as f32 / 180.0).min(1.0);
    if t < 1.0 {
        BUSY.set(true);
    }
    (sc(8) as f32 * (1.0 - ease_out(t))).round() as i32
}

/// Folds or unfolds a group (a click on its heading), gliding unless animations are off.
pub(super) fn toggle_fold(name: &str) {
    let from = fold_open(name);
    let fold = !is_collapsed(name);
    set_collapsed(name, fold);
    if animations_on() {
        let now = unsafe { now_ms() };
        FOLD.with_borrow_mut(|m| m.insert(name.to_lowercase(), (from, if fold { 0.0 } else { 1.0 }, now)));
        BUSY.set(true);
    }
}

/// Each group's own colour by lower-case name; `%APPDATA%\\topbar-start-group-colors.txt`, "name<TAB>#RRGGBB" lines.
static GROUP_COLORS: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);

fn group_colors_file() -> PathBuf {
    appdata_file("topbar-start-group-colors.txt")
}

pub(super) fn parse_group_colors(text: &str) -> HashMap<String, u32> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter_map(|(n, c)| Some((n.trim().to_lowercase(), crate::color::parse_hex(c)?)))
        .filter(|(n, _)| !n.is_empty())
        .collect()
}

pub(super) fn serialize_group_colors(m: &HashMap<String, u32>) -> String {
    let mut v: Vec<(&String, &u32)> = m.iter().collect();
    v.sort();
    v.into_iter().map(|(n, &c)| format!("{n}\t{}\n", crate::color::hex(c))).collect()
}

pub(super) fn group_colors_load() {
    let text = std::fs::read_to_string(group_colors_file()).unwrap_or_default();
    *GROUP_COLORS.lock().unwrap() = Some(parse_group_colors(&text));
}

pub(super) fn own_color(name: &str) -> Option<u32> {
    GROUP_COLORS.lock().unwrap().as_ref().and_then(|m| m.get(&name.to_lowercase()).copied())
}

/// Gives group `name` its own colour, or (None) takes it away.
pub(crate) fn set_group_color(name: &str, c: Option<u32>) {
    let mut g = GROUP_COLORS.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    match c {
        Some(c) => m.insert(name.to_lowercase(), c),
        None => m.remove(&name.to_lowercase()),
    };
    save_later(group_colors_file(), serialize_group_colors(m));
}

/// How many groups have their own colour (Bar settings), and taking them all away.
pub(crate) fn group_color_count() -> usize {
    if GROUP_COLORS.lock().unwrap().is_none() {
        group_colors_load();
    }
    GROUP_COLORS.lock().unwrap().as_ref().map_or(0, HashMap::len)
}

pub(crate) fn clear_group_colors() {
    *GROUP_COLORS.lock().unwrap() = Some(HashMap::new());
    let _ = std::fs::remove_file(group_colors_file());
}

/// The palette chosen in Bar settings, if any.
pub(crate) fn card_palette() -> Option<&'static crate::color::Palette> {
    match crate::opt(crate::Opt::StartCardPalette) {
        0 => None,
        v => crate::color::PALETTES.get(v as usize - 1),
    }
}

/// The colour of group `name`, the `index`-th group: see `color::resolve`.
pub(super) fn group_color(name: &str, index: usize) -> Option<u32> {
    crate::color::resolve(own_color(name), card_palette(), index, crate::color::opt_color(crate::opt(crate::Opt::StartCardColor)))
}

/// What a group's colour paints besides its card: its heading, its edge, a stripe at its side.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct CardParts {
    pub(super) heading: bool,
    pub(super) edge: bool,
    pub(super) stripe: bool,
}

/// The parts from the option, which stores what differs from heading + edge.
pub(super) fn parts_of(v: u32) -> CardParts {
    let b = v ^ 3;
    CardParts { heading: b & 1 != 0, edge: b & 2 != 0, stripe: b & 4 != 0 }
}

/// How much of its colour a card takes.
pub(crate) fn card_tint() -> f32 {
    match crate::opt(crate::Opt::StartCardTint) {
        1 => 0.08,
        2 => 0.30,
        _ => 0.16,
    }
}

/// Moves `old`'s entry of a by-name map to `new` (case-insensitive keys). true: there was one.
pub(super) fn rekey<V>(m: &mut HashMap<String, V>, old: &str, new: &str) -> bool {
    match m.remove(&old.to_lowercase()) {
        Some(v) => {
            m.insert(new.to_lowercase(), v);
            true
        }
        None => false,
    }
}

/// Renames the group at `items[item]` from `old` (the heading's menu, typed into the search field); its own colour and
/// whether it is folded go with it (both are kept by name).
pub(super) fn rename_group_at(item: usize, old: &str, new: &str) {
    let renamed = {
        let mut layout = PIN_LAYOUT.lock().unwrap();
        let still = matches!(layout.items.get(item), Some(crate::start_pins::StartItem::Group { name, .. }) if name.eq_ignore_ascii_case(old));
        if !still || !layout.rename_group(item, new) {
            return;
        }
        save_pins(&layout);
        match layout.items.get(item) {
            Some(crate::start_pins::StartItem::Group { name, .. }) => name.clone(),
            _ => return,
        }
    };
    if renamed.to_lowercase() == old.to_lowercase() {
        return;
    }
    let save = !NO_SAVE.get();
    {
        let mut g = GROUP_COLORS.lock().unwrap();
        if let Some(m) = g.as_mut() {
            if rekey(m, old, &renamed) && save {
                save_later(group_colors_file(), serialize_group_colors(m));
            }
        }
    }
    let mut g = COLLAPSED.lock().unwrap();
    if let Some(set) = g.as_mut() {
        if set.remove(&old.to_lowercase()) {
            set.insert(renamed.to_lowercase());
            if save {
                let mut v: Vec<&String> = set.iter().collect();
                v.sort();
                save_later(collapsed_file(), v.into_iter().map(|n| format!("{n}\n")).collect::<String>());
            }
        }
    }
}

/// Folds or unfolds every group (the heading's right-click menu).
pub(super) fn fold_all(fold: bool) {
    let names: Vec<String> = PIN_LAYOUT
        .lock()
        .unwrap()
        .items
        .iter()
        .filter_map(|it| if let crate::start_pins::StartItem::Group { name, .. } = it { Some(name.clone()) } else { None })
        .collect();
    for n in names {
        if is_collapsed(&n) != fold {
            toggle_fold(&n);
        }
    }
}

/// In the sections style every pinned app is one tile: the loose ones first, then each group's apps in order.
pub(super) fn pin_slots() -> Vec<String> {
    slots_of(&PIN_LAYOUT.lock().unwrap())
}

pub(super) fn slots_of(layout: &crate::start_pins::PinLayout) -> Vec<String> {
    use crate::start_pins::StartItem;
    let loose = layout.items.iter().filter_map(|it| if let StartItem::App(p) = it { Some(p.clone()) } else { None });
    let grouped = layout.items.iter().flat_map(|it| if let StartItem::Group { apps, .. } = it { apps.clone() } else { Vec::new() });
    loose.chain(grouped).collect()
}

/// Arrow keys among the section tiles, by where the tiles sit: Left/Right step along; Up/Down stay in the group column
/// (masonry) while it has a tile that way, else go to the nearest row above or below, at the nearest tile.
pub(super) fn section_step(nodes: &[StartNode], cur: usize, key: u16) -> Option<usize> {
    use crate::start_pins::AppRef;
    // the column a group sits in, by its heading's left edge
    let col_of = |item: usize| nodes.iter().find_map(|n| match *n {
        StartNode::GroupHeader { item: i, left, .. } if i == item => Some(left),
        _ => None,
    });
    let tiles: Vec<(usize, i32, i32, Option<i32>)> = nodes
        .iter()
        .filter_map(|n| match *n {
            StartNode::SectionTile { slot, src, left, top, right, .. } => {
                let col = if let AppRef::Member(g, _) = src { col_of(g) } else { None };
                Some((slot, (left + right) / 2, top, col))
            }
            _ => None,
        })
        .collect();
    let &(_, cx, cy, ccol) = tiles.iter().find(|t| t.0 == cur)?;
    let step = |pool: &[&(usize, i32, i32, Option<i32>)]| -> Option<usize> {
        let row = if key == VK_UP {
            pool.iter().filter(|t| t.2 < cy).map(|t| t.2).max()?
        } else {
            pool.iter().filter(|t| t.2 > cy).map(|t| t.2).min()?
        };
        pool.iter().filter(|t| t.2 == row).min_by_key(|t| (t.1 - cx).abs()).map(|t| t.0)
    };
    match key {
        VK_LEFT => cur.checked_sub(1),
        VK_RIGHT => tiles.iter().any(|t| t.0 == cur + 1).then_some(cur + 1),
        VK_UP | VK_DOWN => {
            let all: Vec<_> = tiles.iter().collect();
            let same: Vec<_> = tiles.iter().filter(|t| ccol.is_some() && t.3 == ccol).collect();
            step(&same).or_else(|| step(&all))
        }
        _ => None,
    }
}

/// What a drag in the sections style holds: a tile (by slot) or a whole group (by its heading, `items` index).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SecSrc {
    Tile(usize),
    Group(usize),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct SecDrag {
    pub(super) src: SecSrc,
    pub(super) down: (i32, i32), // client px
    pub(super) cur: (i32, i32),
    pub(super) active: bool,
}

/// Where a drop lands: an app to a new place, or a group to the place of the group at `items[to]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SecDrop {
    App(crate::start_pins::Dest),
    Group(usize),
}

/// The feedback for a drop, in layout px (logical, relative to the list's top): an insertion bar or a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SecMark {
    Bar { x: i32, top: i32, bottom: i32 },
    Box { left: i32, top: i32, right: i32, bottom: i32 },
}

/// The drop target under `pt` (layout px) for `src` among the sections `nodes`; `group_len(item)` gives a group's size.
/// Tile on a group tile: before/after it. Tile on a heading or anywhere else on the group's card: the end of that group.
/// Tile on a loose tile: the middle 40 % makes a new group with it, the sides place it loose before/after. Tile on the
/// Pinned heading: loose, at the end. Group on another group's heading, tiles or card: that group's place. Else None.
pub(super) fn section_drop(nodes: &[StartNode], src: SecSrc, from: Option<crate::start_pins::AppRef>, items: usize, group_len: impl Fn(usize) -> usize, pt: (i32, i32)) -> Option<(SecDrop, SecMark)> {
    use crate::start_pins::{AppRef, Dest};
    let inside = |l: i32, t: i32, r: i32, b: i32| pt.0 >= l && pt.0 < r && pt.1 >= t && pt.1 < b;
    for n in nodes {
        match (*n).clone() {
            StartNode::SectionTile { src: at, left, top, right, bottom, .. } if inside(left, top, right, bottom) => {
                let (w, rel) = (right - left, pt.0 - left);
                let first_half = rel < w / 2;
                return match (src, at) {
                    (SecSrc::Group(gi), AppRef::Member(g, _)) if g != gi => Some((SecDrop::Group(g), group_box(nodes, g)?)),
                    (SecSrc::Group(_), _) => None,
                    (SecSrc::Tile(_), AppRef::Member(g, m)) => {
                        let to = if first_half { m } else { m + 1 };
                        Some((SecDrop::App(Dest::InGroup(g, to)), SecMark::Bar { x: if first_half { left } else { right }, top, bottom }))
                    }
                    (SecSrc::Tile(_), AppRef::Loose(i)) => {
                        if from != Some(AppRef::Loose(i)) && rel >= w * 3 / 10 && rel <= w * 7 / 10 {
                            Some((SecDrop::App(Dest::NewGroupWith(i)), SecMark::Box { left, top, right, bottom }))
                        } else {
                            let to = if first_half { i } else { i + 1 };
                            Some((SecDrop::App(Dest::Loose(to)), SecMark::Bar { x: if first_half { left } else { right }, top, bottom }))
                        }
                    }
                };
            }
            StartNode::GroupHeader { item, left, top, right, bottom, .. } if inside(left, top, right, bottom) => {
                return match src {
                    SecSrc::Tile(_) => Some((SecDrop::App(Dest::InGroup(item, group_len(item))), SecMark::Box { left, top, right, bottom })),
                    SecSrc::Group(gi) if gi != item => Some((SecDrop::Group(item), SecMark::Box { left, top, right, bottom })),
                    SecSrc::Group(_) => None,
                };
            }
            StartNode::SectionHeader { top, bottom, .. } if matches!(src, SecSrc::Tile(_)) && pt.1 >= top && pt.1 < bottom => {
                return Some((SecDrop::App(Dest::Loose(items)), SecMark::Box { left: 12, top, right: pt.0.max(24), bottom }));
            }
            _ => {}
        }
    }
    // the rest of a group's card (its whole place without cards): a tile goes to the end of that group, a group takes
    // its place; a folded card (the heading above it) has no body
    for n in nodes {
        if let StartNode::GroupHeader { item, end, card: (left, top, right), .. } = *n {
            if right > left && end > top && inside(left, top, right, end) {
                let card = SecMark::Box { left, top, right, bottom: end };
                return match src {
                    SecSrc::Tile(_) => Some((SecDrop::App(Dest::InGroup(item, group_len(item))), card)),
                    SecSrc::Group(gi) if gi != item => Some((SecDrop::Group(item), card)),
                    SecSrc::Group(_) => None,
                };
            }
        }
    }
    None
}

/// The heading box of the group at `items[g]`.
fn group_box(nodes: &[StartNode], g: usize) -> Option<SecMark> {
    nodes.iter().find_map(|n| match *n {
        StartNode::GroupHeader { item, left, top, right, bottom, .. } if item == g => Some(SecMark::Box { left, top, right, bottom }),
        _ => None,
    })
}

/// Layout px (logical, the list's coordinates with the scroll) of a point in Start's client px.
pub(super) fn to_layout(x: i32, y: i32) -> (i32, i32) {
    let s = SCALE.get();
    ((x as f32 / s) as i32, (y as f32 / s) as i32 - list_y() + SCROLL_Y.get())
}

/// The drop under client point (x, y) for the drag `d`, with what is being moved resolved against the current layout.
pub(super) fn sec_target(w: i32, d: SecDrag, x: i32, y: i32) -> Option<(SecDrop, SecMark)> {
    use crate::start_pins::StartItem;
    let layout = start_layout(w);
    let pins = PIN_LAYOUT.lock().unwrap().clone();
    let from = match d.src {
        SecSrc::Tile(slot) => layout.nodes.iter().find_map(|n| match *n {
            StartNode::SectionTile { slot: s, src, .. } if s == slot => Some(src),
            _ => None,
        }),
        SecSrc::Group(_) => None,
    };
    if matches!(d.src, SecSrc::Tile(_)) && from.is_none() {
        return None;
    }
    let group_len = |i: usize| match pins.items.get(i) {
        Some(StartItem::Group { apps, .. }) => apps.len(),
        _ => 0,
    };
    let pt = to_layout(x, y);
    if pt.1 < SCROLL_Y.get() || pt.1 >= SCROLL_Y.get() + start_vp_h() {
        return None; // outside the scrolled list (the search field, the footer)
    }
    section_drop(&layout.nodes, d.src, from, pins.items.len(), group_len, pt)
}

/// Ends a sections drag: a click launches the tile; a drop moves the app or the group and saves the pins.
pub(super) unsafe fn finish_sec_drag(w: i32, d: SecDrag, x: i32, y: i32) -> bool {
    use crate::start_pins::AppRef;
    if !d.active {
        match d.src {
            SecSrc::Tile(slot) => {
                if let Some(path) = pin_slots().get(slot).cloned() {
                    launch_path(&path);
                    return true; // close Start
                }
            }
            SecSrc::Group(item) => {
                let name = PIN_LAYOUT.lock().unwrap().items.get(item).and_then(|it| match it {
                    crate::start_pins::StartItem::Group { name, .. } => Some(name.clone()),
                    _ => None,
                });
                if let Some(name) = name {
                    toggle_fold(&name);
                }
            }
        }
        return false;
    }
    let Some((drop, _)) = sec_target(w, d, x, y) else { return false };
    let from: Option<AppRef> = match d.src {
        SecSrc::Tile(slot) => start_layout(w).nodes.iter().find_map(|n| match *n {
            StartNode::SectionTile { slot: s, src, .. } if s == slot => Some(src),
            _ => None,
        }),
        SecSrc::Group(_) => None,
    };
    let mut layout = PIN_LAYOUT.lock().unwrap();
    let changed = match (drop, d.src, from) {
        (SecDrop::App(dest), SecSrc::Tile(_), Some(from)) => layout.move_app(from, dest, default_group_name()),
        (SecDrop::Group(to), SecSrc::Group(gi), _) => layout.reorder_top(gi, to),
        _ => false,
    };
    if changed {
        save_pins(&layout);
    }
    false
}

/// The Pinned section in the sections style, from logical `y`: loose apps across the whole width, then the groups as
/// masonry columns `per_group` Medium tiles wide (as many columns as `cols` tiles hold), each under its heading. Tiles
/// are packed by their size, in units of half a Medium tile; a group's card (`pad` > 0) holds its heading and tiles; a
/// folding group shows that much of its tiles. Returns the nodes and the `y` under them; slots are numbered as in
/// `slots_of` (loose first, then groups in order). A folded group has no tile nodes.
pub(super) fn section_nodes(layout: &crate::start_pins::PinLayout, w: i32, o: &SecOpts, mut y: i32) -> (Vec<StartNode>, i32) {
    use crate::start_pins::{AppRef, StartItem};
    let cols = o.cols.max(1);
    let per_group = o.per_group.clamp(1, cols);
    let tw = (w - 24) / cols as i32;
    let uh = o.tile_h / 2;
    let mut nodes = Vec::new();
    let mut slot = 0;
    let place = |nodes: &mut Vec<StartNode>, slot: &mut usize, refs: &[(AppRef, &str)], width: usize, uw: i32, left: i32, top: i32| {
        let sizes: Vec<TileSize> = refs.iter().map(|r| (o.size_of)(r.1)).collect();
        let (spots, _) = pack(&sizes, width);
        for ((src, _), (ux, uy, size)) in refs.iter().zip(spots) {
            let (sw, sh) = size.units();
            let (l, t) = (left + ux as i32 * uw, top + uy as i32 * uh);
            nodes.push(StartNode::SectionTile { slot: *slot, src: *src, size, left: l, top: t, right: l + sw as i32 * uw, bottom: t + sh as i32 * uh });
            *slot += 1;
        }
    };
    // loose pins: the whole width
    let loose: Vec<(AppRef, &str)> = layout
        .items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| if let StartItem::App(p) = it { Some((AppRef::Loose(i), p.as_str())) } else { None })
        .collect();
    let loose_rows = pack(&loose.iter().map(|r| (o.size_of)(r.1)).collect::<Vec<_>>(), cols * 2).1;
    place(&mut nodes, &mut slot, &loose, cols * 2, tw / 2, o.x0, y);
    y += loose_rows as i32 * uh;
    if !loose.is_empty() {
        y += o.gap;
    }
    // groups: masonry columns
    let groups: Vec<(usize, &String, Vec<(AppRef, &str)>)> = layout
        .items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| match it {
            StartItem::Group { name, apps } => Some((i, name, apps.iter().enumerate().map(|(m, p)| (AppRef::Member(i, m), p.as_str())).collect())),
            _ => None,
        })
        .collect();
    let gcols = (cols / per_group).max(1);
    let col_w = per_group as i32 * tw;
    // with cards, a gutter between the columns and the tiles inside the padding
    let gutter = if o.pad > 0 { o.gap.max(6) } else { 0 };
    let inner = col_w - gutter - 2 * o.pad;
    let uw = inner / (per_group as i32 * 2);
    let body = |refs: &[(AppRef, &str)]| pack(&refs.iter().map(|r| (o.size_of)(r.1)).collect::<Vec<_>>(), per_group * 2).1 as i32 * uh;
    let shown = |name: &str, refs: &[(AppRef, &str)]| (body(refs) as f32 * (o.open_of)(name).clamp(0.0, 1.0)).round() as i32;
    // with the heading above its card (and cards on), the card holds only the tiles: a folded group has none
    let above = o.head_above && o.pad > 0;
    let height = |name: &str, refs: &[(AppRef, &str)]| {
        let tiles = shown(name, refs);
        if above {
            o.head_h + if tiles > 0 { HEAD_GAP + 2 * o.pad + tiles } else { 0 }
        } else {
            2 * o.pad + o.head_h + tiles
        }
    };
    let heights: Vec<i32> = groups.iter().map(|g| height(g.1, &g.2)).collect();
    let places = masonry(&heights, gcols, o.gap);
    let mut bottom = y;
    for (((item, name, refs), (c, top)), h) in groups.iter().zip(places).zip(heights) {
        let (left, top) = (o.x0 + c as i32 * col_w, y + top);
        let open = (o.open_of)(name);
        let right = left + col_w - gutter;
        let (head, card, tiles_top) = if above {
            let head = (left + 2, top, right - 2, top + o.head_h);
            (head, (left, head.3 + HEAD_GAP, right), head.3 + HEAD_GAP + o.pad)
        } else {
            let head = (left + o.pad, top + o.pad, right - o.pad, top + o.pad + o.head_h);
            (head, (left, top, right), head.3)
        };
        nodes.push(StartNode::GroupHeader { item: *item, label: (*name).clone(), left: head.0, top: head.1, right: head.2, bottom: head.3, end: top + h, folded: open < 1.0, card });
        if open > 0.0 {
            place(&mut nodes, &mut slot, refs, per_group * 2, uw, left + o.pad, tiles_top);
        } else {
            slot += refs.len(); // a folded group's slots stay numbered, so the rest keep theirs
        }
        bottom = bottom.max(top + h);
    }
    (nodes, bottom)
}

pub(super) fn start_vp_bottom() -> i32 {
    start_h() - START_FOOT
}

pub(super) fn start_vp_h() -> i32 {
    (start_vp_bottom() - list_y()).max(1)
}

pub(super) fn max_scroll_y(content_h: i32) -> i32 {
    (content_h - start_vp_h()).max(0)
}

/// True when the All section renders as a 6-column tile grid (search results always stay a list).
pub(super) fn all_grid() -> bool {
    crate::opt(crate::Opt::StartGrid) != 0 && QUERY.with_borrow(|q| q.is_empty()) && !column_mode() // the column is a list
}

pub(super) fn letter_bucket(name: &str) -> String {
    match name.trim_start().chars().next() {
        Some(c) if c.is_alphabetic() => c.to_uppercase().to_string(),
        _ => "#".to_string(),
    }
}

/// Unified vertical layout for Start's single scrollable page in logical px relative to `list_y()`.
pub(super) fn start_layout(w: i32) -> StartLayout {
    let query_empty = QUERY.with_borrow(|q| q.is_empty());
    let grid_all = all_grid();
    let cols = grid_cols();
    let paged = page_mode();
    let on_all = paged && ALL_PAGE.get();
    let sections = sections_mode();
    let pins = PIN_LAYOUT.lock().unwrap().clone();
    let pins_shown = query_empty && !on_all;
    // with the A-Z column the pins take the width right of it, and the list has its own height
    let column = column_mode();
    let (x0, pw) = if column { (COL_W, w - COL_W) } else { (0, w) };
    let mut list_bottom = 0;
    let pin_count = if !pins_shown { 0 } else if sections { slots_of(&pins).len() } else { pins.items.len() };
    // with the A-Z list on its own page, the Pinned page has no list and the A-Z page no pins
    let f = if paged && !on_all { Vec::new() } else { filtered() };
    let app_count = f.len();
    let mut nodes = Vec::with_capacity(pin_count + app_count + 32);
    let mut y = 0;

    if pins_shown && (pin_count > 0 || paged) {
        nodes.push(StartNode::SectionHeader {
            text: t!("Закреплённые", "Pinned", ja: "ピン留め済み", pt: "Fixados", zh: "已固定", es: "Anclados", de: "Angeheftet", fr: "Épinglés", tr: "Sabitlenenler", tw: "已釘選"),
            left: x0 + 24,
            right: w - 24,
            top: y,
            bottom: y + START_HEADER_H,
        });
        if paged {
            nodes.push(StartNode::PageSwitch { to_all: true, top: y, bottom: y + START_HEADER_H });
        }
        y += START_HEADER_H;
        if sections {
            let (more, bottom) = section_nodes(&pins, pw, &SecOpts { cols, x0: x0 + 12, ..sec_opts_now() }, y);
            nodes.extend(more);
            y = bottom;
        } else {
            let cw = (w - 24) / cols as i32;
            for idx in 0..pin_count {
                let (c, row) = ((idx % cols) as i32, (idx / cols) as i32);
                nodes.push(StartNode::PinTile {
                    idx,
                    left: 12 + c * cw,
                    top: y + row * pin_h(),
                    right: 12 + (c + 1) * cw,
                    bottom: y + (row + 1) * pin_h(),
                });
            }
            y += pin_count.div_ceil(cols) as i32 * pin_h();
        }
        y += SECTION_GAP;
    }

    if query_empty && (!paged || on_all) && !column {
        nodes.push(StartNode::SectionHeader {
            text: t!("Все", "All", ja: "すべて", pt: "Todos", zh: "全部", es: "Todo", de: "Alle", fr: "Tout", tr: "Tümü", tw: "全部"),
            left: 24,
            right: w - 24,
            top: y,
            bottom: y + START_HEADER_H,
        });
        if on_all {
            nodes.push(StartNode::PageSwitch { to_all: false, top: y, bottom: y + START_HEADER_H });
        }
        y += START_HEADER_H;
    }

    if grid_all {
        let cw = (w - 24) / grid_cols() as i32;
        for idx in 0..app_count {
            let (c, row) = ((idx % grid_cols()) as i32, (idx / grid_cols()) as i32);
            nodes.push(StartNode::AppRow {
                idx,
                left: 12 + c * cw,
                top: y + row * GRID_H,
                right: 12 + (c + 1) * cw,
                bottom: y + (row + 1) * GRID_H,
                tile: true,
                big: false,
            });
        }
        y += app_count.div_ceil(grid_cols()) as i32 * GRID_H;
    } else if query_empty {
        let apps = APPS.lock().unwrap();
        let open_folder = OPEN_GROUP.lock().unwrap().clone();
        let mut last_bucket: Option<String> = None;
        // the A-Z list: under the pins, or in its own column (its own height, from 0)
        let (lx, rx) = if column { (12, COL_W - 8) } else { (12, w - 12) };
        let mut ly = if column { 0 } else { y };
        let recent_n = RECENT_N.get().min(f.len());
        if recent_n > 0 {
            nodes.push(StartNode::SectionHeader { text: t!("Недавно установленные", "Recently installed", ja: "最近インストールしたもの", pt: "Instalados recentemente", zh: "最近安装", es: "Instalados recientemente", de: "Zuletzt installiert", fr: "Récemment installées"), left: lx + 12, right: rx, top: ly, bottom: ly + START_HEADER_H });
            ly += START_HEADER_H;
        }
        for (idx, &ai) in f.iter().enumerate() {
            if let Some(app) = apps.get(ai).filter(|_| idx >= recent_n) {
                let is_folder_child = !app.is_group && !open_folder.is_empty() && group_of(&app.path_str) == Some(open_folder.as_str());
                if !is_folder_child {
                    let bucket = letter_bucket(&app.name);
                    if last_bucket.as_deref() != Some(bucket.as_str()) {
                        nodes.push(StartNode::LetterHeader { label: bucket.clone(), left: lx + 12, right: rx, top: ly, bottom: ly + LETTER_H });
                        ly += LETTER_H;
                        last_bucket = Some(bucket);
                    }
                }
            }
            nodes.push(StartNode::AppRow { idx, left: lx, top: ly, right: rx, bottom: ly + list_h(), tile: false, big: false });
            ly += list_h();
        }
        if column {
            list_bottom = ly;
        } else {
            y = ly;
        }
    } else {
        // a search: the best match, the apps, then files, folders and text hits (files.rs), each with "More"
        let sh = files::shown();
        let file_n = files::file_rows(&sh).len();
        let shown_apps = app_count.min(if files::expanded(0) { files::SHOW_MORE } else { files::SHOW_APPS });
        let (l, r) = (12, w - 12);
        let head = |nodes: &mut Vec<StartNode>, y: &mut i32, text: &'static str| {
            nodes.push(StartNode::SectionHeader { text, left: 24, right: w - 24, top: *y, bottom: *y + START_HEADER_H });
            *y += START_HEADER_H;
        };
        let best = t!("Лучшее совпадение", "Best match", ja: "最も一致する検索結果", pt: "Melhor correspondência", zh: "最佳匹配", es: "Mejor coincidencia", de: "Höchste Übereinstimmung", fr: "Meilleur résultat");
        let mut fi = 0;
        if shown_apps > 0 {
            head(&mut nodes, &mut y, best);
            nodes.push(StartNode::AppRow { idx: 0, left: l, top: y, right: r, bottom: y + best_h(), tile: false, big: true });
            y += best_h() + 6;
            if shown_apps > 1 {
                head(&mut nodes, &mut y, t!("Приложения", "Apps", ja: "アプリ", pt: "Aplicativos", zh: "应用", es: "Aplicaciones", de: "Apps", fr: "Applications"));
                for idx in 1..shown_apps {
                    nodes.push(StartNode::AppRow { idx, left: l, top: y, right: r, bottom: y + list_h(), tile: false, big: false });
                    y += list_h();
                }
            }
            if app_count > shown_apps {
                nodes.push(StartNode::MoreRow { section: 0, more: app_count - shown_apps, left: l, top: y, right: r, bottom: y + LETTER_H + 8 });
                y += LETTER_H + 8;
            }
            y += 8;
        }
        let sections: [(&'static str, &[files::FileHit], u8); 3] = [
            (t!("Файлы", "Files", ja: "ファイル", pt: "Arquivos", zh: "文件", es: "Archivos", de: "Dateien", fr: "Fichiers"), &sh.files, 1),
            (t!("Папки", "Folders", ja: "フォルダー", pt: "Pastas", zh: "文件夹", es: "Carpetas", de: "Ordner", fr: "Dossiers"), &sh.folders, 2),
            (t!("Внутри файлов", "Inside files", ja: "ファイルの中", pt: "Dentro dos arquivos", zh: "文件内容", es: "Dentro de archivos", de: "In Dateien", fr: "Dans les fichiers"), &sh.inside, 3),
        ];
        for (title, rows, section) in sections {
            if rows.is_empty() {
                continue;
            }
            let mut first = 0;
            if fi == 0 && shown_apps == 0 {
                // no app: the best file is the best match
                head(&mut nodes, &mut y, best);
                nodes.push(StartNode::FileRow { fi, left: l, top: y, right: r, bottom: y + best_h(), big: true });
                y += best_h() + 6;
                fi += 1;
                first = 1;
            }
            if rows.len() > first {
                head(&mut nodes, &mut y, title);
                for _ in first..rows.len() {
                    nodes.push(StartNode::FileRow { fi, left: l, top: y, right: r, bottom: y + file_h(), big: false });
                    y += file_h();
                    fi += 1;
                }
            }
            let more = sh.more[section as usize - 1];
            if more > 0 {
                nodes.push(StartNode::MoreRow { section, more, left: l, top: y, right: r, bottom: y + LETTER_H + 8 });
                y += LETTER_H + 8;
            }
            y += 8;
        }
        let q = files::parse_typed(&QUERY.with_borrow(|q| q.clone()));
        let note = if crate::opt(crate::Opt::StartNoFiles) != 0 {
            None
        } else if sh.asked && !sh.service && q.wants_names() {
            Some(t!("Поиск файлов выключен: служба индекса (rs-search) не запущена", "File search is off: the index service (rs-search) is not running", ja: "ファイル検索はオフです: インデックス サービス (rs-search) が動いていません").to_string())
        } else if !q.content.is_empty() {
            sh.inside_err.clone()
        } else {
            None
        };
        if let Some(text) = note {
            nodes.push(StartNode::Note { text, left: 24, top: y, right: w - 24, bottom: y + LETTER_H + 8 });
            y += LETTER_H + 8;
        }
        debug_assert_eq!(fi, file_n);
        let _ = file_n;
        return StartLayout { nodes, content_h: y, pin_count, app_count: shown_apps, file_count: fi, all_grid: grid_all, split: None, list_h: list_bottom }; // results span Start, one scroll
    }

    StartLayout { nodes, content_h: y, pin_count, app_count, file_count: 0, all_grid: grid_all, split: column.then_some(COL_W), list_h: list_bottom }
}

/// Physical client RECT for a layout node at the given logical pixel scroll offset.
pub(super) fn start_node_rect(left: i32, top: i32, right: i32, bottom: i32, scroll_y: i32) -> RECT {
    let dy = list_y() - scroll_y;
    r(left, top + dy, right, bottom + dy)
}

pub(super) fn pin_tile_rect(w: i32, idx: usize) -> Option<RECT> {
    let sy = SCROLL_Y.get();
    start_layout(w).nodes.into_iter().find_map(|n| match n {
        StartNode::PinTile { idx: i, left, top, right, bottom } if i == idx => Some(start_node_rect(left, top, right, bottom, sy)),
        _ => None,
    })
}

pub(super) fn clamp_start_scroll(w: i32) {
    let layout = start_layout(w);
    let max_y = max_scroll_y(layout.content_h);
    SCROLL_Y.set(SCROLL_Y.get().clamp(0, max_y));
    let total = layout.pin_count + layout.app_count;
    SEL.set(SEL.get().min(total.saturating_sub(1)));
}

/// Moves Start's keyboard selection across Pinned and All (skipping headers) and scrolls it into view.
pub(super) fn move_start_sel(w: i32, wp: usize) -> bool {
    let layout = start_layout(w);
    let total = layout.pin_count + layout.app_count + layout.file_count;
    if total == 0 {
        return false;
    }
    let cur = SEL.get().min(total - 1);
    let in_pin = cur < layout.pin_count;
    let is_lr = wp == VK_LEFT as usize || wp == VK_RIGHT as usize;
    if is_lr && !in_pin && !layout.all_grid {
        return false;
    }
    let cols = grid_cols();
    let next = if in_pin && sections_mode() {
        section_step(&layout.nodes, cur, wp as u16).unwrap_or(match wp as u16 {
            VK_DOWN if layout.app_count > 0 => layout.pin_count,
            VK_RIGHT => (cur + 1).min(total - 1),
            _ => cur,
        })
    } else if in_pin {
        match wp as u16 {
            VK_LEFT => cur.saturating_sub(1),
            VK_RIGHT => (cur + 1).min(total - 1),
            VK_UP => cur.saturating_sub(cols),
            VK_DOWN => {
                if cur + cols < layout.pin_count {
                    cur + cols
                } else if cur / cols < (layout.pin_count - 1) / cols {
                    layout.pin_count - 1
                } else if layout.app_count > 0 {
                    if layout.all_grid {
                        layout.pin_count + (cur % cols).min(layout.app_count - 1)
                    } else {
                        layout.pin_count
                    }
                } else {
                    cur
                }
            }
            _ => cur,
        }
    } else {
        let ai = cur - layout.pin_count;
        if layout.all_grid {
            match wp as u16 {
                VK_LEFT => cur.saturating_sub(1),
                VK_RIGHT => (cur + 1).min(total - 1),
                VK_DOWN => (cur + cols).min(total - 1),
                VK_UP => {
                    if ai >= cols {
                        cur - cols
                    } else if layout.pin_count > 0 {
                        let last_row_start = ((layout.pin_count - 1) / cols) * cols;
                        (last_row_start + ai).min(layout.pin_count - 1)
                    } else {
                        0
                    }
                }
                _ => cur,
            }
        } else {
            match wp as u16 {
                VK_DOWN => (cur + 1).min(total - 1),
                VK_UP => cur.saturating_sub(1),
                _ => cur,
            }
        }
    };
    SEL.set(next);
    let bounds = layout.nodes.iter().find_map(|n| match *n {
        StartNode::PinTile { idx, top, bottom, .. } if next < layout.pin_count && idx == next => Some((top, bottom)),
        StartNode::SectionTile { slot, top, bottom, .. } if next < layout.pin_count && slot == next => Some((top, bottom)),
        StartNode::AppRow { idx, top, bottom, .. } if next >= layout.pin_count && idx == next - layout.pin_count => Some((top, bottom)),
        StartNode::FileRow { fi, top, bottom, .. } if next >= layout.pin_count + layout.app_count && fi == next - layout.pin_count - layout.app_count => Some((top, bottom)),
        _ => None,
    });
    if let Some((top, bottom)) = bounds {
        let vp_h = start_vp_h();
        if layout.split.is_some() && next >= layout.pin_count {
            // in the A-Z column: its own scroll
            let mut sy = SCROLL_LIST.get();
            if top < sy {
                sy = top;
            } else if bottom > sy + vp_h {
                sy = bottom - vp_h;
            }
            SCROLL_LIST.set(sy.clamp(0, max_scroll_y(layout.list_h)));
            return true;
        }
        let mut sy = SCROLL_Y.get();
        if next == 0 {
            sy = 0;
        } else if top < sy {
            sy = top;
        } else if bottom > sy + vp_h {
            sy = bottom - vp_h;
        }
        SCROLL_Y.set(sy.clamp(0, max_scroll_y(layout.content_h)));
    }
    true
}

/// The row the keyboard is on in a search, as a node index into `layout.nodes` (an app or a file row).
fn sel_node(layout: &StartLayout) -> Option<usize> {
    let sel = SEL.get();
    layout.nodes.iter().position(|n| match *n {
        StartNode::AppRow { idx, .. } => sel >= layout.pin_count && idx == sel - layout.pin_count,
        StartNode::FileRow { fi, .. } => sel >= layout.pin_count + layout.app_count && fi == sel - layout.pin_count - layout.app_count,
        _ => false,
    })
}

/// Tab in a search: the first row of the next section (round to the first).
pub(super) fn next_section(w: i32) {
    let layout = start_layout(w);
    let rows: Vec<(usize, usize, i32, i32)> = layout
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| match *n {
            StartNode::AppRow { idx, top, bottom, .. } => Some((i, layout.pin_count + idx, top, bottom)),
            StartNode::FileRow { fi, top, bottom, .. } => Some((i, layout.pin_count + layout.app_count + fi, top, bottom)),
            _ => None,
        })
        .collect();
    let Some(&first) = rows.first() else { return };
    let at = sel_node(&layout).unwrap_or(0);
    // the next section heading after the selected row, then its first row
    let next = layout.nodes.iter().enumerate().skip(at + 1).find(|(_, n)| matches!(n, StartNode::SectionHeader { .. })).and_then(|(h, _)| rows.iter().find(|r| r.0 > h).copied()).unwrap_or(first);
    SEL.set(next.1);
    let vp_h = start_vp_h();
    let mut sy = SCROLL_Y.get();
    if next.2 < sy {
        sy = next.2 - START_HEADER_H;
    } else if next.3 > sy + vp_h {
        sy = next.3 - vp_h;
    }
    SCROLL_Y.set(sy.clamp(0, max_scroll_y(layout.content_h)));
}

/// Ctrl+Enter in a search: the selected file's or app's folder, with it picked. false: nothing selected there.
pub(super) unsafe fn reveal_start_sel(w: i32) -> bool {
    let layout = start_layout(w);
    let sel = SEL.get();
    if sel >= layout.pin_count + layout.app_count {
        let sh = files::shown();
        let Some(h) = files::file_rows(&sh).get(sel - layout.pin_count - layout.app_count).map(|h| h.path.clone()) else { return false };
        files::reveal_file(&h);
        return true;
    }
    let Some(path) = filtered().get(sel.saturating_sub(layout.pin_count)).and_then(|&ai| APPS.lock().unwrap().get(ai).map(|a| a.path_str.clone())) else { return false };
    if path.starts_with("shell:") || path.starts_with(GROUP) {
        return false;
    }
    winrust_common::reveal(&path);
    true
}

/// Activates the currently selected Start item on Enter (Pinned app/group or All app/folder).
pub(super) unsafe fn activate_start_sel(w: i32) -> bool {
    let layout = start_layout(w);
    let pin_count = layout.pin_count;
    let sel = SEL.get();
    if sel >= pin_count + layout.app_count && layout.file_count > 0 {
        let sh = files::shown();
        return match files::file_rows(&sh).get(sel - pin_count - layout.app_count) {
            Some(h) => {
                files::open_file(&h.path);
                true
            }
            None => false,
        };
    }
    if sel < pin_count && sections_mode() {
        match pin_slots().get(sel).cloned() {
            Some(path) => {
                launch_path(&path);
                true
            }
            None => false,
        }
    } else if sel < pin_count {
        activate_pin_item(w, sel)
    } else {
        launch(sel - pin_count)
    }
}

#[cfg(test)]
pub(super) fn rows_in(h: i32, top: i32) -> usize {
    ((h - top - START_FOOT) / 40).clamp(0, ROWS as i32) as usize
}

// Search results include folders and documents. The last four bytes may start inside a UTF-8 character.
pub(super) fn has_exe_suffix(path: &str) -> bool {
    path.as_bytes().last_chunk::<4>().is_some_and(|tail| tail.eq_ignore_ascii_case(b".exe"))
}

/// Background: collects the Start menu shortcuts and precomputes search keys.
pub fn load_apps() {
    if APPS_LOADING.swap(true, Acquire) {
        return;
    }
    fn walk(dir: &std::path::Path, depth: u8, out: &mut Vec<AppEntry>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && depth < 4 {
                walk(&p, depth + 1, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                let name = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
                let mut entry = AppEntry::new(name, wide(&p.to_string_lossy()));
                // a shortcut is made when its app is installed
                entry.installed = e.metadata().ok().and_then(|m| m.created().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                if !entry.lower.contains("uninstall") {
                    out.push(entry);
                }
            }
        }
    }
    let mut v = Vec::new();
    for (var, sub) in [("ProgramData", r"Microsoft\Windows\Start Menu\Programs"), ("APPDATA", r"Microsoft\Windows\Start Menu\Programs")] {
        if let Some(b) = std::env::var_os(var) {
            walk(&PathBuf::from(b).join(sub), 0, &mut v);
        }
    }
    // Store apps (Settings, Calculator, Terminal, Photos...) have no .lnk: the shell's Apps folder lists them
    let have: HashSet<String> = v.iter().map(|a| a.lower.clone()).collect();
    let store_times = store_install_times();
    // a benchmark for screenshots (TOPBAR_BENCH_DEMO) lists only the demo's shortcuts, none of this PC's apps
    let shell_apps = if std::env::var_os("TOPBAR_BENCH_DEMO").is_some() { Vec::new() } else { apps_folder() };
    for (name, id) in shell_apps {
        let ok = id.contains('!') || has_exe_suffix(&id) || id.starts_with("Microsoft.Windows."); // apps, not docs / web links
        if ok {
            let mut entry = AppEntry::new(name, wide(&format!(r"shell:AppsFolder\{id}")));
            entry.installed = id.split('!').next().and_then(|fam| store_times.get(&fam.to_lowercase())).copied().unwrap_or(0);
            if !have.contains(&entry.lower) && !entry.lower.contains("uninstall") {
                v.push(entry);
            }
        }
    }
    // the classic panels Windows' own search finds and neither list above has (#307)
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    for (name, file) in [
        (t!("Программы и компоненты", "Programs and Features", ja: "プログラムと機能", pt: "Programas e Recursos", zh: "程序和功能", es: "Programas y características", de: "Programme und Features", fr: "Programmes et fonctionnalités", tr: "Programlar ve Özellikler", tw: "程式和功能"), "appwiz.cpl"),
        (t!("Диспетчер устройств", "Device Manager", ja: "デバイス マネージャー", pt: "Gerenciador de Dispositivos", zh: "设备管理器", es: "Administrador de dispositivos", de: "Geräte-Manager", fr: "Gestionnaire de périphériques", tr: "Aygıt Yöneticisi", tw: "裝置管理員"), "devmgmt.msc"),
        (t!("Управление дисками", "Disk Management", ja: "ディスクの管理", pt: "Gerenciamento de Disco", zh: "磁盘管理", es: "Administración de discos", de: "Datenträgerverwaltung", fr: "Gestion des disques", tr: "Disk Yönetimi", tw: "磁碟管理"), "diskmgmt.msc"),
        (t!("Сетевые подключения", "Network Connections", ja: "ネットワーク接続", pt: "Conexões de Rede", zh: "网络连接", es: "Conexiones de red", de: "Netzwerkverbindungen", fr: "Connexions réseau", tr: "Ağ Bağlantıları", tw: "網路連線"), "ncpa.cpl"),
        (t!("Свойства системы", "System Properties", ja: "システムのプロパティ", pt: "Propriedades do Sistema", zh: "系统属性", es: "Propiedades del sistema", de: "Systemeigenschaften", fr: "Propriétés système", tr: "Sistem Özellikleri", tw: "系統內容"), "sysdm.cpl"),
    ] {
        v.push(AppEntry::new(name.to_string(), wide(&format!(r"{sys}\System32\{file}"))));
    }
    // with wintools installed, list its programs instead of the ones it replaces
    if std::env::var_os("ProgramFiles").is_some_and(|p| PathBuf::from(p).join(r"wintools\wintools.exe").is_file()) {
        v.retain(|a| !replaced_by_wintools(&a.path_str));
    }
    v.sort_unstable_by(|a, b| a.lower.cmp(&b.lower));
    v.dedup_by(|a, b| a.lower == b.lower);
    // a row for every Start menu folder with several apps in it (#273): "group:<folder>" opens and closes it
    let mut count = std::collections::BTreeMap::<String, u32>::new();
    v.iter().filter_map(|a| group_of(&a.path_str).map(str::to_string)).for_each(|g| *count.entry(g).or_default() += 1);
    v.extend(count.into_iter().filter(|c| c.1 > 1).map(|(g, _)| { let id = wide(&format!("{GROUP}{g}")); AppEntry::new(g, id) }));
    v.sort_unstable_by(|a, b| a.lower.cmp(&b.lower));
    // Pre-warm every app icon so opening Start and scrolling down shows icons at once: warming only the first
    // screenful left the rows below it iconless until the worker caught up (a screenshot taken right after
    // scrolling caught blank rows).
    let px = start_icon_px().max(16);
    let warm: Vec<Vec<u16>> = v.iter().filter(|a| !a.is_group).map(|a| a.path.clone()).collect();
    *APPS.lock().unwrap() = v;
    APPS_GEN.fetch_add(1, Release);
    LAST_APPS_LOAD.store(unsafe { now_ms() }, Relaxed);
    APPS_LOADING.store(false, Release);
    for path in warm {
        enqueue_icon(path, px);
    }
    let hw = START_HW.load(Relaxed);
    if hw != 0 {
        unsafe { PostMessageW(hw as HWND, WM_APP_APPS, 0, 0) };
    }
}

/// A Start entry of a Microsoft program that wintools stands in for.
pub(super) fn replaced_by_wintools(path: &str) -> bool {
    let p = path.to_lowercase();
    ["microsoft.windowscalculator_", "microsoft.windowsnotepad_", "microsoft.zunemusic_", r"\devmgmt.msc", r"\diskmgmt.msc", r"\notepad.lnk", r"\calculator.lnk", r"\registry editor.lnk", r"\event viewer.lnk", r"\windows media player legacy.lnk"]
        .iter()
        .any(|x| p.contains(x))
}

/// The Start menu folder a shortcut sits in (the first one below "Programs").
pub(super) fn group_of(path: &str) -> Option<&str> {
    path.split_once(r"\Start Menu\Programs\")?.1.split_once('\\').map(|p| p.0)
}

/// The list with nothing typed: `first` (the pinned apps), then loose apps and folders A to Z; the open folder's apps under it.
pub(super) fn grouped(paths: &[String], first: Vec<usize>, open: &str) -> Vec<usize> {
    let has_row = |g: &str| paths.iter().any(|p| p.strip_prefix(GROUP) == Some(g));
    let mut v = first;
    let pinned = v.len();
    for i in 0..paths.len() {
        if v[..pinned].contains(&i) || group_of(&paths[i]).is_some_and(has_row) {
            continue;
        }
        v.push(i);
        if let Some(g) = paths[i].strip_prefix(GROUP).filter(|g| *g == open) {
            let own: Vec<usize> = (0..paths.len()).filter(|&k| group_of(&paths[k]) == Some(g) && !v[..pinned].contains(&k)).collect();
            v.extend(own);
        }
    }
    v
}

/// (display name, app id) of everything in the shell's Apps folder (what the Windows Start menu lists).
pub fn apps_folder() -> Vec<(String, String)> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING},
    };
    let mut out = vec![];
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); // this runs on its own thread
        let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else { return out };
        let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
        loop {
            let mut items = [None];
            let mut got = 0u32;
            if en.Next(&mut items, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(it) = items[0].take() else { break };
            let name = |k: SIGDN| {
                it.GetDisplayName(k).ok().map(|p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const _));
                    s
                })
            };
            if let (Some(n), Some(id)) = (name(SIGDN_NORMALDISPLAY), name(SIGDN_PARENTRELATIVEPARSING)) {
                out.push((n, id));
            }
        }
    }
    out
}

/// Zero-allocation scorer on precomputed lowercase name and word initials.
pub(super) fn score_pre(lower: &str, initials: &str, q: &str, q_chars: usize) -> Option<u8> {
    if q.is_empty() {
        return None;
    }
    if lower.starts_with(q) {
        Some(0)
    } else if lower.split(|c: char| !c.is_alphanumeric()).any(|w| !w.is_empty() && w.starts_with(q)) {
        Some(1)
    } else if q_chars >= 2 && initials.starts_with(q) {
        Some(2)
    } else if lower.contains(q) {
        Some(3)
    } else {
        None
    }
}

/// How well an app name matches the query (both lower-case): 0 the name starts with it, 1 a word does, 2 the word
/// initials do ("vsc" = Visual Studio Code), 3 it is somewhere inside; None = no match.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn score(name: &str, q: &str) -> Option<u8> {
    let initials: String = name.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next()).collect();
    score_pre(name, &initials, q, q.chars().count())
}

pub(super) fn pin_file() -> PathBuf {
    appdata_file("topbar-start.txt")
}

pub(super) fn default_group_name() -> &'static str {
    t!("Новая группа", "New group", ja: "新しいグループ", pt: "Novo grupo", zh: "新建分组", es: "Nuevo grupo", de: "Neue Gruppe", fr: "Nouveau groupe", tr: "Yeni grup", tw: "新群組")
}

pub(super) fn pinned_load() {
    let next = std::fs::read_to_string(pin_file())
        .map(|s| crate::start_pins::PinLayout::parse_with_default(&s, default_group_name()))
        .unwrap_or_default();
    let mut g = PIN_LAYOUT.lock().unwrap();
    if *g != next {
        *g = next;
        PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
    }
}

pub(super) fn save_pins(layout: &crate::start_pins::PinLayout) {
    PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
    let _ = std::fs::write(pin_file(), layout.serialize());
}

pub(super) fn sync_start_after_pin_change(empty_now: bool) {
    if empty_now {
        OPEN_PIN_GROUP.set(None);
        GROUP_RENAME.set(None);
        PIN_DRAG.set(None);
    } else if let Some(og) = OPEN_PIN_GROUP.get() {
        let still_group = matches!(PIN_LAYOUT.lock().unwrap().items.get(og.idx), Some(crate::start_pins::StartItem::Group { .. }));
        if !still_group {
            OPEN_PIN_GROUP.set(None);
            GROUP_RENAME.set(None);
        }
    }
    clamp_start_scroll(size(Kind::Start).0);
}

pub fn start_pinned(path: &str) -> bool {
    PIN_LAYOUT.lock().unwrap().contains(path)
}

/// Files dropped on the open Start panel are added to it; the panel stays open and the new row pulses.
pub(super) unsafe fn on_files(hw: HWND, hd: HDROP) {
    let n = DragQueryFileW(hd, u32::MAX, null_mut(), 0);
    let mut added = vec![];
    for i in 0..n {
        let len = DragQueryFileW(hd, i, null_mut(), 0) as usize;
        let mut b = vec![0u16; len + 1];
        DragQueryFileW(hd, i, b.as_mut_ptr(), b.len() as u32);
        let path = String::from_utf16_lossy(&b[..len]);
        if start_pin(&path) {
            added.push(std::path::Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().to_string());
        }
    }
    DragFinish(hd);
    note(&match added.len() {
        0 => t!("Уже в Пуске", "Already in Start", ja: "すでにスタートにあります", pt: "Já está no Iniciar", zh: "已在开始菜单中", es: "Ya está en Inicio", de: "Bereits im Start", fr: "Déjà dans Démarrer", tr: "Zaten Başlat'ta", tw: "已在開始功能表中").to_string(),
        1 => format!("Added to Start: {}", added[0]),
        n => format!("Added {n} items to Start"),
    });
    KillTimer(hw, 6);
    InvalidateRect(hw, null(), 0);
    force_fg(hw); // active again, so a later click elsewhere closes it as usual
}

/// Adds the app to the Start panel unless it is already there (a drop on the Start button). true = it was added.
pub fn start_pin(path: &str) -> bool {
    let added = {
        let mut layout = PIN_LAYOUT.lock().unwrap();
        let added = layout.pin(path);
        if added {
            save_pins(&layout);
        }
        added
    };
    if added {
        JUST.set((path.to_string(), unsafe { now_ms() }));
    }
    added
}

/// Adds the app to the Start panel, or removes it when it is already there.
pub fn start_toggle(path: &str) {
    let empty_now = {
        let mut layout = PIN_LAYOUT.lock().unwrap();
        layout.toggle(path);
        save_pins(&layout);
        layout.is_empty()
    };
    sync_start_after_pin_change(empty_now);
}

pub(super) fn filtered() -> Vec<usize> {
    // the recently installed come first in the A-Z list: the day and the switch are part of what it depends on
    let recent_on = crate::opt(crate::Opt::StartNoRecent) == 0 && !all_grid();
    let key = (QUERY_GEN.get(), APPS_GEN.load(Acquire), PINNED_GEN.get(), OPEN_GROUP_GEN.get(), unix_now() / 3600 * 2 + recent_on as u64);
    if let Some((cached, n)) = FILTER_CACHE.with_borrow(|c| c.as_ref().filter(|(k, _, _)| *k == key).map(|(_, v, n)| (v.clone(), *n))) {
        RECENT_N.set(n);
        return cached;
    }
    let mut recent_n = 0;
    let q = QUERY.with_borrow(|q| q.to_lowercase());
    let apps = APPS.lock().unwrap();
    let res: Vec<usize> = if q.is_empty() {
        let paths: Vec<String> = apps.iter().map(|a| a.path_str.clone()).collect();
        let all = grouped(&paths, vec![], &OPEN_GROUP.lock().unwrap());
        let recent = if recent_on {
            let times: Vec<(usize, u64)> = apps.iter().enumerate().filter(|(_, a)| !a.is_group && a.installed > 0).map(|(i, a)| (i, a.installed)).collect();
            pick_recent(&times, unix_now(), 14, 10)
        } else {
            Vec::new()
        };
        recent_n = recent.len();
        recent.into_iter().chain(all).collect()
    } else {
        // every typed word must match the app's name (common's scorer: the whole name, its start, a word start, the
        // initials); typed in the wrong keyboard layout, those come after the direct ones. A search with a filter only
        // files have (ext:, size:, dm:...) lists no apps.
        let parsed = files::parse_typed(&q);
        if files::files_only(&parsed) || parsed.terms.is_empty() {
            Vec::new()
        } else {
            let fq = flip_layout(&q);
            let alt = (fq != q).then(|| files::parse_typed(&fq));
            let (m, ma) = (winrust_common::query::Matcher::new(&parsed), alt.as_ref().map(winrust_common::query::Matcher::new));
            let mut usage_guard = USAGE.lock().unwrap();
            let usage_map = usage_guard.get_or_insert_with(|| {
                std::fs::read_to_string(appdata_file("topbar-usage.txt"))
                    .unwrap_or_default()
                    .lines()
                    .filter_map(|l| l.rsplit_once('\t'))
                    .filter_map(|(k, n)| Some((k.to_string(), n.parse().ok()?)))
                    .collect()
            });
            let mut v: Vec<(u32, u32, usize)> = apps
                .iter()
                .enumerate()
                .filter(|(_, a)| !a.is_group)
                .filter_map(|(i, a)| {
                    let s = m.name(&a.name, None).map(|s| s.key()).or_else(|| ma.as_ref()?.name(&a.name, None).map(|s| s.key() + (1 << 16)))?;
                    let u = usage_map.get(&a.lower).copied().unwrap_or(0);
                    Some((s, u32::MAX - u, i))
                })
                .collect();
            drop(usage_guard);
            v.sort_unstable(); // best match, then most launched, then alphabetical (the list is sorted by name)
            v.into_iter().map(|x| x.2).collect()
        }
    };
    RECENT_N.set(recent_n);
    FILTER_CACHE.set(Some((key, res.clone(), recent_n)));
    res
}

/// Display name for a pinned path: matches an installed Start app when known, else the capitalized file stem.
/// Names given to pinned apps (right-click → Rename), by lower-case path; `%APPDATA%\topbar-start-names.txt`, one
/// `path<TAB>name` per line, so the pin file keeps the format PR #669 defines.
static NAMES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn names_file() -> PathBuf {
    appdata_file("topbar-start-names.txt")
}

pub(super) fn parse_names(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(p, n)| (p.trim().to_lowercase(), n.trim().to_string()))
        .filter(|(p, n)| !p.is_empty() && !n.is_empty())
        .collect()
}

pub(super) fn serialize_names(names: &HashMap<String, String>) -> String {
    let mut v: Vec<_> = names.iter().collect();
    v.sort();
    v.into_iter().map(|(p, n)| format!("{p}\t{n}\n")).collect()
}

/// Read again each time Start opens (another bar or a hand edit may have changed it).
pub(super) fn names_load() {
    *NAMES.lock().unwrap() = Some(parse_names(&std::fs::read_to_string(names_file()).unwrap_or_default()));
}

pub(super) fn custom_name(path: &str) -> Option<String> {
    NAMES.lock().unwrap().as_ref()?.get(&path.to_lowercase()).cloned()
}

/// Keeps `name` for the pinned app at `path`; an empty name gives it back its own.
pub(super) fn set_custom_name(path: &str, name: &str) {
    let mut g = NAMES.lock().unwrap();
    let map = g.get_or_insert_with(HashMap::new);
    let (key, name) = (path.to_lowercase(), name.trim().replace(['\t', '\r', '\n'], " "));
    if name.is_empty() {
        map.remove(&key);
    } else {
        map.insert(key, name);
    }
    let _ = std::fs::write(names_file(), serialize_names(map));
}

pub(super) fn app_name_for_path(apps: &[AppEntry], path: &str) -> String {
    if let Some(n) = custom_name(path) {
        return n;
    }
    if let Some(a) = apps.iter().find(|a| a.path_str.eq_ignore_ascii_case(path)) {
        return a.name.clone();
    }
    let stem = std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy().to_string();
    stem.chars().take(1).flat_map(char::to_uppercase).chain(stem.chars().skip(1)).collect()
}

/// Launches an app by path (updating search launch counts for Store apps).
pub(super) unsafe fn launch_path(path: &str) {
    let store_name = APPS.lock().unwrap().iter().find(|a| a.path_str.eq_ignore_ascii_case(path) && a.is_store).map(|a| a.name.clone());
    if let Some(name) = store_name {
        bump_name(&name);
    }
    open(&wide(path));
}

/// Activates a top-level item on the Pinned page: launches an app (returning true) or opens a Pinned Group card (false).
pub(super) unsafe fn activate_pin_item(w: i32, idx: usize) -> bool {
    let item = PIN_LAYOUT.lock().unwrap().items.get(idx).cloned();
    match item {
        Some(crate::start_pins::StartItem::App(path)) => {
            launch_path(&path);
            true
        }
        Some(crate::start_pins::StartItem::Group { .. }) => {
            let from = pin_tile_rect(w, idx).unwrap_or_else(|| r(w / 2 - 44, list_y(), w / 2 + 44, list_y() + pin_h()));
            OPEN_PIN_GROUP.set(Some(OpenPinGroup { idx, from, t0: now_ms() }));
            GROUP_RENAME.set(None);
            false
        }
        None => false,
    }
}

pub(super) fn pt_in_rect(rc: RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

/// Centered 4-column card rect for an open Pinned Group (in physical client px).
pub(super) fn group_card_rect(w: i32, h: i32, member_count: usize) -> RECT {
    let rows = member_count.div_ceil(GROUP_COLS).clamp(1, 4) as i32;
    let card_h = GROUP_TITLE_H + rows * GRID_H + 16;
    let left = (w - GROUP_CARD_W) / 2;
    let top = ((h - card_h) / 2).max(24);
    r(left, top, left + GROUP_CARD_W, top + card_h)
}

/// Group title bar rect inside the open Pinned Group card.
pub(super) fn group_title_rect(card: RECT) -> RECT {
    RECT { left: card.left + sc(16), top: card.top + sc(10), right: card.right - sc(16), bottom: card.top + sc(42) }
}

/// Rect of member `j` inside the open Pinned Group card's 4-column grid.
pub(super) fn group_member_rect(card: RECT, j: usize) -> RECT {
    let (col, row) = ((j % GROUP_COLS) as i32, (j / GROUP_COLS) as i32);
    let cw = (card.right - card.left - sc(32)) / GROUP_COLS as i32;
    let left = card.left + sc(16) + col * cw;
    let top = card.top + sc(GROUP_TITLE_H) + row * sc(GRID_H);
    RECT { left, top, right: left + cw, bottom: top + sc(GRID_H) }
}

/// Returns (group_name, member_paths) if a Pinned Group card is currently open and still valid.
pub(super) fn open_group_snapshot() -> Option<(OpenPinGroup, String, Vec<String>)> {
    let og = OPEN_PIN_GROUP.get()?;
    let layout = PIN_LAYOUT.lock().unwrap();
    match layout.items.get(og.idx) {
        Some(crate::start_pins::StartItem::Group { name, apps }) => Some((og, name.clone(), apps.clone())),
        _ => None,
    }
}

pub(super) fn start_group_rename() {
    if GROUP_RENAME.with_borrow(|r| r.is_some()) {
        return;
    }
    if let Some((_, name, _)) = open_group_snapshot() {
        GROUP_RENAME.set(Some(name));
    }
}

pub(super) fn commit_group_rename() {
    let Some(buf) = GROUP_RENAME.take() else { return };
    let Some(og) = OPEN_PIN_GROUP.get() else { return };
    let mut layout = PIN_LAYOUT.lock().unwrap();
    if layout.rename_group(og.idx, &buf) {
        save_pins(&layout);
    }
}

/// True once the pointer has moved at least 6 logical px from where the mouse button went down.
pub(super) fn drag_crossed(down: (i32, i32), cur: (i32, i32)) -> bool {
    let (dx, dy) = (cur.0 - down.0, cur.1 - down.1);
    let lim = sc(6);
    dx * dx + dy * dy >= lim * lim
}

fn top_drop_hit(pin_layout: &crate::start_pins::PinLayout, w: i32, from: usize, pt: (i32, i32)) -> Option<(usize, crate::start_pins::DropAction, RECT)> {
    if pt.1 < sc(list_y()) || pt.1 >= sc(start_vp_bottom()) {
        return None;
    }
    let dragged_is_group = matches!(pin_layout.items.get(from), Some(crate::start_pins::StartItem::Group { .. }));
    let sy = SCROLL_Y.get();
    let cw = (w - 24) / grid_cols() as i32;
    let pin_top = START_HEADER_H;
    for idx in 0..pin_layout.items.len() {
        let (c, row) = ((idx % grid_cols()) as i32, (idx / grid_cols()) as i32);
        let rc = start_node_rect(12 + c * cw, pin_top + row * pin_h(), 12 + (c + 1) * cw, pin_top + (row + 1) * pin_h(), sy);
        if pt_in_rect(rc, pt.0, pt.1) {
            let action = crate::start_pins::classify_drop(dragged_is_group, from, idx, pt.0 - rc.left, rc.right - rc.left);
            return Some((idx, action, rc));
        }
    }
    None
}

pub(super) fn clear_tile_glide() {
    TILE_GLIDE.with_borrow_mut(HashMap::clear);
}

pub(super) fn pin_item_glide_key(item: &crate::start_pins::StartItem) -> String {
    match item {
        crate::start_pins::StartItem::App(p) => format!("a:{}", p.to_lowercase()),
        crate::start_pins::StartItem::Group { name, apps } => {
            format!("g:{}:{}", name, apps.first().map(|s| s.to_lowercase()).unwrap_or_default())
        }
    }
}

pub(super) fn group_member_glide_key(path: &str) -> String {
    format!("m:{}", path.to_lowercase())
}

fn tile_glide_current(key: &str, now: u64) -> (f32, f32) {
    TILE_GLIDE.with_borrow(|m| {
        let Some(&(dx, dy, t0)) = m.get(key) else { return (0.0, 0.0) };
        let elapsed = now.saturating_sub(t0) as f32;
        if elapsed >= TILE_GLIDE_MS {
            return (0.0, 0.0);
        }
        let rem = 1.0 - ease_out(elapsed / TILE_GLIDE_MS);
        (dx * rem, dy * rem)
    })
}

pub(super) fn tile_glide_offset(key: &str, now: u64) -> (i32, i32) {
    let (off, active) = TILE_GLIDE.with_borrow_mut(|m| {
        let Some(&(dx, dy, t0)) = m.get(key) else { return ((0, 0), false) };
        let elapsed = now.saturating_sub(t0) as f32;
        if elapsed >= TILE_GLIDE_MS {
            m.remove(key);
            return ((0, 0), false);
        }
        let rem = 1.0 - ease_out(elapsed / TILE_GLIDE_MS);
        (((dx * rem).round() as i32, (dy * rem).round() as i32), true)
    });
    if active {
        BUSY.set(true);
    }
    off
}

/// Live-reorders Pinned tiles in memory during WM_MOUSEMOVE and seeds TILE_GLIDE offsets for displaced tiles.
pub(super) unsafe fn live_pin_drag(d: &mut PinDrag) {
    let (w, h) = size(Kind::Start);
    match d.src {
        PinDragSrc::Top(from) => {
            let mut layout = PIN_LAYOUT.lock().unwrap();
            let Some((_, crate::start_pins::DropAction::Reorder(to), _)) = top_drop_hit(&layout, w, from, d.cur) else {
                return;
            };
            if to == from {
                return;
            }
            let now = now_ms();
            let sy = SCROLL_Y.get();
            let cw = (w - 24) / grid_cols() as i32;
            let slot_xy = |idx: usize| -> (i32, i32) {
                let (c, row) = ((idx % grid_cols()) as i32, (idx / grid_cols()) as i32);
                let rc = start_node_rect(12 + c * cw, START_HEADER_H + row * pin_h(), 12 + (c + 1) * cw, START_HEADER_H + (row + 1) * pin_h(), sy);
                (rc.left, rc.top)
            };
            let old_pos: Vec<(String, f32, f32)> = layout.items.iter().enumerate().map(|(i, item)| {
                let key = pin_item_glide_key(item);
                let (bx, by) = slot_xy(i);
                let (gx, gy) = tile_glide_current(&key, now);
                (key, bx as f32 + gx, by as f32 + gy)
            }).collect();
            if !layout.reorder_top(from, to) {
                return;
            }
            d.src = PinDragSrc::Top(to);
            d.dirty = true;
            PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
            let old_map: HashMap<&str, (f32, f32)> = old_pos.iter().map(|(k, x, y)| (k.as_str(), (*x, *y))).collect();
            TILE_GLIDE.with_borrow_mut(|m| {
                for (i, item) in layout.items.iter().enumerate() {
                    if i == to {
                        continue;
                    }
                    let key = pin_item_glide_key(item);
                    if let Some(&(ox, oy)) = old_map.get(key.as_str()) {
                        let (nx, ny) = slot_xy(i);
                        let (dx, dy) = (ox - nx as f32, oy - ny as f32);
                        if dx.abs() > 0.5 || dy.abs() > 0.5 {
                            m.insert(key, (dx, dy, now));
                        } else {
                            m.remove(&key);
                        }
                    }
                }
            });
        }
        PinDragSrc::Member { group, member } => {
            let mut layout = PIN_LAYOUT.lock().unwrap();
            let member_count = match layout.items.get(group) {
                Some(crate::start_pins::StartItem::Group { apps, .. }) => apps.len(),
                _ => return,
            };
            if member_count == 0 {
                return;
            }
            let card = group_card_rect(w, h, member_count);
            if !pt_in_rect(card, d.cur.0, d.cur.1) {
                return;
            }
            let mut to = None;
            for j in 0..member_count {
                let mrc = group_member_rect(card, j);
                if mrc.bottom <= card.bottom && pt_in_rect(mrc, d.cur.0, d.cur.1) {
                    to = Some(crate::start_pins::reorder_index(member, j, d.cur.0 - mrc.left, mrc.right - mrc.left));
                    break;
                }
            }
            let Some(to) = to else { return };
            if to == member {
                return;
            }
            let now = now_ms();
            let old_pos: Vec<(String, f32, f32)> = match layout.items.get(group) {
                Some(crate::start_pins::StartItem::Group { apps, .. }) => apps.iter().enumerate().map(|(j, path)| {
                    let key = group_member_glide_key(path);
                    let mrc = group_member_rect(card, j);
                    let (gx, gy) = tile_glide_current(&key, now);
                    (key, mrc.left as f32 + gx, mrc.top as f32 + gy)
                }).collect(),
                _ => return,
            };
            if !layout.reorder_in_group(group, member, to) {
                return;
            }
            d.src = PinDragSrc::Member { group, member: to };
            d.dirty = true;
            PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
            let old_map: HashMap<&str, (f32, f32)> = old_pos.iter().map(|(k, x, y)| (k.as_str(), (*x, *y))).collect();
            if let Some(crate::start_pins::StartItem::Group { apps, .. }) = layout.items.get(group) {
                TILE_GLIDE.with_borrow_mut(|m| {
                    for (j, path) in apps.iter().enumerate() {
                        if j == to {
                            continue;
                        }
                        let key = group_member_glide_key(path);
                        if let Some(&(ox, oy)) = old_map.get(key.as_str()) {
                            let mrc = group_member_rect(card, j);
                            let (dx, dy) = (ox - mrc.left as f32, oy - mrc.top as f32);
                            if dx.abs() > 0.5 || dy.abs() > 0.5 {
                                m.insert(key, (dx, dy, now));
                            } else {
                                m.remove(&key);
                            }
                        }
                    }
                });
            }
        }
    }
}

/// Drop preview for an active top-level Pinned tile drag: (hovered_idx, DropAction, target_rect).
pub(super) fn pin_drop_preview(w: i32, d: PinDrag) -> Option<(usize, crate::start_pins::DropAction, RECT)> {
    let PinDragSrc::Top(from) = d.src else { return None };
    if !d.active {
        return None;
    }
    let layout = PIN_LAYOUT.lock().unwrap();
    top_drop_hit(&layout, w, from, d.cur)
}

/// Finishes a Pinned tile mouse press: executes a drag-and-drop mutation if active, or a normal click otherwise.
pub(super) unsafe fn finish_pin_drag(hw: HWND, d: PinDrag, x: i32, y: i32) {
    if d.active {
        ReleaseCapture();
    }
    let (w, h) = size(Kind::Start);
    if !d.active {
        match d.src {
            PinDragSrc::Top(idx) => {
                if activate_pin_item(w, idx) {
                    close();
                    return;
                }
            }
            PinDragSrc::Member { group, member } => {
                let path = PIN_LAYOUT.lock().unwrap().items.get(group).and_then(|it| match it {
                    crate::start_pins::StartItem::Group { apps, .. } => apps.get(member).cloned(),
                    _ => None,
                });
                if let Some(path) = path {
                    launch_path(&path);
                    close();
                    return;
                }
            }
        }
        if FLY.get().is_some() {
            InvalidateRect(hw, null(), 0);
        }
        return;
    }

    match d.src {
        PinDragSrc::Top(from) => {
            let mut layout = PIN_LAYOUT.lock().unwrap();
            let hit_slot = top_drop_hit(&layout, w, from, (x, y)).map(|(_, action, _)| action);
            let changed = match hit_slot {
                Some(crate::start_pins::DropAction::StackOn(target)) => {
                    layout.drop_on_top(from, target, default_group_name()).is_some() || layout.reorder_top(from, target)
                }
                Some(crate::start_pins::DropAction::Reorder(target)) => layout.reorder_top(from, target),
                None if y >= sc(list_y()) && y < sc(start_vp_bottom()) && !layout.items.is_empty() => {
                    let sy = SCROLL_Y.get();
                    let pin_top = sc(list_y() + START_HEADER_H - sy);
                    let pin_bot = sc(list_y() + START_HEADER_H + layout.items.len().div_ceil(grid_cols()) as i32 * pin_h() - sy);
                    if y >= pin_top && y < pin_bot {
                        let last = layout.items.len() - 1;
                        layout.reorder_top(from, last)
                    } else {
                        false
                    }
                }
                None => false,
            };
            if changed || d.dirty {
                save_pins(&layout);
            }
        }
        PinDragSrc::Member { group, member } => {
            let member_count = match PIN_LAYOUT.lock().unwrap().items.get(group) {
                Some(crate::start_pins::StartItem::Group { apps, .. }) => apps.len(),
                _ => 0,
            };
            if member_count == 0 {
                return;
            }
            let card = group_card_rect(w, h, member_count);
            if pt_in_rect(card, x, y) {
                let mut to = None;
                for j in 0..member_count {
                    let mrc = group_member_rect(card, j);
                    if mrc.bottom <= card.bottom && pt_in_rect(mrc, x, y) {
                        to = Some(crate::start_pins::reorder_index(member, j, x - mrc.left, mrc.right - mrc.left));
                        break;
                    }
                }
                let to = to.unwrap_or(member_count - 1);
                let mut layout = PIN_LAYOUT.lock().unwrap();
                if layout.reorder_in_group(group, member, to) || d.dirty {
                    save_pins(&layout);
                }
            } else {
                let dissolved = {
                    let mut layout = PIN_LAYOUT.lock().unwrap();
                    if layout.ungroup_item(group, member, None) || d.dirty {
                        save_pins(&layout);
                    }
                    !matches!(layout.items.get(group), Some(crate::start_pins::StartItem::Group { .. }))
                };
                if dissolved {
                    OPEN_PIN_GROUP.set(None);
                    GROUP_RENAME.set(None);
                }
            }
        }
    }
    if FLY.get().is_some() {
        InvalidateRect(hw, null(), 0);
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    use crate::start_pins::PinLayout;

    const SAMPLE: &str = "C:\\a.exe\n[Tools]\n  C:\\t1.exe\n  C:\\t2.exe\n  C:\\t3.exe\n[Music]\n  shell:AppsFolder\\Spotify!App\n  C:\\m2.exe\nC:\\b.exe\n";

    #[test]
    fn columns_come_from_the_choice() {
        assert_eq!((cols_for(0), cols_for(4), cols_for(12), cols_for(3), cols_for(13)), (6, 4, 12, 6, 6));
    }

    #[test]
    fn sections_put_loose_apps_first_then_each_group_under_its_heading() {
        let layout = PinLayout::parse(SAMPLE);
        let slots = slots_of(&layout);
        assert_eq!(slots, ["C:\\a.exe", "C:\\b.exe", "C:\\t1.exe", "C:\\t2.exe", "C:\\t3.exe", "shell:AppsFolder\\Spotify!App", "C:\\m2.exe"]);
        let (nodes, bottom) = section_nodes(&layout, 560, &SecOpts::plain(2, 2), 0);
        let heads: Vec<&str> = nodes.iter().filter_map(|n| if let StartNode::GroupHeader { label, .. } = n { Some(label.as_str()) } else { None }).collect();
        assert_eq!(heads, ["Tools", "Music"]);
        let tiles: Vec<usize> = nodes.iter().filter_map(|n| if let StartNode::SectionTile { slot, .. } = n { Some(*slot) } else { None }).collect();
        assert_eq!(tiles, (0..7).collect::<Vec<_>>(), "every slot once, in order");
        // one group column: loose 1 row, Tools 2 rows, Music 1 row, two headings, a gap after the loose pins and Tools
        assert_eq!(bottom, 4 * PIN_H + 2 * GROUP_HEAD_H + 2 * GROUP_GAP);
    }

    #[test]
    fn arrows_follow_the_tiles_across_sections() {
        let layout = PinLayout::parse(SAMPLE);
        let (nodes, _) = section_nodes(&layout, 560, &SecOpts::plain(2, 2), 0);
        assert_eq!(section_step(&nodes, 0, VK_RIGHT), Some(1));
        assert_eq!(section_step(&nodes, 0, VK_DOWN), Some(2), "into Tools under its heading");
        assert_eq!(section_step(&nodes, 3, VK_DOWN), Some(4), "the short last row of Tools");
        assert_eq!(section_step(&nodes, 4, VK_DOWN), Some(5), "nearest tile of the next row (Music)");
        assert_eq!(section_step(&nodes, 2, VK_UP), Some(0));
        assert_eq!(section_step(&nodes, 0, VK_UP), None);
        assert_eq!(section_step(&nodes, 6, VK_DOWN), None, "the list below takes over");
    }

    #[test]
    fn names_survive_a_round_trip_and_skip_junk() {
        let names = parse_names("C:\\A.exe\tOneNote\nbad line\n\tno path\nC:\\b.exe\t \n");
        assert_eq!(names.len(), 1);
        assert_eq!(names.get("c:\\a.exe").map(String::as_str), Some("OneNote"));
        assert_eq!(parse_names(&serialize_names(&names)), names);
    }

    #[test]
    fn masonry_fills_the_shortest_column() {
        assert_eq!(masonry(&[100, 50, 30, 80], 2, 10), [(0, 0), (1, 0), (1, 60), (1, 100)]);
        assert_eq!(masonry(&[10, 10, 10], 3, 10), [(0, 0), (1, 0), (2, 0)]);
        assert_eq!(masonry(&[10, 10], 1, 10), [(0, 0), (0, 20)]);
    }

    fn many_groups() -> PinLayout {
        let mut t = String::from("C:\\loose.exe\n");
        for (g, n) in [("A", 7), ("B", 2), ("C", 5), ("D", 3), ("E", 9), ("F", 1 + 1)] {
            t.push_str(&format!("[{g}]\n"));
            for k in 0..n {
                t.push_str(&format!("  C:\\{g}{k}.exe\n"));
            }
        }
        PinLayout::parse(&t)
    }

    #[test]
    fn masonry_columns_stay_inside_the_panel_without_overlaps() {
        let layout = many_groups();
        let (w, cols, per) = (1200, 12, 4);
        let (nodes, bottom) = section_nodes(&layout, w, &SecOpts::plain(cols, per), 0);
        let rects: Vec<(i32, i32, i32, i32)> = nodes
            .iter()
            .filter_map(|n| match *n {
                StartNode::SectionTile { left, top, right, bottom, .. } | StartNode::GroupHeader { left, top, right, bottom, .. } => Some((left, top, right, bottom)),
                _ => None,
            })
            .collect();
        for (i, a) in rects.iter().enumerate() {
            assert!(a.0 >= 12 && a.2 <= w - 12 && a.3 <= bottom, "inside: {a:?}");
            for b in &rects[i + 1..] {
                assert!(a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 || b.3 <= a.1, "{a:?} overlaps {b:?}");
            }
        }
        let lefts: std::collections::BTreeSet<i32> = nodes.iter().filter_map(|n| if let StartNode::GroupHeader { left, .. } = *n { Some(left) } else { None }).collect();
        assert_eq!(lefts.len(), 3, "12 columns of 4-tile groups: three group columns");
        assert_eq!(slots_of(&layout).len(), nodes.iter().filter(|n| matches!(n, StartNode::SectionTile { .. })).count());
    }

    #[test]
    fn up_and_down_stay_in_the_group_column() {
        let layout = many_groups();
        let (nodes, _) = section_nodes(&layout, 1200, &SecOpts::plain(8, 4), 0);
        let tile = |slot: usize| nodes.iter().find_map(|n| match *n {
            StartNode::SectionTile { slot: s, left, top, .. } if s == slot => Some((left, top)),
            _ => None,
        }).unwrap();
        // slot 1 is A's first app (column 0); down goes to A's next row, same column
        let down = section_step(&nodes, 1, VK_DOWN).unwrap();
        assert_eq!(tile(down).0, tile(1).0);
        assert!(tile(down).1 > tile(1).1);
        // B's first app (column 1, top row): up leaves the groups for the loose pin above
        let b0 = 1 + 7;
        assert!(tile(b0).0 > tile(1).0, "B sits in the second column");
        assert_eq!(section_step(&nodes, b0, VK_UP), Some(0));
    }

    #[test]
    fn drops_land_where_the_pointer_says() {
        use crate::start_pins::{AppRef, Dest};
        // items: 0 a, 1 [Tools t1 t2 t3], 2 [Music spotify m2], 3 b
        let layout = PinLayout::parse(SAMPLE);
        let (mut nodes, _) = section_nodes(&layout, 560, &SecOpts::plain(2, 2), 0);
        nodes.insert(0, StartNode::SectionHeader { text: "Pinned", left: 24, right: 536, top: -34, bottom: 0 });
        let len = |i: usize| match layout.items.get(i) {
            Some(crate::start_pins::StartItem::Group { apps, .. }) => apps.len(),
            _ => 0,
        };
        let tile = |r: AppRef| nodes.iter().find_map(|n| match *n {
            StartNode::SectionTile { src, left, top, right, bottom, .. } if src == r => Some((left, top, right, bottom)),
            _ => None,
        }).unwrap();
        let head = |g: usize| nodes.iter().find_map(|n| match *n {
            StartNode::GroupHeader { item, left, top, right, bottom, .. } if item == g => Some((left, top, right, bottom)),
            _ => None,
        }).unwrap();
        let at = |r: (i32, i32, i32, i32), fx: f32| (r.0 + ((r.2 - r.0) as f32 * fx) as i32, (r.1 + r.3) / 2);
        let t1 = SecSrc::Tile(2);
        let from = Some(AppRef::Member(1, 0));
        let drop = |src: SecSrc, from: Option<AppRef>, pt: (i32, i32)| section_drop(&nodes, src, from, layout.items.len(), len, pt).map(|d| d.0);

        // onto another group's tile: before or after it
        let m2 = tile(AppRef::Member(2, 1));
        assert_eq!(drop(t1, from, at(m2, 0.2)), Some(SecDrop::App(Dest::InGroup(2, 1))));
        assert_eq!(drop(t1, from, at(m2, 0.8)), Some(SecDrop::App(Dest::InGroup(2, 2))));
        // onto a heading: the end of that group
        assert_eq!(drop(t1, from, at(head(2), 0.5)), Some(SecDrop::App(Dest::InGroup(2, 2))));
        // onto a loose app: the middle starts a group, the sides place it loose
        let a = tile(AppRef::Loose(0));
        assert_eq!(drop(t1, from, at(a, 0.5)), Some(SecDrop::App(Dest::NewGroupWith(0))));
        assert_eq!(drop(t1, from, at(a, 0.9)), Some(SecDrop::App(Dest::Loose(1))));
        // a loose app over its own middle does not group with itself
        assert_eq!(drop(SecSrc::Tile(0), Some(AppRef::Loose(0)), at(a, 0.5)), Some(SecDrop::App(Dest::Loose(1))));
        // onto the Pinned heading: loose, at the end
        assert_eq!(drop(t1, from, (100, -10)), Some(SecDrop::App(Dest::Loose(4))));
        // a group by its heading onto another group, never onto itself or a loose app
        assert_eq!(drop(SecSrc::Group(1), None, at(head(2), 0.5)), Some(SecDrop::Group(2)));
        assert_eq!(drop(SecSrc::Group(1), None, at(m2, 0.5)), Some(SecDrop::Group(2)));
        assert_eq!(drop(SecSrc::Group(1), None, at(head(1), 0.5)), None);
        assert_eq!(drop(SecSrc::Group(1), None, at(a, 0.5)), None);
        // empty space below everything
        assert_eq!(drop(t1, from, (100, 10_000)), None);
        // the empty part of a group's place (Tools' second row has one tile of two): the end of that group, or its place
        let t3 = tile(AppRef::Member(1, 2));
        let beside = (t3.2 + 10, (t3.1 + t3.3) / 2);
        assert_eq!(drop(SecSrc::Tile(5), Some(AppRef::Member(2, 0)), beside), Some(SecDrop::App(Dest::InGroup(1, 3))));
        assert_eq!(drop(SecSrc::Group(2), None, beside), Some(SecDrop::Group(1)));
        assert_eq!(drop(SecSrc::Group(1), None, beside), None);
        // the tile there still wins: before or after it
        assert_eq!(drop(SecSrc::Tile(5), Some(AppRef::Member(2, 0)), at(t3, 0.8)), Some(SecDrop::App(Dest::InGroup(1, 3))));
        assert_eq!(drop(SecSrc::Tile(5), Some(AppRef::Member(2, 0)), at(t3, 0.2)), Some(SecDrop::App(Dest::InGroup(1, 2))));
    }

    #[test]
    fn a_folded_card_under_its_heading_takes_no_drop() {
        use crate::start_pins::{AppRef, Dest};
        let layout = PinLayout::parse(SAMPLE);
        let o = SecOpts { pad: 8, head_above: true, open_of: &|n: &str| if n == "Tools" { 0.0 } else { 1.0 }, ..SecOpts::plain(2, 2) };
        let (nodes, _) = section_nodes(&layout, 560, &o, 0);
        let (head, end, card) = nodes.iter().find_map(|n| match *n {
            StartNode::GroupHeader { item: 1, top, bottom, end, card, .. } => Some(((top, bottom), end, card)),
            _ => None,
        }).unwrap();
        assert!(end <= card.1, "folded with the heading above: no card body");
        let len = |_: usize| 3;
        let drop = |pt: (i32, i32)| section_drop(&nodes, SecSrc::Tile(0), Some(AppRef::Loose(0)), layout.items.len(), len, pt).map(|d| d.0);
        assert_eq!(drop((100, head.1 + 2)), None);
        assert_eq!(drop((100, (head.0 + head.1) / 2)), Some(SecDrop::App(Dest::InGroup(1, 3)))); // its heading still does
    }

    #[test]
    fn pack_fills_first_fit_like_start11() {
        use TileSize::*;
        // 8 units wide: a Large (4x4), then Smalls fill the right half
        let (spots, rows) = pack(&[Large, Small, Small, Small, Small, Medium], 8);
        assert_eq!(spots[0], (0, 0, Large));
        assert_eq!(&spots[1..5], &[(4, 0, Small), (5, 0, Small), (6, 0, Small), (7, 0, Small)]);
        assert_eq!(spots[5], (4, 1, Medium));
        assert_eq!(rows, 4);
        // a Wide in a 2-unit area drops to Medium, a Medium in a 1-unit area to Small
        assert_eq!(pack(&[Wide], 2).0[0].2, Medium);
        assert_eq!(pack(&[Large], 3).0[0].2, Medium);
        assert_eq!(pack(&[Medium], 1).0[0].2, Small);
        // Medium tiles in a 4-unit group: two per row, as before sizes existed
        let (spots, rows) = pack(&[Medium; 5], 4);
        assert_eq!(spots.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>(), [(0, 0), (2, 0), (0, 2), (2, 2), (0, 4)]);
        assert_eq!(rows, 6);
    }

    #[test]
    fn sizes_survive_a_round_trip_and_medium_is_not_written() {
        let sizes = parse_sizes("C:\\A.exe\tl\nC:\\b.exe\tm\nC:\\c.exe\tw\nbad\nC:\\d.exe\tz\n");
        assert_eq!(sizes.len(), 2);
        assert_eq!(sizes.get("c:\\a.exe"), Some(&TileSize::Large));
        assert_eq!(parse_sizes(&serialize_sizes(&sizes)), sizes);
    }

    #[test]
    fn mixed_sizes_pack_inside_their_group_without_overlaps() {
        let layout = many_groups();
        let size_of = |p: &str| match p.len() % 4 {
            0 => TileSize::Small,
            1 => TileSize::Wide,
            2 => TileSize::Large,
            _ => TileSize::Medium,
        };
        let (nodes, bottom) = section_nodes(&layout, 1200, &SecOpts { size_of: &size_of, ..SecOpts::plain(12, 4) }, 0);
        let rects: Vec<(i32, i32, i32, i32)> = nodes
            .iter()
            .filter_map(|n| match *n {
                StartNode::SectionTile { left, top, right, bottom, .. } | StartNode::GroupHeader { left, top, right, bottom, .. } => Some((left, top, right, bottom)),
                _ => None,
            })
            .collect();
        for (i, a) in rects.iter().enumerate() {
            assert!(a.0 >= 12 && a.2 <= 1200 - 12 && a.3 <= bottom, "inside: {a:?}");
            for b in &rects[i + 1..] {
                assert!(a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 || b.3 <= a.1, "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn a_folded_group_is_its_heading_and_folding_shows_part_of_it() {
        let layout = PinLayout::parse(SAMPLE);
        let open = section_nodes(&layout, 560, &SecOpts::plain(2, 2), 0);
        let folded = section_nodes(&layout, 560, &SecOpts { open_of: &|n: &str| if n == "Tools" { 0.0 } else { 1.0 }, ..SecOpts::plain(2, 2) }, 0);
        let half = section_nodes(&layout, 560, &SecOpts { open_of: &|n: &str| if n == "Tools" { 0.5 } else { 1.0 }, ..SecOpts::plain(2, 2) }, 0);
        let tools_end = |nodes: &[StartNode]| nodes.iter().find_map(|n| match n {
            StartNode::GroupHeader { label, top, end, .. } if label == "Tools" => Some(end - top),
            _ => None,
        }).unwrap();
        assert_eq!(tools_end(&folded.0), GROUP_HEAD_H, "folded: just the heading");
        assert_eq!(tools_end(&open.0), GROUP_HEAD_H + 2 * PIN_H);
        assert_eq!(tools_end(&half.0), GROUP_HEAD_H + PIN_H, "half way");
        assert!(folded.1 < open.1);
        // a folded group's tiles are gone, the others keep their slot numbers
        let slots = |nodes: &[StartNode]| nodes.iter().filter_map(|n| if let StartNode::SectionTile { slot, .. } = n { Some(*slot) } else { None }).collect::<Vec<_>>();
        assert_eq!(slots(&folded.0), [0, 1, 5, 6]);
    }

    #[test]
    fn cards_pad_their_group_and_keep_columns_apart() {
        let layout = many_groups();
        let o = SecOpts { pad: 10, gap: 10, ..SecOpts::plain(12, 4) };
        let (nodes, _) = section_nodes(&layout, 1200, &o, 0);
        let heads: Vec<(i32, i32, i32)> = nodes.iter().filter_map(|n| match *n {
            StartNode::GroupHeader { left, right, end, .. } => Some((left, right, end)),
            _ => None,
        }).collect();
        for t in nodes.iter().filter_map(|n| if let StartNode::SectionTile { src: crate::start_pins::AppRef::Member(..), left, right, .. } = *n { Some((left, right)) } else { None }) {
            assert!(heads.iter().any(|h| t.0 >= h.0 && t.1 <= h.1), "a tile sits inside a group's padding: {t:?}");
        }
    }

    #[test]
    fn recently_installed_are_the_last_two_weeks_newest_first() {
        let now = 1_000_000_000;
        let day = 86_400;
        let e = [(0, now - day), (1, now - 20 * day), (2, now - 3 * day), (3, now - 60), (4, 0), (5, now + 10 * day)];
        assert_eq!(pick_recent(&e, now, 14, 10), [3, 0, 2], "newest first, none older than 14 days, none from the future");
        assert_eq!(pick_recent(&e, now, 14, 2), [3, 0]);
        assert!(pick_recent(&[], now, 14, 10).is_empty());
    }

    #[test]
    fn the_groups_start_where_the_column_ends() {
        let layout = PinLayout::parse(SAMPLE);
        let (nodes, _) = section_nodes(&layout, 560, &SecOpts { x0: COL_W + 12, ..SecOpts::plain(2, 2) }, 0);
        assert!(nodes.iter().all(|n| match *n {
            StartNode::SectionTile { left, .. } | StartNode::GroupHeader { left, .. } => left >= COL_W + 12,
            _ => true,
        }));
        assert_eq!(pane_sy(Some(COL_W), 12), SCROLL_LIST.get());
        assert_eq!(pane_sy(Some(COL_W), COL_W + 12), SCROLL_Y.get());
        assert_eq!(pane_sy(None, 12), SCROLL_Y.get());
    }

    #[test]
    fn headings_sit_above_their_cards_or_in_them() {
        let layout = PinLayout::parse(SAMPLE);
        let inside = SecOpts { pad: 10, ..SecOpts::plain(2, 2) };
        let above = SecOpts { head_above: true, ..SecOpts { pad: 10, ..SecOpts::plain(2, 2) } };
        let head = |nodes: &[StartNode]| nodes.iter().find_map(|n| match n {
            StartNode::GroupHeader { label, top, bottom, end, card, .. } if label == "Tools" => Some((*top, *bottom, *end, *card)),
            _ => None,
        }).unwrap();
        let (it, _, _, ic) = head(&section_nodes(&layout, 560, &inside, 0).0);
        assert_eq!(ic.1 + 10, it, "inside: the card starts a padding above the heading");
        let (at, ab, aend, ac) = head(&section_nodes(&layout, 560, &above, 0).0);
        assert_eq!(ac.1, ab + HEAD_GAP, "above: the card starts under the heading");
        assert_eq!(aend - ac.1, 2 * 10 + 2 * PIN_H, "the card holds the tiles and its padding");
        // the tiles sit inside the card
        let tiles: Vec<i32> = section_nodes(&layout, 560, &above, 0).0.iter().filter_map(|n| match *n {
            StartNode::SectionTile { src: crate::start_pins::AppRef::Member(..), top, .. } => Some(top),
            _ => None,
        }).collect();
        assert!(tiles.iter().all(|&t| t >= ac.1 + 10), "{tiles:?} under {ac:?}");
        // folded, a heading above its card leaves no card
        let folded = SecOpts { open_of: &|n: &str| if n == "Tools" { 0.0 } else { 1.0 }, ..SecOpts { head_above: true, ..SecOpts { pad: 10, ..SecOpts::plain(2, 2) } } };
        let (ft, _, fend, _) = head(&section_nodes(&layout, 560, &folded, 0).0);
        assert_eq!(fend - ft, GROUP_HEAD_H);
        let _ = at;
    }

    #[test]
    fn tiles_grow_with_their_icons() {
        assert_eq!(tile_h_for(24), PIN_H);
        assert_eq!(tile_h_for(32), PIN_H);
        assert_eq!(tile_h_for(64), 118, "a 64 px icon and its name");
        let layout = PinLayout::parse(SAMPLE);
        let small = section_nodes(&layout, 560, &SecOpts::plain(2, 2), 0).1;
        let big = section_nodes(&layout, 560, &SecOpts { tile_h: tile_h_for(64), ..SecOpts::plain(2, 2) }, 0).1;
        assert!(big > small);
    }

    #[test]
    fn group_colours_survive_a_round_trip_and_parts_default_to_heading_and_edge() {
        let text = "gaming\t#FF2E97\nTools\t#39ff14\nbroken\tnope\n\t#123456\n";
        let m = parse_group_colors(text);
        assert_eq!(m.len(), 2);
        assert_eq!(m["tools"], crate::color::rgbx(0x39FF14));
        assert_eq!(parse_group_colors(&serialize_group_colors(&m)), m);
        assert_eq!(parts_of(0), CardParts { heading: true, edge: true, stripe: false });
        assert_eq!(parts_of(1 | 4), CardParts { heading: false, edge: true, stripe: true });
    }
}
