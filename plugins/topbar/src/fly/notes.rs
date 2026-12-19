//! topbar flyouts: the notifications under the calendar (#126).
//!
//! Each is a card: the app's icon, its name and how long ago, the title, two lines of text (˅ shows all of it). An app
//! with several is a stack that opens with a click. The list scrolls under its header; cards slide away when dismissed
//! and the rest glide up. A click opens the app that sent it; a right click has a menu; the arrow keys, Enter and
//! Delete work in it. The flyout's height is decided when it opens, so nothing jumps under the pointer.
use super::*;
use crate::notif::{self, Note};
use super::draw::surface;
use winrust_common::query::Now;

const HEAD_H: i32 = 40; // "Notifications · n" and Clear all
const GAP: i32 = 8; // between cards
const IN_GAP: i32 = 6; // between the cards of an open group
const SIDE: i32 = 14; // the cards' margin from the flyout's sides
const PAD: i32 = 12; // inside a card
const APP_H: i32 = 18; // the icon, name and time row
const TITLE_H: i32 = 18;
const LINE: i32 = 16; // a line of text
const FOLDED: i32 = 2; // lines of text a card shows
const UNFOLDED: i32 = 14; // ... with ˅ pressed
const LAYERS: i32 = 12; // the stack's two layers under its card
const GHEAD_H: i32 = 30; // an open group's header
const UNDO_H: i32 = 44;
const MIN_VIEW: i32 = 150; // room for the empty and no-access states
const MENU_W: i32 = 252;
const MENU_ROW: i32 = 34;
const UNDO_MS: u64 = 6000;
const LEAVE_MS: f32 = 170.0;
const GLIDE_MS: f32 = 190.0;

/// Hover keys of the list (flyout keys, a range of their own: see fly.rs's HK_*).
pub(super) const HK_NOTE: i32 = 11_000_000; // + a card (by id); 500_000 + : its ×
pub(super) const HK_NOTE_G: i32 = 12_000_000; // + a group (by key)

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Item {
    Note(u32),
    Stack(u64),
    Head(u64),
    Undo,
}

/// One thing in the list, in logical px from the top of the list's content.
#[derive(Clone, Debug)]
pub(super) struct Slot {
    pub item: Item,
    pub y: i32,
    pub h: i32,
    pub note: Note,        // the card's (a stack's: its newest)
    pub group: u64,        // its app's group
    pub count: usize,      // a stack's or an open group's notifications
    pub in_group: bool,    // a card under an open group's header: no app row
    pub lines: i32,        // lines of text shown
    pub more: bool,        // there is more text than shown, or it is unfolded (˅ / ˄)
}

pub(super) struct Layout {
    pub slots: Vec<Slot>,
    pub content: i32,
}

struct Leaving {
    slot: Slot,
    y: f32, // where it was drawn (content px)
    t0: u64,
}

thread_local! {
    static SCROLL: Cell<i32> = const { Cell::new(0) };
    static OPEN_GROUPS: RefCell<HashSet<u64>> = RefCell::new(HashSet::new());
    static OPEN_TEXT: RefCell<HashSet<u32>> = RefCell::new(HashSet::new());
    static FOCUS: Cell<Option<Item>> = const { Cell::new(None) };
    static SKIP_CHAR: Cell<bool> = const { Cell::new(false) }; // a key the list took: its WM_CHAR is not typing
    // where each item is moving: (from, to, since, appearing)
    static POS: RefCell<HashMap<Item, (f32, f32, u64, bool)>> = RefCell::new(HashMap::new());
    static SEEDED: Cell<bool> = const { Cell::new(false) }; // the first frame after opening places everything at once
    static LEAVING: RefCell<Vec<Leaving>> = const { RefCell::new(Vec::new()) };
    static MENU: RefCell<Option<(u32, i32, i32, u64, usize)>> = const { RefCell::new(None) }; // note, x, y (px), opened at, row with the keys
    static UNDO: RefCell<Option<(String, String, Option<u32>, u64)>> = const { RefCell::new(None) }; // app id, name, value before, since
    static THUMB: Cell<Option<(i32, i32)>> = const { Cell::new(None) }; // the scrollbar held: pointer y and scroll then (px, logical)
    static MEASURE: Cell<HDC> = const { Cell::new(null_mut()) };
    static LINES: RefCell<HashMap<(u32, i32, u32), i32>> = RefCell::new(HashMap::new()); // (note, width px, scale): lines its text takes
    static TOTAL: Cell<i32> = const { Cell::new(0) }; // the flyout's height (logical), decided when it opens
    static FIT_PENDING: Cell<bool> = const { Cell::new(false) }; // opened before the first read: the height follows its answer
}

// ---------- opening ----------

/// A new opening: the list from the top, everything closed, and the flyout's height for what there is now.
pub(super) fn reset() {
    SCROLL.set(0);
    OPEN_GROUPS.with_borrow_mut(HashSet::clear);
    OPEN_TEXT.with_borrow_mut(HashSet::clear);
    FOCUS.set(None);
    SKIP_CHAR.set(false);
    POS.with_borrow_mut(HashMap::clear);
    SEEDED.set(false);
    LEAVING.with_borrow_mut(Vec::clear);
    MENU.set(None);
    THUMB.set(None);
    FIT_PENDING.set(notif::LIST.lock().unwrap().is_none());
    decide();
}

/// The flyout's height for the month, the reminders and the list as they are, within the monitor.
fn decide() {
    let content = layout(330).content;
    let room = max_total() - (CAL_H + rem_h() + HEAD_H + 8);
    TOTAL.set(CAL_H + rem_h() + HEAD_H + content.clamp(MIN_VIEW, room.max(MIN_VIEW)) + 8);
}

/// The first read came after the flyout opened: its height once more, for what it lists (true: resize the window).
pub(super) fn refit() -> bool {
    if !FIT_PENDING.get() || notif::LIST.lock().unwrap().is_none() {
        return false;
    }
    FIT_PENDING.set(false);
    let before = TOTAL.get();
    decide();
    TOTAL.get() != before
}

/// The flyout's height while it is open.
pub(super) fn total_h() -> i32 {
    if TOTAL.get() == 0 { CAL_H + rem_h() + HEAD_H + MIN_VIEW + 8 } else { TOTAL.get() }
}

/// The tallest the flyout may be: the work area of the bar's monitor, less a margin (logical px).
fn max_total() -> i32 {
    unsafe {
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        let bar = crate::BAR.load(Relaxed) as HWND;
        if GetMonitorInfoW(MonitorFromWindow(bar, MONITOR_DEFAULTTOPRIMARY), &mut mi) == 0 {
            return 900;
        }
        ((mi.rcWork.bottom - mi.rcWork.top) as f32 / SCALE.get()) as i32 - 24
    }
}

/// Where the notifications start: under the month and the picked day's reminders.
pub(super) fn notes_top() -> i32 {
    CAL_H + rem_h()
}

/// The list's window on its content (logical px of the flyout): top and bottom.
fn view() -> (i32, i32) {
    (notes_top() + HEAD_H, total_h() - 8)
}

// ---------- layout ----------

fn measure_dc() -> HDC {
    let mut dc = MEASURE.get();
    if dc.is_null() {
        dc = unsafe { CreateCompatibleDC(null_mut()) };
        MEASURE.set(dc);
    }
    dc
}

/// The title and text a card shows: a toast with only text shows it as the title.
fn shown(n: &Note) -> (&str, &str) {
    if n.title.is_empty() { (&n.body, "") } else { (&n.title, &n.body) }
}

