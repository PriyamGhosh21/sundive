//! The middle view: one card at a time, dots down the side to move between them, and the home card choice.

use chrono::{Datelike, Days, Timelike};

use super::mine;
use super::meet;
use super::todos;
use super::menu::{CARD, count, gigabytes, grid_start, on_day, percent, rate, ring, sky, slider, status_icon, when};
use super::scene::{
    AMBER, Align, CORAL, CREAM, CYAN, Card, Color, Font, Hit, LABEL, LABEL2, Look, MINT, Model, ON_CREAM, Page,
    Painter, Rect, SURFACE, SURFACE_HOVER, Shape, Switch, Toggle, View, artwork, centre_of, picture, short, toggle_look,
    wave,
};
use crate::approvals::wrap;
use crate::clipboard::{Content, Item, Kind, color};
use crate::assistant::Mic;
use crate::feeds::{Event, condition};
use crate::media::MediaCmd;
use crate::model::{AgentState, IslandMode, format_duration_short, format_local_hm};
use crate::usage::reset_label;

/// Width of a card, and of the column of dots down its right side.
pub(super) const WIDTH: f32 = 440.0;
pub(super) const RAIL: f32 = 30.0;
/// The room to each side of a card's content, above it for the title, and below it.
pub(super) const SIDE: f32 = 24.0;
pub(super) const HEAD: f32 = 60.0;
const FOOT: f32 = 22.0;
/// The middle of the title row.
pub(super) const TITLE: f32 = 30.0;

fn glyph(card: Card) -> char {
    match card {
        Card::Timer => '\u{E916}',
        Card::Clock => '\u{E823}',
        Card::Controls => '\u{E9E9}',
        Card::Calendar => '\u{E787}',
        Card::Clipboard => '\u{E77F}',
        Card::Todo => '\u{E9D5}',
        Card::Meeting => '\u{E716}',
        Card::Music => '\u{E8D6}',
        Card::Weather => '\u{E753}',
        Card::System => '\u{E950}',
        Card::Agents => '\u{E99A}',
        Card::Ask => '\u{E8BD}',
        Card::Size => '\u{E740}',
        Card::Mine => '\u{E734}',
    }
}

/// The full menu page that shows more of a card.
fn page_of(card: Card) -> Page {
    match card {
        Card::Timer => Page::Timer,
        Card::Controls | Card::System | Card::Size => Page::System,
        Card::Calendar => Page::Calendar,
        Card::Clipboard => Page::Clipboard,
        Card::Todo => Page::Todo,
        Card::Meeting => Page::Meeting,
        Card::Music => Page::Music,
        Card::Weather | Card::Clock | Card::Mine => Page::Home,
        Card::Agents | Card::Ask => Page::Agents,
    }
}

/// What the pointer is over, in words.
pub(super) fn hint(m: &Model, v: &View) -> Option<String> {
    let state = |on: Option<bool>| match on {
        Some(true) => "On",
        Some(false) => "Off",
        None => "Unavailable",
    };
    Some(match v.hover.as_ref()? {
        Hit::Toggle(t) => {
            let (_, name, on) = toggle_look(m, *t);
            format!("{name} · {}", state(on))
        }
        Hit::Glass => format!("Liquid Glass · {}", state(Some(m.settings.liquid_glass))),
        Hit::KeyboardLight if m.system.keyboard_light => "Keyboard light · asks first".to_string(),
        Hit::KeyboardLight => "Keyboard light · Unavailable".to_string(),
        Hit::Screenshot => "Snip the screen".to_string(),
        Hit::Join(_) => "Join the meeting".to_string(),
        Hit::Card(card) => {
            let home = if *card == m.home_card() { " · home" } else { "" };
            format!("{}{home}", card.title())
        }
        Hit::HomeCard if v.card == m.home_card() => "This is your home card".to_string(),
        Hit::HomeCard => format!("Make {} the home card", v.card.title()),
        Hit::Menu(_) => "Full menu".to_string(),
        Hit::Arrange => "Customize".to_string(),
        Hit::Dial => "Drag to set the time".to_string(),
        Hit::TodoAi if m.settings.todo_ai => "AI check on: words go to your model".to_string(),
        Hit::TodoAi => "AI check off: rules on this PC".to_string(),
        _ => return None,
    })
}

/// The home button, a dot for each card, and the full menu, down the right side of `r`.
fn rail(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    let cards = m.cards();
    let gap = (154.0 / cards.len().saturating_sub(1).max(1) as f32).min(14.0);
    let x = r.x + r.w - 22.0;
    // Hung from the top, so a dot is still under the pointer after the card changes height.
    let first = r.y + 60.0;
    for (i, card) in cards.into_iter().enumerate() {
        let y = first + i as f32 * gap;
        let hit = Hit::Card(card);
        let home = card == m.home_card();
        // The card on show is a longer mark, so it reads without colour.
        let on = v.card == card;
        let gliding = if on { v.slide / super::SLIDE } else { 0.0 };
        let (w, h) = if on { (6.0, 13.0 + gliding.abs() * 9.0) } else if p.hovered(&hit) { (8.0, 8.0) } else { (6.0, 6.0) };
        let color = match (home, v.card == card || p.hovered(&hit)) {
            (true, _) => AMBER,
            (false, true) => CREAM,
            (false, false) => Color(1.0, 1.0, 1.0, 0.28),
        };
        p.fill(Rect::new(x - w / 2.0, y - gliding * gap - h / 2.0, w, h), w / 2.0, color);
        // A hair short of the spacing, so that rounding cannot lap one dot's reach over the next.
        p.control(Rect::new(x - 10.0, y - gap / 2.0, 20.0, gap - 0.05), 8.0, hit);
    }
    // The home glyph is solid and amber on the home card, matching its dot.
    let (glyph, color) = if v.card == m.home_card() { ('\u{EA8A}', AMBER) } else { ('\u{E80F}', LABEL2) };
    rail_button(p, x, r.y + TITLE, Hit::HomeCard, glyph, color);
    rail_button(p, x, r.y + r.h - 28.0, Hit::Menu(page_of(v.card)), '\u{F0E2}', LABEL2);
}

/// A glyph with no plate behind it until the pointer is over it.
fn rail_button(p: &mut Painter, x: f32, y: f32, hit: Hit, glyph: char, color: Color) {
    if p.hovered(&hit) {
        p.dot(x, y, 11.0, SURFACE_HOVER);
    }
    p.icon(x, y, glyph, Font::Icon, color);
    p.control(Rect::new(x - 11.0, y - 11.0, 22.0, 22.0), 11.0, hit);
}

/// The height of the shortest card: the dots and both buttons beside them still fit.
pub(super) const SHORTEST: f32 = 262.0;

