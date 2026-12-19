//! topbar: drawing the bar.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    // the running-app mark's own colour per app, by exe path (lower case): "path\tRRGGBB" lines
    pub(super) static MARK_COLORS: RefCell<Option<HashMap<String, u32>>> = const { RefCell::new(None) };
    pub(super) static BG: Cell<(HDC, HBITMAP, u64)> = const { Cell::new((null_mut(), null_mut(), 0)) }; // cached background layer and its key
    static BLEND_DC: Cell<HDC> = const { Cell::new(null_mut()) }; // a memory DC to blend bitmaps from
    static SCRATCH: Cell<(HBITMAP, *mut u32)> = const { Cell::new((null_mut(), null_mut())) }; // the corners of a fill, coloured
    static CORNERS: RefCell<HashMap<i32, Vec<u8>>> = RefCell::new(HashMap::new()); // corner coverage by diameter
    // a DC whose bitmap is a DIB we can write into: (dc, its pixels, width, height)
    static DIRECT: Cell<(HDC, *mut u32, i32, i32)> = const { Cell::new((null_mut(), null_mut(), 0, 0)) };
}

/// Marks `dc` as drawing into the 32-bit top-down DIB at `bits` (`w` × `h`): blends into it skip GDI (null: none).
pub(super) fn set_direct(dc: HDC, bits: *mut u32, w: i32, h: i32) {
    DIRECT.set((dc, bits, w, h));
}

/// When `dc` draws into a DIB we know: its pixels, size and clip box (GDI's pending drawing flushed by the caller).
pub(super) unsafe fn direct_target(dc: HDC) -> Option<(*mut u32, i32, i32, RECT)> {
    use windows_sys::Win32::Graphics::Gdi::{GetClipBox, GetViewportOrgEx};
    let (ddc, dst, dw, dh) = DIRECT.get();
    if dc != ddc || dst.is_null() {
        return None;
    }
    let mut org = POINT { x: 0, y: 0 };
    GetViewportOrgEx(dc, &mut org);
    if org.x != 0 || org.y != 0 {
        return None;
    }
    let mut clip: RECT = zeroed();
    if GetClipBox(dc, &mut clip) == 0 {
        clip = RECT { left: 0, top: 0, right: dw, bottom: dh };
    }
    Some((dst, dw, dh, clip))
}

/// Blends premultiplied pixels (`bits`, `stride` wide, from (sx, sy)) into a DIB we know at (x, y), `w` × `h`, within
/// its clip box. GDI's pending drawing must be flushed first.
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn blend_raw((dst, dw, dh, clip): (*mut u32, i32, i32, RECT), bits: *const u32, stride: i32, x: i32, y: i32, w: i32, h: i32, sx: i32, sy: i32) {
    let (l, t) = (x.max(clip.left).max(0), y.max(clip.top).max(0));
    let (r, btm) = ((x + w).min(clip.right).min(dw), (y + h).min(clip.bottom).min(dh));
    if l >= r || t >= btm {
        return;
    }
    for py in t..btm {
        let srow = bits.add(((sy + py - y) * stride + sx - x) as usize);
        let drow = dst.add((py * dw) as usize);
        for px in l..r {
            let sp = *srow.add(px as usize);
            if sp >> 24 == 0 {
                continue; // nothing there
            }
            let d = drow.add(px as usize);
            *d = over(sp, *d);
        }
    }
}

/// Premultiplied `src` over `dst`.
pub(super) fn over(src: u32, dst: u32) -> u32 {
    let a = src >> 24;
    if a == 255 {
        return src;
    }
    if a == 0 {
        return dst;
    }
    let k = 255 - a;
    let ch = |s: u32| ((src >> s & 255) + ((dst >> s & 255) * k + 127) / 255).min(255) << s;
    ch(24) | ch(16) | ch(8) | ch(0)
}

const CORNER_MAX: i32 = 64; // corners up to this many px (a 128 px scratch holds all four); larger ones take GDI+

/// A 32-bit top-down DIB section `w` × `h` and its pixels.
pub(super) unsafe fn dib(w: i32, h: i32) -> (HBITMAP, *mut u32) {
    use windows_sys::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS};
    let bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..zeroed() },
        ..zeroed()
    };
    let mut bits: *mut core::ffi::c_void = null_mut();
    let b = CreateDIBSection(null_mut(), &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    (b, bits as *mut u32)
}

/// Blends `w` × `h` of premultiplied bitmap `b` (pixels `bits`, `stride` wide; from its (sx, sy)) onto `dc` at (x, y),
/// within `dc`'s clipping: straight into the pixels when `dc` draws into a DIB we know, else through GdiAlphaBlend.
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn blend(dc: HDC, b: HBITMAP, bits: *const u32, stride: i32, x: i32, y: i32, w: i32, h: i32, sx: i32, sy: i32) {
    use windows_sys::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GdiAlphaBlend};
    if !bits.is_null() {
        if let Some(target) = direct_target(dc) {
            windows_sys::Win32::Graphics::Gdi::GdiFlush(); // what GDI drew there is in the pixels first
            blend_raw(target, bits, stride, x, y, w, h, sx, sy);
            return;
        }
    }
    let mut sdc = BLEND_DC.get();
    if sdc.is_null() {
        sdc = CreateCompatibleDC(null_mut());
        BLEND_DC.set(sdc);
    }
    let old = SelectObject(sdc, b);
    let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    GdiAlphaBlend(dc, x, y, w, h, sdc, sx, sy, w, h, bf);
    SelectObject(sdc, old);
}

/// A rounded rectangle `r` with corners `d` px across as three disjoint plain rectangles and the size of its four corner
/// squares; None when the corners would overlap (an odd pill) or are too big for the scratch.
pub(super) fn round_parts(r: RECT, d: i32) -> Option<([RECT; 3], i32)> {
    let rc = (d + 1) / 2;
    if d <= 0 || rc > CORNER_MAX || 2 * rc > r.right - r.left || 2 * rc > r.bottom - r.top {
        return None;
    }
    Some((
        [
            RECT { left: r.left, top: r.top + rc, right: r.right, bottom: r.bottom - rc },
            RECT { left: r.left + rc, top: r.top, right: r.right - rc, bottom: r.top + rc },
            RECT { left: r.left + rc, top: r.bottom - rc, right: r.right - rc, bottom: r.bottom },
        ],
        rc,
    ))
}

/// How much (0..255) of each pixel of the top-left corner square of a rounded rectangle with corners `d` px across is
/// inside it (16 samples a pixel): the shape GDI+ fills with its arcs.
pub(super) fn corner_cover(d: i32) -> Vec<u8> {
    let (rf, rc) = (d as f32 / 2.0, (d + 1) / 2);
    let mut v = vec![0u8; (rc * rc) as usize];
    for j in 0..rc {
        for i in 0..rc {
            let mut n = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let (x, y) = (i as f32 + (sx as f32 + 0.5) / 4.0, j as f32 + (sy as f32 + 0.5) / 4.0);
                    if x >= rf || y >= rf || (x - rf).powi(2) + (y - rf).powi(2) <= rf * rf {
                        n += 1;
                    }
                }
            }
            v[(j * rc + i) as usize] = (n * 255 / 16) as u8;
        }
    }
    v
}

