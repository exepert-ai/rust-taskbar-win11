//! topbar: Start resized by hand. Its edges and corners away from the bar can be dragged to any size (gently snapping
//! to the Width and Height presets; Alt places freely), and Ctrl+arrows step it, as in Windows 10. A double-click on an
//! edge snaps it to the nearest preset. Dragging the width switches Tile columns to Auto, so groups reflow as it grows.
//! The geometry is pure and tested; the rest is the window's mouse and keys.

use super::*;

/// How Start sits along the bar: its left edge stays, its centre stays (`2 × centre`, exact in px), or its right edge.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Anchor {
    Left,
    Center(i32),
    Right(i32),
}

/// Edges of the panel (to drag, or that can be dragged).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) struct Edges {
    pub(super) left: bool,
    pub(super) right: bool,
    pub(super) top: bool,
    pub(super) bottom: bool,
}

impl Edges {
    fn any(self) -> bool {
        self.left || self.right || self.top || self.bottom
    }
    fn width(self) -> bool {
        self.left || self.right
    }
    fn height(self) -> bool {
        self.top || self.bottom
    }
}

/// The widths of Width's presets (Normal, Wide, Extra wide, Widest) and the heights of Height's (Normal, Tall; Full
/// height is all the room there is), logical px.
pub(super) const WIDTHS: [i32; 4] = [560, 720, 900, 1200];
pub(super) const HEIGHTS: [i32; 2] = [640, 820];
const SNAP: i32 = 8; // a drag this close to a preset lands on it
const BAND: i32 = 6; // the edges' grip, logical px
const CORNER: i32 = 16;

/// A logical Width value as px: a preset's index, or px itself (100 and up).
pub(super) fn width_of(v: u32) -> i32 {
    match v {
        v if v >= 100 => v as i32,
        v => WIDTHS.get(v as usize).copied().unwrap_or(WIDTHS[0]),
    }
}

/// A logical Height value as px: a preset's index (2: `room`, all of it), or px itself (100 and up).
pub(super) fn height_of(v: u32, room: i32) -> i32 {
    match v {
        v if v >= 100 => v as i32,
        2 => room,
        v => HEIGHTS.get(v as usize).copied().unwrap_or(HEIGHTS[0]),
    }
}

/// The edges that move Start: those away from the bar (the bar's own side and the side Start is anchored to stay).
pub(super) fn free_edges(anchor: Anchor, bar_top: bool, vertical: bool) -> Edges {
    Edges {
        left: !matches!(anchor, Anchor::Left),
        right: !matches!(anchor, Anchor::Right(_)),
        top: vertical || !bar_top,
        bottom: !vertical && bar_top,
    }
}

/// The edges under (x, y) in a panel `w` × `h` px with grips `band` px deep (`corner` at the corners), of the `free`
/// ones; None away from them.
pub(super) fn edge_at(x: i32, y: i32, w: i32, h: i32, free: Edges, band: i32, corner: i32) -> Option<Edges> {
    let (cl, cr, ct, cb) = (x < corner, x >= w - corner, y < corner, y >= h - corner);
    let e = Edges {
        left: free.left && (x < band || (cl && (ct || cb))),
        right: free.right && (x >= w - band || (cr && (ct || cb))),
        top: free.top && (y < band || (ct && (cl || cr))),
        bottom: free.bottom && (y >= h - band || (cb && (cl || cr))),
    };
    e.any().then_some(e)
}

/// The size a drag of `edges` by `d` (logical px) makes from `from`; a centred Start grows on both sides.
pub(super) fn resize_to(from: (i32, i32), d: (i32, i32), edges: Edges, anchor: Anchor) -> (i32, i32) {
    let k = if matches!(anchor, Anchor::Center(_)) { 2 } else { 1 };
    let w = from.0 + if edges.right { k * d.0 } else if edges.left { -k * d.0 } else { 0 };
    let h = from.1 + if edges.bottom { d.1 } else if edges.top { -d.1 } else { 0 };
    (w, h)
}

/// `v` on the nearest of `presets` when it is within SNAP of it, with that preset's index.
pub(super) fn snap(v: i32, presets: &[i32]) -> (i32, Option<usize>) {
    presets.iter().copied().enumerate().filter(|&(_, p)| (p - v).abs() <= SNAP).min_by_key(|&(_, p)| (p - v).abs()).map_or((v, None), |(i, p)| (p, Some(i)))
}

