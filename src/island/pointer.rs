//! The Pointer page: choose Sundive's mouse pointer and see it before using it.

use super::menu::{CARD, slider};
use super::scene::{
    AMBER, Align, BORDER, Color, Font, Hit, LABEL, LABEL2, Model, Painter, Rect, Shape, View, picture,
};
use crate::cursor::{COLORS, LARGEST, SMALLEST, STYLES, config};

fn swatch(p: &mut Painter, x: f32, y: f32, r: f32, rgb: u32, chosen: bool, hit: Hit) {
    p.dot(x, y, r, Color::hex(rgb));
    let ring = |grow: f32| Rect::new(x - r - grow, y - r - grow, (r + grow) * 2.0, (r + grow) * 2.0);
    // A dark colour would otherwise be lost on the panel.
    p.scene.shapes.push(Shape::Stroke { rect: ring(0.0), radius: r, color: BORDER, width: 1.0 });
    if chosen || p.hovered(&hit) {
        let color = if chosen { AMBER } else { LABEL2 };
        p.scene.shapes.push(Shape::Stroke { rect: ring(3.5), radius: r + 3.5, color, width: 1.8 });
    }
    p.control(Rect::new(x - r, y - r, r * 2.0, r * 2.0), r, hit);
}

pub(super) fn draw(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    let s = &m.settings;
    let now = config(s);
    let label = |p: &mut Painter, y: f32, text: &str| {
        p.text(Rect::new(area.x + 6.0, area.y + y, 66.0, 28.0), text, Font::Label, Align::Left, LABEL2);
    };
    let left = area.x + 80.0;

    p.text(Rect::new(area.x + 6.0, area.y, 240.0, 28.0), "Use Sundive's pointer", Font::Title, Align::Left, LABEL);
    let on = if s.pointer_on { "On" } else { "Off" };
    p.choice(Rect::new(area.x + 292.0, area.y, 70.0, 28.0), on, Hit::PointerOn, s.pointer_on);

    label(p, 44.0, "Style");
    for (i, (_, name)) in STYLES.iter().enumerate() {
        let rect = Rect::new(left + i as f32 * 96.0, area.y + 44.0, 90.0, 28.0);
        p.choice(rect, name, Hit::PointerStyle(i as u8), now.style == i);
    }

    label(p, 88.0, "Color");
    for (i, (rgb, _)) in COLORS.iter().enumerate() {
        let x = left + 11.0 + i as f32 * 35.0;
        swatch(p, x, area.y + 102.0, 11.0, *rgb, now.color == *rgb, Hit::PointerColor(i as u8));
    }

    label(p, 130.0, "Outline");
    p.choice(Rect::new(left, area.y + 130.0, 56.0, 28.0), "Auto", Hit::PointerOutline(0), s.pointer_outline_auto);
    for (i, (rgb, _)) in COLORS.iter().enumerate() {
        let x = left + 76.0 + i as f32 * 27.0;
        let chosen = !s.pointer_outline_auto && now.outline == *rgb;
        swatch(p, x, area.y + 144.0, 8.0, *rgb, chosen, Hit::PointerOutline(i as u8 + 1));
    }

    let size = v.pages.pointer_size.unwrap_or(now.size);
    label(p, 174.0, "Size");
    let level = (size - SMALLEST) as f32 / (LARGEST - SMALLEST) as f32;
    slider(p, Rect::new(left, area.y + 174.0, 218.0, 28.0), level, Hit::PointerSize);
    p.text(Rect::new(left + 228.0, area.y + 174.0, 54.0, 28.0), format!("{size} px"), Font::Label, Align::Right, LABEL);

    let notes = [
        "Only while Sundive runs. When it quits, Windows' own pointers",
        "come back. While these are on, Windows' pointer size and color",
        "settings don't apply. The busy pointers stay Windows' own.",
    ];
    for (i, note) in notes.into_iter().enumerate() {
        let y = area.y + 226.0 + i as f32 * 17.0;
        p.text(Rect::new(area.x + 6.0, y, 366.0, 17.0), note, Font::Small, Align::Left, LABEL2);
    }

    // The same drawings on a dark and a light ground, at about the size they will be.
    let panel = Rect::new(area.x + 386.0, area.y, area.w - 386.0, area.h);
    p.fill(panel, 18.0, CARD);
    let light = Rect::new(panel.x + panel.w / 2.0, panel.y + 8.0, panel.w / 2.0 - 8.0, panel.h - 16.0);
    p.fill(light, 12.0, Color::hex(0xe9e9ee));
    let side = (size as f32).min(56.0);
    for (i, thumb) in v.pages.pointers.iter().take(5).enumerate() {
        let y = panel.y + 14.0 + i as f32 * 59.0 + (56.0 - side) / 2.0;
        for half in [0.0, 1.0] {
            let x = panel.x + panel.w / 4.0 + half * (panel.w / 2.0 - 4.0) - side / 2.0;
            picture(p, thumb, Rect::new(x, y, side, side), 0.0, false);
        }
    }
}
