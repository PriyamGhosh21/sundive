//! My card: the middle view's card that the user fills with their own blocks, and the editor
//! for it and for which cards the middle view holds.

use super::cards::{HEAD, SIDE, TITLE, clip_mark, header, pencil};
use super::home;
use super::pixel;
use super::menu::{CARD, percent, ring, sky, status_icon, when};
use super::scene::{
    AMBER, Align, BORDER, CORAL, CREAM, CYAN, Card, Color, Font, Hit, LABEL, LABEL2, MINT, Model, ON_CREAM, Painter,
    Rect, SURFACE, SURFACE_HOVER, Shape, Toggle, View, Widget, artwork, centre_of, dial_state, picture, short,
    toggle_look,
};
use crate::clipboard::Content;
use crate::feeds::condition;
use crate::media::MediaCmd;
use crate::model::{AgentState, format_duration_short, format_local_hm};

const COLUMNS: usize = 2;
const ROWS: usize = 4;
const TALL: f32 = 66.0;
const GAP: f32 = 10.0;
/// A block in the editor only names itself, so it can be lower.
const EDIT_TALL: f32 = 46.0;
/// A row of chips in the editor.
const CHIP_ROW: f32 = 40.0;
/// The editor's row for choosing a pixel picture.
const ART_ROW: f32 = 44.0;

/// Columns a block takes; every block is one row tall.
fn width(block: Widget) -> usize {
    match block {
        Widget::Music | Widget::Today | Widget::Clipboard | Widget::Controls | Widget::Agents | Widget::Todo => 2,
        Widget::Weather | Widget::Focus | Widget::System | Widget::Clock | Widget::Files => 1,
    }
}

pub(super) fn pack(list: &[Widget]) -> Vec<(Widget, usize, usize)> {
    home::pack(list, COLUMNS, ROWS, width)
}

/// The blocks on the card: the saved ones that are known and have room.
pub(super) fn shown(m: &Model) -> Vec<Widget> {
    let mut list: Vec<Widget> = Vec::new();
    for block in m.settings.my_card.iter().filter_map(|k| Widget::from_key(k)) {
        if !list.contains(&block) {
            list.push(block);
        }
    }
    pack(&list).into_iter().map(|p| p.0).collect()
}

fn rows(list: &[Widget]) -> usize {
    pack(list).iter().map(|p| p.2 + 1).max().unwrap_or(0)
}

/// Whether My card holds something the closed bar shows.
pub(super) fn glances(m: &Model) -> bool {
    shown(m).iter().any(|w| matches!(w, Widget::Clock | Widget::Weather))
}

/// How wide the closed bar has to be for what My card puts in it.
pub(super) fn bar_need(m: &Model) -> f32 {
    let clock = if shown(m).contains(&Widget::Clock) { 100.0 } else { 0.0 };
    let files = if m.shelf.is_empty() { 0.0 } else { 46.0 };
    28.0 + 62.0 + files + clock
}

