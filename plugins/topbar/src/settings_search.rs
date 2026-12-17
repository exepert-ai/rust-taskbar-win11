//! topbar: the search of Bar settings, kept pure so it can be tested on the host. A row is found by its label, the
//! choices it offers, its hint, the caption above it and its section, with a few synonyms and one typo allowed.
//! Every word of the query has to be found somewhere (little words like "hide" or "the" may be left out).

/// How a row reads to the search.
pub(crate) struct Doc<'a> {
    pub(crate) label: &'a str,
    pub(crate) chips: &'a str,   // the choices of a row of choices
    pub(crate) hint: &'a str,
    pub(crate) caption: &'a str, // the caption the row sits under
    pub(crate) section: &'a str, // its section's name and what it holds
    pub(crate) keys: &'a str,    // extra words (the tips have some)
}

/// A row the query found: how well, and which bytes of its label to light up.
#[derive(Debug, PartialEq)]
pub(crate) struct Found {
    pub(crate) score: i32,
    pub(crate) marks: Vec<(usize, usize)>,
}

/// Words that may be left out of a match: "hide the store" still finds "Mod store banner in Start".
const LOOSE: &[&str] = &["a", "an", "the", "in", "on", "of", "to", "for", "my", "and", "or", "is", "it", "off", "hide", "show", "turn", "enable", "disable", "change", "set", "make", "how", "where"];

/// Words that find each other.
const SYN: &[&[&str]] = &[
    &["bar", "taskbar", "panel", "dock"],
    &["power", "shut down", "shutdown", "restart", "reboot", "sleep", "hibernate", "turn off"],
    &["theme", "look", "style", "skin", "appearance", "dark", "light"],
    &["color", "colour", "colors", "colours", "accent", "tint"],
    &["transparent", "transparency", "opacity", "glass", "blur"],
    &["monitor", "monitors", "display", "screen", "screens"],
    &["store", "mod", "mods", "plugin", "plugins", "community", "banner"],
    &["size", "width", "height", "big", "bigger", "small", "smaller", "large", "scale", "wide", "tall"],
    &["font", "text", "letters"],
    &["clock", "time", "date", "calendar"],
    &["notification", "notifications", "toast", "toasts", "alert", "alerts"],
    &["animation", "animations", "motion", "effects", "fade"],
    &["start", "menu", "launcher"],
    &["search", "find"],
    &["tile", "tiles", "icon", "icons", "app", "apps", "shortcut"],
    &["group", "groups", "folder", "folders", "section", "sections", "heading"],
    &["fold", "collapse", "expand"],
    &["language", "translate", "locale"],
    &["reset", "default", "defaults", "restore"],
    &["settings", "preferences", "options", "config", "gear"],
    &["tray", "system tray"],
    &["window", "windows", "switcher", "alt+tab"],
    &["keyboard", "hotkey", "keys"],
    &["cpu", "processor", "memory", "ram", "network", "widget", "widgets"],
    &["island", "pill", "notch"],
    &["fullscreen", "full screen", "maximize"],
    &["resize", "drag", "edge", "corner"],
];

/// `c` in lower case without its accent (é → e, ё → е).
fn unaccent(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'ī' | 'ı' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ś' | 'š' | 'ş' | 'ß' => 's',
        'ź' | 'ż' | 'ž' => 'z',
        'ğ' => 'g',
        'ł' => 'l',
        'ř' => 'r',
        'ť' => 't',
        'ď' => 'd',
        'ё' => 'е',
        _ => c,
    }
}

/// `s` folded (lower case, no accents), with the bytes of `s` each folded byte came from.
pub(crate) fn fold_map(s: &str) -> (String, Vec<(usize, usize)>) {
    let mut out = String::with_capacity(s.len());
    let mut map = Vec::with_capacity(s.len());
    for (i, c) in s.char_indices() {
        let from = (i, i + c.len_utf8());
        for f in c.to_lowercase().map(unaccent) {
            out.push(f);
            map.extend(std::iter::repeat_n(from, f.len_utf8()));
        }
    }
    (out, map)
}

