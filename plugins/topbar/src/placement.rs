//! topbar: the work area and how windows fit around the bar.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    pub(super) static BAR_WORK: Cell<(i32, i32, i32, i32)> = const { Cell::new((-1, -1, -1, -1)) }; // last work area reserved by place()
    pub(super) static BAR_SCREEN: Cell<(i32, i32)> = const { Cell::new((0, 0)) }; // primary screen (cx, cy) when BAR_WORK was computed
    pub(super) static LAST_APPBAR: Cell<(u32, i32, i32, i32, i32)> = const { Cell::new((u32::MAX, 0, 0, 0, 0)) }; // last (edge, rect) sent via ABM_SETPOS
    static SETTLING: Cell<u32> = const { Cell::new(0) }; // WM_DISPLAYCHANGEs since the screens were last still, 0 = they are
    static REFIT: Cell<bool> = const { Cell::new(false) }; // the placement after a display change: check every maximized window
    pub(super) static DRIFT_GATE: Cell<(u64, u32)> = const { Cell::new((0, 0)) }; // work-area drift correction budget (#312)
}

const SETTLE_MS: u32 = 500;

/// A display change comes as a burst (a monitor waking up drops out and returns): the bars wait until the screens have
/// been still for a moment and are then placed once, instead of resizing every maximized window at each step.
pub(super) unsafe fn display_changed(hwnd: HWND) {
    reset_drift_gate();
    SETTLING.set(SETTLING.get() + 1);
    SetTimer(hwnd, DISPLAY_TIMER, SETTLE_MS, None); // starts over with every change
}

pub(super) unsafe fn display_settled(hwnd: HWND) {
    KillTimer(hwnd, DISPLAY_TIMER);
    let changes = SETTLING.replace(0);
    log_display(&format!("display change x{changes}, screen {}x{}, others {:?}", GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), second::others()));
    REFIT.set(true);
    place(hwnd);
    REFIT.set(false);
}

pub(super) fn settling() -> bool {
    SETTLING.get() != 0
}

/// %APPDATA%\topbar-display.log: what made the bar place itself again, to tell a monitor that reconnects from Explorer
/// taking the work area back. Starts over at 64 KB.
fn log_display(what: &str) {
    use std::io::Write;
    let p = appdata_file("topbar-display.log");
    let full = std::fs::metadata(&p).is_ok_and(|m| m.len() > 64 * 1024);
    let mut t: SYSTEMTIME = unsafe { zeroed() };
    unsafe { GetLocalTime(&mut t) };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).write(true).append(!full).truncate(full).open(p) {
        let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} {what}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
    }
}

/// Runs `f` in real pixels. The bar itself sees monitors of another scale than the primary's resized to that one, and a
/// maximized window measured that way is a pixel or so off.
unsafe fn real_pixels<T>(f: impl FnOnce() -> T) -> T {
    use windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext;
    let prev = SetThreadDpiAwarenessContext(-4isize as _);
    let r = f();
    if !prev.is_null() {
        SetThreadDpiAwarenessContext(prev);
    }
    r
}