/// The closed bar when My card is the home card: the weather on the left; on the right the
/// number of files on the shelf, then the day and the time.
pub(super) fn glance(p: &mut Painter, m: &Model, r: Rect) {
    let list = shown(m);
    let mid = r.y + r.h / 2.0;
    let mut right = r.x + r.w - 14.0;
    // Text set against whatever is already on its right.
    let word = |p: &mut Painter, right: &mut f32, text: String, font: Font, color: Color| {
        let width = (p.measure)(&text, font).ceil() + 2.0;
        *right -= width;
        p.text(Rect::new(*right, r.y, width, r.h), text, font, Align::Left, color);
    };
    if list.contains(&Widget::Clock) {
        word(p, &mut right, m.now.format("%p").to_string(), Font::Small, LABEL2);
        right -= 2.0;
        word(p, &mut right, m.now.format("%-I:%M").to_string(), Font::Strong, LABEL);
        right -= 6.0;
        word(p, &mut right, m.now.format("%a").to_string(), Font::Strong, LABEL2);
        right -= 12.0;
    }
    if !m.shelf.is_empty() {
        word(p, &mut right, m.shelf.len().to_string(), Font::Strong, LABEL2);
        p.icon(right - 11.0, mid, '\u{E8B7}', Font::Icon, LABEL2);
    }
    match m.weather.data.as_ref().filter(|_| list.contains(&Widget::Weather)) {
        Some(w) => {
            sky(p, r.x + 21.0, mid, 0.9, w.code);
            p.text(Rect::new(r.x + 36.0, r.y, 40.0, r.h), format!("{}°", w.temp), Font::Strong, Align::Left, LABEL);
        }
        None => {
            let today = if m.tracked_secs >= 60 { format_duration_short(m.tracked_secs) } else { "Focus".to_string() };
            p.dot(r.x + 17.0, mid, 3.5, MINT);
            p.text(Rect::new(r.x + 28.0, r.y, 60.0, r.h), today, Font::Strong, Align::Left, LABEL);
        }
    }
}

/// How tall the card's content is, with a margin.
pub(super) fn height(m: &Model) -> f32 {
    match rows(&shown(m)) {
        0 => 120.0,
        rows => rows as f32 * (TALL + GAP) - GAP,
    }
}

/// How tall the whole middle view is while it is being customised.
pub(super) fn editor_height(m: &Model, v: &View) -> f32 {
    let body = if v.arranging == Some(true) {
        let list = shown(m);
        let spare = Widget::ALL.len() - list.len();
        rows(&list) as f32 * (EDIT_TALL + GAP) + spare.div_ceil(3) as f32 * CHIP_ROW + ART_ROW + 28.0
    } else {
        Card::ALL.len().div_ceil(3) as f32 * CHIP_ROW + 28.0
    };
    (HEAD + 46.0 + body + 14.0).max(super::cards::SHORTEST)
}

fn place(area: Rect, block: Widget, column: usize, row: usize) -> Rect {
    let cell = (area.w - GAP) / COLUMNS as f32;
    let wide = width(block) as f32;
    Rect::new(area.x + column as f32 * (cell + GAP), area.y + row as f32 * (TALL + GAP), cell * wide + GAP * (wide - 1.0), TALL)
}

pub(super) fn draw(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    let list = shown(m);
    if list.is_empty() {
        p.text(Rect::new(area.x, area.y + 20.0, area.w, 20.0), "Your card is empty", Font::Strong, Align::Center, LABEL);
        p.chip(Rect::new(centre_of(area) - 62.0, area.y + 52.0, 124.0, 30.0), "Add blocks", Hit::Arrange, None, LABEL);
        return;
    }
    for (i, (block, column, row)) in pack(&list).into_iter().enumerate() {
        let drawn = p.scene.shapes.len();
        draw_block(p, m, v, block, place(area, block, column, row));
        p.rise(drawn, i as f32 * 0.035);
    }
}