pub(crate) fn fold(s: &str) -> String {
    fold_map(s).0
}

/// The words of a query, folded: letters, digits and '+' ("win+i"); at most eight, each once.
pub(crate) fn words(q: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for w in fold(q).split(|c: char| !(c.is_alphanumeric() || c == '+')) {
        if !w.is_empty() && !v.iter().any(|x| x == w) && v.len() < 8 {
            v.push(w.to_string());
        }
    }
    v
}

/// The words that find `w`: those of its synonym groups ("sleep" → power, shut down, …), and of a group a longer
/// word of starts with `w` ("hiber" → hibernate's group).
fn synonyms(w: &str) -> Vec<&'static str> {
    let mut v = Vec::new();
    for g in SYN {
        if g.iter().any(|m| *m == w || (w.len() >= 3 && m.starts_with(w))) {
            v.extend(g.iter().copied().filter(|m| *m != w));
        }
    }
    v
}

/// Edits between `a` and `b` (insert, delete, change, swap two neighbours), stopping early above 1.
fn near(a: &[char], b: &[char]) -> bool {
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let (n, m) = (a.len(), b.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, v) in d[0].iter_mut().enumerate() {
        *v = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[n][m] <= 1
}

/// `w` (4 letters or more) with one typo is a word of `hay`, or the start of one.
fn typo_in(w: &str, hay: &str) -> bool {
    let wc: Vec<char> = w.chars().collect();
    if wc.len() < 4 {
        return false;
    }
    hay.split(|c: char| !(c.is_alphanumeric() || c == '+')).any(|h| {
        let hc: Vec<char> = h.chars().collect();
        near(&wc, &hc) || (hc.len() > wc.len() && (near(&wc, &hc[..wc.len()]) || near(&wc, &hc[..wc.len() + 1])))
    })
}

/// Where `w` stands in the folded label: 100 at its start, 80 at the start of a word, 60 inside one.
fn in_label(w: &str, label: &str) -> Option<(i32, usize)> {
    let mut best: Option<(i32, usize)> = None;
    for (at, _) in label.match_indices(w) {
        let s = if at == 0 {
            100
        } else if !label[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric()) {
            80
        } else {
            60
        };
        if best.is_none_or(|b| s > b.0) {
            best = Some((s, at));
        }
    }
    best
}

/// How well `words` find a row, or None when one of them (not a little word) is nowhere in it.
pub(crate) fn score(words: &[String], d: &Doc) -> Option<Found> {
    let (label, map) = fold_map(d.label);
    let others = [(fold(d.chips), 45), (fold(d.hint), 35), (fold(d.caption), 30), (fold(d.keys), 30), (fold(d.section), 20)];
    let mut total = 0;
    let mut any = false;
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for w in words {
        let mut best = 0;
        let mut span = None;
        let syn = synonyms(w);
        let alts = std::iter::once((w.as_str(), 0)).chain(syn.iter().map(|s| (*s, 25)));
        for (a, less) in alts {
            // a synonym counts at the start of a word only ("width" does not light up "size" in "Resize")
            if let Some((s, at)) = in_label(a, &label).filter(|&(s, _)| less == 0 || s >= 80) {
                if s - less > best {
                    best = s - less;
                    span = Some((at, at + a.len()));
                }
            }
            for (hay, s) in &others {
                if s - less > best && hay.contains(a) {
                    best = s - less;
                    span = None;
                }
            }
        }
        if best == 0 {
            if typo_in(w, &label) {
                best = 15;
            } else if others.iter().any(|(hay, _)| typo_in(w, hay)) {
                best = 8;
            }
        }
        if best == 0 {
            if LOOSE.contains(&w.as_str()) {
                continue;
            }
            return None;
        }
        any = true;
        total += best;
        spans.extend(span);
    }
    if !any {
        return None;
    }
    // the folded spans as bytes of the label, merged where they touch
    spans.sort();
    let mut marks: Vec<(usize, usize)> = Vec::new();
    for (a, b) in spans {
        let (a, b) = (map[a].0, map[b - 1].1);
        match marks.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => marks.push((a, b)),
        }
    }
    Some(Found { score: total, marks })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc<'a>(label: &'a str, chips: &'a str, caption: &'a str) -> Doc<'a> {
        Doc { label, chips, hint: "", caption, section: "Buttons on the bar Where they sit and which are shown", keys: "" }
    }

    #[test]
    fn folding_drops_case_and_accents_and_keeps_where_letters_were() {
        assert_eq!(fold("Énergie Ёлка"), "energie елка");
        let (f, map) = fold_map("Café bar");
        assert_eq!(f, "cafe bar");
        assert_eq!(map[3], (3, 5), "é is two bytes of the label");
        assert_eq!(words("  Win+I  opens, opens "), ["win+i", "opens"]);
    }

    #[test]
    fn the_label_counts_most_and_its_letters_light_up() {
        let f = score(&words("sleep"), &doc("Sleep button", "", "")).unwrap();
        assert_eq!(f, Found { score: 100, marks: vec![(0, 5)] });
        let f = score(&words("button"), &doc("Sleep button", "", "")).unwrap();
        assert_eq!(f.score, 80);
        assert_eq!(f.marks, [(6, 12)]);
        let f = score(&words("utto"), &doc("Sleep button", "", "")).unwrap();
        assert_eq!(f.score, 60);
        // marks are bytes of the label as written, accents and all
        let f = score(&words("cafe"), &doc("Le café", "", "")).unwrap();
        assert_eq!(f.marks, [(3, 8)]);
    }

    #[test]
    fn every_word_has_to_be_found_except_little_ones() {
        assert!(score(&words("sleep columns"), &doc("Sleep button", "", "")).is_none());
        assert!(score(&words("hide the store"), &doc("Mod store banner in Start", "", "")).is_some(), "little words may miss");
        assert!(score(&words("of"), &doc("Sleep button", "", "")).is_none(), "little words alone find nothing");
    }

    #[test]
    fn choices_captions_sections_and_synonyms_find_rows_too() {
        let width = doc("Width", "Normal Wide Extra wide Widest", "Start");
        assert!(score(&words("extra wide"), &width).is_some(), "by its choices");
        assert!(score(&words("start width"), &width).is_some(), "by its caption");
        assert!(score(&words("buttons"), &doc("Touch keyboard", "", "")).is_some(), "by its section");
        assert!(score(&words("taskbar"), &doc("Bar opacity", "", "")).is_some(), "taskbar finds bar");
        assert!(score(&words("shutdown"), &doc("Hibernate button", "", "")).is_some(), "power words find each other");
        let syn = score(&words("taskbar"), &doc("Bar opacity", "", "")).unwrap();
        assert!(syn.score < 100 && syn.marks == [(0, 3)], "a synonym counts less but still lights up");
        let inside = score(&words("width"), &doc("Resize Start", "", "")).map(|f| f.marks);
        assert!(inside.as_ref().is_none_or(|m| m.is_empty()), "a synonym inside a word does not light up: {inside:?}");
    }

    #[test]
    fn one_typo_is_forgiven_in_longer_words() {
        assert!(score(&words("hibrnate"), &doc("Hibernate button", "", "")).is_some());
        assert!(score(&words("hibenrate"), &doc("Hibernate button", "", "")).is_some(), "two letters swapped");
        assert!(score(&words("anmations"), &doc("Animations", "", "")).is_some());
        assert!(score(&words("slep"), &doc("Sleep button", "", "")).is_some_and(|f| f.score == 15), "a typo counts little");
        assert!(score(&words("xyzzy"), &doc("Hibernate button", "", "")).is_none());
        assert!(score(&words("cpz"), &doc("Cpu load", "", "")).is_none(), "short words must be exact");
    }

    #[test]
    fn better_matches_score_higher() {
        let q = words("start");
        let label = score(&q, &doc("Start as a grid", "", "")).unwrap().score;
        let word = score(&q, &doc("Mod store banner in Start", "", "")).unwrap().score;
        let caption = score(&q, &doc("Tile columns", "4 5 6", "Start")).unwrap().score;
        assert!(label > word && word > caption, "{label} {word} {caption}");
    }
}