/// Reserves a strip on the bar's screen edge so maximized windows stay clear of it.
pub(super) unsafe fn place(hwnd: HWND) {
    apply_opacity(hwnd);
    let (cx, cy) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    let mut ab: APPBARDATA = zeroed();
    ab.cbSize = size_of::<APPBARDATA>() as u32;
    ab.hWnd = hwnd;
    // the reserved strip: the bar itself plus the dock's gap under it
    // the dock reserves nothing: maximized windows take the whole screen and the dock slides away over them
    let strip = if dock() || i18n::style::autohide() { 0 } else { bar_h() };
    if vert() {
        let left = i18n::style::side() == i18n::style::Side::Left;
        ab.uEdge = if left { ABE_LEFT } else { ABE_RIGHT };
        ab.rc = if left { RECT { left: 0, top: 0, right: strip, bottom: cy } } else { RECT { left: cx - strip, top: 0, right: cx, bottom: cy } };
        SHAppBarMessage(ABM_QUERYPOS, &mut ab);
        if left { ab.rc.left = sane_edge(ab.rc.left, cx) } else { ab.rc.right = cx - sane_edge(cx - ab.rc.right, cx) }
        if left { ab.rc.right = ab.rc.left + strip } else { ab.rc.left = ab.rc.right - strip }
    } else if at_top() {
        ab.uEdge = ABE_TOP;
        ab.rc = RECT { left: 0, top: 0, right: cx, bottom: strip };
        SHAppBarMessage(ABM_QUERYPOS, &mut ab);
        ab.rc.top = sane_edge(ab.rc.top, cy);
        ab.rc.bottom = ab.rc.top + strip;
    } else {
        ab.uEdge = ABE_BOTTOM;
        ab.rc = RECT { left: 0, top: cy - strip, right: cx, bottom: cy };
        SHAppBarMessage(ABM_QUERYPOS, &mut ab);
        ab.rc.bottom = cy - sane_edge(cy - ab.rc.bottom, cy);
        ab.rc.top = ab.rc.bottom - strip;
    }
    let ab_key = (ab.uEdge, ab.rc.left, ab.rc.top, ab.rc.right, ab.rc.bottom);
    if LAST_APPBAR.replace(ab_key) != ab_key {
        SHAppBarMessage(ABM_SETPOS, &mut ab);
    }
    // No explorer (rs-shell / rust-explorer): nobody handles appbars, so set the work area ourselves. Without it maximized
    // windows slide under the bar and, covering the whole monitor, count as "fullscreen" and hide the bar.
    // Also with Explorer: it does not always honour the appbar when its own taskbar is hidden (#89).
    let work = if vert() { if ab.uEdge == ABE_LEFT { RECT { left: ab.rc.right, top: 0, right: cx, bottom: cy } } else { RECT { left: 0, top: 0, right: ab.rc.left, bottom: cy } } } else if at_top() { RECT { left: 0, top: ab.rc.bottom, right: cx, bottom: cy } } else { RECT { left: 0, top: 0, right: cx, bottom: ab.rc.top } };
    BAR_SCREEN.set((cx, cy));
    BAR_WORK.set((work.left, work.top, work.right, work.bottom));
    set_work_area(work);
    let (x, w) = bar_x_w();
    // the dock has rounded corners, the other styles are a plain strip. DWM smooths them; a window region is a 1-bit mask
    // and left a staircase (#349), so the pill is only for Windows 10, which has no DWM rounding.
    let corner: i32 = if dock() && style().square() { 1 } else if dock() { 2 } else { 0 }; // don't round / round / default
    let dwm = DwmSetWindowAttribute(hwnd, 33, &corner as *const i32 as _, 4) == 0;
    SetWindowRgn(hwnd, if dock() && !style().square() && !dwm { CreateRoundRectRgn(0, 0, w + 1, bar_h() + 1, bar_h(), bar_h()) } else { null_mut() }, 1);
    if vert() {
        SetWindowPos(hwnd, HWND_TOPMOST, bar_x(), 0, bar_h(), cy, SWP_NOACTIVATE | SWP_NOZORDER);
    } else {
        // SWP_NOZORDER: the bar is topmost from its creation on. Raising it again here (this runs on every display change, which
        // a game switching into fullscreen causes) put it over the game and knocked that out of fullscreen, in a loop.
        SetWindowPos(hwnd, HWND_TOPMOST, x, bar_y(), w, bar_h(), SWP_NOACTIVATE | SWP_NOZORDER);
    }
    InvalidateRect(hwnd, null(), 0);
    second::sync();
}

/// How far from its screen edge the bar may sit after ABM_QUERYPOS (room left for other appbars). Explorer sometimes answers
/// with a far-off edge (a stale or huge appbar entry), and the work area then shrank to half the screen (#106): past a
/// quarter of the screen, or off it, the bar goes back to the edge.
pub(super) fn sane_edge(offset: i32, size: i32) -> i32 {
    if (0..=size / 4).contains(&offset) { offset } else { 0 }
}

pub(super) unsafe fn set_work_area(mut want: RECT) {
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let mon = MonitorFromRect(&want, MONITOR_DEFAULTTONEAREST);
    GetMonitorInfoW(mon, &mut mi);
    let cur = mi.rcWork;
    let changed = (cur.left, cur.top, cur.right, cur.bottom) != (want.left, want.top, want.right, want.bottom);
    let refit_all = REFIT.get();
    if !changed && !refit_all {
        return;
    }
    real_pixels(|| GetMonitorInfoW(mon, &mut mi));
    let old = mi.rcWork;
    if changed {
        // SPIF_SENDCHANGE waits for every top-level window (took ~3 s, #94): set quietly and post the notice instead
        SystemParametersInfoW(SPI_SETWORKAREA, 0, &mut want as *mut _ as *mut _, 0);
        PostMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, SPI_SETWORKAREA as usize, 0);
    }
    real_pixels(|| {
        GetMonitorInfoW(mon, &mut mi);
        let wf = WorkFit { mon, screen: mi.rcMonitor, old, want: mi.rcWork, refit_all };
        EnumWindows(Some(fit_maximized), &wf as *const WorkFit as isize);
    });
}