fn draw_block(p: &mut Painter, m: &Model, v: &View, block: Widget, r: Rect) {
    p.fill(r, 16.0, CARD);
    let mid = r.y + r.h / 2.0;
    let right = r.x + r.w;
    let two = |p: &mut Painter, x: f32, w: f32, top: String, under: String| {
        p.text(Rect::new(x, r.y + 15.0, w, 20.0), top, Font::Strong, Align::Left, LABEL);
        p.text(Rect::new(x, r.y + 35.0, w, 17.0), under, Font::Small, Align::Left, LABEL2);
    };
    match block {
        Widget::Clock => {
            p.text(Rect::new(r.x + 12.0, r.y + 8.0, 112.0, 50.0), m.now.format("%-I:%M").to_string(), Font::Timer, Align::Left, LABEL);
            let side = |y: f32| Rect::new(right - 52.0, r.y + y, 42.0, 17.0);
            p.text(side(16.0), m.now.format("%p").to_string(), Font::Strong, Align::Right, AMBER);
            p.text(side(34.0), m.now.format("%a %-d").to_string(), Font::Small, Align::Right, LABEL2);
        }
        Widget::Weather => match &m.weather.data {
            Some(w) => {
                sky(p, r.x + 30.0, mid, 1.3, w.code);
                p.text(Rect::new(r.x + 56.0, r.y + 11.0, r.w - 64.0, 26.0), format!("{}°", w.temp), Font::Metric, Align::Left, LABEL);
                p.text(Rect::new(r.x + 56.0, r.y + 37.0, r.w - 62.0, 17.0), condition(w.code), Font::Small, Align::Left, LABEL2);
            }
            None => {
                p.icon(r.x + 24.0, mid, '\u{E753}', Font::IconLarge, LABEL2);
                two(p, r.x + 46.0, r.w - 52.0, "Weather".into(), if m.settings.weather_city.is_empty() { "No city set" } else { "Not loaded" }.into());
                p.control(r, 16.0, Hit::SetUp);
            }
        },
        Widget::Focus => {
            let (time, _, _) = dial_state(m, v);
            p.text(Rect::new(r.x + 12.0, r.y + 11.0, r.w - 56.0, 26.0), time, Font::Metric, Align::Left, LABEL);
            let running = m.session.as_ref().is_some_and(|s| !s.paused);
            let word = if m.session.is_none() { "Focus" } else if running { "Focusing" } else { "Paused" };
            p.text(Rect::new(r.x + 12.0, r.y + 37.0, r.w - 56.0, 17.0), word, Font::Small, Align::Left, LABEL2);
            p.icon_button(right - 28.0, mid, 17.0, Hit::Cta, if running { '\u{E769}' } else { '\u{E768}' }, true, LABEL);
        }
        Widget::System => {
            let s = &m.system;
            ring(p, r.x + r.w * 0.29, mid, 22.0, s.cpu, AMBER);
            ring(p, r.x + r.w * 0.71, mid, 22.0, percent(s.mem_used, s.mem_total), Color::hex(0xb48cff));
        }
        Widget::Todo => super::todos::block(p, m, r),
        Widget::Files => {
            let Some(first) = m.shelf.first() else {
                p.icon(r.x + 24.0, mid, '\u{E8B7}', Font::IconLarge, LABEL2);
                two(p, r.x + 46.0, r.w - 52.0, "Files".into(), "Choose some".into());
                return p.control(r, 16.0, Hit::ChooseFiles);
            };
            match &first.thumb {
                Some(thumb) => picture(p, thumb, Rect::new(r.x + 8.0, r.y + 13.0, 36.0, 40.0), 6.0, false),
                None => p.icon(r.x + 26.0, mid, '\u{E8A5}', Font::IconLarge, LABEL2),
            }
            let count = if m.shelf.len() == 1 { "1 file".to_string() } else { format!("{} files", m.shelf.len()) };
            two(p, r.x + 50.0, r.w - 58.0, short(&first.name, 14), count);
            p.control(r, 16.0, Hit::File(0));
        }
        Widget::Music => {
            let Some(media) = m.media() else {
                p.icon(r.x + 24.0, mid, '\u{E8D6}', Font::IconLarge, LABEL2);
                two(p, r.x + 46.0, 160.0, "Nothing playing".into(), "Open YouTube Music".into());
                return p.control(r, 16.0, Hit::MusicOpen);
            };
            artwork(p, media, Rect::new(r.x + 10.0, r.y + 10.0, 46.0, 46.0), 10.0);
            two(p, r.x + 64.0, r.w - 188.0, media.title.clone(), media.artist.clone());
            let play = if media.playing { '\u{E769}' } else { '\u{E768}' };
            p.icon_button(right - 100.0, mid, 14.0, Hit::Media(MediaCmd::Previous), '\u{E892}', false, LABEL);
            p.icon_button(right - 62.0, mid, 17.0, Hit::Media(MediaCmd::PlayPause), play, true, LABEL);
            p.icon_button(right - 24.0, mid, 14.0, Hit::Media(MediaCmd::Next), '\u{E893}', false, LABEL);
        }
        Widget::Today => {
            let now = m.now.timestamp();
            let next = m.events.events.iter().enumerate().find(|(_, e)| !e.all_day && e.end > now);
            let Some((index, event)) = next else {
                p.icon(r.x + 24.0, mid, '\u{E787}', Font::IconLarge, LABEL2);
                let note = if m.settings.calendar_url.is_empty() { "No calendar yet" } else { "Nothing coming up" };
                two(p, r.x + 46.0, r.w - 56.0, m.now.format("%A %-d %B").to_string(), note.into());
                return;
            };
            let live = event.start <= now;
            p.fill(Rect::new(r.x + 12.0, r.y + 15.0, 3.0, 36.0), 1.5, if live { AMBER } else { MINT });
            let room = if event.join.is_some() { 100.0 } else { 34.0 };
            let detail = format!("{} · {}", when(event, m.now), format_local_hm(event.start));
            two(p, r.x + 24.0, r.w - room, event.title.clone(), detail);
            if event.join.is_some() {
                p.chip(Rect::new(right - 70.0, mid - 14.0, 58.0, 28.0), "Join", Hit::Join(index), Some((MINT, ON_CREAM)), LABEL);
            }
        }
        Widget::Clipboard => {
            if m.clipboard.is_empty() {
                p.icon(r.x + 24.0, mid, '\u{E77F}', Font::IconLarge, LABEL2);
                let note = if m.settings.clipboard_history { "Nothing copied yet" } else { "History is off" };
                return two(p, r.x + 46.0, r.w - 56.0, "Clipboard".into(), note.into());
            }
            for (i, item) in m.clipboard.iter().take(2).enumerate() {
                let row = Rect::new(r.x + 5.0, r.y + 7.0 + i as f32 * 27.0, r.w - 10.0, 25.0);
                let hit = Hit::Clip(item.id);
                if p.hovered(&hit) {
                    p.fill(row, 11.0, SURFACE_HOVER);
                }
                clip_mark(p, item, row.x + 16.0, row.y + 12.5);
                let words = match &item.content {
                    Content::Text(text) => {
                        let one: String = text.chars().take(160).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
                        short(&one, 40)
                    }
                    Content::Picture(shot) => format!("Picture · {} × {}", shot.width, shot.height),
                };
                p.text(Rect::new(row.x + 32.0, row.y, row.w - 100.0, row.h), words, Font::Label, Align::Left, LABEL);
                if v.copied == Some(item.id) {
                    p.text(Rect::new(row.x + row.w - 66.0, row.y, 58.0, row.h), "Copied", Font::Strong, Align::Right, MINT);
                }
                p.control(row, 11.0, hit);
            }
        }
        Widget::Controls => {
            let toggle = |t: Toggle| {
                let (glyph, _, on) = toggle_look(m, t);
                (glyph, on == Some(true), Hit::Toggle(t))
            };
            let buttons = [
                toggle(Toggle::Wifi),
                toggle(Toggle::Bluetooth),
                toggle(Toggle::Sound),
                toggle(Toggle::Mic),
                toggle(Toggle::Awake),
                ('\u{E722}', false, Hit::Screenshot),
                ('\u{E72E}', false, Hit::Lock),
            ];
            let step = (r.w - 12.0) / buttons.len() as f32;
            for (i, (glyph, on, hit)) in buttons.into_iter().enumerate() {
                p.icon_button(r.x + 6.0 + step * (i as f32 + 0.5), mid, 19.0, hit, glyph, on, LABEL);
            }
        }
        Widget::Agents => {
            let Some(a) = m.agents().first() else {
                p.icon(r.x + 24.0, mid, '\u{E99A}', Font::IconLarge, LABEL2);
                return two(p, r.x + 46.0, r.w - 56.0, "AI agents".into(), "No agents are working".into());
            };
            status_icon(p, a, r.x + 24.0, mid);
            let color = match a.state {
                AgentState::Working => CYAN,
                AgentState::Waiting => AMBER,
                AgentState::Done => MINT,
            };
            p.text(Rect::new(r.x + 46.0, r.y + 15.0, r.w - 92.0, 20.0), super::scene::agent_title(a), Font::Strong, Align::Left, LABEL);
            p.text(Rect::new(r.x + 46.0, r.y + 35.0, r.w - 92.0, 17.0), a.label.clone(), Font::Small, Align::Left, color);
            p.icon_button(right - 24.0, mid, 13.0, Hit::Dismiss(a.id.clone()), '\u{E711}', false, LABEL2);
        }
    }
}

