//! topbar: picking a colour for Start's group cards.

use super::*;

/// What gets every colour picked: Some(colour), or None for the theme's look.
pub(crate) type OnPick = Box<dyn Fn(Option<u32>)>;

/// Asks for a colour for `_title`, starting at `start` (None: the theme's, shown as `theme`).
pub(crate) unsafe fn open(owner: HWND, _title: &str, start: Option<u32>, theme: u32, on_pick: OnPick) {
    if let Some(c) = settings::ask_color(owner, start.unwrap_or(theme)) {
        on_pick(Some(c));
    }
}
