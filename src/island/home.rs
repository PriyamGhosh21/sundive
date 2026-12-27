//! The full menu's Home page: a grid of widgets, chosen by the user.

use super::menu::{CARD, percent, ring, sky, status_icon, when};
use super::scene::{
    AMBER, Align, BORDER, CORAL, CREAM, CYAN, Color, Font, Hit, LABEL, LABEL2, MINT, Model, ON_CREAM, Painter, Rect,
    SURFACE, SURFACE_HOVER, Shape, Switch, Toggle, View, Widget, artwork, centre_of, dial_state, picture, short,
    toggle_look,
};
use crate::clipboard::Content;
use crate::feeds::{Event, condition};
use crate::media::MediaCmd;
use crate::model::{AgentState, format_duration_short, format_local_hm};

const COLUMNS: usize = 4;
const ROWS: usize = 2;
const GAP: f32 = 10.0;
const HEIGHT: f32 = 320.0;
/// The picker under the grid while widgets are being chosen.
pub(super) const TRAY: f32 = 104.0;

/// The widgets on the page, in order and each once.
pub(super) fn chosen(m: &Model) -> Vec<Widget> {
    let mut out: Vec<Widget> = Vec::new();
    for widget in m.settings.home_widgets.iter().filter_map(|k| Widget::from_key(k)) {
        if !out.contains(&widget) {
            out.push(widget);
        }
    }
    out
}

/// Where each widget goes: the first gap wide enough, row by row. Ones with no room are left out.
pub(super) fn arrange(list: &[Widget]) -> Vec<(Widget, usize, usize)> {
    pack(list, COLUMNS, ROWS, Widget::columns)
}

/// First fit into a grid of `columns` by `rows`, each widget one row tall.
pub(super) fn pack(
    list: &[Widget],
    columns: usize,
    rows: usize,
    width: fn(Widget) -> usize,
) -> Vec<(Widget, usize, usize)> {
    let mut taken = vec![false; columns * rows];
    let mut out = Vec::new();
    for &widget in list {
        let wide = width(widget);
        let place = (0..rows)
            .flat_map(|row| (0..=columns - wide).map(move |column| (column, row)))
            .find(|&(column, row)| (column..column + wide).all(|c| !taken[row * columns + c]));
        if let Some((column, row)) = place {
            (column..column + wide).for_each(|c| taken[row * columns + c] = true);
            out.push((widget, column, row));
        }
    }
    out
}

/// Whether `more` would find room beside what is already there.
pub(super) fn fits(list: &[Widget], more: Widget) -> bool {
    let mut with = list.to_vec();
    with.push(more);
    arrange(&with).iter().any(|(w, _, _)| *w == more)
}

/// The list with `widget` one place earlier, or further if that is what keeps everything on the page.
pub(super) fn moved_earlier(list: &[Widget], widget: Widget, fits: impl Fn(&[Widget]) -> bool) -> Vec<Widget> {
    let Some(at) = list.iter().position(|w| *w == widget) else { return list.to_vec() };
    for to in (0..at).rev() {
        let mut next = list.to_vec();
        next.remove(at);
        next.insert(to, widget);
        if fits(&next) {
            return next;
        }
    }
    list.to_vec()
}