/// The editor that takes the card's place while the middle view is being customised.
pub(super) fn arrange(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    header(p, r, '\u{E70F}', "Customize");
    pencil(p, r.x + r.w - 32.0, r.y + TITLE, true);
    let area = Rect::new(r.x + SIDE, r.y + HEAD, r.w - SIDE * 2.0, r.h - HEAD - 14.0);
    let mine = v.arranging == Some(true);
    let half = (area.w - 10.0) / 2.0;
    p.choice(Rect::new(area.x, area.y, half, 34.0), "My card", Hit::ArrangeTab(true), mine);
    p.choice(Rect::new(area.x + half + 10.0, area.y, half, 34.0), "Which cards show", Hit::ArrangeTab(false), !mine);
    let body = Rect::new(area.x, area.y + 46.0, area.w, area.h - 46.0);
    if mine { blocks(p, m, v.time, body) } else { cards(p, m, body) }
}

fn third(area: Rect, i: usize, y: f32) -> Rect {
    let width = (area.w - 16.0) / 3.0;
    Rect::new(area.x + (i % 3) as f32 * (width + 8.0), y + (i / 3) as f32 * CHIP_ROW, width, 32.0)
}

fn blocks(p: &mut Painter, m: &Model, time: f32, area: Rect) {
    let list = shown(m);
    for (i, (block, column, row)) in pack(&list).into_iter().enumerate() {
        let full = place(area, block, column, row);
        let r = Rect::new(full.x, area.y + row as f32 * (EDIT_TALL + GAP), full.w, EDIT_TALL);
        let drawn = p.scene.shapes.len();
        p.fill(r, 16.0, CARD);
        p.scene.shapes.push(Shape::Stroke { rect: r, radius: 16.0, color: BORDER, width: 1.2 });
        p.text(r, block.title(), Font::Strong, Align::Center, LABEL);
        let (x, y) = (r.x + r.w - 18.0, r.y + r.h / 2.0);
        let remove = Hit::RemoveBlock(block);
        p.dot(x, y, 11.0, if p.hovered(&remove) { CORAL.alpha(0.82) } else { CORAL });
        p.line((x - 4.5, y), (x + 4.5, y), 2.0, ON_CREAM);
        p.control(Rect::new(x - 11.0, y - 11.0, 22.0, 22.0), 11.0, remove);
        if i > 0 {
            p.icon_button(r.x + 18.0, y, 11.0, Hit::MoveBlock(block), '\u{E76B}', false, LABEL);
        }
        p.rise(drawn, i as f32 * 0.03);
    }
    let y = area.y + rows(&list) as f32 * (EDIT_TALL + GAP);
    let spare: Vec<Widget> = Widget::ALL.into_iter().filter(|w| !list.contains(w)).collect();
    for (i, block) in spare.into_iter().enumerate() {
        let rect = third(area, i, y);
        let mut with = list.clone();
        with.push(block);
        if pack(&with).len() == with.len() {
            p.chip(rect, &format!("+  {}", block.title()), Hit::AddBlock(block), None, LABEL);
        } else {
            p.scene.shapes.push(Shape::Stroke { rect, radius: 14.0, color: SURFACE, width: 1.0 });
            p.text(rect, format!("{} · full", block.title()), Font::Small, Align::Center, LABEL2.alpha(0.45));
        }
    }
    let time = if m.reduce_motion { 0.0 } else { time };
    art_row(p, m, time, Rect::new(area.x, area.y + area.h - 18.0 - ART_ROW, area.w, 30.0));
    let note = "Remove with −, move forward with ‹";
    p.text(Rect::new(area.x, area.y + area.h - 18.0, area.w, 18.0), note, Font::Small, Align::Left, LABEL2);
}