/// A rounded rectangle `r` (corners `d` across) with a 1 px `edge` around a `base`, each pixel filled about once: the
/// edge as four strips and its corners, then the base inside. False when the shape does not suit.
pub(super) unsafe fn fast_surface(dc: HDC, r: RECT, edge: u32, base: u32, d: i32) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{DC_BRUSH, SetDCBrushColor};
    let inner = RECT { left: r.left + 1, top: r.top + 1, right: r.right - 1, bottom: r.bottom - 1 };
    let (Some((_, rc)), Some((pieces, _))) = (round_parts(r, d), round_parts(inner, (d - 2).max(1))) else { return false };
    if !corners(dc, r, edge, d) {
        return false;
    }
    SetDCBrushColor(dc, edge);
    let brush = GetStockObject(DC_BRUSH) as HBRUSH;
    for s in [
        RECT { left: r.left + rc, top: r.top, right: r.right - rc, bottom: r.top + 1 },
        RECT { left: r.left + rc, top: r.bottom - 1, right: r.right - rc, bottom: r.bottom },
        RECT { left: r.left, top: r.top + rc, right: r.left + 1, bottom: r.bottom - rc },
        RECT { left: r.right - 1, top: r.top + rc, right: r.right, bottom: r.bottom - rc },
    ] {
        FillRect(dc, &s, brush);
    }
    SetDCBrushColor(dc, base);
    for p in &pieces {
        if p.right > p.left && p.bottom > p.top {
            FillRect(dc, p, brush);
        }
    }
    corners(dc, inner, base, (d - 2).max(1))
}

/// A ring `t` px wide in `color` around the rounded rectangle `r` (corners `d` across) whose inside is `base`: the
/// edge of a lit card, drawn over a card already there.
pub(super) unsafe fn ring(dc: HDC, r: RECT, color: u32, base: u32, t: i32, d: i32) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{DC_BRUSH, SetDCBrushColor};
    let inner = RECT { left: r.left + t, top: r.top + t, right: r.right - t, bottom: r.bottom - t };
    let Some((_, rc)) = round_parts(r, d) else { return false };
    if round_parts(inner, (d - 2 * t).max(1)).is_none() || !corners(dc, r, color, d) {
        return false;
    }
    SetDCBrushColor(dc, color);
    let brush = GetStockObject(DC_BRUSH) as HBRUSH;
    for s in [
        RECT { left: r.left + rc, top: r.top, right: r.right - rc, bottom: r.top + t },
        RECT { left: r.left + rc, top: r.bottom - t, right: r.right - rc, bottom: r.bottom },
        RECT { left: r.left, top: r.top + rc, right: r.left + t, bottom: r.bottom - rc },
        RECT { left: r.right - t, top: r.top + rc, right: r.right, bottom: r.bottom - rc },
    ] {
        FillRect(dc, &s, brush);
    }
    corners(dc, inner, base, (d - 2 * t).max(1))
}

/// A rounded fill without GDI+: plain rectangles for the body and the four anti-aliased corners blended from a scratch
/// bitmap. False when the shape does not suit (the caller takes GDI+).
unsafe fn fast_round(dc: HDC, r: RECT, c: u32, d: i32) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{DC_BRUSH, SetDCBrushColor};
    let Some((pieces, _)) = round_parts(r, d) else { return false };
    SetDCBrushColor(dc, c);
    let brush = GetStockObject(DC_BRUSH) as HBRUSH;
    for p in &pieces {
        if p.right > p.left && p.bottom > p.top {
            FillRect(dc, p, brush);
        }
    }
    corners(dc, r, c, d)
}

/// The four anti-aliased corners of a rounded rectangle `r` (corners `d` across) in colour `c`.
unsafe fn corners(dc: HDC, r: RECT, c: u32, d: i32) -> bool {
    use windows_sys::Win32::Graphics::Gdi::GdiFlush;
    let Some((_, rc)) = round_parts(r, d) else { return false };
    let (mut scratch, mut bits) = SCRATCH.get();
    if scratch.is_null() {
        (scratch, bits) = dib(2 * CORNER_MAX, 2 * CORNER_MAX);
        if scratch.is_null() || bits.is_null() {
            return false;
        }
        SCRATCH.set((scratch, bits));
    }
    GdiFlush(); // the scratch's last blend is done before it is written again
    let (cr, cg, cb) = (c & 255, c >> 8 & 255, c >> 16 & 255);
    let px = |a: u32| a << 24 | (cr * a / 255) << 16 | (cg * a / 255) << 8 | (cb * a / 255);
    CORNERS.with_borrow_mut(|m| {
        let cover = m.entry(d).or_insert_with(|| corner_cover(d));
        let at = |i: i32, j: i32| cover[(j * rc + i) as usize] as u32;
        let w = 2 * CORNER_MAX;
        for j in 0..rc {
            for i in 0..rc {
                let (fi, fj) = (rc - 1 - i, rc - 1 - j);
                *bits.add((j * w + i) as usize) = px(at(i, j)); // top left
                *bits.add((j * w + CORNER_MAX + i) as usize) = px(at(fi, j)); // top right
                *bits.add(((CORNER_MAX + j) * w + i) as usize) = px(at(i, fj)); // bottom left
                *bits.add(((CORNER_MAX + j) * w + CORNER_MAX + i) as usize) = px(at(fi, fj)); // bottom right
            }
        }
    });
    let w = 2 * CORNER_MAX;
    // into a DIB we know: the clip looked up once for the four corners
    if let Some(target) = direct_target(dc) {
        for (x, y, sx, sy) in [(r.left, r.top, 0, 0), (r.right - rc, r.top, CORNER_MAX, 0), (r.left, r.bottom - rc, 0, CORNER_MAX), (r.right - rc, r.bottom - rc, CORNER_MAX, CORNER_MAX)] {
            blend_raw(target, bits, w, x, y, rc, rc, sx, sy);
        }
        return true;
    }
    blend(dc, scratch, bits, w, r.left, r.top, rc, rc, 0, 0);
    blend(dc, scratch, bits, w, r.right - rc, r.top, rc, rc, CORNER_MAX, 0);
    blend(dc, scratch, bits, w, r.left, r.bottom - rc, rc, rc, 0, CORNER_MAX);
    blend(dc, scratch, bits, w, r.right - rc, r.bottom - rc, rc, rc, CORNER_MAX, CORNER_MAX);
    true
}

/// Fills `r` (right / bottom exclusive) in colour `c`; `rad` > 0 rounds the corners (rad = corner diameter), anti-aliased
/// through GDI+. Plain GDI for square boxes and when GDI+ is not available.
pub(super) unsafe fn fill(dc: HDC, r: RECT, c: u32, rad: i32) {
    let rad = if style().square() { 0 } else { rad };
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    if rad <= 0 {
        use windows_sys::Win32::Graphics::Gdi::{DC_BRUSH, SetDCBrushColor};
        SetDCBrushColor(dc, c);
        FillRect(dc, &r, GetStockObject(DC_BRUSH) as HBRUSH);
        return;
    }
    // A dot (corners that meet across both sides) is all edge: GDI+ draws it, as the bar always has (the attention
    // marker's rim is tested pixel by pixel). Cards and pills, with straight sides, take the fast way.
    let d = (rad as f32).min(w).min(h) as i32;
    let dot = 2 * ((d + 1) / 2) >= w as i32 && 2 * ((d + 1) / 2) >= h as i32;
    if !dot && fast_round(dc, r, c, d) {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        let b = CreateSolidBrush(c);
        if rad <= 0 {
            FillRect(dc, &r, b);
        } else {
            let (ob, op) = (SelectObject(dc, b), SelectObject(dc, GetStockObject(NULL_PEN)));
            RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, rad, rad);
            SelectObject(dc, ob);
            SelectObject(dc, op);
        }
        DeleteObject(b);
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf); // pixel i spans [i, i+1): straight edges stay crisp
    let (x, y, d) = (r.left as f32, r.top as f32, (rad as f32).min(w).min(h));
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    let mut br: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(0xFF00_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255), &mut br); // COLORREF -> ARGB
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

