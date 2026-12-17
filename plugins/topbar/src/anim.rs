//! topbar: easing, hover and press animation, the bar sliding in and out.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    pub(super) static BAR_T: Cell<u64> = const { Cell::new(0) };
    pub(super) static PRESS: Cell<(i32, u64)> = const { Cell::new((i32::MIN, 0)) }; // last clicked element and when
}

pub(super) fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        (x + (y - x) * t) as u32
    };
    ch(0) | ch(8) << 8 | ch(16) << 16
}

pub(super) fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Fast at first, landing softly (cubic): what is clicked answers at once.
pub(super) fn ease_out(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

thread_local! {
    /// A time `now_ms` returns instead of the clock's (0 = the clock): the benchmark records frames 33 ms apart this
    /// way, however long saving each one takes.
    pub(super) static CLOCK: Cell<u64> = const { Cell::new(0) };
}

/// Milliseconds on GetTickCount64's scale (other code compares with it), but to the millisecond: GetTickCount64 moves
/// in 15.6 ms steps, so animations stepped at 64 Hz whatever the frame rate. Rebased if the two drift apart (sleep).
pub(super) unsafe fn now_ms() -> u64 {
    let set = CLOCK.get();
    if set != 0 {
        return set;
    }
    static BASE: Mutex<Option<(std::time::Instant, u64)>> = Mutex::new(None);
    let tick = GetTickCount64();
    let mut b = BASE.lock().unwrap();
    let (t0, tick0) = *b.get_or_insert_with(|| (std::time::Instant::now(), tick));
    let fine = tick0 + t0.elapsed().as_millis() as u64;
    if fine.abs_diff(tick) > 64 {
        *b = Some((std::time::Instant::now(), tick));
        return tick;
    }
    fine
}

/// Eased 0..1 hover value of one element: glides toward `on` (1) / off (0) instead of jumping. Sets BUSY while it moves,
/// the painter then schedules another frame.
pub(super) unsafe fn hv(key: i32, on: bool) -> f32 {
    let now = now_ms();
    let target = if on { 1.0 } else { 0.0 };
    let v = HV.with_borrow_mut(|m| {
        let e = m.entry(key).or_insert((0.0, now));
        let dt = now.saturating_sub(e.1).min(50) as f32; // a long pause must not make the first frame jump
        e.1 = now;
        e.0 = if e.0 < target { (e.0 + dt / 130.0).min(target) } else { (e.0 - dt / 180.0).max(target) };
        e.0
    });
    if v != target {
        BUSY.set(true);
    }
    ease(v)
}

/// How long a hover highlight takes to go once the pointer has left (ms).
pub(super) const HOVER_OUT_MS: f32 = 110.0;

/// A hover that answers at once: 1.0 the moment the pointer is on the element, then a short fade when it leaves that
/// drops fastest at first (none with `animate` off). Sets BUSY while it fades.
pub(super) unsafe fn hover_t(key: i32, on: bool, animate: bool) -> f32 {
    let now = now_ms();
    let v = HV.with_borrow_mut(|m| {
        let e = m.entry(key).or_insert((0.0, now));
        let dt = now.saturating_sub(e.1).min(50) as f32;
        e.1 = now;
        e.0 = if on { 1.0 } else if animate { (e.0 - dt / HOVER_OUT_MS).max(0.0) } else { 0.0 };
        e.0
    });
    if !on && v > 0.0 {
        BUSY.set(true);
    }
    v * v
}

/// Rounded highlight that fades in and out; `from` is the colour it sits on. A click also flashes it in the accent colour.
pub(super) unsafe fn glow(dc: HDC, key: i32, on: bool, r: RECT, from: u32, to: u32, rad: i32) {
    // The notification area is a single selection. Never retain a trail across cells.
    let tray = (TAPP..TAPP + 100).contains(&key);
    let t = if tray { on as u8 as f32 } else { hv(key, on) };
    let p = if tray && !on { 0.0 } else { press_t(key) };
    if t > 0.01 || p > 0.0 {
        fill(dc, r, mix(mix(from, to, t), pal().accent, 0.5 * p), rad);
    }
}

/// Marks `key` as just clicked / dropped on: its highlight flashes and its icon squeezes for a moment.
pub(super) unsafe fn press(key: i32) {
    PRESS.set((key, now_ms()));
}

/// 1.0 right after the click, easing to 0 over 320 ms (keeps the painter running meanwhile).
pub(super) unsafe fn press_t(key: i32) -> f32 {
    let (k, t0) = PRESS.get();
    let t = now_ms().saturating_sub(t0) as f32 / 320.0;
    if k != key || t >= 1.0 {
        return 0.0;
    }
    BUSY.set(true);
    (1.0 - t) * (1.0 - t)
}

/// How far the bar sits below its place: it rises in at start and drops out of the way (and back) when a fullscreen
/// window takes the screen.
pub(super) fn bar_off() -> i32 {
    ((1.0 - ease(BAR_P.get())) * (bar_h() + dock_gap()) as f32) as i32
}

pub(super) unsafe fn bar_anim(hwnd: HWND) {
    BAR_T.set(now_ms());
    SetTimer(hwnd, 5, 15, None);
}

pub(super) unsafe fn bar_step(hwnd: HWND) {
    // hides for a fullscreen game or video, and with "auto-hide" on while the pointer is away (never otherwise: not over the desktop, not in any style)
    let target = if FULLSCREEN.load(Relaxed) || (i18n::style::autohide() && DESK_HIDE.load(Relaxed)) { 0.0 } else { 1.0 };
    let now = now_ms();
    let dt = now.saturating_sub(BAR_T.replace(now)).min(50) as f32;
    let p = BAR_P.get();
    let p = if p < target { (p + dt / 380.0).min(target) } else { (p - dt / 240.0).max(target) };
    BAR_P.set(p);
    let shown = p > 0.0 && IsWindowVisible(hwnd) == 0;
    if shown {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    let (px, py) = bar_pos();
    // on top of the other topmost windows only when it comes back; sliding away must not raise it over a fullscreen game
    SetWindowPos(hwnd, HWND_TOPMOST, px, py, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | if shown { 0 } else { SWP_NOZORDER });
    if p == target {
        KillTimer(hwnd, 5);
        InvalidateRect(hwnd, null(), 0); // a bar first painted off screen got no WM_PAINT: per-pixel it would stay blank
        if p == 0.0 {
            ShowWindow(hwnd, SW_HIDE); // not just moved away: a hidden bar cannot cover a game
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_set_clock_is_the_time_until_it_is_cleared() {
        CLOCK.set(123_456);
        assert_eq!(unsafe { now_ms() }, 123_456);
        CLOCK.set(0);
        assert_ne!(unsafe { now_ms() }, 123_456);
    }

    #[test]
    fn hover_is_there_at_once_and_goes_in_a_short_fade() {
        unsafe {
            let key = 987_654_321;
            CLOCK.set(10_000);
            assert_eq!(hover_t(key, false, true), 0.0, "never hovered: nothing");
            assert_eq!(hover_t(key, true, true), 1.0, "the pointer on it: full at once");
            CLOCK.set(10_030);
            let fading = hover_t(key, false, true);
            assert!(fading > 0.0 && fading < 0.6, "leaving: fading, fastest at first ({fading})");
            // a frame every 10 ms: gone once the fade's time has passed since the pointer left
            let mut t = 10_030;
            while t < 10_030 + HOVER_OUT_MS as u64 {
                t += 10;
                CLOCK.set(t);
                hover_t(key, false, true);
            }
            assert_eq!(hover_t(key, false, true), 0.0, "gone within the fade");
            hover_t(key, true, false);
            CLOCK.set(10_200);
            assert_eq!(hover_t(key, false, false), 0.0, "animations off: gone at once");
            CLOCK.set(0);
        }
    }
}