/// Which pixel picture the closed bar shows, if any. Each moves here as it will in the bar.
fn art_row(p: &mut Painter, m: &Model, time: f32, r: Rect) {
    p.text(Rect::new(r.x, r.y, 74.0, r.h), "Pixel art", Font::Label, Align::Left, LABEL2);
    let chosen = pixel::from_key(&m.settings.bar_art).map(|art| art.key);
    p.choice(Rect::new(r.x + 78.0, r.y + 1.0, 44.0, 28.0), "Off", Hit::BarArt(0), chosen.is_none());
    for (i, art) in pixel::ART.iter().enumerate() {
        let tile = Rect::new(r.x + 128.0 + i as f32 * 39.0, r.y, 34.0, r.h);
        let hit = Hit::BarArt(i as u8 + 1);
        let on = chosen == Some(art.key);
        let fill = if on { CREAM.alpha(0.16) } else if p.hovered(&hit) { SURFACE_HOVER } else { SURFACE };
        p.fill(tile, 10.0, fill);
        if on {
            p.scene.shapes.push(Shape::Stroke { rect: tile, radius: 10.0, color: CREAM, width: 1.2 });
        }
        pixel::draw(p, art, tile.x + 6.0, tile.y + 4.0, time);
        p.control(tile, 10.0, hit);
    }
}

