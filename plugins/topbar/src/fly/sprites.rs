//! topbar flyouts: drawing that repeats every frame, made cheap. Icons are drawn once into 32-bit premultiplied bitmaps
//! and only blended after that (DrawIconEx took ~50 µs a tile), and labels keep the text they fit as (DrawTextW with an
//! ellipsis measured it again every frame). Both caches follow the icons and fonts they were made from.

use super::*;
use windows_sys::Win32::Graphics::Gdi::{ETO_CLIPPED, ETO_GLYPH_INDEX, ExtTextOutW, GDI_ERROR, GGI_MARK_NONEXISTING_GLYPHS, GdiFlush, GetGlyphIndicesW, GetTextExtentExPointW, PatBlt, WHITENESS};

thread_local! {
    // an icon at a size: (icon handle, px) -> its premultiplied bitmap and pixels
    static SPRITES: RefCell<HashMap<(isize, i32), (HBITMAP, *mut u32)>> = RefCell::new(HashMap::new());
    // (font, width) -> text -> how it is drawn
    static FITS: RefCell<HashMap<(isize, i32), HashMap<String, Fit>>> = RefCell::new(HashMap::new());
    // (font, width, colour) -> text -> the label drawn once, ClearType and all
    static TEXTS: RefCell<HashMap<(isize, i32, u32), HashMap<String, std::rc::Rc<TextSprite>>>> = RefCell::new(HashMap::new());
}

const SPRITE_CAP: usize = 4096;

/// A label drawn once: its colour on black (each channel already times its coverage) and how much of the background
/// each channel lets through, so it blends onto any background as ClearType would, with no GDI text in the frame.
pub(super) struct TextSprite {
    w: i32,
    h: i32,
    color: Vec<u32>,
    through: Vec<u32>, // per channel: 255 - coverage
}

/// Channel by channel, the colour on black over `dst` letting `through` of it show.
pub(super) fn text_over(color: u32, through: u32, dst: u32) -> u32 {
    let ch = |s: u32| ((color >> s & 255) + ((dst >> s & 255) * (through >> s & 255) + 127) / 255).min(255) << s;
    ch(16) | ch(8) | ch(0)
}

/// The sprite of a fitted label in colour `c`, from the same text drawn on black and on white.
unsafe fn make_text(f: HFONT, fit: &Fit, c: u32) -> Option<TextSprite> {
    let (w, h) = (fit.w.max(1), fit.h.max(1));
    let (bb, black) = dib(w, h);
    let (wb, white) = dib(w, h);
    let ok = !bb.is_null() && !wb.is_null() && !black.is_null() && !white.is_null();
    let mut out = None;
    if ok {
        let dc = CreateCompatibleDC(null_mut());
        let (old, of) = (SelectObject(dc, bb), SelectObject(dc, f));
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, c);
        let draw = |dc: HDC| match &fit.glyphs {
            Some(g) => ExtTextOutW(dc, 0, 0, ETO_GLYPH_INDEX, null(), g.as_ptr(), g.len() as u32, null()),
            None => ExtTextOutW(dc, 0, 0, 0, null(), fit.text.as_ptr(), fit.text.len() as u32, null()),
        };
        draw(dc);
        SelectObject(dc, wb);
        PatBlt(dc, 0, 0, w, h, WHITENESS);
        draw(dc);
        SelectObject(dc, of);
        SelectObject(dc, old);
        DeleteDC(dc);
        GdiFlush();
        let n = (w * h) as usize;
        let (bl, wh) = (std::slice::from_raw_parts(black, n), std::slice::from_raw_parts(white, n));
        let mut color = Vec::with_capacity(n);
        let mut through = Vec::with_capacity(n);
        for (&b, &wv) in bl.iter().zip(wh) {
            let t = |s: u32| ((wv >> s & 255) as i32 - (b >> s & 255) as i32).clamp(0, 255) as u32;
            let tp = t(16) << 16 | t(8) << 8 | t(0);
            // on black a channel is the text's colour times its coverage: never more than the coverage
            let cv = |s: u32| (b >> s & 255).min(255 - (tp >> s & 255)) << s;
            color.push(cv(16) | cv(8) | cv(0));
            through.push(tp);
        }
        out = Some(TextSprite { w, h, color, through });
    }
    for b in [bb, wb] {
        if !b.is_null() {
            DeleteObject(b);
        }
    }
    out
}