/// Restores the primary work area after Explorer overwrites it. If the screen size changed, re-places the bar;
/// otherwise only re-asserts SPI_SETWORKAREA without re-sending ABM_SETPOS to Explorer (which can make Explorer
/// carve out its hidden taskbar edge again).
pub(super) unsafe fn fix_work_area_drift(hwnd: HWND) {
    let (cx, cy) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    if BAR_SCREEN.get() != (cx, cy) {
        place(hwnd);
        return;
    }
    let (left, top, right, bottom) = BAR_WORK.get();
    if left >= 0 {
        set_work_area(RECT { left, top, right, bottom });
    }
    // the other monitors too: after a restart Explorer's hidden secondary taskbars gave their strips back after our bars
    // had claimed theirs, and only the primary was put right, so maximized windows went under the side bars for good
    second::sync();
}

/// Explorer and display changes can reset the work area after the bar has already claimed its edge.
pub(super) unsafe fn work_area_drifted() -> bool {
    let want = BAR_WORK.get();
    if want.0 < 0 { return false; }
    let mut current: RECT = zeroed();
    let primary = (SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut current as *mut _ as *mut _, 0) != 0)
        .then_some(([want.0, want.1, want.2, want.3], [current.left, current.top, current.right, current.bottom]));
    second::drifted(primary) // and every other monitor: a fullscreen app can reset one without touching the primary's (#601)
}

/// Explorer can insist on its own work area and answer every correction with another change: maximized windows then
/// resized without end (#312). Three corrections a minute, then Explorer's answer stays until the minute is over.
pub(super) fn drift_gate((start, n): (u64, u32), now: u64) -> ((u64, u32), bool) {
    if n == 0 || now.saturating_sub(start) > 60_000 { ((now, 1), true) } else { ((start, n.min(3) + 1), n < 3) }
}

pub(super) unsafe fn may_fix_drift() -> bool {
    if settling() {
        return false; // display_settled() puts everything right at once
    }
    let (next, ok) = drift_gate(DRIFT_GATE.get(), now_ms());
    DRIFT_GATE.set(next);
    if ok {
        let mut now: RECT = zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut now as *mut _ as *mut _, 0);
        log_display(&format!("work area taken back: wanted {:?}, found {:?}, others (monitor, work area) {:?}", BAR_WORK.get(), (now.left, now.top, now.right, now.bottom), second::work_areas()));
    }
    ok
}

pub(super) fn reset_drift_gate() {
    DRIFT_GATE.set((0, 0));
}

/// Resize-border overhang of a maximized window: framed windows extend past the work area by SM_C{X,Y}FRAME + SM_CXPADDEDBORDER,
/// while frameless or custom-inset windows sit flush inside it.
pub(super) fn frame_overhang(style: u32, r: RECT, old: RECT, sys_fx: i32, sys_fy: i32) -> (i32, i32) {
    if style & WS_THICKFRAME == 0 {
        return (0, 0);
    }
    if r.left >= old.left && r.top >= old.top && r.right <= old.right && r.bottom <= old.bottom {
        return (0, 0);
    }
    (sys_fx, sys_fy)
}

/// Target rectangle for an already-maximized window when the work area moves from `old` to `want`: trims edges that
/// now overhang `want`, and expands edges that `want` released (or all four edges right after a display change).
pub(super) fn maximized_rect(r: RECT, old: RECT, want: RECT, fx: i32, fy: i32, refit_all: bool) -> RECT {
    let (wl, wt, wr, wb) = (want.left - fx, want.top - fy, want.right + fx, want.bottom + fy);
    RECT {
        left: if r.left < wl || (r.left > wl && (want.left < old.left || refit_all)) { wl } else { r.left },
        top: if r.top < wt || (r.top > wt && (want.top < old.top || refit_all)) { wt } else { r.top },
        right: if r.right > wr || (r.right < wr && (want.right > old.right || refit_all)) { wr } else { r.right },
        bottom: if r.bottom > wb || (r.bottom < wb && (want.bottom > old.bottom || refit_all)) { wb } else { r.bottom },
    }
}

