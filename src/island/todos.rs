//! The to-do list as it is drawn: on its card, on its page and as a block.

use super::cards::listening;
use super::clips::pager;
use super::scene::{
    Align, CORAL, CREAM, CYAN, Font, Hit, LABEL, LABEL2, MINT, Model, ON_CREAM, Painter, Rect, SURFACE, SURFACE_HOVER,
    Shape, View, centre_of,
};
use crate::assistant::Mic;
use crate::todo::{self, Todo};

/// Rows the card shows before it offers the page.
const ON_CARD: usize = 5;
const ROW: f32 = 34.0;
/// The card has more room between its rows than the page.
const CARD_ROW: f32 = 40.0;
/// Rows in each of the page's two columns.
const IN_COLUMN: usize = 6;
pub(super) const PAGE_ROWS: usize = IN_COLUMN * 2;

const EXAMPLE: &str = "“Join the meeting at 5, then build the app at 6”";

/// `text` cut down until it fits in `width`.
fn fit(p: &Painter, text: &str, font: Font, width: f32) -> String {
    if (p.measure)(text, font) <= width {
        return text.to_string();
    }
    let mut cut: String = text.to_string();
    while cut.pop().is_some() && (p.measure)(&format!("{cut}…"), font) > width {}
    format!("{}…", cut.trim_end())
}

/// The box a task is typed into, with a button to say it instead.
fn entry(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    let typed = !v.note.trim().is_empty();
    let field = Rect::new(r.x, r.y, r.w - if typed { 120.0 } else { 88.0 }, r.h);
    p.fill(field, 10.0, if v.noting { SURFACE_HOVER } else { SURFACE });
    if v.noting {
        p.scene.shapes.push(Shape::Stroke { rect: field, radius: 10.0, color: CREAM, width: 1.2 });
    }
    let (mut shown, color) = if v.note.is_empty() && !v.noting {
        let wait = if m.reading > 0 { "Reading with AI…" } else { "Add a task…" };
        (wait.to_string(), LABEL2)
    } else {
        (v.note.clone(), LABEL)
    };
    if v.noting {
        shown.push('|');
    }
    // The end of a long task stays in view.
    let room = field.w - 20.0;
    while shown.chars().count() > 1 && (p.measure)(&shown, Font::Label) > room {
        shown.remove(0);
    }
    p.text(Rect::new(field.x + 10.0, field.y, room, field.h), shown, Font::Label, Align::Left, color);
    p.control(field, 10.0, Hit::TodoInput);

    let (right, mid) = (r.x + r.w, r.y + r.h / 2.0);
    if typed {
        p.icon_button(right - 98.0, mid, 14.0, Hit::TodoAdd, '\u{E710}', true, LABEL);
    }
    let ai = m.settings.todo_ai.then_some((CREAM, ON_CREAM));
    let label = if m.settings.todo_ai { "✓ AI" } else { "AI" };
    p.chip(Rect::new(right - 80.0, mid - 13.0, 44.0, 26.0), label, Hit::TodoAi, ai, LABEL2);
    p.icon_button(right - 16.0, mid, 15.0, Hit::TodoMic, '\u{E720}', false, CYAN);
}

/// One task: pressing it ticks it off.
fn row(p: &mut Painter, m: &Model, r: Rect, task: &Todo, remove: bool) {
    let mid = r.y + r.h / 2.0;
    let toggle = Hit::TodoToggle(task.id);
    let body = Rect::new(r.x, r.y, r.w - if remove { 28.0 } else { 0.0 }, r.h);
    if p.hovered(&toggle) {
        p.fill(body, 10.0, SURFACE);
    }
    let cx = r.x + 14.0;
    if task.done {
        p.dot(cx, mid, 8.0, MINT);
        p.icon(cx, mid, '\u{E73E}', Font::Icon, ON_CREAM);
    } else {
        let ring = Rect::new(cx - 8.0, mid - 8.0, 16.0, 16.0);
        p.scene.shapes.push(Shape::Stroke { rect: ring, radius: 8.0, color: LABEL2, width: 1.4 });
    }
    let when = task.when(m.now.date_naive());
    let wide = if when.is_empty() { 0.0 } else { (p.measure)(&when, Font::Small).ceil() + 6.0 };
    let end = body.x + body.w - 6.0;
    let color = if task.done {
        LABEL2
    } else if task.late(m.now.timestamp()) {
        CORAL
    } else {
        CYAN
    };
    if wide > 0.0 {
        p.text(Rect::new(end - wide, r.y, wide, r.h), when, Font::Small, Align::Right, color);
    }
    let room = (end - wide - 6.0 - (r.x + 30.0)).max(0.0);
    let text = fit(p, &task.text, Font::Label, room);
    p.text(Rect::new(r.x + 30.0, r.y, room, r.h), text, Font::Label, Align::Left, if task.done { LABEL2 } else { LABEL });
    p.control(body, 10.0, toggle);
    if remove {
        p.icon_button(r.x + r.w - 13.0, mid, 11.0, Hit::TodoRemove(task.id), '\u{E711}', false, LABEL2);
    }
}