pub(super) fn draw(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    let cell = (area.w - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32;
    let tall = (HEIGHT - GAP * (ROWS - 1) as f32) / ROWS as f32;
    let placed = arrange(&chosen(m));
    // One with no room is offered again in the tray.
    let list: Vec<Widget> = placed.iter().map(|p| p.0).collect();
    let editing = v.pages.editing;
    for (i, (widget, column, row)) in placed.into_iter().enumerate() {
        let wide = widget.columns() as f32;
        let r = Rect::new(
            area.x + column as f32 * (cell + GAP),
            area.y + row as f32 * (tall + GAP),
            cell * wide + GAP * (wide - 1.0),
            tall,
        );
        let (drawn, hits) = (p.scene.shapes.len(), p.scene.hits.len());
        p.fill(r, 18.0, CARD);
        match widget {
            Widget::Music => music(p, m, r),
            Widget::Weather => weather(p, m, r),
            Widget::Today => today(p, m, r),
            Widget::Focus => focus(p, m, v, r),
            Widget::System => system(p, m, r),
            Widget::Clock => clock(p, m, r),
            Widget::Clipboard => clipboard(p, m, v, r),
            Widget::Controls => controls(p, m, r),
            Widget::Agents => agents(p, m, r),
            Widget::Files => files(p, m, r),
            Widget::Todo => super::todos::block(p, m, r),
        }
        if editing {
            // While choosing, a widget's own controls are out of the way.
            p.scene.hits.truncate(hits);
            p.fill(r, 18.0, Color(0.02, 0.02, 0.03, 0.9));
            p.scene.shapes.push(Shape::Stroke { rect: r, radius: 18.0, color: BORDER, width: 1.2 });
            p.text(Rect::new(r.x, r.y + r.h / 2.0 - 10.0, r.w, 20.0), widget.title(), Font::Title, Align::Center, LABEL);
            remove_button(p, r.x + r.w - 18.0, r.y + 18.0, widget);
            if i > 0 {
                p.icon_button(r.x + 18.0, r.y + 18.0, 12.0, Hit::MoveWidget(widget), '\u{E76B}', false, LABEL);
            }
        }
        p.rise(drawn, i as f32 * 0.03);
    }
    if list.is_empty() && !editing {
        p.text(Rect::new(area.x, area.y + 130.0, area.w, 24.0), "Your Home page is empty", Font::Title, Align::Center, LABEL);
        p.chip(Rect::new(centre_of(area) - 70.0, area.y + 166.0, 140.0, 30.0), "Add widgets", Hit::EditHome, None, LABEL);
    }
    if editing {
        tray(p, m, Rect::new(area.x, area.y + HEIGHT + 8.0, area.w, TRAY - 8.0), &list);
    }
}

fn remove_button(p: &mut Painter, x: f32, y: f32, widget: Widget) {
    let hit = Hit::RemoveWidget(widget);
    p.dot(x, y, 12.0, if p.hovered(&hit) { CORAL.alpha(0.82) } else { CORAL });
    p.line((x - 5.0, y), (x + 5.0, y), 2.2, ON_CREAM);
    p.control(Rect::new(x - 12.0, y - 12.0, 24.0, 24.0), 12.0, hit);
}

/// The widgets not on the page, the switch for opening here, and Done.
fn tray(p: &mut Painter, m: &Model, r: Rect, list: &[Widget]) {
    let right = r.x + r.w;
    let note = "Remove with −, move forward with ‹";
    p.text(Rect::new(r.x + 4.0, r.y, 260.0, 28.0), note, Font::Small, Align::Left, LABEL2);
    p.choice(Rect::new(right - 260.0, r.y, 180.0, 28.0), "Open the island here", Hit::OpenHome, m.settings.open_home);
    p.chip(Rect::new(right - 70.0, r.y, 70.0, 28.0), "Done", Hit::EditHome, Some((CREAM, ON_CREAM)), LABEL);

    let spare: Vec<Widget> = Widget::ALL.into_iter().filter(|w| !list.contains(w)).collect();
    if spare.is_empty() {
        p.text(Rect::new(r.x, r.y + 36.0, r.w, 28.0), "Every widget is on the page", Font::Label, Align::Center, LABEL2);
    }
    let width = (r.w - 24.0) / 5.0;
    for (i, widget) in spare.into_iter().enumerate() {
        let rect = Rect::new(r.x + (i % 5) as f32 * (width + 6.0), r.y + 36.0 + (i / 5) as f32 * 32.0, width, 28.0);
        if fits(list, widget) {
            p.chip(rect, &format!("+  {}", widget.title()), Hit::AddWidget(widget), None, LABEL);
        } else {
            // No room until something wider is taken off.
            p.scene.shapes.push(Shape::Stroke { rect, radius: 14.0, color: SURFACE, width: 1.0 });
            p.text(rect, format!("{} · no room", widget.title()), Font::Small, Align::Center, LABEL2.alpha(0.45));
        }
    }
}

fn head(p: &mut Painter, r: Rect, title: impl Into<String>) {
    p.text(Rect::new(r.x + 14.0, r.y + 9.0, r.w - 28.0, 16.0), title, Font::Small, Align::Left, LABEL2);
}

/// A centred line saying there is nothing to show, with a button under it.
fn nothing(p: &mut Painter, r: Rect, note: &str, button: Option<(&str, Hit)>) {
    let y = r.y + if button.is_some() { 52.0 } else { 68.0 };
    p.text(Rect::new(r.x + 8.0, y, r.w - 16.0, 18.0), note, Font::Label, Align::Center, LABEL2);
    if let Some((label, hit)) = button {
        let width = (r.w - 32.0).min(130.0);
        p.chip(Rect::new(centre_of(r) - width / 2.0, r.y + 88.0, width, 28.0), label, hit, None, LABEL);
    }
}

fn music(p: &mut Painter, m: &Model, r: Rect) {
    let Some(media) = m.media() else {
        head(p, r, "Music");
        return nothing(p, r, "Nothing playing", Some(("YouTube Music", Hit::MusicOpen)));
    };
    artwork(p, media, Rect::new(r.x + 12.0, r.y + 12.0, 72.0, 72.0), 14.0);
    let left = r.x + 96.0;
    let width = r.w - 108.0;
    p.text(Rect::new(left, r.y + 24.0, width, 22.0), media.title.clone(), Font::Title, Align::Left, LABEL);
    p.text(Rect::new(left, r.y + 48.0, width, 18.0), media.artist.clone(), Font::Label, Align::Left, LABEL2);
    if media.duration_secs > 0 {
        let done = (media.position_secs as f32 / media.duration_secs as f32).clamp(0.0, 1.0);
        let time = |secs: u32| format!("{}:{:02}", secs / 60, secs % 60);
        let track = Rect::new(r.x + 14.0, r.y + 96.0, r.w - 28.0, 4.0);
        p.fill(track, 2.0, SURFACE_HOVER);
        p.fill(Rect::new(track.x, track.y, track.w * done * p.intro(), track.h), 2.0, LABEL);
        p.text(Rect::new(track.x, r.y + 104.0, 60.0, 16.0), time(media.position_secs), Font::Small, Align::Left, LABEL2);
        let left = format!("-{}", time(media.duration_secs.saturating_sub(media.position_secs)));
        p.text(Rect::new(track.x + track.w - 60.0, r.y + 104.0, 60.0, 16.0), left, Font::Small, Align::Right, LABEL2);
    }
    let (cx, y) = (centre_of(r), r.y + 130.0);
    p.icon_button(cx - 46.0, y, 14.0, Hit::Media(MediaCmd::Previous), '\u{E892}', false, LABEL);
    let glyph = if media.playing { '\u{E769}' } else { '\u{E768}' };
    p.icon_button(cx, y, 18.0, Hit::Media(MediaCmd::PlayPause), glyph, true, LABEL);
    p.icon_button(cx + 46.0, y, 14.0, Hit::Media(MediaCmd::Next), '\u{E893}', false, LABEL);
}

fn weather(p: &mut Painter, m: &Model, r: Rect) {
    let Some(w) = &m.weather.data else {
        head(p, r, "Weather");
        let note = if m.settings.weather_city.is_empty() {
            "No city set"
        } else if m.weather.failed {
            "Couldn't reach it"
        } else {
            "Loading…"
        };
        let button = (m.settings.weather_city.is_empty() || m.weather.failed).then_some(("Set city", Hit::SetUp));
        return nothing(p, r, note, button);
    };
    head(p, r, w.city.clone());
    p.text(Rect::new(r.x + 14.0, r.y + 26.0, 96.0, 48.0), format!("{}°", w.temp), Font::Timer, Align::Left, LABEL);
    sky(p, r.x + r.w - 32.0, r.y + 50.0, 1.8, w.code);
    let line = |y: f32| Rect::new(r.x + 14.0, y, r.w - 28.0, 18.0);
    p.text(line(r.y + 78.0), condition(w.code), Font::Strong, Align::Left, LABEL);
    p.text(line(r.y + 98.0), format!("High {}°   Low {}°", w.high, w.low), Font::Small, Align::Left, LABEL2);
    let column = (r.w - 16.0) / 3.0;
    for (i, hour) in w.hours.iter().take(3).enumerate() {
        let x = r.x + 8.0 + column * i as f32;
        p.text(Rect::new(x, r.y + 119.0, column, 15.0), hour.label.clone(), Font::Small, Align::Center, LABEL2);
        p.text(Rect::new(x, r.y + 134.0, column, 15.0), format!("{}°", hour.temp), Font::Label, Align::Center, LABEL);
    }
}

fn today(p: &mut Painter, m: &Model, r: Rect) {
    head(p, r, m.now.format("%A %-d %b").to_string());
    if m.settings.calendar_url.is_empty() {
        return nothing(p, r, "No calendar yet", Some(("Add calendar", Hit::SetUp)));
    }
    if m.events.failed && m.events.events.is_empty() {
        return nothing(p, r, "Couldn't load it", Some(("Check the link", Hit::SetUp)));
    }
    let now = m.now.timestamp();
    let mut upcoming = m.events.events.iter().enumerate().filter(|(_, e)| !e.all_day && e.end > now);
    let Some((index, first)) = upcoming.next() else {
        return nothing(p, r, "Nothing coming up", None);
    };
    let line = |y: f32| Rect::new(r.x + 14.0, r.y + y, r.w - 28.0, 18.0);
    let current = first.start <= now;
    p.text(line(32.0), when(first, m.now), Font::Small, Align::Left, if current { AMBER } else { MINT });
    p.text(line(51.0), first.title.clone(), Font::Strong, Align::Left, LABEL);
    let range = format!("{} – {}", format_local_hm(first.start), format_local_hm(first.end));
    p.text(line(69.0), range, Font::Small, Align::Left, LABEL2);
    let next: Option<(usize, &Event)> = upcoming.next();
    if first.join.is_some() {
        let rect = Rect::new(r.x + 14.0, r.y + 93.0, r.w - 28.0, 28.0);
        p.chip(rect, "Join", Hit::Join(index), Some((MINT, ON_CREAM)), LABEL);
    }
    if let Some((_, e)) = next {
        let y = if first.join.is_some() { 130.0 } else { 100.0 };
        p.line((r.x + 14.0, r.y + y - 3.0), (r.x + r.w - 14.0, r.y + y - 3.0), 1.0, SURFACE_HOVER);
        if first.join.is_none() {
            p.text(line(y + 2.0), format_local_hm(e.start), Font::Small, Align::Left, LABEL2);
            p.text(line(y + 20.0), e.title.clone(), Font::Label, Align::Left, LABEL);
        } else {
            p.text(line(y), format!("{} · {}", format_local_hm(e.start), e.title), Font::Small, Align::Left, LABEL2);
        }
    }
}

fn focus(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    head(p, r, "Focus");
    let (time, fraction, _) = dial_state(m, v);
    p.text(Rect::new(r.x + 14.0, r.y + 26.0, r.w - 20.0, 48.0), time, Font::Timer, Align::Left, LABEL);
    let task = m.session.as_ref().map_or_else(|| m.settings.last_task.clone(), |s| s.task.clone());
    p.text(Rect::new(r.x + 14.0, r.y + 76.0, r.w - 28.0, 18.0), task, Font::Small, Align::Left, LABEL2);
    let track = Rect::new(r.x + 14.0, r.y + 98.0, r.w - 28.0, 4.0);
    p.fill(track, 2.0, SURFACE_HOVER);
    p.fill(Rect::new(track.x, track.y, track.w * fraction * p.intro(), track.h), 2.0, AMBER);
    let (x, y) = (r.x + r.w - 30.0, r.y + 128.0);
    let running = m.session.as_ref().is_some_and(|s| !s.paused);
    p.icon_button(x, y, 17.0, Hit::Cta, if running { '\u{E769}' } else { '\u{E768}' }, true, LABEL);
    if m.session.is_some() {
        p.icon_button(x - 40.0, y, 14.0, Hit::Finish, '\u{E71A}', false, LABEL);
    }
    // A running session has a second button, which leaves less room.
    let tracked = format_duration_short(m.tracked_secs);
    let (today, width) = if m.session.is_some() { (tracked, 62.0) } else { (format!("{tracked} today"), 96.0) };
    p.text(Rect::new(r.x + 14.0, r.y + 119.0, width, 18.0), today, Font::Small, Align::Left, LABEL2);
}

fn system(p: &mut Painter, m: &Model, r: Rect) {
    head(p, r, "System");
    let s = &m.system;
    let dials = [(s.cpu, AMBER, "CPU"), (percent(s.mem_used, s.mem_total), Color::hex(0xb48cff), "Memory")];
    for (i, (value, color, label)) in dials.into_iter().enumerate() {
        let x = r.x + r.w * (0.27 + 0.46 * i as f32);
        ring(p, x, r.y + 64.0, 28.0, value, color);
        p.text(Rect::new(x - 35.0, r.y + 98.0, 70.0, 16.0), label, Font::Small, Align::Center, LABEL2);
    }
    let line = match s.battery {
        Some((charge, plugged)) => format!("Battery {charge}%{}", if plugged { " · plugged in" } else { "" }),
        None => format!("Running {}", format_duration_short(s.uptime_secs)),
    };
    p.text(Rect::new(r.x + 8.0, r.y + 126.0, r.w - 16.0, 18.0), line, Font::Label, Align::Center, LABEL);
}

fn clock(p: &mut Painter, m: &Model, r: Rect) {
    head(p, r, "Clock");
    let line = |y: f32, h: f32| Rect::new(r.x + 14.0, r.y + y, r.w - 28.0, h);
    p.text(line(28.0, 50.0), m.now.format("%-I:%M").to_string(), Font::Timer, Align::Left, LABEL);
    p.text(line(80.0, 18.0), m.now.format("%p").to_string(), Font::Strong, Align::Left, AMBER);
    p.text(line(104.0, 22.0), m.now.format("%A").to_string(), Font::Title, Align::Left, LABEL);
    p.text(line(126.0, 18.0), m.now.format("%-d %B").to_string(), Font::Label, Align::Left, LABEL2);
}

fn clipboard(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    head(p, r, "Clipboard");
    if !m.settings.clipboard_history {
        return nothing(p, r, "Clipboard history is off", Some(("Turn it on", Hit::ClipHistory)));
    }
    if m.clipboard.is_empty() {
        return nothing(p, r, "Copy something and it shows up here", None);
    }
    for (i, item) in m.clipboard.iter().take(3).enumerate() {
        let row = Rect::new(r.x + 10.0, r.y + 32.0 + i as f32 * 39.0, r.w - 20.0, 35.0);
        let hit = Hit::Clip(item.id);
        p.fill(row, 11.0, if p.hovered(&hit) { SURFACE_HOVER } else { SURFACE });
        let words = match &item.content {
            Content::Text(text) => {
                let one: String = text.chars().take(160).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
                short(&one, 38)
            }
            Content::Picture(shot) => {
                picture(p, &shot.thumb, Rect::new(row.x + row.w - 68.0, row.y + 4.0, 30.0, 27.0), 5.0, true);
                format!("Picture · {} × {}", shot.width, shot.height)
            }
        };
        p.text(Rect::new(row.x + 12.0, row.y, row.w - 86.0, row.h), words, Font::Label, Align::Left, LABEL);
        if v.copied == Some(item.id) {
            p.text(Rect::new(row.x + row.w - 66.0, row.y, 56.0, row.h), "Copied", Font::Strong, Align::Right, MINT);
        } else {
            p.icon(row.x + row.w - 18.0, row.y + row.h / 2.0, '\u{E8C8}', Font::Icon, LABEL2);
        }
        p.control(row, 11.0, hit);
    }
}

fn controls(p: &mut Painter, m: &Model, r: Rect) {
    head(p, r, "Controls");
    let toggle = |t: Toggle, name: &'static str| {
        let (glyph, _, on) = toggle_look(m, t);
        (glyph, name, on == Some(true), Hit::Toggle(t))
    };
    let tiles = [
        toggle(Toggle::Wifi, "Wi-Fi"),
        toggle(Toggle::Bluetooth, "Bluetooth"),
        toggle(Toggle::Sound, "Sound"),
        toggle(Toggle::Mic, "Mic"),
        toggle(Toggle::Awake, "Awake"),
        (Switch::Peek.glyph(), "Peek", m.settings.hover_peek, Hit::Switch(Switch::Peek)),
        ('\u{E722}', "Snip", false, Hit::Screenshot),
        ('\u{E72E}', "Lock", false, Hit::Lock),
    ];
    let width = (r.w - 16.0) / 4.0;
    for (i, (glyph, name, on, hit)) in tiles.into_iter().enumerate() {
        let tile = Rect::new(r.x + 8.0 + (i % 4) as f32 * width, r.y + 29.0 + (i / 4) as f32 * 61.0, width - 2.0, 59.0);
        if p.hovered(&hit) {
            p.fill(tile, 14.0, SURFACE);
        }
        let cx = tile.x + tile.w / 2.0;
        p.dot(cx, tile.y + 21.0, 17.0, if on { CREAM } else { SURFACE });
        p.icon(cx, tile.y + 21.0, glyph, Font::Icon, if on { ON_CREAM } else { LABEL });
        p.text(Rect::new(tile.x, tile.y + 41.0, tile.w, 16.0), name, Font::Small, Align::Center, LABEL2);
        p.control(tile, 14.0, hit);
    }
}

