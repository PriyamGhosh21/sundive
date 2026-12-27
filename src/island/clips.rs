//! The Clipboard page: filters and a search down the left, one card for each copy.

use super::menu::CARD;
use super::scene::{
    Align, Color, Font, Hit, LABEL, LABEL2, MINT, Model, Painter, Rect, SURFACE, SURFACE_HOVER, Shape, View,
    centre_of, picture, short,
};
use crate::approvals::wrap;
use crate::clipboard::{Content, Item, Kind, Transform, color};

const FILTERS: [(&str, Option<Kind>); 7] = [
    ("All", None),
    ("Pinned", None),
    ("Text", Some(Kind::Text)),
    ("Links", Some(Kind::Link)),
    ("Images", Some(Kind::Picture)),
    ("Colors", Some(Kind::Color)),
    ("Code", Some(Kind::Code)),
];
/// Cards side by side.
pub(super) const SHOWN: usize = 3;

fn passes(item: &Item, filter: u8) -> bool {
    match filter {
        1 => item.pinned,
        f => FILTERS.get(f as usize).and_then(|(_, kind)| *kind).is_none_or(|kind| item.kind() == kind),
    }
}

/// What the page lists, pinned ones first.
pub(super) fn matching<'a>(items: &'a [Item], filter: u8, search: &str) -> Vec<&'a Item> {
    let wanted = search.trim().to_lowercase();
    let mut out: Vec<&Item> = items
        .iter()
        .filter(|item| passes(item, filter))
        .filter(|item| {
            wanted.is_empty()
                || matches!(&item.content, Content::Text(t) if t.to_lowercase().contains(&wanted))
        })
        .collect();
    out.sort_by_key(|item| !item.pinned);
    out
}

fn age(at: i64, now: i64) -> String {
    match (now - at).max(0) {
        0..60 => "now".to_string(),
        s @ 60..3600 => format!("{}m ago", s / 60),
        s @ 3600..86_400 => format!("{}h ago", s / 3600),
        s => format!("{}d ago", s / 86_400),
    }
}

pub(super) fn draw(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    let side = Rect::new(area.x, area.y, 128.0, area.h);
    sidebar(p, m, v, side);
    let main = Rect::new(area.x + 140.0, area.y, area.w - 140.0, area.h);

    let note = |p: &mut Painter, glyph: char, words: &str| {
        p.icon(centre_of(main), main.y + 120.0, glyph, Font::IconLarge, LABEL2);
        p.text(Rect::new(main.x, main.y + 144.0, main.w, 20.0), words, Font::Label, Align::Center, LABEL2);
    };
    if !m.settings.clipboard_history {
        return note(p, '\u{E77F}', "Clipboard history is off");
    }
    if m.clipboard.is_empty() {
        note(p, '\u{E77F}', "Copy text or a picture and it shows up here");
        let kept = "Kept in memory only, and gone when you quit";
        return p.text(Rect::new(main.x, main.y + 168.0, main.w, 18.0), kept, Font::Small, Align::Center, LABEL2);
    }
    let items = matching(&m.clipboard, v.pages.filter, &v.pages.search);
    if items.is_empty() {
        return note(p, '\u{E721}', "Nothing matches");
    }

    let first = v.pages.clip_scroll.min(items.len().saturating_sub(SHOWN));
    let width = (main.w - 18.0) / SHOWN as f32;
    for (i, item) in items.iter().skip(first).take(SHOWN).enumerate() {
        let r = Rect::new(main.x + i as f32 * (width + 9.0), main.y, width, main.h - 30.0);
        let drawn = p.scene.shapes.len();
        card(p, m, v, r, item);
        p.rise(drawn, i as f32 * 0.035);
    }
    let range = format!("{}–{} of {}", first + 1, (first + SHOWN).min(items.len()), items.len());
    pager(p, main, range, first, SHOWN, items.len(), Hit::ClipScroll);
}

/// A note on what is in view and the arrows, along the bottom of `r`.
pub(super) fn pager(p: &mut Painter, r: Rect, note: String, first: usize, shown: usize, total: usize, step: fn(i32) -> Hit) {
    let y = r.y + r.h - 11.0;
    p.text(Rect::new(r.x + 4.0, y - 9.0, 120.0, 18.0), note, Font::Small, Align::Left, LABEL2);
    if total <= shown {
        return;
    }
    let right = r.x + r.w;
    p.icon_button(right - 40.0, y, 11.0, step(-1), '\u{E76B}', false, if first > 0 { LABEL } else { LABEL2 });
    p.icon_button(right - 12.0, y, 11.0, step(1), '\u{E76C}', false, if first + shown < total { LABEL } else { LABEL2 });
}