/// How tall a card other than the timer is: its title, its content and a margin.
pub(super) fn height(m: &Model, card: Card) -> f32 {
    let content = match card {
        Card::Timer => 0.0,
        Card::Clock => 188.0,
        Card::Controls => 214.0,
        Card::Music => 208.0,
        Card::Calendar => 220.0,
        Card::Mine => mine::height(m),
        Card::Todo if m.ai.mic != Mic::Off && m.ai.dictating => 190.0,
        Card::Todo => todos::height(m),
        Card::Meeting => meet::HEIGHT,
        Card::Clipboard => m.clipboard.len().min(5) as f32 * 46.0,
        Card::Weather => 226.0,
        Card::System => 224.0,
        Card::Agents => 44.0 + m.agents().len().min(3) as f32 * 62.0,
        Card::Ask => ask_height(m),
        Card::Size => 252.0,
    };
    (HEAD + content + FOOT).max(SHORTEST)
}

/// The Ask AI card grows with what was answered, or with the steps of a task.
fn ask_height(m: &Model) -> f32 {
    let talk = &m.ai;
    if talk.mic != Mic::Off {
        return 190.0;
    }
    if talk.asked.is_empty() {
        return 192.0;
    }
    let lines = if talk.running { talk.reply.lines().count() } else { wrap(&talk.reply, 62).len() };
    86.0 + lines.clamp(1, 7) as f32 * 19.0
}

/// Any card but the timer, inside `r`. `area` starts below the card's title.
pub(super) fn card(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    header(p, r, glyph(v.card), v.card.title());
    pencil(p, r.x + r.w - 32.0, r.y + TITLE, false);
    if v.card == Card::Music {
        music_search(p, m, v, r);
    } else if let Some(note) = hint(m, v) {
        p.text(Rect::new(r.x + 190.0, r.y + TITLE - 9.0, r.w - 240.0, 18.0), note, Font::Small, Align::Right, LABEL2);
    }
    let area = Rect::new(r.x + SIDE, r.y + HEAD, r.w - SIDE * 2.0, r.h - HEAD);
    match v.card {
        Card::Timer => {}
        Card::Clock => clock(p, m, area),
        Card::Controls => controls(p, m, area),
        Card::Calendar => calendar(p, m, v, area),
        Card::Clipboard => clipboard(p, m, v, area),
        Card::Music => music(p, m, area),
        Card::Weather => weather(p, m, area),
        Card::System => system(p, m, area),
        Card::Agents => agents(p, m, area),
        Card::Ask => ask_ai(p, m, v, area),
        Card::Size => size(p, m, v, area),
        Card::Mine => mine::draw(p, m, v, area),
        // While tasks are being said, the card shows that it is listening.
        Card::Todo if m.ai.mic != Mic::Off && m.ai.dictating => {
            listening(p, m, v, area, Rect::new(area.x + area.w - 68.0, area.y + 2.0, 68.0, 34.0));
        }
        Card::Todo => todos::card(p, m, v, area),
        Card::Meeting => meet::card(p, m, area),
    }
}

pub(super) fn header(p: &mut Painter, r: Rect, glyph: char, title: &str) {
    let (x, y) = (r.x + SIDE + 14.0, r.y + TITLE);
    p.dot(x, y, 15.0, CARD);
    p.icon(x, y, glyph, Font::Icon, LABEL);
    p.text(Rect::new(x + 26.0, y - 11.0, 140.0, 22.0), title, Font::Title, Align::Left, LABEL);
}

/// Starts or ends choosing what the middle view holds.
pub(super) fn pencil(p: &mut Painter, x: f32, y: f32, on: bool) {
    p.icon_button(x, y, 11.0, Hit::Arrange, if on { '\u{E73E}' } else { '\u{E70F}' }, on, LABEL2);
}

/// The rounded block a card's content sits on.
fn panel(p: &mut Painter, rect: Rect) {
    p.fill(rect, 18.0, CARD);
}

/// An ordinary clock: a face with hands, and the time and date beside it.
fn clock(p: &mut Painter, m: &Model, area: Rect) {
    let (cx, cy, radius) = (area.x + 96.0, area.y + 94.0, 76.0);
    let on_face = |turn: f32, length: f32| {
        let angle = turn * std::f32::consts::TAU;
        (cx + angle.sin() * length, cy - angle.cos() * length)
    };
    panel(p, Rect::new(area.x, area.y, area.w, 188.0));
    p.dot(cx, cy, radius, SURFACE);
    for hour in 0..12 {
        let turn = hour as f32 / 12.0;
        let quarter = hour % 3 == 0;
        let inner = radius - if quarter { 13.0 } else { 9.0 };
        let color = if quarter { LABEL } else { LABEL2 };
        p.line(on_face(turn, inner), on_face(turn, radius - 5.0), if quarter { 2.0 } else { 1.2 }, color);
    }
    let second = m.now.second() as f32;
    let minute = m.now.minute() as f32 + second / 60.0;
    let hour = (m.now.hour() % 12) as f32 + minute / 60.0;
    p.line((cx, cy), on_face(hour / 12.0, 40.0), 4.0, LABEL);
    p.line((cx, cy), on_face(minute / 60.0, 59.0), 2.6, LABEL);
    p.line(on_face(second / 60.0 + 0.5, 13.0), on_face(second / 60.0, 64.0), 1.2, AMBER);
    p.dot(cx, cy, 4.0, AMBER);
    p.dot(cx, cy, 1.6, Color::hex(0x050507));

    let left = area.x + 200.0;
    let width = area.x + area.w - left;
    let line = |y: f32, h: f32| Rect::new(left, area.y + y, width, h);
    p.text(line(26.0, 58.0), m.now.format("%-I:%M").to_string(), Font::Timer, Align::Left, LABEL);
    p.text(line(86.0, 18.0), m.now.format("%p").to_string(), Font::Strong, Align::Left, AMBER);
    p.text(line(118.0, 22.0), m.now.format("%A").to_string(), Font::Title, Align::Left, LABEL);
    p.text(line(144.0, 18.0), m.now.format("%-d %B %Y").to_string(), Font::Label, Align::Left, LABEL2);
}