/// Lines `n`'s text takes in a card `w` logical px wide (measured once per width and scale).
fn text_lines(n: &Note, w: i32) -> i32 {
    let body = shown(n).1;
    if body.is_empty() {
        return 0;
    }
    let width = sc(w - 2 * PAD);
    let key = (n.id, width, SCALE.get().to_bits());
    if let Some(l) = LINES.with_borrow(|m| m.get(&key).copied()) {
        return l;
    }
    let lines = unsafe {
        let dc = measure_dc();
        let of = SelectObject(dc, super::draw::fonts()[1]);
        let mut tm: TEXTMETRICW = zeroed();
        GetTextMetricsW(dc, &mut tm);
        let mut rc = RECT { left: 0, top: 0, right: width, bottom: 0 };
        let wtext = wide(body);
        DrawTextW(dc, wtext.as_ptr(), -1, &mut rc, DT_CALCRECT | DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX);
        SelectObject(dc, of);
        ((rc.bottom + tm.tmHeight - 1) / tm.tmHeight.max(1)).max(1)
    };
    LINES.with_borrow_mut(|m| {
        if m.len() > 512 {
            m.clear();
        }
        m.insert(key, lines);
    });
    lines
}

fn card_h(lines: i32, in_group: bool) -> i32 {
    let top = if in_group { 10 + TITLE_H } else { 10 + APP_H + 2 + TITLE_H };
    top + if lines > 0 { 2 + lines * LINE } else { 0 } + 10
}

fn group_open(g: u64) -> bool {
    OPEN_GROUPS.with_borrow(|s| s.contains(&g))
}

/// The list as it is now, for a flyout `w` logical px wide.
pub(super) fn layout(w: i32) -> Layout {
    let list = notif::LIST.lock().unwrap().clone().unwrap_or_default();
    let cw = w - 2 * SIDE;
    let mut slots = Vec::new();
    let mut y = 0;
    let undo_on = UNDO.with_borrow(|u| u.as_ref().is_some_and(|u| unsafe { now_ms() }.saturating_sub(u.3) < UNDO_MS));
    if undo_on {
        slots.push(Slot { item: Item::Undo, y, h: UNDO_H, note: Note::default(), group: 0, count: 0, in_group: false, lines: 0, more: false });
        y += UNDO_H + GAP;
    }
    let card = |n: &Note, y: i32, g: u64, count: usize, in_group: bool| {
        let all = text_lines(n, cw);
        let open = OPEN_TEXT.with_borrow(|s| s.contains(&n.id));
        let lines = all.min(if open { UNFOLDED } else { FOLDED });
        Slot { item: Item::Note(n.id), y, h: card_h(lines, in_group), note: n.clone(), group: g, count, in_group, lines, more: all > FOLDED }
    };
    for g in notif::groups(&list) {
        let gk = notif::key_hash(&g.key);
        if g.notes.len() == 1 {
            let s = card(&g.notes[0], y, gk, 1, false);
            y += s.h + GAP;
            slots.push(s);
        } else if !group_open(gk) {
            let mut s = card(&g.notes[0], y, gk, g.notes.len(), false);
            s.item = Item::Stack(gk);
            s.h += LAYERS;
            y += s.h + GAP;
            slots.push(s);
        } else {
            slots.push(Slot { item: Item::Head(gk), y, h: GHEAD_H, note: g.notes[0].clone(), group: gk, count: g.notes.len(), in_group: false, lines: 0, more: false });
            y += GHEAD_H + 2;
            for n in &g.notes {
                let s = card(n, y, gk, g.notes.len(), true);
                y += s.h + IN_GAP;
                slots.push(s);
            }
            y += GAP - IN_GAP;
        }
    }
    Layout { slots, content: (y - GAP).max(0) }
}

fn max_scroll(l: &Layout) -> i32 {
    let (vt, vb) = view();
    (l.content - (vb - vt)).max(0)
}

fn scroll_by(dy: i32, w: i32) {
    let max = max_scroll(&layout(w));
    SCROLL.set((SCROLL.get() + dy).clamp(0, max));
}

/// Brings `item` into the list's window.
fn reveal(item: Item, w: i32) {
    let l = layout(w);
    let Some(s) = l.slots.iter().find(|s| s.item == item) else { return };
    let (vt, vb) = view();
    let vh = vb - vt;
    let sy = SCROLL.get();
    let ny = if s.y < sy { s.y } else if s.y + s.h > sy + vh { s.y + s.h - vh } else { sy };
    SCROLL.set(ny.clamp(0, max_scroll(&l)));
}

// ---------- where things are (client px) ----------

/// A card's place on screen at content y `y` (logical), or None when it is out of the list's window.
fn place(y: f32, h: i32, w: i32) -> RECT {
    let (vt, _) = view();
    let top = vt as f32 + y - SCROLL.get() as f32;
    RECT { left: sc(SIDE), top: (top * SCALE.get()) as i32, right: sc(w - SIDE), bottom: ((top + h as f32) * SCALE.get()) as i32 }
}

fn view_px() -> RECT {
    let (vt, vb) = view();
    r(0, vt, 1000, vb)
}

/// The × of a card or stack at `rc` (px).
fn x_box(rc: RECT) -> RECT {
    RECT { left: rc.right - sc(PAD + 22), top: rc.top + sc(7), right: rc.right - sc(PAD - 4), bottom: rc.top + sc(31) }
}

/// The ˅ / ˄ of a card at `rc` with text.
fn more_box(rc: RECT, s: &Slot) -> RECT {
    let b = rc.bottom - sc(if matches!(s.item, Item::Stack(_)) { LAYERS } else { 0 });
    RECT { left: rc.right - sc(PAD + 24), top: b - sc(26), right: rc.right - sc(PAD - 6), bottom: b - sc(2) }
}

/// An open group's "Show less" and ×.
fn head_boxes(rc: RECT) -> (RECT, RECT) {
    let x = RECT { left: rc.right - sc(30), top: rc.top + sc(3), right: rc.right - sc(4), bottom: rc.bottom - sc(3) };
    let less = RECT { left: x.left - sc(96), right: x.left - sc(4), ..x };
    (less, x)
}

fn undo_box(rc: RECT) -> RECT {
    RECT { left: rc.right - sc(76), top: rc.top + sc(8), right: rc.right - sc(10), bottom: rc.bottom - sc(8) }
}

fn clear_box(w: i32) -> RECT {
    let t = notes_top();
    r(w - 110, t + 6, w - 16, t + 34)
}

fn thumb_box(l: &Layout, w: i32) -> Option<RECT> {
    let (vt, vb) = view();
    let vh = vb - vt;
    if l.content <= vh {
        return None;
    }
    let th = (vh * vh / l.content).max(28);
    let top = vt + (vh - th) * SCROLL.get() / (l.content - vh).max(1);
    Some(r(w - 9, top, w - 4, top + th))
}

fn allow_box(w: i32) -> RECT {
    let (vt, _) = view();
    r(w / 2 - 90, vt + 104, w / 2 + 90, vt + 136)
}