/// Bars lit at time `ms` while charging: 0, 1 … 4, over again.
pub(super) fn charge_bars(ms: u64) -> i32 {
    (ms / CHARGE_STEP_MS % (CHARGE_BARS as u64 + 1)) as i32
}

/// The inside of the battery outlined by `b`: the level; while charging bars that fill up one by one, as on an old Nokia;
/// full and still plugged in, the level with a bolt.
pub(super) unsafe fn battery_level(dc: HDC, b: RECT, pct: i32, ac: bool, col: u32) {
    let (left, top, bottom, w) = (b.left + sc(2), b.top + sc(2), b.bottom - sc(2), b.right - b.left - sc(4));
    if ac && pct < 100 {
        let gap = sc(1).max(1);
        for k in 0..charge_bars(now_ms()) {
            let (l, r) = (left + (w + gap) * k / CHARGE_BARS, left + (w + gap) * (k + 1) / CHARGE_BARS - gap);
            fill(dc, RECT { left: l, top, right: r, bottom }, col, sc(1));
        }
        return;
    }
    fill(dc, RECT { left, top, right: left + (w * pct / 100).max(sc(1)), bottom }, col, sc(2));
    if ac {
        bolt(dc, RECT { top: b.top - sc(4), bottom: b.bottom + sc(4), ..b });
    }
}

/// A solid charging bolt filling the height of `r`, centred; its border in the bar colour keeps it readable on the green fill.
pub(super) unsafe fn bolt(dc: HDC, r: RECT) {
    use windows_sys::Win32::Graphics::Gdi as g;
    let (h, cx) = (r.bottom - r.top, (r.left + r.right) / 2);
    let w = h * 2 / 3;
    // corners in tenths of the bolt's box
    let pts = [(6, 0), (0, 6), (4, 6), (3, 10), (10, 4), (6, 4), (8, 0)].map(|(x, y)| POINT { x: cx - w / 2 + w * x / 10, y: r.top + h * y / 10 });
    let (pen, brush) = (g::CreatePen(g::PS_SOLID, sc(1).max(1), pal().bg), g::CreateSolidBrush(pal().text));
    let (op, ob) = (g::SelectObject(dc as _, pen), g::SelectObject(dc as _, brush));
    g::Polygon(dc as _, pts.as_ptr() as _, pts.len() as i32);
    g::SelectObject(dc as _, op);
    g::SelectObject(dc as _, ob);
    g::DeleteObject(pen);
    g::DeleteObject(brush);
}