/// Notch or pill, and how big, wide and see-through it is.
fn size(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    let notch = m.notch();
    let half = (area.w - 20.0 - 84.0) / 2.0;
    for (i, (mode, label)) in [(IslandMode::Notch, "Dynamic Island"), (IslandMode::Pill, "Pill")].into_iter().enumerate() {
        let rect = Rect::new(area.x + i as f32 * (half + 10.0), area.y, half, 34.0);
        p.choice(rect, label, Hit::Style(mode), m.settings.island_mode == mode);
    }
    p.chip(Rect::new(area.x + area.w - 84.0, area.y, 84.0, 34.0), "Reset", Hit::ResetLook, None, LABEL);
    panel(p, Rect::new(area.x, area.y + 46.0, area.w, 128.0));
    for (i, look) in Look::ALL.into_iter().enumerate() {
        let y = area.y + 52.0 + i as f32 * 39.0;
        let value = match (look, v.sizing) {
            (Look::Size, Some(dragged)) => dragged,
            _ => look.value(&m.settings, notch),
        };
        p.text(Rect::new(area.x + 16.0, y, 60.0, 38.0), look.title(), Font::Label, Align::Left, LABEL2);
        slider(p, Rect::new(area.x + 88.0, y, area.w - 176.0, 38.0), look.level(value), Hit::Look(look));
        p.text(Rect::new(area.x + area.w - 70.0, y, 54.0, 38.0), look.text(value), Font::Label, Align::Right, LABEL);
    }
    let mut x = area.x;
    for switch in Switch::ALL {
        let width = if switch == Switch::Peek { 144.0 } else { 114.0 };
        p.choice(Rect::new(x, area.y + 188.0, width, 34.0), switch.title(), Hit::Switch(switch), switch.on(&m.settings));
        x += width + 10.0;
    }
    let note = if v.sizing.is_some() { "Let go to resize" } else { "Width shows on the closed bar" };
    p.text(Rect::new(area.x, area.y + 234.0, area.w, 16.0), note, Font::Small, Align::Left, LABEL2);
}

/// The program's own name, out of the command that starts it.
fn program(command: &str) -> String {
    let first = command.trim().split_whitespace().next().unwrap_or("your command");
    let name = first.trim_matches('"').rsplit(['\\', '/']).next().unwrap_or(first);
    name.strip_suffix(".exe").or_else(|| name.strip_suffix(".cmd")).unwrap_or(name).to_string()
}

/// A request typed here goes to the command chosen in Settings; its reply shows below.
/// The Ask AI and To-do cards while the microphone is in use.
pub(super) fn listening(p: &mut Painter, m: &Model, v: &View, area: Rect, button: Rect) {
    let writing = m.ai.mic == Mic::Writing;
    let speaking = m.ai.mic == Mic::Speaking;
    let title = match (m.ai.mic, m.ai.again) {
        (Mic::Writing, _) => "Writing it down…",
        (Mic::Speaking, _) => "Speaking…",
        (_, true) => "What next?",
        _ => "Listening…",
    };
    p.text(Rect::new(area.x, area.y + 9.0, area.w - 160.0, 20.0), title, Font::Strong, Align::Left, LABEL);
    let stop = if writing { button } else { Rect::new(button.x - button.w - 8.0, button.y, button.w, button.h) };
    p.chip(stop, "Stop", Hit::AiStop, None, CORAL);
    if !writing && !speaking {
        p.chip(button, "Done", Hit::AiVoice, Some((CREAM, ON_CREAM)), LABEL);
    }
    wave(p, m, v.time, Rect::new(area.x + 8.0, area.y + 58.0, area.w - 16.0, 64.0), 37);
    if !writing {
        let hint = match (speaking, m.ai.again) {
            _ if m.ai.dictating => "Say your tasks and their times, then pause.",
            (true, _) => "Talk when it says Listening.",
            (false, true) => "Say the next task, or “stop” to finish.",
            (false, false) => "Say the task, then pause.",
        };
        p.text(Rect::new(area.x, area.y + 142.0, area.w, 18.0), hint, Font::Small, Align::Center, LABEL2);
    }
}

fn ask_ai(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    let chat = !m.settings.ai_command.is_empty();
    let url = m.settings.pilot_url.as_str();
    let acts = crate::pilot::ready(url, &m.settings.pilot_model);
    if !chat && !acts && !url.is_empty() {
        // Say what is missing rather than just leaving the buttons out.
        return empty(p, area, '\u{E720}', "Name a model for Do it in Settings", Some(("Open Settings", Hit::SetUp)));
    }
    if !chat && !acts {
        return empty(p, area, '\u{E8BD}', "Connect Claude, Codex or another AI", Some(("Set it up", Hit::SetUp)));
    }
    let talk = &m.ai;
    let button = Rect::new(area.x + area.w - 68.0, area.y + 2.0, 68.0, 36.0);
    if talk.mic != Mic::Off {
        return listening(p, m, v, area, button);
    }
    let both = chat && acts && !talk.running;
    // Room is left for the mic, and for both buttons when there are two.
    let mic = acts && !talk.running && talk.mic == Mic::Off;
    let taken = if both { 156.0 } else { 80.0 } + if mic { 46.0 } else { 0.0 };
    let field = Rect::new(area.x, area.y, area.w - taken, 40.0);
    p.fill(field, 12.0, if v.typing { SURFACE_HOVER } else { SURFACE });
    if v.typing {
        p.scene.shapes.push(Shape::Stroke { rect: field, radius: 12.0, color: CREAM, width: 1.2 });
    }
    // The end of a long request stays in view.
    let shown: String = if v.draft.is_empty() && !v.typing {
        match (chat, acts) {
            (true, false) => "Ask or tell your AI…",
            (false, _) => "What should it do?",
            _ => "Ask, or a task…",
        }
        .to_string()
    } else {
        let skipped = v.draft.chars().count().saturating_sub(match (both, mic) {
            (true, _) => 23,
            (false, true) => 34,
            _ => 40,
        });
        let mut text: String = v.draft.chars().skip(skipped).collect();
        if skipped > 0 {
            text.insert(0, '…');
        }
        if v.typing {
            text.push('|');
        }
        text
    };
    let color = if v.draft.is_empty() { LABEL2 } else { LABEL };
    p.text(Rect::new(field.x + 14.0, field.y, field.w - 22.0, field.h), shown, Font::Label, Align::Left, color);
    p.control(field, 12.0, Hit::AiInput);
    if mic {
        let x = field.x + field.w + 23.0;
        p.icon_button(x, area.y + 20.0, 17.0, Hit::AiVoice, '\u{E720}', false, LABEL);
    }
    if talk.running {
        p.chip(button, "Stop", Hit::AiStop, None, CORAL);
    } else if !acts {
        p.chip(button, "Send", Hit::AiSend, Some((CREAM, ON_CREAM)), LABEL);
    } else {
        p.chip(button, "Do it", Hit::AiDo, Some((CREAM, ON_CREAM)), LABEL);
        if chat {
            p.chip(Rect::new(button.x - 76.0, button.y, 68.0, button.h), "Send", Hit::AiSend, None, LABEL);
        }
    }

    if talk.asked.is_empty() {
        panel(p, Rect::new(area.x, area.y + 52.0, area.w, 140.0));
        let line = |i: f32| Rect::new(area.x + 16.0, area.y + 64.0 + i * 21.0, area.w - 32.0, 18.0);
        if acts {
            p.text(line(0.0), "Do it uses your PC for you.", Font::Label, Align::Left, LABEL);
            p.text(line(1.0), "Press the mic or Ctrl+Alt+V to speak.", Font::Small, Align::Left, LABEL2);
            p.text(line(2.0), "Any click or key press stops it.", Font::Small, Align::Left, LABEL2);
            let with = match url {
                "cli:claude" => "Claude",
                "cli:agy" => "Antigravity",
                u if u.contains(":11434") => "Ollama on this PC",
                u if u.contains("api.nvidia.com") => "NVIDIA NIM",
                u if u.contains("anthropic.com") => "Claude",
                _ => "your AI service",
            };
            p.text(line(3.5), format!("Using {with}"), Font::Small, Align::Left, LABEL2);
        }
        if chat {
            p.text(line(if acts { 4.5 } else { 0.0 }), format!("Send goes to {}", program(&m.settings.ai_command)), Font::Small, Align::Left, LABEL2);
        }
        return;
    }
    p.text(Rect::new(area.x, area.y + 56.0, area.w - 72.0, 20.0), talk.asked.clone(), Font::Strong, Align::Left, LABEL);
    if talk.running {
        // A task on screen reports each step; a chat command says nothing until it is done.
        if talk.reply.is_empty() {
            p.text(Rect::new(area.x, area.y + 86.0, area.w, 18.0), "Working…", Font::Label, Align::Left, CYAN);
        }
        for (i, step) in talk.reply.lines().take(7).enumerate() {
            let line = Rect::new(area.x, area.y + 86.0 + i as f32 * 19.0, area.w, 16.0);
            p.text(line, step.to_string(), Font::Small, Align::Left, LABEL);
        }
        return;
    }
    p.chip(Rect::new(area.x + area.w - 60.0, area.y + 53.0, 60.0, 26.0), "Clear", Hit::AiClear, None, LABEL2);
    let color = if talk.failed { AMBER } else { LABEL };
    let lines = wrap(&talk.reply, 62);
    let room = 7;
    let cut = lines.len() > room;
    for (i, line) in lines.into_iter().take(room).enumerate() {
        p.text(Rect::new(area.x, area.y + 86.0 + i as f32 * 19.0, area.w, 16.0), line, Font::Small, Align::Left, color);
    }
    if cut {
        p.text(Rect::new(area.x + area.w - 90.0, area.y + 86.0 + 6.0 * 19.0, 90.0, 16.0), "… more", Font::Small, Align::Right, LABEL2);
    }
}

