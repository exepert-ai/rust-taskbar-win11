//! topbar: the font picker for Start's headings, app names and text. Every font on this PC, each shown in its own face
//! (and named in the bar's own font too, so a symbol font is still known), readable ones first; a search field (a real
//! edit control) filters them as you type. Size and weight beside a preview in the role's own words. Changes show at
//! once; Cancel puts the old font back, Done keeps the new one, Theme font goes back to the theme's.
//! Keys: typing filters, Up/Down/PgUp/PgDn/Home/End choose, Enter = Done, Esc = Cancel.

use super::*;
use crate::fonts::{FontPick, RECOMMENDED, SIZE_MAX, SIZE_MIN};
use std::rc::Rc;

const CLASS: &str = "WinRustFontPicker";
const W: i32 = 440;
const H: i32 = 612;
const SEARCH: (i32, i32, i32, i32) = (16, 16, 424, 50);
const LIST: (i32, i32, i32, i32) = (16, 62, 424, 382);
const ROW: i32 = 34;
const HEAD_ROW: i32 = 26;
const SIZE_Y: (i32, i32) = (394, 424);
const WEIGHT_Y: (i32, i32) = (436, 466);
const PREVIEW: (i32, i32, i32, i32) = (16, 480, 424, 546);
const BUTTONS: [(i32, i32); 3] = [(16, 150), (196, 290), (302, 424)];
const BUTTON_Y: (i32, i32) = (562, 596);
const PRESETS: [i32; 5] = [12, 14, 16, 18, 20];
const WEIGHTS: [i32; 3] = [400, 600, 700];

pub(crate) type OnFont = Rc<dyn Fn(Option<FontPick>, bool)>;

#[derive(Clone, PartialEq, Debug)]
enum Item {
    Head(&'static str),
    Font(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Row(usize),
    Thumb,
    Minus,
    Plus,
    Preset(usize),
    Weight(usize),
    Button(usize),
}

struct State {
    hwnd: HWND,
    role: usize,
    all: Vec<String>,
    items: Vec<Item>,
    family: String,
    size: i32,
    weight: i32,
    original: Option<FontPick>,
    on_font: OnFont,
    edit: HWND,
    scroll: i32, // logical px
    hover: Option<Hit>,
    drag_thumb: Option<(i32, i32)>, // (pointer y, scroll) when the thumb was taken
    row_fonts: HashMap<String, HFONT>,
    ui: [HFONT; 3], // body, small, semibold
    brush: (HBRUSH, u32),
}

thread_local! {
    static ST: RefCell<Option<State>> = const { RefCell::new(None) };
    static EDIT_OLD: Cell<isize> = const { Cell::new(0) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    ST.with_borrow_mut(|s| s.as_mut().map(f))
}

fn rect((l, t, r, b): (i32, i32, i32, i32)) -> RECT {
    RECT { left: sc(l), top: sc(t), right: sc(r), bottom: sc(b) }
}

fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// The list: readable fonts that are here (and the theme's) first, then every font; both filtered by `q`.
fn items_for(all: &[String], theme: &str, q: &str) -> Vec<Item> {
    let q = q.trim().to_lowercase();
    let hit = |f: &str| q.is_empty() || f.to_lowercase().contains(&q);
    let mut rec: Vec<String> = Vec::new();
    for f in std::iter::once(theme).chain(RECOMMENDED) {
        if let Some(name) = all.iter().find(|a| a.eq_ignore_ascii_case(f)) {
            if hit(name) && !rec.contains(name) {
                rec.push(name.clone());
            }
        }
    }
    let rest: Vec<String> = all.iter().filter(|f| hit(f)).cloned().collect();
    let mut v = Vec::new();
    if !rec.is_empty() {
        v.push(Item::Head(t!("Рекомендуемые", "Recommended", ja: "おすすめ")));
        v.extend(rec.into_iter().map(Item::Font));
    }
    if !rest.is_empty() {
        v.push(Item::Head(t!("Все шрифты", "All fonts", ja: "すべてのフォント")));
        v.extend(rest.into_iter().map(Item::Font));
    }
    v
}

fn row_h(it: &Item) -> i32 {
    match it {
        Item::Head(_) => HEAD_ROW,
        Item::Font(_) => ROW,
    }
}

/// Each item's top (logical, from the list's top) and the list's whole height.
fn tops(items: &[Item]) -> (Vec<i32>, i32) {
    let mut y = 0;
    let v = items.iter().map(|it| {
        let t = y;
        y += row_h(it);
        t
    }).collect();
    (v, y)
}

fn role_title(role: usize) -> &'static str {
    match role {
        crate::fonts::HEADINGS => t!("Шрифт заголовков", "Headings font", ja: "見出しのフォント", pt: "Fonte dos títulos", zh: "标题字体", es: "Fuente de los títulos", de: "Schrift der Überschriften", fr: "Police des titres"),
        crate::fonts::APPS => t!("Шрифт названий приложений", "App names font", ja: "アプリ名のフォント", pt: "Fonte dos nomes dos apps", zh: "应用名称字体", es: "Fuente de los nombres de apps", de: "Schrift der App-Namen", fr: "Police des noms d’applications"),
        _ => t!("Шрифт текста Пуска", "Start text font", ja: "スタートの文字のフォント", pt: "Fonte do texto do Iniciar", zh: "开始菜单文字字体", es: "Fuente del texto de Inicio", de: "Schrift des Start-Texts", fr: "Police du texte de Démarrer"),
    }
}

fn sample(role: usize) -> &'static str {
    match role {
        crate::fonts::HEADINGS => t!("Игры   Редакторы кода", "Gaming   Code Editor", ja: "ゲーム   コードエディター"),
        crate::fonts::APPS => t!("Steam   Discord   Spotify   Блокнот", "Steam   Discord   Spotify   Notepad", ja: "Steam   Discord   Spotify   メモ帳"),
        _ => t!("Введите для поиска   A  B  C   Admin", "Type to search apps   A  B  C   Admin", ja: "アプリを検索   A  B  C   Admin"),
    }
}

fn button_label(i: usize) -> &'static str {
    match i {
        0 => t!("Шрифт темы", "Theme font", ja: "テーマのフォント"),
        1 => t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消", es: "Cancelar", de: "Abbrechen", fr: "Annuler"),
        _ => t!("Готово", "Done", ja: "完了", pt: "Concluído", zh: "完成", es: "Listo", de: "Fertig", fr: "Terminé"),
    }
}

