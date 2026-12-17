//! topbar flyouts: the frame clock. Animation frames used to come from a 16 ms WM_TIMER, which Windows runs on its
//! 15.6 ms tick and only when the queue is idle: 32-64 FPS, unevenly, whatever the monitor. Now a thread waits for each
//! composition of the desktop (DwmFlush: every refresh of the monitor, 180 times a second at 180 Hz) while some window
//! wants a frame, and posts it one. Nothing runs while nothing moves.

use super::*;
use std::sync::{Condvar, OnceLock};
use std::time::{Duration, Instant};

pub(super) const WM_APP_FRAME: u32 = WM_APP + 30;

thread_local! {
    // the window drew a frame that still moves: draw it again at the next tick
    pub(super) static PAINT_NEXT: Cell<bool> = const { Cell::new(false) };
    // RGB lighting moves: the lit edges are drawn again (60 times a second) over the layer of the last full frame
    pub(super) static LIGHT_NEXT: Cell<bool> = const { Cell::new(false) };
    pub(super) static LAST_LIGHT: Cell<u64> = const { Cell::new(0) };
    // the lit cards of the last full frame: (card, stripe, base colour, k-th group, its colour), and the clip of them
    pub(super) static LIT: RefCell<Vec<(RECT, Option<RECT>, u32, usize, Option<u32>)>> = const { RefCell::new(Vec::new()) };
    pub(super) static LIT_CLIP: Cell<RECT> = const { Cell::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }) };
    // Start's layout while one frame draws it (its hit rectangles need it too: computed once)
    pub(super) static FRAME_LAYOUT: RefCell<Option<std::rc::Rc<StartLayout>>> = const { RefCell::new(None) };
    // the layout of the frame on screen and the width it was made for: the hover's hit test takes it (a mouse move does
    // not lay Start out again)
    pub(super) static LAST_LAYOUT: RefCell<Option<(i32, std::rc::Rc<StartLayout>)>> = const { RefCell::new(None) };
    // what moves in places only (a hover fading out, the menu opening), marked while a frame draws: client px
    pub(super) static DAMAGE: RefCell<Vec<RECT>> = const { RefCell::new(Vec::new()) };
    // the places the clock's next frame draws again, when it draws only those
    pub(super) static RECTS_NEXT: RefCell<Vec<RECT>> = const { RefCell::new(Vec::new()) };
    // the part of Start this frame draws again (client px), when not all of it: the rest stays as the last frame left it
    pub(super) static FRAME_CLIP: Cell<Option<RECT>> = const { Cell::new(None) };
}

/// The rectangles of `hw`'s update region (client px), merged: what this WM_PAINT draws again. Empty: none known.
pub(super) unsafe fn update_parts(hw: HWND) -> Vec<RECT> {
    use windows_sys::Win32::Graphics::Gdi::{GetRegionData, GetUpdateRgn, RGNDATAHEADER};
    let rgn = CreateRectRgn(0, 0, 0, 0);
    let mut v = Vec::new();
    if GetUpdateRgn(hw, rgn, 0) > 1 {
        // past NULLREGION: its data is a header, then the rectangles
        let n = GetRegionData(rgn, 0, null_mut());
        let mut buf = vec![0u32; (n as usize).div_ceil(4)];
        if n > 0 && GetRegionData(rgn, n, buf.as_mut_ptr() as *mut _) == n {
            let hdr = &*(buf.as_ptr() as *const RGNDATAHEADER);
            let first = (buf.as_ptr() as *const u8).add(hdr.dwSize as usize) as *const RECT;
            v = std::slice::from_raw_parts(first, hdr.nCount as usize).to_vec();
        }
    }
    DeleteObject(rgn);
    merged(v)
}

/// `r` (client px) still moves: the next frame draws it again, alone if nothing else moves.
pub(super) fn damage(r: RECT) {
    DAMAGE.with_borrow_mut(|v| v.push(r));
}

/// Whether `a` and `b` share a pixel.
pub(super) fn meets(a: RECT, b: RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Whether `r` (client px) is in what this frame draws: anywhere in a whole frame, in its part otherwise.
pub(super) fn in_frame(r: RECT) -> bool {
    FRAME_CLIP.get().is_none_or(|c| meets(r, c))
}

/// The places of `v` drawn each on its own: overlapping or near ones (a box around both hardly bigger than the two)
/// become one, and never more than 8 (a tile and the footer line far below it stay two small parts, not all of Start).
pub(super) fn merged(mut v: Vec<RECT>) -> Vec<RECT> {
    let area = |r: &RECT| (r.right - r.left).max(0) as i64 * (r.bottom - r.top).max(0) as i64;
    v.retain(|r| area(r) > 0);
    loop {
        // the pair whose box adds the least, and whether it is worth joining
        let mut best: Option<(usize, usize, i64)> = None;
        for i in 0..v.len() {
            for j in i + 1..v.len() {
                let b = around(&[v[i], v[j]]).unwrap_or(v[i]);
                let extra = area(&b) - area(&v[i]) - area(&v[j]);
                if best.is_none_or(|(_, _, e)| extra < e) {
                    best = Some((i, j, extra));
                }
            }
        }
        match best {
            Some((i, j, extra)) if extra <= (area(&v[i]) + area(&v[j])) / 4 || meets(v[i], v[j]) || v.len() > 8 => {
                let b = around(&[v[i], v[j]]).unwrap_or(v[i]);
                v.swap_remove(j);
                v[i] = b;
            }
            _ => return v,
        }
    }
}

/// The smallest rectangle around all of `v` (None for none).
pub(super) fn around(v: &[RECT]) -> Option<RECT> {
    v.iter().copied().reduce(|a, b| RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) })
}