/// A line of text across the card, with room for a button under it.
fn empty(p: &mut Painter, area: Rect, glyph: char, note: &str, button: Option<(&str, Hit)>) {
    let cx = centre_of(area);
    p.icon(cx, area.y + 46.0, glyph, Font::IconLarge, LABEL2);
    p.text(Rect::new(area.x, area.y + 76.0, area.w, 18.0), note, Font::Label, Align::Center, LABEL2);
    if let Some((label, hit)) = button {
        p.chip(Rect::new(cx - 70.0, area.y + 112.0, 140.0, 34.0), label, hit, None, LABEL);
    }
}

fn volume(p: &mut Painter, m: &Model, area: Rect, y: f32) {
    let (glyph, _, on) = toggle_look(m, Toggle::Sound);
    p.icon(area.x + 12.0, y + 15.0, glyph, Font::Icon, if on == Some(true) { LABEL } else { CORAL });
    let Some(volume) = m.system.volume else {
        p.text(Rect::new(area.x + 40.0, y, area.w - 40.0, 30.0), "No sound device", Font::Label, Align::Left, LABEL2);
        return;
    };
    slider(p, Rect::new(area.x + 40.0, y, area.w - 102.0, 30.0), volume, Hit::SystemVolume);
    let text = format!("{:.0}%", volume * 100.0);
    p.text(Rect::new(area.x + area.w - 42.0, y, 42.0, 30.0), text, Font::Label, Align::Right, LABEL);
}

/// The volume slider on a block of its own.
fn volume_block(p: &mut Painter, m: &Model, area: Rect, y: f32) {
    panel(p, Rect::new(area.x, y, area.w, 46.0));
    volume(p, m, Rect::new(area.x + 8.0, area.y, area.w - 22.0, area.h), y + 8.0);
}

fn controls(p: &mut Painter, m: &Model, area: Rect) {
    let toggle = |t: Toggle, name: &'static str| {
        let (glyph, _, on) = toggle_look(m, t);
        (glyph, name, on == Some(true), Hit::Toggle(t))
    };
    let tiles = [
        toggle(Toggle::Wifi, "Wi-Fi"),
        toggle(Toggle::Bluetooth, "Bluetooth"),
        toggle(Toggle::Sound, "Sound"),
        toggle(Toggle::Mic, "Microphone"),
        toggle(Toggle::Awake, "Keep awake"),
        ('\u{E790}', "Glass", m.settings.liquid_glass, Hit::Glass),
        ('\u{E765}', "Backlight", false, Hit::KeyboardLight),
        ('\u{E722}', "Screenshot", false, Hit::Screenshot),
    ];
    let width = (area.w - 30.0) / 4.0;
    for (i, (glyph, name, on, hit)) in tiles.into_iter().enumerate() {
        let tile = Rect::new(area.x + (i % 4) as f32 * (width + 10.0), area.y + (i / 4) as f32 * 84.0, width, 74.0);
        let drawn = p.scene.shapes.len();
        let fill = match (on, p.hovered(&hit)) {
            (true, false) => CREAM,
            (true, true) => CREAM.alpha(0.86),
            (false, false) => CARD,
            (false, true) => SURFACE_HOVER,
        };
        p.fill(tile, 18.0, fill);
        let ink = if on { ON_CREAM } else { LABEL };
        let cx = tile.x + tile.w / 2.0;
        p.icon(cx, tile.y + 27.0, glyph, Font::IconLarge, ink);
        p.text(Rect::new(tile.x + 2.0, tile.y + 48.0, tile.w - 4.0, 18.0), name, Font::Small, Align::Center, ink);
        p.control(tile, 18.0, hit);
        p.rise(drawn, i as f32 * 0.035);
    }
    volume_block(p, m, area, area.y + 168.0);
}

