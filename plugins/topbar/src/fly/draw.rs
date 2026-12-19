//! topbar flyouts: drawing the flyouts.
//! (split out of fly.rs; shares its items through `super::*`).

mod pages;
use pages::*;
pub(super) use pages::cached_icon; // the right-click menu's header shows the app's icon
use super::*;

/// A raised rounded surface: a hairline edge (a soft shadow on the light style) around `base`.
pub(super) unsafe fn surface(dc: HDC, rc: RECT, base: u32, rad: i32) {
    let light = style().light();
    if light {
        fill(dc, RECT { top: rc.top + sc(1), bottom: rc.bottom + sc(2), ..rc }, mix(pal().bg, pal().dim, 0.16), rad);
    }
    let edge = if light { mix(pal().bg, pal().line, 0.9) } else { mix(base, pal().text, 0.07) };
    if !style().square() && fast_surface(dc, rc, edge, base, rad.min(rc.right - rc.left).min(rc.bottom - rc.top)) {
        return; // the edge and the base in one pass
    }
    fill(dc, rc, edge, rad);
    fill(dc, RECT { left: rc.left + 1, top: rc.top + 1, right: rc.right - 1, bottom: rc.bottom - 1 }, base, rad - 2);
}

/// The hairline edge of a card: the light style draws a line, the dark one lifts the base a little.
pub(super) fn edge(base: u32) -> u32 {
    if style().light() { mix(pal().bg, pal().line, 0.9) } else { mix(base, pal().text, 0.07) }
}

/// A raised rounded surface with an explicit edge: the tiles of the quick panel turn their edge accent-coloured
/// when the switch is on.
pub(super) unsafe fn panel(dc: HDC, rc: RECT, base: u32, edge: u32, rad: i32) {
    if style().light() {
        fill(dc, RECT { top: rc.top + sc(1), bottom: rc.bottom + sc(2), ..rc }, mix(pal().bg, pal().dim, 0.16), rad);
    }
    if !style().square() && fast_surface(dc, rc, edge, base, rad.min(rc.right - rc.left).min(rc.bottom - rc.top)) {
        return; // the edge and the base in one pass
    }
    fill(dc, rc, edge, rad);
    fill(dc, inset(rc, 1), base, (rad - 2).max(2));
}

pub(super) fn inset(rc: RECT, d: i32) -> RECT {
    RECT { left: rc.left + d, top: rc.top + d, right: rc.right - d, bottom: rc.bottom - d }
}

/// Fills a rounded rect with a semi-transparent ARGB colour through GDI+ (used for overlays and drag highlights).
pub(super) unsafe fn fill_alpha(dc: HDC, rc: RECT, argb: u32, rad: i32) {
    fill_outline_alpha(dc, rc, argb, 0, 0.0, rad);
}