fn agents(p: &mut Painter, m: &Model, r: Rect) {
    let usage = m
        .usage
        .limits
        .iter()
        .flat_map(|(name, list)| list.iter().map(move |w| (name, w)))
        .max_by_key(|(_, w)| w.percent)
        .map(|(name, w)| format!("AI agents · {name} {} limit {}%", w.label, w.percent));
    head(p, r, usage.unwrap_or_else(|| "AI agents".to_string()));
    if m.agents().is_empty() {
        return nothing(p, r, "No agents are working", None);
    }
    for (i, a) in m.agents().iter().take(2).enumerate() {
        let row = Rect::new(r.x + 10.0, r.y + 32.0 + i as f32 * 58.0, r.w - 20.0, 52.0);
        p.fill(row, 12.0, SURFACE);
        status_icon(p, a, row.x + 22.0, row.y + 26.0);
        let color = match a.state {
            AgentState::Working => CYAN,
            AgentState::Waiting => AMBER,
            AgentState::Done => MINT,
        };
        let width = row.w - 80.0;
        p.text(Rect::new(row.x + 42.0, row.y + 7.0, width, 19.0), super::scene::agent_title(a), Font::Strong, Align::Left, LABEL);
        p.text(Rect::new(row.x + 42.0, row.y + 28.0, width, 17.0), a.label.clone(), Font::Small, Align::Left, color);
        p.icon_button(row.x + row.w - 20.0, row.y + 26.0, 12.0, Hit::Dismiss(a.id.clone()), '\u{E711}', false, LABEL2);
    }
}

