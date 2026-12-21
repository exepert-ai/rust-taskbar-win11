//! topbar flyouts: the quick settings tiles, sliders and the media card.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

pub(super) fn size(k: Kind) -> (i32, i32) {
    match k {
        Kind::Quick => (360, SL_TOP + 44 * sliders() + OUTPUT_H + 12 + (MEDIA_H - 8) + 12 + 48),
        Kind::Cal => (330, notes::total_h()),
        Kind::Wifi => (360, wifi_rows().2),
        Kind::Start => (start_w(), start_h()),
        Kind::Menu => (MW, menu_rows().1),
    }
}

/// Three quarters of a ring, starting at `angle` degrees, in the middle of `b`.
pub(super) unsafe fn spinner(dc: HDC, b: RECT, color: u32, angle: f32) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let mut pen: *mut GpPen = null_mut();
    GdipCreatePen1(0xFF00_0000 | (color & 255) << 16 | (color & 0xFF00) | (color >> 16 & 255), sc(2) as f32, UnitPixel, &mut pen);
    GdipSetPenStartCap(pen, LineCapRound);
    GdipSetPenEndCap(pen, LineCapRound);
    let d = sc(16) as f32;
    GdipDrawArc(g, pen, (b.left + b.right) as f32 / 2.0 - d / 2.0, (b.top + b.bottom) as f32 / 2.0 - d / 2.0, d, d, angle, 270.0);
    GdipDeletePen(pen);
    GdipDeleteGraphics(g);
}

pub(super) fn order_file() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"WinRust\tiles.txt")
}

/// The saved order; unknown and repeated ids are skipped and tiles it does not name follow in their usual order.
pub(super) fn parse_order(s: &str) -> [u8; TILES as usize] {
    let mut v: Vec<u8> = vec![];
    for id in s.split_whitespace().filter_map(|w| w.parse().ok()).chain(0..TILES) {
        if id < TILES && !v.contains(&id) {
            v.push(id);
        }
    }
    std::array::from_fn(|i| v[i])
}

/// The dragged tile takes the target's place; the ones in between move up.
pub(super) fn moved(mut o: [u8; TILES as usize], tile: u8, onto: u8) -> [u8; TILES as usize] {
    let at = |id: u8| o.iter().position(|&x| x == id);
    if let (Some(a), Some(b)) = (at(tile), at(onto)) {
        if a < b { o[a..=b].rotate_left(1) } else { o[b..=a].rotate_right(1) }
    }
    o
}

pub(super) fn order() -> [u8; TILES as usize] {
    ORDER.get().unwrap_or_else(|| {
        let o = parse_order(&std::fs::read_to_string(order_file()).unwrap_or_default());
        ORDER.set(Some(o));
        o
    })
}

pub(super) fn set_order(o: [u8; TILES as usize]) {
    ORDER.set(Some(o));
    let f = order_file();
    let _ = f.parent().map(std::fs::create_dir_all);
    let _ = std::fs::write(f, o.map(|i| i.to_string()).join(" "));
}

/// Top left of grid place `p`, in unscaled pixels.
pub(super) fn slot(p: usize) -> (i32, i32) {
    (16 + TILE_DX * (p % 3) as i32, 16 + TILE_DY * (p / 3) as i32)
}

/// Top left of a tile, in unscaled pixels.
pub(super) fn tile_at(id: u8) -> (i32, i32) {
    slot(order().iter().position(|&x| x == id).unwrap_or(0))
}

/// The tile whose place is under client point `x, y`.
pub(super) fn tile_under(x: i32, y: i32) -> Option<u8> {
    (0..TILES).find(|&i| {
        let (l, t) = tile_at(i);
        let rc = r(l, t, l + TILE_W, t + TILE_H);
        x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
    })
}

/// The pointer went far enough from where the button went down for a drag, not a click.
pub(super) fn dragging(g: (u8, (i32, i32), (i32, i32))) -> bool {
    let (_, (dx, dy), (x, y)) = g;
    (x - dx).abs().max((y - dy).abs()) > sc(4)
}

/// One step of a glide toward `to`: frame-rate independent, about 90% of the way in 160 ms.
pub(super) fn glide(from: f32, to: f32, dt: f32) -> f32 {
    if dt > 100.0 { to } else { to + (from - to) * (-dt / 70.0).exp() }
}

