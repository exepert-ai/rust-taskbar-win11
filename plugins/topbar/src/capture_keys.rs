//! topbar: the keys of other screenshot apps, and how long an open flyout waits for their capture. Pure: host-tested.
//!
//! The bar runs elevated, so its Start and Bar settings are elevated windows. While one of them has the keyboard, Windows
//! (UIPI) runs no keyboard hook of an unelevated app and no hotkey of Explorer's for the key: PrtSc, Rustshot's F7 and the
//! like reach nobody. `handoff.rs` gives such a key to the desktop and presses it again there.

/// RegisterHotKey's modifier bits, as `winrust_common::mods` uses them.
pub(crate) const ALT: u32 = 1;
pub(crate) const CTRL: u32 = 2;
pub(crate) const SHIFT: u32 = 4;
pub(crate) const WIN: u32 = 8;
pub(crate) const VK_SNAPSHOT: u32 = 0x2C;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Combo {
    pub mods: u32,
    pub vk: u32,
}

/// Keys that may be a capture key on their own: they type nothing into Start's search.
fn bare_ok(vk: u32) -> bool {
    matches!(vk, VK_SNAPSHOT | 0x13 | 0x91) || (0x70..=0x87).contains(&vk) // PrtSc, Pause, Scroll Lock, F1..F24
}

/// Whether a key may be a capture key with these modifiers. Shift alone is no modifier here: Shift+A is a capital A.
pub(crate) fn accepts(c: Combo) -> bool {
    c.mods & (ALT | CTRL | WIN) != 0 || bare_ok(c.vk)
}

/// "Ctrl+Shift+X", "F7", "Shift+Meta+X" (Rustshot's spelling) → the combo. None for a key the bar cannot hand over.
pub(crate) fn parse(s: &str) -> Option<Combo> {
    let (mut mods, mut vk) = (0, None);
    for p in s.split('+').map(str::trim) {
        match p.to_ascii_lowercase().as_str() {
            "win" | "meta" | "super" | "cmd" => mods |= WIN,
            "ctrl" | "control" => mods |= CTRL,
            "alt" | "option" => mods |= ALT,
            "shift" => mods |= SHIFT,
            "" => return None,
            k if vk.is_none() => vk = Some(winrust_common::mods::key(k)?),
            _ => return None,
        }
    }
    let c = Combo { mods, vk: vk? };
    accepts(c).then_some(c)
}

fn key_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        VK_SNAPSHOT => "PrtSc".into(),
        0x13 => "Pause".into(),
        0x91 => "ScrollLock".into(),
        0x20 => "Space".into(),
        0x0D => "Enter".into(),
        0x09 => "Tab".into(),
        0x1B => "Esc".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x26 => "Up".into(),
        0x28 => "Down".into(),
        0x25 => "Left".into(),
        0x27 => "Right".into(),
        0x2E => "Delete".into(),
        0x2D => "Insert".into(),
        _ => format!("0x{vk:02X}"),
    }
}