/// Laid out like the iPhone's calendar widget: the day and its events, with the month beside it.
fn calendar(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    const RED: Color = Color::hex(0xff453a);
    const LEFT: f32 = 150.0;
    let today = m.now.date_naive();
    let now = m.now.timestamp();

    let wide = |y: f32, h: f32| Rect::new(area.x, area.y + y, LEFT, h);
    p.text(wide(2.0, 16.0), v.day.format("%A").to_string().to_uppercase(), Font::Strong, Align::Left, RED);
    p.text(wide(20.0, 54.0), v.day.day().to_string(), Font::Timer, Align::Left, LABEL);

    // Today shows what is still to come; another day shows everything on it.
    let events: Vec<(usize, &Event)> = m
        .events
        .events
        .iter()
        .enumerate()
        .filter(|(_, e)| on_day(e, v.day) && (v.day != today || e.all_day || e.end > now))
        .collect();
    let note = |p: &mut Painter, text: &str| p.text(wide(86.0, 18.0), text, Font::Small, Align::Left, LABEL2);
    if m.settings.calendar_url.is_empty() {
        note(p, "No calendar yet");
        p.chip(wide(118.0, 32.0), "Add calendar", Hit::SetUp, None, LABEL);
    } else if m.events.failed && m.events.events.is_empty() {
        note(p, "Couldn't load it");
        p.chip(wide(118.0, 32.0), "Check the link", Hit::SetUp, None, LABEL);
    } else if events.is_empty() {
        note(p, if v.day == today { "No more events today" } else { "No events" });
    }
    let shown = if events.len() > 3 { 2 } else { 3 };
    for (row, (index, e)) in events.iter().take(shown).enumerate() {
        let y = area.y + 82.0 + row as f32 * 43.0;
        p.fill(Rect::new(area.x, y + 3.0, 3.0, 30.0), 1.5, if e.start <= now && e.end > now { AMBER } else { MINT });
        let width = LEFT - 10.0 - if e.join.is_some() { 28.0 } else { 0.0 };
        let fit = if e.join.is_some() { 14 } else { 18 };
        p.text(Rect::new(area.x + 11.0, y, width - 2.0, 18.0), short(&e.title, fit), Font::Strong, Align::Left, LABEL);
        let time = if e.all_day { "All day".to_string() } else { format_local_hm(e.start) };
        p.text(Rect::new(area.x + 11.0, y + 19.0, width - 2.0, 16.0), time, Font::Small, Align::Left, LABEL2);
        if e.join.is_some() {
            let (x, y) = (area.x + LEFT - 13.0, y + 17.0);
            p.dot(x, y, 12.0, if p.hovered(&Hit::Join(*index)) { MINT.alpha(0.86) } else { MINT });
            p.icon(x, y, '\u{E714}', Font::Icon, ON_CREAM);
            p.control(Rect::new(x - 13.0, y - 13.0, 26.0, 26.0), 13.0, Hit::Join(*index));
        }
    }
    if events.len() > shown {
        let more = format!("{} more", events.len() - shown);
        p.text(wide(172.0, 16.0), more, Font::Small, Align::Left, LABEL2);
    }

    let left = area.x + LEFT + 18.0;
    let right = area.x + area.w - 8.0;
    let cell = (right - left) / 7.0;
    panel(p, Rect::new(left - 8.0, area.y - 2.0, area.x + area.w - left + 8.0, 222.0));
    p.text(Rect::new(left + 6.0, area.y + 8.0, 110.0, 18.0), v.month.format("%B").to_string().to_uppercase(), Font::Strong, Align::Left, RED);
    p.icon_button(right - 40.0, area.y + 17.0, 11.0, Hit::Month(-1), '\u{E76B}', false, LABEL);
    p.icon_button(right - 12.0, area.y + 17.0, 11.0, Hit::Month(1), '\u{E76C}', false, LABEL);
    for (i, name) in ["M", "T", "W", "T", "F", "S", "S"].into_iter().enumerate() {
        p.text(Rect::new(left + i as f32 * cell, area.y + 38.0, cell, 16.0), name, Font::Small, Align::Center, LABEL2);
    }
    let first = grid_start(v.month);
    for i in 0..42u64 {
        let day = first + Days::new(i);
        // Like the widget, days of other months are left blank.
        if day.month() != v.month.month() {
            continue;
        }
        let cx = left + (i % 7) as f32 * cell + cell / 2.0;
        let cy = area.y + 70.0 + (i / 7) as f32 * 27.0;
        let hit = Hit::Day(day);
        let square = Rect::new(cx - cell / 2.0 + 1.0, cy - 11.0, cell - 2.0, 22.0);
        if day == today {
            p.dot(cx, cy, 11.0, RED);
        } else if p.hovered(&hit) {
            p.dot(cx, cy, 11.0, SURFACE_HOVER);
        }
        if day == v.day && day != today {
            p.scene.shapes.push(Shape::Stroke { rect: Rect::new(cx - 11.0, cy - 11.0, 22.0, 22.0), radius: 11.0, color: RED, width: 1.4 });
        }
        let weekend = i % 7 >= 5;
        let color = if day != today && weekend { LABEL2 } else { LABEL };
        p.text(Rect::new(square.x, cy - 9.0, square.w, 18.0), day.day().to_string(), Font::Small, Align::Center, color);
        if day != today && m.events.events.iter().any(|e| on_day(e, day)) {
            p.dot(cx, cy + 9.0, 1.6, MINT);
        }
        p.control(square, 11.0, hit);
    }
}

fn clipboard(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    if !m.settings.clipboard_history {
        return empty(p, area, '\u{E77F}', "Clipboard history is off", Some(("Turn it on", Hit::ClipHistory)));
    }
    if m.clipboard.is_empty() {
        return empty(p, area, '\u{E77F}', "Copy something and it shows up here", None);
    }
    let rows = (area.h / 46.0).max(1.0) as usize;
    for (i, item) in m.clipboard.iter().take(rows.min(5)).enumerate() {
        let row = Rect::new(area.x, area.y + i as f32 * 46.0, area.w, 38.0);
        let (hit, drawn) = (Hit::Clip(item.id), p.scene.shapes.len());
        p.fill(row, 14.0, if p.hovered(&hit) { SURFACE_HOVER } else { CARD });
        clip_mark(p, item, row.x + 22.0, row.y + 19.0);
        let preview = match &item.content {
            Content::Text(text) => text.chars().take(200).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" "),
            Content::Picture(shot) => format!("Picture · {} × {}", shot.width, shot.height),
        };
        p.text(Rect::new(row.x + 44.0, row.y, row.w - 122.0, row.h), short(&preview, 44), Font::Label, Align::Left, LABEL);
        if v.copied == Some(item.id) {
            p.text(Rect::new(row.x + row.w - 74.0, row.y, 58.0, row.h), "Copied", Font::Strong, Align::Right, MINT);
        } else {
            p.icon(row.x + row.w - 22.0, row.y + row.h / 2.0, '\u{E8C8}', Font::Icon, LABEL2);
        }
        p.control(row, 14.0, hit);
        p.rise(drawn, i as f32 * 0.035);
    }
}

