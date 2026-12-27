//! The full menu: a tab bar and one page at a time.

use chrono::{DateTime, Datelike, Days, Local, NaiveDate, TimeZone};

use super::{clips, files, home, meet, pointer, todos};
use super::scene::{
    AMBER, BORDER, CORAL, CREAM, CYAN, Color, Font, Hit, LABEL, LABEL2, MINT, Model, ON_AMBER, ON_CREAM, Page, Painter,
    Rect, SURFACE, SURFACE_HOVER, Shape, Toggle, Align, View, artwork, centre_of, dial_state, goal_fraction, horizon,
    task_row, toggle_look,
};
use crate::usage::reset_label;
use crate::agents::AgentCapsule;
use crate::feeds::Event;
use crate::media::MediaCmd;
use crate::model::{AgentState, NoiseKind, format_duration_short, format_local_hm};

pub(super) const CARD: Color = Color(1.0, 1.0, 1.0, 0.065);

pub const PAGES: [(Page, &str, char); 11] = [
    (Page::Home, "Home", '\u{E80F}'),
    (Page::Timer, "Timer", '\u{E916}'),
    (Page::Music, "Music", '\u{E8D6}'),
    (Page::Calendar, "Calendar", '\u{E787}'),
    (Page::Clipboard, "Clipboard", '\u{E77F}'),
    (Page::Files, "Files", '\u{E8B7}'),
    (Page::Todo, "To-do", '\u{E9D5}'),
    (Page::Meeting, "Meeting", '\u{E716}'),
    (Page::Pointer, "Pointer", '\u{E962}'),
    (Page::Agents, "AI agents", '\u{E99A}'),
    (Page::System, "System", '\u{E950}'),
];

pub(super) fn full(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    header(p, m, v, r);
    let area = Rect::new(r.x + 14.0, r.y + 54.0, r.w - 28.0, r.h - 68.0);
    match v.page {
        Page::Home => home::draw(p, m, v, area),
        Page::Timer => timer(p, m, v, area),
        Page::Music => music(p, m, area),
        Page::Calendar => calendar(p, m, v, area),
        Page::Clipboard => clips::draw(p, m, v, area),
        Page::Files => files::draw(p, m, v, area),
        Page::Todo => todos::page(p, m, v, area),
        Page::Meeting => meet::page(p, m, v, area),
        Page::Pointer => pointer::draw(p, m, v, area),
        Page::Agents => {
            let strip = usage(p, m, area);
            agents(p, m, Rect::new(area.x, area.y + strip, area.w, area.h - strip));
        }
        Page::System => system(p, m, area),
    }
}

/// The page's name, a row of tabs in the middle, and the panel's own buttons.
fn header(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    const STEP: f32 = 34.0;
    // The tabs are only glyphs, so the one under the pointer is named here.
    let named = PAGES
        .iter()
        .find(|(page, _, _)| p.hovered(&Hit::Menu(*page)))
        .or_else(|| PAGES.iter().find(|(page, _, _)| *page == v.page));
    let title = named.map_or("", |n| n.1);
    p.text(Rect::new(r.x + 20.0, r.y + 12.0, 150.0, 30.0), title, Font::Title, Align::Left, LABEL);

    let width = PAGES.len() as f32 * STEP + 6.0;
    let left = r.x + (r.w - width) / 2.0;
    p.fill(Rect::new(left, r.y + 10.0, width, 34.0), 17.0, CARD);
    let y = r.y + 27.0;
    for (i, (page, _, glyph)) in PAGES.into_iter().enumerate() {
        let x = left + 3.0 + STEP * (i as f32 + 0.5);
        let hit = Hit::Menu(page);
        let on = v.page == page;
        if on {
            p.dot(x, y, 15.0, LABEL);
        } else if p.hovered(&hit) {
            p.dot(x, y, 15.0, SURFACE_HOVER);
        }
        p.icon(x, y, glyph, Font::Icon, if on { ON_CREAM } else { LABEL2 });
        if page == Page::Files && !m.shelf.is_empty() {
            p.dot(x + 10.0, y - 10.0, 7.0, AMBER);
            let count = m.shelf.len().to_string();
            p.text(Rect::new(x + 1.0, y - 18.0, 18.0, 16.0), count, Font::Small, Align::Center, ON_AMBER);
        }
        p.control(Rect::new(x - STEP / 2.0 + 0.5, y - 15.0, STEP - 1.0, 30.0), 15.0, hit);
    }

    let pin = if v.pinned { '\u{E840}' } else { '\u{E718}' };
    let mut buttons = vec![(Hit::Collapse, '\u{E70E}', false), (Hit::SetUp, '\u{E713}', false), (Hit::Pin, pin, v.pinned)];
    if v.page == Page::Home {
        buttons.push((Hit::EditHome, '\u{E70F}', v.pages.editing));
    }
    for (i, (hit, glyph, on)) in buttons.into_iter().enumerate() {
        p.icon_button(r.x + r.w - 29.0 - i as f32 * 32.0, y, 14.0, hit, glyph, on, LABEL);
    }
}

