//! topbar: the music card's rules: times, where the song is between the player's reports, seeking, the player's
//! name, the cover's rounded corners and tint, switching players (pure, so it can be tested on the host).

/// "1:29", "12:05", "1:02:03". Nonsense (negative, NaN) reads as 0:00.
pub(crate) fn fmt_time(secs: f64) -> String {
    let s = if secs.is_finite() && secs > 0.0 { secs as u64 } else { 0 };
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Where the song is now, in seconds. Players report the position only now and then (Chromium when a song starts, is
/// sought or paused), so while one plays the time since its report is added. Never past the end when it is known.
pub(crate) fn position_now(pos: f64, end: f64, updated_ms: u64, now_ms: u64, playing: bool) -> f64 {
    let p = if playing { pos + now_ms.saturating_sub(updated_ms) as f64 / 1000.0 } else { pos };
    if end > 0.0 { p.clamp(0.0, end) } else { p.max(0.0) }
}

/// The position (seconds) a click or a drag at `x` asks for on a track from `left` to `right`.
pub(crate) fn seek_to(x: i32, left: i32, right: i32, end: f64) -> f64 {
    if right <= left || end <= 0.0 {
        return 0.0;
    }
    ((x - left) as f64 / (right - left) as f64).clamp(0.0, 1.0) * end
}

/// 100 ns ticks from 1601-01-01 (Windows' DateTime) at the Unix epoch.
const EPOCH_TICKS: i64 = 116_444_736_000_000_000;

/// The tick count (ms, like GetTickCount64) at which a player reported its position, from the report's DateTime
/// (`last_updated`, 100 ns ticks since 1601), the wall clock now (`now_unix_ms`) and the tick count now. A report
/// with no time (0) or one from the future counts as made now.
pub(crate) fn updated_tick(last_updated: i64, now_unix_ms: u64, now_tick_ms: u64) -> u64 {
    if last_updated <= EPOCH_TICKS {
        return now_tick_ms;
    }
    let at_unix_ms = ((last_updated - EPOCH_TICKS) / 10_000) as u64;
    now_tick_ms.saturating_sub(now_unix_ms.saturating_sub(at_unix_ms))
}

/// A name to show for a media session's app id: "sonora.exe" is Sonora, a packaged app's id
/// ("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify") is named by its app part, and the browsers by their own names.
pub(crate) fn player_name(app_id: &str) -> String {
    let id = app_id.trim();
    let (package, app) = match id.split_once('!') {
        Some((p, a)) => (p, a),
        None => ("", id),
    };
    // a package whose app is only called "App": the package's name, without its publisher part and id
    let base = if app.eq_ignore_ascii_case("app") && !package.is_empty() { package.split('_').next().unwrap_or(package) } else { app };
    let base = base.rsplit(['\\', '/']).next().unwrap_or(base);
    let base = match base.len().checked_sub(4).and_then(|i| base.get(i..).map(|tail| (i, tail))) {
        Some((i, tail)) if i > 0 && tail.eq_ignore_ascii_case(".exe") => &base[..i],
        _ => base,
    };
    let base = base.rsplit('.').next().unwrap_or(base); // "Microsoft.ZuneMusic" -> "ZuneMusic"
    let known = match base.to_ascii_lowercase().as_str() {
        "msedge" => "Microsoft Edge",
        "chrome" => "Google Chrome",
        "308046b0af4a39cb" | "firefox" => "Firefox",
        "zunemusic" | "mediaplayer" => "Media Player",
        "brave" => "Brave",
        "opera" => "Opera",
        "vlc" => "VLC",
        "spotify" | "spotifymusic" => "Spotify",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    let mut c = base.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// Which of the players (app ids, Windows' order) the user switched to, while it is still there.
pub(crate) fn picked_index(players: &[String], picked: Option<&str>) -> Option<usize> {
    let p = picked?;
    players.iter().position(|id| id.eq_ignore_ascii_case(p))
}

/// The player after (`dir` 1) or before (-1) number `cur` of `n`, round the ends.
pub(crate) fn step_player(n: usize, cur: usize, dir: i32) -> usize {
    if n == 0 {
        return 0;
    }
    let n = n as i64;
    ((cur as i64 + dir as i64) % n + n) as usize % n as usize
}

/// Rounds the corners of a `size` x `size` premultiplied BGRA picture (each pixel 0xAARRGGBB) with radius `r`: the
/// pixels outside the curve fade to transparent, an edge pixel by how much of it is inside (smooth, not stepped).
pub(crate) fn round_corners(px: &mut [u32], size: usize, r: f32) {
    if size == 0 || px.len() < size * size || r <= 0.0 {
        return;
    }
    let r = r.min(size as f32 / 2.0);
    let reach = r.ceil() as usize;
    for y in 0..size {
        for x in 0..size {
            let near = |v: usize| if v < reach { Some(r - (v as f32 + 0.5)) } else if v >= size - reach { Some((v as f32 + 0.5) - (size as f32 - r)) } else { None };
            let (Some(dx), Some(dy)) = (near(x), near(y)) else { continue };
            let (dx, dy) = (dx.max(0.0), dy.max(0.0));
            let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cover < 1.0 {
                let p = &mut px[y * size + x];
                *p = scale_px(*p, cover);
            }
        }
    }
}

/// A premultiplied pixel with every channel (alpha too) times `k`.
fn scale_px(p: u32, k: f32) -> u32 {
    (0..4).fold(0, |acc, i| {
        let c = ((p >> (8 * i)) & 255) as f32 * k;
        acc | ((c.round() as u32).min(255) << (8 * i))
    })
}

/// The cover's colour for the card behind it, as a COLORREF (0x00BBGGRR): vivid pixels count most, so a white or black
/// border does not win; a grey cover gives none (the card stays as it is).
pub(crate) fn tint_of(px: &[u32]) -> Option<u32> {
    let (mut wsum, mut r, mut g, mut b) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for &p in px {
        let a = (p >> 24) & 255;
        if a < 200 {
            continue; // the rounded corners and see-through parts
        }
        let (pr, pg, pb) = (((p >> 16) & 255) as f64, ((p >> 8) & 255) as f64, (p & 255) as f64);
        let (hi, lo) = (pr.max(pg).max(pb), pr.min(pg).min(pb));
        if hi < 24.0 {
            continue; // near black says nothing about the colour
        }
        let sat = (hi - lo) / hi;
        let w = sat * sat * (hi / 255.0);
        wsum += w;
        r += pr * w;
        g += pg * w;
        b += pb * w;
    }
    // too little colour anywhere: a grey or black-and-white cover
    if wsum <= 0.0 || wsum < px.len() as f64 * 0.01 {
        return None;
    }
    let ch = |v: f64| (v / wsum).round().clamp(0.0, 255.0) as u32;
    Some(ch(r) | ch(g) << 8 | ch(b) << 16)
}

/// The card's background with the cover's tint in it: a little more on a dark theme, where a dark card hides it, than
/// on a light one, where it would grey the text's contrast.
pub(crate) fn card_tint(card: u32, tint: u32, light: bool) -> u32 {
    winrust_common::style::mix(card, tint, if light { 0.16 } else { 0.24 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_like_a_player() {
        assert_eq!(fmt_time(0.0), "0:00");
        assert_eq!(fmt_time(89.94), "1:29");
        assert_eq!(fmt_time(157.57), "2:37");
        assert_eq!(fmt_time(725.0), "12:05");
        assert_eq!(fmt_time(3723.0), "1:02:03");
        assert_eq!(fmt_time(-5.0), "0:00");
        assert_eq!(fmt_time(f64::NAN), "0:00");
    }

    #[test]
    fn the_position_moves_on_while_playing_and_stops_at_the_end() {
        assert_eq!(position_now(10.0, 100.0, 1_000, 4_000, true), 13.0);
        assert_eq!(position_now(10.0, 100.0, 1_000, 4_000, false), 10.0, "paused: where it was");
        assert_eq!(position_now(99.0, 100.0, 1_000, 9_000, true), 100.0, "never past the end");
        assert_eq!(position_now(5.0, 0.0, 0, 2_000, true), 7.0, "no length known: still counts");
        assert_eq!(position_now(5.0, 100.0, 9_000, 1_000, true), 5.0, "a report from later: no time added");
    }

    #[test]
    fn seeking_maps_the_track_to_the_song() {
        assert_eq!(seek_to(100, 100, 300, 200.0), 0.0);
        assert_eq!(seek_to(200, 100, 300, 200.0), 100.0);
        assert_eq!(seek_to(400, 100, 300, 200.0), 200.0, "past the end: the end");
        assert_eq!(seek_to(50, 100, 300, 200.0), 0.0);
        assert_eq!(seek_to(200, 300, 300, 200.0), 0.0, "an empty track");
        assert_eq!(seek_to(200, 100, 300, 0.0), 0.0, "no length known");
    }

    #[test]
    fn a_report_time_becomes_a_tick() {
        let now_unix = 1_766_000_000_000u64; // ms
        let at = EPOCH_TICKS + (now_unix as i64 - 2_500) * 10_000; // reported 2.5 s ago
        assert_eq!(updated_tick(at, now_unix, 50_000), 47_500);
        assert_eq!(updated_tick(0, now_unix, 50_000), 50_000, "no time: now");
        let later = EPOCH_TICKS + (now_unix as i64 + 9_000) * 10_000;
        assert_eq!(updated_tick(later, now_unix, 50_000), 50_000, "a clock ahead: now");
    }

    #[test]
    fn players_have_readable_names() {
        assert_eq!(player_name("sonora.exe"), "Sonora");
        assert_eq!(player_name("Spotify.exe"), "Spotify");
        assert_eq!(player_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(player_name("MSEdge"), "Microsoft Edge");
        assert_eq!(player_name("Chrome"), "Google Chrome");
        assert_eq!(player_name("308046B0AF4A39CB"), "Firefox");
        assert_eq!(player_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Media Player");
        assert_eq!(player_name("Contoso.Tunes_1234abcd!App"), "Tunes");
        assert_eq!(player_name(r"C:\Apps\foobar2000.EXE"), "Foobar2000");
        assert_eq!(player_name(""), "");
    }

    #[test]
    fn switching_players_goes_round() {
        assert_eq!(step_player(3, 0, 1), 1);
        assert_eq!(step_player(3, 2, 1), 0);
        assert_eq!(step_player(3, 0, -1), 2);
        assert_eq!(step_player(0, 0, 1), 0);
        let ids = vec!["sonora.exe".to_string(), "Spotify.exe".to_string()];
        assert_eq!(picked_index(&ids, Some("spotify.exe")), Some(1));
        assert_eq!(picked_index(&ids, Some("chrome")), None, "the picked player closed");
        assert_eq!(picked_index(&ids, None), None);
    }

    #[test]
    fn corners_fade_out_and_the_middle_stays() {
        let n = 16;
        let mut px = vec![0xFF80_4020u32; n * n];
        round_corners(&mut px, n, 6.0);
        assert_eq!(px[0] >> 24, 0, "the very corner is gone");
        assert_eq!(px[n * n - 1] >> 24, 0);
        assert_eq!(px[n / 2 * n + n / 2], 0xFF80_4020, "the middle is untouched");
        assert_eq!(px[n / 2], 0xFF80_4020, "the middle of an edge is untouched");
        let edge = px[n + 2]; // on the curve: partly covered, still premultiplied (no channel above alpha)
        let a = edge >> 24;
        assert!(a > 0 && a < 255, "an edge pixel is smooth, got alpha {a}");
        assert!((edge >> 16 & 255) <= a);
        let mut tiny = vec![0xFFFF_FFFFu32; 4];
        round_corners(&mut tiny, 2, 0.0);
        assert_eq!(tiny, vec![0xFFFF_FFFF; 4], "no radius: no change");
    }

    #[test]
    fn the_tint_is_the_covers_colour_not_its_border() {
        // a red cover with a white and a black border
        let mut px = vec![0xFFFF_FFFFu32; 100];
        for p in px.iter_mut().take(60).skip(20) {
            *p = 0xFFE0_2020; // red
        }
        for p in px.iter_mut().skip(80) {
            *p = 0xFF00_0000; // black
        }
        let t = tint_of(&px).expect("a colour");
        let (r, g, b) = (t & 255, t >> 8 & 255, t >> 16 & 255);
        assert!(r > 200 && g < 60 && b < 60, "red wins over white and black: {r},{g},{b}");
        assert_eq!(tint_of(&[0xFF80_8080u32; 50]), None, "grey: no tint");
        assert_eq!(tint_of(&[]), None);
        assert_eq!(card_tint(0x0010_1010, 0x0000_00FF, false) & 255, 0x10 + ((0xFF - 0x10) as f32 * 0.24).round() as u32);
    }
}