/// A swatch, a small picture or a glyph saying what was copied.
pub(super) fn clip_mark(p: &mut Painter, item: &Item, x: f32, y: f32) {
    let glyph = match (&item.content, item.kind()) {
        (Content::Picture(shot), _) => {
            return picture(p, &shot.thumb, Rect::new(x - 10.0, y - 10.0, 20.0, 20.0), 5.0, true);
        }
        (Content::Text(text), Kind::Color) => {
            let (r, g, b) = color(text).unwrap_or_default();
            return p.dot(x, y, 7.0, Color(f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, 1.0));
        }
        (_, Kind::Link) => '\u{E71B}',
        (_, Kind::Code) => '\u{E943}',
        _ => '\u{E8D2}',
    };
    p.icon(x, y, glyph, Font::Icon, LABEL2);
}

fn music(p: &mut Painter, m: &Model, area: Rect) {
    let bottom = area.y + 162.0;
    let block = Rect::new(area.x, area.y, area.w, 150.0);
    panel(p, block);
    let Some(media) = m.media() else {
        empty(p, area, '\u{E8D6}', "Nothing playing", None);
        return volume_block(p, m, area, bottom);
    };
    artwork(p, media, Rect::new(area.x + 14.0, area.y + 14.0, 96.0, 96.0), 16.0);
    let left = area.x + 128.0;
    let width = area.x + area.w - left - 14.0;
    p.text(Rect::new(left, area.y + 19.0, width, 22.0), media.title.clone(), Font::Title, Align::Left, LABEL);
    p.text(Rect::new(left, area.y + 44.0, width, 18.0), media.artist.clone(), Font::Label, Align::Left, LABEL2);
    let (cx, y) = (left + width / 2.0, area.y + 88.0);
    for (dx, r, cmd, glyph) in [
        (-58.0, 16.0, MediaCmd::Previous, '\u{E892}'),
        (0.0, 20.0, MediaCmd::PlayPause, if media.playing { '\u{E769}' } else { '\u{E768}' }),
        (58.0, 16.0, MediaCmd::Next, '\u{E893}'),
    ] {
        p.icon_button(cx + dx, y, r, Hit::Media(cmd), glyph, cmd == MediaCmd::PlayPause, LABEL);
    }
    if media.duration_secs > 0 {
        let done = (media.position_secs as f32 / media.duration_secs as f32).clamp(0.0, 1.0);
        let clock = |secs: u32| format!("{}:{:02}", secs / 60, secs % 60);
        let track = Rect::new(area.x + 14.0, area.y + 122.0, area.w - 28.0, 4.0);
        p.fill(track, 2.0, SURFACE_HOVER);
        p.fill(Rect::new(track.x, track.y, track.w * done * p.intro(), 4.0), 2.0, LABEL);
        p.text(Rect::new(track.x, area.y + 130.0, 60.0, 16.0), clock(media.position_secs), Font::Small, Align::Left, LABEL2);
        p.text(Rect::new(track.x + track.w - 60.0, area.y + 130.0, 60.0, 16.0), clock(media.duration_secs), Font::Small, Align::Right, LABEL2);
    }
    volume_block(p, m, area, bottom);
}

/// Type a song to play it on YouTube Music, or just open the player.
fn music_search(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    // One button to open the player, and a second to close it once it exists.
    let buttons = if m.player { 2.0 } else { 1.0 };
    let field = Rect::new(r.x + 148.0, r.y + TITLE - 16.0, r.w - 206.0 - buttons * 36.0, 32.0);
    p.fill(field, 10.0, if v.query.is_some() || p.hovered(&Hit::MusicSearch) { SURFACE_HOVER } else { SURFACE });
    let shown = match &v.query {
        Some(typed) => {
            p.scene.shapes.push(Shape::Stroke { rect: field, radius: 10.0, color: CREAM, width: 1.2 });
            // The end of a long name stays in view.
            let skipped = typed.chars().count().saturating_sub(20);
            let mut text: String = typed.chars().skip(skipped).collect();
            if skipped > 0 {
                text.insert(0, '…');
            }
            text.push('|');
            p.text(Rect::new(field.x + 10.0, field.y, field.w - 14.0, field.h), text, Font::Label, Align::Left, LABEL);
            None
        }
        None => Some("Play on YouTube Music…"),
    };
    if let Some(prompt) = shown {
        p.text(Rect::new(field.x + 10.0, field.y, field.w - 14.0, field.h), prompt, Font::Label, Align::Left, LABEL2);
    }
    p.control(field, 10.0, Hit::MusicSearch);
    let right = r.x + r.w - 68.0;
    p.icon_button(right - (buttons - 1.0) * 34.0, r.y + TITLE, 14.0, Hit::MusicOpen, '\u{E8A7}', false, LABEL);
    if m.player {
        p.icon_button(right, r.y + TITLE, 14.0, Hit::MusicClose, '\u{E711}', false, LABEL);
    }
}

fn weather(p: &mut Painter, m: &Model, area: Rect) {
    let Some(w) = &m.weather.data else {
        let (note, button) = if m.settings.weather_city.is_empty() {
            ("No city set", Some(("Set city", Hit::SetUp)))
        } else if m.weather.failed {
            ("Couldn't reach the weather service", Some(("Check the city", Hit::SetUp)))
        } else {
            ("Loading…", None)
        };
        return empty(p, area, '\u{E753}', note, button);
    };
    p.text(Rect::new(area.x + 4.0, area.y - 2.0, 110.0, 56.0), format!("{}°", w.temp), Font::Timer, Align::Left, LABEL);
    sky(p, area.x + 138.0, area.y + 26.0, 1.8, w.code);
    let left = area.x + 178.0;
    let width = area.x + area.w - left;
    p.text(Rect::new(left, area.y + 6.0, width, 18.0), condition(w.code), Font::Strong, Align::Left, LABEL);
    p.text(Rect::new(left, area.y + 29.0, width, 18.0), format!("{} · H {}° L {}°", w.city, w.high, w.low), Font::Small, Align::Left, LABEL2);
    let column = area.w / 4.0;
    panel(p, Rect::new(area.x, area.y + 68.0, area.w, 94.0));
    panel(p, Rect::new(area.x, area.y + 174.0, area.w, 52.0));
    for (i, hour) in w.hours.iter().take(4).enumerate() {
        let x = area.x + column * i as f32;
        let cell = |y: f32| Rect::new(x, y, column, 16.0);
        p.text(cell(area.y + 78.0), hour.label.clone(), Font::Small, Align::Center, LABEL2);
        sky(p, x + column / 2.0, area.y + 115.0, 1.0, hour.code);
        p.text(cell(area.y + 136.0), format!("{}°", hour.temp), Font::Label, Align::Center, LABEL);
    }
    for (i, day) in w.days.iter().take(4).enumerate() {
        let x = area.x + column * i as f32;
        let cell = |y: f32| Rect::new(x, y, column, 16.0);
        p.text(cell(area.y + 182.0), day.label.clone(), Font::Small, Align::Center, LABEL2);
        p.text(cell(area.y + 202.0), format!("{}° / {}°", day.temp, day.low.unwrap_or(day.temp)), Font::Small, Align::Center, LABEL);
    }
}