/// A label as it fits: its text (cut with "..." if need be), the font's glyphs for it when the font has them all (drawn
/// without shaping it again), its width and height.
#[derive(Clone)]
struct Fit {
    text: Vec<u16>,
    glyphs: Option<Vec<u16>>,
    w: i32,
    h: i32,
}

/// Premultiplied pixels from the same picture drawn on black and on white: on black a pixel is its colour times its
/// alpha already, and white shows through by (1 - alpha). Works for icons with alpha and for masked ones alike.
pub(super) fn unblend(black: &[u32], white: &[u32], out: &mut [u32]) {
    for ((o, &b), &w) in out.iter_mut().zip(black).zip(white) {
        let through = ((w >> 8 & 255) as i32 - (b >> 8 & 255) as i32).clamp(0, 255) as u32; // green: the channel least off
        let a = 255 - through;
        let ch = |shift: u32| (b >> shift & 255).min(a) << shift; // premultiplied: no channel above the alpha
        *o = a << 24 | ch(16) | ch(8) | ch(0);
    }
}

unsafe fn make_sprite(ic: HICON, s: i32) -> (HBITMAP, *mut u32) {
    let (bb, black) = dib(s, s);
    let (wb, white) = dib(s, s);
    if bb.is_null() || wb.is_null() || black.is_null() || white.is_null() {
        for b in [bb, wb] {
            if !b.is_null() {
                DeleteObject(b);
            }
        }
        return (null_mut(), null_mut());
    }
    let dc = CreateCompatibleDC(null_mut());
    let old = SelectObject(dc, bb);
    let a = DrawIconEx(dc, 0, 0, ic, s, s, 0, null_mut(), DI_NORMAL);
    SelectObject(dc, wb);
    PatBlt(dc, 0, 0, s, s, WHITENESS);
    let b = DrawIconEx(dc, 0, 0, ic, s, s, 0, null_mut(), DI_NORMAL);
    SelectObject(dc, old);
    DeleteDC(dc);
    GdiFlush();
    let n = (s * s) as usize;
    let (bl, wh) = (std::slice::from_raw_parts_mut(black, n), std::slice::from_raw_parts(white, n));
    let copy = bl.to_vec();
    unblend(&copy, wh, bl);
    DeleteObject(wb);
    // an icon that did not draw (or drew nothing) is not kept: the next frame tries again
    if a == 0 || b == 0 || bl.iter().all(|&p| p >> 24 == 0) {
        DeleteObject(bb);
        return (null_mut(), null_mut());
    }
    (bb, black)
}

/// Draws icon `ic` `s` px square at (x, y): made into a bitmap the first time, blended after that.
pub(super) unsafe fn draw_icon(dc: HDC, ic: HICON, x: i32, y: i32, s: i32) {
    if ic.is_null() || s <= 0 {
        return;
    }
    let (b, bits) = SPRITES.with_borrow_mut(|m| {
        if let Some(&b) = m.get(&(ic as isize, s)) {
            return b;
        }
        if m.len() >= SPRITE_CAP {
            for (_, (b, _)) in m.drain() {
                DeleteObject(b);
            }
        }
        let b = make_sprite(ic, s);
        if !b.0.is_null() {
            m.insert((ic as isize, s), b);
        }
        b
    });
    if b.is_null() {
        DrawIconEx(dc, x, y, ic, s, s, 0, null_mut(), DI_NORMAL);
    } else {
        blend(dc, b, bits, s, x, y, s, s, 0, 0);
    }
}

