//! topbar: the colour picker for Start's group cards, in the bar's own style. A saturation/brightness square and a hue
//! slider, Hex / RGB / HSL fields kept in step both ways (real edit controls: screen readers, IME, clipboard), an
//! eyedropper that picks any pixel on any screen (hold its button and drag, with a magnifier), the palette, the theme's
//! accent and recent colours, and a preview of a card with the contrast its heading gets. Changes show at once; Cancel
//! puts the old colour back, Done keeps the new one.
//! Keys: Tab moves (Shift+Tab back), arrows nudge the square or the slider (Shift: bigger steps), Enter = Done,
//! Esc = Cancel (or stops the eyedropper).

use super::*;
use crate::color::*;
use std::rc::Rc;

const CLASS: &str = "WinRustColorPicker";
const W: i32 = 380;
const H: i32 = 564;
const SQ: (i32, i32, i32, i32) = (16, 16, 364, 196); // the saturation/brightness square: left, top, right, bottom
const HUE: (i32, i32, i32, i32) = (16, 208, 364, 226);
const CARD: (i32, i32, i32, i32) = (16, 240, 236, 334); // the preview card (the magnifier while picking)
const FIELD_LABELS: [i32; 2] = [346, 398];
const FIELD_TOPS: [i32; 2] = [362, 414];
const FIELD_H: i32 = 28;
// (left, right, row) of each field: Hex, Red, Green, Blue, Hue, Saturation, Lightness
const FIELDS: [(i32, i32, usize); 7] = [(16, 120, 0), (132, 192, 0), (204, 264, 0), (276, 336, 0), (16, 76, 1), (88, 148, 1), (160, 220, 1)];
const PICK: (i32, i32, i32, i32) = (232, 414, 364, 442);
const SWATCH_TOP: i32 = 458;
const SWATCH: i32 = 20;
const SWATCH_STEP: i32 = 26;
const BUTTONS: [(i32, i32); 3] = [(16, 150), (196, 276), (288, 364)]; // Theme colour, Cancel, Done
const BUTTON_Y: (i32, i32) = (516, 550);

/// What gets the colours: Some(colour) or None (the theme's look), and whether it is the last one (Done, Cancel).
pub(crate) type OnPick = Rc<dyn Fn(Option<u32>, bool)>;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Square,
    Hue,
    Swatch(usize),
    Pick,
    Button(usize),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Focus {
    Square,
    Hue,
    Field(usize),
    Pick,
    Button(usize),
}

const ORDER: [Focus; 13] = [Focus::Square, Focus::Hue, Focus::Field(0), Focus::Field(1), Focus::Field(2), Focus::Field(3), Focus::Field(4), Focus::Field(5), Focus::Field(6), Focus::Pick, Focus::Button(0), Focus::Button(1), Focus::Button(2)];

struct State {
    hwnd: HWND,
    owner: HWND,
    from_start: bool,
    title: String,
    hsv: (f32, f32, f32), // kept as HSV: a grey keeps its hue while the square is dragged through it
    original: Option<u32>,
    theme: u32,
    on_pick: OnPick,
    edits: [HWND; 7],
    bad: [bool; 7],
    updating: bool,
    drag: Option<Hit>,
    before_pick: (f32, f32, f32),
    loupe: Option<POINT>,
    focus: Focus,
    keys: bool,
    hover: Option<Hit>,
    swatches: Vec<u32>,
    square: (HBITMAP, i32, f32), // the square's picture, its width and the hue it was made for
    strip: (HBITMAP, i32),
    fonts: [HFONT; 3], // body, small, semibold
    brushes: [(HBRUSH, u32); 2], // the edits' and the labels' backgrounds
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
    static EDIT_OLD: Cell<isize> = const { Cell::new(0) };
}

fn recent_file() -> std::path::PathBuf {
    appdata_file("topbar-color-recent.txt")
}

/// The recent colours, newest first.
pub(crate) fn recent() -> Vec<u32> {
    std::fs::read_to_string(recent_file()).unwrap_or_default().lines().filter_map(parse_hex).take(10).collect()
}

/// `c` first in `list`, without repeats, ten at most.
pub(crate) fn remember(list: &[u32], c: u32) -> Vec<u32> {
    std::iter::once(c).chain(list.iter().copied().filter(|&x| x != c)).take(10).collect()
}

/// The swatches: the palette (or the vivid first one), the theme's accent, and the recent colours.
fn swatches() -> Vec<u32> {
    let pal_ = crate::fly::card_palette().unwrap_or(&PALETTES[0]);
    let mut v: Vec<u32> = pal_.colors.to_vec();
    v.push(pal().accent);
    for c in recent() {
        if !v.contains(&c) {
            v.push(c);
        }
    }
    v.truncate(26);
    v
}

/// Is `h` the picker (Start stays open while the picker takes the focus from it).
pub(crate) fn owns(h: HWND) -> bool {
    !h.is_null() && ST.with_borrow(|s| s.as_ref().is_some_and(|s| s.hwnd == h))
}

fn rect((l, t, r, b): (i32, i32, i32, i32)) -> RECT {
    RECT { left: sc(l), top: sc(t), right: sc(r), bottom: sc(b) }
}

fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn field_rect(i: usize) -> RECT {
    let (l, r, row) = FIELDS[i];
    rect((l, FIELD_TOPS[row], r, FIELD_TOPS[row] + FIELD_H))
}

fn swatch_rect(k: usize) -> RECT {
    let (col, row) = ((k % 13) as i32, (k / 13) as i32);
    let (x, y) = (16 + col * SWATCH_STEP, SWATCH_TOP + row * SWATCH_STEP);
    rect((x, y, x + SWATCH, y + SWATCH))
}

fn button_rect(i: usize) -> RECT {
    rect((BUTTONS[i].0, BUTTON_Y.0, BUTTONS[i].1, BUTTON_Y.1))
}

fn button_label(i: usize) -> &'static str {
    match i {
        0 => t!("Цвет темы", "Theme colour", ja: "テーマの色", pt: "Cor do tema", zh: "主题颜色", es: "Color del tema", de: "Designfarbe", fr: "Couleur du thème"),
        1 => t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消", es: "Cancelar", de: "Abbrechen", fr: "Annuler"),
        _ => t!("Готово", "Done", ja: "完了", pt: "Concluído", zh: "完成", es: "Listo", de: "Fertig", fr: "Terminé"),
    }
}

fn field_label(i: usize) -> &'static str {
    match i {
        0 => "Hex",
        1 => t!("Красный", "Red", ja: "赤"),
        2 => t!("Зелёный", "Green", ja: "緑"),
        3 => t!("Синий", "Blue", ja: "青"),
        4 => t!("Тон", "Hue", ja: "色相"),
        5 => t!("Насыщ. %", "Sat %", ja: "彩度 %"),
        _ => t!("Светл. %", "Light %", ja: "明度 %"),
    }
}

/// The field texts for colour `c` (with the hue kept from `h` when the colour is grey).
pub(crate) fn field_texts(c: u32, h: f32) -> [String; 7] {
    let (r, g, b) = channels(c);
    let (hh, s, l) = to_hsl(c);
    let hue = if s == 0.0 { h } else { hh };
    [hex(c), r.to_string(), g.to_string(), b.to_string(), format!("{:.0}", hue), format!("{:.0}", s * 100.0), format!("{:.0}", l * 100.0)]
}

/// Colour `c` with field `i` changed to `text`; None when the text is not a value there.
pub(crate) fn from_field(c: u32, h: f32, i: usize, text: &str) -> Option<u32> {
    let t = text.trim();
    if i == 0 {
        return parse_hex(t);
    }
    let n: f32 = t.trim_end_matches('%').trim().parse().ok()?;
    let (r, g, b) = channels(c);
    let (hh, s, l) = to_hsl(c);
    let hue = if s == 0.0 { h } else { hh };
    let byte = |n: f32| (0.0..=255.0).contains(&n).then_some(n as u8);
    let pct = |n: f32| (0.0..=100.0).contains(&n).then_some(n / 100.0);
    Some(match i {
        1 => from_channels(byte(n)?, g, b),
        2 => from_channels(r, byte(n)?, b),
        3 => from_channels(r, g, byte(n)?),
        4 => from_hsl((0.0..=360.0).contains(&n).then_some(n)?, s, l),
        5 => from_hsl(hue, pct(n)?, l),
        _ => from_hsl(hue, s, pct(n)?),
    })
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    ST.with_borrow_mut(|s| s.as_mut().map(f))
}

fn current() -> Option<(u32, f32)> {
    with(|s| (from_hsv(s.hsv.0, s.hsv.1, s.hsv.2), s.hsv.0))
}