pub(super) fn card(p: &mut Painter, rect: Rect, title: &str) {
    p.fill(rect, 18.0, CARD);
    p.text(Rect::new(rect.x + 12.0, rect.y + 8.0, rect.w - 24.0, 16.0), title, Font::Small, Align::Left, LABEL2);
}

/// Centred text across a rectangle's width, at `y`.
fn line_in(p: &mut Painter, rect: Rect, y: f32, text: impl Into<String>, font: Font, color: Color) {
    let height = match font {
        Font::Timer => 52.0,
        Font::Metric => 26.0,
        _ => 18.0,
    };
    p.text(Rect::new(rect.x + 8.0, y, rect.w - 16.0, height), text, font, Align::Center, color);
}

fn cloud(p: &mut Painter, x: f32, y: f32, k: f32) {
    let grey = Color::hex(0xc9ced8);
    p.dot(x - 4.5 * k, y + 1.0 * k, 4.0 * k, grey);
    p.dot(x + 0.5 * k, y - 2.0 * k, 5.5 * k, grey);
    p.dot(x + 5.5 * k, y + 1.5 * k, 3.5 * k, grey);
    p.fill(Rect::new(x - 4.5 * k, y + 1.0 * k, 10.0 * k, 4.0 * k), 1.0, grey);
}

fn sun(p: &mut Painter, x: f32, y: f32, k: f32) {
    p.dot(x, y, 4.2 * k, AMBER);
    for i in 0..8 {
        let a = (i as f32 * 45.0).to_radians();
        let (c, s) = (a.cos(), a.sin());
        p.line((x + 6.2 * k * c, y + 6.2 * k * s), (x + 8.0 * k * c, y + 8.0 * k * s), 1.4 * k, AMBER);
    }
}

/// A small drawing for a WMO weather code; `k` = 1 is about 16 px across.
pub(super) fn sky(p: &mut Painter, x: f32, y: f32, k: f32, code: u8) {
    match code {
        0 => sun(p, x, y, k),
        1 | 2 => {
            sun(p, x + 3.0 * k, y - 3.0 * k, k * 0.75);
            cloud(p, x - 1.0 * k, y + 2.0 * k, k * 0.85);
        }
        45 | 48 => {
            for i in 0..3 {
                let dy = (i as f32 - 1.0) * 4.5 * k;
                p.line((x - 7.0 * k, y + dy), (x + 7.0 * k, y + dy), 1.6 * k, LABEL2);
            }
        }
        51..=67 | 80..=82 => {
            cloud(p, x, y - 2.0 * k, k);
            for i in 0..3 {
                let dx = (i as f32 - 1.0) * 4.5 * k;
                p.line((x + dx, y + 5.5 * k), (x + dx - 1.5 * k, y + 8.5 * k), 1.4 * k, CYAN);
            }
        }
        71..=77 | 85 | 86 => {
            cloud(p, x, y - 2.0 * k, k);
            for i in 0..3 {
                p.dot(x + (i as f32 - 1.0) * 4.5 * k, y + 7.0 * k, 1.3 * k, LABEL);
            }
        }
        95..=99 => {
            cloud(p, x, y - 2.0 * k, k);
            p.scene.shapes.push(Shape::Triangle {
                points: [(x + 1.0 * k, y + 2.0 * k), (x - 3.0 * k, y + 8.0 * k), (x + 1.5 * k, y + 6.0 * k)],
                color: AMBER,
            });
        }
        _ => cloud(p, x, y, k),
    }
}

fn local(ts: i64) -> Option<DateTime<Local>> {
    Local.timestamp_opt(ts, 0).earliest()
}

/// The days an event covers; its end is exclusive.
pub(super) fn on_day(e: &Event, day: NaiveDate) -> bool {
    let (Some(first), Some(last)) = (local(e.start), local((e.end - 1).max(e.start))) else { return false };
    (first.date_naive()..=last.date_naive()).contains(&day)
}

/// "Now · 46 min left", "in 20 min", or the day it falls on.
pub(super) fn when(e: &Event, now: DateTime<Local>) -> String {
    let secs = e.start - now.timestamp();
    if secs <= 0 {
        let left = (e.end - now.timestamp() + 59) / 60;
        return format!("Now · {} left", format_duration_short(left.max(0) as u64 * 60));
    }
    let Some(start) = local(e.start) else { return String::new() };
    let days = (start.date_naive() - now.date_naive()).num_days();
    match days {
        0 => format!("in {}", format_duration_short((secs as u64 + 59) / 60 * 60)),
        1 => "Tomorrow".to_string(),
        _ => start.format("%a %-d %b").to_string(),
    }
}

pub(super) fn percent(used: u64, total: u64) -> u8 {
    if total == 0 { 0 } else { (used as f64 * 100.0 / total as f64).round().min(100.0) as u8 }
}

pub(super) fn gigabytes(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 30)
}

pub(super) fn rate(bytes: u64) -> String {
    if bytes >= 1 << 20 {
        format!("{:.1} MB/s", bytes as f64 / f64::from(1 << 20))
    } else {
        format!("{} KB/s", bytes / 1024)
    }
}

