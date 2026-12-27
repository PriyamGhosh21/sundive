//! The short cards the bar drops down: battery, full charge, Caps Lock, notifications and usage limits.
//! This module only decides what to show; the island draws it.

use crate::usage::{UsageWindow, reset_label};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    Amber,
    Mint,
    Coral,
    Cyan,
    Plain,
}

/// What a tap on the card opens.
#[derive(Debug, Clone, PartialEq)]
pub enum Open {
    Nothing,
    System,
    Usage,
    /// The app that sent a notification, by its Windows app id.
    App(String),
    Todos,
    Meeting,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub glyph: char,
    pub tint: Tint,
    pub title: String,
    pub detail: String,
    /// Drawn as a ring around the glyph.
    pub level: Option<f32>,
    pub open: Open,
    pub seconds: f32,
    /// A small card with a title only.
    pub small: bool,
}

pub fn caps_lock(on: bool) -> Alert {
    Alert {
        glyph: if on { '\u{E72E}' } else { '\u{E785}' },
        tint: if on { Tint::Mint } else { Tint::Plain },
        title: format!("Caps Lock {}", if on { "on" } else { "off" }),
        detail: String::new(),
        level: None,
        open: Open::Nothing,
        seconds: 1.8,
        small: true,
    }
}

pub fn notification(app: &str, app_id: &str, title: &str, body: &str) -> Alert {
    Alert {
        glyph: '\u{EA8F}',
        tint: Tint::Cyan,
        title: if title.is_empty() { app.to_string() } else { title.to_string() },
        detail: match (title.is_empty(), body.is_empty()) {
            (false, false) => format!("{app} · {body}"),
            (false, true) => app.to_string(),
            _ => body.to_string(),
        },
        level: None,
        open: if app_id.is_empty() { Open::Nothing } else { Open::App(app_id.to_string()) },
        seconds: 6.0,
        small: false,
    }
}

/// How a meeting's notes turned out. Like the page it opens, it is kept out of screen shares.
pub fn meeting(title: &str, detail: &str) -> Alert {
    Alert { glyph: '\u{E716}', tint: Tint::Mint, open: Open::Meeting, seconds: 10.0, title: title.into(), detail: detail.into(), ..reminder(&[]) }
}

/// Tasks whose time has come.
pub fn reminder(tasks: &[String]) -> Alert {
    let (title, detail) = match tasks {
        [one] => (one.clone(), "Due now".to_string()),
        many => (format!("{} tasks due now", many.len()), many.join(", ")),
    };
    Alert {
        glyph: '\u{EA8F}',
        tint: Tint::Amber,
        title,
        detail,
        level: None,
        open: Open::Todos,
        seconds: 20.0,
        small: false,
    }
}

/// What was just heard and put on the to-do list.
pub fn todos_added(lines: &[String]) -> Alert {
    let title = match lines.len() {
        1 => "Added to your list".to_string(),
        n => format!("Added {n} tasks"),
    };
    Alert { glyph: '\u{E9D5}', tint: Tint::Mint, seconds: 7.0, title, detail: lines.join(", "), ..reminder(&[]) }
}

/// How pressing the keyboard light button went: `Ok(on)`, or whether it failed after approval.
pub fn keyboard_light(result: Result<bool, bool>) -> Alert {
    let (on, title) = match result {
        Ok(on) => (on, format!("Keyboard light {}", if on { "on" } else { "off" })),
        Err(true) => (false, "Keyboard light not changed".to_string()),
        Err(false) => (false, "Keyboard light cancelled".to_string()),
    };
    Alert {
        glyph: '\u{E765}',
        tint: if on { Tint::Mint } else { Tint::Plain },
        title,
        detail: String::new(),
        level: None,
        open: Open::Nothing,
        seconds: 3.0,
        small: true,
    }
}

const LOW: [u8; 2] = [20, 10];

/// Remembers the last power reading, so only changes raise a card.
#[derive(Default)]
pub struct Power {
    last: Option<(u8, bool)>,
}

