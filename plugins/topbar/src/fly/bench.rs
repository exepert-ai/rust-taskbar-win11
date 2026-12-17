//! topbar: `topbar --bench start [frames] [report]` draws Start off screen with the user's own pins, sizes and folds,
//! folding a group and moving the hover now and then, and writes how long the frames took, part by part. It never
//! touches the running bar or the user's files. Paint code marks its parts with `lap()`, which does nothing outside it.
//! For screenshots: with APPDATA, ProgramData and USERNAME pointed at a demo folder and TOPBAR_BENCH_DEMO=1 it draws
//! that demo's Start and none of this PC's apps (scripts/readme-shots.ps1).

use super::*;
use std::time::{Duration, Instant};

thread_local! {
    // while benchmarking: when the last lap ended, and the time each part took so far (ms)
    static PROF: RefCell<Option<(Instant, Vec<(&'static str, f64)>)>> = const { RefCell::new(None) };
    // the benchmark keeps every change in memory (folds are not written to the user's files)
    pub(super) static NO_SAVE: Cell<bool> = const { Cell::new(false) };
}

/// The time since the last lap goes to `part` (nothing at all unless benchmarking).
pub(super) fn lap(part: &'static str) {
    PROF.with_borrow_mut(|p| {
        if let Some((t, v)) = p {
            let now = Instant::now();
            let ms = (now - *t).as_secs_f64() * 1000.0;
            *t = now;
            match v.iter_mut().find(|e| e.0 == part) {
                Some(e) => e.1 += ms,
                None => v.push((part, ms)),
            }
        }
    });
}

/// The `q` quantile (0..1) of sorted `v`.
fn quantile(v: &[f64], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v[((v.len() - 1) as f64 * q).round() as usize]
}

/// A summary line of frame times (ms).
pub(super) fn summary(times: &[f64]) -> String {
    let mut v = times.to_vec();
    v.sort_by(f64::total_cmp);
    let mean = v.iter().sum::<f64>() / v.len().max(1) as f64;
    format!("mean {mean:.2}  p50 {:.2}  p95 {:.2}  max {:.2}", quantile(&v, 0.5), quantile(&v, 0.95), quantile(&v, 1.0))
}

pub fn bench(what: &str, frames: usize, report: &str) {
    if what != "start" {
        return;
    }
    unsafe {
        NO_SAVE.set(true);
        // TOPBAR_BENCH_FONTS="headings=Segoe UI Variable Display;16;600|apps=Segoe UI;13;400": fonts for this run only
        for part in std::env::var("TOPBAR_BENCH_FONTS").unwrap_or_default().split('|') {
            if let Some((role, spec)) = part.split_once('=') {
                let f: Vec<&str> = spec.split(';').collect();
                if let (Some(r), 3) = (crate::fonts::ROLE_KEYS.iter().position(|k| *k == role.trim()), f.len()) {
                    crate::fonts::set_pick(r, Some(crate::fonts::FontPick { family: f[0].to_string(), size: f[1].parse().unwrap_or(13), weight: f[2].parse().unwrap_or(400) }), false);
                }
            }
        }
        // TOPBAR_BENCH_OPTS="start-card-palette=9,start-rgb=1": options for this run only (by their file names)
        for kv in std::env::var("TOPBAR_BENCH_OPTS").unwrap_or_default().split(',') {
            if let Some((k, v)) = kv.split_once('=') {
                let file = format!("topbar-{}.txt", k.trim());
                if let (Some(&(o, _)), Ok(v)) = (crate::OPTS.iter().find(|(_, f)| *f == file), v.trim().parse::<u32>()) {
                    crate::set_opt_live(o, v);
                }
            }
        }
        load_apps();
        pinned_load();
        names_load();
        sizes_load();
        collapsed_load();
        let (w, h) = size(Kind::Start);
        let cr = RECT { left: 0, top: 0, right: sc(w), bottom: sc(h) };
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, cr.right, cr.bottom);
        let old = SelectObject(mem, bmp);
        // icons as Start would have them: render, let the worker load what it asked for, again until it settles
        enqueue_missing_icons();
        let t0 = Instant::now();
        let mut quiet = 0;
        while t0.elapsed() < Duration::from_secs(30) && quiet < 25 {
            render(mem, cr, Kind::Start);
            std::thread::sleep(Duration::from_millis(120));
            quiet = if drain_ready_icons() { 0 } else { quiet + 1 };
        }
        // TOPBAR_BENCH_CLIP="lights|fold;<frames>;<dir>": frames 33 ms apart, as PNGs to animate (README screenshots)
        if let Ok(spec) = std::env::var("TOPBAR_BENCH_CLIP") {
            record_clip(&spec, mem, bmp, cr);
        }
        // the frames: a group folds or unfolds every 40, the hover moves every 7
        let groups: Vec<String> = PIN_LAYOUT.lock().unwrap().items.iter().filter_map(|it| if let crate::start_pins::StartItem::Group { name, .. } = it { Some(name.clone()) } else { None }).collect();
        let layout = start_layout(w);
        let hovers: Vec<Act> = layout.nodes.iter().filter_map(|n| match *n {
            StartNode::SectionTile { slot, .. } => Some(Act::PinSlot(slot)),
            StartNode::GroupHeader { item, .. } => Some(Act::GroupHead(item)),
            _ => None,
        }).collect();
        let mut times = Vec::with_capacity(frames);
        let mut parts: Vec<(&'static str, f64)> = Vec::new();
        for i in 0..frames {
            if i % 40 == 0 && !groups.is_empty() {
                toggle_fold(&groups[(i / 40) % groups.len()]);
            }
            if i % 7 == 0 && !hovers.is_empty() {
                OVER.set(Some(hovers[(i / 7) % hovers.len()]));
            }
            PROF.set(Some((Instant::now(), Vec::new())));
            let t = Instant::now();
            render(mem, cr, Kind::Start);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
            if let Some((_, v)) = PROF.take() {
                for (k, ms) in v {
                    match parts.iter_mut().find(|e| e.0 == k) {
                        Some(e) => e.1 += ms,
                        None => parts.push((k, ms)),
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(4)); // folds and fades move in real time between frames
        }
        let mut out = format!(
            "Start bench: {w} x {h} logical px at {:.0} % ({} x {} px), {frames} frames, {} pinned groups, sections style {}\r\nframe ms: {}\r\nparts (mean ms per frame):\r\n",
            SCALE.get() * 100.0,
            cr.right,
            cr.bottom,
            groups.len(),
            sections_mode(),
            summary(&times)
        );
        parts.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (k, ms) in parts {
            out.push_str(&format!("  {k:<12} {:.3}\r\n", ms / frames.max(1) as f64));
        }
        // TOPBAR_BENCH_DAMAGE=1: hovers drawn only where they change, held against whole frames
        if std::env::var("TOPBAR_BENCH_DAMAGE").is_ok() {
            out.push_str(&damage_check(mem, cr));
        }
        // the hover's hit test, per mouse move: Start laid out again (as it was) or the frame's layout kept
        let points: Vec<(i32, i32)> = (0..2000).map(|i| ((i * 37) % cr.right.max(1), (i * 53) % cr.bottom.max(1))).collect();
        let per_call = |f: &dyn Fn(i32, i32) -> Option<Act>| {
            let t = Instant::now();
            for &(x, y) in &points {
                std::hint::black_box(f(x, y));
            }
            t.elapsed().as_secs_f64() * 1e6 / points.len() as f64
        };
        let fresh = per_call(&|x, y| act_at(Kind::Start, x, y).map(|a| a.1));
        let kept = per_call(&|x, y| hover_at(Kind::Start, x, y));
        out.push_str(&format!("hover hit test us per move: laid out again {fresh:.1}, the frame's layout {kept:.1}\r\n"));
        // RGB lighting alone: the layer and the lights over it
        if LIGHT_NEXT.get() {
            let mut lt = Vec::new();
            for _ in 0..300 {
                let t = Instant::now();
                light_into(mem);
                lt.push(t.elapsed().as_secs_f64() * 1000.0);
                std::thread::sleep(Duration::from_millis(2));
            }
            out.push_str(&format!("lighting-only frame ms: {}\r\n", summary(&lt)));
        }
        out.push_str(&frame_clock_report());
        let _ = std::fs::write(report, out);
        // the last frame, to look at
        save_png(mem, bmp, cr, &format!("{report}.png"));
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
    }
}

/// Records `frames` frames of Start 33 ms apart on a set clock (saving one takes longer than that) into
/// `<dir>\frame-NNN.png`: "lights" lets the RGB lighting run, "fold" folds the first open group and opens it again,
/// "drag" holds the first loose tile over the first group's heading, "drag-card" over the empty part of its card, and
/// "menu", "menu-group", "menu-empty" open Start's right-click menu with a submenu.
unsafe fn record_clip(spec: &str, mem: HDC, bmp: HBITMAP, cr: RECT) {
    let mut it = spec.splitn(3, ';');
    let (Some(kind), Some(frames), Some(dir)) = (it.next(), it.next().and_then(|n| n.trim().parse::<usize>().ok()), it.next()) else {
        return;
    };
    let _ = std::fs::create_dir_all(dir);
    let group = PIN_LAYOUT.lock().unwrap().items.iter().find_map(|it| match it {
        crate::start_pins::StartItem::Group { name, .. } if !is_collapsed(name) => Some(name.clone()),
        _ => None,
    });
    // "drag": the first loose tile held over the first group's heading, as a drag into a group (Start used to hang there)
    if kind == "drag" {
        let w = size(Kind::Start).0;
        let layout = start_layout(w);
        let tile = layout.nodes.iter().find_map(|n| match *n {
            StartNode::SectionTile { slot, src: crate::start_pins::AppRef::Loose(_), .. } => Some(slot),
            _ => None,
        });
        let head = layout.nodes.iter().find_map(|n| match *n {
            StartNode::GroupHeader { left, top, right, bottom, .. } => Some(((left + right) / 2, (top + bottom) / 2)),
            _ => None,
        });
        if let (Some(slot), Some((lx, ly))) = (tile, head) {
            let s = SCALE.get();
            let at = ((lx as f32 * s) as i32, ((ly + list_y() - SCROLL_Y.get()) as f32 * s) as i32);
            SEC_DRAG.set(Some(SecDrag { src: SecSrc::Tile(slot), down: at, cur: at, active: true }));
        }
    }
    // "menu": the right-click menu of the first tile in a group, with Move to group open; "menu-group": a heading's,
    // with Colour open; "menu-empty": the empty space's, with All apps list open; "drag-card": the first loose tile
    // held over the empty bottom of the first group's card
    if kind.starts_with("menu") || kind == "drag-card" {
        let w = size(Kind::Start).0;
        let layout = start_layout(w);
        let dy = list_y() - SCROLL_Y.get(); // layout px to Start's logical px
        let first_member = layout.nodes.iter().find_map(|n| match *n {
            StartNode::SectionTile { slot, src: crate::start_pins::AppRef::Member(..), left, bottom, .. } => Some((slot, left, bottom)),
            _ => None,
        });
        let first_head = layout.nodes.iter().find_map(|n| match *n {
            StartNode::GroupHeader { item, left, bottom, end, card, .. } => Some((item, left, bottom, end, card)),
            _ => None,
        });
        match kind {
            "menu" => {
                if let Some((slot, l, b)) = first_member {
                    if let Some(t) = target_of(Some(Act::PinSlot(slot)), 0) {
                        bench_menu(t, (l + 48, b - 34 + dy), Some(Sub::MoveTo));
                    }
                }
            }
            "menu-group" => {
                if let Some((item, l, b, ..)) = first_head {
                    if let Some(t) = target_of(Some(Act::GroupHead(item)), 0) {
                        bench_menu(t, (l + 60, b - 8 + dy), Some(Sub::Colour));
                    }
                }
            }
            "menu-empty" => bench_menu(Target::Empty, (w - 560, list_y() + 360), Some(Sub::AllApps)),
            _ => {
                let tile = layout.nodes.iter().find_map(|n| match *n {
                    StartNode::SectionTile { slot, src: crate::start_pins::AppRef::Loose(_), .. } => Some(slot),
                    _ => None,
                });
                if let (Some(slot), Some((_, _, _, end, (_, _, right)))) = (tile, first_head) {
                    let s = SCALE.get();
                    let at = (((right - 40) as f32 * s) as i32, ((end - 4 + dy) as f32 * s) as i32);
                    SEC_DRAG.set(Some(SecDrag { src: SecSrc::Tile(slot), down: at, cur: at, active: true }));
                }
            }
        }
    }
    let mut t = now_ms();
    for i in 0..frames {
        crate::anim::CLOCK.set(t);
        if let (Some(g), "fold") = (&group, kind) {
            if i == frames / 6 || i == frames * 4 / 6 {
                toggle_fold(g);
            }
        }
        render(mem, cr, Kind::Start);
        if kind == "lights" {
            light_into(mem);
        }
        save_png(mem, bmp, cr, &format!("{dir}\\frame-{i:03}.png"));
        t += 33;
    }
    crate::anim::CLOCK.set(0);
    SEC_DRAG.set(None);
    close_menu();
}

/// Hovers drawn as the window draws them, only where they change (and then the fade where it fades), each held
/// against the whole frame at the same moment: the pixels that differ (0 is right) and the time of each.
unsafe fn damage_check(mem: HDC, cr: RECT) -> String {
    let rs = rects(Kind::Start);
    let all = |f: fn(&Act) -> bool| rs.iter().map(|(_, a)| *a).filter(f).collect::<Vec<_>>();
    let (slots, rows, heads, power) = (all(|a| matches!(a, Act::PinSlot(_))), all(|a| matches!(a, Act::App(_))), all(|a| matches!(a, Act::GroupHead(_))), all(|a| matches!(a, Act::Power(_))));
    let mut cases: Vec<(&str, Option<Act>, Option<Act>)> = Vec::new();
    if slots.len() > 2 {
        cases.push(("tile to the next tile", Some(slots[0]), Some(slots[1])));
        cases.push(("tile to a far tile", Some(slots[1]), Some(slots[slots.len() - 1])));
    }
    if rows.len() > 3 {
        cases.push(("A-Z row to a row", Some(rows[0]), Some(rows[3])));
    }
    if let (Some(&hd), Some(&sl)) = (heads.first(), slots.get(2)) {
        cases.push(("heading to a tile", Some(hd), Some(sl)));
    }
    if let Some(&p) = power.first() {
        cases.push(("onto a power button", None, Some(p)));
        cases.push(("off a power button", Some(p), None));
    }
    cases.push(("off the keyboard button", Some(Act::Keyboard), None));
    let mut out = String::from("hover drawn in part against the whole frame:\r\n");
    let t0 = now_ms() + 100_000; // every fold, glide and rise long done
    let run = |name: &str, from: Option<Act>, to: Option<Act>, t: u64, out: &mut String| {
        // settled first: every fade of the last case run out
        OVER.set(from);
        for i in 0..8 {
            crate::anim::CLOCK.set(t + 40 * i);
            render(mem, cr, Kind::Start);
        }
        let t = t + 400;
        crate::anim::CLOCK.set(t);
        OVER.set(to);
        let Some(places) = hover_places(&hover_rects(Kind::Start), from, to) else {
            out.push_str(&format!("  {name}: the whole frame\r\n"));
            return;
        };
        // the hover's frame, then the fade's next ones where it fades, each against the whole frame then
        let mut parts = merged(places);
        for step in 0..3 {
            let a0 = Instant::now();
            render_parts(mem, cr, Kind::Start, &parts);
            let t_part = a0.elapsed().as_secs_f64() * 1000.0;
            let next = DAMAGE.take();
            let drawn = back_pixels();
            let a1 = Instant::now();
            render(mem, cr, Kind::Start);
            let t_whole = a1.elapsed().as_secs_f64() * 1000.0;
            let whole = back_pixels();
            let (w, mut n, mut bx) = (cr.right, 0, (i32::MAX, i32::MAX, i32::MIN, i32::MIN));
            for (i, (a, b)) in drawn.iter().zip(&whole).enumerate() {
                if (a ^ b) & 0xFF_FFFF != 0 {
                    let (x, y) = (i as i32 % w, i as i32 / w);
                    n += 1;
                    bx = (bx.0.min(x), bx.1.min(y), bx.2.max(x), bx.3.max(y));
                }
            }
            let sizes: Vec<String> = parts.iter().map(|p| format!("{}x{}", p.right - p.left, p.bottom - p.top)).collect();
            let at = if n > 0 { format!(" at x {}..{}, y {}..{}", bx.0, bx.2, bx.1, bx.3) } else { String::new() };
            out.push_str(&format!("  {name}{}: parts {} in {t_part:.2} ms (whole {t_whole:.2} ms), pixels that differ: {n}{at}\r\n", if step == 0 { String::new() } else { format!(", fade {step}") }, sizes.join(" + ")));
            if next.is_empty() {
                break;
            }
            parts = merged(next);
            crate::anim::CLOCK.set(t + 16 * (step as u64 + 1));
        }
    };
    for (k, (name, from, to)) in cases.into_iter().enumerate() {
        run(name, from, to, t0 + k as u64 * 10_000, &mut out);
    }
    // the right-click menu: the pointer from its first row to the next
    let first = rs.iter().find_map(|(_, a)| if let Act::PinSlot(s) = a { Some(*s) } else { None });
    if let Some(t) = first.and_then(|s| target_of(Some(Act::PinSlot(s)), 0)) {
        bench_menu(t, (400, 300), None);
        let rows: Vec<Act> = menu_rects().into_iter().map(|(_, a)| a).filter(|a| matches!(a, Act::SMenu(0, r, 0) if *r != u16::MAX)).collect();
        if rows.len() > 1 {
            run("menu row to the next row", Some(rows[0]), Some(rows[1]), t0 + 900_000, &mut out);
        }
        close_menu();
    }
    crate::anim::CLOCK.set(0);
    OVER.set(None);
    out
}

/// How often the frame clock ticks on this PC, against the compositor's own refresh rate.
fn frame_clock_report() -> String {
    use windows_sys::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
    let mut ti: DWM_TIMING_INFO = unsafe { zeroed() };
    ti.cbSize = size_of::<DWM_TIMING_INFO>() as u32;
    let hz = if unsafe { DwmGetCompositionTimingInfo(null_mut(), &mut ti) } == 0 && ti.rateRefresh.uiDenominator != 0 {
        ti.rateRefresh.uiNumerator as f64 / ti.rateRefresh.uiDenominator as f64
    } else {
        0.0
    };
    let ticks = measure_clock(2000);
    let mean = ticks.iter().sum::<f64>() / ticks.len().max(1) as f64;
    format!(
        "compositor refresh: {hz:.1} Hz ({:.2} ms)\r\nframe clock (an idle probe window, 2 s): {} ticks, ms between: {}  (= {:.0} Hz)\r\n",
        if hz > 0.0 { 1000.0 / hz } else { 0.0 },
        ticks.len(),
        summary(&ticks),
        if mean > 0.0 { 1000.0 / mean } else { 0.0 }
    )
}

/// The bitmap as a PNG through GDI+ (for a look at what was measured).
unsafe fn save_png(_dc: HDC, bmp: HBITMAP, _cr: RECT, path: &str) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let mut img: *mut GpBitmap = null_mut();
    if GdipCreateBitmapFromHBITMAP(bmp, null_mut(), &mut img) != 0 || img.is_null() {
        return;
    }
    // the PNG encoder's CLSID: {557CF406-1A04-11D3-9A73-0000F81EF32E}
    let png = windows_sys::core::GUID { data1: 0x557C_F406, data2: 0x1A04, data3: 0x11D3, data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E] };
    GdipSaveImageToFile(img as *mut GpImage, wide(path).as_ptr(), &png, null());
    GdipDisposeImage(img as *mut GpImage);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantiles_and_summary() {
        assert_eq!(quantile(&[1.0, 2.0, 3.0, 4.0, 5.0], 0.5), 3.0);
        assert_eq!(quantile(&[], 0.5), 0.0);
        assert_eq!(summary(&[2.0, 1.0, 3.0]), "mean 2.00  p50 2.00  p95 3.00  max 3.00");
    }

    #[test]
    fn laps_do_nothing_outside_a_benchmark() {
        lap("x");
        assert!(PROF.with_borrow(|p| p.is_none()));
    }
}