pub(super) fn ring(p: &mut Painter, x: f32, y: f32, r: f32, value: u8, color: Color) {
    p.arc(x, y, r, 0.0, 360.0, 4.0, SURFACE_HOVER);
    p.arc(x, y, r, -90.0, 360.0 * p.intro() * f32::from(value) / 100.0, 4.0, color);
    p.text(Rect::new(x - r, y - 9.0, r * 2.0, 18.0), format!("{value}%"), Font::Strong, Align::Center, LABEL);
}

fn sparkline(p: &mut Painter, r: Rect, history: &[u8]) {
    p.line((r.x, r.y + r.h), (r.x + r.w, r.y + r.h), 1.0, BORDER);
    let step = r.w / (crate::system::HISTORY - 1) as f32;
    // The newest reading sits at the right edge.
    let start = r.x + r.w - step * history.len().saturating_sub(1) as f32;
    let at = |i: usize, value: u8| (start + step * i as f32, r.y + r.h - r.h * f32::from(value) / 100.0);
    for (i, pair) in history.windows(2).enumerate() {
        p.line(at(i, pair[0]), at(i + 1, pair[1]), 1.6, Color::hex(0xb48cff));
    }
}

const MEMORY: Color = Color::hex(0xb48cff);

const SOUNDS: [(NoiseKind, &str); 4] =
    [(NoiseKind::Off, "Off"), (NoiseKind::Brown, "Brown"), (NoiseKind::Pink, "Pink"), (NoiseKind::Rain, "Rain")];

pub(super) fn slider(p: &mut Painter, track: Rect, level: f32, hit: Hit) {
    let level = level.clamp(0.0, 1.0) * p.intro();
    let y = track.y + track.h / 2.0;
    p.fill(Rect::new(track.x, y - 2.5, track.w, 5.0), 2.5, SURFACE_HOVER);
    p.fill(Rect::new(track.x, y - 2.5, track.w * level, 5.0), 2.5, CREAM);
    p.dot(track.x + track.w * level, y, 7.0, LABEL);
    p.control(track, 8.0, hit);
}

/// Focus-sound chips and their volume, left to right from `x`.
fn sounds(p: &mut Painter, m: &Model, x: f32, y: f32) {
    p.text(Rect::new(x, y, 90.0, 30.0), "Focus sound", Font::Label, Align::Left, LABEL2);
    let mut at = x + 94.0;
    for (kind, label) in SOUNDS {
        let on = m.settings.ambient_noise == kind;
        p.choice(Rect::new(at, y, 62.0, 30.0), label, Hit::Noise(kind), on);
        at += 68.0;
    }
    slider(p, Rect::new(at + 14.0, y, 150.0, 30.0), m.settings.ambient_volume, Hit::Volume);
}

fn timer(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    const K: f32 = 1.65;
    let cx = centre_of(area);
    let stage = area.y;
    line_in(p, area, stage, "Drag the sun, or scroll over the arc", Font::Small, LABEL2);
    let (time, fraction, lit) = dial_state(m, v);
    horizon(p, (cx - 160.0 * K, stage - 10.0), K, fraction, lit, 0.0);
    p.control(Rect::new(cx - 232.0, stage + 24.0, 464.0, 40.0), 20.0, Hit::Dial);
    line_in(p, area, stage + 70.0, time, Font::Timer, LABEL);
    task_row(p, m, v, Rect::new(cx - 130.0, stage + 130.0, 260.0, 22.0));

    let planned = m.session.as_ref().map_or(v.selected_minutes, |s| s.planned_secs / 60);
    for (i, minutes) in [15u32, 25, 50, 90].into_iter().enumerate() {
        let rect = Rect::new(cx - 125.0 + i as f32 * 64.0, stage + 166.0, 58.0, 28.0);
        p.choice(rect, &minutes.to_string(), Hit::Preset(minutes), planned == minutes);
    }
    let y = stage + 210.0;
    let cta = Rect::new(cx - 90.0, y, 180.0, 36.0);
    match &m.session {
        Some(s) => {
            p.chip(cta, if s.paused { "Resume" } else { "Pause" }, Hit::Cta, Some((AMBER, ON_AMBER)), LABEL);
            p.chip(Rect::new(cx + 100.0, y + 3.0, 80.0, 30.0), "Finish", Hit::Finish, None, LABEL);
        }
        None => {
            p.chip(cta, "Start focus", Hit::Cta, Some((CREAM, ON_CREAM)), LABEL);
            p.chip(Rect::new(cx + 100.0, y + 3.0, 96.0, 30.0), "Break 5 min", Hit::Break, None, LABEL);
        }
    }
    let today = format!("{} today · {}% of goal", format_duration_short(m.tracked_secs), m.goal_pct);
    p.text(Rect::new(area.x + 8.0, y + 3.0, 190.0, 30.0), today, Font::Small, Align::Left, LABEL2);
    p.arc(area.x + area.w - 26.0, y + 18.0, 12.0, 0.0, 360.0, 3.0, SURFACE_HOVER);
    p.arc(area.x + area.w - 26.0, y + 18.0, 12.0, -90.0, 360.0 * goal_fraction(m), 3.0, CREAM);
    sounds(p, m, area.x + 20.0, stage + 268.0);
}