fn current() -> Option<FontPick> {
    with(|s| FontPick { family: s.family.clone(), size: s.size, weight: s.weight })
}

/// Opens the picker for `role` beside `owner`, starting at the role's font (or the theme's, `theme`).
pub(crate) unsafe fn open(owner: HWND, role: usize, theme: &str, on_font: OnFont) {
    close_now(true);
    let hi = GetModuleHandleW(null());
    let class = wide(CLASS);
    let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() };
    RegisterClassW(&wc);
    let style = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let mut wr = RECT { left: 0, top: 0, right: sc(W), bottom: sc(H) };
    AdjustWindowRectEx(&mut wr, style, 0, WS_EX_TOPMOST);
    let (ww, wh) = (wr.right - wr.left, wr.bottom - wr.top);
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
    let original = crate::fonts::pick(role);
    let defaults = match role {
        crate::fonts::HEADINGS => (12, 600),
        crate::fonts::APPS => (12, 400),
        _ => (13, 400),
    };
    let start = original.clone().unwrap_or(FontPick { family: theme.to_string(), size: defaults.0, weight: defaults.1 });
    let all = crate::fonts::installed();
    let items = items_for(&all, theme, "");
    let face = wide(ui_face());
    let font = |px: i32, wt: i32| CreateFontW(-sc(px), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
    ST.set(Some(State {
        hwnd: null_mut(),
        role,
        all,
        items,
        family: start.family,
        size: start.size,
        weight: start.weight,
        original,
        on_font,
        edit: null_mut(),
        scroll: 0,
        hover: None,
        drag_thumb: None,
        row_fonts: HashMap::new(),
        ui: [font(14, 400), font(12, 400), font(13, 600)],
        brush: (null_mut(), 0),
    }));
    let h = CreateWindowExW(WS_EX_TOPMOST, class.as_ptr(), wide(role_title(role)).as_ptr(), style, x, y, ww, wh, owner, null_mut(), hi, null());
    if h.is_null() {
        finish(null_mut());
        return;
    }
    let sr = rect(SEARCH);
    let e = CreateWindowExW(0, wide("EDIT").as_ptr(), null(), WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32, sr.left + sc(34), sr.top + (sr.bottom - sr.top - sc(18)) / 2, sr.right - sr.left - sc(44), sc(18), h, null_mut(), hi, null());
    if let Some(f) = with(|s| s.ui[0]) {
        SendMessageW(e, WM_SETFONT, f as WPARAM, 0);
    }
    EDIT_OLD.set(SetWindowLongPtrW(e, GWLP_WNDPROC, edit_proc as *const () as isize));
    with(|s| {
        s.hwnd = h;
        s.edit = e;
    });
    reveal_selected();
    crate::settings::frame_in_style(h);
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
    SetFocus(e);
}

