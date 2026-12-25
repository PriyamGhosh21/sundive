//! The YouTube Music window: the site itself in a web view of its own. It plays through Windows'
//! media controls like any other player, so the island's buttons and title follow it.

use std::path::Path;

use tao::dpi::LogicalSize;
use tao::event_loop::EventLoopWindowTarget;
use tao::window::{Window, WindowBuilder};
use wry::{WebContext, WebView, WebViewBuilder};

const HOME: &str = "https://music.youtube.com/";

/// On a search asked for from the island, presses Play on the top result once it is drawn.
const PLAY_TOP_RESULT: &str = r#"(() => {
  if (location.hostname !== 'music.youtube.com' || !location.search.includes('dayglass=play')) return;
  let tries = 0;
  const timer = setInterval(() => {
    const play = document.querySelector('ytmusic-card-shelf-renderer #actions button, ytmusic-shelf-renderer ytmusic-responsive-list-item-renderer ytmusic-play-button-renderer');
    if (play) play.click();
    if (play || ++tries > 50) clearInterval(timer);
  }, 300);
})();"#;

/// Whether the page is making sound right now.
const IS_PLAYING: &str = "[...document.querySelectorAll('video')].some(v => !v.paused)";

pub struct Player {
    // Declared first so the web view is dropped before its window.
    view: WebView,
    window: Window,
    // Its own folder: a sign-in is remembered, and nothing is shared with the dashboard.
    _context: WebContext,
}

impl Player {
    /// Opens the window on the home page, or on a search whose top result then plays.
    pub fn open<T>(target: &EventLoopWindowTarget<T>, data_dir: &Path, query: Option<&str>) -> Option<Self> {
        let window = WindowBuilder::new()
            .with_title("YouTube Music · Sundive")
            .with_window_icon(crate::window_icon())
            .with_inner_size(LogicalSize::new(960.0, 640.0))
            .with_min_inner_size(LogicalSize::new(420.0, 420.0))
            .build(target)
            .ok()?;
        let mut context = WebContext::new(Some(data_dir.join("player")));
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(address(query))
            .with_autoplay(true)
            .with_initialization_script(PLAY_TOP_RESULT)
            .build(&window)
            .ok()?;
        window.set_focus();
        Some(Self { view, window, _context: context })
    }

    /// Brings the window back, searching first if a song was asked for.
    pub fn show(&self, query: Option<&str>) {
        if query.is_some() {
            let _ = self.view.load_url(&address(query));
        }
        self.window.set_visible(true);
        self.window.set_minimized(false);
        self.window.set_focus();
    }

    pub fn is(&self, window: tao::window::WindowId) -> bool {
        self.window.id() == window
    }

    /// Hides the window and reports whether it should be kept because music is playing.
    pub fn hide(&self, playing: impl Fn(bool) + Send + 'static) {
        self.window.set_visible(false);
        let _ = self.view.evaluate_script_with_callback(IS_PLAYING, move |result| playing(result == "true"));
    }

    pub fn hidden(&self) -> bool {
        !self.window.is_visible()
    }
}

fn address(query: Option<&str>) -> String {
    match query {
        None => HOME.to_string(),
        Some(query) => format!("{HOME}search?q={}&dayglass=play", encode(query)),
    }
}

/// Percent-encodes everything that could mean something in an address.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_stays_one_query_whatever_is_typed() {
        assert_eq!(address(None), HOME);
        assert_eq!(
            address(Some("AC/DC & Björk #1?")),
            "https://music.youtube.com/search?q=AC%2FDC%20%26%20Bj%C3%B6rk%20%231%3F&dayglass=play"
        );
    }
}