/// What can be clicked in the list, topmost last.
pub(super) fn rects(w: i32) -> Vec<(RECT, Act)> {
    let mut v = Vec::new();
    let l = layout(w);
    let vp = view_px();
    if !l.slots.iter().all(|s| s.item == Item::Undo) {
        v.push((clear_box(w), Act::NoteClear));
    }
    let clip = |rc: RECT| RECT { top: rc.top.max(vp.top), bottom: rc.bottom.min(vp.bottom), ..rc };
    let inside = |rc: &RECT| rc.bottom > vp.top && rc.top < vp.bottom;
    for s in &l.slots {
        let rc = place(s.y as f32, s.h, w);
        if !inside(&rc) {
            continue;
        }
        match s.item {
            Item::Note(id) => {
                v.push((clip(rc), Act::NoteOpen(id)));
                if s.more {
                    v.push((clip(more_box(rc, s)), Act::NoteText(id)));
                }
                v.push((clip(x_box(rc)), Act::Note(id)));
            }
            Item::Stack(g) => {
                v.push((clip(rc), Act::NoteGroup(g)));
                v.push((clip(x_box(rc)), Act::NoteGroupClear(g)));
            }
            Item::Head(g) => {
                let (less, x) = head_boxes(rc);
                v.push((clip(rc), Act::NoteGroup(g)));
                v.push((clip(less), Act::NoteGroup(g)));
                v.push((clip(x), Act::NoteGroupClear(g)));
            }
            Item::Undo => v.push((clip(undo_box(rc)), Act::NoteUndo)),
        }
    }
    if let Some(t) = thumb_box(&l, w) {
        v.push((RECT { left: t.left - sc(5), right: t.right + sc(3), ..t }, Act::NoteThumb));
    }
    if notif::LIST.lock().unwrap().is_none() && notif::DENIED.load(Relaxed) {
        v.push((allow_box(w), Act::Settings("ms-settings:privacy-notifications")));
    }
    v.extend(menu_rects());
    v
}

// ---------- motion ----------

/// Where `item` is drawn this frame (content px), gliding from where it was when its place changed; appearing items
/// rise in. With animations off: where it is.
fn glide(item: Item, to: f32, anim: bool, now: u64) -> (f32, f32) {
    if !anim {
        return (to, 1.0);
    }
    POS.with_borrow_mut(|m| {
        let e = *m.entry(item).or_insert(if SEEDED.get() { (to + 10.0, to, now, true) } else { (to, to, 0, false) });
        let p = ((now.saturating_sub(e.2)) as f32 / GLIDE_MS).min(1.0);
        let cur = e.0 + (e.1 - e.0) * ease_out(p);
        let e = if (e.1 - to).abs() > 0.5 {
            let n = (cur, to, now, false);
            m.insert(item, n);
            n
        } else {
            e
        };
        let p = ((now.saturating_sub(e.2)) as f32 / GLIDE_MS).min(1.0);
        if p < 1.0 {
            BUSY.set(true);
        }
        (e.0 + (e.1 - e.0) * ease_out(p), if e.3 { p } else { 1.0 })
    })
}

/// Cards that leave: drawn where they were, sliding right and fading, for a moment.
fn leave(slots: Vec<(Slot, f32)>) {
    if !animations_on() {
        return;
    }
    let now = unsafe { now_ms() };
    LEAVING.with_borrow_mut(|v| {
        for (i, (slot, y)) in slots.into_iter().enumerate() {
            v.push(Leaving { slot, y, t0: now + 30 * i as u64 });
        }
    });
}

/// The slots of `items` where they are drawn now.
fn drawn(items: &[Item], w: i32) -> Vec<(Slot, f32)> {
    let l = layout(w);
    l.slots.into_iter().filter(|s| items.contains(&s.item)).map(|s| {
        let y = POS.with_borrow(|m| m.get(&s.item).map(|e| e.1)).unwrap_or(s.y as f32);
        (s, y)
    }).collect()
}

// ---------- drawing ----------

/// A hover's fade (in at once, out slowly), asking for frames while it moves.
unsafe fn hov(key: i32, on: bool, anim: bool) -> f32 {
    let v = hover_t(key, on, anim);
    if v > 0.0 && v < 1.0 {
        BUSY.set(true);
    }
    v
}

/// A colour faded `a` (0..1) of the way in from the panel's background.
fn fade(c: u32, a: f32) -> u32 {
    mix(pal().bg, c, a)
}

/// The app's icon: its own (by app id), else a round letter in a colour of its own.
unsafe fn app_icon(dc: HDC, n: &Note, x: i32, y: i32, s: i32, a: f32, f_label: HFONT) {
    if a > 0.5 && !n.aumid.is_empty() {
        let mut key = wide(&format!(r"shell:AppsFolder\{}", n.aumid));
        key.extend([1u16, 'N' as u16]); // a size of its own: Start's icon of the same app stays as it is
        let ic = cached_icon(&key, sc(24));
        if !ic.is_null() {
            draw_icon(dc, ic, x, y, s);
            return;
        }
    }
    const HUES: [u32; 6] = [0x00D7_8F3A, 0x0039_A0E8, 0x0060_B84A, 0x00C0_5CC9, 0x0035_6CD9, 0x009A_9A2E];
    let c = HUES[(notif::key_hash(n.key()) % HUES.len() as u64) as usize];
    fill(dc, RECT { left: x, top: y, right: x + s, bottom: y + s }, fade(c, a), s);
    let letter: String = n.app.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "•".into());
    SelectObject(dc, f_label);
    text(dc, &letter, RECT { left: x, top: y, right: x + s, bottom: y + s }, fade(0xFF_FF_FF, a), DT_CENTER);
}

/// Text in several lines (word-wrapped, the last one ending in … when cut).
unsafe fn text_wrap(dc: HDC, s: &str, mut rc: RECT, c: u32) {
    SetTextColor(dc, c);
    let w = wide(s);
    DrawTextW(dc, w.as_ptr(), -1, &mut rc, DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS | DT_NOPREFIX);
}

/// Width of `s` in the font selected into `dc`, px.
unsafe fn width_of(dc: HDC, s: &str) -> i32 {
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut sz: SIZE = zeroed();
    GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut sz);
    sz.cx
}

struct Fonts {
    txt: HFONT,
    small: HFONT,
    semi: HFONT,
    label: HFONT,
    tiny: HFONT,
    glyph: HFONT,
    gs: HFONT,
}