pub(super) unsafe fn text(dc: HDC, s: &str, mut r: RECT, c: u32, flags: u32) {
    SetTextColor(dc, c);
    let w = wide(s);
    DrawTextW(dc, w.as_ptr(), -1, &mut r, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
}

pub(super) unsafe fn icon_of(h: HWND) -> HICON {
    for which in [1usize, 2] {
        // ICON_BIG, ICON_SMALL2
        let mut r = 0usize;
        SendMessageTimeoutW(h, WM_GETICON, which, 0, SMTO_ABORTIFHUNG, 40, &mut r);
        if r != 0 {
            return r as HICON;
        }
    }
    let c = GetClassLongPtrW(h, GCLP_HICON);
    (if c != 0 { c } else { GetClassLongPtrW(h, GCLP_HICONSM) }) as HICON
}

/// Anchor the attention marker to the icon so it follows hover, press and DPI scaling.
pub(super) unsafe fn task_icon(dc: HDC, icon: HICON, x: i32, y: i32, size: i32, attention: bool, wins: &[HWND]) {
    if size <= 0 {
        return;
    }
    if !icon.is_null() {
        icon_contrast::draw(dc, x, y, icon, size); // faint glyphs get a backing (#533)
    }
    let badge = overlay_for(wins);
    if !badge.is_null() {
        let d = (size * 3 / 5).max(1);
        DrawIconEx(dc, x + size - d, y + size - d, badge, d, d, 0, null_mut(), DI_NORMAL);
    } else if let Some(n) = discord_for(wins) {
        count_badge(dc, x, y, size, &discord::label(n));
    } else if attention && size >= 6 {
        let d = ((size * 2 + 2) / 5).max(5);
        let rim = (d / 8).max(1);
        // Let the dot overlap the corner slightly, within the button's side padding.
        let shift = ((d + 2) / 4).min(sc(3));
        let right = x + size + shift;
        let top = (y - shift).max(0);
        let r = RECT { left: right - d, top, right, bottom: top + d };
        fill(dc, r, pal().bg, d);
        fill(dc, RECT { left: r.left + rim, top: r.top + rim, right: r.right - rim, bottom: r.bottom - rim }, BAD, d - 2 * rim);
    }
}

pub(super) fn mark_colors<T>(f: impl FnOnce(&mut HashMap<String, u32>) -> T) -> T {
    MARK_COLORS.with_borrow_mut(|m| f(m.get_or_insert_with(|| parse_mark_colors(&std::fs::read_to_string(appdata_file("topbar-app-colors.txt")).unwrap_or_default()))))
}

pub(super) fn parse_mark_colors(s: &str) -> HashMap<String, u32> {
    s.lines().filter_map(|l| { let (k, v) = l.split_once('\t')?; Some((k.to_string(), u32::from_str_radix(v.trim(), 16).ok().filter(|&c| c <= 0xFF_FF_FF)?)) }).filter(|(k, _)| !k.is_empty()).collect()
}

pub(super) unsafe fn mark_color(wins: &[HWND]) -> Option<u32> {
    let exe = exe_of(*wins.first()?);
    mark_colors(|m| m.get(&exe).copied())
}

pub(super) fn set_mark_color(exe: &str, c: Option<u32>) {
    mark_colors(|m| {
        match c { Some(c) => _ = m.insert(exe.to_string(), c), None => _ = m.remove(exe) }
        let _ = std::fs::write(appdata_file("topbar-app-colors.txt"), m.iter().map(|(k, v)| format!("{k}\t{v:06X}\n")).collect::<String>());
    });
    unsafe {
        InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        second::invalidate();
    }
}

/// The running-app mark in the chosen style (Settings: Running app mark). `r` is the default pill, `along` the button's
/// length along the bar. Returns false when nothing was drawn or the mark is not the pill (no second pill next to it).
pub(crate) unsafe fn app_mark(dc: HDC, mut r: RECT, along: i32, wins: &[HWND], col: u32, active: bool, vertical: bool) -> bool {
    let style = opt(Opt::IndicatorStyle);
    if style >= 3 || wins.is_empty() {
        return false;
    }
    let col = mark_color(wins).map_or(col, |c| if active { c } else { mix(pal().bg, c, 0.65) });
    if style != 0 {
        let len = if style == 1 { sc(if active { 6 } else { 4 }) } else { along - sc(10) }.max(1);
        if vertical { let m = (r.top + r.bottom) / 2; (r.top, r.bottom) = (m - len / 2, m - len / 2 + len) } else { let m = (r.left + r.right) / 2; (r.left, r.right) = (m - len / 2, m - len / 2 + len) }
    }
    fill(dc, r, col, sc(3));
    style == 0
}

/// A red pill with a number over the icon's top right corner.
pub(super) unsafe fn count_badge(dc: HDC, x: i32, y: i32, size: i32, label: &str) {
    let h = sc(14).max(9);
    let w = (sc(7) * label.len() as i32 + sc(6)).max(h);
    let l = x + size - w / 2 - sc(2);
    let t = (y - h / 3).max(0);
    fill(dc, RECT { left: l - 1, top: t - 1, right: l + w + 1, bottom: t + h + 1 }, pal().bg, h + 2);
    fill(dc, RECT { left: l, top: t, right: l + w, bottom: t + h }, BAD, h);
    let font = CreateFontW(-sc(10).max(7), 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
    let prev = SelectObject(dc, font as HGDIOBJ);
    let old = GetTextColor(dc);
    text(dc, label, RECT { left: l, top: t, right: l + w, bottom: t + h }, 0xFF_FF_FF, DT_CENTER);
    SetTextColor(dc, old);
    SelectObject(dc, prev);
    DeleteObject(font as HGDIOBJ);
}

/// The side bar: the same layout as the bottom one, run along the height (top to bottom: gear, search, Start, pins and windows,
/// tray, system, clock), icons only.
pub(super) unsafe fn paint_vert(dc: HDC, cr: RECT, fonts: [HFONT; 4]) {
    let [f_txt, f_small, f_glyph, f_bold] = fonts;
    let l = layout(cr.bottom);
    let fg = GetForegroundWindow();
    let (lft, rgt) = (sc(6), cr.right - sc(6));
    let cx = (lft + rgt) / 2;
    let left = i18n::style::side() == i18n::style::Side::Left;
    let hot = HOT.get();
    let active_bg = mix(pal().active, pal().accent, 0.12);
    let cell = |y: i32, len: i32| RECT { left: lft, top: y, right: rgt, bottom: y + len };

    paint_lead(dc, &l, hot, f_glyph, cell);

    BTNS.with_borrow(|btns| {
        for (i, b) in btns.iter().take(PRIMARY_N.get()).enumerate() {
            let y = l.btn_pos(i as i32);
            let r = cell(y, l.bw);
            let mid = y + l.bw / 2;
            let act = b.wins.contains(&fg);
            let att = !act && FLASH.with_borrow(|f| b.wins.iter().any(|w| f.contains(w))); // flashing: lit until it is activated
            let (th, ta, tp) = (hv(i as i32, hot == i as i32), hv(2000 + i as i32, act), press_t(i as i32));
            if th > 0.01 || ta > 0.01 || tp > 0.0 {
                fill(dc, r, mix(mix(mix(pal().bg, pal().hover, th), active_bg, ta), pal().accent, 0.5 * tp), sc(8));
            }
            if att {
                fill(dc, r, mix(pal().bg, pal().accent, 0.4), sc(8));
            }
            if i == 0 {
                let t = ((icon_sc(8) as f32) * (1.0 + 0.12 * th) * (1.0 - 0.2 * tp)) as i32;
                let g = sc(1).max(1);
                let tint = [mix(pal().accent, pal().text, 0.35), mix(pal().accent, pal().text, 0.15), mix(pal().accent, pal().text, 0.15), pal().accent];
                for (k, (dx, dy)) in [(-1, -1), (0, -1), (-1, 0), (0, 0)].into_iter().enumerate() {
                    let (px, py) = (cx + if dx < 0 { -t - g } else { g }, mid + if dy < 0 { -t - g } else { g });
                    fill(dc, RECT { left: px, top: py, right: px + t, bottom: py + t }, tint[k], sc(3));
                }
                continue;
            }
            let ic = match b.pin {
                Some(p) => PINS.with_borrow(|pins| pins.get(p).map_or(null_mut(), |p| p.icon)),
                None => b.icon,
            };
            let ic = if ic.is_null() { b.wins.first().map_or(ic, |&w| icon_of(w)) } else { ic }; // a pin whose icon failed to load (#91)
            // no pop-in: an icon is always drawn at the size it was loaded at (the 260 ms zoom read as "the icons
            // changed size when the app opened")
            let isz = (icon_px().min(l.bw - sc(6)) as f32 * (1.0 - 0.10 * tp)) as i32;
            task_icon(dc, ic, cx - isz / 2, mid - isz / 2, isz, att, &b.wins);
            if !b.wins.is_empty() {
                // the running-app pill stands on the edge facing the screen's border
                let min = b.wins.iter().all(|&w| IsIconic(w) != 0);
                let pl = sc(6) + (sc(12) as f32 * ta) as i32;
                let col = if act || att { pal().accent } else if min { mix(pal().dim, pal().bg, 0.45) } else { pal().dim };
                let px = if left { sc(1) } else { cr.right - sc(4) };
                app_mark(dc, RECT { left: px, top: mid - pl / 2, right: px + sc(3), bottom: mid + pl / 2 }, l.bw, &b.wins, col, act || att, true);
            }
        }
    });

    fill(dc, RECT { left: cx - sc(9), top: l.apps.0 - sc(5), right: cx + sc(9), bottom: l.apps.0 - sc(5) + 1 }, pal().line, 0);

    let has_chevron = tray::chevron_shown();
    if has_chevron {
        glow(dc, TAPP, hot == TAPP, cell(l.apps.0, sc(24)), pal().bg, pal().hover, sc(8));
        let turn = ease(hv(TF_KEY, IsWindowVisible(TRAYFLY.get()) != 0));
        chevron(dc, cx, l.apps.0 + sc(12), icon_sc(5), if left { 90.0 } else { 270.0 } + 180.0 * turn, mix(pal().text, pal().accent, turn));
    }
    SelectObject(dc, f_txt);
    let bar = bar_idx();
    TAPPS.with_borrow(|t| {
        for (k, &ix) in bar.iter().enumerate() {
            let (id, ti) = (k + 1, &t[ix]);
            let y = l.apps.0 + tray::tray_slot(k, has_chevron) as i32 * sc(24);
            glow(dc, TAPP + id as i32, hot == TAPP + id as i32, cell(y, sc(24)), pal().bg, pal().hover, sc(8));
            if !ti.icon.is_null() {
                let r = tray::main_icon_bounds(cr, y);
                let size = r.right - r.left;
                icon_contrast::draw(dc, r.left, r.top, ti.icon, size);
            }
        }
    });

    paint_power(dc, &l, hot, f_glyph, cell);
    glow(dc, LANG, hot == LANG, cell(l.sys.0, sc(lang_slot())), pal().bg, pal().hover, sc(8));
    let grp = cell(l.sys.0 + sc(lang_slot() + 2), l.sys.1 - l.sys.0 - sc(lang_slot() + 2));
    let (tg, pg) = (hv(SYS_GRP, matches!(hot, WIFI_I | VOL_I | BAT_I) || fly::is_open(fly::Kind::Quick)), press_t(WIFI_I).max(press_t(VOL_I)).max(press_t(BAT_I)));
    if tg > 0.01 || pg > 0.0 {
        fill(dc, grp, mix(mix(pal().bg, pal().hover, tg), pal().accent, 0.5 * pg), sc(8));
    }
    SelectObject(dc, f_bold);
    LANG_LABEL.with_borrow(|label| text(dc, label, cell(l.sys.0, sc(lang_slot())), pal().text, DT_CENTER));
    let y0 = l.sys.0 + sc(lang_slot());
    net_icon(dc, cx, y0 + sc(SYS_WIFI) / 2, icon_sc(17), f_glyph);
    SelectObject(dc, f_glyph);
    let (vol, muted) = VOL.get();
    let vg = if muted || vol == 0 { "\u{E74F}" } else if vol < 34 { "\u{E993}" } else if vol < 67 { "\u{E994}" } else { "\u{E995}" };
    let y1 = y0 + sc(SYS_WIFI);
    text(dc, vg, cell(y1, sc(SYS_VOL)), if muted { BAD } else { pal().text }, DT_CENTER);
    let (pct, ac) = BAT.get();
    if pct >= 0 {
        let col = if ac { GOOD } else if pct <= 15 { BAD } else { pal().text };
        let (bw, bh) = (icon_sc(SYS_BAT_W), icon_sc(11));
        let (bx, by) = (cx - bw / 2 - sc(1), y1 + sc(SYS_VOL));
        fill(dc, RECT { left: bx, top: by, right: bx + bw, bottom: by + bh }, col, sc(4));
        fill(dc, RECT { left: bx + sc(1), top: by + sc(1), right: bx + bw - sc(1), bottom: by + bh - sc(1) }, mix(pal().bg, pal().hover, tg), sc(3));
        battery_level(dc, RECT { left: bx, top: by, right: bx + bw, bottom: by + bh }, pct, ac, col);
        fill(dc, RECT { left: bx + bw + sc(1), top: by + sc(3), right: bx + bw + sc(3), bottom: by + bh - sc(3) }, col, sc(1));
        SelectObject(dc, f_small);
        text(dc, &format!("{pct}%"), cell(y1 + sc(SYS_VOL + SYS_BAT_W + 8), sc(18)), pal().text, DT_CENTER);
    }

    let cb = cell(l.clock.0, l.clock.1 - l.clock.0);
    glow(dc, CLOCK, hot == CLOCK || fly::is_open(fly::Kind::Cal), cb, pal().bg, pal().hover, sc(8));
    let (tm, dt) = clock_texts();
    let mid = (cb.top + cb.bottom) / 2;
    SelectObject(dc, f_bold);
    text(dc, &tm, RECT { left: cb.left, top: cb.top, right: cb.right - note_badge_room(), bottom: mid + sc(1) }, pal().text, DT_CENTER);
    SelectObject(dc, f_small);
    text(dc, &dt, RECT { left: cb.left, top: mid - sc(1), right: cb.right - note_badge_room(), bottom: cb.bottom }, mix(pal().dim, pal().text, 0.35), DT_CENTER);
    note_badge(dc, cb);
}

thread_local! {
    static BADGE_FONT: Cell<(HFONT, u64)> = const { Cell::new((null_mut(), 0)) }; // the count's font, by scale and face
    static BADGE_T0: Cell<(usize, u64)> = const { Cell::new((0, 0)) }; // the count drawn last, and when it last came up from 0
}

/// The room the count of unseen notifications takes at the right of the clock (0: no count): the clock's cell grows by
/// it, and the time and date stay centred in the rest.
pub(super) fn note_badge_room() -> i32 {
    match if opt(Opt::NoNoteBadge) == 0 { notif::unread() } else { 0 } {
        0 => 0,
        1..=9 => sc(20),
        _ => sc(26),
    }
}

/// How many notifications came that the user has not looked at, as a small pill at the right of the clock `cb`, beside
/// the time and date: Windows' own count went with its taskbar. It pops in when it first shows (Windows' animation
/// setting allowing).
pub(super) unsafe fn note_badge(dc: HDC, cb: RECT) {
    let n = if opt(Opt::NoNoteBadge) == 0 { notif::unread() } else { 0 };
    let (last, t0) = BADGE_T0.get();
    let now = now_ms();
    let t0 = if last == 0 && n > 0 { now } else { t0 };
    BADGE_T0.set((n, t0));
    if n == 0 {
        return;
    }
    let mut anim: i32 = 1;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut anim as *mut i32 as *mut _, 0);
    let t = if anim == 0 { 1.0 } else { (now.saturating_sub(t0) as f32 / 180.0).min(1.0) };
    if t < 1.0 {
        BUSY.set(true);
    }
    let grow = 0.4 + 0.6 * ease_out(t);
    let label = if n > 9 { "9+".to_string() } else { n.to_string() };
    let (bh, bw) = (sc(15), if n > 9 { sc(21) } else { sc(15) });
    let (cx, cy) = (cb.right - note_badge_room() / 2 - sc(1), (cb.top + cb.bottom) / 2);
    let (hw, hh) = (((bw as f32 * grow) as i32 / 2).max(1), ((bh as f32 * grow) as i32 / 2).max(1));
    let r = RECT { left: cx - hw, top: cy - hh, right: cx + hw, bottom: cy + hh };
    fill(dc, RECT { left: r.left - sc(2), top: r.top - sc(2), right: r.right + sc(2), bottom: r.bottom + sc(2) }, pal().bg, bh + sc(4)); // a ring of the bar's colour around it
    fill(dc, r, pal().accent, bh);
    if t >= 0.6 {
        let key = (SCALE.get().to_bits() as u64) << 1 ^ key_of(ui_face());
        let (mut f, k) = BADGE_FONT.get();
        if f.is_null() || k != key {
            if !f.is_null() {
                DeleteObject(f);
            }
            f = CreateFontW(-sc(10), 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
            BADGE_FONT.set((f, key));
        }
        let of = SelectObject(dc, f);
        text(dc, &label, r, readable_on(pal().accent), DT_CENTER);
        SelectObject(dc, of);
    }
}

/// Black or white, whichever reads better on `bg` (a COLORREF).
fn readable_on(bg: u32) -> u32 {
    let (r, g, b) = ((bg & 255) as f32, (bg >> 8 & 255) as f32, (bg >> 16 & 255) as f32);
    if 0.299 * r + 0.587 * g + 0.114 * b > 150.0 { 0 } else { 0xFF_FF_FF }
}

pub(super) fn key_of(v: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish() | 1 // never 0, the "empty" key
}

/// The bar's background for this size, side and style, redrawn only when one of them changes.
pub(super) unsafe fn bg_layer(wdc: HDC, cr: RECT) -> HDC {
    let h = cr.bottom;
    let p = pal();
    let key = key_of((cr.right, h, vert(), at_top(), i18n::style::side() == i18n::style::Side::Left, style().light(), format!("{:?}", style()), [p.bg, p.text, p.line, p.accent], SCALE.get().to_bits()));
    let (mut dc, mut bmp, k) = BG.get();
    if k == key && !dc.is_null() {
        return dc;
    }
    if dc.is_null() {
        dc = CreateCompatibleDC(wdc);
    }
    if !bmp.is_null() {
        DeleteObject(bmp);
    }
    bmp = CreateCompatibleBitmap(wdc, cr.right, h);
    SelectObject(dc, bmp); // the DC's first bitmap is the stock 1x1 one: nothing to give back
    BG.set((dc, bmp, key));
    // frosted-glass look: a hairline on top, a faint light catch under it, then the panel colour fading in
    let lit = mix(pal().bg, pal().text, 0.045);
    if vert() {
        fill(dc, cr, pal().bg, 0);
    } else {
        for y in 0..h {
            fill(dc, RECT { left: 0, top: y, right: cr.right, bottom: y + 1 }, mix(lit, pal().bg, (y as f32 / sc(18) as f32).min(1.0)), 0);
        }
    }
    winrust_common::style::backdrop(dc, cr, sc(100) as f32 / 100.0);
    if vert() {
        // the hairline faces the windows
        let x = if i18n::style::side() == i18n::style::Side::Left { cr.right - 1 } else { 0 };
        fill(dc, RECT { left: x, top: 0, right: x + 1, bottom: h }, pal().line, 0);
    }
    let edge = if at_top() { h - 1 } else { 0 }; // the hairline faces the windows
    if !vert() {
        fill(dc, RECT { left: 0, top: edge, right: cr.right, bottom: edge + 1 }, pal().line, 0);
    }
    if !at_top() && !vert() {
        fill(dc, RECT { left: 0, top: 1, right: cr.right, bottom: 2 }, mix(pal().bg, pal().text, 0.08), 0);
    }
    dc
}

pub(super) fn bar_fonts_key(scale: f32, ui: &str, icon: &str, icon_size: u8) -> u64 {
    key_of((scale.to_bits(), ui, icon, icon_size))
}

/// The bar's four fonts, made again only when the scale, icon size or style's faces change.
pub(super) unsafe fn bar_fonts() -> [HFONT; 4] {
    let icon_size = i18n::style::icon_size();
    let pct = match opt(Opt::FontPct) { 0 => 100, p => p as i32 }; // text only (#240)
    let key = bar_fonts_key(SCALE.get(), ui_face(), winrust_common::style::icon_face(), icon_size) ^ pct as u64;
    let (fonts, k) = FONTS.get();
    if k == key {
        return fonts;
    }
    fonts.iter().filter(|f| !f.is_null()).for_each(|&f| {
        DeleteObject(f);
    });
    let (face, gface) = (wide(ui_face()), wide(winrust_common::style::icon_face()));
    let font = |f: &[u16], px: i32, wt: i32| CreateFontW(-sc(px), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, f.as_ptr());
    let icon_px = (16.0 * icon_size as f32 / 100.0).round() as i32;
    let fonts = [font(&face, 13 * pct / 100, 400), font(&face, 12 * pct / 100, 400), font(&gface, icon_px, 400), font(&face, 13 * pct / 100, 600)];
    FONTS.set((fonts, key));
    fonts
}

/// A layered window is driven either by SetLayeredWindowAttributes or by UpdateLayeredWindow; changing over takes a
/// fresh WS_EX_LAYERED. GetLayeredWindowAttributes succeeds only in the first mode.
pub(super) unsafe fn layer(hwnd: HWND, per_pixel: bool) {
    if (GetLayeredWindowAttributes(hwnd, null_mut(), null_mut(), null_mut()) != 0) == per_pixel {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
    }
    if !per_pixel {
        SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
    }
    InvalidateRect(hwnd, null(), 0);
}

/// The bar's back buffer. For per-pixel alpha it is a 32-bit DIB whose pixels `present` can read.
pub(crate) unsafe fn back_buffer(wdc: HDC, w: i32, h: i32, per_pixel: bool) -> (HBITMAP, *mut u32) {
    if !per_pixel {
        return (CreateCompatibleBitmap(wdc, w, h), null_mut());
    }
    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    (bmi.bmiHeader.biWidth, bmi.bmiHeader.biHeight) = (w.max(1), -h.max(1));
    (bmi.bmiHeader.biPlanes, bmi.bmiHeader.biBitCount) = (1, 32);
    let mut bits = null_mut();
    let bmp = CreateDIBSection(wdc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    (bmp, bits as *mut u32)
}

/// The background alone, taken before anything is drawn over it; empty without per-pixel alpha.
pub(crate) unsafe fn background(bits: *mut u32, w: i32, h: i32) -> Vec<u32> {
    if bits.is_null() {
        return Vec::new();
    }
    GdiFlush();
    let px = std::slice::from_raw_parts_mut(bits, (w.max(1) * h.max(1)) as usize);
    px.iter_mut().for_each(|p| *p &= 0x00FF_FFFF);
    px.to_vec()
}

/// One premultiplied pixel: the background fades to `a`, whatever was drawn over it stays solid. GDI leaves alpha 0
/// on what it draws, so a pixel counts as drawn when its colour differs from the background's.
pub(super) fn composite_pixel(bg: u32, fg: u32, a: u8) -> u32 {
    let (rgb, fa, a) = (fg & 0x00FF_FFFF, fg >> 24, a as u32);
    if fa == 0 {
        if rgb != bg {
            return 0xFF00_0000 | rgb;
        }
        let ch = |s: u32| (((bg >> s) & 255) * a / 255) << s;
        return (a << 24) | ch(16) | ch(8) | ch(0);
    }
    // drawn with alpha (icons): keep it, scaled-down background showing through the rest
    let out = fa + a * (255 - fa) / 255;
    let ch = |s: u32| {
        let less = ((bg >> s) & 255) * (255 - fa) * (255 - a) / (255 * 255);
        ((rgb >> s) & 255).saturating_sub(less).min(out) << s
    };
    (out << 24) | ch(16) | ch(8) | ch(0)
}

/// Puts the back buffer on screen: a plain copy, or with per-pixel alpha `alpha` of 255 for the background.
pub(crate) unsafe fn present(hwnd: HWND, wdc: HDC, dc: HDC, bits: *mut u32, bg: &[u32], cr: RECT, alpha: u8) -> bool {
    if bits.is_null() {
        return BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY) != 0;
    }
    GdiFlush();
    let px = std::slice::from_raw_parts_mut(bits, bg.len());
    px.iter_mut().zip(bg).for_each(|(p, &b)| *p = composite_pixel(b, *p, alpha));
    let size = SIZE { cx: cr.right, cy: cr.bottom };
    let from = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    UpdateLayeredWindow(hwnd, null_mut(), null(), &size, dc, &from, 0, &blend, ULW_ALPHA) != 0
}

/// The background's alpha for the chosen bar opacity.
pub(crate) fn bar_alpha() -> u8 {
    (255 * i18n::style::bar_opacity() as u32 / 100) as u8
}

pub(super) unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(hwnd, &mut cr);
    let h = cr.bottom;
    BUSY.set(false);
    let alpha = bar_alpha();
    let dc = CreateCompatibleDC(wdc);
    let (bmp, bits) = back_buffer(wdc, cr.right, h, alpha < 255);
    let old = SelectObject(dc, bmp);
    // the background (gradient, facets, hairlines) is the same every frame: drawn once per size / style, then copied
    BitBlt(dc, 0, 0, cr.right, h, bg_layer(wdc, cr), 0, 0, SRCCOPY);
    let bg = background(bits, cr.right, h);
    SetBkMode(dc, TRANSPARENT as i32);
    let [f_txt, f_small, f_glyph, f_bold] = bar_fonts();
    let of = SelectObject(dc, f_txt);

    'horiz: {

    if vert() {
        paint_vert(dc, cr, [f_txt, f_small, f_glyph, f_bold]);
        break 'horiz;
    }
    let l = layout(cr.right);
    let fg = GetForegroundWindow();
    let (top, bot) = (sc(4), h - sc(4));
    let mid = (top + bot) / 2;
    let cell = |x: i32, w: i32| RECT { left: x, top, right: x + w, bottom: bot };
    // a button being dragged follows the pointer (drawn last, on top); the others glide to their slots
    let dragging = BUTTON_DRAG.with_borrow(|d| d.as_ref().filter(|d| d.moved).map(|d| (d.button.clone(), d.cur_x - d.grab)));
    let hot = if dragging.is_some() { -1 } else { HOT.get() };
    let active_bg = mix(pal().active, pal().accent, 0.12); // the focused app's button: a hint of the accent, not plain grey

    paint_lead(dc, &l, hot, f_glyph, cell);

    // Start, pinned apps, open windows (center)
    SelectObject(dc, f_txt);
    BTNS.with_borrow(|btns| {
        let n = btns.len().min(PRIMARY_N.get());
        let keys: Vec<Option<DragButton>> = (0..n).map(|i| if i == 0 { None } else { key_for_button(&btns[i]) }).collect();
        let mut order: Vec<usize> = (0..n).collect();
        if let Some((d, _)) = &dragging {
            if let Some(p) = keys.iter().position(|k| k.as_ref() == Some(d)) { order.remove(p); order.push(p); }
        }
        for i in order {
            let b = &btns[i];
            let lifted = dragging.as_ref().is_some_and(|(d, _)| keys[i].as_ref() == Some(d));
            let x = if lifted {
                let x = dragging.as_ref().map_or(0, |d| d.1).clamp(l.x0, (l.apps.0 - l.bw).max(l.x0));
                SLIDE.with_borrow_mut(|v| if let Some(e) = v.iter_mut().find(|(k, _)| Some(k) == keys[i].as_ref()) { e.1 = x as f32 }); // dropping glides from here
                x
            } else if i == 0 { l.btn_pos(0) } else { slide_x(&keys[i], l.btn_pos(i as i32)) };
            let bw = l.btn_width(i as i32);
            let r = RECT { left: x, top, right: x + bw, bottom: bot };
            let labeled = show_labels() && i > 0 && !b.wins.is_empty() && bw > l.bw + sc(16);
            let act = b.wins.contains(&fg);
            let att = !act && FLASH.with_borrow(|f| b.wins.iter().any(|w| f.contains(w))); // flashing: lit until it is activated
            let (th, ta, tp) = (if lifted { 1.0 } else { hv(i as i32, hot == i as i32) }, hv(2000 + i as i32, act), press_t(i as i32));
            if th > 0.01 || ta > 0.01 || tp > 0.0 {
                let base = if labeled { mix(pal().bg, pal().text, 0.05) } else { pal().bg };
                fill(dc, r, mix(mix(mix(base, pal().hover, th), active_bg, ta), pal().accent, 0.5 * tp), sc(8));
            } else if labeled {
                fill(dc, r, mix(pal().bg, pal().text, 0.05), sc(8));
            }
            if att {
                fill(dc, r, mix(pal().bg, pal().accent, 0.4), sc(8));
            }
            if i == 0 {
                // Windows logo in four tiles, lit from the top left; grows a little on hover, squeezes on click
                let t = ((icon_sc(8) as f32) * (1.0 + 0.12 * th) * (1.0 - 0.2 * tp)) as i32;
                let (g, cx) = (sc(1).max(1), (r.left + r.right) / 2);
                let tint = [mix(pal().accent, pal().text, 0.35), mix(pal().accent, pal().text, 0.15), mix(pal().accent, pal().text, 0.15), pal().accent];
                for (k, (dx, dy)) in [(-1, -1), (0, -1), (-1, 0), (0, 0)].into_iter().enumerate() {
                    let (px, py) = (cx + if dx < 0 { -t - g } else { g }, mid + if dy < 0 { -t - g } else { g });
                    fill(dc, RECT { left: px, top: py, right: px + t, bottom: py + t }, tint[k], sc(3));
                }
                continue;
            }
            let ic = match b.pin {
                Some(p) => PINS.with_borrow(|pins| pins.get(p).map_or(null_mut(), |p| p.icon)),
                None => b.icon,
            };
            let ic = if ic.is_null() { b.wins.first().map_or(ic, |&w| icon_of(w)) } else { ic }; // a pin whose icon failed to load (#91)
            if labeled {
                let isz = (icon_px().min(labeled_icon_cap()).min((bot - top - sc(8)).max(sc(12))) as f32 * (1.0 - 0.10 * tp)) as i32;
                let ix = x + sc(8);
                task_icon(dc, ic, ix, mid - isz / 2 - sc(1) - (sc(1) as f32 * th) as i32, isz, att, &b.wins);
                let min = b.wins.iter().all(|&w| IsIconic(w) != 0);
                let tc = if act || att { pal().text } else if min { mix(pal().dim, pal().text, 0.3) } else { mix(pal().text, pal().dim, 0.15) };
                text(dc, &b.title, RECT { left: ix + isz + sc(6), top, right: x + bw - sc(8), bottom: bot - sc(2) }, tc, DT_LEFT);
                let pw = sc(8) + (sc(16) as f32 * ta) as i32;
                let py = bot - sc(4);
                let col = if act || att { pal().accent } else if min { mix(pal().dim, pal().bg, 0.45) } else { pal().dim };
                app_mark(dc, RECT { left: x + (bw - pw) / 2, top: py, right: x + (bw + pw) / 2, bottom: py + sc(3) }, bw, &b.wins, col, act || att, false);
            } else {
                // squeezes a little on click, lifts a pixel on hover; the size itself never changes
                let isz = (icon_px().min(bw - sc(6)).min(bot - top - sc(4)) as f32 * (1.0 - 0.10 * tp)) as i32;
                task_icon(dc, ic, x + (bw - isz) / 2, mid - isz / 2 - sc(2) - (sc(1) as f32 * th) as i32, isz, att, &b.wins);
                if !b.wins.is_empty() {
                    let min = b.wins.iter().all(|&w| IsIconic(w) != 0);
                    let pw = sc(6) + (sc(12) as f32 * ta) as i32; // the running-app pill stretches when its window is active
                    let py = bot - sc(4);
                    let col = if act || att { pal().accent } else if min { mix(pal().dim, pal().bg, 0.45) } else { pal().dim };
                    let pill = app_mark(dc, RECT { left: x + (bw - pw) / 2, top: py, right: x + (bw + pw) / 2, bottom: py + sc(3) }, bw, &b.wins, col, act || att, false);
                    if pill && b.wins.len() > 1 {
                        // a second, shorter pill: more than one window behind this button
                        let col = mark_color(&b.wins).map_or(col, |c| if act || att { c } else { mix(pal().bg, c, 0.65) });
                        fill(dc, RECT { left: x + (bw + pw) / 2 + sc(2), top: py, right: x + (bw + pw) / 2 + sc(5), bottom: py + sc(3) }, col, sc(3));
                    }
                }
            }
        }
        SLIDE.with_borrow_mut(|v| v.retain(|(k, _)| keys.iter().any(|x| x.as_ref() == Some(k)))); // closed windows leave no entry
    });

    // a hairline between the app buttons and the tray side
    fill(dc, RECT { left: l.apps.0 - sc(5), top: mid - sc(9), right: l.apps.0 - sc(5) + 1, bottom: mid + sc(9) }, pal().line, 0);

    // tray apps
    let has_chevron = tray::chevron_shown();
    if has_chevron {
        glow(dc, TAPP, hot == TAPP, cell(l.apps.0, sc(24)), pal().bg, pal().hover, sc(8));
        SelectObject(dc, f_glyph);
        let open_tf = IsWindowVisible(TRAYFLY.get()) != 0;
        let turn = ease(hv(TF_KEY, open_tf)); // the chevron turns over as the flyout opens, and back
        let cc = cell(l.apps.0, sc(24));
        chevron(dc, (cc.left + cc.right) / 2, mid, icon_sc(5), if at_top() { 180.0 } else { 0.0 } + 180.0 * turn, mix(pal().text, pal().accent, turn));
    }
    SelectObject(dc, f_txt);
    let bar = bar_idx();
    TAPPS.with_borrow(|t| {
        for (k, &ix) in bar.iter().enumerate() {
            let (id, ti) = (k + 1, &t[ix]);
            let x = l.apps.0 + tray::tray_slot(k, has_chevron) as i32 * sc(24);
            glow(dc, TAPP + id as i32, hot == TAPP + id as i32, cell(x, sc(24)), pal().bg, pal().hover, sc(8));
            if !ti.icon.is_null() {
                let r = tray::main_icon_bounds(cr, x);
                let size = r.right - r.left;
                icon_contrast::draw(dc, r.left, r.top, ti.icon, size);
            }
        }
    });

    widgets::paint(dc, l.wid.0, top, bot);
    // system group: language on its own, then one pill for wifi + volume + battery (like Windows 11: they open one panel)
    paint_power(dc, &l, hot, f_glyph, |s, len| RECT { left: s, top, right: s + len, bottom: bot });
    let tb = RECT { left: l.sys.0, top, right: l.sys.1, bottom: bot };
    glow(dc, LANG, hot == LANG, cell(tb.left, sc(lang_slot())), pal().bg, pal().hover, sc(8));
    let grp = RECT { left: tb.left + sc(lang_slot() + 2), top, right: tb.right, bottom: bot };
    let (tg, pg) = (hv(SYS_GRP, matches!(hot, WIFI_I | VOL_I | BAT_I) || fly::is_open(fly::Kind::Quick)), press_t(WIFI_I).max(press_t(VOL_I)).max(press_t(BAT_I)));
    if tg > 0.01 || pg > 0.0 {
        fill(dc, grp, mix(mix(pal().bg, pal().hover, tg), pal().accent, 0.5 * pg), sc(8));
    }
    let x = tb.left + sc(lang_slot());
    SelectObject(dc, f_bold);
    LANG_LABEL.with_borrow(|label| text(dc, label, cell(tb.left, sc(lang_slot())), pal().text, DT_CENTER));
    net_icon(dc, x + sc(SYS_WIFI) / 2, mid, icon_sc(17), f_glyph);
    SelectObject(dc, f_glyph);
    let (vol, muted) = VOL.get();
    let vg = if muted || vol == 0 { "\u{E74F}" } else if vol < 34 { "\u{E993}" } else if vol < 67 { "\u{E994}" } else { "\u{E995}" };
    let xv = x + sc(SYS_WIFI);
    text(dc, vg, cell(xv, sc(SYS_VOL)), if muted { BAD } else { pal().text }, DT_CENTER);
    let (pct, ac) = BAT.get();
    if pct >= 0 {
        let x = xv + sc(SYS_VOL);
        let col = if ac { GOOD } else if pct <= 15 { BAD } else { pal().text };
        let (bw, bh) = (icon_sc(SYS_BAT_W), icon_sc(11));
        let by = mid - bh / 2;
        fill(dc, RECT { left: x, top: by, right: x + bw, bottom: by + bh }, col, sc(4)); // outline
        fill(dc, RECT { left: x + sc(1), top: by + sc(1), right: x + bw - sc(1), bottom: by + bh - sc(1) }, mix(pal().bg, pal().hover, tg), sc(3));
        battery_level(dc, RECT { left: x, top: by, right: x + bw, bottom: by + bh }, pct, ac, col);
        fill(dc, RECT { left: x + bw + sc(1), top: by + sc(3), right: x + bw + sc(3), bottom: by + bh - sc(3) }, col, sc(1)); // terminal nub
        SelectObject(dc, f_txt);
        text(dc, &format!("{pct}%"), cell(x + bw + sc(8), sc(SYS_BAT_PCT)), pal().text, DT_LEFT);
    }

    // time (semibold) over the date (dimmed); the cell is as wide as the wider line, so both get the same air
    let cb = cell(l.clock.0, l.clock.1 - l.clock.0);
    glow(dc, CLOCK, hot == CLOCK || fly::is_open(fly::Kind::Cal), cb, pal().bg, pal().hover, sc(8));
    let (tm, dt) = clock_texts();
    SelectObject(dc, f_bold);
    text(dc, &tm, RECT { left: cb.left, top: cb.top, right: cb.right - note_badge_room(), bottom: mid + sc(1) }, pal().text, DT_CENTER);
    SelectObject(dc, f_small);
    text(dc, &dt, RECT { left: cb.left, top: mid - sc(1), right: cb.right - note_badge_room(), bottom: cb.bottom }, mix(pal().dim, pal().text, 0.35), DT_CENTER);
    note_badge(dc, cb);
    }

    present(hwnd, wdc, dc, bits, &bg, cr, alpha);
    SelectObject(dc, of);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    if BUSY.get() {
        SetTimer(hwnd, 4, 16, None); // next animation frame
    } else {
        KillTimer(hwnd, 4);
    }
    // the charging bars move: a repaint per step, only while charging
    let (pct, ac) = BAT.get();
    if ac && (0..100).contains(&pct) {
        SetTimer(hwnd, 9, CHARGE_STEP_MS as u32, None);
    } else {
        KillTimer(hwnd, 9);
    }
    EndPaint(hwnd, &ps);
}