fn clock(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn music(p: &mut Painter, m: &Model, area: Rect) {
    let x = area.x + 10.0;
    if let Some(media) = m.media() {
        artwork(p, media, Rect::new(x, area.y + 6.0, 150.0, 150.0), 16.0);
        let left = x + 176.0;
        let width = area.x + area.w - 10.0 - left;
        p.text(Rect::new(left, area.y + 16.0, width - 140.0, 22.0), media.title.clone(), Font::Title, Align::Left, LABEL);
        p.chip(Rect::new(left + width - 130.0, area.y + 12.0, 130.0, 28.0), "YouTube Music", Hit::MusicOpen, None, LABEL);
        p.text(Rect::new(left, area.y + 40.0, width, 18.0), media.artist.clone(), Font::Label, Align::Left, LABEL2);
        if media.duration_secs > 0 {
            let done = media.position_secs as f32 / media.duration_secs as f32;
            p.fill(Rect::new(left, area.y + 80.0, width, 5.0), 2.5, SURFACE_HOVER);
            p.fill(Rect::new(left, area.y + 80.0, width * done.clamp(0.0, 1.0), 5.0), 2.5, LABEL);
            p.text(Rect::new(left, area.y + 90.0, 80.0, 16.0), clock(media.position_secs), Font::Small, Align::Left, LABEL2);
            p.text(Rect::new(left + width - 80.0, area.y + 90.0, 80.0, 16.0), clock(media.duration_secs), Font::Small, Align::Right, LABEL2);
        }
        let (cx, y) = (left + width / 2.0, area.y + 134.0);
        for (dx, r, cmd, glyph) in [
            (-58.0, 18.0, MediaCmd::Previous, '\u{E892}'),
            (0.0, 22.0, MediaCmd::PlayPause, if media.playing { '\u{E769}' } else { '\u{E768}' }),
            (58.0, 18.0, MediaCmd::Next, '\u{E893}'),
        ] {
            p.icon_button(cx + dx, y, r, Hit::Media(cmd), glyph, false, LABEL);
        }
    } else {
        p.icon(centre_of(area), area.y + 40.0, '\u{E8D6}', Font::IconLarge, LABEL2);
        line_in(p, area, area.y + 66.0, "Nothing playing", Font::Title, LABEL);
        line_in(p, area, area.y + 92.0, "Play something in Spotify, a browser or any player and it shows here", Font::Small, LABEL2);
        p.chip(Rect::new(centre_of(area) - 75.0, area.y + 122.0, 150.0, 30.0), "Open YouTube Music", Hit::MusicOpen, None, LABEL);
    }

    p.line((x, area.y + 176.0), (area.x + area.w - 10.0, area.y + 176.0), 1.0, BORDER);
    let y = area.y + 206.0;
    let (glyph, _, on) = toggle_look(m, Toggle::Sound);
    p.icon_button(x + 16.0, y, 16.0, Hit::Toggle(Toggle::Sound), glyph, false, if on == Some(true) { LABEL } else { CORAL });
    p.text(Rect::new(x + 42.0, y - 15.0, 90.0, 30.0), "Volume", Font::Label, Align::Left, LABEL2);
    if let Some(volume) = m.system.volume {
        slider(p, Rect::new(x + 110.0, y - 15.0, area.w - 200.0, 30.0), volume, Hit::SystemVolume);
        let text = format!("{:.0}%", volume * 100.0);
        p.text(Rect::new(area.x + area.w - 70.0, y - 15.0, 60.0, 30.0), text, Font::Label, Align::Right, LABEL);
    } else {
        p.text(Rect::new(x + 110.0, y - 15.0, 300.0, 30.0), "No sound device", Font::Label, Align::Left, LABEL2);
    }
    sounds(p, m, x + 10.0, area.y + 250.0);
}

/// The first cell of a month grid: the Monday on or before the 1st.
pub(super) fn grid_start(month: NaiveDate) -> NaiveDate {
    month - Days::new(u64::from(month.weekday().num_days_from_monday()))
}

fn calendar(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    const CELL: f32 = 42.0;
    let x = area.x + 4.0;
    p.text(Rect::new(x + 4.0, area.y, 160.0, 28.0), v.month.format("%B %Y").to_string(), Font::Title, Align::Left, LABEL);
    p.icon_button(x + 182.0, area.y + 14.0, 13.0, Hit::Month(-1), '\u{E76B}', false, LABEL);
    p.icon_button(x + 212.0, area.y + 14.0, 13.0, Hit::Month(1), '\u{E76C}', false, LABEL);
    p.chip(Rect::new(x + 232.0, area.y + 1.0, 58.0, 26.0), "Today", Hit::MonthToday, None, LABEL);
    for (i, day) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].into_iter().enumerate() {
        p.text(Rect::new(x + i as f32 * CELL, area.y + 36.0, CELL, 18.0), day, Font::Small, Align::Center, LABEL2);
    }
    let today = m.now.date_naive();
    let first = grid_start(v.month);
    for i in 0..42u64 {
        let day = first + Days::new(i);
        let cx = x + (i % 7) as f32 * CELL + CELL / 2.0;
        let cy = area.y + 58.0 + (i / 7) as f32 * CELL + CELL / 2.0;
        let cell = Rect::new(cx - 19.0, cy - 19.0, 38.0, 38.0);
        let hit = Hit::Day(day);
        if day == today {
            p.fill(cell, 19.0, CREAM);
        } else if p.hovered(&hit) {
            p.fill(cell, 19.0, SURFACE_HOVER);
        }
        if day == v.day {
            p.scene.shapes.push(Shape::Stroke { rect: cell, radius: 19.0, color: AMBER, width: 1.5 });
        }
        let color = if day == today {
            ON_CREAM
        } else if day.month() == v.month.month() {
            LABEL
        } else {
            Color(1.0, 1.0, 1.0, 0.32)
        };
        p.text(Rect::new(cell.x, cy - 11.0, cell.w, 18.0), day.day().to_string(), Font::Label, Align::Center, color);
        if m.events.events.iter().any(|e| on_day(e, day)) {
            p.dot(cx, cy + 11.0, 2.2, if day == today { ON_CREAM } else { MINT });
        }
        p.control(cell, 19.0, hit);
    }

    let left = x + 7.0 * CELL + 20.0;
    let width = area.x + area.w - left;
    p.fill(Rect::new(left - 8.0, area.y, width + 8.0, area.h), 16.0, CARD);
    let heading = v.day.format("%A %-d %B").to_string();
    p.text(Rect::new(left + 6.0, area.y + 8.0, width - 12.0, 24.0), heading, Font::Title, Align::Left, LABEL);
    let note = if m.settings.calendar_url.is_empty() {
        Some("Add a calendar link in Settings to see your events")
    } else if m.events.failed && m.events.events.is_empty() {
        Some("Couldn't load the calendar. Check the link in Settings")
    } else {
        None
    };
    if let Some(note) = note {
        p.text(Rect::new(left + 6.0, area.y + 44.0, width - 12.0, 18.0), note, Font::Small, Align::Left, LABEL2);
        p.chip(Rect::new(left + 6.0, area.y + 72.0, 124.0, 30.0), "Add calendar", Hit::SetUp, None, LABEL);
        return;
    }
    let mut events: Vec<(usize, &Event)> = m.events.events.iter().enumerate().filter(|(_, e)| on_day(e, v.day)).collect();
    if events.is_empty() {
        p.text(Rect::new(left + 6.0, area.y + 44.0, width - 12.0, 18.0), "No events", Font::Label, Align::Left, LABEL2);
        return;
    }
    // On a full day, finished events give way to the ones still ahead.
    const ROWS: usize = 6;
    let past = events.iter().take_while(|(_, e)| !e.all_day && e.end <= m.now.timestamp()).count();
    events.drain(..past.min(events.len().saturating_sub(ROWS)));
    for (row, (index, e)) in events.iter().take(ROWS).enumerate() {
        let y = area.y + 42.0 + row as f32 * 45.0;
        let bar = if e.end <= m.now.timestamp() { SURFACE_HOVER } else { MINT };
        p.fill(Rect::new(left + 6.0, y + 5.0, 3.0, 32.0), 1.5, bar);
        let text_width = width - 24.0 - if e.join.is_some() { 62.0 } else { 0.0 };
        p.text(Rect::new(left + 16.0, y + 3.0, text_width, 19.0), e.title.clone(), Font::Strong, Align::Left, LABEL);
        let time = if e.all_day {
            "All day".to_string()
        } else {
            format!("{} – {}", format_local_hm(e.start), format_local_hm(e.end))
        };
        p.text(Rect::new(left + 16.0, y + 22.0, text_width, 16.0), time, Font::Small, Align::Left, LABEL2);
        if e.join.is_some() {
            p.chip(Rect::new(left + width - 60.0, y + 7.0, 52.0, 28.0), "Join", Hit::Join(*index), Some((MINT, ON_CREAM)), LABEL);
        }
    }
    if events.len() > ROWS {
        let more = format!("and {} more", events.len() - ROWS);
        p.text(Rect::new(left + 16.0, area.y + area.h - 8.0 - 16.0, 140.0, 16.0), more, Font::Small, Align::Left, LABEL2);
    }
}