/// One card (or a stack's top card) at `rc` (px): faded in `a`, hovered `hot`, `x_t` the × showing.
unsafe fn draw_card(dc: HDC, s: &Slot, rc: RECT, a: f32, hot: f32, x_t: f32, focus: bool, f: &Fonts, now: Now) {
    let card = card();
    let base = mix(card, pal().text, 0.05 * hot);
    let stack = matches!(s.item, Item::Stack(_));
    let body = RECT { bottom: rc.bottom - if stack { sc(LAYERS) } else { 0 }, ..rc };
    if stack {
        // two layers peek out under the top card: there are more
        let l2 = RECT { left: rc.left + sc(16), top: body.bottom - sc(10), right: rc.right - sc(16), bottom: rc.bottom };
        let l1 = RECT { left: rc.left + sc(8), top: body.bottom - sc(10), right: rc.right - sc(8), bottom: rc.bottom - sc(6) };
        surface(dc, l2, fade(mix(card, pal().bg, 0.4), a), sc(10));
        surface(dc, l1, fade(mix(card, pal().bg, 0.2), a), sc(10));
    }
    if focus {
        fill(dc, RECT { left: body.left - sc(2), top: body.top - sc(2), right: body.right + sc(2), bottom: body.bottom + sc(2) }, fade(pal().accent, a), sc(14));
    }
    surface(dc, body, fade(base, a), sc(12));
    let (title, body_text) = shown(&s.note);
    let (l, r_) = (body.left + sc(PAD), body.right - sc(PAD));
    let mut y = body.top + sc(10);
    let when = notif::ago(s.note.at, now);
    let x_room = sc(26); // the × or the time at the right
    if !s.in_group {
        app_icon(dc, &s.note, l, y + sc(1), sc(16), a, f.label);
        SelectObject(dc, f.label);
        let name = if s.note.app.is_empty() { t!("Приложение", "App", ja: "アプリ", zh: "应用") } else { s.note.app.as_str() };
        let nx = l + sc(24);
        let room = r_ - x_room - nx;
        let nw = width_of(dc, name).min(room);
        text(dc, name, RECT { left: nx, top: y, right: nx + nw, bottom: y + sc(APP_H) }, fade(pal().text, a), DT_LEFT);
        let mut tx = nx + nw;
        if stack {
            // how many: a chip by the name
            let label = s.count.to_string();
            SelectObject(dc, f.tiny);
            let cw = width_of(dc, &label) + sc(10);
            let chip = RECT { left: tx + sc(6), top: y + sc(2), right: tx + sc(6) + cw, bottom: y + sc(APP_H - 2) };
            fill(dc, chip, fade(mix(card, pal().accent, 0.28), a), sc(8));
            text(dc, &label, chip, fade(pal().text, a), DT_CENTER);
            tx = chip.right;
        }
        if !when.is_empty() && x_t < 0.99 {
            SelectObject(dc, f.small);
            text(dc, &format!("· {when}"), RECT { left: tx + sc(6), top: y, right: r_ - x_room, bottom: y + sc(APP_H) }, fade(mix(pal().dim, base, x_t), a), DT_LEFT);
        }
        y += sc(APP_H + 2);
    }
    // in an open group the time sits at the right of the title, as wide as it needs
    SelectObject(dc, f.small);
    let when_w = if s.in_group && !when.is_empty() { width_of(dc, &when) + sc(8) } else { 0 };
    SelectObject(dc, f.semi);
    let tr = RECT { left: l, top: y, right: r_ - when_w.max(if s.in_group { x_room } else { 0 }), bottom: y + sc(TITLE_H) };
    text(dc, title, tr, fade(pal().text, a), DT_LEFT);
    if when_w > 0 && x_t < 0.99 {
        SelectObject(dc, f.small);
        text(dc, &when, RECT { left: r_ - when_w, top: y, right: r_, bottom: y + sc(TITLE_H) }, fade(mix(pal().dim, base, x_t), a), DT_RIGHT); // fades into the card as the × comes
    }
    y += sc(TITLE_H);
    if s.lines > 0 {
        SelectObject(dc, f.small);
        let right = if s.more { r_ - sc(22) } else { r_ };
        text_wrap(dc, body_text, RECT { left: l, top: y + sc(2), right, bottom: y + sc(2 + s.lines * LINE) + sc(2) }, fade(pal().dim, a));
    }
    if s.more && matches!(s.item, Item::Note(_)) {
        let open = OPEN_TEXT.with_borrow(|o| o.contains(&s.note.id));
        SelectObject(dc, f.gs);
        text(dc, if open { "\u{E70E}" } else { "\u{E70D}" }, more_box(rc, s), fade(pal().dim, a), DT_CENTER);
    }
    if x_t > 0.01 {
        let xb = x_box(rc);
        fill(dc, xb, fade(mix(base, pal().text, 0.08), a * x_t), sc(12));
        SelectObject(dc, f.gs);
        text(dc, "\u{E711}", xb, fade(mix(base, pal().text, x_t), a), DT_CENTER);
    }
}

unsafe fn draw_head(dc: HDC, s: &Slot, rc: RECT, a: f32, over: Option<Act>, focus: bool, f: &Fonts) {
    let card = card();
    let (less, x) = head_boxes(rc);
    if focus {
        fill(dc, rc, fade(mix(pal().bg, pal().accent, 0.18), a), sc(10));
    }
    app_icon(dc, &s.note, rc.left + sc(4), (rc.top + rc.bottom) / 2 - sc(8), sc(16), a, f.label);
    SelectObject(dc, f.label);
    let name = if s.note.app.is_empty() { t!("Приложение", "App", ja: "アプリ", zh: "应用") } else { s.note.app.as_str() };
    text(dc, &format!("{name}  ·  {}", s.count), RECT { left: rc.left + sc(28), right: less.left - sc(4), ..rc }, fade(pal().text, a), DT_LEFT);
    let hot_less = over == Some(Act::NoteGroup(s.group));
    glow(dc, HK_NOTE_G + (s.group % 400_000) as i32, hot_less, less, pal().bg, mix(pal().bg, pal().text, 0.08), sc(8));
    SelectObject(dc, f.small);
    text(dc, &format!("{} \u{2303}", t!("Свернуть", "Show less", ja: "折りたたむ", pt: "Mostrar menos", zh: "收起", es: "Ver menos", de: "Weniger", fr: "Réduire", tr: "Daha az", tw: "收合")), less, fade(pal().dim, a), DT_CENTER);
    let hot_x = over == Some(Act::NoteGroupClear(s.group));
    glow(dc, HK_NOTE_G + 400_000 + (s.group % 400_000) as i32, hot_x, x, pal().bg, mix(card, pal().text, 0.1), sc(12));
    SelectObject(dc, f.gs);
    text(dc, "\u{E711}", x, fade(pal().dim, a), DT_CENTER);
}