fn files(p: &mut Painter, m: &Model, r: Rect) {
    head(p, r, if m.shelf.is_empty() { "Files".to_string() } else { format!("Files · {}", m.shelf.len()) });
    let Some(first) = m.shelf.first() else {
        return nothing(p, r, "Drop files here", Some(("Choose files", Hit::ChooseFiles)));
    };
    // The newest on top, with two more peeking out behind it.
    for (i, entry) in m.shelf.iter().take(3).enumerate().rev() {
        let at = Rect::new(r.x + 14.0 + i as f32 * 34.0, r.y + 32.0 + i as f32 * 6.0, 62.0, 76.0 - i as f32 * 12.0);
        p.fill(at, 10.0, Color(0.16 - i as f32 * 0.03, 0.16 - i as f32 * 0.03, 0.18 - i as f32 * 0.03, 1.0));
        match &entry.thumb {
            Some(thumb) => picture(p, thumb, Rect::new(at.x + 5.0, at.y + 5.0, at.w - 10.0, at.h - 10.0), 5.0, false),
            None => p.icon(at.x + at.w / 2.0, at.y + at.h / 2.0, '\u{E8A5}', Font::IconLarge, LABEL2),
        }
        if i == 0 {
            p.control(at, 10.0, Hit::File(0));
        }
    }
    p.text(Rect::new(r.x + 14.0, r.y + 114.0, r.w - 28.0, 18.0), first.name.clone(), Font::Strong, Align::Left, LABEL);
    p.text(Rect::new(r.x + 14.0, r.y + 132.0, r.w - 28.0, 16.0), first.detail(), Font::Small, Align::Left, LABEL2);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widgets_fill_gaps_and_the_rest_are_left_out() {
        use Widget::*;
        let placed = arrange(&[Music, Weather, Today, Focus, Clipboard, System]);
        assert_eq!(placed.len(), 6);
        assert_eq!(placed[0], (Music, 0, 0));
        assert_eq!(placed[3], (Focus, 0, 1));
        assert_eq!(placed[4], (Clipboard, 1, 1));
        // A later small widget takes the gap a wide one could not.
        assert_eq!(arrange(&[Music, Weather, Controls, Clock]), [(Music, 0, 0), (Weather, 2, 0), (Controls, 0, 1), (Clock, 3, 0)]);
        assert!(!fits(&[Music, Clipboard, Controls, Agents], Clock));
        assert!(fits(&[Music, Clipboard, Controls], Agents));
    }
}