pub(super) fn status_icon(p: &mut Painter, a: &AgentCapsule, x: f32, y: f32) {
    match a.state {
        AgentState::Working => {
            p.arc(x, y, 8.0, 0.0, 360.0, 2.6, SURFACE_HOVER);
            p.arc(x, y, 8.0, -90.0, if a.building { 250.0 } else { 110.0 }, 2.6, CYAN);
        }
        AgentState::Waiting => {
            p.arc(x, y, 8.0, 0.0, 360.0, 2.2, AMBER);
            p.dot(x, y, 3.4, AMBER);
        }
        AgentState::Done => {
            p.arc(x, y, 8.0, 0.0, 360.0, 2.2, MINT);
            p.line((x - 3.6, y + 0.2), (x - 1.0, y + 2.8), 1.8, MINT);
            p.line((x - 1.0, y + 2.8), (x + 3.8, y - 2.6), 1.8, MINT);
        }
    }
}

/// Usage limits and token counts along the top of the Agents page. Returns the height taken.
fn usage(p: &mut Painter, m: &Model, area: Rect) -> f32 {
    let width = (area.w - 30.0) / 4.0;
    let at = |i: usize| Rect::new(area.x + i as f32 * (width + 10.0), area.y, width, 92.0);
    let windows = m.usage.limits.iter().flat_map(|(name, list)| list.iter().map(move |w| (name, w)));
    let mut used = 0;
    for (name, w) in windows.take(3) {
        let r = at(used);
        card(p, r, &format!("{name} · {}", w.label));
        let color = match w.percent {
            95.. => CORAL,
            80.. => AMBER,
            _ => CYAN,
        };
        p.text(Rect::new(r.x + 12.0, r.y + 28.0, r.w - 24.0, 26.0), format!("{}%", w.percent), Font::Metric, Align::Left, LABEL);
        p.fill(Rect::new(r.x + 12.0, r.y + 60.0, r.w - 24.0, 5.0), 2.5, SURFACE_HOVER);
        p.fill(Rect::new(r.x + 12.0, r.y + 60.0, (r.w - 24.0) * f32::from(w.percent) / 100.0, 5.0), 2.5, color);
        let reset = w.resets_at.map(|at| format!("resets {}", reset_label(at))).unwrap_or_default();
        p.text(Rect::new(r.x + 12.0, r.y + 69.0, r.w - 24.0, 16.0), reset, Font::Small, Align::Left, LABEL2);
        used += 1;
    }
    let tokens = at(used);
    card(p, tokens, "Claude tokens · last 5 h");
    match &m.usage.tokens {
        Some(t) => {
            p.text(Rect::new(tokens.x + 12.0, tokens.y + 28.0, tokens.w - 24.0, 26.0), count(t.input + t.output), Font::Metric, Align::Left, LABEL);
            let split = format!("{} in · {} out", count(t.input), count(t.output));
            p.text(Rect::new(tokens.x + 12.0, tokens.y + 58.0, tokens.w - 24.0, 16.0), split, Font::Small, Align::Left, LABEL2);
            let cached = format!("{} read from cache", count(t.cached));
            p.text(Rect::new(tokens.x + 12.0, tokens.y + 73.0, tokens.w - 24.0, 16.0), cached, Font::Small, Align::Left, LABEL2);
        }
        None => p.text(Rect::new(tokens.x + 12.0, tokens.y + 34.0, tokens.w - 24.0, 18.0), "None counted yet", Font::Small, Align::Left, LABEL2),
    }
    if used == 0 {
        let x = area.x + width + 22.0;
        p.text(Rect::new(x, area.y + 28.0, area.w - width - 30.0, 18.0), "Usage limits show here once a tool reports them", Font::Label, Align::Left, LABEL);
        p.text(Rect::new(x, area.y + 50.0, area.w - width - 30.0, 18.0), "For Claude Code in a terminal, set its status line to: sundive usage --statusline", Font::Small, Align::Left, LABEL2);
    }
    102.0
}