/// Opens the picker for `title`, starting at `start` (None: the theme's look, shown as `theme`). `on_pick` gets every
/// colour as it changes, and at the end the one kept (or the old one back). One picker at a time.
pub(crate) unsafe fn open(owner: HWND, title: &str, start: Option<u32>, theme: u32, on_pick: OnPick) {
    close_now(true); // a picker already open keeps what it has
    let hi = GetModuleHandleW(null());
    let class = wide(CLASS);
    let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() };
    RegisterClassW(&wc);
    let style = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let mut wr = RECT { left: 0, top: 0, right: sc(W), bottom: sc(H) };
    AdjustWindowRectEx(&mut wr, style, 0, WS_EX_TOPMOST);
    let (ww, wh) = (wr.right - wr.left, wr.bottom - wr.top);
    // beside what opened it (Start, Bar settings), on its screen
    let mut or: RECT = zeroed();
    GetWindowRect(owner, &mut or);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST), &mut mi);
    let a = mi.rcWork;
    let x = if or.right + sc(8) + ww <= a.right {
        or.right + sc(8)
    } else if or.left - sc(8) - ww >= a.left {
        or.left - sc(8) - ww
    } else {
        a.left + (a.right - a.left - ww) / 2
    };
    let y = or.top.min(a.bottom - wh).max(a.top);
    let hsv = to_hsv(start.unwrap_or(theme));
    let face = wide(ui_face());
    let font = |px: i32, wt: i32| CreateFontW(-sc(px), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
    let fonts = [font(14, 400), font(12, 400), font(13, 600)];
    ST.set(Some(State {
        hwnd: null_mut(),
        owner,
        from_start: owner == crate::fly::start_hwnd(),
        title: title.to_string(),
        hsv,
        original: start,
        theme,
        on_pick,
        edits: [null_mut(); 7],
        bad: [false; 7],
        updating: false,
        drag: None,
        before_pick: hsv,
        loupe: None,
        focus: Focus::Square,
        keys: false,
        hover: None,
        swatches: swatches(),
        square: (null_mut(), 0, -1.0),
        strip: (null_mut(), 0),
        fonts,
        brushes: [(null_mut(), 0); 2],
    }));
    let h = CreateWindowExW(WS_EX_TOPMOST, class.as_ptr(), wide(title).as_ptr(), style, x, y, ww, wh, owner, null_mut(), hi, null());
    if h.is_null() {
        if let Some(s) = ST.take() {
            for f in s.fonts {
                DeleteObject(f);
            }
        }
        return;
    }
    with(|s| s.hwnd = h);
    // the fields: a label (their accessible name) and an edit control each
    let mut edits = [null_mut(); 7];
    for (i, e) in edits.iter_mut().enumerate() {
        let (l, r, row) = FIELDS[i];
        let lab = CreateWindowExW(0, wide("STATIC").as_ptr(), wide(field_label(i)).as_ptr(), WS_CHILD | WS_VISIBLE, sc(l), sc(FIELD_LABELS[row]), sc(r - l), sc(15), h, null_mut(), hi, null());
        SendMessageW(lab, WM_SETFONT, fonts[1] as WPARAM, 0);
        let fr = field_rect(i);
        *e = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32, fr.left + sc(8), fr.top + (fr.bottom - fr.top - sc(18)) / 2, fr.right - fr.left - sc(16), sc(18), h, null_mut(), hi, null());
        SendMessageW(*e, WM_SETFONT, fonts[0] as WPARAM, 0);
        EDIT_OLD.set(SetWindowLongPtrW(*e, GWLP_WNDPROC, edit_proc as *const () as isize));
    }
    with(|s| s.edits = edits);
    sync_fields(None);
    crate::settings::frame_in_style(h);
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
}

/// Closes the picker: `keep` the colour it shows (Done), or put the old one back (Cancel).
unsafe fn close_now(keep: bool) {
    let Some((h, f, c, orig, from_start)) = with(|s| (s.hwnd, s.on_pick.clone(), from_hsv(s.hsv.0, s.hsv.1, s.hsv.2), s.original, s.from_start)) else { return };
    if keep {
        let rec = remember(&recent(), c);
        let _ = std::fs::write(recent_file(), rec.iter().map(|&c| format!("{}\n", hex(c))).collect::<String>());
        f(Some(c), true);
    } else {
        f(orig, true);
    }
    finish(h, from_start);
}

/// "Theme colour": the group (or the cards) back to the theme's look.
unsafe fn use_theme() {
    let Some((h, f, from_start)) = with(|s| (s.hwnd, s.on_pick.clone(), s.from_start)) else { return };
    f(None, true);
    finish(h, from_start);
}

unsafe fn finish(h: HWND, from_start: bool) {
    if let Some(s) = ST.take() {
        for f in s.fonts {
            DeleteObject(f);
        }
        for b in [s.square.0, s.strip.0, s.brushes[0].0, s.brushes[1].0] {
            if !b.is_null() {
                DeleteObject(b);
            }
        }
    }
    if !h.is_null() && IsWindow(h) != 0 {
        DestroyWindow(h);
    }
    // back to Start, so that it closes again when something else is clicked
    let start = crate::fly::start_hwnd();
    if from_start && !start.is_null() && IsWindow(start) != 0 {
        SetForegroundWindow(start);
    }
}

/// A new colour from the square, the slider, a swatch, a field or the eyedropper (HSV), shown everywhere at once.
unsafe fn set_hsv(hsv: (f32, f32, f32), except: Option<usize>) {
    let Some(f) = with(|s| {
        s.hsv = (hsv.0.rem_euclid(360.0), hsv.1.clamp(0.0, 1.0), hsv.2.clamp(0.0, 1.0));
        s.on_pick.clone()
    }) else { return };
    sync_fields(except);
    if let Some((c, _)) = current() {
        f(Some(c), false);
    }
    repaint();
}

unsafe fn set_color(c: u32, except: Option<usize>) {
    let h = with(|s| s.hsv.0).unwrap_or(0.0);
    let (nh, ns, nv) = to_hsv(c);
    set_hsv((if ns == 0.0 { h } else { nh }, ns, nv), except);
}

/// The fields show the colour (but the one being typed in).
unsafe fn sync_fields(except: Option<usize>) {
    let Some((edits, c, h)) = with(|s| {
        s.updating = true;
        for (i, b) in s.bad.iter_mut().enumerate() {
            if Some(i) != except {
                *b = false;
            }
        }
        (s.edits, from_hsv(s.hsv.0, s.hsv.1, s.hsv.2), s.hsv.0)
    }) else { return };
    let texts = field_texts(c, h);
    for (i, e) in edits.iter().enumerate() {
        if Some(i) != except && !e.is_null() {
            SetWindowTextW(*e, wide(&texts[i]).as_ptr());
        }
    }
    with(|s| s.updating = false);
}

