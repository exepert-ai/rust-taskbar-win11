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
