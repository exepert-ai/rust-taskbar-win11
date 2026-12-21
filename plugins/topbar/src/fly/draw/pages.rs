//! topbar flyouts: what each kind of flyout draws
//! (one function per arm of `paint`; shares the parent's items through `super::*`).
#![allow(unsafe_op_in_unsafe_fn)] // the arms sat inside an unsafe block

use super::*;

pub(super) unsafe fn paint_quick(dc: HDC, k: Kind, w: i32, h: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_semi: HFONT, f_gs: HFONT, f_tiny: HFONT) {
    let card = card();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
    let (vol, muted) = VOL.get();
        let rs = rects(k);
        let q = WIFI.get();
        let ssid = NETS.with_borrow(|n| n.iter().find(|n| n.connected).map(|n| n.ssid.clone()));
        let wsub = match (q >= 0, ssid) {
            (true, Some(s)) => s,
            (true, None) => t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接", es: "Conectado", de: "Verbunden", fr: "Connecté", tr: "Bağlı", tw: "已連線").into(),
            _ if NETS.with_borrow(|n| n.is_empty()) => t!("Выключен", "Off", ja: "オフ", pt: "Desligado", zh: "关", es: "Desactivado", de: "Aus", fr: "Désactivé", tr: "Kapalı", tw: "關閉").into(),
            _ => t!("Не подключено", "Not connected", ja: "未接続", pt: "Não conectado", zh: "未连接", es: "No conectado", de: "Nicht verbunden", fr: "Non connecté", tr: "Bağlı değil", tw: "未連線").into(),
        };
        let QuickState { access: acc, saver: eco, night_light: night } = QUICK_CACHE.get();
        let (bt, air) = (crate::quick::bluetooth(), crate::quick::airplane());
        let onoff = |b: Option<bool>| match b {
            Some(true) => t!("Вкл.", "On", ja: "オン", pt: "Ligado", zh: "开", es: "Activado", de: "Ein", fr: "Activé", tr: "Açık", tw: "開啟").to_string(),
            Some(false) => t!("Выкл.", "Off", ja: "オフ", pt: "Desligado", zh: "关", es: "Desactivado", de: "Aus", fr: "Désactivé", tr: "Kapalı", tw: "關閉").to_string(),
            None => t!("Нет", "None", ja: "なし", pt: "Nenhum", zh: "无", es: "Ninguno", de: "Keine", fr: "Aucun", tr: "Yok", tw: "無").to_string(),
        };
        let hot = crate::quick::hotspot();
        let states = [q >= 0, bt == Some(true), air == Some(true), acc, eco, false, hot == Some(true), night == Some(true), false];
        let tiles = [
            ("\u{E701}", "Wi‑Fi".to_string(), wsub),
            ("\u{E702}", t!("Bluetooth", "Bluetooth", ja: "Bluetooth", pt: "Bluetooth", zh: "蓝牙", tw: "藍牙").to_string(), onoff(bt)),
            ("\u{E709}", t!("Авиарежим", "Airplane mode", ja: "機内モード", pt: "Modo avião", zh: "飞行模式", es: "Modo avión", de: "Flugzeugmodus", fr: "Mode avion", tr: "Uçak modu", tw: "飛航模式").to_string(), onoff(air)),
            ("\u{E776}", t!("Спец. возможности", "Accessibility", ja: "アクセシビリティ", pt: "Acessibilidade", zh: "辅助功能", es: "Accesibilidad", de: "Barrierefreiheit", fr: "Accessibilité", tr: "Erişilebilirlik", tw: "協助工具").to_string(), onoff(Some(acc))),
            ("\u{E945}", t!("Экономия энергии", "Energy saver", ja: "省エネ", pt: "Economia de energia", zh: "节能模式", es: "Modo ahorro", de: "Energiesparmodus", fr: "Économiseur d’énergie", tr: "Enerji tasarrufu", tw: "省電模式").to_string(), onoff(Some(eco))),
            ("\u{E7F0}", t!("Субтитры", "Live captions", ja: "ライブ キャプション", pt: "Legendas ao vivo", zh: "实时字幕", es: "Subtítulos", de: "Live-Untertitel", fr: "Sous-titres en direct", tr: "Canlı altyazılar", tw: "即時字幕").to_string(), String::new()),
            ("\u{E704}", t!("Точка доступа", "Mobile hotspot", ja: "モバイル ホットスポット", pt: "Hotspot móvel", zh: "移动热点", es: "Zona Wi-Fi", de: "Mobiler Hotspot", fr: "Point d’accès mobile", tr: "Mobil erişim noktası", tw: "行動熱點").to_string(), onoff(hot)),
            ("\u{E708}", t!("Ночной свет", "Night light", ja: "夜間モード", pt: "Luz noturna", zh: "夜间模式", es: "Luz nocturna", de: "Nachtlicht", fr: "Éclairage nocturne", tr: "Gece ışığı", tw: "夜間光線", ko: "야간 모드").to_string(), onoff(night)),
            ("\u{E7F4}", t!("Проецировать", "Project", ja: "表示", pt: "Projetar", zh: "投影", es: "Proyectar", de: "Projizieren", fr: "Projeter", tr: "Yansıt", tw: "投影").to_string(), String::new()),
        ];
        let drawn = tiles_drawn();
        let lifted = TILE_GRAB.get().filter(|&g| dragging(g)).map(|g| g.0 as usize);
        // the dragged tile last, so it passes over the others
        let mut ids: Vec<usize> = (0..tiles.len()).filter(|&i| Some(i) != lifted).collect();
        ids.extend(lifted);
        for i in ids {
            let (glyph, label, sub) = &tiles[i];
            let (tl, tt) = drawn[i];
            let full = r(tl, tt, tl + TILE_W, tt + TILE_H);
            if lifted == Some(i) {
                // lifted off the grid: a soft shadow under it
                fill(dc, RECT { left: full.left - sc(2), top: full.top + sc(4), right: full.right + sc(2), bottom: full.bottom + sc(8) }, mix(pal().bg, 0, if style().light() { 0.12 } else { 0.5 }), sc(20));
            }
            let on = states[i];
            // the whole tile takes a hint of the accent when the switch is on, and its edge follows suit
            let base = if on { mix(card, pal().accent, 0.2) } else { card };
            panel(dc, full, base, if on { mix(base, pal().accent, 0.6) } else { edge(base) }, sc(20));
            g(Act::Tile(i as u8), inset(full, 2), base, mix(base, pal().text, 0.05), sc(18));
            // the round icon badge: lit in the accent when on
            let badge = r(tl + 10, tt + 10, tl + 44, tt + 44);
            fill(dc, badge, if on { pal().accent } else { mix(base, pal().text, 0.12) }, sc(34));
            let ink = if on { on_accent() } else { pal().text };
            if i == 0 {
                // the same arcs as the bar: lit by the signal, a cross when not connected
                wifi_glyph(dc, (badge.left + badge.right) / 2, (badge.top + badge.bottom) / 2 - sc(1), sc(16), if q >= 0 { arcs_lit(q) } else { 0 }, ink, mix(ink, if on { pal().accent } else { card }, 0.55), if q < 0 { 1 } else { 0 });
            } else {
                SelectObject(dc, f_glyph);
                text(dc, glyph, badge, ink, DT_CENTER);
            }
            if let Some(m) = more(i as u8) {
                // the corner button is quiet until the pointer is on it
                let mr = r(tl + 66, tt + 8, tl + 96, tt + 38);
                if over == Some(m) {
                    g(m, mr, base, mix(base, pal().text, 0.12), sc(28));
                }
                SelectObject(dc, f_gs);
                text(dc, "\u{E76C}", mr, if over == Some(m) { pal().text } else { mix(pal().text, base, 0.45) }, DT_CENTER);
            }
            SelectObject(dc, f_semi);
            text(dc, label.as_str(), r(tl + 12, tt + 47, tl + 100, tt + 63), pal().text, DT_LEFT);
            if !sub.is_empty() {
                SelectObject(dc, f_tiny);
                text(dc, sub, r(tl + 12, tt + 62, tl + 100, tt + 76), pal().dim, DT_LEFT);
            }
        }
        // sliders sit together on one card
        let n = sliders();
        panel(dc, r(16, SL_TOP - 4, w - 16, SL_TOP + 4 + 44 * n + OUTPUT_H), card, edge(card), sc(24));
        let mut y = SL_TOP;
        let b = BRIGHT.get();
        if b >= 0 {
            SelectObject(dc, f_glyph);
            text(dc, "\u{E706}", r(24, y, 60, y + 40), mix(pal().dim, pal().text, 0.5), DT_CENTER);
            let brc = rs.iter().find(|(_, a)| *a == Act::BrightSlide).unwrap().0;
            track(dc, brc, b as f32 / 100.0);
            SelectObject(dc, f_semi);
            text(dc, &format!("{}%", b.clamp(0, 100)), RECT { left: brc.right - sc(SL_PCT_W), right: brc.right - sc(4), ..brc }, pal().dim, DT_RIGHT);
            y += 44;
        }
        g(Act::Mute, r(24, y + 2, 60, y + 38), card, mix(card, pal().text, 0.08), sc(36));
        SelectObject(dc, f_glyph);
        text(dc, if muted || vol == 0 { "\u{E74F}" } else { "\u{E767}" }, r(24, y, 60, y + 40), if muted { BAD } else { mix(pal().dim, pal().text, 0.5) }, DT_CENTER);
        let vrc = rs.iter().find(|(_, a)| *a == Act::VolSlide).unwrap().0;
        let vpct = if muted { 0 } else { vol.max(0) };
        track(dc, vrc, vpct as f32 / 100.0);
        SelectObject(dc, f_semi);
        text(dc, &format!("{}%", vpct.clamp(0, 100)), RECT { left: vrc.right - sc(SL_PCT_W), right: vrc.right - sc(4), ..vrc }, pal().dim, DT_RIGHT);
        let row = rs.iter().find(|(_, a)| *a == Act::Outputs).unwrap().0;
        g(Act::Outputs, row, card, mix(card, pal().text, 0.08), sc(12));
        SelectObject(dc, f_txt);
        OUTPUT_NAME.with_borrow(|name| {
            let label = if name.is_empty() { output_title() } else { name.as_str() };
            text(dc, label, RECT { left: row.left + sc(10), right: row.right - sc(36), ..row }, pal().text, DT_LEFT | DT_END_ELLIPSIS);
        });
        SelectObject(dc, f_glyph);
        text(dc, "\u{E76C}", RECT { left: row.right - sc(36), ..row }, pal().dim, DT_CENTER);
        paint_media(dc, w, over, f_semi, f_small, f_glyph, f_gs, f_tiny);
        // footer: the battery in a pill, the settings gear in a circle
        let (pct, ac) = BAT.get();
        if pct >= 0 {
            let pill = r(16, h - 48, 102, h - 12);
            panel(dc, pill, card, edge(card), sc(36));
            SelectObject(dc, f_glyph);
            text(dc, if ac { "\u{E83E}" } else { "\u{E83F}" }, r(26, h - 48, 50, h - 12), if ac { GOOD } else if pct <= 15 { BAD } else { pal().text }, DT_CENTER);
            SelectObject(dc, f_semi);
            text(dc, &format!("{pct}%"), r(54, h - 48, 98, h - 12), pal().text, DT_LEFT);
        }
        let gear = r(w - 54, h - 50, w - 14, h - 10);
        let hg = over == Some(Act::Settings("ms-settings:"));
        panel(dc, gear, card, edge(card), sc(40));
        g(Act::Settings("ms-settings:"), inset(gear, 1), card, if hg { mix(card, pal().accent, 0.18) } else { mix(card, pal().text, 0.08) }, sc(38));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E713}", gear, if hg { pal().accent } else { pal().text }, DT_CENTER);
}