fn system(p: &mut Painter, m: &Model, area: Rect) {
    const MEMORY: Color = Color::hex(0xb48cff);
    let s = &m.system;
    let third = (area.w - 20.0) / 3.0;
    let dials = [
        (s.cpu, AMBER, "Processor"),
        (percent(s.mem_used, s.mem_total), MEMORY, "Memory"),
        (percent(s.disk_total.saturating_sub(s.disk_free), s.disk_total), CYAN, "Disk C:"),
    ];
    for (i, (value, color, label)) in dials.into_iter().enumerate() {
        let at = area.x + (third + 10.0) * i as f32;
        let x = at + third / 2.0;
        panel(p, Rect::new(at, area.y, third, 116.0));
        ring(p, x, area.y + 50.0, 34.0, value, color);
        p.text(Rect::new(x - 50.0, area.y + 92.0, 100.0, 16.0), label, Font::Small, Align::Center, LABEL2);
    }
    let battery = match s.battery {
        Some((charge, plugged)) => format!("{charge}%{}", if plugged { " · plugged in" } else { "" }),
        None => "None".to_string(),
    };
    let rows = [
        ("Battery", battery),
        ("Memory used", format!("{:.1} of {:.0} GB", gigabytes(s.mem_used), gigabytes(s.mem_total))),
        ("Network", format!("↓ {}   ↑ {}", rate(s.net_down), rate(s.net_up))),
    ];
    panel(p, Rect::new(area.x, area.y + 128.0, area.w, 96.0));
    for (i, (name, value)) in rows.into_iter().enumerate() {
        let y = area.y + 138.0 + i as f32 * 29.0;
        p.text(Rect::new(area.x + 16.0, y, 100.0, 18.0), name, Font::Small, Align::Left, LABEL2);
        p.text(Rect::new(area.x + 128.0, y, area.w - 144.0, 18.0), value, Font::Small, Align::Right, LABEL);
    }
}

fn agents(p: &mut Painter, m: &Model, area: Rect) {
    // One line of usage: the fullest limit, else the token count.
    let fullest = m
        .usage
        .limits
        .iter()
        .flat_map(|(name, list)| list.iter().map(move |w| (name, w)))
        .max_by_key(|(_, w)| w.percent);
    let usage = match (fullest, &m.usage.tokens) {
        (Some((name, w)), _) => {
            let reset = w.resets_at.map(|at| format!(" · resets {}", reset_label(at))).unwrap_or_default();
            format!("{name} {} limit {}%{reset}", w.label, w.percent)
        }
        (None, Some(t)) => format!("Claude tokens, last 5 h: {}", count(t.input + t.output)),
        (None, None) => "No usage counted yet".to_string(),
    };
    p.text(Rect::new(area.x, area.y, area.w, 18.0), usage, Font::Small, Align::Left, LABEL2);
    if let Some((_, w)) = fullest {
        let color = match w.percent {
            95.. => CORAL,
            80.. => AMBER,
            _ => CYAN,
        };
        p.fill(Rect::new(area.x, area.y + 26.0, area.w, 4.0), 2.0, SURFACE_HOVER);
        p.fill(Rect::new(area.x, area.y + 26.0, area.w * f32::from(w.percent) / 100.0, 4.0), 2.0, color);
    }
    let top = area.y + 44.0;
    let agents = m.agents();
    if agents.is_empty() {
        return empty(p, Rect::new(area.x, top, area.w, area.h - 44.0), '\u{E99A}', "No agents are working", None);
    }
    let rows = ((area.h - 44.0) / 62.0).max(1.0) as usize;
    for (i, a) in agents.iter().take(rows).enumerate() {
        let row = Rect::new(area.x, top + i as f32 * 62.0, area.w, 52.0);
        p.fill(row, 14.0, CARD);
        status_icon(p, a, row.x + 24.0, row.y + 26.0);
        let color = match a.state {
            AgentState::Working => CYAN,
            AgentState::Waiting => AMBER,
            AgentState::Done => MINT,
        };
        p.text(Rect::new(row.x + 48.0, row.y + 7.0, row.w - 100.0, 19.0), super::scene::agent_title(a), Font::Strong, Align::Left, LABEL);
        let age = (m.now.timestamp() - a.since).max(0) as u64;
        let since = if age < 60 { "just now".to_string() } else { format_duration_short(age) };
        p.text(Rect::new(row.x + 48.0, row.y + 28.0, row.w - 100.0, 16.0), format!("{} · {since}", a.label), Font::Small, Align::Left, color);
        p.icon_button(row.x + row.w - 28.0, row.y + 26.0, 13.0, Hit::Dismiss(a.id.clone()), '\u{E711}', false, LABEL2);
    }
}