#[cfg(test)]
mod fast_fill_tests {
    use super::*;

    #[test]
    fn a_rounded_fill_is_three_disjoint_rectangles_and_four_corners() {
        let r = RECT { left: 10, top: 20, right: 210, bottom: 120 };
        let (p, rc) = round_parts(r, 16).unwrap();
        assert_eq!(rc, 8);
        let area = |r: &RECT| ((r.right - r.left) * (r.bottom - r.top)).max(0);
        assert_eq!(p.iter().map(area).sum::<i32>() + 4 * rc * rc, area(&r), "nothing twice, nothing left out");
        let overlap = |a: &RECT, b: &RECT| a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
        assert!(!overlap(&p[0], &p[1]) && !overlap(&p[0], &p[2]) && !overlap(&p[1], &p[2]));
        // a pill whose corners would overlap, and a huge corner, go to GDI+
        assert!(round_parts(RECT { left: 0, top: 0, right: 100, bottom: 7 }, 7).is_none());
        assert!(round_parts(RECT { left: 0, top: 0, right: 400, bottom: 400 }, 200).is_none());
        assert!(round_parts(RECT { left: 0, top: 0, right: 100, bottom: 36 }, 36).is_some(), "an even pill");
    }

    #[test]
    fn corners_are_round_and_symmetric() {
        let c = corner_cover(16);
        assert_eq!(c.len(), 64);
        assert_eq!(c[0], 0, "the outer corner is outside");
        assert_eq!(c[63], 255, "next to the body: inside");
        for j in 0..8 {
            for i in 0..8 {
                assert_eq!(c[j * 8 + i], c[i * 8 + j]);
            }
        }
        assert!(c.iter().any(|&a| a > 0 && a < 255), "an anti-aliased edge");
    }
}