struct Clock {
    wanted: Vec<isize>, // windows that asked for the next frame
    ticks: Vec<f64>,    // ms between ticks, kept only while measuring
    measuring: bool,
}

fn clock() -> &'static (Mutex<Clock>, Condvar) {
    static C: OnceLock<(Mutex<Clock>, Condvar)> = OnceLock::new();
    C.get_or_init(|| {
        std::thread::spawn(|| {
            let (lock, cv) = clock();
            let mut last = Instant::now();
            loop {
                {
                    let mut c = lock.lock().unwrap();
                    while c.wanted.is_empty() {
                        c = cv.wait(c).unwrap();
                    }
                }
                // the next composition; if the compositor answers at once (nothing to show), not faster than 360 Hz
                unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() };
                let since = last.elapsed();
                if since < Duration::from_micros(2_700) {
                    std::thread::sleep(Duration::from_micros(2_700) - since);
                }
                let now = Instant::now();
                let ms = (now - last).as_secs_f64() * 1000.0;
                last = now;
                let targets = {
                    let mut c = lock.lock().unwrap();
                    if c.measuring {
                        c.ticks.push(ms);
                    }
                    std::mem::take(&mut c.wanted)
                };
                for hw in targets {
                    unsafe { PostMessageW(hw as HWND, WM_APP_FRAME, 0, 0) };
                }
            }
        });
        (Mutex::new(Clock { wanted: Vec::new(), ticks: Vec::new(), measuring: false }), Condvar::new())
    })
}

/// Asks for one frame for `hw` at the next refresh of the screen (several asks before it: one frame).
pub(super) fn request_frame(hw: HWND) {
    let (lock, cv) = clock();
    let mut c = lock.lock().unwrap();
    if !c.wanted.contains(&(hw as isize)) {
        c.wanted.push(hw as isize);
    }
    cv.notify_one();
}

/// The ticks of the clock over `for_ms` (benchmark): ms between them, while a window keeps asking for frames.
pub(super) fn measure_clock(for_ms: u64) -> Vec<f64> {
    unsafe {
        let class = wide("topbar_frame_probe");
        let wc = WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: GetModuleHandleW(null()), lpszClassName: class.as_ptr(), ..zeroed() };
        RegisterClassW(&wc);
        let hw = CreateWindowExW(0, class.as_ptr(), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), GetModuleHandleW(null()), null());
        clock().0.lock().unwrap().measuring = true;
        request_frame(hw);
        let end = Instant::now() + Duration::from_millis(for_ms);
        let mut msg: MSG = zeroed();
        while Instant::now() < end {
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                break;
            }
            if msg.message == WM_APP_FRAME {
                request_frame(hw);
            }
        }
        DestroyWindow(hw);
        let mut c = clock().0.lock().unwrap();
        c.measuring = false;
        c.wanted.clear();
        std::mem::take(&mut c.ticks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT {
        RECT { left: l, top: t, right: r, bottom: b }
    }

    fn tuples(v: &[RECT]) -> Vec<(i32, i32, i32, i32)> {
        let mut t: Vec<_> = v.iter().map(|r| (r.left, r.top, r.right, r.bottom)).collect();
        t.sort();
        t
    }

    #[test]
    fn places_far_apart_stay_apart_and_near_ones_join() {
        // a tile at the top and the footer line at the bottom: two small parts, not all of Start
        let far = merged(vec![rc(300, 200, 420, 290), rc(24, 1276, 1600, 1316)]);
        assert_eq!(far.len(), 2);
        // two tiles side by side: one part around both
        assert_eq!(tuples(&merged(vec![rc(300, 200, 420, 290), rc(420, 200, 540, 290)])), vec![(300, 200, 540, 290)]);
        // overlapping: one
        assert_eq!(merged(vec![rc(0, 0, 100, 100), rc(50, 50, 150, 150)]).len(), 1);
        // empty ones go
        assert!(merged(vec![rc(5, 5, 5, 50)]).is_empty());
    }

    #[test]
    fn never_more_than_eight_parts() {
        let many: Vec<RECT> = (0..20).map(|i| rc(i * 100, (i % 2) * 500, i * 100 + 10, (i % 2) * 500 + 10)).collect();
        let m = merged(many.clone());
        assert!(m.len() <= 8);
        // every place is still inside some part
        for p in many {
            assert!(m.iter().any(|q| q.left <= p.left && q.top <= p.top && q.right >= p.right && q.bottom >= p.bottom));
        }
    }

    #[test]
    fn meets_and_around() {
        assert!(meets(rc(0, 0, 10, 10), rc(9, 9, 20, 20)));
        assert!(!meets(rc(0, 0, 10, 10), rc(10, 0, 20, 10)), "touching edges share no pixel");
        assert_eq!(around(&[rc(0, 5, 10, 10), rc(20, 0, 30, 8)]).map(|r| (r.left, r.top, r.right, r.bottom)), Some((0, 0, 30, 10)));
        assert!(around(&[]).is_none());
    }
}