/// A window that was already maximized keeps its old bounds when the work area shrinks or grows back (e.g. after
/// Explorer briefly reserves its hidden taskbar edge on a display resolution switch): resize it without restoring.
pub(super) unsafe extern "system" fn fit_maximized(h: HWND, lp: isize) -> i32 {
    let wf = &*(lp as *const WorkFit);
    // the work area belongs to one monitor: a window maximized on another one would be cut to a sliver
    if IsWindowVisible(h) == 0 || IsZoomed(h) == 0 || IsHungAppWindow(h) != 0 || MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) != wf.mon {
        return 1;
    }
    let mut r: RECT = zeroed();
    if GetWindowRect(h, &mut r) == 0 {
        return 1;
    }
    let style = GetWindowLongW(h, GWL_STYLE) as u32;
    if covers_monitor(r, wf.screen, style & WS_CAPTION == WS_CAPTION, true) {
        return 1; // borderless fullscreen window with WS_MAXIMIZE set: leave it alone
    }
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI};
    let (mut dpi, mut dpi_y) = (96, 96);
    GetDpiForMonitor(wf.mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
    let metric = |m| GetSystemMetricsForDpi(m, dpi);
    let pad = metric(SM_CXPADDEDBORDER);
    let (fx, fy) = frame_overhang(style, r, wf.old, metric(SM_CXFRAME) + pad, metric(SM_CYFRAME) + pad);
    let n = maximized_rect(r, wf.old, wf.want, fx, fy, wf.refit_all);
    // a couple of pixels are rounding (an app that is not DPI aware on a scaled monitor), not a wrong size
    if !workarea::near([n.left, n.top, n.right, n.bottom], [r.left, r.top, r.right, r.bottom], 2) && n.right > n.left && n.bottom > n.top {
        SetWindowPos(h, null_mut(), n.left, n.top, n.right - n.left, n.bottom - n.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
    fit_normal(h);
    1
}

/// Shrink `n` (a restore rectangle) into `work`, keeping it as large as still fits. Returns true if it changed.
pub(super) fn clamp_rect(n: &mut RECT, work: RECT) -> bool {
    let maxw = work.right - work.left;
    let maxh = work.bottom - work.top;
    let nw = (n.right - n.left).min(maxw);
    let nh = (n.bottom - n.top).min(maxh);
    let x = n.left.max(work.left).min(work.right - nw);
    let y = n.top.max(work.top).min(work.bottom - nh);
    if (n.left, n.top, n.right, n.bottom) == (x, y, x + nw, y + nh) {
        return false;
    }
    *n = RECT { left: x, top: y, right: x + nw, bottom: y + nh };
    true
}

/// `rcNormalPosition` is in workspace coordinates: shifted by what bars take on the top and left.
pub(super) fn workspace(work: RECT, monitor: RECT) -> RECT {
    let (dx, dy) = (work.left - monitor.left, work.top - monitor.top);
    RECT { left: work.left - dx, top: work.top - dy, right: work.right - dx, bottom: work.bottom - dy }
}

/// A window maximized while the work area was the whole monitor keeps that size as its restore rectangle, so
/// restoring it later leaves it past the screen edge and under the bar (#268). Clamp a maximized window's normal
/// placement into its monitor's work area; the next restore then lands inside it. Only maximized windows: a
/// borderless fullscreen game or a window spanning monitors is not zoomed and is left alone.
pub(super) unsafe fn fit_normal(w: HWND) {
    if IsWindowVisible(w) == 0 || IsIconic(w) != 0 || IsZoomed(w) == 0 || IsHungAppWindow(w) != 0 {
        return;
    }
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
        return;
    }
    let mut wp: WINDOWPLACEMENT = zeroed();
    wp.length = size_of::<WINDOWPLACEMENT>() as u32;
    if GetWindowPlacement(w, &mut wp) == 0 {
        return;
    }
    if clamp_rect(&mut wp.rcNormalPosition, workspace(mi.rcWork, mi.rcMonitor)) {
        wp.showCmd = 8; // SW_SHOWNA: SW_SHOWMAXIMIZED would steal the focus
        wp.flags |= 4; // WPF_ASYNCWINDOWPLACEMENT: a busy app must not stall the bar
        let _ = SetWindowPlacement(w, &wp);
    }
}

/// A window restored from maximized keeps the maximized frame (the monitor plus its invisible resize border), which
/// leaves it past the screen edge and under the bar (#268); being restored, fit_normal no longer sees it. Shrink exactly
/// that shape to the work area: larger than the monitor on both axes but by no more than the border. A window spanning
/// monitors or one genuinely larger is much bigger and left alone.
pub(super) unsafe fn fit_restored(w: HWND) {
    let framed = GetWindowLongW(w, GWL_STYLE) as u32 & (WS_CAPTION | WS_THICKFRAME) == WS_CAPTION | WS_THICKFRAME;
    if !framed || IsWindowVisible(w) == 0 || IsIconic(w) != 0 || IsZoomed(w) != 0 || IsHungAppWindow(w) != 0 {
        return;
    }
    let mut r: RECT = zeroed();
    if GetWindowRect(w, &mut r) == 0 {
        return;
    }
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
        return;
    }
    let (ww, wh) = (r.right - r.left, r.bottom - r.top);
    let (mw, mh) = (mi.rcMonitor.right - mi.rcMonitor.left, mi.rcMonitor.bottom - mi.rcMonitor.top);
    if ww < mw + 8 || wh < mh + 8 || ww > mw + 32 || wh > mh + 32 {
        return;
    }
    let work = mi.rcWork;
    SetWindowPos(w, null_mut(), work.left, work.top, work.right - work.left, work.bottom - work.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
}