unsafe fn repaint() {
    if let Some(h) = with(|s| s.hwnd) {
        InvalidateRect(h, null(), 0);
    }
}

/// A picture `w` × `ht` px, each pixel the colour `at(x, y)` gives.
unsafe fn picture(w: i32, ht: i32, at: impl Fn(i32, i32) -> u32) -> HBITMAP {
    let (b, bits) = dib(w, ht);
    if b.is_null() || bits.is_null() {
        return b;
    }
    for y in 0..ht {
        for x in 0..w {
            let (r, g, bl) = channels(at(x, y));
            *bits.add((y * w + x) as usize) = 0xFF00_0000 | (r as u32) << 16 | (g as u32) << 8 | bl as u32;
        }
    }
    b
}

unsafe fn blit(dc: HDC, b: HBITMAP, r: RECT) {
    let src = CreateCompatibleDC(dc);
    let old = SelectObject(src, b);
    BitBlt(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, src, 0, 0, SRCCOPY);
    SelectObject(src, old);
    DeleteDC(src);
}

/// The square's and the slider's pictures, made again when the hue or the size changed.
unsafe fn pictures(sq: RECT, strip: RECT) -> (HBITMAP, HBITMAP) {
    let (w, h) = (sq.right - sq.left, sq.bottom - sq.top);
    let (sw, sh) = (strip.right - strip.left, strip.bottom - strip.top);
    let (old_sq, old_strip, hue) = with(|s| (s.square, s.strip, s.hsv.0)).unwrap_or(((null_mut(), 0, -1.0), (null_mut(), 0), 0.0));
    let square = if old_sq.0.is_null() || old_sq.1 != w || old_sq.2 != hue {
        if !old_sq.0.is_null() {
            DeleteObject(old_sq.0);
        }
        let b = picture(w, h, |x, y| from_hsv(hue, x as f32 / (w - 1).max(1) as f32, 1.0 - y as f32 / (h - 1).max(1) as f32));
        with(|s| s.square = (b, w, hue));
        b
    } else {
        old_sq.0
    };
    let strip_b = if old_strip.0.is_null() || old_strip.1 != sw {
        if !old_strip.0.is_null() {
            DeleteObject(old_strip.0);
        }
        let b = picture(sw, sh, |x, _| from_hsv(360.0 * x as f32 / sw as f32, 1.0, 1.0));
        with(|s| s.strip = (b, sw));
        b
    } else {
        old_strip.0
    };
    (square, strip_b)
}

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(h, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(h, &mut cr);
    let (sq, strip_r) = (rect(SQ), rect(HUE));
    let (square, strip_b) = pictures(sq, strip_r);
    let Some((hsv, fonts, keys, focus, hover, loupe, bad, swatches, title, original, theme, edits)) =
        with(|s| (s.hsv, s.fonts, s.keys, s.focus, s.hover, s.loupe, s.bad, s.swatches.clone(), s.title.clone(), s.original, s.theme, s.edits))
    else {
        EndPaint(h, &ps);
        return;
    };
    let dc = CreateCompatibleDC(wdc);
    let bmp = CreateCompatibleBitmap(wdc, cr.right, cr.bottom);
    let old = SelectObject(dc, bmp);
    SetBkMode(dc, TRANSPARENT as i32);
    let p = pal();
    let card = card();
    let line = mix(p.bg, p.text, 0.12);
    let [f_body, f_small, f_semi] = fonts;
    fill(dc, cr, p.bg, 0);
    let c = from_hsv(hsv.0, hsv.1, hsv.2);
    let ring = |r: RECT, rad: i32, on: bool| {
        if on {
            fill(dc, RECT { left: r.left - sc(4), top: r.top - sc(4), right: r.right + sc(4), bottom: r.bottom + sc(4) }, p.accent, rad + sc(8));
            fill(dc, RECT { left: r.left - sc(2), top: r.top - sc(2), right: r.right + sc(2), bottom: r.bottom + sc(2) }, p.bg, rad + sc(4));
        }
    };
    // the square, with a ring at (saturation, brightness) dark or light enough to stand out
    ring(sq, sc(4), keys && focus == Focus::Square);
    blit(dc, square, sq);
    let (mx, my) = (sq.left + (hsv.1 * (sq.right - sq.left - 1) as f32) as i32, sq.top + ((1.0 - hsv.2) * (sq.bottom - sq.top - 1) as f32) as i32);
    let mk = if luminance(c) > 0.45 { 0 } else { 0xFF_FFFF };
    let d = sc(16);
    fill(dc, RECT { left: mx - d / 2, top: my - d / 2, right: mx + d / 2, bottom: my + d / 2 }, mk, d);
    fill(dc, RECT { left: mx - d / 2 + sc(3), top: my - d / 2 + sc(3), right: mx + d / 2 - sc(3), bottom: my + d / 2 - sc(3) }, c, d);
    // the hue slider and its handle
    ring(strip_r, sc(4), keys && focus == Focus::Hue);
    blit(dc, strip_b, strip_r);
    let hx = strip_r.left + (hsv.0 / 360.0 * (strip_r.right - strip_r.left - 1) as f32) as i32;
    fill(dc, RECT { left: hx - sc(4), top: strip_r.top - sc(4), right: hx + sc(4), bottom: strip_r.bottom + sc(4) }, 0xFF_FFFF, sc(6));
    fill(dc, RECT { left: hx - sc(2), top: strip_r.top - sc(2), right: hx + sc(2), bottom: strip_r.bottom + sc(2) }, from_hsv(hsv.0, 1.0, 1.0), sc(4));

    // the preview: a card in this colour as Start draws it (the magnifier while picking from the screen)
    let cardr = rect(CARD);
    let tint = crate::fly::card_tint();
    let base = mix(mix(card, p.text, 0.03), c, tint);
    if let Some(pt) = loupe {
        let side = (cardr.bottom - cardr.top).min(cardr.right - cardr.left);
        let n = 13;
        let cell = side / n;
        let lr = RECT { left: cardr.left, top: cardr.top, right: cardr.left + cell * n, bottom: cardr.top + cell * n };
        let screen = GetDC(null_mut());
        SetStretchBltMode(dc, COLORONCOLOR);
        StretchBlt(dc, lr.left, lr.top, cell * n, cell * n, screen, pt.x - n / 2, pt.y - n / 2, n, n, SRCCOPY);
        ReleaseDC(null_mut(), screen);
        let mid = RECT { left: lr.left + cell * (n / 2), top: lr.top + cell * (n / 2), right: lr.left + cell * (n / 2 + 1), bottom: lr.top + cell * (n / 2 + 1) };
        let br = CreateSolidBrush(mk);
        FrameRect(dc, &mid, br);
        DeleteObject(br);
        SelectObject(dc, f_semi);
        text(dc, &hex(c), RECT { left: lr.right + sc(10), top: lr.top, right: cardr.right, bottom: lr.top + sc(24) }, p.text, DT_LEFT);
        SelectObject(dc, f_small);
        text(dc, t!("Отпустите, чтобы взять", "Release to pick", ja: "離して取得"), RECT { left: lr.right + sc(10), top: lr.top + sc(24), right: cardr.right, bottom: lr.top + sc(44) }, p.dim, DT_LEFT);
    } else {
        let bits = crate::opt(crate::Opt::StartCardParts) ^ 3;
        let edge_c = if bits & 2 != 0 { mix(c, base, 0.3) } else { mix(base, p.text, 0.07) };
        fill(dc, cardr, edge_c, sc(12));
        fill(dc, RECT { left: cardr.left + 1, top: cardr.top + 1, right: cardr.right - 1, bottom: cardr.bottom - 1 }, base, sc(10));
        if bits & 4 != 0 {
            fill(dc, RECT { left: cardr.left + sc(5), top: cardr.top + sc(10), right: cardr.left + sc(9), bottom: cardr.bottom - sc(10) }, c, sc(4));
        }
        let head = if bits & 1 != 0 { readable(c, base) } else { mix(p.dim, p.text, 0.6) };
        // the group's name from the title ("Colour for “Gaming”"), else "Group"
        let shown = title.split(['“', '«']).nth(1).map(|n| n.trim_end_matches(['”', '»']).to_string()).unwrap_or_else(|| t!("Группа", "Group", ja: "グループ").to_string());
        SelectObject(dc, f_semi);
        text(dc, &shown, RECT { left: cardr.left + sc(18), top: cardr.top + sc(8), right: cardr.right - sc(10), bottom: cardr.top + sc(30) }, head, DT_LEFT);
        for k in 0..4 {
            let x = cardr.left + sc(18) + k * sc(50);
            fill(dc, RECT { left: x, top: cardr.top + sc(40), right: x + sc(36), bottom: cardr.top + sc(76) }, mix(base, p.text, 0.1), sc(8));
        }
    }
    // before and after, and the contrast of the colour against its card
    let side_l = cardr.right + sc(12);
    let half = (sq.right - side_l) / 2;
    let was = original.unwrap_or(theme);
    fill(dc, RECT { left: side_l, top: cardr.top, right: side_l + half, bottom: cardr.top + sc(36) }, was, sc(8));
    fill(dc, RECT { left: side_l + half, top: cardr.top, right: side_l + 2 * half, bottom: cardr.top + sc(36) }, c, sc(8));
    SelectObject(dc, f_small);
    text(dc, t!("было", "before", ja: "前"), RECT { left: side_l, top: cardr.top + sc(38), right: side_l + half, bottom: cardr.top + sc(54) }, p.dim, DT_CENTER);
    text(dc, t!("стало", "after", ja: "後"), RECT { left: side_l + half, top: cardr.top + sc(38), right: side_l + 2 * half, bottom: cardr.top + sc(54) }, p.dim, DT_CENTER);
    let ratio = contrast(c, base);
    let badge = RECT { left: side_l, top: cardr.top + sc(60), right: side_l + 2 * half, bottom: cardr.bottom };
    fill(dc, badge, base, sc(8));
    // the ratio on top; below it whether a heading reads as it is (WCAG AA) or is lightened or darkened to
    let mid_y = (badge.top + badge.bottom) / 2;
    SelectObject(dc, f_semi);
    text(dc, &format!("Aa  {ratio:.1}:1"), RECT { left: badge.left + sc(8), top: badge.top + sc(2), right: badge.right - sc(4), bottom: mid_y + sc(1) }, if ratio >= 4.5 { c } else { readable(c, base) }, DT_LEFT);
    SelectObject(dc, f_small);
    let note = if ratio >= 4.5 { t!("AA ✓", "AA ✓", ja: "AA ✓") } else { t!("подправлен", "adjusted", ja: "調整済み") };
    text(dc, note, RECT { left: badge.left + sc(8), top: mid_y - sc(1), right: badge.right - sc(4), bottom: badge.bottom - sc(2) }, p.dim, DT_LEFT);

    // the fields' boxes (the edit controls draw inside)
    let typing = GetFocus();
    for (i, &e) in edits.iter().enumerate() {
        let fr = field_rect(i);
        let on = e == typing;
        let rim = if bad[i] { i18n::style::BAD } else if on { p.accent } else { line };
        let k = if on || bad[i] { sc(2) } else { 1 };
        fill(dc, fr, rim, sc(8));
        fill(dc, RECT { left: fr.left + k, top: fr.top + k, right: fr.right - k, bottom: fr.bottom - k }, card, sc(6));
    }
    // the eyedropper
    let pk = rect(PICK);
    ring(pk, sc(8), keys && focus == Focus::Pick);
    fill(dc, pk, if loupe.is_some() { p.accent } else if hover == Some(Hit::Pick) { mix(card, p.text, 0.12) } else { mix(card, p.text, 0.06) }, sc(8));
    SelectObject(dc, f_small);
    text(dc, t!("Взять с экрана", "Pick from screen", ja: "画面から取得"), pk, if loupe.is_some() { on_accent() } else { p.text }, DT_CENTER);
    // the swatches: the palette, the accent, recent colours
    for (k, &s) in swatches.iter().enumerate() {
        let r = swatch_rect(k);
        if s == c || hover == Some(Hit::Swatch(k)) {
            fill(dc, RECT { left: r.left - sc(3), top: r.top - sc(3), right: r.right + sc(3), bottom: r.bottom + sc(3) }, if s == c { p.text } else { line }, sc(SWATCH + 6));
        }
        fill(dc, r, s, sc(SWATCH));
    }
    // the buttons
    for i in 0..3 {
        let r = button_rect(i);
        ring(r, sc(10), keys && focus == Focus::Button(i));
        let main = i == 2;
        let bg = if main { p.accent } else if hover == Some(Hit::Button(i)) { mix(card, p.text, 0.12) } else { mix(card, p.text, 0.06) };
        fill(dc, r, bg, sc(10));
        SelectObject(dc, if main { f_semi } else { f_body });
        text(dc, button_label(i), r, if main { on_accent() } else { p.text }, DT_CENTER);
    }
    BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

fn hit(x: i32, y: i32) -> Option<Hit> {
    if inside(&rect(SQ), x, y) {
        return Some(Hit::Square);
    }
    if inside(&RECT { top: sc(HUE.1 - 5), bottom: sc(HUE.3 + 5), ..rect(HUE) }, x, y) {
        return Some(Hit::Hue);
    }
    if inside(&rect(PICK), x, y) {
        return Some(Hit::Pick);
    }
    let n = with(|s| s.swatches.len()).unwrap_or(0);
    if let Some(k) = (0..n).find(|&k| inside(&swatch_rect(k), x, y)) {
        return Some(Hit::Swatch(k));
    }
    (0..3).find(|&i| inside(&button_rect(i), x, y)).map(Hit::Button)
}

/// The square or the slider under the pointer at (x, y) sets the colour.
unsafe fn drag_to(what: Hit, x: i32, y: i32) {
    let Some(hsv) = with(|s| s.hsv) else { return };
    match what {
        Hit::Square => {
            let r = rect(SQ);
            let s = (x - r.left) as f32 / (r.right - r.left - 1).max(1) as f32;
            let v = 1.0 - (y - r.top) as f32 / (r.bottom - r.top - 1).max(1) as f32;
            set_hsv((hsv.0, s, v), None);
        }
        Hit::Hue => {
            let r = rect(HUE);
            let h = (x - r.left) as f32 / (r.right - r.left - 1).max(1) as f32 * 360.0;
            set_hsv((h.clamp(0.0, 359.9), hsv.1, hsv.2), None);
        }
        _ => {}
    }
}

/// The eyedropper: the colour of the screen under the pointer.
unsafe fn sample() {
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    let screen = GetDC(null_mut());
    let c = GetPixel(screen, pt.x, pt.y);
    ReleaseDC(null_mut(), screen);
    with(|s| s.loupe = Some(pt));
    if c != CLR_INVALID {
        set_color(c & 0xFF_FFFF, None);
    } else {
        repaint();
    }
}

unsafe fn act(what: Hit) {
    match what {
        Hit::Swatch(k) => {
            if let Some(c) = with(|s| s.swatches.get(k).copied()).flatten() {
                set_color(c, None);
            }
        }
        Hit::Button(0) => use_theme(),
        Hit::Button(1) => close_now(false),
        Hit::Button(_) => close_now(true),
        _ => {}
    }
}

/// Tab and Shift+Tab: the next control (an edit control takes the keyboard itself).
unsafe fn cycle(back: bool) {
    let Some((h, focus, edits)) = with(|s| (s.hwnd, s.focus, s.edits)) else { return };
    let i = ORDER.iter().position(|&f| f == focus).unwrap_or(0);
    let next = ORDER[if back { (i + ORDER.len() - 1) % ORDER.len() } else { (i + 1) % ORDER.len() }];
    with(|s| {
        s.focus = next;
        s.keys = true;
    });
    match next {
        Focus::Field(k) => {
            SetFocus(edits[k]);
            SendMessageW(edits[k], 0x00B1 /* EM_SETSEL */, 0, -1);
        }
        _ => {
            SetFocus(h);
        }
    }
    repaint();
}

unsafe fn key(vk: u16) {
    let shift = GetKeyState(VK_SHIFT as i32) < 0;
    let Some((focus, hsv, picking)) = with(|s| {
        s.keys = true;
        (s.focus, s.hsv, s.drag == Some(Hit::Pick))
    }) else { return };
    let step = if shift { 0.1 } else { 0.01 };
    match vk {
        VK_ESCAPE if picking => stop_pick(false),
        VK_ESCAPE => close_now(false),
        VK_TAB => cycle(shift),
        VK_RETURN | VK_SPACE => match focus {
            Focus::Button(i) => act(Hit::Button(i)),
            Focus::Pick => {}
            _ if vk == VK_RETURN => close_now(true),
            _ => {}
        },
        VK_LEFT | VK_RIGHT if focus == Focus::Hue => set_hsv((hsv.0 + if vk == VK_LEFT { -1.0 } else { 1.0 } * if shift { 10.0 } else { 1.0 }, hsv.1, hsv.2), None),
        VK_LEFT | VK_RIGHT if focus == Focus::Square => set_hsv((hsv.0, hsv.1 + if vk == VK_LEFT { -step } else { step }, hsv.2), None),
        VK_UP | VK_DOWN if focus == Focus::Square => set_hsv((hsv.0, hsv.1, hsv.2 + if vk == VK_DOWN { -step } else { step }), None),
        _ => {}
    }
    repaint();
}

/// The eyedropper ends: the colour it found is kept (`keep`), or the one before it comes back (Esc).
unsafe fn stop_pick(keep: bool) {
    let Some((h, before)) = with(|s| {
        s.drag = None;
        s.loupe = None;
        (s.hwnd, s.before_pick)
    }) else { return };
    if GetCapture() == h {
        ReleaseCapture();
    }
    if !keep {
        set_hsv(before, None);
    }
    repaint();
}

/// The fields: Tab moves on, Enter is Done, Esc is Cancel; typed values go into the colour as they are typed.
unsafe extern "system" fn edit_proc(e: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let old: WNDPROC = std::mem::transmute::<isize, WNDPROC>(EDIT_OLD.get());
    match msg {
        WM_KEYDOWN => match wp as u16 {
            VK_TAB => {
                if let Some(i) = with(|s| s.edits.iter().position(|&x| x == e)).flatten() {
                    with(|s| s.focus = Focus::Field(i));
                }
                cycle(GetKeyState(VK_SHIFT as i32) < 0);
                return 0;
            }
            VK_RETURN => {
                close_now(true);
                return 0;
            }
            VK_ESCAPE => {
                close_now(false);
                return 0;
            }
            _ => {}
        },
        WM_CHAR if matches!(wp, 9 | 13 | 27) => return 0, // handled on the key: no beep
        WM_SETFOCUS | WM_KILLFOCUS => repaint(),
        _ => {}
    }
    CallWindowProcW(old, e, msg, wp, lp)
}

/// One brush per background colour of the child controls, kept until the picker closes.
unsafe fn brush(slot: usize, c: u32) -> HBRUSH {
    let (b, have) = with(|s| s.brushes[slot]).unwrap_or((null_mut(), 0));
    if !b.is_null() && have == c {
        return b;
    }
    let nb = CreateSolidBrush(c);
    with(|s| {
        if !s.brushes[slot].0.is_null() {
            DeleteObject(s.brushes[slot].0);
        }
        s.brushes[slot] = (nb, c);
    });
    nb
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
    match msg {
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_LBUTTONDOWN => {
            SetFocus(h);
            with(|s| s.keys = false);
            match hit(x, y) {
                Some(w @ (Hit::Square | Hit::Hue)) => {
                    with(|s| {
                        s.drag = Some(w);
                        s.focus = if w == Hit::Square { Focus::Square } else { Focus::Hue };
                    });
                    SetCapture(h);
                    drag_to(w, x, y);
                }
                Some(Hit::Pick) => {
                    with(|s| {
                        s.drag = Some(Hit::Pick);
                        s.before_pick = s.hsv;
                        s.focus = Focus::Pick;
                    });
                    SetCapture(h);
                    SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
                    sample();
                }
                Some(w) => act(w),
                None => {}
            }
        }
        WM_MOUSEMOVE => match with(|s| s.drag).flatten() {
            Some(Hit::Pick) => sample(),
            Some(w) => drag_to(w, x, y),
            None => {
                let now = hit(x, y);
                if with(|s| std::mem::replace(&mut s.hover, now) != now).unwrap_or(false) {
                    repaint();
                }
            }
        },
        WM_LBUTTONUP => match with(|s| s.drag).flatten() {
            Some(Hit::Pick) => stop_pick(true),
            Some(_) => {
                with(|s| s.drag = None);
                ReleaseCapture();
            }
            None => {}
        },
        WM_CAPTURECHANGED => {
            if with(|s| s.drag == Some(Hit::Pick)).unwrap_or(false) {
                stop_pick(true);
            } else {
                with(|s| s.drag = None);
            }
        }
        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT && wp as HWND == h => {
            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            ScreenToClient(h, &mut pt);
            let picking = with(|s| s.drag == Some(Hit::Pick)).unwrap_or(false);
            let c = match (picking, hit(pt.x, pt.y)) {
                (true, _) | (_, Some(Hit::Square | Hit::Hue)) => IDC_CROSS,
                (_, Some(_)) => IDC_HAND,
                _ => IDC_ARROW,
            };
            SetCursor(LoadCursorW(null_mut(), c));
            return 1;
        }
        WM_KEYDOWN => key(wp as u16),
        WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => {
            let e = lp as HWND;
            let Some((i, updating, c, hue)) = with(|s| s.edits.iter().position(|&x| x == e).map(|i| (i, s.updating, from_hsv(s.hsv.0, s.hsv.1, s.hsv.2), s.hsv.0))).flatten() else { return 0 };
            if updating {
                return 0;
            }
            let n = GetWindowTextLengthW(e).max(0) as usize;
            let mut buf = vec![0u16; n + 1];
            GetWindowTextW(e, buf.as_mut_ptr(), n as i32 + 1);
            let t = String::from_utf16_lossy(&buf[..n]);
            match from_field(c, hue, i, &t) {
                Some(nc) => {
                    with(|s| s.bad[i] = false);
                    if i == 4 {
                        let (_, ns, nv) = to_hsv(nc);
                        let typed: f32 = t.trim().parse().unwrap_or(hue);
                        set_hsv((typed, ns, nv), Some(i));
                    } else {
                        set_color(nc, Some(i));
                    }
                }
                None => {
                    with(|s| s.bad[i] = true);
                    repaint();
                }
            }
        }
        WM_CTLCOLOREDIT => {
            let dc = wp as HDC;
            SetTextColor(dc, pal().text);
            SetBkColor(dc, card());
            return brush(0, card()) as LRESULT;
        }
        WM_CTLCOLORSTATIC => {
            let dc = wp as HDC;
            SetTextColor(dc, pal().dim);
            SetBkColor(dc, pal().bg);
            return brush(1, pal().bg) as LRESULT;
        }
        WM_ACTIVATE if wp & 0xFFFF == 0 => {
            // another window took over: if it is not Start, what opened the picker, Start closes (the picker stays)
            let to = lp as HWND;
            if let Some((owner, true)) = with(|s| (s.owner, s.from_start)) {
                if to != owner && !to.is_null() {
                    crate::fly::close();
                }
            }
            return DefWindowProcW(h, msg, wp, lp);
        }
        WM_CLOSE => close_now(false),
        WM_DESTROY => {
            if with(|s| s.hwnd == h).unwrap_or(false) {
                ST.take(); // closed some other way
            }
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_show_the_colour_and_take_typed_values() {
        let c = rgbx(0x3366CC);
        let f = field_texts(c, 0.0);
        assert_eq!(f[0], "#3366CC");
        assert_eq!((f[1].as_str(), f[2].as_str(), f[3].as_str()), ("51", "102", "204"));
        assert_eq!(f[4], "220");
        assert_eq!(from_field(c, 0.0, 0, "#ff8800"), Some(rgbx(0xFF8800)));
        assert_eq!(from_field(c, 0.0, 1, "255"), Some(rgbx(0xFF66CC)));
        assert_eq!(from_field(c, 0.0, 1, "256"), None, "out of range");
        assert_eq!(from_field(c, 0.0, 3, "abc"), None);
        let lighter = from_field(c, 0.0, 6, "80%").unwrap();
        assert!((to_hsl(lighter).2 - 0.8).abs() < 0.01);
        let rehued = from_field(c, 0.0, 4, "0").unwrap();
        assert!(to_hsv(rehued).0 < 1.0 || to_hsv(rehued).0 > 359.0);
        assert_eq!(field_texts(rgbx(0x808080), 123.0)[4], "123", "a grey keeps the hue it was given");
    }

    #[test]
    fn recent_colours_put_the_newest_first() {
        assert_eq!(remember(&[1, 2, 3], 2), [2, 1, 3]);
        assert_eq!(remember(&(0..10).collect::<Vec<u32>>(), 99).len(), 10);
    }
}