/// The list under the reminders: its header, the cards, the scrollbar, the empty and no-access states, and its menu.
pub(super) unsafe fn paint(dc: HDC, w: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_semi: HFONT, f_gs: HFONT, f_label: HFONT) {
    let f = Fonts { txt: f_txt, small: f_small, semi: f_semi, label: f_label, tiny: super::draw::fonts()[9], glyph: f_glyph, gs: f_gs };
    let over = OVER.get();
    let top = notes_top();
    let now_t = now_ms();
    let anim = animations_on();
    let list = notif::LIST.lock().unwrap().clone();
    let count = list.as_ref().map_or(0, Vec::len);
    // header: the title, how many, Clear all
    fill(dc, r(16, top - 2, w - 16, top - 1), pal().line, 0);
    SelectObject(dc, f.semi);
    let title = t!("Уведомления", "Notifications", ja: "通知", pt: "Notificações", zh: "通知", es: "Notificaciones", de: "Benachrichtigungen", tr: "Bildirimler", tw: "通知", ko: "알림");
    let tw = width_of(dc, title);
    text(dc, title, r(20, top + 6, w - 120, top + 34), pal().text, DT_LEFT);
    if count > 0 {
        SelectObject(dc, f.label);
        let label = count.to_string();
        let cw = width_of(dc, &label) + sc(12);
        let chip = RECT { left: sc(20) + tw + sc(8), top: sc(top + 11), right: sc(20) + tw + sc(8) + cw, bottom: sc(top + 29) };
        fill(dc, chip, mix(card(), pal().accent, 0.25), sc(9));
        text(dc, &label, chip, pal().text, DT_CENTER);
        let clear = clear_box(w);
        glow(dc, clear.top * 4096 + clear.left + 1_000_000, over == Some(Act::NoteClear), clear, pal().bg, pal().hover, sc(8));
        SelectObject(dc, f.small);
        text(dc, t!("Очистить", "Clear all", ja: "すべて消去", pt: "Limpar tudo", zh: "全部清除", es: "Borrar todo", de: "Alle löschen", fr: "Tout effacer", tr: "Hepsini temizle", tw: "全部清除"), clear, pal().dim, DT_CENTER);
    }
    let l = layout(w);
    let vp = view_px();
    let saved = SaveDC(dc);
    IntersectClipRect(dc, 0, vp.top, sc(w), vp.bottom);
    let local = winrust_common::search::now_local();
    let focus = FOCUS.get();
    // the cards, each where it glides to
    let mut keep: HashSet<Item> = HashSet::new();
    for s in &l.slots {
        keep.insert(s.item);
        let (y, a) = glide(s.item, s.y as f32, anim, now_t);
        let rc = place(y, s.h, w);
        if rc.bottom < vp.top || rc.top > vp.bottom {
            continue;
        }
        match s.item {
            Item::Note(id) => {
                let on = matches!(over, Some(Act::NoteOpen(i) | Act::Note(i) | Act::NoteText(i)) if i == id);
                let hot = hov(HK_NOTE + (id % 500_000) as i32, on, anim);
                let x_t = hov(HK_NOTE + 500_000 + (id % 500_000) as i32, on || focus == Some(s.item), anim);
                draw_card(dc, s, rc, a, hot, x_t, focus == Some(s.item), &f, local);
            }
            Item::Stack(g) => {
                let on = matches!(over, Some(Act::NoteGroup(i) | Act::NoteGroupClear(i)) if i == g);
                let hot = hov(HK_NOTE_G + (g % 400_000) as i32, on, anim);
                let x_t = hov(HK_NOTE_G + 400_000 + (g % 400_000) as i32, on || focus == Some(s.item), anim);
                draw_card(dc, s, rc, a, hot, x_t, focus == Some(s.item), &f, local);
            }
            Item::Head(_) => draw_head(dc, s, rc, a, over, focus == Some(s.item), &f),
            Item::Undo => {
                surface(dc, rc, mix(card(), pal().accent, 0.12), sc(12));
                SelectObject(dc, f.small);
                let app = UNDO.with_borrow(|u| u.as_ref().map(|u| u.1.clone())).unwrap_or_default();
                text(dc, &tf!("Уведомления {0} выключены", "Notifications from {0} are off", ja: "{0} の通知をオフにしました", pt: "Notificações de {0} desativadas", zh: "已关闭 {0} 的通知", es: "Notificaciones de {0} desactivadas", de: "Benachrichtigungen von {0} sind aus", fr: "Notifications de {0} désactivées", tr: "{0} bildirimleri kapalı", tw: "已關閉 {0} 的通知", app), RECT { left: rc.left + sc(PAD), right: rc.right - sc(84), ..rc }, pal().text, DT_LEFT);
                let ub = undo_box(rc);
                fill(dc, ub, pal().accent, sc(10));
                glow(dc, HK_NOTE_G + 999_000, over == Some(Act::NoteUndo), ub, pal().accent, mix(pal().accent, pal().text, 0.25), sc(10));
                SelectObject(dc, f.label);
                text(dc, t!("Вернуть", "Undo", ja: "元に戻す", pt: "Desfazer", zh: "撤销", es: "Deshacer", de: "Rückgängig", fr: "Annuler", tr: "Geri al", tw: "復原"), ub, pal().bg, DT_CENTER);
            }
        }
    }
    POS.with_borrow_mut(|m| m.retain(|k, _| keep.contains(k)));
    SEEDED.set(true);
    // the dismissed ones, sliding away
    LEAVING.with_borrow_mut(|v| {
        v.retain(|lv| now_t < lv.t0 || (now_t - lv.t0) as f32 <= LEAVE_MS);
        for lv in v.iter() {
            let p = if now_t < lv.t0 { 0.0 } else { (now_t - lv.t0) as f32 / LEAVE_MS };
            let e = ease(p.min(1.0));
            let mut rc = place(lv.y, lv.slot.h, w);
            let dx = (sc(28) as f32 * e) as i32;
            rc.left += dx;
            rc.right += dx;
            if matches!(lv.slot.item, Item::Head(_)) {
                draw_head(dc, &lv.slot, rc, 1.0 - e, None, false, &f);
            } else {
                draw_card(dc, &lv.slot, rc, 1.0 - e, 0.0, 0.0, false, &f, local);
            }
        }
        if !v.is_empty() {
            BUSY.set(true);
        }
    });
    RestoreDC(dc, saved);
    // the scrollbar: a thin thumb on the right, only when the list is taller than its window
    if let Some(t) = thumb_box(&l, w) {
        let held = THUMB.get().is_some() || over == Some(Act::NoteThumb);
        fill(dc, t, mix(pal().bg, pal().text, if held { 0.45 } else { 0.22 }), sc(3));
    }
    // nothing to list
    let leaving = LEAVING.with_borrow(|v| !v.is_empty());
    if l.slots.is_empty() && !leaving {
        let (vt, _) = view();
        let circle = r(w / 2 - 22, vt + 14, w / 2 + 22, vt + 58);
        fill(dc, circle, mix(card(), pal().text, 0.06), sc(44));
        SelectObject(dc, f.glyph);
        match &list {
            Some(_) => {
                text(dc, "\u{EA8F}", circle, pal().dim, DT_CENTER); // a bell
                SelectObject(dc, f.semi);
                text(dc, t!("Новых уведомлений нет", "You're all caught up", ja: "新しい通知はありません", pt: "Tudo em dia", zh: "没有新通知", es: "Estás al día", de: "Alles erledigt", fr: "Vous êtes à jour", tr: "Yeni bildirim yok", tw: "沒有新通知"), r(16, vt + 66, w - 16, vt + 88), pal().text, DT_CENTER);
                SelectObject(dc, f.small);
                text(dc, t!("Новые уведомления появятся здесь", "New notifications show here", ja: "新しい通知はここに表示されます", pt: "As novas notificações aparecem aqui", zh: "新通知会显示在这里", es: "Las nuevas notificaciones aparecen aquí", de: "Neue Benachrichtigungen erscheinen hier", fr: "Les nouvelles notifications s'affichent ici", tr: "Yeni bildirimler burada görünür", tw: "新通知會顯示在這裡"), r(16, vt + 88, w - 16, vt + 108), pal().dim, DT_CENTER);
            }
            None if notif::DENIED.load(Relaxed) => {
                text(dc, "\u{E72E}", circle, pal().dim, DT_CENTER); // a lock
                SelectObject(dc, f.small);
                let mut say = r(28, vt + 62, w - 28, vt + 100);
                let msg = wide(t!("Windows не даёт панели читать уведомления", "Windows doesn't share notifications with the bar", ja: "Windows がバーに通知を渡していません", pt: "O Windows não compartilha as notificações com a barra", zh: "Windows 未向任务栏提供通知", es: "Windows no comparte las notificaciones con la barra", de: "Windows gibt der Leiste keine Benachrichtigungen", fr: "Windows ne partage pas les notifications avec la barre", tr: "Windows bildirimleri çubukla paylaşmıyor", tw: "Windows 未向工作列提供通知"));
                SetTextColor(dc, pal().dim);
                DrawTextW(dc, msg.as_ptr(), -1, &mut say, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX);
                let ab = allow_box(w);
                fill(dc, ab, pal().accent, sc(10));
                glow(dc, ab.top * 4096 + ab.left + 1_000_000, over == Some(Act::Settings("ms-settings:privacy-notifications")), ab, pal().accent, mix(pal().accent, pal().text, 0.25), sc(10));
                SelectObject(dc, f.label);
                text(dc, t!("Разрешить в Параметрах", "Allow in Settings", ja: "設定で許可", pt: "Permitir nas Configurações", zh: "在设置中允许", es: "Permitir en Configuración", de: "In den Einstellungen erlauben", fr: "Autoriser dans les Paramètres", tr: "Ayarlar'da izin ver", tw: "在設定中允許"), ab, pal().bg, DT_CENTER);
            }
            None => {} // still reading
        }
    }
    paint_menu(dc, &f);
}

// ---------- the right-click menu ----------

