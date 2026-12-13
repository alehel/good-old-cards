//! Which game to start with, and remembering the choice.
//!
//! In the browser every game has its own address (`.../klondike/`,
//! `.../spider/`, ...), so games can be bookmarked and the back button
//! works; the site root shows the menu. On the desktop the last game played
//! is kept in a small settings file, so the menu only shows on first start
//! (or with `good-old-cards menu`); a game name on the command line picks it.

use crate::game::Kind;

/// Split a URL path into the site's base path (with a trailing slash) and
/// the game it names, if any.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn split_path(path: &str) -> (String, Option<Kind>) {
    let mut segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    if segs.last().is_some_and(|s| s.eq_ignore_ascii_case("index.html")) {
        segs.pop();
    }
    let kind = segs.last().and_then(|s| Kind::from_slug(s));
    if kind.is_some() {
        segs.pop();
    }
    let mut base: String = segs.iter().map(|s| format!("/{s}")).collect();
    base.push('/');
    (base, kind)
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;
    use wasm_bindgen::prelude::*;
    use winit::window::Window;

    thread_local! {
        static POPPED: Cell<bool> = const { Cell::new(false) };
    }

    fn path() -> String {
        web_sys::window().and_then(|w| w.location().pathname().ok()).unwrap_or_default()
    }

    pub fn start_game() -> Option<Kind> {
        split_path(&path()).1
    }

    pub fn remember(kind: Option<Kind>) {
        let (base, current) = split_path(&path());
        if current == kind {
            return;
        }
        let url = match kind {
            Some(k) => format!("{base}{}/", k.slug()),
            None => base,
        };
        if let Some(h) = web_sys::window().and_then(|w| w.history().ok()) {
            let _ = h.push_state_with_url(&JsValue::NULL, "", Some(&url));
        }
    }

    pub fn watch_history(window: Rc<Window>) {
        let Some(w) = web_sys::window() else { return };
        let on_pop = Closure::<dyn FnMut()>::new(move || {
            POPPED.with(|p| p.set(true));
            window.request_redraw();
        });
        let _ = w.add_event_listener_with_callback("popstate", on_pop.as_ref().unchecked_ref());
        // Lives as long as the page.
        on_pop.forget();
    }

    pub fn history_changed() -> Option<Option<Kind>> {
        POPPED.with(|p| p.replace(false)).then(start_game)
    }

    /// The browser tab's title (winit only titles the canvas element).
    pub fn set_title(_window: &Window, title: &str) {
        if let Some(d) = web_sys::window().and_then(|w| w.document()) {
            d.set_title(title);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::*;
    use std::path::PathBuf;
    use std::rc::Rc;
    use winit::window::Window;

    fn settings_file() -> Option<PathBuf> {
        let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let dir = if cfg!(windows) {
            env("APPDATA")?
        } else if cfg!(target_os = "macos") {
            env("HOME")?.join("Library/Application Support")
        } else {
            env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))?
        };
        Some(dir.join("good-old-cards").join("last-game"))
    }

    pub fn start_game() -> Option<Kind> {
        if let Some(arg) = std::env::args().nth(1) {
            // Anything that isn't a game name (e.g. "menu") opens the menu.
            return Kind::from_slug(&arg);
        }
        let saved = std::fs::read_to_string(settings_file()?).ok()?;
        Kind::from_slug(&saved)
    }

    /// Remember the game being played; going back to the menu keeps it.
    pub fn remember(kind: Option<Kind>) {
        let (Some(kind), Some(file)) = (kind, settings_file()) else { return };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, kind.slug());
    }

    pub fn watch_history(_window: Rc<Window>) {}

    pub fn history_changed() -> Option<Option<Kind>> {
        None
    }

    pub fn set_title(window: &Window, title: &str) {
        window.set_title(title);
    }
}

pub use imp::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(split_path("/"), ("/".into(), None));
        assert_eq!(split_path(""), ("/".into(), None));
        assert_eq!(split_path("/good-old-cards/"), ("/good-old-cards/".into(), None));
        assert_eq!(split_path("/good-old-cards/spider/"), ("/good-old-cards/".into(), Some(Kind::Spider)));
        assert_eq!(split_path("/good-old-cards/FreeCell"), ("/good-old-cards/".into(), Some(Kind::FreeCell)));
        assert_eq!(split_path("/yukon/index.html"), ("/".into(), Some(Kind::Yukon)));
        assert_eq!(split_path("/a/b/index.html"), ("/a/b/".into(), None));
    }
}