/// The combo as the settings show it and the file keeps it: "Ctrl+Shift+X". `parse` reads it back.
pub(crate) fn name(c: Combo) -> String {
    let mut s = String::new();
    for (bit, n) in [(CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+"), (WIN, "Win+")] {
        if c.mods & bit != 0 {
            s.push_str(n);
        }
    }
    s + &key_name(c.vk)
}

/// `%APPDATA%\topbar-capture-keys.txt`: one combo a line; `#` starts a comment, bad lines and repeats are skipped.
pub(crate) fn parse_list(text: &str) -> Vec<Combo> {
    let mut v: Vec<Combo> = Vec::new();
    for c in text.lines().map(|l| l.split('#').next().unwrap_or("").trim().trim_start_matches('\u{FEFF}')).filter(|l| !l.is_empty()).filter_map(parse) {
        if !v.contains(&c) {
            v.push(c);
        }
    }
    v
}

pub(crate) fn write_list(keys: &[Combo]) -> String {
    keys.iter().map(|&c| name(c) + "\n").collect()
}

/// Rustshot's hotkeys from its `config.toml`: every `…_hotkey = "…"` that is set (`capture_hotkey = "Shift+Meta+X"`).
pub(crate) fn rustshot(toml: &str) -> Vec<Combo> {
    let mut v: Vec<Combo> = Vec::new();
    for l in toml.lines() {
        let Some((k, val)) = l.split_once('=') else { continue };
        if !k.trim().ends_with("_hotkey") {
            continue;
        }
        if let Some(c) = parse(val.trim().trim_matches('"')).filter(|c| !v.contains(c)) {
            v.push(c);
        }
    }
    v
}

/// Whether the key goes to a screenshot app: PrtSc with any modifiers, or one of `keys` exactly.
pub(crate) fn matches(keys: &[Combo], vk: u32, mods: u32) -> bool {
    vk == VK_SNAPSHOT || keys.iter().any(|c| c.vk == vk && c.mods == mods)
}

/// A flyout kept open for a capture: first the desktop has the focus (the key went there), then the capture app's window.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Hold {
    Waiting,
    Tool(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    Keep(Hold),
    /// the flyout has the focus again: it closes the usual way from here on
    Release,
    Close,
}

/// Nobody waits longer than this for a capture.
pub(crate) const HOLD_MAX_MS: u64 = 60_000;

/// What the held flyout does now. `fg` the foreground window (0: none for a moment), `shell` the desktop it was handed to,
/// `panel` the flyout, `own` the foreground is another window of the bar's, `click` the left button is down outside the
/// flyout, `ms` since the key.
pub(crate) fn hold_step(h: Hold, fg: usize, shell: usize, panel: usize, own: bool, click: bool, ms: u64) -> Step {
    if fg == panel && fg != 0 {
        return Step::Release;
    }
    if ms > HOLD_MAX_MS || own {
        return Step::Close;
    }
    match h {
        // the app took its shot without a window of its own (a full-screen grab): a click elsewhere ends it
        Hold::Waiting if fg == shell || fg == 0 => {
            if click && ms > 300 { Step::Close } else { Step::Keep(h) }
        }
        Hold::Waiting => Step::Keep(Hold::Tool(fg)),
        Hold::Tool(t) if fg == t || fg == 0 => Step::Keep(h),
        // the capture window went away, or the user went to another app
        Hold::Tool(_) => Step::Close,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rustshot_and_plain_spellings() {
        assert_eq!(parse("F7"), Some(Combo { mods: 0, vk: 0x76 }));
        assert_eq!(parse("Shift+Meta+X"), Some(Combo { mods: SHIFT | WIN, vk: b'X' as u32 }));
        assert_eq!(parse("ctrl + alt + shift + q"), Some(Combo { mods: CTRL | ALT | SHIFT, vk: b'Q' as u32 }));
        assert_eq!(parse("PrtSc"), Some(Combo { mods: 0, vk: VK_SNAPSHOT }));
        assert_eq!(parse("Alt+PrintScreen"), Some(Combo { mods: ALT, vk: VK_SNAPSHOT }));
    }

    #[test]
    fn refuses_keys_that_type_into_start() {
        assert_eq!(parse("X"), None);
        assert_eq!(parse("Shift+X"), None);
        assert_eq!(parse("Space"), None);
        assert_eq!(parse("Ctrl+"), None);
        assert_eq!(parse("Ctrl+A+B"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn names_read_back() {
        for s in ["F7", "Ctrl+Shift+X", "Win+PrtSc", "Ctrl+Alt+Shift+Win+F24", "Alt+Pause"] {
            let c = parse(s).unwrap();
            assert_eq!(name(c), s);
            assert_eq!(parse(&name(c)), Some(c));
        }
    }

    #[test]
    fn list_skips_comments_bad_lines_and_repeats() {
        let v = parse_list("\u{FEFF}F7\n# Greenshot\nCtrl+Shift+G  # region\nX\nf7\n\n");
        assert_eq!(v, vec![Combo { mods: 0, vk: 0x76 }, Combo { mods: CTRL | SHIFT, vk: b'G' as u32 }]);
        assert_eq!(parse_list(&write_list(&v)), v);
    }

    #[test]
    fn reads_rustshot_config() {
        let toml = "save_path = \"\"\ncapture_hotkey = \"Shift+Meta+X\"\nquit_hotkey = \"Ctrl+Alt+Shift+Q\"\nrepeat_hotkey = \"\"\ncapture_full_hotkey = \"F7\"\nrecord_hotkey = \"Shift+Meta+X\"\ntheme = \"auto\"";
        assert_eq!(rustshot(toml), vec![parse("Shift+Win+X").unwrap(), parse("Ctrl+Alt+Shift+Q").unwrap(), parse("F7").unwrap()]);
    }

    #[test]
    fn prtsc_always_matches_others_exactly() {
        let keys = [parse("F7").unwrap(), parse("Shift+Win+X").unwrap()];
        assert!(matches(&[], VK_SNAPSHOT, 0));
        assert!(matches(&[], VK_SNAPSHOT, CTRL | SHIFT));
        assert!(matches(&keys, 0x76, 0));
        assert!(!matches(&keys, 0x76, CTRL));
        assert!(matches(&keys, b'X' as u32, SHIFT | WIN));
        assert!(!matches(&keys, b'X' as u32, WIN));
    }

    #[test]
    fn hold_follows_the_capture_window() {
        let (shell, panel, tool) = (10, 20, 30);
        let h = Hold::Waiting;
        assert_eq!(hold_step(h, shell, shell, panel, false, false, 50), Step::Keep(Hold::Waiting));
        assert_eq!(hold_step(h, 0, shell, panel, false, false, 50), Step::Keep(Hold::Waiting));
        assert_eq!(hold_step(h, tool, shell, panel, false, false, 200), Step::Keep(Hold::Tool(tool)));
        assert_eq!(hold_step(Hold::Tool(tool), tool, shell, panel, false, true, 900), Step::Keep(Hold::Tool(tool))); // dragging the region
        assert_eq!(hold_step(Hold::Tool(tool), shell, shell, panel, false, false, 3000), Step::Close); // the shot is done
    }

    #[test]
    fn hold_ends_on_focus_click_or_time() {
        let (shell, panel) = (10, 20);
        assert_eq!(hold_step(Hold::Waiting, panel, shell, panel, true, false, 100), Step::Release);
        assert_eq!(hold_step(Hold::Waiting, shell, shell, panel, false, true, 100), Step::Keep(Hold::Waiting)); // the key's own click
        assert_eq!(hold_step(Hold::Waiting, shell, shell, panel, false, true, 400), Step::Close);
        assert_eq!(hold_step(Hold::Waiting, 40, shell, panel, true, false, 400), Step::Close); // another window of the bar
        assert_eq!(hold_step(Hold::Tool(30), 30, shell, panel, false, false, HOLD_MAX_MS + 1), Step::Close);
    }
}