/// The menu's rows for note `id`: (label, what) — 0 open, 1 copy, 2 dismiss, 3 dismiss the app's, 4 turn off, 5 settings.
fn menu_items(id: u32) -> Vec<(String, u8)> {
    let Some(n) = notif::find(id) else { return vec![] };
    let app = if n.app.is_empty() { t!("приложение", "the app", ja: "アプリ", zh: "应用").to_string() } else { n.app.clone() };
    let many = notif::LIST.lock().unwrap().iter().flatten().filter(|m| m.key() == n.key()).count() > 1;
    let mut v = vec![];
    if !n.aumid.is_empty() {
        v.push((tf!("Открыть {0}", "Open {0}", ja: "{0} を開く", pt: "Abrir {0}", zh: "打开 {0}", es: "Abrir {0}", de: "{0} öffnen", fr: "Ouvrir {0}", tr: "{0} uygulamasını aç", tw: "開啟 {0}", app), 0));
    }
    v.push((t!("Копировать текст", "Copy text", ja: "テキストをコピー", pt: "Copiar texto", zh: "复制文本", es: "Copiar texto", de: "Text kopieren", fr: "Copier le texte", tr: "Metni kopyala", tw: "複製文字").into(), 1));
    v.push((t!("Убрать", "Dismiss", ja: "閉じる", pt: "Dispensar", zh: "关闭", es: "Descartar", de: "Verwerfen", fr: "Ignorer", tr: "Kapat", tw: "關閉").into(), 2));
    if many {
        v.push((tf!("Убрать все от {0}", "Dismiss all from {0}", ja: "{0} の通知をすべて閉じる", pt: "Dispensar todas de {0}", zh: "关闭 {0} 的所有通知", es: "Descartar todas de {0}", de: "Alle von {0} verwerfen", fr: "Tout ignorer de {0}", tr: "{0} bildirimlerini kapat", tw: "關閉 {0} 的所有通知", app), 3));
    }
    if !n.aumid.is_empty() {
        v.push((tf!("Выключить уведомления {0}", "Turn off notifications for {0}", ja: "{0} の通知をオフにする", pt: "Desativar notificações de {0}", zh: "关闭 {0} 的通知", es: "Desactivar notificaciones de {0}", de: "Benachrichtigungen von {0} ausschalten", fr: "Désactiver les notifications de {0}", tr: "{0} bildirimlerini kapat", tw: "關閉 {0} 的通知", app), 4));
    }
    v.push((t!("Параметры уведомлений", "Notification settings", ja: "通知の設定", pt: "Configurações de notificação", zh: "通知设置", es: "Configuración de notificaciones", de: "Benachrichtigungseinstellungen", fr: "Paramètres de notification", tr: "Bildirim ayarları", tw: "通知設定").into(), 5));
    v
}

pub(super) fn menu_open() -> bool {
    MENU.with_borrow(|m| m.is_some())
}

pub(super) fn close_menu() {
    MENU.set(None);
}

/// Opens the menu of note `id` at (x, y) client px, kept inside the flyout.
pub(super) fn open_menu(id: u32, x: i32, y: i32, w: i32) {
    let rows = menu_items(id).len() as i32;
    if rows == 0 {
        return;
    }
    let (pw, ph) = (sc(w), sc(total_h()));
    let mh = sc(12 + MENU_ROW * rows);
    let x = x.min(pw - sc(MENU_W) - sc(8)).max(sc(8));
    let y = y.min(ph - mh - sc(8)).max(sc(8));
    MENU.set(Some((id, x, y, unsafe { now_ms() }, usize::MAX)));
}

/// The menu of an app's stack or open group: its newest notification's.
pub(super) fn open_menu_group(g: u64, x: i32, y: i32, w: i32) {
    let list = notif::LIST.lock().unwrap().clone().unwrap_or_default();
    if let Some(n) = notif::groups(&list).into_iter().find(|gr| notif::key_hash(&gr.key) == g).and_then(|gr| gr.notes.into_iter().next()) {
        open_menu(n.id, x, y, w);
    }
}

fn menu_rects() -> Vec<(RECT, Act)> {
    MENU.with_borrow(|m| match m {
        Some((id, x, y, ..)) => (0..menu_items(*id).len() as i32)
            .map(|j| (RECT { left: x + sc(6), top: y + sc(6 + MENU_ROW * j), right: x + sc(MENU_W - 6), bottom: y + sc(6 + MENU_ROW * (j + 1)) }, Act::NoteMenu(j as u8)))
            .collect(),
        None => vec![],
    })
}

unsafe fn paint_menu(dc: HDC, f: &Fonts) {
    let Some((id, mx, my, t0, sel)) = MENU.with_borrow(|m| *m) else { return };
    let items = menu_items(id);
    let t = ease((now_ms().saturating_sub(t0) as f32 / 150.0).min(1.0));
    if t < 1.0 {
        BUSY.set(true);
    }
    let card = card();
    let full = sc(12 + MENU_ROW * items.len() as i32);
    let mr = RECT { left: mx, top: my, right: mx + sc(MENU_W), bottom: my + (full as f32 * (0.4 + 0.6 * t)) as i32 };
    fill(dc, RECT { left: mr.left - 1, top: mr.top + sc(2), right: mr.right + 1, bottom: mr.bottom + sc(4) }, mix(pal().bg, 0, if style().light() { 0.12 } else { 0.5 }), sc(14));
    surface(dc, mr, card, sc(12));
    let over = OVER.get();
    for (j, ((ir, a), (label, what))) in menu_rects().iter().zip(&items).enumerate() {
        if ir.bottom > mr.bottom - sc(4) {
            break; // still unfolding
        }
        let danger = *what == 4;
        let lit = over == Some(*a) || sel == j;
        if lit {
            fill(dc, *ir, if danger { mix(card, BAD, 0.14) } else { mix(card, pal().text, 0.08) }, sc(8));
        }
        SelectObject(dc, f.txt);
        text(dc, label, RECT { left: ir.left + sc(12), right: ir.right - sc(8), ..*ir }, if danger { BAD } else { pal().text }, DT_LEFT);
    }
}

/// A menu row was picked. True: the flyout closes (an app opened, Settings shown).
pub(super) fn menu_pick(j: u8, w: i32) -> bool {
    let Some((id, ..)) = MENU.take() else { return false };
    let Some(&(_, what)) = menu_items(id).get(j as usize) else { return false };
    let Some(n) = notif::find(id) else { return false };
    match what {
        0 => {
            if notif::open_app(id) {
                return true;
            }
            toggle_text(id);
        }
        1 => unsafe {
            crate::hist::set_text(crate::BAR.load(Relaxed) as HWND, &n.text());
        },
        2 => dismiss(id, w),
        3 => {
            let ids: Vec<u32> = notif::LIST.lock().unwrap().iter().flatten().filter(|m| m.key() == n.key()).map(|m| m.id).collect();
            dismiss_ids(ids, w);
        }
        4 => {
            if let Some(was) = notif::turn_off(&n.aumid) {
                UNDO.set(Some((n.aumid.clone(), n.app.clone(), was, unsafe { now_ms() })));
                SCROLL.set(0); // the Undo line is at the top
            }
        }
        _ => unsafe {
            open(&wide("ms-settings:notifications"));
            return true;
        },
    }
    false
}

// ---------- what the list does ----------

/// The Undo line: the app's notifications back on.
pub(super) fn undo() {
    if let Some((aumid, _, was, _)) = UNDO.take() {
        notif::undo_turn_off(&aumid, was);
    }
}

pub(super) fn toggle_text(id: u32) {
    OPEN_TEXT.with_borrow_mut(|s| {
        if !s.remove(&id) {
            s.insert(id);
        }
    });
}