/// The preset nearest to `v` (a double-click on an edge).
pub(super) fn nearest(v: i32, presets: &[i32]) -> usize {
    presets.iter().copied().enumerate().min_by_key(|&(_, p)| (p - v).abs()).map_or(0, |(i, _)| i)
}

/// Tile columns for Auto: as many tiles about `target` px wide as fit in Start `w` px wide (a margin of 12 each side);
/// in the sections style whole groups of `per_group`, so the group columns fill the width. 4..=24.
pub(super) fn auto_cols(w: i32, per_group: usize, target: i32, sections: bool) -> usize {
    let room = (w - 24).max(1) as f32;
    if sections {
        let g = per_group.clamp(1, 24);
        let groups = (room / (g as f32 * target.max(40) as f32)).round().max(1.0) as usize;
        (groups.min(24 / g).max(1) * g).max(g)
    } else {
        ((room / target.max(40) as f32).round() as usize).clamp(4, 24)
    }
}

/// An Auto tile's width by the icons' size (Icons on tiles).
pub(super) fn auto_target() -> i32 {
    match crate::opt(crate::Opt::StartIconSize) {
        1 => 96,
        2 => 128,
        _ => 112,
    }
}

#[derive(Clone, Copy)]
pub(super) struct Resize {
    edges: Edges,
    from: (i32, i32),  // Start's logical size when the drag began
    down: POINT,       // the pointer then, screen px
    cols: u32,         // Tile columns then (a width drag switches them to Auto; Esc puts them back)
}

thread_local! {
    pub(super) static START_ANCHOR: Cell<Anchor> = const { Cell::new(Anchor::Left) };
    pub(super) static START_LIVE: Cell<Option<(i32, i32)>> = const { Cell::new(None) }; // the size while it changes
    static RESIZE: Cell<Option<Resize>> = const { Cell::new(None) };
    static EDGE_DOWN: Cell<u64> = const { Cell::new(0) }; // when an edge was last pressed (two soon: a double-click)
    static BADGE_UNTIL: Cell<u64> = const { Cell::new(0) }; // the size badge stays this long after Ctrl+arrows
}

/// Where Start sits along the bar, from the screen x it opened at and its width (px).
pub(super) fn set_anchor(x: i32, w: i32, left: bool, right: bool) {
    START_ANCHOR.set(if left { Anchor::Left } else if right { Anchor::Right(x + w) } else { Anchor::Center(2 * x + w) });
}

/// The x Start keeps for a width `w` (px), from where it was (`x`) by its anchor.
pub(super) fn anchored_x(x: i32, w: i32) -> i32 {
    match START_ANCHOR.get() {
        Anchor::Left => x,
        Anchor::Center(c2) => (c2 - w) / 2,
        Anchor::Right(r) => r - w,
    }
}

unsafe fn free() -> Edges {
    free_edges(START_ANCHOR.get(), FIN_TOP.get(), vert())
}

/// The edges under client (x, y) of the open Start, if it can be resized there now.
pub(super) unsafe fn start_edge(x: i32, y: i32) -> Option<Edges> {
    if CTX.with_borrow(|c| c.is_some()) || OPEN_PIN_GROUP.get().is_some() || SEC_DRAG.get().is_some_and(|d| d.active) {
        return None;
    }
    let (w, h) = (sc(size(Kind::Start).0), sc(size(Kind::Start).1));
    edge_at(x, y, w, h, free(), sc(BAND), sc(CORNER))
}

pub(super) fn resizing() -> bool {
    RESIZE.get().is_some()
}

/// The size badge shows: while dragging, and a moment after Ctrl+arrows.
pub(super) fn badge_shown() -> bool {
    resizing() || unsafe { now_ms() } < BADGE_UNTIL.get()
}

/// The pointer's shape over the edges.
pub(super) unsafe fn resize_cursor(hw: HWND) -> bool {
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    ScreenToClient(hw, &mut pt);
    let e = match RESIZE.get() {
        Some(r) => r.edges,
        None => match start_edge(pt.x, pt.y) {
            Some(e) => e,
            None => return false,
        },
    };
    let c = match (e.width(), e.height()) {
        (true, true) if (e.top && e.right) || (e.bottom && e.left) => IDC_SIZENESW,
        (true, true) => IDC_SIZENWSE,
        (true, false) => IDC_SIZEWE,
        _ => IDC_SIZENS,
    };
    SetCursor(LoadCursorW(null_mut(), c));
    true
}

/// Start at its new size now, its anchored sides where they were.
unsafe fn apply(hw: HWND) {
    resize_state_panel(hw, Kind::Start);
    InvalidateRect(hw, null(), 0);
    UpdateWindow(hw);
}