/// Forgets the bitmaps of icon `ic` (about to be destroyed: its handle may come back for another icon), or of all.
pub(super) fn forget_sprites(ic: Option<HICON>) {
    SPRITES.with_borrow_mut(|m| {
        m.retain(|&(h, _), b| {
            let keep = ic.is_some_and(|ic| ic as isize != h);
            if !keep {
                unsafe { DeleteObject(b.0) };
            }
            keep
        })
    });
}

/// Forgets the fitted labels and their sprites (the fonts they were made in are gone).
pub(super) fn forget_fits() {
    FITS.with_borrow_mut(HashMap::clear);
    TEXTS.with_borrow_mut(HashMap::clear);
}

/// How much of `units` (UTF-16) fits in `max_w` px with "..." after it, from each prefix's width `dx`: the count kept.
pub(super) fn ellipsis_cut(units: &[u16], dx: &[i32], ell_w: i32, max_w: i32) -> usize {
    let mut n = dx.iter().rposition(|&x| x + ell_w <= max_w).map_or(0, |i| i + 1);
    if n > 0 && (0xD800..0xDC00).contains(&units[n - 1]) {
        n -= 1; // never half a surrogate pair
    }
    n
}

/// `s` as it fits `max_w` px in font `f` (cut with "..." like DT_END_ELLIPSIS); kept per font.
unsafe fn fitted(dc: HDC, f: HFONT, s: &str, max_w: i32) -> Fit {
    if let Some(hit) = FITS.with_borrow(|m| m.get(&(f as isize, max_w)).and_then(|t| t.get(s).cloned())) {
        return hit;
    }
    SelectObject(dc, f);
    let units: Vec<u16> = s.encode_utf16().collect();
    let mut dx = vec![0i32; units.len()];
    let (mut fit, mut sz) = (0i32, SIZE { cx: 0, cy: 0 });
    GetTextExtentExPointW(dc, units.as_ptr(), units.len() as i32, max_w, &mut fit, dx.as_mut_ptr(), &mut sz);
    let (text, w, h) = if sz.cx <= max_w {
        (units, sz.cx, sz.cy)
    } else {
        let ell: Vec<u16> = "...".encode_utf16().collect();
        let mut es = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, ell.as_ptr(), 3, &mut es);
        // only the first `fit` widths are filled in: the rest are not the text's
        let n = ellipsis_cut(&units, &dx[..(fit.max(0) as usize).min(dx.len())], es.cx, max_w);
        let w = if n > 0 { dx[n - 1] } else { 0 } + es.cx;
        let mut t = units[..n].to_vec();
        t.extend(ell);
        (t, w, sz.cy.max(es.cy))
    };
    // the glyphs, when this font has every one (otherwise GDI finds them in another font, as it always did)
    let mut glyphs = vec![0u16; text.len()];
    let ok = GetGlyphIndicesW(dc, text.as_ptr(), text.len() as i32, glyphs.as_mut_ptr(), GGI_MARK_NONEXISTING_GLYPHS) != GDI_ERROR as u32 && glyphs.iter().all(|&g| g != 0xFFFF);
    let out = Fit { text, glyphs: ok.then_some(glyphs), w, h };
    FITS.with_borrow_mut(|m| {
        if m.values().map(HashMap::len).sum::<usize>() > 8192 {
            m.clear();
        }
        m.entry((f as isize, max_w)).or_default().insert(s.to_string(), out.clone());
    });
    out
}