pub(super) fn toggle_group(g: u64, w: i32) {
    let open = OPEN_GROUPS.with_borrow_mut(|s| {
        if s.remove(&g) {
            false
        } else {
            s.insert(g);
            true
        }
    });
    let f = FOCUS.get();
    if matches!(f, Some(Item::Stack(x) | Item::Head(x)) if x == g) {
        FOCUS.set(Some(if open { Item::Head(g) } else { Item::Stack(g) }));
    }
    reveal(if open { Item::Head(g) } else { Item::Stack(g) }, w);
}

fn dismiss_ids(ids: Vec<u32>, w: i32) {
    let items: Vec<Item> = ids.iter().map(|&i| Item::Note(i)).collect();
    let mut gone = drawn(&items, w);
    // a closed stack: its top card leaves for all of them
    let l = layout(w);
    for s in &l.slots {
        if let Item::Stack(g) = s.item && notif::groups(&notif::LIST.lock().unwrap().clone().unwrap_or_default()).iter().any(|gr| notif::key_hash(&gr.key) == g && gr.notes.iter().all(|n| ids.contains(&n.id))) {
            let y = POS.with_borrow(|m| m.get(&s.item).map(|e| e.1)).unwrap_or(s.y as f32);
            gone.push((s.clone(), y));
        }
        if let Item::Head(g) = s.item && s.group == g && l.slots.iter().filter(|c| c.group == g && matches!(c.item, Item::Note(_))).all(|c| ids.contains(&c.note.id)) {
            let y = POS.with_borrow(|m| m.get(&s.item).map(|e| e.1)).unwrap_or(s.y as f32);
            gone.push((s.clone(), y));
        }
    }
    gone.sort_by(|a, b| a.1.total_cmp(&b.1));
    leave(gone);
    if let Some(f) = FOCUS.get() {
        // the keys move on to what comes next
        let order: Vec<Item> = l.slots.iter().map(|s| s.item).collect();
        if let Some(i) = order.iter().position(|&x| x == f) {
            let gone_now = |x: &Item| match x {
                Item::Note(id) => ids.contains(id),
                _ => false,
            };
            if gone_now(&f) || matches!(f, Item::Stack(_)) {
                FOCUS.set(order.iter().skip(i + 1).find(|x| !gone_now(x)).or_else(|| order[..i].iter().rev().find(|x| !gone_now(x))).copied());
            }
        }
    }
    notif::dismiss_many(ids);
    let max = max_scroll(&layout(w));
    SCROLL.set(SCROLL.get().min(max));
}

pub(super) fn dismiss(id: u32, w: i32) {
    dismiss_ids(vec![id], w);
}

pub(super) fn clear_group(g: u64, w: i32) {
    let ids: Vec<u32> = notif::groups(&notif::LIST.lock().unwrap().clone().unwrap_or_default()).into_iter().filter(|gr| notif::key_hash(&gr.key) == g).flat_map(|gr| gr.notes.into_iter().map(|n| n.id)).collect();
    OPEN_GROUPS.with_borrow_mut(|s| s.remove(&g));
    dismiss_ids(ids, w);
}

pub(super) fn clear_all(w: i32) {
    let l = layout(w);
    let (vt, vb) = view();
    let sy = SCROLL.get();
    // the ones in view leave one after another, top first
    let gone: Vec<(Slot, f32)> = l.slots.into_iter().filter(|s| s.item != Item::Undo && s.y + s.h > sy && s.y < sy + (vb - vt)).map(|s| {
        let y = POS.with_borrow(|m| m.get(&s.item).map(|e| e.1)).unwrap_or(s.y as f32);
        (s, y)
    }).collect();
    leave(gone);
    FOCUS.set(None);
    SCROLL.set(0);
    notif::clear();
}

// ---------- scrolling ----------

/// The wheel over the list (`pt` client px). True when it scrolled.
pub(super) fn wheel(up: bool, pt: (i32, i32), w: i32) -> bool {
    let vp = view_px();
    if pt.1 < vp.top || pt.1 >= vp.bottom {
        return false;
    }
    let before = SCROLL.get();
    scroll_by(if up { -56 } else { 56 }, w);
    SCROLL.get() != before
}

pub(super) fn thumb_down(y: i32) {
    THUMB.set(Some((y, SCROLL.get())));
}

pub(super) fn thumb_held() -> bool {
    THUMB.get().is_some()
}

pub(super) fn thumb_move(y: i32, w: i32) {
    let Some((y0, s0)) = THUMB.get() else { return };
    let l = layout(w);
    let (vt, vb) = view();
    let vh = vb - vt;
    let th = (vh * vh / l.content.max(1)).max(28);
    let track = (vh - th).max(1);
    let dy = ((y - y0) as f32 / SCALE.get()) as i32;
    SCROLL.set((s0 + dy * (l.content - vh).max(0) / track).clamp(0, max_scroll(&l)));
}

pub(super) fn thumb_up() {
    THUMB.set(None);
}

// ---------- keys ----------

/// The next WM_CHAR belongs to a key the list took (Enter, Esc): not typing for the reminder.
pub(super) fn skip_char() -> bool {
    SKIP_CHAR.replace(false)
}

/// Typing goes to the reminder field: the list lets go of the keys.
pub(super) fn blur() {
    FOCUS.set(None);
}

fn act_on(item: Item, w: i32) -> bool {
    match item {
        Item::Note(id) => {
            if notif::open_app(id) {
                return true;
            }
            toggle_text(id);
        }
        Item::Stack(g) | Item::Head(g) => toggle_group(g, w),
        Item::Undo => undo(),
    }
    false
}

/// A key while the clock's flyout is open. Some(close the flyout): the list took it.
pub(super) fn key(vk: u16, w: i32) -> Option<bool> {
    if let Some((id, x, y, t0, sel)) = MENU.with_borrow(|m| *m) {
        let n = menu_items(id).len();
        match vk {
            VK_DOWN | VK_UP if n > 0 => {
                let next = match (sel, vk) {
                    (usize::MAX, VK_DOWN) => 0,
                    (usize::MAX, _) => n - 1,
                    (s, VK_DOWN) => (s + 1) % n,
                    (s, _) => (s + n - 1) % n,
                };
                MENU.set(Some((id, x, y, t0, next)));
            }
            VK_RETURN if sel < n => {
                SKIP_CHAR.set(true);
                return Some(menu_pick(sel as u8, w));
            }
            VK_ESCAPE => {
                SKIP_CHAR.set(true);
                MENU.set(None);
            }
            _ => return None,
        }
        return Some(false);
    }
    let order: Vec<Item> = layout(w).slots.iter().map(|s| s.item).filter(|i| *i != Item::Undo).collect();
    let focus = FOCUS.get().filter(|f| order.contains(f));
    let typed = REM_TEXT.with_borrow(|t| !t.is_empty());
    match (vk, focus) {
        (VK_DOWN, None) if !order.is_empty() && !typed => FOCUS.set(Some(order[0])),
        (VK_DOWN, Some(f)) => {
            let i = order.iter().position(|&x| x == f).unwrap_or(0);
            FOCUS.set(Some(order[(i + 1).min(order.len() - 1)]));
        }
        (VK_UP, Some(f)) => {
            let i = order.iter().position(|&x| x == f).unwrap_or(0);
            FOCUS.set(if i == 0 { None } else { Some(order[i - 1]) }); // above the first: back to the reminder field
        }
        (VK_RETURN, Some(f)) => {
            SKIP_CHAR.set(true);
            return Some(act_on(f, w));
        }
        (VK_DELETE, Some(f)) => match f {
            Item::Note(id) => dismiss(id, w),
            Item::Stack(g) | Item::Head(g) => clear_group(g, w),
            Item::Undo => {}
        },
        (VK_RIGHT, Some(f)) => match f {
            Item::Stack(g) => toggle_group(g, w),
            Item::Note(id) if !OPEN_TEXT.with_borrow(|s| s.contains(&id)) => toggle_text(id),
            _ => {}
        },
        (VK_LEFT, Some(f)) => match f {
            Item::Head(g) => toggle_group(g, w),
            Item::Note(id) if OPEN_TEXT.with_borrow(|s| s.contains(&id)) => toggle_text(id),
            Item::Note(_) => {
                // a card of an open group: back to its header
                let g = layout(w).slots.iter().find(|s| Some(s.item) == focus).filter(|s| s.in_group).map(|s| s.group);
                if let Some(g) = g {
                    FOCUS.set(Some(Item::Head(g)));
                }
            }
            _ => {}
        },
        (VK_ESCAPE, Some(_)) => {
            SKIP_CHAR.set(true);
            FOCUS.set(None);
        }
        _ => return None,
    }
    if let Some(f) = FOCUS.get() {
        reveal(f, w);
    }
    Some(false)
}

