//! topbar: colours for Start's group cards, kept pure so they can be tested on the host: RGB, HSV and HSL, hex, WCAG
//! contrast (a heading in a card's colour stays readable), and the palettes that colour every group at once.
//! Colours are COLORREFs (0x00BBGGRR), as GDI takes them.

/// A COLORREF from 0xRRGGBB (how colours are written down).
pub(crate) const fn rgbx(v: u32) -> u32 {
    (v >> 16 & 255) | (v & 0xFF00) | (v & 255) << 16
}

pub(crate) fn channels(c: u32) -> (u8, u8, u8) {
    ((c & 255) as u8, (c >> 8 & 255) as u8, (c >> 16 & 255) as u8)
}

pub(crate) fn from_channels(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

/// "#RRGGBB".
pub(crate) fn hex(c: u32) -> String {
    let (r, g, b) = channels(c);
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// "#RRGGBB", "RRGGBB", "#RGB" or "RGB" (any case, spaces around); None otherwise.
pub(crate) fn parse_hex(s: &str) -> Option<u32> {
    let t = s.trim().trim_start_matches('#');
    if !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = match t.len() {
        6 => u32::from_str_radix(t, 16).ok()?,
        3 => {
            let d: Vec<u32> = t.chars().map(|c| c.to_digit(16).unwrap()).collect();
            ((d[0] * 17) << 16) | ((d[1] * 17) << 8) | (d[2] * 17)
        }
        _ => return None,
    };
    Some(rgbx(v))
}

/// Hue 0..360, saturation and value 0..1.
pub(crate) fn to_hsv(c: u32) -> (f32, f32, f32) {
    let (r, g, b) = channels(c);
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, if max == 0.0 { 0.0 } else { d / max }, max)
}

pub(crate) fn from_hsv(h: f32, s: f32, v: f32) -> u32 {
    let (s, v) = (s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let q = |t: f32| ((t + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    from_channels(q(r), q(g), q(b))
}

/// Hue 0..360, saturation and lightness 0..1.
pub(crate) fn to_hsl(c: u32) -> (f32, f32, f32) {
    let (h, s, v) = to_hsv(c);
    let l = v * (1.0 - s / 2.0);
    let sl = if l == 0.0 || l == 1.0 { 0.0 } else { (v - l) / l.min(1.0 - l) };
    (h, sl, l)
}

pub(crate) fn from_hsl(h: f32, s: f32, l: f32) -> u32 {
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let v = l + s * l.min(1.0 - l);
    let sv = if v == 0.0 { 0.0 } else { 2.0 * (1.0 - l / v) };
    from_hsv(h, sv, v)
}

/// WCAG relative luminance, 0 (black) .. 1 (white).
pub(crate) fn luminance(c: u32) -> f32 {
    let (r, g, b) = channels(c);
    let lin = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// WCAG contrast ratio of two colours, 1..21.
pub(crate) fn contrast(a: u32, b: u32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `fg` as close to itself as it can stay while reading on `bg` at 4.5:1 (WCAG AA for text): lighter on a dark
/// background, darker on a light one.
pub(crate) fn readable(fg: u32, bg: u32) -> u32 {
    if contrast(fg, bg) >= 4.5 {
        return fg;
    }
    let (h, s, l) = to_hsl(fg);
    let up = luminance(bg) < 0.4;
    let mut best = if up { 0xFF_FFFF } else { 0 };
    for k in 1..=40 {
        let nl = if up { l + (1.0 - l) * k as f32 / 40.0 } else { l * (1.0 - k as f32 / 40.0) };
        let c = from_hsl(h, s, nl);
        if contrast(c, bg) >= 4.5 {
            best = c;
            break;
        }
    }
    best
}

/// A set of colours that look good together; groups take them in turn.
pub(crate) struct Palette {
    pub(crate) name: &'static str,
    pub(crate) colors: [u32; 8],
}

macro_rules! palette {
    ($name:expr, $($c:expr),* $(,)?) => { Palette { name: $name, colors: [$(rgbx($c)),*] } };
}

pub(crate) const PALETTES: [Palette; 12] = [
    palette!("Neon", 0xFF2E97, 0xFF6C11, 0xFFE600, 0x39FF14, 0x00F0FF, 0x2D7BFF, 0xB026FF, 0xFF00E4),
    palette!("Pastel", 0xFFB3BA, 0xFFDFBA, 0xFFFFBA, 0xBAFFC9, 0xBAE1FF, 0xD7BAFF, 0xFFC6FF, 0xC9F2E7),
    palette!("Ocean", 0x0B3954, 0x087E8B, 0x00A6A6, 0x3DCCC7, 0x68D8D6, 0x9CEAEF, 0x1B98E0, 0x13315C),
    palette!("Sunset", 0xFF6B6B, 0xFF8E53, 0xFFB347, 0xFFD166, 0xF78C6B, 0xEF476F, 0xC44569, 0x8E44AD),
    palette!("Forest", 0x2D6A4F, 0x40916C, 0x52B788, 0x74C69D, 0x95D5B2, 0x1B4332, 0x6A994E, 0xA7C957),
    palette!("Synthwave", 0xF72585, 0xB5179E, 0x7209B7, 0x560BAD, 0x480CA8, 0x3A0CA3, 0x4361EE, 0x4CC9F0),
    palette!("Nord", 0xBF616A, 0xD08770, 0xEBCB8B, 0xA3BE8C, 0xB48EAD, 0x88C0D0, 0x81A1C1, 0x5E81AC),
    palette!("Dracula", 0xFF5555, 0xFFB86C, 0xF1FA8C, 0x50FA7B, 0x8BE9FD, 0xBD93F9, 0xFF79C6, 0x6272A4),
    palette!("Catppuccin", 0xF38BA8, 0xFAB387, 0xF9E2AF, 0xA6E3A1, 0x94E2D5, 0x89B4FA, 0xCBA6F7, 0xF5C2E7),
    palette!("Gruvbox", 0xFB4934, 0xFE8019, 0xFABD2F, 0xB8BB26, 0x8EC07C, 0x83A598, 0xD3869B, 0xD65D0E),
    palette!("Tokyo Night", 0xF7768E, 0xFF9E64, 0xE0AF68, 0x9ECE6A, 0x73DACA, 0x7DCFFF, 0x7AA2F7, 0xBB9AF7),
    palette!("Mono", 0xF5F5F5, 0xD4D4D4, 0xA3A3A3, 0x737373, 0x525252, 0xE5E5E5, 0xBDBDBD, 0x8A8A8A),
];

/// A group's colour: its own, else the palette's by its place among the groups, else the one colour for every card;
/// None keeps the theme's look.
pub(crate) fn resolve(own: Option<u32>, palette: Option<&Palette>, index: usize, all: Option<u32>) -> Option<u32> {
    own.or_else(|| palette.map(|p| p.colors[index % p.colors.len()])).or(all)
}

/// An option value holding a colour (the high bit tells "black" from "none").
pub(crate) fn opt_color(v: u32) -> Option<u32> {
    (v & 0x0100_0000 != 0).then_some(v & 0xFF_FFFF)
}

pub(crate) fn color_opt(c: Option<u32>) -> u32 {
    c.map_or(0, |c| 0x0100_0000 | (c & 0xFF_FFFF))
}

/// The hue (0..360) of RGB lighting at `ms`, for the `k`-th card of `n`, over a cycle of `period` ms: in Wave the
/// hue flows across the cards, in Cycle all are the same.
pub(crate) fn rgb_hue(ms: u64, period: u64, k: usize, n: usize, wave: bool) -> f32 {
    let t = (ms % period.max(1)) as f32 / period.max(1) as f32;
    let off = if wave && n > 0 { k as f32 / n as f32 } else { 0.0 };
    ((t + off) % 1.0) * 360.0
}

/// How bright breathing lighting is at `ms` (0.35..1), over a cycle of `period` ms.
pub(crate) fn breath(ms: u64, period: u64) -> f32 {
    let t = (ms % period.max(1)) as f32 / period.max(1) as f32;
    0.35 + 0.65 * (0.5 - 0.5 * (t * std::f32::consts::TAU).cos())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips_and_short_forms() {
        assert_eq!(hex(rgbx(0x12ABEF)), "#12ABEF");
        assert_eq!(parse_hex("#12abef"), Some(rgbx(0x12ABEF)));
        assert_eq!(parse_hex(" 12ABEF "), Some(rgbx(0x12ABEF)));
        assert_eq!(parse_hex("#F80"), Some(rgbx(0xFF8800)));
        assert_eq!(parse_hex("#12ABE"), None);
        assert_eq!(parse_hex("zzzzzz"), None);
        assert_eq!(channels(rgbx(0x102030)), (0x10, 0x20, 0x30));
    }

    #[test]
    fn hsv_and_hsl_round_trip() {
        for &v in &[0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0x12ABEF, 0x808080, 0xFFB347, 0x6272A4] {
            let c = rgbx(v);
            let (h, s, vv) = to_hsv(c);
            assert_eq!(from_hsv(h, s, vv), c, "hsv {v:06X}");
            let (h, s, l) = to_hsl(c);
            let back = from_hsl(h, s, l);
            let (a, b) = (channels(back), channels(c));
            assert!((a.0 as i32 - b.0 as i32).abs() <= 1 && (a.1 as i32 - b.1 as i32).abs() <= 1 && (a.2 as i32 - b.2 as i32).abs() <= 1, "hsl {v:06X}");
        }
        assert_eq!(to_hsv(rgbx(0xFF0000)).0, 0.0);
        assert!((to_hsv(rgbx(0x00FF00)).0 - 120.0).abs() < 0.01);
    }

    #[test]
    fn contrast_matches_wcag_and_readable_reaches_aa() {
        assert!((contrast(0, 0xFF_FFFF) - 21.0).abs() < 0.01);
        assert!((contrast(rgbx(0x777777), 0xFF_FFFF) - 4.48).abs() < 0.05);
        let dark_card = rgbx(0x1A1E1C);
        for p in &PALETTES {
            for &c in &p.colors {
                assert!(contrast(readable(c, dark_card), dark_card) >= 4.5, "{} {}", p.name, hex(c));
                assert!(contrast(readable(c, 0xFF_FFFF), 0xFF_FFFF) >= 4.5, "{} {} on white", p.name, hex(c));
            }
        }
        let bright = rgbx(0x39FF14);
        assert_eq!(readable(bright, dark_card), bright, "already readable: unchanged");
    }

    #[test]
    fn a_group_takes_its_own_colour_first() {
        let p = &PALETTES[0];
        assert_eq!(resolve(Some(1), Some(p), 3, Some(2)), Some(1));
        assert_eq!(resolve(None, Some(p), 3, Some(2)), Some(p.colors[3]));
        assert_eq!(resolve(None, Some(p), 11, None), Some(p.colors[3]), "palettes go round");
        assert_eq!(resolve(None, None, 3, Some(2)), Some(2));
        assert_eq!(resolve(None, None, 3, None), None, "the theme's look");
        assert_eq!(opt_color(color_opt(Some(0))), Some(0), "black is a colour");
        assert_eq!(opt_color(0), None);
    }

    #[test]
    fn lighting_moves_round() {
        assert_eq!(rgb_hue(0, 4000, 0, 4, true), 0.0);
        assert!((rgb_hue(1000, 4000, 0, 4, true) - 90.0).abs() < 0.01);
        assert!((rgb_hue(0, 4000, 2, 4, true) - 180.0).abs() < 0.01, "the wave: half way across");
        assert_eq!(rgb_hue(0, 4000, 2, 4, false), 0.0, "cycle: all together");
        assert!((breath(0, 4000) - 0.35).abs() < 0.01 && (breath(2000, 4000) - 1.0).abs() < 0.01);
    }
}
