//! The Files page: a shelf for files. Drop them on the island, drag them out again later.

use super::clips::pager;
use super::menu::CARD;
use super::scene::{
    Align, Font, Hit, LABEL, LABEL2, Model, Painter, Rect, SURFACE, SURFACE_HOVER, Shape, View, centre_of, picture, short,
};

/// Cards side by side.
pub(super) const SHOWN: usize = 4;

/// How many places there are to scroll through: the files, and the place to drop more.
pub(super) fn places(m: &Model) -> usize {
    m.shelf.len() + 1
}

pub(super) fn draw(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    let right = area.x + area.w;
    let note = if m.shelf.is_empty() {
        "Drop files on the island, then drag them out wherever you need them"
    } else {
        "Click to open, or drag a file out to copy it where you need it"
    };
    p.text(Rect::new(area.x + 6.0, area.y, 420.0, 28.0), note, Font::Small, Align::Left, LABEL2);
    p.chip(Rect::new(right - 108.0, area.y, 108.0, 28.0), "Choose files", Hit::ChooseFiles, None, LABEL);
    if !m.shelf.is_empty() {
        p.chip(Rect::new(right - 174.0, area.y, 60.0, 28.0), "Clear", Hit::ClearFiles, None, LABEL);
    }

    let first = v.pages.file_scroll.min(places(m).saturating_sub(SHOWN));
    let width = (area.w - 30.0) / SHOWN as f32;
    for (slot, i) in (first..places(m)).take(SHOWN).enumerate() {
        let r = Rect::new(area.x + slot as f32 * (width + 10.0), area.y + 38.0, width, 254.0);
        let drawn = p.scene.shapes.len();
        match m.shelf.get(i) {
            Some(_) => card(p, m, v, r, i),
            None => drop_place(p, r),
        }
        p.rise(drawn, slot as f32 * 0.035);
    }
    if places(m) > SHOWN {
        let foot = Rect::new(area.x, area.y + 38.0, area.w, area.h - 38.0);
        pager(p, foot, format!("{} files", m.shelf.len()), first, SHOWN, places(m), Hit::FileScroll);
    }
}

fn card(p: &mut Painter, m: &Model, v: &View, r: Rect, i: usize) {
    let entry = &m.shelf[i];
    p.fill(r, 16.0, CARD);
    let top = Rect::new(r.x, r.y, r.w, 214.0);
    let hit = Hit::File(i);
    if p.hovered(&hit) {
        p.fill(top, 16.0, SURFACE);
    }
    let preview = Rect::new(r.x + 16.0, r.y + 16.0, r.w - 32.0, 138.0);
    match &entry.thumb {
        Some(thumb) if !entry.missing => picture(p, thumb, preview, 8.0, false),
        _ => {
            let glyph = if entry.missing { '\u{E7BA}' } else if entry.folder { '\u{E8B7}' } else { '\u{E8A5}' };
            p.icon(centre_of(preview), preview.y + preview.h / 2.0, glyph, Font::IconLarge, LABEL2);
        }
    }
    let line = |y: f32| Rect::new(r.x + 8.0, y, r.w - 16.0, 18.0);
    p.text(line(r.y + 166.0), short(&entry.name, 22), Font::Strong, Align::Center, LABEL);
    p.text(line(r.y + 188.0), entry.detail(), Font::Small, Align::Center, LABEL2);
    p.control(top, 16.0, hit);

    let (cx, y) = (centre_of(r), r.y + 234.0);
    p.icon_button(cx - 36.0, y, 13.0, Hit::FileShow(i), '\u{E838}', false, LABEL);
    p.icon_button(cx, y, 13.0, Hit::FileCopy(i), if v.pages.file_copied == Some(i) { '\u{E73E}' } else { '\u{E8C8}' }, false, LABEL);
    p.icon_button(cx + 36.0, y, 13.0, Hit::FileRemove(i), '\u{E711}', false, LABEL);
}

/// The empty card at the end of the shelf.
fn drop_place(p: &mut Painter, r: Rect) {
    p.scene.shapes.push(Shape::Stroke { rect: r, radius: 16.0, color: SURFACE_HOVER, width: 1.5 });
    let cx = centre_of(r);
    p.icon(cx, r.y + 104.0, '\u{E896}', Font::IconLarge, LABEL2);
    p.text(Rect::new(r.x, r.y + 126.0, r.w, 20.0), "Drop files here", Font::Strong, Align::Center, LABEL);
    p.text(Rect::new(r.x, r.y + 148.0, r.w, 18.0), "from Explorer", Font::Small, Align::Center, LABEL2);
}