unsafe fn finish(h: HWND) {
    if let Some(s) = ST.take() {
        for f in s.ui.into_iter().chain(s.row_fonts.into_values()) {
            DeleteObject(f);
        }
        if !s.brush.0.is_null() {
            DeleteObject(s.brush.0);
        }
    }
    if !h.is_null() && IsWindow(h) != 0 {
        DestroyWindow(h);
    }
}

/// Done (`keep`) or Cancel: the font kept, or the old one back.
unsafe fn close_now(keep: bool) {
    let Some((h, f, orig)) = with(|s| (s.hwnd, s.on_font.clone(), s.original.clone())) else { return };
    if keep {
        f(current(), true);
    } else {
        f(orig, true);
    }
    finish(h);
}

unsafe fn use_theme() {
    let Some((h, f)) = with(|s| (s.hwnd, s.on_font.clone())) else { return };
    f(None, true);
    finish(h);
}

/// The font as it is now, shown (in Start too).
unsafe fn changed() {
    if let (Some(f), Some(p)) = (with(|s| s.on_font.clone()), current()) {
        f(Some(p), false);
    }
    repaint();
}

unsafe fn repaint() {
    if let Some(h) = with(|s| s.hwnd) {
        InvalidateRect(h, null(), 0);
    }
}

/// The selected family scrolled into view.
fn reveal_selected() {
    with(|s| {
        let (t, _) = tops(&s.items);
        if let Some(i) = s.items.iter().position(|it| *it == Item::Font(s.family.clone())) {
            let view = LIST.3 - LIST.1;
            if t[i] < s.scroll {
                s.scroll = t[i].saturating_sub(HEAD_ROW);
            } else if t[i] + ROW > s.scroll + view {
                s.scroll = t[i] + ROW - view;
            }
        }
        let (_, total) = tops(&s.items);
        s.scroll = s.scroll.clamp(0, (total - (LIST.3 - LIST.1)).max(0));
    });
}

/// Moves the choice `by` fonts (headers skipped), from the selected one.
unsafe fn step(by: i32) {
    let moved = with(|s| {
        let fonts: Vec<&String> = s.items.iter().filter_map(|it| if let Item::Font(f) = it { Some(f) } else { None }).collect();
        if fonts.is_empty() {
            return false;
        }
        let at = fonts.iter().position(|f| **f == s.family).map_or(0, |i| i as i32);
        let to = (at + by).clamp(0, fonts.len() as i32 - 1) as usize;
        let new = fonts[to].clone();
        let changed = new != s.family;
        s.family = new;
        changed
    })
    .unwrap_or(false);
    reveal_selected();
    if moved {
        changed();
    } else {
        repaint();
    }
}