pub(super) fn count(n: u64) -> String {
    match n {
        1_000_000.. => format!("{:.1}M", n as f64 / 1e6),
        1_000.. => format!("{:.0}K", n as f64 / 1e3),
        _ => n.to_string(),
    }
}

fn agents(p: &mut Painter, m: &Model, area: Rect) {
    const ROWS: usize = 3;
    let agents = m.agents();
    if agents.is_empty() {
        p.icon(centre_of(area), area.y + 70.0, '\u{E99A}', Font::IconLarge, LABEL2);
        line_in(p, area, area.y + 96.0, "No agents are working right now", Font::Title, LABEL);
        line_in(p, area, area.y + 122.0, "Claude sessions report here through hooks; builds are spotted automatically", Font::Small, LABEL2);
        return;
    }
    for (i, a) in agents.iter().take(ROWS).enumerate() {
        let row = Rect::new(area.x, area.y + i as f32 * 58.0, area.w, 52.0);
        p.fill(row, 14.0, CARD);
        status_icon(p, a, row.x + 26.0, row.y + 26.0);
        let title = super::scene::agent_title(a);
        p.text(Rect::new(row.x + 48.0, row.y + 7.0, 360.0, 19.0), title, Font::Strong, Align::Left, LABEL);
        p.text(Rect::new(row.x + 48.0, row.y + 27.0, 390.0, 18.0), a.detail.clone(), Font::Small, Align::Left, LABEL2);
        let color = match a.state {
            AgentState::Working => CYAN,
            AgentState::Waiting => AMBER,
            AgentState::Done => MINT,
        };
        p.text(Rect::new(row.x + row.w - 220.0, row.y + 7.0, 110.0, 19.0), a.label.clone(), Font::Strong, Align::Right, color);
        let age = (m.now.timestamp() - a.since).max(0) as u64;
        let since = if age < 60 { "just now".to_string() } else { format!("for {}", format_duration_short(age)) };
        p.text(Rect::new(row.x + row.w - 220.0, row.y + 27.0, 110.0, 18.0), since, Font::Small, Align::Right, LABEL2);
        p.chip(Rect::new(row.x + row.w - 92.0, row.y + 11.0, 80.0, 30.0), "Dismiss", Hit::Dismiss(a.id.clone()), None, LABEL);
    }
    if agents.len() > ROWS {
        let more = format!("and {} more", agents.len() - ROWS);
        line_in(p, area, area.y + ROWS as f32 * 58.0, more, Font::Small, LABEL2);
    }
}