/// A press on an edge: a drag begins, or a second press soon after snaps that edge to its nearest preset.
pub(super) unsafe fn begin(hw: HWND, edges: Edges) {
    let now = now_ms();
    if now.saturating_sub(EDGE_DOWN.replace(now)) <= GetDoubleClickTime() as u64 {
        EDGE_DOWN.set(0);
        let (w, h) = size(Kind::Start);
        if edges.width() {
            crate::set_opt(crate::Opt::StartWidth, nearest(w, &WIDTHS) as u32);
        }
        if edges.height() {
            let room = (pop_room() as f32 / SCALE.get()) as i32;
            let i = nearest(h, &[HEIGHTS[0], HEIGHTS[1], room]);
            crate::set_opt(crate::Opt::StartHeight, i as u32);
        }
        apply(hw);
        return;
    }
    let mut down: POINT = zeroed();
    GetCursorPos(&mut down);
    let cols = crate::opt(crate::Opt::StartCols);
    if edges.width() && cols != 1 {
        crate::set_opt(crate::Opt::StartCols, 1); // dragging the width: groups reflow (Auto)
    }
    RESIZE.set(Some(Resize { edges, from: size(Kind::Start), down, cols }));
    SetCapture(hw);
}

/// The pointer moved while dragging an edge.
pub(super) unsafe fn drag(hw: HWND) {
    let Some(r) = RESIZE.get() else { return };
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    let d = (((pt.x - r.down.x) as f32 / SCALE.get()) as i32, ((pt.y - r.down.y) as f32 / SCALE.get()) as i32);
    let (mut w, mut h) = resize_to(r.from, d, r.edges, START_ANCHOR.get());
    if GetKeyState(VK_MENU as i32) >= 0 {
        // gently onto the presets (Alt: exactly where the pointer is)
        w = snap(w, &WIDTHS).0;
        let room = (pop_room() as f32 / SCALE.get()) as i32;
        h = snap(h, &[HEIGHTS[0], HEIGHTS[1], room]).0;
    }
    START_LIVE.set(Some((w, h)));
    apply(hw);
}

/// The size `w` × `h` kept: a preset's index when it is one, px otherwise.
unsafe fn save(edges: Edges, (w, h): (i32, i32)) {
    if edges.width() {
        crate::set_opt(crate::Opt::StartWidth, WIDTHS.iter().position(|&p| p == w).map_or(w as u32, |i| i as u32));
    }
    if edges.height() {
        let room = (pop_room() as f32 / SCALE.get()) as i32;
        let v = if h >= room { 2 } else { HEIGHTS.iter().position(|&p| p == h).map_or(h as u32, |i| i as u32) };
        crate::set_opt(crate::Opt::StartHeight, v);
    }
}

/// The drag ends (the button came up, or the capture went elsewhere): the size is kept.
pub(super) unsafe fn finish(hw: HWND) {
    let Some(r) = RESIZE.take() else { return };
    let now = size(Kind::Start); // clamped to the screen
    save(r.edges, now);
    START_LIVE.set(None);
    if GetCapture() == hw {
        ReleaseCapture();
    }
    apply(hw);
}

/// Esc while dragging: back to the size it had, Tile columns too.
pub(super) unsafe fn cancel(hw: HWND) {
    let Some(r) = RESIZE.take() else { return };
    START_LIVE.set(None);
    crate::set_opt(crate::Opt::StartCols, r.cols);
    if GetCapture() == hw {
        ReleaseCapture();
    }
    apply(hw);
}

/// Ctrl+arrows: 16 px a step (2 with Shift); Right/Left the width, Up/Down the height (Up makes it taller when Start
/// opens upwards from the bar).
pub(super) unsafe fn key_step(hw: HWND, vk: u16) {
    let step = if GetKeyState(VK_SHIFT as i32) < 0 { 2 } else { 16 };
    let (w, h) = size(Kind::Start);
    let up_grows = !FIN_TOP.get();
    let (edges, to) = match vk {
        VK_RIGHT => (Edges { right: true, ..Default::default() }, (w + step, h)),
        VK_LEFT => (Edges { right: true, ..Default::default() }, (w - step, h)),
        VK_UP => (Edges { top: true, ..Default::default() }, (w, if up_grows { h + step } else { h - step })),
        _ => (Edges { top: true, ..Default::default() }, (w, if up_grows { h - step } else { h + step })),
    };
    if edges.width() && crate::opt(crate::Opt::StartCols) != 1 {
        crate::set_opt(crate::Opt::StartCols, 1);
    }
    START_LIVE.set(Some(to));
    let now = size(Kind::Start); // clamped
    START_LIVE.set(None);
    save(edges, now);
    BADGE_UNTIL.set(now_ms() + 1200);
    SetTimer(hw, 7, 1300, None); // then the badge goes
    apply(hw);
}