/// The search field's text filters the list.
unsafe fn filter() {
    let Some(e) = with(|s| s.edit) else { return };
    let n = GetWindowTextLengthW(e).max(0) as usize;
    let mut buf = vec![0u16; n + 1];
    GetWindowTextW(e, buf.as_mut_ptr(), n as i32 + 1);
    let q = String::from_utf16_lossy(&buf[..n]);
    with(|s| {
        s.items = items_for(&s.all, ui_face(), &q);
        s.scroll = 0;
        // the first match is chosen when the one chosen is filtered out
        if !s.items.contains(&Item::Font(s.family.clone())) {
            if let Some(Item::Font(f)) = s.items.iter().find(|it| matches!(it, Item::Font(_))) {
                s.family = f.clone();
            }
        }
    });
    reveal_selected();
    changed();
}

fn chip_rects() -> (RECT, RECT, Vec<RECT>, Vec<RECT>) {
    let minus = rect((88, SIZE_Y.0, 118, SIZE_Y.1));
    let plus = rect((166, SIZE_Y.0, 196, SIZE_Y.1));
    let presets = (0..PRESETS.len()).map(|i| {
        let x = 208 + i as i32 * 44;
        rect((x, SIZE_Y.0, x + 40, SIZE_Y.1))
    }).collect();
    let weights = (0..WEIGHTS.len()).map(|i| {
        let x = 88 + i as i32 * 112;
        rect((x, WEIGHT_Y.0, x + 108, WEIGHT_Y.1))
    }).collect();
    (minus, plus, presets, weights)
}

fn thumb_rect(scroll: i32, total: i32) -> Option<RECT> {
    let view = LIST.3 - LIST.1;
    if total <= view {
        return None;
    }
    let h = (view * view / total).max(28);
    let top = LIST.1 + (view - h) * scroll / (total - view).max(1);
    Some(rect((LIST.2 - 6, top, LIST.2 - 1, top + h)))
}

fn hit(x: i32, y: i32) -> Option<Hit> {
    let (minus, plus, presets, weights) = chip_rects();
    if inside(&minus, x, y) {
        return Some(Hit::Minus);
    }
    if inside(&plus, x, y) {
        return Some(Hit::Plus);
    }
    if let Some(i) = presets.iter().position(|r| inside(r, x, y)) {
        return Some(Hit::Preset(i));
    }
    if let Some(i) = weights.iter().position(|r| inside(r, x, y)) {
        return Some(Hit::Weight(i));
    }
    if let Some(i) = (0..3).find(|&i| inside(&rect((BUTTONS[i].0, BUTTON_Y.0, BUTTONS[i].1, BUTTON_Y.1)), x, y)) {
        return Some(Hit::Button(i));
    }
    let list = rect(LIST);
    if !inside(&list, x, y) {
        return None;
    }
    with(|s| {
        let (t, total) = tops(&s.items);
        if let Some(tr) = thumb_rect(s.scroll, total) {
            if x >= tr.left - sc(4) {
                return Some(Hit::Thumb);
            }
        }
        let ly = (y - list.top) as f32 / SCALE.get() + s.scroll as f32;
        let i = t.iter().rposition(|&top| top as f32 <= ly)?;
        matches!(s.items.get(i), Some(Item::Font(_))).then_some(Hit::Row(i))
    })
    .flatten()
}

unsafe fn act(h: Hit) {
    let changed_now = with(|s| match h {
        Hit::Row(i) => {
            if let Some(Item::Font(f)) = s.items.get(i) {
                let c = *f != s.family;
                s.family = f.clone();
                c
            } else {
                false
            }
        }
        Hit::Minus => {
            s.size = (s.size - 1).max(SIZE_MIN);
            true
        }
        Hit::Plus => {
            s.size = (s.size + 1).min(SIZE_MAX);
            true
        }
        Hit::Preset(i) => {
            s.size = PRESETS[i];
            true
        }
        Hit::Weight(i) => {
            s.weight = WEIGHTS[i];
            true
        }
        _ => false,
    })
    .unwrap_or(false);
    match h {
        Hit::Button(0) => use_theme(),
        Hit::Button(1) => close_now(false),
        Hit::Button(_) => close_now(true),
        _ if changed_now => changed(),
        _ => repaint(),
    }
}