fn sidebar(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    let field = Rect::new(r.x, r.y, r.w, 30.0);
    let searching = v.pages.searching;
    p.fill(field, 10.0, if searching || p.hovered(&Hit::ClipSearch) { SURFACE_HOVER } else { SURFACE });
    if searching {
        p.scene.shapes.push(Shape::Stroke { rect: field, radius: 10.0, color: LABEL2, width: 1.2 });
    }
    p.icon(field.x + 15.0, field.y + 15.0, '\u{E721}', Font::Icon, LABEL2);
    let typed = &v.pages.search;
    let shown = match (typed.is_empty(), searching) {
        (true, false) => "Search".to_string(),
        (_, false) => short(typed, 13),
        (_, true) => {
            // The end of a long search stays in view.
            let skipped = typed.chars().count().saturating_sub(12);
            format!("{}|", typed.chars().skip(skipped).collect::<String>())
        }
    };
    let ink = if typed.is_empty() { LABEL2 } else { LABEL };
    p.text(Rect::new(field.x + 29.0, field.y, field.w - 34.0, field.h), shown, Font::Label, Align::Left, ink);
    p.control(field, 10.0, Hit::ClipSearch);

    for (i, (name, _)) in FILTERS.iter().enumerate() {
        let row = Rect::new(r.x, r.y + 38.0 + i as f32 * 30.0, r.w, 27.0);
        let hit = Hit::ClipFilter(i as u8);
        let chosen = v.pages.filter as usize == i;
        let count = m.clipboard.iter().filter(|item| passes(item, i as u8)).count();
        if chosen {
            p.fill(row, 9.0, SURFACE_HOVER);
        } else if p.hovered(&hit) {
            p.fill(row, 9.0, SURFACE);
        }
        let ink = if chosen { LABEL } else if count == 0 { LABEL2.alpha(0.4) } else { LABEL2 };
        let font = if chosen { Font::Strong } else { Font::Label };
        p.text(Rect::new(row.x + 10.0, row.y, 80.0, row.h), *name, font, Align::Left, ink);
        if count > 0 {
            p.text(Rect::new(row.x + row.w - 40.0, row.y, 30.0, row.h), count.to_string(), Font::Small, Align::Right, LABEL2);
        }
        p.control(row, 9.0, hit);
    }

    let on = m.settings.clipboard_history;
    p.choice(Rect::new(r.x, r.y + 256.0, r.w, 28.0), if on { "History on" } else { "History off" }, Hit::ClipHistory, on);
    if m.clipboard.iter().any(|i| !i.pinned) {
        p.chip(Rect::new(r.x, r.y + 290.0, r.w, 28.0), "Clear unpinned", Hit::ClearClips, None, LABEL);
    }
}