/// The music card: the song's cover (a note without one), the player's name with arrows to the other players, the
/// title, the artist and album, the progress bar between the elapsed time and the length, and previous / play-pause /
/// next. The card takes a tint from the cover.
#[allow(clippy::too_many_arguments)]
unsafe fn paint_media(dc: HDC, w: i32, over: Option<Act>, f_semi: HFONT, f_small: HFONT, f_glyph: HFONT, f_gs: HFONT, f_tiny: HFONT) {
    let mp = media_parts(w);
    let m = crate::quick::MEDIA.lock().unwrap().clone();
    let key = m.as_ref().map(|m| m.art_key.clone()).unwrap_or_default();
    art::showing(FH.get(), mp.art.right - mp.art.left);
    let card = card();
    let base = art::tint(&key).filter(|_| m.is_some()).map_or(card, |t| crate::player::card_tint(card, t, style().light()));
    panel(dc, mp.card, base, edge(base), sc(24));
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
    // the cover, or a note on a soft square of the same size
    if !(m.is_some() && art::draw(dc, mp.art.left, mp.art.top, &key)) {
        fill(dc, mp.art, mix(base, pal().text, 0.08), sc(20));
        SelectObject(dc, f_glyph);
        text(dc, "\u{EC4F}", mp.art, pal().dim, DT_CENTER);
    }
    match &m {
        Some(m) => {
            let others = m.players.len() > 1;
            // the player, and which of how many when there are more
            SelectObject(dc, f_tiny);
            let name = crate::player::player_name(&m.app_id);
            let label = if others { format!("{name} · {}/{}", m.index + 1, m.players.len()) } else { name };
            let name_rc = if others { RECT { right: mp.arrows[0].left - sc(4), ..mp.name } } else { mp.name };
            text(dc, &label, name_rc, pal().dim, DT_LEFT | DT_END_ELLIPSIS);
            if others {
                SelectObject(dc, f_gs);
                for (i, a) in [Act::Media(8), Act::Media(9)].into_iter().enumerate() {
                    g(a, mp.arrows[i], base, mix(base, pal().text, 0.12), sc(24));
                    text(dc, if i == 0 { "\u{E76B}" } else { "\u{E76C}" }, mp.arrows[i], pal().text, DT_CENTER);
                }
            }
            // the title lights up where a click brings the player to the front
            SelectObject(dc, f_semi);
            let title = if m.title.is_empty() { t!("Без названия", "Untitled", ja: "タイトルなし", pt: "Sem título", zh: "无标题", es: "Sin título", de: "Ohne Titel", fr: "Sans titre", tr: "Başlıksız", tw: "未命名") } else { m.title.as_str() };
            text(dc, title, mp.title, if hot(Act::Media(7)) { pal().accent } else { pal().text }, DT_LEFT | DT_END_ELLIPSIS);
            SelectObject(dc, f_small);
            let sub = match (m.artist.is_empty(), m.album.is_empty()) {
                (false, false) => format!("{} · {}", m.artist, m.album),
                (false, true) => m.artist.clone(),
                (true, false) => m.album.clone(),
                (true, true) => String::new(),
            };
            text(dc, &sub, mp.sub, pal().dim, DT_LEFT | DT_END_ELLIPSIS);
            // the progress bar: where the song is (or where the held bar points), the elapsed time and the length
            if m.can_seek {
                let now = windows_sys::Win32::System::SystemInformation::GetTickCount64();
                let held = SEEK_AT.get();
                let at = held.unwrap_or_else(|| crate::player::position_now(m.pos, m.end, m.updated_ms, now, m.playing));
                let frac = (at / m.end).clamp(0.0, 1.0);
                let (l, rr, cy, th) = (mp.track.left, mp.track.right, (mp.track.top + mp.track.bottom) / 2, sc(4).max(2));
                let line = |left: i32, right: i32| RECT { left, top: cy - th / 2, right, bottom: cy - th / 2 + th };
                fill(dc, line(l, rr), mix(base, pal().text, 0.16), th);
                let x = l + ((rr - l) as f64 * frac).round() as i32;
                if x > l {
                    fill(dc, line(l, x), pal().accent, th);
                }
                if hot(Act::Media(6)) || held.is_some() {
                    let d = sc(12);
                    fill(dc, RECT { left: x - d / 2, top: cy - d / 2, right: x - d / 2 + d, bottom: cy - d / 2 + d }, pal().accent, d);
                }
                SelectObject(dc, f_tiny);
                text(dc, &crate::player::fmt_time(at), mp.elapsed, pal().dim, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                text(dc, &crate::player::fmt_time(m.end), mp.total, pal().dim, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
            }
        }
        None => {
            SelectObject(dc, f_semi);
            text(dc, t!("Ничего не воспроизводится", "Nothing playing", ja: "再生中のメディアはありません", pt: "Nada em reprodução", zh: "没有正在播放的内容", es: "Nada en reproducción", de: "Keine Wiedergabe", fr: "Aucune lecture en cours", tr: "Bir şey çalmıyor", tw: "目前沒有播放任何內容"), mp.title, pal().dim, DT_LEFT | DT_END_ELLIPSIS);
        }
    }
    // previous / play-pause / next: play-pause sits on a disc, lit in the accent while a song plays
    SelectObject(dc, f_glyph);
    let playing = m.as_ref().is_some_and(|m| m.playing);
    let pb = mp.buttons[1];
    fill(dc, pb, if playing { pal().accent } else { mix(base, pal().text, 0.1) }, pb.right - pb.left);
    for (j, rc) in mp.buttons.iter().enumerate() {
        let a = Act::Media(j as u8);
        if m.is_some() {
            if j == 1 {
                g(a, *rc, if playing { pal().accent } else { mix(base, pal().text, 0.1) }, if playing { mix(pal().accent, pal().text, 0.15) } else { mix(base, pal().text, 0.18) }, rc.right - rc.left);
            } else {
                g(a, *rc, base, mix(base, pal().text, 0.08), rc.right - rc.left);
            }
        }
        let glyph = match j { 0 => "\u{E892}", 2 => "\u{E893}", _ if playing => "\u{E769}", _ => "\u{E768}" };
        let ink = match (m.is_some(), playing && j == 1) {
            (false, _) => pal().dim,
            (true, true) => on_accent(),
            (true, false) => pal().text,
        };
        text(dc, glyph, *rc, ink, DT_CENTER);
    }
}

pub(super) unsafe fn paint_cal(dc: HDC, w: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_title: HFONT, f_semi: HFONT, f_gs: HFONT, f_label: HFONT) {
    let card = card();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
        let (y, m) = CAL.get();
        SelectObject(dc, f_title);
        text(dc, &month_title(y, m), r(16, 10, w - 100, 42), pal().text, DT_LEFT);
        SelectObject(dc, f_glyph);
        text(dc, "\u{E70E}", r(w - 84, 10, w - 52, 42), pal().text, DT_CENTER);
        text(dc, "\u{E70D}", r(w - 48, 10, w - 16, 42), pal().text, DT_CENTER);
        SelectObject(dc, f_small);
        for (i, d) in weekday_initials().iter().enumerate() {
            text(dc, d, r(18 + 42 * i as i32, 54, 60 + 42 * i as i32, 78), pal().dim, DT_CENTER);
        }
        let (first, dim) = cal_grid(y, m);
        let n = crate::rem::now();
        let picked = pick_day();
        SelectObject(dc, f_txt);
        for d in 1..=dim {
            let (col, row) = ((first + d - 1) % 7, (first + d - 1) / 7);
            let cell = r(18 + 42 * col, 84 + 40 * row, 60 + 42 * col, 120 + 40 * row);
            let today = (n.0, n.1, n.2) == (y, m, d);
            if today {
                fill(dc, cell, pal().accent, sc(18));
            } else if picked == (y, m, d) {
                fill(dc, cell, mix(pal().bg, pal().text, 0.14), sc(18)); // the day the reminders below are for
            } else {
                g(Act::CalDay(d), cell, pal().bg, mix(pal().bg, pal().text, 0.07), sc(18));
            }
            text(dc, &d.to_string(), cell, if today { pal().bg } else { pal().text }, DT_CENTER);
            if !crate::rem::on_day((y, m, d)).is_empty() {
                let (cx, by) = ((cell.left + cell.right) / 2, cell.bottom - sc(7)); // a dot: something is set for this day
                fill(dc, RECT { left: cx - sc(2), top: by, right: cx + sc(2), bottom: by + sc(4) }, if today { pal().bg } else { pal().accent }, sc(4));
            }
        }
        // reminders for the picked day
        fill(dc, r(16, CAL_H - 2, w - 16, CAL_H - 1), pal().line, 0);
        SelectObject(dc, f_semi);
        let rems = crate::rem::on_day(picked);
        text(dc, &format!("{} · {} {}", t!("Напоминания", "Reminders", ja: "リマインダー", pt: "Lembretes", zh: "提醒"), picked.2, month_title(picked.0, picked.1)), r(20, CAL_H + 6, w - 20, CAL_H + 34), pal().text, DT_LEFT);
        let (inp, add) = (rem_input(w), rem_add(w));
        fill(dc, inp, mix(card, pal().text, 0.06), sc(10));
        SelectObject(dc, f_small);
        let typed = REM_TEXT.with_borrow(|t| t.clone());
        let inner = RECT { left: inp.left + sc(10), right: inp.right - sc(8), ..inp };
        if typed.is_empty() {
            text(dc, t!("Напр. 15:30 позвонить — Enter", "e.g. 15:30 call mum, then Enter", ja: "例: 15:30 電話 — Enter", pt: "ex.: 15:30 ligar — Enter", zh: "例如 15:30 打电话，回车"), inner, pal().dim, DT_LEFT);
        } else {
            text(dc, &format!("{typed}|"), inner, pal().text, DT_LEFT);
        }
        fill(dc, add, pal().accent, sc(10)); // g() only paints while hovered, so the button itself is drawn first
        g(Act::RemAdd, add, pal().accent, mix(pal().accent, pal().text, 0.25), sc(10));
        text(dc, t!("Добавить", "Add", ja: "追加", pt: "Add", zh: "添加"), add, pal().bg, DT_CENTER);
        if REM_PAST.get() {
            text(dc, t!("Это время уже прошло: выберите другое", "That time has already passed: pick a later one", ja: "その時刻は過ぎています: 後の時刻を指定してください", pt: "Esse horário já passou: escolha um mais tarde", zh: "该时间已过：请选择之后的时间"), r(20, CAL_H + 74, w - 20, CAL_H + 100), WARN, DT_LEFT);
        }
        for (i, rm) in rems.iter().take(REM_ROWS).enumerate() {
            let top = CAL_H + 74 + 30 * i as i32;
            fill(dc, rem_del(w, i as i32), mix(card, pal().text, 0.08), sc(13)); // the delete button, visible without hover
            text(dc, &format!("{:02}:{:02}", rm.at.3, rm.at.4), r(20, top, 64, top + 26), pal().accent, DT_LEFT);
            text(dc, &rm.text, r(66, top, w - 48, top + 26), pal().text, DT_LEFT);
            let x = rem_del(w, i as i32);
            g(Act::RemDel(i), x, pal().bg, mix(pal().bg, pal().text, 0.12), sc(13));
            SelectObject(dc, f_gs);
            text(dc, "\u{E711}", x, pal().dim, DT_CENTER);
            SelectObject(dc, f_small);
        }
        if rems.len() > REM_ROWS {
            text(dc, &format!("+{}", rems.len() - REM_ROWS), r(20, CAL_H + 74 + 30 * REM_ROWS as i32, w - 20, CAL_H + rem_h() - 8), pal().dim, DT_RIGHT);
        }
        // notifications (fly/notes.rs)
        notes::paint(dc, w, f_txt, f_small, f_glyph, f_semi, f_gs, f_label);
}

pub(super) unsafe fn paint_wifi(dc: HDC, k: Kind, w: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_title: HFONT, f_semi: HFONT, f_gs: HFONT) {
    let card = card();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
        let on = NETS.with_borrow(|n| !n.is_empty()) || WIFI.get() >= 0;
        let state = net();
        // header: the title, and a status line only when it says something the list does not
        let note = NOTE.with_borrow(|n| n.clone());
        let sub = if !note.is_empty() {
            Some((note, pal().dim))
        } else if !NET_READY.get() {
            None
        } else if NO_ACCESS.get() {
            Some((t!("Список сетей: включите геолокацию в Windows", "Turn on Windows location to see networks", ja: "一覧には Windows の位置情報が必要です", pt: "Ative a localização para ver as redes", zh: "请开启 Windows 定位以查看网络", es: "Activa la ubicación de Windows para ver las redes", de: "Standort in Windows aktivieren, um Netzwerke zu sehen", fr: "Activez la localisation Windows pour voir les réseaux", tr: "Ağları görmek için Windows konum hizmetini aç", tw: "請開啟 Windows 定位以檢視網路").into(), pal().dim))
        } else {
            match state {
                Link::Wifi(_) => None,
                Link::NoInternet(_) => Some((t!("Подключено, но интернета нет", "Connected, no internet", ja: "接続済み、インターネットなし", pt: "Conectado, sem internet", zh: "已连接，无 Internet", es: "Conectado, sin internet", de: "Verbunden, kein Internet", fr: "Connecté, sans accès à Internet", tr: "Bağlı, internet yok", tw: "已連線，沒有網際網路").to_string(), WARN)),
                Link::Cable => Some((t!("Интернет по кабелю", "Online over a cable", ja: "有線でオンライン", pt: "Online por cabo", zh: "有线联网", es: "En línea por cable", de: "Online über Kabel", fr: "Connecté par câble", tr: "Kablolu bağlantı çevrimiçi", tw: "有線網路連線").into(), pal().dim)),
                Link::Offline if on => Some((t!("Не подключено", "Not connected", ja: "未接続", pt: "Não conectado", zh: "未连接", es: "No conectado", de: "Nicht verbunden", fr: "Non connecté", tr: "Bağlı değil", tw: "未連線").into(), pal().dim)),
                Link::Offline => Some((t!("Выключен", "Turned off", ja: "オフ", pt: "Desligado", zh: "已关闭", es: "Apagado", de: "Ausgeschaltet", fr: "Désactivé", tr: "Kapatıldı", tw: "已關閉").into(), pal().dim)),
            }
        };
        SelectObject(dc, f_title);
        match &sub {
            Some((s, c)) => {
                text(dc, "Wi‑Fi", r(18, 13, w - 100, 33), pal().text, DT_LEFT);
                SelectObject(dc, f_small);
                text(dc, s, r(18, 33, w - 100, 51), *c, DT_LEFT);
            }
            None => text(dc, "Wi‑Fi", r(18, 18, w - 100, 42), pal().text, DT_LEFT),
        }
        // refresh: the arrow turns while Windows looks for networks
        if on {
            let b = r(w - 96, 14, w - 64, 46);
            g(Act::WifiScan, b, card, mix(card, pal().text, 0.1), sc(32));
            let since = now_ms().saturating_sub(SCAN_SPIN.get());
            if since < SCAN_MS {
                spinner(dc, b, pal().accent, (since % 900) as f32 * 0.4);
                BUSY.set(true);
            } else {
                SelectObject(dc, f_glyph);
                text(dc, "\u{E72C}", b, pal().text, DT_CENTER);
            }
        }
        // switch: the track fades to the accent, a white knob glides across
        let sw = r(w - 58, 18, w - 16, 42);
        let ts = ease(hv(1_500_000, on));
        let swh = sw.bottom - sw.top;
        fill(dc, sw, mix(mix(card, pal().text, 0.18), pal().accent, ts), swh);
        let kr = swh / 2 - sc(2);
        let kx = sw.left + swh / 2 + ((sw.right - sw.left - swh) as f32 * ts) as i32;
        let ky = (sw.top + sw.bottom) / 2;
        fill(dc, RECT { left: kx - kr, top: ky - kr, right: kx + kr, bottom: ky + kr }, rgb(255, 255, 255), 2 * kr);
        let rs = rects(k);
        let pass = PASS.with_borrow(|p| p.clone());
        if let Some((i, p)) = pass {
            let name = NETS.with_borrow(|n| n.get(i).map(|n| n.ssid.clone()).unwrap_or_default());
            SelectObject(dc, f_txt);
            text(dc, &tf!("Пароль для «{name}»", "Password for “{name}”", ja: "「{name}」のパスワード", pt: "Senha de “{name}”", zh: "“{name}”的密码", es: "Contraseña para «{name}»", de: "Kennwort für „{name}“", fr: "Mot de passe de « {name} »", tr: "\"{name}\" parolası", tw: "「{name}」的密碼"), r(18, 62, w - 18, 84), pal().text, DT_LEFT);
            fill(dc, r(16, 90, w - 16, 128), pal().accent, sc(10));
            fill(dc, r(18, 92, w - 18, 126), card, sc(8));
            let dots = "•".repeat(p.chars().count());
            text(dc, &dots, r(30, 90, w - 30, 128), pal().text, DT_LEFT);
            // a blinking caret after the dots
            if (now_ms() / 530).is_multiple_of(2) {
                let mut tr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                let wd = wide(&dots);
                DrawTextW(dc, wd.as_ptr(), -1, &mut tr, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
                let cx = sc(30) + tr.right - tr.left + sc(2);
                fill(dc, RECT { left: cx, top: sc(100), right: cx + sc(2), bottom: sc(118) }, pal().accent, 0);
            }
            BUSY.set(true);
            SelectObject(dc, f_small);
            text(dc, t!("Enter — подключиться · Esc — отмена", "Enter — connect · Esc — cancel", ja: "Enter — 接続 · Esc — キャンセル", pt: "Enter — conectar · Esc — cancelar", zh: "Enter — 连接 · Esc — 取消", es: "Enter — conectar · Esc — cancelar", de: "Enter — verbinden · Esc — abbrechen", fr: "Entrée — connecter · Échap — annuler", tr: "Enter - bağlan · Esc - iptal", tw: "Enter — 連線 · Esc — 取消"), r(18, 136, w - 18, 156), pal().dim, DT_LEFT);
        } else {
            let (rows, label, _) = wifi_rows();
            let conn = CONN.with_borrow(|c| c.as_ref().map(|c| (c.q, c.phy, c.rx, c.tx)));
            let joining = CONNECTING.with_borrow(|c| c.as_ref().map(|c| c.0.clone()));
            let age = now_ms().saturating_sub(T0.get()) as f32;
            let now = now_ms();
            NETS.with_borrow(|nets| {
                if nets.is_empty() {
                    SelectObject(dc, f_txt);
                    let label = if !NET_READY.get() {
                        t!("Поиск сетей…", "Looking for networks…", ja: "ネットワークを検索中…", pt: "Procurando redes…", zh: "正在查找网络…")
                    } else if on {
                        t!("Рядом нет сетей", "No networks nearby", ja: "近くにネットワークがありません", pt: "Nenhuma rede por perto", zh: "附近没有网络", es: "No hay redes cerca", de: "Keine Netzwerke in der Nähe", fr: "Aucun réseau à proximité", tr: "Yakında ağ yok", tw: "附近沒有網路")
                    } else {
                        t!("Включите Wi‑Fi, чтобы увидеть сети", "Turn Wi‑Fi on to see networks", ja: "ネットワークを表示するには Wi‑Fi をオンにしてください", pt: "Ative o Wi‑Fi para ver as redes", zh: "开启 Wi‑Fi 以查看网络", es: "Activa el Wi‑Fi para ver las redes", de: "Wi‑Fi einschalten, um Netzwerke zu sehen", fr: "Activez le Wi‑Fi pour voir les réseaux", tr: "Ağları görmek için Wi-Fi'yi aç", tw: "開啟 Wi‑Fi 以檢視網路")
                    };
                    text(dc, label, r(18, 70, w - 18, 110), pal().dim, DT_LEFT);
                }
                if let Some(ly) = label {
                    SelectObject(dc, f_small);
                    text(dc, t!("Другие сети", "Other networks", ja: "その他のネットワーク", pt: "Outras redes", zh: "其他网络", es: "Otras redes", de: "Weitere Netzwerke", fr: "Autres réseaux", tr: "Diğer ağlar", tw: "其他網路"), r(20, ly + 2, w - 16, ly + 22), pal().dim, DT_LEFT);
                }
                // the connected network on its own card, the others together on one, split by hairlines
                let others: Vec<usize> = (0..nets.len()).filter(|&i| !nets[i].connected).collect();
                if let (Some(&a), Some(&b)) = (others.first(), others.last()) {
                    surface(dc, r(12, rows[a].0, w - 12, rows[b].1), card, sc(14));
                }
                for (i, n) in nets.iter().enumerate() {
                    let rc = rs[i].0;
                    // rows fade in one after another when the panel opens
                    let t = ease(((age - 40.0 * i as f32) / 220.0).clamp(0.0, 1.0));
                    if t < 1.0 {
                        BUSY.set(true);
                    }
                    let ink = |c: u32| mix(card, c, t);
                    let busy = joining.as_deref() == Some(n.ssid.as_str());
                    if n.connected {
                        surface(dc, rc, card, sc(14));
                    } else if others.last() != Some(&i) {
                        fill(dc, RECT { left: rc.left + sc(48), top: rc.bottom - 1, right: rc.right - sc(14), bottom: rc.bottom }, mix(card, pal().text, 0.08), 0);
                    }
                    let open = hot(Act::Net(i)) || (n.connected && hot(Act::NetOff));
                    g(Act::Net(i), RECT { left: rc.left + sc(4), top: rc.top + sc(4), right: rc.right - sc(4), bottom: rc.bottom - sc(4) }, card, mix(card, pal().text, 0.045), sc(10));
                    // signal arcs; while joining they sweep up one after another
                    let lit = if busy { BUSY.set(true); (now / 230 % 4) as i32 } else { arcs_lit(n.q) };
                    let online = !matches!(state, Link::NoInternet(_));
                    let cy = (rc.top + rc.bottom) / 2;
                    let arc = if n.connected || busy { pal().accent } else { pal().text };
                    wifi_glyph(dc, rc.left + sc(26), cy - sc(1), sc(16), lit, ink(arc), ink(mix(pal().dim, card, 0.55)), if n.connected && !online { 2 } else { 0 });
                    let saved = n.profile.is_some();
                    let (sub, sub_c) = if busy {
                        (format!("{}{}", t!("Подключение", "Connecting", ja: "接続中", pt: "Conectando", zh: "正在连接", es: "Conectando", de: "Verbindung wird hergestellt", fr: "Connexion en cours", tr: "Bağlanıyor", tw: "正在連線"), &"...."[..(now / 400 % 4) as usize]), pal().accent)
                    } else if n.connected {
                        let q = conn.map(|c| c.0).unwrap_or(n.q);
                        match conn {
                            _ if !online => (t!("Подключено, без интернета", "Connected, no internet", ja: "接続済み、インターネットなし", pt: "Conectado, sem internet", zh: "已连接，无 Internet", es: "Conectado, sin internet", de: "Verbunden, kein Internet", fr: "Connecté, sans accès à Internet", tr: "Bağlı, internet yok", tw: "已連線，沒有網際網路").into(), WARN),
                            // under the pointer the line shows the link details instead
                            Some((_, _, rx, tx)) if open => (format!("↓{rx} ↑{tx} {} · {}", t!("Мбит/с", "Mbps", ja: "Mbps", pt: "Mbps", zh: "Mbps", de: "Mbit/s", fr: "Mbit/s"), auth_name(n.auth)), pal().dim),
                            Some((_, phy, ..)) => (format!("{} · {phy} · {q}%", t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接", es: "Conectado", de: "Verbunden", fr: "Connecté", tr: "Bağlı", tw: "已連線")), pal().dim),
                            None => (format!("{} · {q}%", t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接", es: "Conectado", de: "Verbunden", fr: "Connecté", tr: "Bağlı", tw: "已連線")), pal().dim),
                        }
                    } else if !n.secure {
                        (t!("Открытая сеть", "Open network", ja: "オープン ネットワーク", pt: "Rede aberta", zh: "开放网络", es: "Red abierta", de: "Offenes Netzwerk", fr: "Réseau ouvert", tr: "Açık ağ", tw: "開放式網路").into(), WARN)
                    } else if saved {
                        (t!("Сохранена", "Saved", ja: "保存済み", pt: "Salva", zh: "已保存", es: "Guardada", de: "Gespeichert", fr: "Enregistré", tr: "Kaydedildi", tw: "已儲存").into(), pal().dim)
                    } else {
                        (String::new(), pal().dim)
                    };
                    let right = rc.right - sc(118);
                    SelectObject(dc, if n.connected { f_semi } else { f_txt });
                    if sub.is_empty() {
                        text(dc, &n.ssid, RECT { left: rc.left + sc(48), right, ..rc }, ink(pal().text), DT_LEFT);
                    } else {
                        text(dc, &n.ssid, RECT { left: rc.left + sc(48), top: cy - sc(19), right, bottom: cy + sc(1) }, ink(pal().text), DT_LEFT);
                        SelectObject(dc, f_small);
                        text(dc, &sub, RECT { left: rc.left + sc(48), top: cy, right, bottom: cy + sc(18) }, ink(sub_c), DT_LEFT);
                    }
                    if busy {
                        // an indeterminate bar sliding along the row's bottom edge
                        let (l, rr) = (rc.left + sc(48), rc.right - sc(16));
                        let span = rr - l;
                        let p = (now % 1300) as f32 / 1300.0;
                        let a = l + ((span as f32) * (ease(p) * 1.3 - 0.3)) as i32;
                        let b = a + span * 3 / 10;
                        fill(dc, RECT { left: l, top: rc.bottom - sc(5), right: rr, bottom: rc.bottom - sc(3) }, mix(card, pal().accent, 0.18), sc(2));
                        fill(dc, RECT { left: a.max(l), top: rc.bottom - sc(5), right: b.min(rr), bottom: rc.bottom - sc(3) }, pal().accent, sc(2));
                    }
                    if n.connected {
                        if open {
                            if let Some(&(ob, _)) = rs.iter().find(|(_, a)| *a == Act::NetOff) {
                                g(Act::NetOff, ob, card, mix(card, BAD, 0.14), ob.bottom - ob.top);
                                SelectObject(dc, f_semi);
                                text(dc, t!("Отключиться", "Disconnect", ja: "切断", pt: "Desconectar", zh: "断开连接", es: "Desconectar", de: "Trennen", fr: "Déconnecter", tr: "Bağlantıyı kes", tw: "中斷連線"), ob, if hot(Act::NetOff) { BAD } else { pal().dim }, DT_CENTER);
                            }
                        } else {
                            SelectObject(dc, f_glyph);
                            text(dc, "\u{E73E}", RECT { left: rc.right - sc(44), right: rc.right - sc(14), ..rc }, ink(pal().accent), DT_CENTER); // check mark
                        }
                    } else if open && !busy {
                        SelectObject(dc, f_semi);
                        let action = if saved || !n.secure { t!("Подключить", "Connect", ja: "接続", pt: "Conectar", zh: "连接", es: "Conectar", de: "Verbinden", fr: "Connecter", tr: "Bağlan", tw: "連線") } else { t!("Ввести пароль", "Enter password", ja: "パスワードを入力", pt: "Digite a senha", zh: "输入密码", es: "Escribe la contraseña", de: "Kennwort eingeben", fr: "Saisissez le mot de passe", tr: "Parolayı gir", tw: "輸入密碼") };
                        text(dc, action, RECT { left: rc.right - sc(130), right: rc.right - sc(16), ..rc }, pal().accent, DT_RIGHT);
                    } else if n.secure && !busy {
                        SelectObject(dc, f_gs);
                        text(dc, "\u{E72E}", RECT { left: rc.right - sc(42), right: rc.right - sc(14), ..rc }, ink(mix(pal().dim, card, 0.35)), DT_CENTER); // lock
                    }
                }
            });
        }
        if let Some(&(lr, la)) = rs.iter().find(|(_, a)| matches!(a, Act::Settings(_))) {
            g(la, lr, pal().bg, mix(pal().bg, pal().text, 0.05), sc(10));
            SelectObject(dc, f_txt);
            text(dc, t!("Параметры сети", "Network settings", ja: "ネットワーク設定", pt: "Configurações de rede", zh: "网络设置", es: "Configuración de red", de: "Netzwerkeinstellungen", fr: "Paramètres réseau", tr: "Ağ ayarları", tw: "網路設定"), RECT { left: lr.left + sc(8), ..lr }, pal().accent, DT_LEFT);
            SelectObject(dc, f_gs);
            text(dc, "\u{E76C}", RECT { left: lr.right - sc(34), ..lr }, pal().dim, DT_CENTER); // chevron right
        }
        if let Some(&(vr, va)) = rs.iter().find(|(_, a)| matches!(a, Act::Settings("ms-settings:network-vpn"))) {
            g(va, vr, pal().bg, mix(pal().bg, pal().text, 0.05), sc(10));
            SelectObject(dc, f_txt);
            text(dc, "VPN", vr, pal().accent, DT_CENTER);
        }
        // the right-click menu unfolds downward from where it was opened
        if let Some((ssid, mx, my, t0)) = CTX.with_borrow(|c| c.clone()) {
            let items = ctx_items(&ssid);
            let t = ease((now_ms().saturating_sub(t0) as f32 / 150.0).min(1.0));
            if t < 1.0 {
                BUSY.set(true);
            }
            let full = sc(12 + CTX_ROW * items.len() as i32);
            let mr = RECT { left: mx, top: my, right: mx + sc(CTX_W), bottom: my + (full as f32 * (0.4 + 0.6 * t)) as i32 };
            fill(dc, RECT { left: mr.left - 1, top: mr.top + sc(2), right: mr.right + 1, bottom: mr.bottom + sc(4) }, mix(pal().bg, 0, if style().light() { 0.12 } else { 0.5 }), sc(14));
            surface(dc, mr, card, sc(12));
            for ((ir, a), (label, what)) in ctx_rects().iter().zip(&items) {
                if ir.bottom > mr.bottom - sc(4) {
                    break; // still unfolding
                }
                g(*a, *ir, card, if *what == 2 { mix(card, BAD, 0.12) } else { mix(card, pal().text, 0.06) }, sc(8));
                SelectObject(dc, f_txt);
                text(dc, label, RECT { left: ir.left + sc(12), ..*ir }, if *what == 2 { BAD } else { pal().text }, DT_LEFT);
            }
        }
}

pub(super) unsafe fn paint_menu(dc: HDC, k: Kind, w: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_title: HFONT, f_gs: HFONT) {
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
        // header: the app's icon on an accent-tinted tile, its name, and what is open
        MHEAD.with_borrow(|hd| {
            if let Some((ic, glyph, title, sub)) = hd {
                let tile = r(14, 12, 48, 46);
                fill(dc, tile, mix(pal().bg, pal().accent, 0.16), sc(10));
                if !ic.is_null() {
                    DrawIconEx(dc, tile.left + sc(5), tile.top + sc(5), *ic, sc(24), sc(24), 0, null_mut(), DI_NORMAL);
                } else {
                    SelectObject(dc, f_glyph); // no app icon (Style, Language): the menu's own symbol
                    text(dc, glyph, tile, pal().accent, DT_CENTER);
                }
                SelectObject(dc, f_title);
                text(dc, title, r(60, 10, w - 14, 32), pal().text, DT_LEFT);
                SelectObject(dc, f_small);
                text(dc, sub, r(60, 30, w - 14, 48), pal().dim, DT_LEFT);
                fill(dc, r(12, MHEAD_H + 4, w - 12, MHEAD_H + 5), pal().line, 0);
            }
        });
        let rs = rects(k);
        MITEMS.with_borrow(|items| {
            for (rc, a) in rs.iter() {
                let Act::Menu(i) = *a else { continue };
                let it = &items[i as usize];
                if it.sep {
                    fill(dc, RECT { left: rc.left + sc(6), top: rc.top - sc(5), right: rc.right - sc(6), bottom: rc.top - sc(5) + 1 }, pal().line, 0);
                }
                let col = if it.danger { BAD } else { pal().text };
                // the row stays lit while the pointer is on its ×
                let lit = hot(*a) || hot(Act::MenuClose(i));
                glow(dc, rc.top * 4096 + rc.left + 1_000_000, lit, *rc, pal().bg, if it.danger { mix(pal().bg, BAD, 0.22) } else { pal().hover }, sc(8));
                // plain text rows: a window's own icon is the only picture; the current choice gets an accent dot
                let mut lx = rc.left + sc(14);
                if !it.icon.is_null() {
                    DrawIconEx(dc, lx, (rc.top + rc.bottom) / 2 - sc(8), it.icon, sc(16), sc(16), 0, null_mut(), DI_NORMAL);
                    lx += sc(26);
                }
                let mut rx = rc.right - sc(14);
                if let Some(&(xr, xa)) = rs.iter().find(|(_, b)| *b == Act::MenuClose(i)) {
                    if lit {
                        g(xa, xr, pal().hover, mix(pal().hover, BAD, 0.3), sc(6));
                        SelectObject(dc, f_gs);
                        text(dc, "\u{E711}", xr, if hot(xa) { BAD } else { pal().dim }, DT_CENTER);
                    }
                    rx = xr.left - sc(6);
                }
                if it.on {
                    let (cy, d) = ((rc.top + rc.bottom) / 2, sc(4));
                    fill(dc, RECT { left: rx - 2 * d, top: cy - d, right: rx, bottom: cy + d }, pal().accent, 2 * d);
                    rx -= sc(18);
                }
                SelectObject(dc, f_small);
                if !it.hint.is_empty() {
                    text(dc, &it.hint, RECT { left: lx, right: rx, ..*rc }, mix(pal().dim, pal().bg, 0.25), DT_RIGHT);
                }
                SelectObject(dc, f_txt);
                text(dc, &it.label, RECT { left: lx, right: rx - match it.hint.chars().count() { 0 => 0, 1..=2 => sc(20), _ => sc(96) }, ..*rc }, if it.on { pal().accent } else { col }, DT_LEFT);
            }
        });
}

pub(in crate::fly) unsafe fn cached_icon(wpath: &[u16], px: i32) -> HICON {
    ICONS.with_borrow_mut(|m| {
        if let Some(&ic) = m.get(wpath) {
            if ic.is_null() && ICON_RETRY.with_borrow_mut(|r| r.insert(wpath.to_vec())) {
                enqueue_icon(wpath.to_vec(), px);
            }
            ic
        } else {
            m.insert(wpath.to_vec(), null_mut());
            enqueue_icon(wpath.to_vec(), px);
            null_mut()
        }
    })
}

fn lerp_rect(a: RECT, b: RECT, t: f32) -> RECT {
    let lerp = |u: i32, v: i32| u + ((v - u) as f32 * t).round() as i32;
    RECT { left: lerp(a.left, b.left), top: lerp(a.top, b.top), right: lerp(a.right, b.right), bottom: lerp(a.bottom, b.bottom) }
}

fn tile_inset(rc: RECT) -> RECT {
    RECT { left: rc.left + sc(4), top: rc.top + sc(3), right: rc.right - sc(4), bottom: rc.bottom - sc(3) }
}

/// The hover of something on a group's card: a lift of the card's own colour (from Start's background it showed as a
/// dark hole in the card).
fn hover_on(under: u32) -> u32 {
    if style().light() { mix(under, pal().dim, 0.1) } else { mix(under, pal().text, 0.08) }
}

fn subtle_hover() -> u32 {
    if style().light() { mix(pal().bg, pal().dim, 0.09) } else { mix(pal().bg, pal().text, 0.06) }
}

/// A tile of the sections style at its size: Small is the icon alone, Medium the usual tile, Wide the icon with the
/// name beside it, Large a double-size icon over the name. `ipx` is the icon size picked in the bar's settings and
/// `labels` whether names show. Icons bigger than the loaded size come from a second load at twice it (a key with a
/// marker after the path's NUL, which the loader does not read), so they stay sharp.
#[allow(clippy::too_many_arguments)]
unsafe fn draw_sized_tile(dc: HDC, rc: RECT, path: &str, size: TileSize, apps: &[AppEntry], _card: u32, f_small: HFONT, f_txt: HFONT, px: i32, ipx: i32, labels: bool) {
    let wpath = wide(path);
    let icon = |want: i32| -> HICON {
        if want > px {
            let mut key = wpath.clone();
            key.extend([1u16, 'L' as u16]);
            let ic = cached_icon(&key, px * 2);
            if !ic.is_null() {
                return ic;
            }
        }
        cached_icon(&wpath, px)
    };
    let draw = |ic: HICON, x: i32, y: i32, s: i32| draw_icon(dc, ic, x, y, s);
    let (cx, cy) = ((rc.left + rc.right) / 2, (rc.top + rc.bottom) / 2);
    let name = || app_name_for_path(apps, path);
    match size {
        TileSize::Small => {
            let s = (ipx * 3 / 4).min(rc.right - rc.left - sc(8)).max(sc(12));
            draw(icon(s), cx - s / 2, cy - s / 2, s);
        }
        TileSize::Medium => {
            if labels {
                draw(icon(ipx), cx - ipx / 2, rc.top + sc(12) + (px - ipx) / 2, ipx);
                lap("t-icon");
                let name = name();
                lap("t-name");
                SelectObject(dc, f_small);
                label(dc, f_small, &name, RECT { left: rc.left + sc(6), top: rc.top + sc(16) + px, right: rc.right - sc(6), bottom: rc.bottom - sc(6) }, pal().text, true);
                lap("t-text");
                SelectObject(dc, f_txt);
            } else {
                draw(icon(ipx), cx - ipx / 2, cy - ipx / 2, ipx);
            }
        }
        TileSize::Wide => {
            if labels {
                let ix = rc.left + sc(16);
                draw(icon(ipx), ix, cy - ipx / 2, ipx);
                SelectObject(dc, f_txt);
                text(dc, &name(), RECT { left: ix + ipx + sc(12), top: rc.top, right: rc.right - sc(10), bottom: rc.bottom }, pal().text, DT_LEFT);
            } else {
                draw(icon(ipx), cx - ipx / 2, cy - ipx / 2, ipx);
            }
        }
        TileSize::Large => {
            let big = ipx * 2;
            if labels {
                draw(icon(big), cx - big / 2, cy - big / 2 - sc(10), big);
                SelectObject(dc, f_small);
                text(dc, &name(), RECT { left: rc.left + sc(10), top: rc.bottom - sc(30), right: rc.right - sc(10), bottom: rc.bottom - sc(8) }, pal().text, DT_LEFT);
                SelectObject(dc, f_txt);
            } else {
                draw(icon(big), cx - big / 2, cy - big / 2, big);
            }
        }
    }
}

/// A COLORREF (0x00BBGGRR) as the RGB part of a GDI+ ARGB colour.
fn rgb_of(c: u32) -> u32 {
    (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255)
}

unsafe fn draw_pin_tile(dc: HDC, rc: RECT, item: &crate::start_pins::StartItem, apps: &[AppEntry], card: u32, f_small: HFONT, f_txt: HFONT, px: i32) {
    match item {
        crate::start_pins::StartItem::App(path) => {
            let wpath = wide(path);
            let ic = cached_icon(&wpath, px);
            if !ic.is_null() {
                draw_icon(dc, ic, (rc.left + rc.right - px) / 2, rc.top + sc(12), px);
            }
            SelectObject(dc, f_small);
            text(dc, &app_name_for_path(apps, path), RECT { left: rc.left + sc(6), top: rc.top + sc(16) + px, right: rc.right - sc(6), bottom: rc.bottom - sc(6) }, pal().text, DT_CENTER);
            SelectObject(dc, f_txt);
        }
        crate::start_pins::StartItem::Group { name, apps: members } => {
            let box_sz = (px + sc(8)).clamp(sc(36), sc(46));
            let bx = (rc.left + rc.right - box_sz) / 2;
            let by = rc.top + sc(8);
            let box_rc = RECT { left: bx, top: by, right: bx + box_sz, bottom: by + box_sz };
            surface(dc, box_rc, mix(card, pal().text, 0.04), sc(10));
            let pad = sc(4);
            let gap = sc(2).max(1);
            let mini = ((box_sz - pad * 2 - gap) / 2).max(sc(10));
            for (m, mpath) in members.iter().take(4).enumerate() {
                let wpath = wide(mpath);
                let ic = cached_icon(&wpath, px);
                if !ic.is_null() {
                    let (mc, mr) = ((m % 2) as i32, (m / 2) as i32);
                    let mx = box_rc.left + pad + mc * (mini + gap);
                    let my = box_rc.top + pad + mr * (mini + gap);
                    draw_icon(dc, ic, mx, my, mini);
                }
            }
            SelectObject(dc, f_small);
            text(dc, name, RECT { left: rc.left + sc(6), top: box_rc.bottom + sc(4), right: rc.right - sc(6), bottom: rc.bottom - sc(6) }, pal().text, DT_CENTER);
            SelectObject(dc, f_txt);
        }
    }
}

/// Whether a typed word is a filter (ext:pdf, size:>1mb, -word, "a phrase"): it shows in the accent colour.
fn filter_word(w: &str) -> bool {
    const KEYS: [&str; 18] = ["ext", "kind", "type", "file", "files", "folder", "folders", "dir", "in", "under", "size", "dm", "date", "modified", "datemodified", "sort", "content", "text"];
    let w = w.trim_start_matches(['-', '!']);
    w.starts_with('"') || w.split_once(':').is_some_and(|(k, _)| KEYS.contains(&k.to_ascii_lowercase().as_str()))
}

/// The search field's text: each word where it falls, filters in the accent; all of it in the accent while selected.
unsafe fn draw_typed(dc: HDC, q: &str, rc: RECT, all: bool) {
    if all || !q.split_whitespace().any(filter_word) {
        text(dc, q, rc, if all { pal().accent } else { pal().text }, DT_LEFT);
        return;
    }
    let width = |s: &str| -> i32 {
        let u: Vec<u16> = s.encode_utf16().collect();
        let mut sz = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, u.as_ptr(), u.len() as i32, &mut sz);
        sz.cx
    };
    let mut at = 0;
    for w in q.split(' ') {
        if !w.is_empty() {
            let x = rc.left + width(&q[..at]);
            if x < rc.right {
                let neg = w.starts_with(['-', '!']) && w.len() > 1;
                let c = if filter_word(w) || neg { pal().accent } else { pal().text };
                text(dc, w, RECT { left: x, ..rc }, c, DT_LEFT);
            }
        }
        at += w.len() + 1;
    }
}

/// A soft accent behind the typed words in a row's name (`ranges`: char ranges from `query::highlights`), where `label`
/// will draw the name left-aligned and centred in `rc` with font `f`.
unsafe fn tint_matches(dc: HDC, f: HFONT, name: &str, rc: RECT, ranges: &[(usize, usize)], base: u32) {
    if ranges.is_empty() {
        return;
    }
    SelectObject(dc, f);
    let units: Vec<u16> = name.encode_utf16().collect();
    let chars: Vec<char> = name.chars().collect();
    let width = |n_chars: usize| -> (i32, i32) {
        let n: usize = chars[..n_chars.min(chars.len())].iter().map(|c| c.len_utf16()).sum();
        let mut sz = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, units.as_ptr(), n as i32, &mut sz);
        (sz.cx, sz.cy)
    };
    let (_, th) = width(chars.len());
    let top = rc.top + (rc.bottom - rc.top - th) / 2;
    for &(a, b) in ranges {
        let (x0, x1) = (rc.left + width(a).0, (rc.left + width(b).0).min(rc.right));
        if x1 > x0 {
            fill(dc, RECT { left: x0 - sc(1), top, right: x1 + sc(1), bottom: top + th }, mix(base, pal().accent, 0.28), sc(4));
        }
    }
}

/// Start's hover highlight: there the moment the pointer is on it, gone in a short fade (anim.rs `hover_t`; at once with
/// animations off) that only its own place draws again. A click still flashes it in the accent colour.
unsafe fn sglow(dc: HDC, key: i32, on: bool, r: RECT, from: u32, to: u32, rad: i32) {
    let t = hover_t(key, on, animations_on());
    let p = press_t(key);
    if !on && t > 0.0 {
        damage(r); // still fading: the next frame draws it again, here only
    }
    if t > 0.01 || p > 0.0 {
        fill(dc, r, mix(mix(from, to, t), pal().accent, 0.5 * p), rad);
    }
}

/// Start's layout for this frame, made once (rects() and the background take it too). A frame drawn in part keeps the
/// last frame's: nothing moved.
pub(super) fn start_frame_layout(w: i32) -> std::rc::Rc<StartLayout> {
    if let Some(l) = FRAME_LAYOUT.with_borrow(|l| l.clone()) {
        return l;
    }
    let kept = FRAME_CLIP.get().and_then(|_| LAST_LAYOUT.with_borrow(|l| l.as_ref().filter(|(lw, _)| *lw == w).map(|(_, l)| l.clone())));
    let l = kept.unwrap_or_else(|| std::rc::Rc::new(start_layout(w)));
    FRAME_LAYOUT.set(Some(l.clone()));
    l
}

/// The radius of a group's card (its corners `CARD_R` px across, logical).
const CARD_R: i32 = 12;

/// Where Start's group cards cover the background this frame (client px), their round corners left out: there the
/// background is not filled first, as a card fills every pixel of it again.
pub(super) fn start_covered(w: i32) -> Vec<RECT> {
    if sec_opts_now().pad == 0 {
        return Vec::new();
    }
    let layout = start_frame_layout(w);
    let (sy, now) = (SCROLL_Y.get(), unsafe { now_ms() });
    let (top, bottom) = (sc(list_y()), sc(start_vp_bottom()));
    let corner = (sc(CARD_R) + 1) / 2;
    let mut v = Vec::new();
    let mut order = 0;
    for n in &layout.nodes {
        if let StartNode::GroupHeader { end, card, .. } = *n {
            order += 1; // as group_order in paint_start: the k-th card rises k-th
            if end <= card.1 {
                continue;
            }
            let c = start_node_rect(card.0, card.1, card.2, end, sy);
            let rise = sec_rise(order, now);
            let c = RECT { top: c.top + rise, bottom: c.bottom + rise, ..c };
            for p in [RECT { left: c.left + corner, right: c.right - corner, ..c }, RECT { top: c.top + corner, bottom: c.bottom - corner, ..c }] {
                let p = RECT { top: p.top.max(top), bottom: p.bottom.min(bottom), ..p };
                if p.right > p.left && p.bottom > p.top {
                    v.push(p);
                }
            }
        }
    }
    v
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint_start(dc: HDC, k: Kind, w: i32, h: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_semi: HFONT, f_title: HFONT, f_label: HFONT) {
    let rf = role_fonts();
    let (f_heads, f_apps, f_text) = (rf[crate::fonts::HEADINGS], rf[crate::fonts::APPS], rf[crate::fonts::TEXT]);
    let frame_layout = start_frame_layout(w);
    lap("layout");
    let card = card();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let rs = rects(k);
    surface(dc, r(20, 20, w - 20, 56), card, sc(36));
    SelectObject(dc, f_glyph);
    text(dc, "\u{E721}", r(28, 20, 56, 56), pal().dim, DT_CENTER);
    SelectObject(dc, f_text.unwrap_or(f_txt)); // the search field in Start's text font
    let q = QUERY.with_borrow(|q| q.clone());
    let renaming = TILE_RENAME.with_borrow(|r| r.clone());
    if let Some((path, buf)) = &renaming {
        // renaming a pinned app: the field holds the new name, the old one is the placeholder
        let field = r(20, 20, w - 20, 56);
        fill(dc, field, pal().accent, sc(36));
        fill(dc, inset(field, sc(1).max(1)), card, sc(36));
        // an app's name, or a group's (its heading's menu: Rename group)
        let old = match group_rename_of(path) {
            Some((_, name)) => name,
            None => APPS.lock().map(|a| app_name_for_path(&a, path)).unwrap_or_default(),
        };
        if buf.is_empty() {
            text(dc, &tf!("Новое имя для «{}» · Enter, Esc", "New name for “{}” · Enter, Esc", old), r(64, 20, w - 64, 56), pal().dim, DT_LEFT);
        } else {
            text(dc, buf, r(64, 20, w - 64, 56), pal().text, DT_LEFT);
        }
        let mut tr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if !buf.is_empty() {
            DrawTextW(dc, wide(buf).as_ptr(), -1, &mut tr, DT_SINGLELINE | DT_NOPREFIX | DT_CALCRECT);
        }
        let cx = (sc(64) + tr.right).min(sc(w - 64)) + sc(1);
        fill(dc, RECT { left: cx, top: sc(28), right: cx + sc(2).max(1), bottom: sc(48) }, pal().accent, 0);
    } else if q.is_empty() {
        text(dc, t!("Введите для поиска", "Type to search apps", ja: "アプリを検索", pt: "Digite para pesquisar apps", zh: "输入以搜索应用", es: "Escribe para buscar aplicaciones", de: "Zum Suchen nach Apps tippen", fr: "Saisissez du texte pour rechercher des applications", tr: "Uygulama aramak için yaz", tw: "輸入以搜尋應用程式"), r(64, 20, w - 64, 56), pal().dim, DT_LEFT);
    } else {
        draw_typed(dc, &q, r(64, 20, w - 64, 56), SELALL.get());
    }
    // a still caret: shows where the typing goes (#235)
    if renaming.is_none() {
        let mut tr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if !q.is_empty() {
            DrawTextW(dc, wide(&q).as_ptr(), -1, &mut tr, DT_SINGLELINE | DT_NOPREFIX | DT_CALCRECT);
        }
        let cx = (sc(64) + tr.right).min(sc(w - 64)) + sc(1);
        fill(dc, RECT { left: cx, top: sc(28), right: cx + sc(1).max(1), bottom: sc(48) }, pal().accent, 0);
    }
    if let Some(&(kr, ka)) = rs.iter().find(|(_, a)| *a == Act::Keyboard) {
        sglow(dc, HK_CHROME, hot(ka), kr, card, mix(card, pal().text, 0.1), sc(14));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E765}", kr, if hot(ka) { pal().text } else { pal().dim }, DT_CENTER); // keyboard
        SelectObject(dc, f_txt);
    }
    if let Some(&(sr, sa)) = rs.iter().find(|(_, a)| *a == Act::Store) {
        let tint = mix(card, pal().accent, 0.16);
        sglow(dc, HK_CHROME + 1, hot(sa), sr, tint, mix(tint, pal().accent, 0.12), sc(12));
        fill(dc, RECT { left: sr.left, top: sr.top + sc(12), right: sr.left + sc(3), bottom: sr.bottom - sc(12) }, pal().accent, sc(3));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E719}", RECT { left: sr.left + sc(14), right: sr.left + sc(46), ..sr }, pal().accent, DT_CENTER); // shopping bag
        SelectObject(dc, f_txt);
        text(dc, t!("Магазин модов", "Mod store", ja: "MOD ストア", pt: "Loja de mods", zh: "模组商店", es: "Tienda de mods", de: "Mod-Store", fr: "Boutique de mods", tr: "Mod mağazası", tw: "模組商店"), RECT { left: sr.left + sc(56), top: sr.top + sc(6), right: sr.right - sc(40), bottom: sr.top + sc(28) }, pal().text, DT_LEFT);
        SelectObject(dc, f_small);
        text(dc, t!("Фишки от сообщества, проверенные модератором", "Features from the community, checked by a moderator", ja: "コミュニティ製の機能、モデレーター確認済み", pt: "Recursos da comunidade, verificados por um moderador", zh: "社区制作的功能，经审核员审核", es: "Funciones de la comunidad, revisadas por un moderador", de: "Funktionen aus der Community, von einem Moderator geprüft", fr: "Fonctionnalités proposées par la communauté et vérifiées par un modérateur", tr: "Topluluk özellikleri, moderatör kontrolünden geçmiş", tw: "社群製作的功能，經審核員審查"), RECT { left: sr.left + sc(56), top: sr.top + sc(27), right: sr.right - sc(40), bottom: sr.bottom - sc(6) }, pal().dim, DT_LEFT);
        SelectObject(dc, f_txt);
        text(dc, "›", RECT { left: sr.right - sc(36), right: sr.right - sc(12), ..sr }, pal().dim, DT_CENTER);
    }

    let px = start_icon_px();
    let active_drag = PIN_DRAG.get().filter(|d| d.active);
    let drag_on = active_drag.is_some();
    lap("chrome");
    let layout = frame_layout;
    let sy = SCROLL_Y.get();
    let vp_top = list_y();
    let vp_bot = start_vp_bottom();
    let hov = subtle_hover();
    let f = filtered();
    let pin_items = PIN_LAYOUT.lock().unwrap().items.clone();
    let slots = if sections_mode() { pin_slots() } else { Vec::new() };
    let sec_drag = SEC_DRAG.get().filter(|d| d.active);
    // the sections style's look: cards, headings, names and icon size
    let so = sec_opts_now();
    let labels = crate::opt(crate::Opt::StartNoLabels) == 0;
    let ipx = px; // loaded at the size chosen (Icons on tiles): drawn as it is
    let f_head = f_heads.unwrap_or(match crate::opt(crate::Opt::StartHeadSize) {
        1 => f_small,
        2 => f_semi,
        _ => f_label,
    });
    let head_c = if crate::opt(crate::Opt::StartHeadAccent) != 0 { pal().accent } else { mix(pal().dim, pal().text, 0.6) };
    // the groups' colours: each one's own, a palette's, one for all (Bar settings and the heading's menu)
    let (parts, tint) = (parts_of(crate::opt(crate::Opt::StartCardParts)), card_tint());
    let card_base = mix(card, pal().text, 0.03);
    // RGB lighting: moving, the edges are left out here and drawn over the frame; still (animations off), drawn now
    let (rgb, rgb_period) = lighting();
    let rgb_moves = rgb != 0 && animations_on();
    LIT.with_borrow_mut(Vec::clear);
    LIT_CLIP.set(RECT { left: 0, top: sc(vp_top), right: sc(w), bottom: sc(vp_bot) });
    let n_groups = layout.nodes.iter().filter(|n| matches!(n, StartNode::GroupHeader { .. })).count();
    // where each group's card ends now (a folding group clips its tiles there)
    let group_end: HashMap<usize, i32> = layout.nodes.iter().filter_map(|n| match *n {
        StartNode::GroupHeader { item, end, .. } => Some((item, end)),
        _ => None,
    }).collect();
    // each group's place in order (the loose pins are 0): Start's opening raises them one after another
    let group_order: HashMap<usize, usize> = layout.nodes.iter().filter_map(|n| if let StartNode::GroupHeader { item, .. } = *n { Some(item) } else { None }).enumerate().map(|(k, item)| (item, k + 1)).collect();
    // each group's card colour (with cards): its tiles light up from it
    let group_base: HashMap<usize, u32> = if so.pad > 0 {
        layout.nodes.iter().filter_map(|n| match n {
            StartNode::GroupHeader { item, label, .. } => {
                let order = group_order.get(item).copied().unwrap_or(1);
                Some((*item, group_color(label, order.saturating_sub(1)).map_or(card_base, |c| mix(card_base, c, tint))))
            }
            _ => None,
        }).collect()
    } else {
        HashMap::new()
    };
    let anim_now = now_ms();
    let shift = |rc: RECT, dx: i32, dy: i32| RECT { left: rc.left + dx, top: rc.top + dy, right: rc.right + dx, bottom: rc.bottom + dy };
    let drop_preview = active_drag.and_then(|d| pin_drop_preview(w, d));
    // where a held tile or group would land: before APPS is locked, as finding it lays Start out again, and with the
    // A-Z list under the pins or in a column that locks APPS too (on this thread: it waited for itself, for ever)
    let sec_mark = sec_drag.and_then(|d| sec_target(w, d, d.cur.0, d.cur.1)).map(|(_, mark)| mark);
    // a search's file rows and how each reads, before APPS is locked (`shown` locks it itself)
    let found = (!q.is_empty()).then(crate::fly::files::shown);
    let file_rows: Vec<crate::fly::files::FileHit> = found.as_ref().map(|s| crate::fly::files::file_rows(s).into_iter().cloned().collect()).unwrap_or_default();
    let typed = (!q.is_empty()).then(|| crate::fly::files::parse_typed(&q));
    let now_l = crate::fly::files::now_local();
    let files_pending = found.as_ref().is_some_and(|s| !s.asked) && crate::opt(crate::Opt::StartNoFiles) == 0;
    let apps = APPS.lock().unwrap();

    // Single scrollable viewport clipped cleanly between search/banner and power footer.
    let saved = SaveDC(dc);
    IntersectClipRect(dc, 0, sc(vp_top), sc(w), sc(vp_bot));

    if layout.pin_count == 0 && layout.app_count == 0 && layout.file_count == 0 {
        if q.is_empty() {
            text(dc, t!("Здесь пока пусто", "Nothing here yet", ja: "まだ何もありません", pt: "Nada aqui ainda", zh: "这里还什么都没有", es: "Todavía no hay nada aquí", de: "Hier ist noch nichts", fr: "Rien pour le moment", tr: "Şimdilik burada bir şey yok", tw: "這裡還沒有任何項目"), r(24, vp_top + START_HEADER_H, w - 24, vp_top + START_HEADER_H + 30), pal().text, DT_LEFT);
            text(dc, t!("Перетащите приложение или файл на кнопку «Пуск», чтобы добавить", "Drag an app or file onto the Start button to add it", ja: "スタート ボタンにアプリやファイルをドラッグして追加します", pt: "Arraste um app ou arquivo para o botão Iniciar para adicionar", zh: "把应用或文件拖到“开始”按钮即可添加", es: "Arrastra una aplicación o un archivo al botón Inicio para agregarlo", de: "Ziehen Sie eine App oder Datei auf die Start-Schaltfläche, um sie hinzuzufügen", fr: "Faites glisser une application ou un fichier sur le bouton Démarrer pour l’ajouter", tr: "Eklemek için bir uygulamayı veya dosyayı Başlat düğmesine sürükle", tw: "將應用程式或檔案拖曳到「開始」按鈕即可新增"), r(24, vp_top + START_HEADER_H + 30, w - 24, vp_top + START_HEADER_H + 58), pal().dim, DT_LEFT);
            text(dc, t!("Или найдите приложение и добавьте его из меню по правой кнопке", "Or search an app and right-click it → Add to Start", ja: "またはアプリを検索し、右クリックして「スタートに追加」を選びます", pt: "Ou pesquise um app e use o menu do botão direito → Adicionar ao Iniciar", zh: "或者搜索应用，右键点击 → 添加到开始菜单", es: "O busca una aplicación y haz clic derecho → Agregar a Inicio", de: "Oder suchen Sie eine App und klicken Sie mit der rechten Maustaste darauf → Zu Start hinzufügen", fr: "Ou recherchez une application et faites un clic droit dessus → Ajouter à Démarrer", tr: "Ya da uygulamayı ara ve sağ tıkla → Başlat'a ekle", tw: "或搜尋應用程式並按一下右鍵 → 新增至「開始」"), r(24, vp_top + START_HEADER_H + 58, w - 24, vp_top + START_HEADER_H + 86), pal().dim, DT_LEFT);
        } else {
            let msg = if files_pending {
                t!("Поиск файлов…", "Searching files…", ja: "ファイルを検索中…", pt: "Pesquisando arquivos…", zh: "正在搜索文件…", es: "Buscando archivos…", de: "Dateien werden gesucht …", fr: "Recherche de fichiers…")
            } else {
                t!("Ничего не найдено", "Nothing found", ja: "見つかりませんでした", pt: "Nada encontrado", zh: "未找到任何内容", es: "No se encontró nada", de: "Nichts gefunden", fr: "Aucun résultat")
            };
            text(dc, msg, r(24, vp_top, w - 24, vp_top + 40), pal().dim, DT_LEFT);
        }
    }

    let now = now_ms();
    lap("prep");
    let mut part: &'static str = "prep";
    for node in &layout.nodes {
        lap(part);
        part = match node {
            StartNode::GroupHeader { .. } => "cards",
            StartNode::SectionTile { .. } | StartNode::PinTile { .. } => "tiles",
            _ => "rows",
        };
        match node {
            StartNode::SectionHeader { text: heading, left, right, top, bottom } => {
                let rc = start_node_rect(*left, *top + 2, *right, *bottom - 6, pane_sy(layout.split, *left));
                if rc.bottom <= sc(vp_top) || rc.top >= sc(vp_bot) || !in_frame(rc) {
                    continue;
                }
                crate::fly::sprites::label(dc, f_heads.unwrap_or(f_semi), heading, rc, pal().text, false);
            }
            StartNode::GroupHeader { item, label, left, top, right, bottom, end, folded, card: card_at } => {
                let order = group_order.get(item).copied().unwrap_or(1);
                let rise = sec_rise(order, anim_now);
                let gc = group_color(label, order.saturating_sub(1));
                let base = gc.map_or(card_base, |c| mix(card_base, c, tint));
                // the group's card first, under its heading and tiles
                if so.pad > 0 && *end > card_at.1 {
                    let cr = shift(start_node_rect(card_at.0, card_at.1, card_at.2, *end, sy), 0, rise);
                    if cr.bottom > sc(vp_top) && cr.top < sc(vp_bot) && in_frame(cr) {
                        let edge_c = match gc {
                            Some(c) if parts.edge => mix(c, base, 0.3),
                            _ => edge(base),
                        };
                        let stripe = RECT { left: cr.left + sc(5), top: cr.top + sc(10), right: cr.left + sc(9), bottom: (cr.bottom - sc(10)).max(cr.top + sc(20)) };
                        let k = order.saturating_sub(1);
                        if rgb_moves {
                            panel(dc, cr, base, base, sc(CARD_R)); // its edge comes with the lights
                            LIT.with_borrow_mut(|l| l.push((cr, (gc.is_some() && parts.stripe).then_some(stripe), base, k, gc)));
                        } else {
                            panel(dc, cr, base, edge_c, sc(CARD_R));
                            if rgb != 0 {
                                let c = lit_color(rgb, rgb_period, 0, k, n_groups, gc, base);
                                ring(dc, cr, c, base, sc(2), sc(12));
                            }
                            if let (Some(c), true) = (gc, parts.stripe) {
                                let c = if rgb != 0 { lit_color(rgb, rgb_period, 0, k, n_groups, gc, base) } else { c };
                                fill(dc, stripe, c, sc(4));
                            }
                        }
                    }
                }
                let rc = shift(start_node_rect(*left + 12, *top + 4, *right - 32, *bottom, sy), 0, rise);
                if so.pad == 0 {
                    if let (Some(c), true) = (gc, parts.stripe) {
                        fill(dc, RECT { left: rc.left - sc(9), top: rc.top + sc(4), right: rc.left - sc(5), bottom: rc.bottom - sc(4) }, c, sc(4));
                    }
                }
                let head_c = match gc {
                    Some(c) if parts.heading => crate::color::readable(c, if so.pad > 0 && !so.head_above { base } else { pal().bg }),
                    _ => head_c,
                };
                if rc.bottom <= sc(vp_top) || rc.top >= sc(vp_bot) || !in_frame(shift(start_node_rect(*left, *top, *right, *bottom, sy), 0, rise)) {
                    continue;
                }
                let held = sec_drag.is_some_and(|d| d.src == SecSrc::Group(*item));
                if sec_drag.is_none() {
                    let hit = start_node_rect(*left + 4, *top + 2, *right - 4, *bottom - 2, sy);
                    // a heading inside its card lights up from the card's colour
                    let (under, lift) = if so.pad > 0 && !so.head_above { (base, hover_on(base)) } else { (pal().bg, hov) };
                    sglow(dc, HK_HEAD + *item as i32, over == Some(Act::GroupHead(*item)), hit, under, lift, sc(6));
                }
                lap("c-card");
                crate::fly::sprites::label(dc, f_head, label, rc, if held { mix(pal().dim, pal().bg, 0.5) } else { head_c }, false);
                // the chevron: down while open, right while folded (a click on the heading folds it)
                let chev = shift(start_node_rect(*right - 30, *top + 4, *right - 6, *bottom, sy), 0, rise);
                crate::fly::sprites::label(dc, f_glyph, if *folded { "\u{E76C}" } else { "\u{E70D}" }, chev, if over == Some(Act::GroupHead(*item)) { pal().text } else { pal().dim }, true);
                SelectObject(dc, f_txt);
            }
            StartNode::SectionTile { slot, src, size, left, top, right, bottom } => {
                // a tile that moved glides from where it was; Start's opening raises its section into place
                let k = match src {
                    crate::start_pins::AppRef::Member(g, _) => group_order.get(g).copied().unwrap_or(0),
                    _ => 0,
                };
                let (gx, gy) = slots.get(*slot).map_or((0, 0), |p| sec_glide(p, *left, *top, anim_now));
                let rc = shift(start_node_rect(*left, *top, *right, *bottom, sy), gx, gy + sec_rise(k, anim_now));
                if rc.bottom <= sc(vp_top) || rc.top >= sc(vp_bot) || !in_frame(rc) {
                    continue;
                }
                // a folding group shows only what is above its card's bottom
                let clip = match src {
                    crate::start_pins::AppRef::Member(g, _) => group_end.get(g).map(|&e| start_node_rect(0, 0, 0, e - so.pad, sy).bottom),
                    _ => None,
                };
                if clip.is_some_and(|c| rc.top >= c) {
                    continue;
                }
                let clipped = clip.filter(|&c| rc.bottom > c).map(|c| {
                    let saved = SaveDC(dc);
                    IntersectClipRect(dc, rc.left, rc.top, rc.right, c);
                    saved
                });
                let Some(path) = slots.get(*slot) else { continue };
                lap("t-place");
                let box_rc = tile_inset(rc);
                if sec_drag.is_some_and(|d| d.src == SecSrc::Tile(*slot)) {
                    fill_outline_alpha(dc, box_rc, 0x1000_0000 | rgb_of(pal().text), 0x5000_0000 | rgb_of(pal().text), 1.0, sc(8));
                    if let Some(saved) = clipped {
                        RestoreDC(dc, saved); // the frame's DC lives on: no clip may stay behind
                    }
                    continue;
                }
                let sel = *slot == SEL.get();
                // what the tile sits on: its group's card, or Start's background
                let (under, lift) = match src {
                    crate::start_pins::AppRef::Member(g, _) => group_base.get(g).map_or((pal().bg, hov), |&b| (b, hover_on(b))),
                    _ => (pal().bg, hov),
                };
                let base = if sel { mix(under, pal().accent, 0.12) } else { under };
                if sel {
                    fill(dc, box_rc, base, sc(8));
                }
                sglow(dc, HK_SLOT + *slot as i32, over == Some(Act::PinSlot(*slot)), box_rc, base, if sel { mix(lift, pal().accent, 0.16) } else { lift }, sc(8));
                lap("t-glow");
                draw_sized_tile(dc, rc, path, *size, &apps, card, f_apps.unwrap_or(f_small), f_apps.unwrap_or(f_txt), px, ipx, labels);
                if let Some(saved) = clipped {
                    RestoreDC(dc, saved);
                }
            }
            StartNode::PageSwitch { to_all, top, bottom } => {
                let rc = start_node_rect(w - 24 - PAGE_SWITCH_W, *top + 2, w - 16, *bottom - 6, sy);
                if rc.bottom <= sc(vp_top) || rc.top >= sc(vp_bot) || !in_frame(rc) {
                    continue;
                }
                sglow(dc, HK_PAGE, over == Some(Act::AllPage), rc, pal().bg, hov, sc(8));
                SelectObject(dc, f_small);
                let label = if *to_all {
                    t!("Все приложения ›", "All apps ›", ja: "すべてのアプリ ›", pt: "Todos os apps ›", zh: "所有应用 ›", es: "Todas las apps ›", de: "Alle Apps ›", fr: "Toutes les apps ›")
                } else {
                    t!("‹ Назад", "‹ Back", ja: "‹ 戻る", pt: "‹ Voltar", zh: "‹ 返回", es: "‹ Atrás", de: "‹ Zurück", fr: "‹ Retour")
                };
                text(dc, label, rc, pal().text, DT_CENTER);
                SelectObject(dc, f_txt);
            }
            StartNode::LetterHeader { label, left, right, top, bottom } => {
                let rc = start_node_rect(*left, *top, *right, *bottom, pane_sy(layout.split, *left));
                if rc.bottom <= sc(vp_top) || rc.top >= sc(vp_bot) || !in_frame(rc) {
                    continue;
                }
                crate::fly::sprites::label(dc, f_text.unwrap_or(f_label), label, rc, pal().text, false);
            }
            StartNode::PinTile { idx, left, top, right, bottom } => {
                if active_drag.is_some_and(|d| d.src == PinDragSrc::Top(*idx)) {
                    continue;
                }
                let Some(item) = pin_items.get(*idx) else { continue };
                let (gx, gy) = tile_glide_offset(&pin_item_glide_key(item), now);
                let rc = start_node_rect(*left, *top, *right, *bottom, sy);
                let rc = RECT { left: rc.left + gx, top: rc.top + gy, right: rc.right + gx, bottom: rc.bottom + gy };
                if rc.bottom <= sc(vp_top) || rc.top >= sc(vp_bot) || !in_frame(rc) {
                    continue;
                }
                let box_rc = tile_inset(rc);
                let pulse = match item {
                    crate::start_pins::StartItem::App(path) => JUST.with_borrow(|j| {
                        let age = now_ms().saturating_sub(j.1) as f32 / 1200.0;
                        if age < 1.0 && !j.0.is_empty() && path.eq_ignore_ascii_case(&j.0) { (1.0 - age) * (1.0 - age) } else { 0.0 }
                    }),
                    _ => 0.0,
                };
                let sel = *idx == SEL.get() && OPEN_PIN_GROUP.get().is_none();
                let base = if sel { mix(pal().bg, pal().accent, 0.12) } else { pal().bg };
                if pulse > 0.0 || sel {
                    BUSY.set(BUSY.get() || pulse > 0.0);
                    fill(dc, box_rc, mix(base, pal().accent, 0.45 * pulse), sc(8));
                }
                let is_hot = !drag_on && over == Some(Act::PinItem(*idx));
                sglow(dc, HK_PIN + *idx as i32, is_hot, box_rc, base, if sel { mix(hov, pal().accent, 0.16) } else { hov }, sc(8));
                draw_pin_tile(dc, rc, item, &apps, card, f_small, f_txt, px);
            }
            StartNode::AppRow { idx, left, top, right, bottom, tile, big } => {
                let rc = start_node_rect(*left, *top, *right, *bottom, pane_sy(layout.split, *left));
                if rc.bottom <= sc(vp_top) || rc.top >= sc(vp_bot) || !in_frame(rc) {
                    continue;
                }
                let Some(app) = f.get(*idx).and_then(|&ai| apps.get(ai)) else { continue };
                let box_rc = if *tile { tile_inset(rc) } else { rc };
                let pulse = JUST.with_borrow(|j| {
                    let age = now_ms().saturating_sub(j.1) as f32 / 1200.0;
                    if age < 1.0 && !j.0.is_empty() && app.path == wide(&j.0) { (1.0 - age) * (1.0 - age) } else { 0.0 }
                });
                let sel = (layout.pin_count + *idx) == SEL.get() && OPEN_PIN_GROUP.get().is_none();
                let base = if sel { mix(pal().bg, pal().accent, 0.12) } else { pal().bg };
                if pulse > 0.0 || sel {
                    BUSY.set(BUSY.get() || pulse > 0.0);
                    fill(dc, box_rc, mix(base, pal().accent, 0.45 * pulse), sc(8));
                }
                let is_hot = !drag_on && over == Some(Act::App(*idx));
                sglow(dc, HK_ROW + *idx as i32, is_hot, box_rc, base, if sel { mix(hov, pal().accent, 0.16) } else { hov }, sc(8));
                if sel && !*tile {
                    fill(dc, RECT { left: rc.left, top: rc.top + sc(10), right: rc.left + sc(3), bottom: rc.bottom - sc(10) }, pal().accent, sc(3));
                }
                let folder = app.path_str.strip_prefix(GROUP);
                if folder.is_some() {
                    SelectObject(dc, f_glyph);
                    let at = if *tile { RECT { top: rc.top + sc(8), bottom: rc.top + sc(16) + px, ..rc } } else { RECT { left: rc.left + sc(8), right: rc.left + sc(44), ..rc } };
                    text(dc, if folder == Some(OPEN_GROUP.lock().unwrap().as_str()) { "\u{E70D}" } else { "\u{E8B7}" }, at, pal().accent, DT_CENTER);
                    SelectObject(dc, f_txt);
                } else {
                    let ic = cached_icon(&app.path, px);
                    if !ic.is_null() {
                        // a list row keeps its icon at most 28 px (tiles take the size chosen; a best match 40)
                        let s = if *tile { px } else if *big { px.min(sc(40)) } else { px.min(sc(28)) };
                        let (ix, iy) = if *tile { ((rc.left + rc.right - s) / 2, rc.top + sc(12)) } else { (rc.left + sc(13), (rc.top + rc.bottom - s) / 2) };
                        draw_icon(dc, ic, ix, iy, s);
                    }
                }
                if *tile {
                    SelectObject(dc, f_apps.unwrap_or(f_small));
                    text(dc, &app.name, RECT { left: rc.left + sc(6), top: rc.top + sc(16) + px, right: rc.right - sc(6), bottom: rc.bottom - sc(6) }, pal().text, DT_CENTER);
                    SelectObject(dc, f_txt);
                    continue;
                }
                let name_r = RECT { left: rc.left + sc(if *big { 64 } else { 52 }), top: rc.top, right: rc.right - sc(if layout.split.is_some() { 24 } else { 110 }), bottom: rc.bottom };
                if *big {
                    // the best match: the name, then what it is
                    let mid = (rc.top + rc.bottom) / 2;
                    let top_r = RECT { top: rc.top + sc(6), bottom: mid + sc(2), ..name_r };
                    if let Some(tq) = &typed {
                        tint_matches(dc, f_apps.unwrap_or(f_txt), &app.name, top_r, &winrust_common::query::highlights(&app.name, tq), base);
                    }
                    crate::fly::sprites::label(dc, f_apps.unwrap_or(f_txt), &app.name, top_r, pal().text, false);
                    SelectObject(dc, f_small);
                    let kind = if app.is_store { t!("Приложение из Store", "Store app", ja: "ストア アプリ") } else if folder.is_some() { t!("Папка меню «Пуск»", "Start menu folder", ja: "スタート メニューのフォルダー") } else { t!("Приложение", "App", ja: "アプリ", pt: "App", zh: "应用", es: "Aplicación", fr: "Application", tr: "Uygulama", tw: "應用程式") };
                    text(dc, kind, RECT { top: mid, bottom: rc.bottom - sc(6), ..name_r }, pal().dim, DT_LEFT);
                    SelectObject(dc, f_txt);
                } else {
                    if let Some(tq) = &typed {
                        tint_matches(dc, f_apps.unwrap_or(f_txt), &app.name, name_r, &winrust_common::query::highlights(&app.name, tq), base);
                    }
                    crate::fly::sprites::label(dc, f_apps.unwrap_or(f_txt), &app.name, name_r, pal().text, false);
                }
                // a recently installed app: a small dot of the accent
                if q.is_empty() && *idx < RECENT_N.get() {
                    let (cx, cy) = (rc.right - sc(14), (rc.top + rc.bottom) / 2);
                    fill(dc, RECT { left: cx - sc(3), top: cy - sc(3), right: cx + sc(3), bottom: cy + sc(3) }, pal().accent, sc(6));
                }
                // what it is, at the right (not in the narrow A-Z column)
                if layout.split.is_none() {
                    SelectObject(dc, f_small);
                    let kind = if sel && !q.is_empty() { "Enter ↵" } else if app.is_store { t!("Приложение", "App", ja: "アプリ", pt: "App", zh: "应用", es: "Aplicación", fr: "Application", tr: "Uygulama", tw: "應用程式") } else { "" };
                    text(dc, kind, RECT { left: rc.right - sc(110), top: rc.top, right: rc.right - sc(14), bottom: rc.bottom }, pal().dim, DT_RIGHT);
                    SelectObject(dc, f_txt);
                }
            }
            StartNode::FileRow { fi, left, top, right, bottom, big } => {
                let rc = start_node_rect(*left, *top, *right, *bottom, sy);
                if rc.bottom <= sc(vp_top) || rc.top >= sc(vp_bot) || !in_frame(rc) {
                    continue;
                }
                let Some(h) = file_rows.get(*fi) else { continue };
                let sel = layout.pin_count + layout.app_count + *fi == SEL.get() && OPEN_PIN_GROUP.get().is_none();
                let base = if sel { mix(pal().bg, pal().accent, 0.12) } else { pal().bg };
                if sel {
                    fill(dc, rc, base, sc(8));
                }
                sglow(dc, HK_FILE + *fi as i32, !drag_on && over == Some(Act::File(*fi)), rc, base, if sel { mix(hov, pal().accent, 0.16) } else { hov }, sc(8));
                if sel {
                    fill(dc, RECT { left: rc.left, top: rc.top + sc(10), right: rc.left + sc(3), bottom: rc.bottom - sc(10) }, pal().accent, sc(3));
                }
                let s = if *big { px.min(sc(40)) } else { px.min(sc(28)) };
                let ic = cached_icon(&wide(&h.path), px);
                if !ic.is_null() {
                    draw_icon(dc, ic, rc.left + sc(13), (rc.top + rc.bottom - s) / 2, s);
                }
                let mid = (rc.top + rc.bottom) / 2;
                let text_l = rc.left + sc(if *big { 64 } else { 52 });
                let name_r = RECT { left: text_l, top: rc.top + sc(5), right: rc.right - sc(120), bottom: mid + sc(3) };
                if let Some(tq) = &typed {
                    tint_matches(dc, f_apps.unwrap_or(f_txt), &h.name, name_r, &winrust_common::query::highlights(&h.name, tq), base);
                }
                crate::fly::sprites::label(dc, f_apps.unwrap_or(f_txt), &h.name, name_r, pal().text, false);
                SelectObject(dc, f_small);
                text(dc, &crate::fly::files::detail(h, now_l), RECT { left: text_l, top: mid, right: rc.right - sc(14), bottom: rc.bottom - sc(5) }, pal().dim, DT_LEFT);
                // at the right: Enter while selected, else what found it
                let tail = if sel { "Enter ↵" } else if h.text { t!("в тексте", "in the text", ja: "本文に一致") } else if h.dir { t!("Папка", "Folder", ja: "フォルダー") } else { "" };
                text(dc, tail, RECT { left: rc.right - sc(120), top: rc.top + sc(5), right: rc.right - sc(14), bottom: mid + sc(3) }, pal().dim, DT_RIGHT);
                SelectObject(dc, f_txt);
            }
            StartNode::MoreRow { section, more, left, top, right, bottom } => {
                let rc = start_node_rect(*left, *top, *right, *bottom, sy);
                if rc.bottom <= sc(vp_top) || rc.top >= sc(vp_bot) || !in_frame(rc) {
                    continue;
                }
                sglow(dc, HK_FILE + 900_000 + *section as i32, !drag_on && over == Some(Act::More(*section)), rc, pal().bg, hov, sc(8));
                SelectObject(dc, f_small);
                text(dc, &tf!("Ещё {} ›", "Show {} more ›", ja: "さらに {} 件 ›", more), RECT { left: rc.left + sc(52), ..rc }, pal().accent, DT_LEFT);
                SelectObject(dc, f_txt);
            }
            StartNode::Note { text: note, left, top, right, bottom } => {
                let rc = start_node_rect(*left, *top, *right, *bottom, sy);
                if rc.bottom <= sc(vp_top) || rc.top >= sc(vp_bot) || !in_frame(rc) {
                    continue;
                }
                SelectObject(dc, f_small);
                text(dc, note, rc, pal().dim, DT_LEFT);
                SelectObject(dc, f_txt);
            }
        }
    }

    if let Some((target, crate::start_pins::DropAction::StackOn(_), target_rc)) = drop_preview {
        if active_drag.is_some_and(|d| d.src != PinDragSrc::Top(target)) {
            let ac = pal().accent;
            let ac_rgb = (ac & 255) << 16 | (ac & 0xFF00) | (ac >> 16 & 255);
            fill_outline_alpha(dc, inset(target_rc, sc(4)), 0x2600_0000 | ac_rgb, 0xCC00_0000 | ac_rgb, sc(2).max(1) as f32, sc(8));
        }
    }

    if let Some(mark) = sec_mark {
        let ac = rgb_of(pal().accent);
        match mark {
            SecMark::Bar { x, top, bottom } => {
                let rc = start_node_rect(x, top + 8, x, bottom - 8, sy);
                fill(dc, RECT { left: rc.left - sc(2), right: rc.left + sc(2).max(1), ..rc }, pal().accent, sc(2));
            }
            SecMark::Box { left, top, right, bottom } => {
                let rc = start_node_rect(left, top, right, bottom, sy);
                fill_outline_alpha(dc, inset(rc, sc(3)), 0x2600_0000 | ac, 0xCC00_0000 | ac, sc(2).max(1) as f32, sc(8));
            }
        }
    }

    RestoreDC(dc, saved);

    // Footer: power buttons and hint line
    for (rc, a) in &rs {
        if let Act::Power(p) = *a {
            let armed = CONFIRM.get() == p as i32;
            sglow(dc, HK_CHROME + 10 + p as i32, armed || hot(*a), *rc, pal().bg, if armed { BAD } else { pal().hover }, sc(8));
            SelectObject(dc, f_glyph);
            text(dc, footer_glyph(p), *rc, pal().text, DT_CENTER);
        }
    }
    SelectObject(dc, f_small);
    let note = NOTE.with_borrow(|n| n.clone());
    let hint = if let Some(Act::Power(p)) = over {
        match p {
            0 => t!("Блокировка", "Lock", ja: "ロック", pt: "Bloquear", zh: "锁屏", es: "Bloquear", de: "Sperren", fr: "Verrouiller", tr: "Kilitle", tw: "鎖定"),
            POWER_HIBERNATE => t!("Гибернация", "Hibernate", ja: "休止状態", pt: "Hibernar", zh: "休眠", es: "Hibernar", de: "Ruhezustand", fr: "Mettre en veille prolongée"),
            1 => t!("Сон", "Sleep", ja: "スリープ", pt: "Suspender", zh: "睡眠", es: "Suspender", de: "Energie sparen", fr: "Veille", tr: "Uyku", tw: "睡眠"),
            2 => t!("Перезагрузка", "Restart", ja: "再起動", pt: "Reiniciar", zh: "重启", es: "Reiniciar", de: "Neu starten", fr: "Redémarrer", tr: "Yeniden başlat", tw: "重新啟動"),
            _ => t!("Завершение работы", "Shut down", ja: "シャットダウン", pt: "Desligar", zh: "关机", es: "Apagar", de: "Herunterfahren", fr: "Arrêter", tr: "Kapat", tw: "關機"),
        }.to_string()
    } else { match CONFIRM.get() {
        2 => t!("Нажмите ещё раз для перезагрузки", "Click again to restart", ja: "もう一度クリックで再起動", pt: "Clique de novo para reiniciar", zh: "再次点击以重启", es: "Haz clic de nuevo para reiniciar", de: "Zum Neustart erneut klicken", fr: "Cliquez à nouveau pour redémarrer", tr: "Yeniden başlatmak için tekrar tıkla", tw: "再按一下以重新啟動").to_string(),
        4 => t!("Нажмите ещё раз для гибернации", "Click again to hibernate", ja: "もう一度クリックで休止状態", pt: "Clique de novo para hibernar", zh: "再次点击以休眠", es: "Haz clic de nuevo para hibernar").to_string(),
        3 => t!("Нажмите ещё раз для выключения", "Click again to shut down", ja: "もう一度クリックでシャットダウン", pt: "Clique de novo para desligar", zh: "再次点击以关机", es: "Haz clic de nuevo para apagar", de: "Zum Herunterfahren erneut klicken", fr: "Cliquez à nouveau pour arrêter l’ordinateur", tr: "Kapatmak için tekrar tıkla", tw: "再按一下以關機").to_string(),
        _ if !labels && matches!(over, Some(Act::PinSlot(_))) => match over {
            Some(Act::PinSlot(i)) => slots.get(i).map(|p| app_name_for_path(&apps, p)).unwrap_or_default(),
            _ => String::new(),
        },
        _ if !note.is_empty() => note,
        _ => std::env::var("USERNAME").unwrap_or_default(),
    } };
    SelectObject(dc, f_text.unwrap_or(f_txt));
    text(dc, &hint, footer_hint(w, h), pal().dim, DT_LEFT);
    SelectObject(dc, f_txt);

    // Open Pinned Group overlay card + 140ms ease() expand animation
    if q.is_empty() {
        paint_open_group(dc, w, h, &apps, card, f_small, f_txt, f_title, px, active_drag);
    }

    // sections style: the held tile, or the held group's name, follows the pointer
    if let Some(d) = sec_drag {
        match d.src {
            SecSrc::Tile(slot) => {
                if let Some(path) = slots.get(slot) {
                    let (gw, gh) = (sc(86), sc(PIN_H));
                    let ghost = RECT { left: d.cur.0 - gw / 2, top: d.cur.1 - gh / 2, right: d.cur.0 + gw / 2, bottom: d.cur.1 + gh / 2 };
                    fill_alpha(dc, RECT { left: ghost.left - sc(2), top: ghost.top + sc(4), right: ghost.right + sc(2), bottom: ghost.bottom + sc(8) }, 0x5500_0000, sc(12));
                    surface(dc, ghost, mix(card, pal().accent, 0.14), sc(10));
                    draw_pin_tile(dc, ghost, &crate::start_pins::StartItem::App(path.clone()), &apps, card, f_small, f_txt, px);
                }
            }
            SecSrc::Group(item) => {
                let name = pin_items.get(item).and_then(|it| match it {
                    crate::start_pins::StartItem::Group { name, .. } => Some(name.clone()),
                    _ => None,
                });
                if let Some(name) = name {
                    let chip = RECT { left: d.cur.0 - sc(90), top: d.cur.1 - sc(16), right: d.cur.0 + sc(90), bottom: d.cur.1 + sc(16) };
                    fill_alpha(dc, RECT { top: chip.top + sc(3), bottom: chip.bottom + sc(6), ..chip }, 0x5500_0000, sc(12));
                    surface(dc, chip, mix(card, pal().accent, 0.18), sc(10));
                    SelectObject(dc, f_txt);
                    text(dc, &name, chip, pal().text, DT_CENTER);
                }
            }
        }
    }

    lap(part);
    // the A-Z column's edge
    if let Some(s) = layout.split {
        fill(dc, RECT { left: sc(s) - 1, top: sc(vp_top), right: sc(s), bottom: sc(vp_bot) }, mix(pal().bg, pal().text, 0.1), 0);
    }
    // Floating ghost tile for active drag-and-drop
    if q.is_empty() {
        if let Some(d) = active_drag {
            let dragged_item = match d.src {
                PinDragSrc::Top(idx) => pin_items.get(idx).cloned(),
                PinDragSrc::Member { group, member } => pin_items.get(group).and_then(|it| match it {
                    crate::start_pins::StartItem::Group { apps, .. } => apps.get(member).map(|p| crate::start_pins::StartItem::App(p.clone())),
                    _ => None,
                }),
            };
            if let Some(item) = dragged_item {
                let (gw, gh) = (sc(86), sc(PIN_H));
                let ghost = RECT { left: d.cur.0 - gw / 2, top: d.cur.1 - gh / 2, right: d.cur.0 + gw / 2, bottom: d.cur.1 + gh / 2 };
                fill_alpha(dc, RECT { left: ghost.left - sc(2), top: ghost.top + sc(4), right: ghost.right + sc(2), bottom: ghost.bottom + sc(8) }, 0x5500_0000, sc(12));
                surface(dc, ghost, mix(card, pal().accent, 0.14), sc(10));
                draw_pin_tile(dc, ghost, &item, &apps, card, f_small, f_txt, px);
            }
        }
    }

    // while Start is resized: its size and the columns it gives, in the middle
    if badge_shown() {
        let t = badge_text();
        SelectObject(dc, f_semi);
        let (tw, _) = text_size(dc, f_semi, &t);
        let (cx, cy) = (sc(w) / 2, sc(h) / 2);
        let b = RECT { left: cx - tw / 2 - sc(16), top: cy - sc(18), right: cx + tw / 2 + sc(16), bottom: cy + sc(18) };
        fill_alpha(dc, RECT { left: b.left - sc(2), top: b.top + sc(3), right: b.right + sc(2), bottom: b.bottom + sc(6) }, 0x5500_0000, sc(18));
        surface(dc, b, mix(card, pal().accent, 0.18), sc(18));
        text(dc, &t, b, pal().text, DT_CENTER);
        SelectObject(dc, f_txt);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_open_group(dc: HDC, w: i32, h: i32, apps: &[AppEntry], card: u32, f_small: HFONT, f_txt: HFONT, f_title: HFONT, px: i32, active_drag: Option<PinDrag>) {
    let Some((og, gname, members)) = open_group_snapshot() else { return };
    let over = OVER.get();
    let drag_on = active_drag.is_some();
    let now = now_ms();
    let raw_t = (now.saturating_sub(og.t0) as f32 / GROUP_ANIM_MS).clamp(0.0, 1.0);
    let p = ease(raw_t);
    if raw_t < 1.0 {
        BUSY.set(true);
    }
    let dim_a = (p * if style().light() { 70.0 } else { 145.0 }) as u32;
    fill_alpha(dc, r(1, 1, w - 1, h - 1), dim_a << 24, sc(16));
    let target = group_card_rect(w, h, members.len());
    let cur = lerp_rect(og.from, target, p);
    surface(dc, cur, card, sc(16));
    if raw_t < 0.25 {
        return;
    }
    let saved = SaveDC(dc);
    let clip = inset(cur, sc(2));
    IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
    let title_rc = group_title_rect(target);
    let rename = GROUP_RENAME.with_borrow(|r| r.clone());
    if let Some(buf) = rename {
        fill(dc, title_rc, pal().accent, sc(8));
        fill(dc, inset(title_rc, sc(1).max(1)), mix(card, pal().bg, 0.35), sc(6));
        SelectObject(dc, f_title);
        let inner = RECT { left: title_rc.left + sc(10), right: title_rc.right - sc(10), ..title_rc };
        text(dc, &buf, inner, pal().text, DT_LEFT);
        if (now_ms() / 530).is_multiple_of(2) {
            let mut cr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if !buf.is_empty() {
                DrawTextW(dc, wide(&buf).as_ptr(), -1, &mut cr, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            }
            let caret_x = (inner.left + cr.right + sc(1)).min(inner.right - sc(2));
            fill(dc, RECT { left: caret_x, top: title_rc.top + sc(7), right: caret_x + sc(2).max(1), bottom: title_rc.bottom - sc(7) }, pal().accent, 0);
        }
        BUSY.set(true);
    } else {
        sglow(dc, HK_CHROME + 2, !drag_on && over == Some(Act::PinGroupTitle), title_rc, card, mix(card, pal().text, 0.06), sc(8));
        SelectObject(dc, f_title);
        text(dc, &gname, title_rc, pal().text, DT_CENTER);
    }
    fill(dc, RECT { left: target.left + sc(16), top: target.top + sc(45), right: target.right - sc(16), bottom: target.top + sc(46) }, mix(card, pal().text, 0.08), 0);
    for (j, mpath) in members.iter().enumerate() {
        let mrc = group_member_rect(target, j);
        if mrc.bottom > target.bottom {
            break;
        }
        if active_drag.is_some_and(|d| d.src == PinDragSrc::Member { group: og.idx, member: j }) {
            continue;
        }
        let (gx, gy) = tile_glide_offset(&group_member_glide_key(mpath), now);
        let mrc = RECT { left: mrc.left + gx, top: mrc.top + gy, right: mrc.right + gx, bottom: mrc.bottom + gy };
        let box_rc = tile_inset(mrc);
        sglow(dc, HK_MEMBER + j as i32, !drag_on && over == Some(Act::PinGroupMember(j)), box_rc, card, mix(card, pal().text, 0.06), sc(8));
        let item = crate::start_pins::StartItem::App(mpath.clone());
        draw_pin_tile(dc, mrc, &item, apps, card, f_small, f_txt, px);
    }
    RestoreDC(dc, saved);
}