fn system(p: &mut Painter, m: &Model, area: Rect) {
    let s = &m.system;
    let width = (area.w - 30.0) / 4.0;
    let at = |i: f32| Rect::new(area.x + i * (width + 10.0), area.y, width, 150.0);

    let cpu = at(0.0);
    card(p, cpu, "Processor");
    line_in(p, cpu, cpu.y + 30.0, format!("{}%", s.cpu), Font::Metric, LABEL);
    sparkline(p, Rect::new(cpu.x + 14.0, cpu.y + 72.0, cpu.w - 28.0, 58.0), &s.cpu_history);

    let memory = at(1.0);
    card(p, memory, "Memory");
    ring(p, centre_of(memory), memory.y + 68.0, 34.0, percent(s.mem_used, s.mem_total), MEMORY);
    line_in(p, memory, memory.y + 118.0, format!("{:.1} of {:.0} GB", gigabytes(s.mem_used), gigabytes(s.mem_total)), Font::Small, LABEL2);

    let disk = at(2.0);
    card(p, disk, "Disk C:");
    ring(p, centre_of(disk), disk.y + 68.0, 34.0, percent(s.disk_total.saturating_sub(s.disk_free), s.disk_total), CYAN);
    line_in(p, disk, disk.y + 118.0, format!("{:.0} GB free", gigabytes(s.disk_free)), Font::Small, LABEL2);

    let other = at(3.0);
    card(p, other, "Network and power");
    let mut y = other.y + 34.0;
    let mut row = |p: &mut Painter, name: &str, value: String| {
        p.text(Rect::new(other.x + 12.0, y, 60.0, 18.0), name, Font::Small, Align::Left, LABEL2);
        p.text(Rect::new(other.x + 50.0, y, other.w - 62.0, 18.0), value, Font::Small, Align::Right, LABEL);
        y += 22.0;
    };
    row(p, "Down", rate(s.net_down));
    row(p, "Up", rate(s.net_up));
    match s.battery {
        Some((charge, plugged)) => row(p, "Battery", format!("{charge}%{}", if plugged { " ⚡" } else { "" })),
        None => row(p, "Power", "Mains".to_string()),
    }
    let hours = s.uptime_secs / 3600;
    let uptime = if hours >= 48 { format!("{}d {}h", hours / 24, hours % 24) } else { format_duration_short(s.uptime_secs) };
    row(p, "Uptime", uptime);

    let toggle = |t: Toggle| {
        let (glyph, name, on) = toggle_look(m, t);
        let state = match on {
            Some(true) => "On",
            Some(false) => "Off",
            None => "Unavailable",
        };
        (glyph, name, state, on == Some(true), Hit::Toggle(t))
    };
    let tiles = [
        toggle(Toggle::Wifi),
        toggle(Toggle::Bluetooth),
        toggle(Toggle::Sound),
        toggle(Toggle::Mic),
        toggle(Toggle::Awake),
        ('\u{E708}', "Do not disturb", "Open settings", false, Hit::Quiet),
        ('\u{E722}', "Screenshot", "Snip the screen", false, Hit::Screenshot),
        ('\u{E72E}', "Lock", "Lock this PC", false, Hit::Lock),
        ('\u{E790}', "Liquid Glass", if m.settings.liquid_glass { "On" } else { "Off" }, m.settings.liquid_glass, Hit::Glass),
        ('\u{E765}', "Keyboard light", if s.keyboard_light { "Asks first" } else { "Unavailable" }, false, Hit::KeyboardLight),
    ];
    for (i, (glyph, name, state, on, hit)) in tiles.into_iter().enumerate() {
        let narrow = (area.w - 40.0) / 5.0;
        let tile = Rect::new(area.x + (i % 5) as f32 * (narrow + 10.0), area.y + 162.0 + (i / 5) as f32 * 82.0, narrow, 74.0);
        // The tab bar also offers these two, so the tiles need their own identity.
        let hit = match hit {
            Hit::Screenshot => Hit::ScreenshotTile,
            Hit::Lock => Hit::LockTile,
            other => other,
        };
        let fill = match (on, p.hovered(&hit)) {
            (true, false) => CREAM,
            (true, true) => CREAM.alpha(0.86),
            (false, false) => SURFACE,
            (false, true) => SURFACE_HOVER,
        };
        p.fill(tile, 16.0, fill);
        let (ink, faint) = if on { (ON_CREAM, ON_CREAM) } else { (LABEL, LABEL2) };
        p.icon(tile.x + tile.w / 2.0, tile.y + 20.0, glyph, Font::IconLarge, ink);
        p.text(Rect::new(tile.x + 4.0, tile.y + 34.0, tile.w - 8.0, 19.0), name, Font::Strong, Align::Center, ink);
        p.text(Rect::new(tile.x + 4.0, tile.y + 52.0, tile.w - 8.0, 18.0), state, Font::Small, Align::Center, faint);
        p.control(tile, 16.0, hit);
    }
}