unsafe fn row_font(family: &str) -> HFONT {
    if let Some(f) = with(|s| s.row_fonts.get(family).copied()).flatten() {
        return f;
    }
    let f = CreateFontW(-sc(17), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(family).as_ptr());
    with(|s| {
        if s.row_fonts.len() > 96 {
            for (_, old) in s.row_fonts.drain() {
                DeleteObject(old);
            }
        }
        s.row_fonts.insert(family.to_string(), f);
    });
    f
}

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(h, &mut ps);
    let Some((items, family, size, weight, scroll, hover, ui, role, edit)) = with(|s| (s.items.clone(), s.family.clone(), s.size, s.weight, s.scroll, s.hover, s.ui, s.role, s.edit)) else {
        EndPaint(h, &ps);
        return;
    };
    let mut cr: RECT = zeroed();
    GetClientRect(h, &mut cr);
    let dc = CreateCompatibleDC(wdc);
    let bmp = CreateCompatibleBitmap(wdc, cr.right, cr.bottom);
    let old = SelectObject(dc, bmp);
    SetBkMode(dc, TRANSPARENT as i32);
    let p = pal();
    let card = card();
    let line = mix(p.bg, p.text, 0.12);
    let [f_body, f_small, f_semi] = ui;
    fill(dc, cr, p.bg, 0);
    // the search field
    let sr = rect(SEARCH);
    let focused = GetFocus() == edit;
    fill(dc, sr, if focused { p.accent } else { line }, sc(12));
    let k = if focused { sc(2) } else { 1 };
    fill(dc, RECT { left: sr.left + k, top: sr.top + k, right: sr.right - k, bottom: sr.bottom - k }, card, sc(12) - k);
    SelectObject(dc, f_body);
    let glyph = CreateFontW(-sc(15), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::icon_face()).as_ptr());
    SelectObject(dc, glyph);
    text(dc, "\u{E721}", RECT { left: sr.left + sc(8), right: sr.left + sc(30), ..sr }, p.dim, DT_CENTER);
    // the list, each font in its own face
    let list = rect(LIST);
    fill(dc, list, card, sc(10));
    let saved = SaveDC(dc);
    IntersectClipRect(dc, list.left, list.top + sc(2), list.right, list.bottom - sc(2));
    let (t, total) = tops(&items);
    for (i, it) in items.iter().enumerate() {
        let top = list.top + sc(t[i] - scroll);
        let bottom = top + sc(row_h(it));
        if bottom < list.top || top > list.bottom {
            continue;
        }
        let r = RECT { left: list.left + sc(6), top, right: list.right - sc(12), bottom };
        match it {
            Item::Head(label) => {
                SelectObject(dc, f_small);
                text(dc, label, RECT { left: r.left + sc(8), top: r.top + sc(4), ..r }, p.dim, DT_LEFT);
            }
            Item::Font(name) => {
                let sel = *name == family;
                if sel {
                    fill(dc, RECT { top: r.top + sc(2), bottom: r.bottom - sc(2), ..r }, mix(card, p.accent, 0.22), sc(8));
                    fill(dc, RECT { left: r.left, top: r.top + sc(9), right: r.left + sc(3), bottom: r.bottom - sc(9) }, p.accent, sc(3));
                } else if hover == Some(Hit::Row(i)) {
                    fill(dc, RECT { top: r.top + sc(2), bottom: r.bottom - sc(2), ..r }, mix(card, p.text, 0.07), sc(8));
                }
                SelectObject(dc, row_font(name));
                text(dc, name, RECT { left: r.left + sc(12), right: r.right - sc(150), ..r }, p.text, DT_LEFT);
                // its name again in the bar's font: a symbol font is still known
                SelectObject(dc, f_small);
                text(dc, name, RECT { left: r.right - sc(146), right: r.right - sc(8), ..r }, p.dim, DT_RIGHT);
            }
        }
    }
    RestoreDC(dc, saved);
    if let Some(tr) = thumb_rect(scroll, total) {
        fill(dc, tr, if hover == Some(Hit::Thumb) { mix(card, p.text, 0.45) } else { mix(card, p.text, 0.25) }, sc(3));
    }
    if items.is_empty() {
        SelectObject(dc, f_body);
        text(dc, t!("Таких шрифтов нет", "No fonts match", ja: "一致するフォントがありません"), list, p.dim, DT_CENTER);
    }
    // size and weight
    let (minus, plus, presets, weights) = chip_rects();
    SelectObject(dc, f_small);
    text(dc, t!("Размер", "Size", ja: "サイズ"), rect((16, SIZE_Y.0, 86, SIZE_Y.1)), p.dim, DT_LEFT);
    text(dc, t!("Насыщенность", "Weight", ja: "太さ"), rect((16, WEIGHT_Y.0, 86, WEIGHT_Y.1)), p.dim, DT_LEFT);
    let chip = |r: RECT, on: bool, label: &str, hov: bool| {
        fill(dc, r, if on { p.accent } else if hov { mix(card, p.text, 0.12) } else { mix(card, p.text, 0.06) }, sc(10));
        text(dc, label, r, if on { on_accent() } else { p.text }, DT_CENTER);
    };
    SelectObject(dc, f_semi);
    chip(minus, false, "−", hover == Some(Hit::Minus));
    chip(plus, false, "+", hover == Some(Hit::Plus));
    text(dc, &size.to_string(), RECT { left: minus.right, right: plus.left, ..minus }, p.text, DT_CENTER);
    SelectObject(dc, f_small);
    for (i, r) in presets.iter().enumerate() {
        chip(*r, size == PRESETS[i], &PRESETS[i].to_string(), hover == Some(Hit::Preset(i)));
    }
    for (i, r) in weights.iter().enumerate() {
        chip(*r, crate::fonts::weight_name(weight) == crate::fonts::weight_name(WEIGHTS[i]), crate::fonts::weight_name(WEIGHTS[i]), hover == Some(Hit::Weight(i)));
    }
    // the preview: the role's own words in the font
    let pr = rect(PREVIEW);
    fill(dc, pr, mix(card, p.text, 0.03), sc(10));
    let pf = CreateFontW(-sc(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, wide(&family).as_ptr());
    SelectObject(dc, pf);
    text(dc, sample(role), RECT { left: pr.left + sc(14), right: pr.right - sc(10), ..pr }, if role == crate::fonts::HEADINGS { p.accent } else { p.text }, DT_LEFT);
    // the buttons
    for i in 0..3 {
        let r = rect((BUTTONS[i].0, BUTTON_Y.0, BUTTONS[i].1, BUTTON_Y.1));
        let main = i == 2;
        fill(dc, r, if main { p.accent } else if hover == Some(Hit::Button(i)) { mix(card, p.text, 0.12) } else { mix(card, p.text, 0.06) }, sc(10));
        SelectObject(dc, if main { f_semi } else { f_body });
        text(dc, button_label(i), r, if main { on_accent() } else { p.text }, DT_CENTER);
    }
    BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(pf);
    DeleteObject(glyph);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}