/// Where each tile is drawn this frame, unscaled: the dragged one under the pointer, the others gliding to the places
/// they would take if it were dropped now; after the drop it glides into its new place.
pub(super) unsafe fn tiles_drawn() -> [(i32, i32); TILES as usize] {
    let now = now_ms();
    let dt = now.saturating_sub(TILE_T.replace(now)) as f32; // a long gap (the panel just opened) snaps them in place
    let grab = TILE_GRAB.get().filter(|&g| dragging(g));
    let o = match grab {
        Some((t, _, (x, y))) => tile_under(x, y).map_or(order(), |u| moved(order(), t, u)),
        None => order(),
    };
    let mut pos = TILE_POS.get();
    for (id, p) in pos.iter_mut().enumerate() {
        let to = match grab {
            Some((t, (dx, dy), (x, y))) if t as usize == id => {
                let (l, tp) = tile_at(t);
                let s = sc(100) as f32 / 100.0;
                (l as f32 + (x - dx) as f32 / s, tp as f32 + (y - dy) as f32 / s)
            }
            _ => {
                let (l, tp) = slot(o.iter().position(|&x| x as usize == id).unwrap_or(0));
                (l as f32, tp as f32)
            }
        };
        if grab.is_some_and(|g| g.0 as usize == id) {
            *p = to;
        } else {
            *p = (glide(p.0, to.0, dt), glide(p.1, to.1, dt));
            if (p.0 - to.0).abs() > 0.3 || (p.1 - to.1).abs() > 0.3 {
                BUSY.set(true);
            } else {
                *p = to;
            }
        }
    }
    TILE_POS.set(pos);
    pos.map(|(x, y)| (x.round() as i32, y.round() as i32))
}

/// The music card's parts (screen px), one place for the painter and the hit test: the cover with three lines beside
/// it (the player and its arrows, the title, the artist and album), the progress track, and a row with the elapsed
/// time, previous / play-pause / next and the song's length.
pub(super) struct MediaParts {
    pub card: RECT,
    pub art: RECT,
    pub name: RECT,
    pub title: RECT,
    pub sub: RECT,
    pub arrows: [RECT; 2], // the previous and the next player
    pub track: RECT,       // the progress bar's hit area; the bar runs along its middle
    pub elapsed: RECT,
    pub total: RECT,
    pub buttons: [RECT; 3],
}

/// The music card: under the sliders, above the footer.
pub(super) fn media_parts(w: i32) -> MediaParts {
    let t = SL_TOP + 44 * sliders() + OUTPUT_H + 12;
    let (l, rr) = (16, w - 16);
    let x0 = l + 12 + art::ART + 12; // the lines beside the cover
    let (cx, row) = (w / 2, t + 100); // the buttons' row
    let btn = |c: i32, d: i32| r(c - d / 2, row + 20 - d / 2, c + d / 2, row + 20 + d / 2);
    MediaParts {
        card: r(l, t, rr, t + MEDIA_H - 8),
        art: r(l + 12, t + 12, l + 12 + art::ART, t + 12 + art::ART),
        name: r(x0, t + 12, rr - 12, t + 29),
        title: r(x0, t + 31, rr - 12, t + 53),
        sub: r(x0, t + 54, rr - 12, t + 73),
        arrows: [r(rr - 64, t + 8, rr - 38, t + 32), r(rr - 38, t + 8, rr - 12, t + 32)],
        track: r(l + 12, t + 84, rr - 12, t + 100),
        elapsed: r(l + 14, row, l + 92, row + 40),
        total: r(rr - 92, row, rr - 14, row + 40),
        buttons: [btn(cx - 56, 36), btn(cx, 40), btn(cx + 56, 36)],
    }
}

/// The music card's player in front: its window (a button's on the bar), or a Store player started by its id. False
/// when there is neither.
pub(super) unsafe fn open_player(app_id: &str) -> bool {
    let win = BTNS.with_borrow(|b| b.iter().flat_map(|b| b.wins.iter().copied()).find(|&w| crate::quick::media_matches_app(app_id, &exe_of(w), &win_aumid(w))));
    if let Some(w) = win {
        crate::activate::bring(w);
        return true;
    }
    app_id.contains('!') && crate::activate::activate_app(app_id)
}

pub(super) fn sliders() -> i32 {
    if BRIGHT.get() >= 0 { 2 } else { 1 }
}