fn card(p: &mut Painter, m: &Model, v: &View, r: Rect, item: &Item) {
    p.fill(r, 16.0, CARD);
    let kind = item.kind();
    let (glyph, name) = match kind {
        Kind::Text => ('\u{E8D2}', "Text"),
        Kind::Link => ('\u{E71B}', "Link"),
        Kind::Picture => ('\u{E91B}', "Image"),
        Kind::Color => ('\u{E790}', "Color"),
        Kind::Code => ('\u{E943}', "Code"),
    };
    p.icon(r.x + 16.0, r.y + 18.0, glyph, Font::Icon, LABEL2);
    p.text(Rect::new(r.x + 29.0, r.y + 7.0, 60.0, 22.0), name, Font::Strong, Align::Left, LABEL);
    let pin = if item.pinned { '\u{E840}' } else { '\u{E718}' };
    p.icon_button(r.x + r.w - 40.0, r.y + 18.0, 11.0, Hit::ClipPin(item.id), pin, item.pinned, LABEL2);
    p.icon_button(r.x + r.w - 15.0, r.y + 18.0, 11.0, Hit::ClipRemove(item.id), '\u{E711}', false, LABEL2);
    p.text(Rect::new(r.x + 12.0, r.y + 30.0, r.w - 24.0, 15.0), age(item.at, m.now.timestamp()), Font::Small, Align::Left, LABEL2);

    // The body of the card copies the item again.
    let body = Rect::new(r.x + 8.0, r.y + 49.0, r.w - 16.0, r.h - 90.0);
    let hit = Hit::Clip(item.id);
    p.fill(body, 11.0, if p.hovered(&hit) { SURFACE_HOVER } else { Color(1.0, 1.0, 1.0, 0.035) });
    let inner = Rect::new(body.x + 8.0, body.y + 6.0, body.w - 16.0, body.h - 12.0);
    let line = |i: usize| Rect::new(inner.x, inner.y + i as f32 * 16.0, inner.w, 16.0);
    let rows = (inner.h / 16.0) as usize;
    match &item.content {
        Content::Picture(shot) => picture(p, &shot.thumb, inner, 8.0, false),
        Content::Text(text) if kind == Kind::Color => {
            let (red, green, blue) = color(text).unwrap_or_default();
            let swatch = Rect::new(inner.x, inner.y + 4.0, inner.w, inner.h - 34.0);
            p.fill(swatch, 10.0, Color(f32::from(red) / 255.0, f32::from(green) / 255.0, f32::from(blue) / 255.0, 1.0));
            p.scene.shapes.push(Shape::Stroke { rect: swatch, radius: 10.0, color: SURFACE_HOVER, width: 1.0 });
            let under = Rect::new(inner.x, swatch.y + swatch.h + 8.0, inner.w, 18.0);
            p.text(under, short(text.trim(), 22), Font::Strong, Align::Center, LABEL);
        }
        Content::Text(text) if kind == Kind::Code => {
            let start: String = text.chars().take(1200).collect();
            for (i, code) in start.lines().take(rows).enumerate() {
                p.text(line(i), code.replace('\t', "  "), Font::Mono, Align::Left, LABEL);
            }
        }
        Content::Text(text) => {
            let start: String = text.trim().chars().take(600).collect();
            let ink = if kind == Kind::Link { super::scene::CYAN } else { LABEL };
            let lines = wrap(&start, 23);
            let cut = lines.len() > rows;
            for (i, words) in lines.into_iter().take(rows).enumerate() {
                let words = if cut && i + 1 == rows { "…".to_string() } else { words.trim_start().to_string() };
                p.text(line(i), words, Font::Label, Align::Left, ink);
            }
        }
    }
    if v.copied == Some(item.id) {
        let badge = Rect::new(centre_of(body) - 38.0, body.y + body.h - 30.0, 76.0, 24.0);
        p.fill(badge, 12.0, Color::hex(0x103126));
        p.text(badge, "Copied", Font::Strong, Align::Center, MINT);
    }
    p.control(body, 11.0, hit);

    let y = r.y + r.h - 35.0;
    let mut x = r.x + 8.0;
    let mut chip = |p: &mut Painter, width: f32, label: &str, hit: Hit| {
        p.chip(Rect::new(x, y, width, 27.0), label, hit, None, LABEL);
        x += width + 5.0;
    };
    let third = (r.w - 26.0) / 3.0;
    let copy_as = |how| Hit::ClipAs(item.id, how);
    match kind {
        Kind::Text => {
            chip(p, 36.0, "AA", copy_as(Transform::Upper));
            chip(p, 36.0, "aa", copy_as(Transform::Lower));
            chip(p, 68.0, "One line", copy_as(Transform::OneLine));
        }
        Kind::Color => {
            chip(p, third, "Hex", copy_as(Transform::Hex));
            chip(p, third, "RGB", copy_as(Transform::Rgb));
            chip(p, third, "HSL", copy_as(Transform::Hsl));
        }
        Kind::Link => chip(p, 68.0, "Open", Hit::ClipOpen(item.id)),
        Kind::Code => chip(p, 76.0, "One line", copy_as(Transform::OneLine)),
        Kind::Picture => {
            if let Content::Picture(shot) = &item.content {
                let size = format!("{} × {}", shot.width, shot.height);
                p.text(Rect::new(x + 4.0, y, r.w - 24.0, 27.0), size, Font::Small, Align::Left, LABEL2);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_filters_searches_and_puts_pins_first() {
        let mut items = vec![Item::text("hello there", 3), Item::text("#ff0000", 2), Item::text("Hello again", 1)];
        items[2].pinned = true;
        let texts = |filter, search| {
            matching(&items, filter, search)
                .iter()
                .map(|i| match &i.content { Content::Text(t) => t.to_string(), _ => String::new() })
                .collect::<Vec<_>>()
        };
        assert_eq!(texts(0, ""), ["Hello again", "hello there", "#ff0000"]);
        assert_eq!(texts(1, ""), ["Hello again"]);
        assert_eq!(texts(5, ""), ["#ff0000"]);
        assert_eq!(texts(0, " HELLO "), ["Hello again", "hello there"]);
        assert_eq!(age(0, 250), "4m ago");
    }
}