/// Fills and/or outlines a rounded rect with semi-transparent ARGB colours through GDI+.
pub(super) unsafe fn fill_outline_alpha(dc: HDC, rc: RECT, fill_argb: u32, stroke_argb: u32, stroke_w: f32, rad: i32) {
    let rad = if style().square() { 0 } else { rad };
    let (w, h) = ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let (x, y, d) = (rc.left as f32, rc.top as f32, (rad as f32).min(w).min(h).max(1.0));
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    if fill_argb != 0 {
        let mut br: *mut GpSolidFill = null_mut();
        GdipCreateSolidFill(fill_argb, &mut br);
        GdipFillPath(g, br as *mut GpBrush, path);
        GdipDeleteBrush(br as *mut GpBrush);
    }
    if stroke_argb != 0 && stroke_w > 0.0 {
        let mut pen: *mut GpPen = null_mut();
        GdipCreatePen1(stroke_argb, stroke_w, UnitPixel, &mut pen);
        windows_sys::Win32::Graphics::GdiPlus::GdipDrawPath(g, pen, path);
        GdipDeletePen(pen);
    }
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

pub(super) unsafe fn paint(hw: HWND, k: Kind) {
    // what Windows was told changed: all of it, or a hover's places (render_parts draws each alone)
    let parts = update_parts(hw);
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hw, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(hw, &mut cr);
    render_parts(wdc, cr, k, if parts.is_empty() { std::slice::from_ref(&ps.rcPaint) } else { &parts });
    KillTimer(hw, 2);
    // something still moves: drawn again at the next refresh of the screen, all of it or only where it moves (a frame
    // asked for a hover is drawn now)
    let places = DAMAGE.take();
    let more = !places.is_empty();
    PAINT_NEXT.set(BUSY.get());
    RECTS_NEXT.set(if BUSY.get() { Vec::new() } else { places });
    if BUSY.get() || LIGHT_NEXT.get() || more {
        request_frame(hw);
    }
    EndPaint(hw, &ps);
}

thread_local! {
    // the frame drawn off screen, kept while its size holds: (dc, bitmap, its old bitmap, width, height)
    static BACK: Cell<(HDC, HBITMAP, HGDIOBJ, i32, i32)> = const { Cell::new((null_mut(), null_mut(), null_mut(), 0, 0)) };
    // the flyouts' fonts, kept while the scale and the faces hold
    #[allow(clippy::type_complexity)]
    static FONTS: RefCell<Option<((u32, Vec<u16>, Vec<u16>), [HFONT; 10])>> = const { RefCell::new(None) };
}

/// The back buffer for a frame `w` × `h` like `wdc`: the one from the last frame when the size is the same (false), else
/// a new one (true: nothing is drawn in it yet).
unsafe fn back(wdc: HDC, w: i32, h: i32) -> (HDC, bool) {
    let (dc, _, _, bw, bh) = BACK.get();
    if !dc.is_null() && (bw, bh) == (w, h) {
        return (dc, false);
    }
    free_back();
    // a 32-bit DIB section: icons and corners are blended straight into its pixels (see paint.rs `blend`)
    let (bmp, bits) = dib(w, h);
    let dc = CreateCompatibleDC(wdc);
    let old = SelectObject(dc, bmp);
    set_direct(dc, bits, w, h);
    BACK.set((dc, bmp, old, w, h));
    (dc, true)
}

/// The pixels of the frame last drawn (the benchmark holds a part drawn alone against the whole frame).
pub(super) unsafe fn back_pixels() -> Vec<u32> {
    let (dc, _, _, w, h) = BACK.get();
    windows_sys::Win32::Graphics::Gdi::GdiFlush();
    match direct_target(dc) {
        Some((bits, ..)) if !dc.is_null() => std::slice::from_raw_parts(bits, (w * h) as usize).to_vec(),
        _ => Vec::new(),
    }
}

thread_local! {
    // the last full frame without its lit edges (RGB lighting draws them on a copy of it): dc, bitmap, old, w, h
    static LAYER: Cell<(HDC, HBITMAP, HGDIOBJ, i32, i32)> = const { Cell::new((null_mut(), null_mut(), null_mut(), 0, 0)) };
}

/// RGB lighting (Bar settings): 0 off, 1 wave, 2 breathing, 3 cycle; and one cycle's length, ms.
pub(super) fn lighting() -> (u32, u64) {
    let period = match crate::opt(crate::Opt::StartRgbSpeed) {
        1 => 8000,
        2 => 2000,
        _ => 4000,
    };
    (crate::opt(crate::Opt::StartRgb).min(3), period)
}

/// The colour of the `k`-th of `n` lit cards at `now` (its own colour `own` breathes; with animations off, time stands).
pub(super) fn lit_color(mode: u32, period: u64, now: u64, k: usize, n: usize, own: Option<u32>, base: u32) -> u32 {
    match mode {
        2 => mix(base, own.unwrap_or(pal().accent), crate::color::breath(now, period)),
        3 => crate::color::from_hsv(crate::color::rgb_hue(now, period, k, n, false), 0.8, 1.0),
        _ => crate::color::from_hsv(crate::color::rgb_hue(now, period, k, n, true), 0.8, 1.0),
    }
}

/// The lit edges and stripes of the last full frame, at `now`.
unsafe fn draw_lights(dc: HDC, now: u64) {
    let (mode, period) = lighting();
    let clip = LIT_CLIP.get();
    let saved = SaveDC(dc);
    IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
    LIT.with_borrow(|lit| {
        let n = lit.len();
        for &(card, stripe, base, k, own) in lit {
            let c = lit_color(mode, period, now, k, n, own, base);
            if card.right > card.left && !ring(dc, card, c, base, sc(2), sc(12)) {
                fill_outline_alpha(dc, card, 0, 0xFF00_0000 | rgb_of(c), sc(2) as f32, sc(12));
            }
            if let Some(s) = stripe {
                fill(dc, s, c, sc(4));
            }
        }
    });
    RestoreDC(dc, saved);
}

/// A COLORREF as the RGB of a GDI+ colour.
fn rgb_of(c: u32) -> u32 {
    (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255)
}

/// A frame where only the lights move: the layer of the last full frame, the lights over it, to the window.
pub(super) unsafe fn light_frame(hw: HWND) {
    let wdc = GetDC(hw);
    let ok = light_into(wdc);
    ReleaseDC(hw, wdc);
    if !ok {
        RedrawWindow(hw, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
    }
}

/// The lights over the layer, copied to `wdc`; false without a layer of this size.
pub(super) unsafe fn light_into(wdc: HDC) -> bool {
    let (bdc, _, _, w, h) = BACK.get();
    let (ldc, _, _, lw, lh) = LAYER.get();
    if bdc.is_null() || ldc.is_null() || (w, h) != (lw, lh) {
        return false;
    }
    BitBlt(bdc, 0, 0, w, h, ldc, 0, 0, SRCCOPY);
    draw_lights(bdc, now_ms());
    menu_over(bdc);
    BitBlt(wdc, 0, 0, w, h, bdc, 0, 0, SRCCOPY);
    true
}

/// Start's right-click menu, when it is open, over a lighting-only frame.
unsafe fn menu_over(dc: HDC) {
    if !menu_open() {
        return;
    }
    let saved = SaveDC(dc);
    SetBkMode(dc, TRANSPARENT as i32);
    let [f_txt, f_small, f_glyph, _, _, f_semi, ..] = fonts();
    paint_start_menu(dc, f_txt, f_small, f_glyph, f_semi, role_fonts()[crate::fonts::TEXT]);
    RestoreDC(dc, saved);
}

/// The frame just drawn (lit edges left out) kept as the layer the lights go over.
unsafe fn keep_layer(dc: HDC, w: i32, h: i32) {
    let (mut ldc, _, _, lw, lh) = LAYER.get();
    if ldc.is_null() || (lw, lh) != (w, h) {
        free_layer();
        let b = dib(w, h).0; // a DIB like the back buffer: copying between them is a plain copy
        ldc = CreateCompatibleDC(dc);
        let old = SelectObject(ldc, b);
        LAYER.set((ldc, b, old, w, h));
    }
    BitBlt(ldc, 0, 0, w, h, dc, 0, 0, SRCCOPY);
}

fn free_layer() {
    let (dc, bmp, old, _, _) = LAYER.replace((null_mut(), null_mut(), null_mut(), 0, 0));
    if !dc.is_null() {
        unsafe {
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
        }
    }
}

/// Lets the back buffer go (the flyout closed: a big Start's is several MB).
pub(super) fn free_back() {
    free_layer();
    LAST_LAYOUT.set(None);
    LIGHT_NEXT.set(false);
    let (dc, bmp, old, _, _) = BACK.replace((null_mut(), null_mut(), null_mut(), 0, 0));
    if !dc.is_null() {
        set_direct(null_mut(), null_mut(), 0, 0);
        unsafe {
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
        }
    }
}

thread_local! {
    // Start's fonts for its headings, app names and text, when chosen (fonts.rs): (scale, generation) -> fonts
    static ROLE_FONTS: RefCell<Option<((u32, u64), [Option<HFONT>; 3])>> = const { RefCell::new(None) };
}

/// The fonts chosen for Start's headings, app names and text (None: the theme's, as before).
pub(super) unsafe fn role_fonts() -> [Option<HFONT>; 3] {
    let key = (SCALE.get().to_bits(), crate::fonts::generation());
    ROLE_FONTS.with_borrow_mut(|cache| {
        if let Some((k, f)) = cache.as_ref() {
            if *k == key {
                return *f;
            }
            for x in f.iter().flatten() {
                DeleteObject(*x);
            }
        }
        forget_fits(); // labels measured in the old fonts
        let f = [0, 1, 2].map(|r| crate::fonts::pick(r).map(|p| CreateFontW(-sc(p.size), 0, 0, 0, p.weight, 0, 0, 0, 1, 0, 0, 5, 0, wide(&p.family).as_ptr())));
        *cache = Some((key, f));
        f
    })
}

/// The ten fonts of the flyouts in this scale and these faces, made once.
pub(super) unsafe fn fonts() -> [HFONT; 10] {
    let key = (SCALE.get().to_bits(), wide(ui_face()), wide(winrust_common::style::icon_face()));
    FONTS.with_borrow_mut(|cache| {
        if let Some((k, f)) = cache.as_ref() {
            if *k == key {
                return *f;
            }
            for x in f {
                DeleteObject(*x);
            }
        }
        forget_fits(); // the labels were measured in the old fonts
        let font = |f: &[u16], px: i32, wt: i32| CreateFontW(-sc(px), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, f.as_ptr());
        let (face, gface) = (&key.1, &key.2);
        let f = [font(face, 13, 400), font(face, 12, 400), font(gface, 16, 400), font(face, 15, 600), font(face, 34, 600), font(face, 13, 600), font(face, 18, 700), font(gface, 11, 400), font(face, 12, 600), font(face, 11, 400)];
        *cache = Some((key, f));
        f
    })
}

/// One whole frame of flyout `k`, drawn off screen and copied to `wdc` (the window's, or the benchmark's bitmap).
pub(super) unsafe fn render(wdc: HDC, cr: RECT, k: Kind) {
    render_parts(wdc, cr, k, &[cr]);
}

/// A frame of flyout `k` where `parts` (client px) changed: each drawn on its own (render_in), or the whole frame once
/// one of them has to be.
pub(super) unsafe fn render_parts(wdc: HDC, cr: RECT, k: Kind, parts: &[RECT]) {
    DAMAGE.with_borrow_mut(Vec::clear);
    let mut busy = false;
    for &p in parts {
        let whole = render_in(wdc, cr, k, p);
        busy |= BUSY.get();
        if whole {
            break;
        }
    }
    BUSY.set(busy);
}

/// A frame of flyout `k` where `part` (client px) changed. In Start, when that is less than all of it (a hover, a fade,
/// the right-click menu), only the part is drawn again, over the last frame, and copied: everything in it from the
/// background up, so it comes out as a whole frame would. Anything else is a whole frame (true).
unsafe fn render_in(wdc: HDC, cr: RECT, k: Kind, part: RECT) -> bool {
    BUSY.set(false);
    lap("idle");
    let (dc, fresh) = back(wdc, cr.right, cr.bottom);
    let part = RECT { left: part.left.max(0), top: part.top.max(0), right: part.right.min(cr.right), bottom: part.bottom.min(cr.bottom) };
    // a part alone: in Start, over a last frame of this size, with no RGB lighting moving (its layer is a whole frame)
    let whole = (part.left, part.top, part.right, part.bottom) == (cr.left, cr.top, cr.right, cr.bottom);
    // (and nothing moving that wants a whole frame: a fold, a glide)
    let partial = k == Kind::Start && !fresh && !whole && !PAINT_NEXT.get() && part.right > part.left && part.bottom > part.top && !(lighting().0 != 0 && animations_on());
    let part = if partial { part } else { cr };
    FRAME_CLIP.set(partial.then_some(part));
    // the back buffer's DC lives on between frames: no clip or other state may carry over
    SelectClipRgn(dc, null_mut());
    let frame_state = SaveDC(dc);
    if partial {
        IntersectClipRect(dc, part.left, part.top, part.right, part.bottom);
    }
    // the corners outside the rounded panel start from nothing again (they keep the last frame otherwise)
    let c = sc(16);
    for (x, y) in [(0, 0), (cr.right - c, 0), (0, cr.bottom - c), (cr.right - c, cr.bottom - c)] {
        fill(dc, RECT { left: x, top: y, right: x + c, bottom: y + c }, 0, 0);
    }
    let rim = if style().light() { mix(pal().bg, pal().dim, 0.3) } else { mix(pal().bg, pal().text, 0.12) };
    // not under Start's group cards: they fill those pixels again (about a third of a big Start's frame)
    let bg_state = SaveDC(dc);
    if k == Kind::Start {
        for c in start_covered(size(k).0) {
            ExcludeClipRect(dc, c.left, c.top, c.right, c.bottom);
        }
    }
    if style().square() || !fast_surface(dc, cr, rim, pal().bg, sc(16)) {
        fill(dc, cr, rim, sc(16));
        fill(dc, inset(cr, 1), pal().bg, sc(16));
    }
    winrust_common::style::backdrop(dc, inset(cr, 1), sc(100) as f32 / 100.0);
    RestoreDC(dc, bg_state);
    lap("background");
    SetBkMode(dc, TRANSPARENT as i32);
    let [f_txt, f_small, f_glyph, f_title, _f_big, f_semi, _f_head, f_gs, f_label, f_tiny] = fonts();
    let of = SelectObject(dc, f_txt);
    let (w, h) = size(k);
    lap("setup");
    // hover highlight that fades; the key is the element's position (flyout keys start at 1_000_000)

    match k {
        Kind::Quick => paint_quick(dc, k, w, h, f_txt, f_small, f_glyph, f_semi, f_gs, f_tiny),
        Kind::Cal => paint_cal(dc, w, f_txt, f_small, f_glyph, f_title, f_semi, f_gs, f_label),
        Kind::Wifi => paint_wifi(dc, k, w, f_txt, f_small, f_glyph, f_title, f_semi, f_gs),
        Kind::Menu => paint_menu(dc, k, w, f_txt, f_small, f_glyph, f_title, f_gs),
        Kind::Start => paint_start(dc, k, w, h, f_txt, f_small, f_glyph, f_semi, f_title, f_label),
    }
    // RGB lighting that moves: this frame without its lit edges (and without the right-click menu) is kept, the edges go
    // on top, then the menu. The lighting-only frames in between draw the same (light_into), so the lights never go over
    // the menu and an open menu costs no full frames
    let lit = k == Kind::Start && lighting().0 != 0 && animations_on() && LIT.with_borrow(|l| !l.is_empty());
    LIGHT_NEXT.set(lit);
    if lit {
        keep_layer(dc, cr.right, cr.bottom);
        draw_lights(dc, now_ms());
        LAST_LIGHT.set(now_ms());
    }
    if k == Kind::Start && menu_open() {
        paint_start_menu(dc, f_txt, f_small, f_glyph, f_semi, role_fonts()[crate::fonts::TEXT]);
    }
    // this frame's own hit rectangles took it; the hover's take it until the next frame (clicks and drags lay Start out
    // again)
    LAST_LAYOUT.set(FRAME_LAYOUT.take().map(|l| (w, l)));
    lap("overlays");
    BitBlt(wdc, part.left, part.top, part.right - part.left, part.bottom - part.top, dc, part.left, part.top, SRCCOPY);
    lap("blit");
    SelectObject(dc, of);
    RestoreDC(dc, frame_state);
    FRAME_CLIP.set(None);
    lap("teardown");
    !partial
}