fn nothing(p: &mut Painter, area: Rect, y: f32) {
    p.icon(centre_of(area), y + 24.0, '\u{E9D5}', Font::IconLarge, LABEL2);
    let line = |y: f32| Rect::new(area.x, y, area.w, 18.0);
    p.text(line(y + 46.0), "Type a task, or press the mic and say it", Font::Label, Align::Center, LABEL);
    p.text(line(y + 68.0), EXAMPLE, Font::Small, Align::Center, LABEL2);
}

/// How tall the card's content is.
pub(super) fn height(m: &Model) -> f32 {
    let rows = m.todos.len().min(ON_CARD) as f32;
    let more = if m.todos.len() > ON_CARD { 34.0 } else { 0.0 };
    if m.todos.is_empty() { 164.0 } else { 54.0 + rows * CARD_ROW + more }
}

pub(super) fn card(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    entry(p, m, v, Rect::new(area.x, area.y, area.w, 40.0));
    if m.todos.is_empty() {
        return nothing(p, area, area.y + 60.0);
    }
    let list = todo::ordered(&m.todos);
    for (i, task) in list.iter().take(ON_CARD).enumerate() {
        let drawn = p.scene.shapes.len();
        row(p, m, Rect::new(area.x, area.y + 54.0 + i as f32 * CARD_ROW, area.w, CARD_ROW - 4.0), task, true);
        p.rise(drawn, i as f32 * 0.03);
    }
    if list.len() > ON_CARD {
        let label = format!("{} more", list.len() - ON_CARD);
        let at = Rect::new(centre_of(area) - 60.0, area.y + 54.0 + ON_CARD as f32 * CARD_ROW + 4.0, 120.0, 30.0);
        p.chip(at, &label, Hit::TodoAll, None, LABEL);
    }
}

pub(super) fn page(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    if m.ai.mic != Mic::Off && m.ai.dictating {
        let inside = Rect::new(area.x, area.y + 60.0, area.w, area.h - 60.0);
        return listening(p, m, v, inside, Rect::new(area.x + area.w - 60.0, inside.y + 2.0, 60.0, 28.0));
    }
    entry(p, m, v, Rect::new(area.x, area.y, area.w, 32.0));
    if m.todos.is_empty() {
        return nothing(p, area, area.y + 80.0);
    }
    let list = todo::ordered(&m.todos);
    let first = v.pages.todo_scroll.min(list.len().saturating_sub(PAGE_ROWS));
    let width = (area.w - 12.0) / 2.0;
    for (slot, task) in list.iter().skip(first).take(PAGE_ROWS).enumerate() {
        let (column, line) = (slot / IN_COLUMN, slot % IN_COLUMN);
        let at = Rect::new(area.x + column as f32 * (width + 12.0), area.y + 42.0 + line as f32 * ROW, width, ROW - 2.0);
        row(p, m, at, task, true);
    }

    let foot = area.y + area.h - 28.0;
    let open = todo::open(&m.todos);
    let note = format!("{open} to do · {} done", m.todos.len() - open);
    if list.len() > PAGE_ROWS {
        let strip = Rect::new(area.x, area.y, area.w - 150.0, area.h);
        pager(p, strip, note, first, PAGE_ROWS, list.len(), Hit::TodoScroll);
    } else {
        p.text(Rect::new(area.x + 4.0, foot, 200.0, 28.0), note, Font::Small, Align::Left, LABEL2);
    }
    if list.len() > open {
        p.chip(Rect::new(area.x + area.w - 124.0, foot, 124.0, 28.0), "Clear finished", Hit::TodoClear, None, LABEL);
    }
}

/// The next few tasks in a small block of the Home page or My card.
pub(super) fn block(p: &mut Painter, m: &Model, r: Rect) {
    // A tall block names itself, as the others on the Home page do.
    let head = if r.h >= 100.0 { 24.0 } else { 0.0 };
    let rows = (((r.h - head - 6.0) / 26.0) as usize).clamp(1, 4);
    let list: Vec<&Todo> = todo::ordered(&m.todos).into_iter().filter(|t| !t.done).take(rows).collect();
    if head > 0.0 {
        let title = match todo::open(&m.todos) {
            0 => "To-do".to_string(),
            n => format!("To-do · {n}"),
        };
        p.text(Rect::new(r.x + 14.0, r.y + 8.0, r.w - 28.0, 16.0), title, Font::Small, Align::Left, LABEL2);
    }
    if list.is_empty() {
        let mid = r.y + r.h / 2.0;
        p.icon(r.x + 24.0, mid, '\u{E9D5}', Font::IconLarge, LABEL2);
        p.text(Rect::new(r.x + 46.0, r.y, r.w - 54.0, r.h), "Nothing to do", Font::Strong, Align::Left, LABEL);
        return p.control(r, 16.0, Hit::TodoAll);
    }
    let top = if head > 0.0 { r.y + head + 4.0 } else { r.y + (r.h - list.len() as f32 * 26.0) / 2.0 };
    for (i, task) in list.into_iter().enumerate() {
        row(p, m, Rect::new(r.x + 4.0, top + i as f32 * 26.0, r.w - 8.0, 26.0), task, false);
    }
}