/// One line of text in `rc`, centred (or from the left), cut with "..." when it does not fit: what text() does with
/// DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS, without measuring it again every frame.
pub(super) unsafe fn label(dc: HDC, f: HFONT, s: &str, rc: RECT, color: u32, center: bool) {
    let max_w = rc.right - rc.left;
    if max_w <= 0 || s.is_empty() {
        return;
    }
    let fit = fitted(dc, f, s, max_w);
    let x = if center { rc.left + (max_w - fit.w) / 2 } else { rc.left };
    let y = rc.top + (rc.bottom - rc.top - fit.h) / 2;
    // into a DIB we know: the label's sprite, blended channel by channel
    if let Some((dst, dw, dh, clip)) = direct_target(dc) {
        let key = (f as isize, max_w, color);
        let sprite = TEXTS.with_borrow_mut(|m| {
            if let Some(sp) = m.get(&key).and_then(|t| t.get(s)) {
                return Some(sp.clone());
            }
            if m.values().map(HashMap::len).sum::<usize>() > 4096 {
                m.clear();
            }
            let sp = std::rc::Rc::new(make_text(f, &fit, color)?);
            m.entry(key).or_default().insert(s.to_string(), sp.clone());
            Some(sp)
        });
        if let Some(sp) = sprite {
            let (l, t) = (x.max(rc.left).max(clip.left).max(0), y.max(rc.top).max(clip.top).max(0));
            let (r, b) = ((x + sp.w).min(rc.right).min(clip.right).min(dw), (y + sp.h).min(rc.bottom).min(clip.bottom).min(dh));
            if l < r && t < b {
                GdiFlush();
                for py in t..b {
                    let srow = ((py - y) * sp.w - x) as isize;
                    let drow = dst.add((py * dw) as usize);
                    for px in l..r {
                        let i = (srow + px as isize) as usize;
                        let th = sp.through[i];
                        if th == 0x00FF_FFFF {
                            continue; // most of a label's box: nothing there
                        }
                        let d = drow.add(px as usize);
                        *d = if th == 0 { sp.color[i] } else { text_over(sp.color[i], th, *d) };
                    }
                }
            }
            return;
        }
    }
    SelectObject(dc, f);
    SetTextColor(dc, color);
    match &fit.glyphs {
        Some(g) => ExtTextOutW(dc, x, y, ETO_CLIPPED | ETO_GLYPH_INDEX, &rc, g.as_ptr(), g.len() as u32, null()),
        None => ExtTextOutW(dc, x, y, ETO_CLIPPED, &rc, fit.text.as_ptr(), fit.text.len() as u32, null()),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_and_white_give_back_the_alpha() {
        // opaque red, half-transparent white (premultiplied 0x80 on black), and nothing
        let black = [0x0000_00FF, 0x0080_8080, 0];
        let white = [0x0000_00FF, 0x00FF_FFFF, 0x00FF_FFFF];
        let mut out = [0; 3];
        unblend(&black, &white, &mut out);
        assert_eq!(out[0], 0xFF00_00FF);
        assert_eq!(out[1] >> 24, 0x80);
        assert_eq!(out[1] & 0xFF_FFFF, 0x80_8080);
        assert_eq!(out[2], 0);
    }

    #[test]
    fn ellipsis_keeps_what_fits() {
        let units: Vec<u16> = "Playnite".encode_utf16().collect();
        let dx: Vec<i32> = (1..=8).map(|i| i * 10).collect(); // 10 px a letter
        assert_eq!(ellipsis_cut(&units, &dx, 15, 60), 4, "4 letters (40) and ... (15) fit 60");
        assert_eq!(ellipsis_cut(&units, &dx, 15, 10), 0);
        let pair: Vec<u16> = "a😀".encode_utf16().collect();
        assert_eq!(ellipsis_cut(&pair, &[10, 20, 30], 0, 20), 1, "never half a surrogate pair");
    }

    #[test]
    fn a_text_sprite_blends_channel_by_channel() {
        // fully covered: the colour; uncovered: the background; half: half of each
        assert_eq!(text_over(0x00FF_FFFF, 0, 0x0012_3456), 0x00FF_FFFF);
        assert_eq!(text_over(0, 0x00FF_FFFF, 0x0012_3456), 0x0012_3456);
        assert_eq!(text_over(0x0080_8080, 0x007F_7F7F, 0), 0x0080_8080);
        assert_eq!(text_over(0x0000_0000, 0x0080_0000, 0x00FF_0000) >> 16, 0x80, "one channel lets half through");
    }
}