/// Shift+F10 or the menu key: the menu of the card the keys are on.
pub(super) fn menu_for_focus(w: i32) -> bool {
    let l = layout(w);
    let Some(s) = l.slots.iter().find(|s| Some(s.item) == FOCUS.get()) else { return false };
    if !matches!(s.item, Item::Note(_) | Item::Stack(_)) {
        return false;
    }
    let y = POS.with_borrow(|m| m.get(&s.item).map(|e| e.1)).unwrap_or(s.y as f32);
    let rc = place(y, s.h, w);
    open_menu(s.note.id, rc.left + sc(40), rc.top + sc(28), w);
    MENU.with_borrow_mut(|m| {
        if let Some(m) = m.as_mut() {
            m.4 = 0; // from the keyboard: the first row is lit
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: u32, app: &str, body: &str) -> Note {
        Note { id, app: app.into(), aumid: format!("Co.{app}"), title: format!("Title {id}"), body: body.into(), at: 1_797_768_000 - id as u64 * 60 }
    }

    /// The list is one for the whole process: the tests that set it take turns.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// The list for these notifications, with nothing open (and the measuring of text left to the real DC).
    fn with_list<T>(v: Vec<Note>, f: impl FnOnce() -> T) -> T {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        *notif::LIST.lock().unwrap() = Some(v);
        OPEN_GROUPS.with_borrow_mut(HashSet::clear);
        OPEN_TEXT.with_borrow_mut(HashSet::clear);
        UNDO.set(None);
        MENU.set(None);
        FOCUS.set(None);
        SCROLL.set(0);
        TOTAL.set(CAL_H + 84 + HEAD_H + 300 + 8);
        let out = f();
        *notif::LIST.lock().unwrap() = None;
        out
    }

    #[test]
    fn single_cards_stacks_and_open_groups() {
        let v = vec![note(1, "Mail", "a"), note(2, "Teams", ""), note(3, "Mail", "b"), note(4, "Mail", "c")];
        with_list(v, || {
            let l = layout(330);
            let items: Vec<Item> = l.slots.iter().map(|s| s.item).collect();
            let mail = notif::key_hash("Co.Mail");
            assert_eq!(items, [Item::Stack(mail), Item::Note(2)], "three from Mail stack up, Teams' one is a card");
            assert_eq!(l.slots[0].count, 3);
            assert_eq!(l.slots[0].note.id, 1, "the stack shows the newest");
            OPEN_GROUPS.with_borrow_mut(|s| s.insert(mail));
            let l = layout(330);
            let items: Vec<Item> = l.slots.iter().map(|s| s.item).collect();
            assert_eq!(items, [Item::Head(mail), Item::Note(1), Item::Note(3), Item::Note(4), Item::Note(2)]);
            assert!(l.slots[1].in_group && !l.slots[4].in_group);
            // they follow each other without overlapping
            for p in l.slots.windows(2) {
                assert!(p[1].y >= p[0].y + p[0].h, "{:?}", p);
            }
            assert_eq!(l.content, l.slots.last().map(|s| s.y + s.h).unwrap());
        });
    }

    #[test]
    fn clicks_land_on_what_is_drawn() {
        let v = (1..=12).map(|i| note(i, &format!("App{}", i % 5), "some text that is long enough to wrap over more than two lines of a card in the flyout, so the card shows its ˅ button")).collect();
        with_list(v, || {
            let w = 330;
            let rs = rects(w);
            let vp = view_px();
            // every card's click area is inside the list's window
            for (rc, a) in &rs {
                if matches!(a, Act::NoteOpen(_) | Act::NoteGroup(_)) {
                    assert!(rc.top >= vp.top && rc.bottom <= vp.bottom, "{:?} inside {:?}", (rc.top, rc.bottom), (vp.top, vp.bottom));
                }
            }
            // the first card's × is found before its card (later is on top)
            let l = layout(w);
            let first = &l.slots[0];
            let rc = place(first.y as f32, first.h, w);
            let xb = x_box(rc);
            let hit = rs.iter().rev().find(|(r, _)| xb.left + 2 >= r.left && xb.left + 2 < r.right && xb.top + 2 >= r.top && xb.top + 2 < r.bottom).map(|x| x.1);
            assert!(matches!(hit, Some(Act::Note(_) | Act::NoteGroupClear(_))), "the × is on top of its card");
            // more than fits: a scrollbar to hold, and scrolling moves the cards
            assert!(rs.iter().any(|(_, a)| *a == Act::NoteThumb));
            let before = place(first.y as f32, first.h, w).top;
            scroll_by(100, w);
            assert!(place(first.y as f32, first.h, w).top < before);
            scroll_by(1_000_000, w);
            assert_eq!(SCROLL.get(), max_scroll(&layout(w)), "not past the end");
        });
    }

    #[test]
    fn keys_walk_the_list_and_give_back_typing() {
        let v = vec![note(1, "Mail", ""), note(2, "Teams", ""), note(3, "Photos", "")];
        with_list(v, || {
            let w = 330;
            assert_eq!(key(VK_DOWN, w), Some(false));
            assert_eq!(FOCUS.get(), Some(Item::Note(1)));
            key(VK_DOWN, w);
            key(VK_DOWN, w);
            key(VK_DOWN, w);
            assert_eq!(FOCUS.get(), Some(Item::Note(3)), "stays on the last");
            key(VK_UP, w);
            key(VK_UP, w);
            key(VK_UP, w);
            assert_eq!(FOCUS.get(), None, "above the first: back to the reminder field");
            // Enter without a focused card is the reminder's
            assert_eq!(key(VK_RETURN, w), None);
            // with typed text, ↓ stays in the field
            REM_TEXT.set("15:30 call".into());
            assert_eq!(key(VK_DOWN, w), None);
            REM_TEXT.set(String::new());
            // Esc lets go of the list first, and its WM_CHAR is not typing
            key(VK_DOWN, w);
            assert_eq!(key(VK_ESCAPE, w), Some(false));
            assert!(skip_char());
            assert!(!skip_char());
            assert_eq!(FOCUS.get(), None);
        });
    }

    #[test]
    fn delete_moves_the_keys_to_the_next_card() {
        let v = vec![note(1, "Mail", ""), note(2, "Teams", ""), note(3, "Photos", "")];
        with_list(v, || {
            let w = 330;
            key(VK_DOWN, w);
            key(VK_DOWN, w);
            assert_eq!(FOCUS.get(), Some(Item::Note(2)));
            key(VK_DELETE, w);
            assert_eq!(FOCUS.get(), Some(Item::Note(3)));
            assert!(notif::find(2).is_none(), "gone from the list at once");
        });
    }
}