/// Every card: the chosen ones first, in order, each with a button to move it forward.
fn cards(p: &mut Painter, m: &Model, area: Rect) {
    let chosen = m.cards();
    let rest = Card::ALL.into_iter().filter(|c| !chosen.contains(c));
    for (i, card) in chosen.iter().copied().chain(rest).enumerate() {
        let rect = third(area, i, area.y);
        let on = i < chosen.len();
        let toggle = Hit::ShowCard(card);
        let radius = rect.h / 2.0;
        if on {
            p.fill(rect, radius, CREAM.alpha(if p.hovered(&toggle) { 0.24 } else { 0.16 }));
            p.scene.shapes.push(Shape::Stroke { rect, radius, color: CREAM, width: 1.2 });
        } else {
            p.fill(rect, radius, if p.hovered(&toggle) { SURFACE_HOVER } else { SURFACE });
        }
        // The first has nowhere to move to.
        let movable = on && i > 0;
        let name = Rect::new(rect.x + if movable { 24.0 } else { 0.0 }, rect.y, rect.w - if movable { 26.0 } else { 0.0 }, rect.h);
        let font = if on { Font::Strong } else { Font::Label };
        p.text(name, card.title(), font, Align::Center, if on { CREAM } else { LABEL2 });
        p.control(name, radius, toggle);
        if movable {
            p.icon_button(rect.x + 16.0, rect.y + 16.0, 11.0, Hit::MoveCard(card), '\u{E76B}', false, LABEL);
        }
    }
    let note = "Press a card to show or hide it; ‹ moves it forward";
    p.text(Rect::new(area.x, area.y + area.h - 18.0, area.w, 18.0), note, Font::Small, Align::Left, LABEL2);
}