impl Power {
    /// `battery_cards` covers plugging and low charge; `full_card` the charged notice.
    pub fn read(&mut self, charge: u8, plugged: bool, battery_cards: bool, full_card: bool) -> Option<Alert> {
        let (before, was_plugged) = self.last.replace((charge, plugged))?;
        let card = |glyph, tint, title: String, detail: &str| Alert {
            glyph,
            tint,
            title,
            detail: detail.to_string(),
            level: Some(f32::from(charge) / 100.0),
            open: Open::System,
            seconds: 4.0,
            small: false,
        };
        if full_card && plugged && charge >= 100 && before < 100 {
            return Some(card('\u{E83F}', Tint::Mint, "Fully charged".into(), "You can unplug the charger"));
        }
        if !battery_cards {
            return None;
        }
        if plugged != was_plugged {
            return Some(if plugged {
                let detail = if charge >= 100 { "Already full" } else { "Power connected" };
                card('\u{E83E}', Tint::Mint, format!("Charging · {charge}%"), detail)
            } else {
                card('\u{E83F}', Tint::Amber, format!("On battery · {charge}%"), "Charger unplugged")
            });
        }
        if !plugged && LOW.iter().any(|&low| charge <= low && before > low) {
            return Some(card('\u{E850}', Tint::Coral, format!("Battery low · {charge}%"), "Plug in the charger"));
        }
        None
    }
}

const LIMITS: [u8; 2] = [95, 80];

/// A card when a usage window first passes 80% or 95%.
pub fn usage_crossing(name: &str, before: Option<&UsageWindow>, now: &UsageWindow) -> Option<Alert> {
    // A window that has since reset starts again from nothing.
    let old = before.filter(|b| b.resets_at == now.resets_at).map_or(0, |b| b.percent);
    LIMITS.iter().find(|&&limit| now.percent >= limit && old < limit)?;
    let mut detail = format!("{} limit {}", now.label, if now.percent >= 100 { "reached" } else { "almost reached" });
    match now.resets_at {
        Some(at) => detail.push_str(&format!(" · resets {}", reset_label(at))),
        None => detail.push_str(" · tap to view"),
    }
    Some(Alert {
        glyph: '\u{EC4A}',
        tint: if now.percent >= 95 { Tint::Coral } else { Tint::Amber },
        title: format!("{name} — {}% used", now.percent),
        detail,
        level: Some(f32::from(now.percent) / 100.0),
        open: Open::Usage,
        seconds: 8.0,
        small: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_cards_only_for_changes() {
        let mut p = Power::default();
        let title = |a: Option<Alert>| a.map(|a| a.title);
        assert_eq!(title(p.read(100, true, true, true)), None, "nothing at start-up");
        assert_eq!(title(p.read(100, true, true, true)), None);
        assert_eq!(title(p.read(99, false, true, true)), Some("On battery · 99%".into()));
        assert_eq!(title(p.read(21, false, true, true)), None);
        assert_eq!(title(p.read(19, false, true, true)), Some("Battery low · 19%".into()));
        assert_eq!(title(p.read(18, false, true, true)), None);
        assert_eq!(title(p.read(18, true, true, true)), Some("Charging · 18%".into()));
        assert_eq!(title(p.read(99, true, true, true)), None);
        assert_eq!(title(p.read(100, true, true, true)), Some("Fully charged".into()));
        assert_eq!(title(p.read(100, true, true, true)), None);
        assert_eq!(title(p.read(100, false, false, false)), None);
    }

    #[test]
    fn a_usage_limit_warns_once_per_step() {
        let w = |percent| UsageWindow { label: "5-hour".into(), percent, resets_at: Some(5_000) };
        assert!(usage_crossing("Claude", None, &w(50)).is_none());
        let first = usage_crossing("Claude", Some(&w(50)), &w(82)).unwrap();
        assert_eq!(first.title, "Claude — 82% used");
        assert!(usage_crossing("Claude", Some(&w(82)), &w(90)).is_none());
        assert_eq!(usage_crossing("Claude", Some(&w(90)), &w(96)).unwrap().tint, Tint::Coral);
        let next = UsageWindow { resets_at: Some(9_000), ..w(85) };
        assert!(usage_crossing("Claude", Some(&w(96)), &next).is_some(), "a new window warns again");
    }
}