/// The badge's text: the size, and the columns it gives.
pub(super) fn badge_text() -> String {
    let (w, h) = size(Kind::Start);
    tf!("{} × {} · столбцов: {}", "{} × {} · {} columns", w, h, grid_cols())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edges_away_from_the_bar_move_start() {
        // the bar at the bottom, Start at the left: top and right
        assert_eq!(free_edges(Anchor::Left, false, false), Edges { right: true, top: true, ..Default::default() });
        // centred: both sides; at the top of the screen: the bottom
        assert_eq!(free_edges(Anchor::Center(1000), true, false), Edges { left: true, right: true, bottom: true, top: false });
        // a bar on the right edge: Start keeps its right side
        assert_eq!(free_edges(Anchor::Right(1900), false, true), Edges { left: true, top: true, ..Default::default() });
    }

    #[test]
    fn grips_and_corners() {
        let free = free_edges(Anchor::Left, false, false);
        let at = |x, y| edge_at(x, y, 900, 640, free, 6, 16);
        assert_eq!(at(450, 2), Some(Edges { top: true, ..Default::default() }));
        assert_eq!(at(897, 300), Some(Edges { right: true, ..Default::default() }));
        assert_eq!(at(890, 10), Some(Edges { right: true, top: true, ..Default::default() }), "the top-right corner");
        assert_eq!(at(2, 300), None, "the left side stays with the bar's Start button");
        assert_eq!(at(450, 637), None, "the bottom stays on the bar");
        assert_eq!(at(450, 300), None);
        assert_eq!(at(5, 5), Some(Edges { top: true, ..Default::default() }), "the top-left corner: just the top");
    }

    #[test]
    fn drags_resize_from_the_anchored_side() {
        let (top, right) = (Edges { top: true, ..Default::default() }, Edges { right: true, ..Default::default() });
        assert_eq!(resize_to((900, 640), (40, -30), Edges { top: true, right: true, ..Default::default() }, Anchor::Left), (940, 670));
        assert_eq!(resize_to((900, 640), (0, 25), top, Anchor::Left), (900, 615), "down on the top edge: shorter");
        assert_eq!(resize_to((900, 640), (30, 0), right, Anchor::Center(2000)), (960, 640), "centred: both sides grow");
        assert_eq!(resize_to((900, 640), (30, 0), Edges { left: true, ..Default::default() }, Anchor::Right(1900)), (870, 640));
    }

    #[test]
    fn presets_pull_gently_and_double_clicks_snap() {
        assert_eq!(snap(714, &WIDTHS), (720, Some(1)));
        assert_eq!(snap(705, &WIDTHS), (705, None), "farther than 8 px: where the pointer is");
        assert_eq!(nearest(1000, &WIDTHS), 2);
        assert_eq!(nearest(5000, &WIDTHS), 3);
        assert_eq!((width_of(0), width_of(3), width_of(1040)), (560, 1200, 1040));
        assert_eq!((height_of(1, 900), height_of(2, 900), height_of(700, 900)), (820, 900, 700));
    }

    #[test]
    fn auto_columns_keep_tiles_near_their_size() {
        assert_eq!(auto_cols(900, 4, 112, true), 8, "two groups of four");
        assert_eq!(auto_cols(1200, 4, 112, true), 12, "three groups");
        assert_eq!(auto_cols(560, 4, 112, true), 4, "always one group");
        assert_eq!(auto_cols(3000, 4, 112, true), 24, "never more than 24");
        assert_eq!(auto_cols(3000, 5, 112, true), 20, "and whole groups");
        assert_eq!(auto_cols(720, 4, 112, false), 6);
        assert_eq!(auto_cols(300, 4, 112, false), 4);
        assert_eq!(auto_cols(1040, 3, 96, true) % 3, 0);
    }

    #[test]
    fn anchors_keep_their_side() {
        set_anchor(100, 900, true, false);
        assert_eq!(anchored_x(100, 1000), 100);
        set_anchor(500, 900, false, false);
        assert_eq!(anchored_x(500, 1000), 450, "the centre stays");
        set_anchor(1000, 900, false, true);
        assert_eq!(anchored_x(1000, 1000), 900, "the right edge stays");
    }
}