/// A filled-in model for tests and screenshots.
#[cfg(test)]
pub fn sample() -> Model {
    use std::sync::Arc;

    use crate::feeds::{CalendarState, Forecast, Weather, WeatherState};
    use crate::media::MediaInfo;
    use crate::system::SystemInfo;

    let mut m = super::scene::sample::model();
    let now = m.now.timestamp();
    let event = |title: &str, start: i64, mins: i64, join: bool| Event {
        title: title.into(),
        start: now + start * 60,
        end: now + (start + mins) * 60,
        all_day: false,
        join: join.then(|| "https://meet.google.com/abc".to_string()),
    };
    m.media = Some(MediaInfo { title: "Midnight City".into(), artist: "M83".into(), playing: true, on_bar: true, position_secs: 74, duration_secs: 243, art: None, art_id: 0 });
    m.settings.weather_city = "Kolkata".into();
    m.settings.calendar_url = "calendar.ics".into();
    let hour = |label: &str, temp, code| Forecast { label: label.into(), temp, low: None, code };
    let day = |label: &str, temp, low, code| Forecast { label: label.into(), temp, low: Some(low), code };
    m.weather = Arc::new(WeatherState {
        failed: false,
        data: Some(Weather {
            city: "Kolkata".into(), temp: 24, code: 2, high: 27, low: 16,
            hours: vec![hour("3 PM", 25, 0), hour("4 PM", 24, 3), hour("5 PM", 22, 61), hour("6 PM", 21, 95)],
            days: vec![day("Sat", 27, 16, 0), day("Sun", 26, 17, 45), day("Mon", 25, 15, 63), day("Tue", 24, 14, 73)],
        }),
    });
    m.events = Arc::new(CalendarState {
        failed: false,
        events: vec![event("Design review", -14, 60, true), event("1:1 with Sam", 45, 30, true), event("Ship the menu", 180, 45, false), event("Dinner", 1700, 90, false)],
    });
    m.system = Arc::new(SystemInfo {
        wifi: Some(true), bluetooth: Some(false), muted: Some(false), volume: Some(0.42), mic_muted: Some(true), keep_awake: false, keyboard_light: true,
        cpu: 37, cpu_history: (0..48u32).map(|i| (30 + (i * 17) % 45) as u8).collect(),
        mem_used: 9 << 30, mem_total: 16 << 30, disk_free: 212 << 30, disk_total: 512 << 30,
        battery: Some((81, true)), net_down: 1_400_000, net_up: 52_000, uptime_secs: 93_600,
    });
    let copy = |text: &str, ago: i64| crate::clipboard::Item::text(text, now - ago);
    m.clipboard = Arc::new(vec![
        copy("cargo build --release", 40),
        copy("https://open-meteo.com/en/docs", 250),
        copy("The quick brown fox\n    jumps over the lazy dog", 900),
        copy("#FF8A5B", 4000),
        copy("fn main() {\n    println!(\"Sundive\");\n}", 9000),
    ]);
    let entry = |name: &str, folder: bool, size: u64| crate::shelf::Entry {
        path: format!(r"C:\Users\me\{name}"),
        name: name.into(),
        folder,
        missing: false,
        size,
        thumb: None,
    };
    m.shelf = Arc::new(vec![
        entry("Launch plan.pdf", false, 2_516_582),
        entry("Screenshots", true, 0),
        entry("logo-final.png", false, 184_320),
        entry("notes.txt", false, 912),
        entry("demo.mp4", false, 14_680_064),
    ]);
    m.agents = vec![
        AgentCapsule { id: "claude/a".into(), name: "Claude".into(), project: "Windows Dynamic island".into(), state: AgentState::Waiting, building: false, label: "Needs you".into(), detail: "Waiting for your input".into(), since: now - 40 },
        AgentCapsule { id: "claude/b".into(), name: "Claude".into(), project: "website".into(), state: AgentState::Working, building: true, label: "Building".into(), detail: "npm build".into(), since: now - 200 },
        AgentCapsule { id: "codex/".into(), name: "Codex".into(), project: String::new(), state: AgentState::Done, building: false, label: "Done".into(), detail: "Finished".into(), since: now - 5 },
    ];
    m.session = None;
    m
}