unsafe fn key(vk: u16) -> bool {
    let page = (LIST.3 - LIST.1) / ROW - 1;
    match vk {
        VK_DOWN => step(1),
        VK_UP => step(-1),
        VK_NEXT => step(page),
        VK_PRIOR => step(-page),
        VK_RETURN => close_now(true),
        VK_ESCAPE => close_now(false),
        _ => return false,
    }
    true
}

/// The search field: keys that move the choice go to the list; Enter is Done, Esc is Cancel.
unsafe extern "system" fn edit_proc(e: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let old: WNDPROC = std::mem::transmute::<isize, WNDPROC>(EDIT_OLD.get());
    match msg {
        WM_KEYDOWN if key(wp as u16) => return 0,
        WM_CHAR if matches!(wp, 13 | 27) => return 0,
        WM_SETFOCUS | WM_KILLFOCUS => repaint(),
        WM_PAINT => {
            let r = CallWindowProcW(old, e, msg, wp, lp);
            if GetWindowTextLengthW(e) == 0 {
                // the placeholder while nothing is typed
                let dc = GetDC(e);
                let of = SelectObject(dc, with(|s| s.ui[0]).unwrap_or(null_mut()));
                SetBkMode(dc, TRANSPARENT as i32);
                let mut rc: RECT = zeroed();
                GetClientRect(e, &mut rc);
                rc.left += 2;
                text(dc, t!("Найти шрифт", "Search fonts", ja: "フォントを検索"), rc, pal().dim, DT_LEFT);
                SelectObject(dc, of);
                ReleaseDC(e, dc);
            }
            return r;
        }
        _ => {}
    }
    CallWindowProcW(old, e, msg, wp, lp)
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
    match msg {
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_LBUTTONDOWN => match hit(x, y) {
            Some(Hit::Thumb) => {
                with(|s| s.drag_thumb = Some((y, s.scroll)));
                SetCapture(h);
            }
            Some(w) => act(w),
            None => {}
        },
        WM_MOUSEMOVE => {
            if let Some((y0, s0)) = with(|s| s.drag_thumb).flatten() {
                with(|s| {
                    let (_, total) = tops(&s.items);
                    let view = LIST.3 - LIST.1;
                    let track = (view - (view * view / total.max(1)).max(28)).max(1);
                    let dy = ((y - y0) as f32 / SCALE.get()) as i32;
                    s.scroll = (s0 + dy * (total - view).max(0) / track).clamp(0, (total - view).max(0));
                });
                repaint();
            } else {
                let now = hit(x, y);
                if with(|s| std::mem::replace(&mut s.hover, now) != now).unwrap_or(false) {
                    repaint();
                }
            }
        }
        WM_LBUTTONUP => {
            if with(|s| s.drag_thumb.take().is_some()).unwrap_or(false) {
                ReleaseCapture();
            }
        }
        WM_MOUSEWHEEL => {
            let d = (wp >> 16) as i16 as i32;
            with(|s| {
                let (_, total) = tops(&s.items);
                s.scroll = (s.scroll - d * ROW * 3 / 120).clamp(0, (total - (LIST.3 - LIST.1)).max(0));
                s.hover = None;
            });
            repaint();
        }
        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT && wp as HWND == h => {
            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            ScreenToClient(h, &mut pt);
            SetCursor(LoadCursorW(null_mut(), if hit(pt.x, pt.y).is_some() { IDC_HAND } else { IDC_ARROW }));
            return 1;
        }
        WM_KEYDOWN => {
            key(wp as u16);
        }
        WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => {
            if let Some(e) = with(|s| s.edit) {
                InvalidateRect(e, null(), 1); // the placeholder goes or comes back whole
            }
            filter();
        }
        WM_CTLCOLOREDIT => {
            let dc = wp as HDC;
            SetTextColor(dc, pal().text);
            SetBkColor(dc, card());
            let (b, c) = with(|s| s.brush).unwrap_or((null_mut(), 0));
            if !b.is_null() && c == card() {
                return b as LRESULT;
            }
            let nb = CreateSolidBrush(card());
            with(|s| {
                if !s.brush.0.is_null() {
                    DeleteObject(s.brush.0);
                }
                s.brush = (nb, card());
            });
            return nb as LRESULT;
        }
        WM_CLOSE => close_now(false),
        WM_DESTROY => {
            if with(|s| s.hwnd == h).unwrap_or(false) {
                finish(null_mut());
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
    fn readable_fonts_come_first_and_the_search_filters() {
        let all: Vec<String> = ["Arial", "Bahnschrift", "Consolas", "Segoe UI", "Wingdings"].map(String::from).to_vec();
        let v = items_for(&all, "Consolas", "");
        assert!(matches!(v[0], Item::Head(_)));
        assert_eq!(v[1], Item::Font("Consolas".into()), "the theme's first");
        assert!(v.contains(&Item::Font("Segoe UI".into())));
        let all_head = v.iter().rposition(|i| matches!(i, Item::Head(_))).unwrap();
        assert_eq!(v.len() - all_head - 1, all.len(), "then every font");
        let q = items_for(&all, "Consolas", "wing");
        assert_eq!(q, [Item::Head("Все шрифты"), Item::Font("Wingdings".into())]);
        assert!(items_for(&all, "Consolas", "zzz").is_empty());
        let (t, total) = tops(&v);
        assert_eq!(t[0], 0);
        assert_eq!(total, t.last().unwrap() + ROW);
    }
}