/// The home card summed up in the closed bar. Music and a running session come first.
pub(super) fn glance(p: &mut Painter, m: &Model, r: Rect) {
    let mid = r.y + r.h / 2.0;
    let right = r.x + r.w;
    let line = |p: &mut Painter, from: f32, to: f32, text: String, font: Font, align: Align, color: Color| {
        p.text(Rect::new(from, r.y, (to - from).max(0.0), r.h), text, font, align, color);
    };
    let icon_line = |p: &mut Painter, icon: char, color: Color, text: String| {
        p.icon(r.x + 19.0, mid, icon, Font::Icon, color);
        line(p, r.x + 34.0, right - 10.0, text, Font::Strong, Align::Left, LABEL);
    };
    match m.home_card() {
        // Neither has anything to sum up.
        Card::Timer | Card::Size => {}
        Card::Mine => mine::glance(p, m, r),
        Card::Clock => {
            let date = m.now.format("%a %-d %b").to_string();
            let width = (p.measure)(&date, Font::Small).ceil() + 4.0;
            line(p, r.x + 16.0, right - width - 18.0, format_local_hm(m.now.timestamp()), Font::Strong, Align::Left, LABEL);
            line(p, right - width - 14.0, right - 14.0, date, Font::Small, Align::Right, LABEL2);
        }
        Card::Controls => {
            // Lit means on; the state is never colour alone, as off sound and mic are struck through.
            let toggles = [Toggle::Wifi, Toggle::Bluetooth, Toggle::Sound, Toggle::Mic, Toggle::Awake];
            let step = (r.w - 24.0) / toggles.len() as f32;
            for (i, t) in toggles.into_iter().enumerate() {
                let (glyph, _, on) = toggle_look(m, t);
                let color = if on == Some(true) { CREAM } else { Color(1.0, 1.0, 1.0, 0.3) };
                p.icon(r.x + 12.0 + step * (i as f32 + 0.5), mid, glyph, Font::Icon, color);
            }
        }
        Card::Calendar => {
            let now = m.now.timestamp();
            let next = m.events.events.iter().find(|e| !e.all_day && e.end > now);
            match next {
                Some(e) => {
                    let secs = e.start - now;
                    let soon = match secs {
                        ..=0 => "now".to_string(),
                        1..86_400 => format_duration_short((secs as u64).div_ceil(60) * 60),
                        _ => when(e, m.now),
                    };
                    p.dot(r.x + 17.0, mid, 3.5, if secs <= 0 { AMBER } else { MINT });
                    let width = (p.measure)(&soon, Font::Small).ceil() + 4.0;
                    line(p, r.x + 28.0, right - width - 18.0, e.title.clone(), Font::Strong, Align::Left, LABEL);
                    line(p, right - width - 14.0, right - 14.0, soon, Font::Small, Align::Right, LABEL2);
                }
                None => {
                    let note = if m.settings.calendar_url.is_empty() { "No calendar" } else { "Nothing coming up" };
                    icon_line(p, glyph(Card::Calendar), LABEL2, note.to_string());
                }
            }
        }
        // How many, never what: the bar is always on screen.
        Card::Clipboard => {
            let note = match m.clipboard.len() {
                _ if !m.settings.clipboard_history => "History off".to_string(),
                0 => "Nothing copied".to_string(),
                1 => "1 copied item".to_string(),
                n => format!("{n} copied items"),
            };
            icon_line(p, glyph(Card::Clipboard), CYAN, note);
        }
        Card::Music => icon_line(p, glyph(Card::Music), LABEL2, "Nothing playing".to_string()),
        Card::Meeting => icon_line(p, glyph(Card::Meeting), LABEL2, "Meeting mode".to_string()),
        Card::Todo => match crate::todo::ordered(&m.todos).first().filter(|t| !t.done) {
            Some(next) => {
                let when = next.when(m.now.date_naive());
                if when.is_empty() {
                    icon_line(p, glyph(Card::Todo), MINT, next.text.clone());
                } else {
                    p.icon(r.x + 19.0, mid, glyph(Card::Todo), Font::Icon, MINT);
                    let width = (p.measure)(&when, Font::Strong).ceil() + 6.0;
                    line(p, r.x + 34.0, r.x + 34.0 + width, when, Font::Strong, Align::Left, CYAN);
                    line(p, r.x + 40.0 + width, right - 10.0, next.text.clone(), Font::Label, Align::Left, LABEL);
                }
            }
            None => icon_line(p, glyph(Card::Todo), LABEL2, "Nothing to do".to_string()),
        },
        Card::Weather => match &m.weather.data {
            Some(w) => {
                sky(p, r.x + 20.0, mid, 0.9, w.code);
                let temp = format!("{}°", w.temp);
                let width = (p.measure)(&temp, Font::Strong).ceil() + 4.0;
                line(p, r.x + 36.0, r.x + 36.0 + width, temp, Font::Strong, Align::Left, LABEL);
                line(p, r.x + 42.0 + width, right - 10.0, condition(w.code).to_string(), Font::Small, Align::Left, LABEL2);
            }
            None => {
                let note = if m.settings.weather_city.is_empty() { "No city set" } else { "No weather yet" };
                icon_line(p, glyph(Card::Weather), LABEL2, note.to_string());
            }
        },
        Card::System => {
            let s = &m.system;
            let half = r.w / 2.0;
            for (i, (label, value, color)) in
                [("CPU", s.cpu, AMBER), ("RAM", percent(s.mem_used, s.mem_total), Color::hex(0xb48cff))].into_iter().enumerate()
            {
                let x = r.x + half * i as f32;
                p.arc(x + 19.0, mid, 6.5, 0.0, 360.0, 2.4, SURFACE_HOVER);
                p.arc(x + 19.0, mid, 6.5, -90.0, 360.0 * f32::from(value) / 100.0, 2.4, color);
                line(p, x + 31.0, x + half, format!("{label} {value}%"), Font::Strong, Align::Left, LABEL);
            }
        }
        Card::Ask => {
            let note = if m.ai.running { "AI is working…" } else { "Ask AI" };
            icon_line(p, glyph(Card::Ask), CYAN, note.to_string());
        }
        Card::Agents => {
            let fullest = m
                .usage
                .limits
                .iter()
                .flat_map(|(name, list)| list.iter().map(move |w| (name, w)))
                .max_by_key(|(_, w)| w.percent);
            match (fullest, &m.usage.tokens) {
                (Some((name, w)), _) => {
                    let color = match w.percent {
                        95.. => CORAL,
                        80.. => AMBER,
                        _ => CYAN,
                    };
                    p.arc(r.x + 19.0, mid, 6.5, 0.0, 360.0, 2.4, SURFACE_HOVER);
                    p.arc(r.x + 19.0, mid, 6.5, -90.0, 360.0 * f32::from(w.percent) / 100.0, 2.4, color);
                    line(p, r.x + 31.0, right - 10.0, format!("{name} {}%", w.percent), Font::Strong, Align::Left, LABEL);
                }
                (None, Some(t)) => icon_line(p, glyph(Card::Agents), CYAN, format!("{} tokens", count(t.input + t.output))),
                (None, None) => icon_line(p, glyph(Card::Agents), LABEL2, "No usage yet".to_string()),
            }
        }
    }
}

/// Draws the current card, sliding in from where the wheel came from, with the dots beside it.
pub(super) fn show(p: &mut Painter, m: &Model, v: &View, r: Rect, timer: impl FnOnce(&mut Painter, Rect)) {
    let window = Rect::new(r.x, r.y, r.w - RAIL, r.h);
    p.scene.shapes.push(Shape::Clip(window));
    let moved = Rect::new(window.x, window.y + v.slide, window.w, window.h);
    let drawn = p.scene.shapes.len();
    if v.arranging.is_some() {
        mine::arrange(p, m, v, moved);
    } else if v.card == Card::Timer {
        timer(p, moved);
    } else {
        card(p, m, v, moved);
    }
    p.rise(drawn, 0.0);
    p.scene.shapes.push(Shape::Unclip);
    rail(p, m, v, r);
}
