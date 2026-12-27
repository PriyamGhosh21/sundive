//! Sundive's own mouse pointers. While they are on, they replace Windows' pointers for this
//! session only; nothing is written to the registry, and `restore` brings the user's own back.

use std::f32::consts::FRAC_PI_4;
use std::path::PathBuf;

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, HCURSOR, ICONINFO, SPI_SETCURSORS, SYSTEM_CURSOR_ID, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SetSystemCursor, SystemParametersInfoW,
};

use crate::model::Settings;
use crate::picture::Thumb;

pub const STYLES: [(&str, &str); 3] = [("classic", "Classic"), ("dart", "Dart"), ("dot", "Dot")];
/// The pointer colours on offer, the first being Windows' own white.
pub const COLORS: [(u32, &str); 8] = [
    (0xffffff, "White"),
    (0x111114, "Black"),
    (0xf2aa5b, "Amber"),
    (0xff7b7b, "Coral"),
    (0x5ad8ac, "Mint"),
    (0x5ac8fa, "Sky"),
    (0xb48cff, "Lilac"),
    (0xff8fc7, "Pink"),
];
pub const SMALLEST: u32 = 24;
pub const LARGEST: u32 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub style: usize,
    pub color: u32,
    pub outline: u32,
    /// Pixels at 100% display scaling.
    pub size: u32,
}

/// Black around a light pointer and white around a dark one.
fn contrasting(color: u32) -> u32 {
    let [_, r, g, b] = color.to_be_bytes();
    let light = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    if light > 128.0 { 0x111114 } else { 0xffffff }
}

pub fn config(s: &Settings) -> Config {
    let color = s.pointer_color & 0xff_ffff;
    Config {
        style: STYLES.iter().position(|(key, _)| *key == s.pointer_style).unwrap_or(0),
        color,
        outline: if s.pointer_outline_auto { contrasting(color) } else { s.pointer_outline & 0xff_ffff },
        size: s.pointer_size.clamp(SMALLEST, LARGEST),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Arrow,
    Hand,
    Text,
    Cross,
    Move,
    SizeNs,
    SizeWe,
    SizeNwse,
    SizeNesw,
    No,
}

/// Each shape and the Windows pointer it stands in for. The busy pointers stay Windows' own,
/// which are animated.
const REPLACED: [(Shape, u32); 10] = [
    (Shape::Arrow, 32512),
    (Shape::Text, 32513),
    (Shape::Cross, 32515),
    (Shape::SizeNwse, 32642),
    (Shape::SizeNesw, 32643),
    (Shape::SizeWe, 32644),
    (Shape::SizeNs, 32645),
    (Shape::Move, 32646),
    (Shape::No, 32648),
    (Shape::Hand, 32649),
];

/// A piece of a drawing, in a 32 by 32 square.
enum Part {
    Polygon(Vec<(f32, f32)>),
    Disc((f32, f32), f32),
    Ring((f32, f32), f32, f32),
}

impl Part {
    /// Distance to the edge: negative inside.
    fn distance(&self, x: f32, y: f32) -> f32 {
        match self {
            Part::Disc(c, r) => (x - c.0).hypot(y - c.1) - r,
            Part::Ring(c, r, width) => ((x - c.0).hypot(y - c.1) - r).abs() - width / 2.0,
            Part::Polygon(points) => {
                let (mut nearest, mut inside) = (f32::MAX, false);
                let mut a = points[points.len() - 1];
                for &b in points {
                    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
                    nearest = nearest.min((x - a.0 - t * dx).hypot(y - a.1 - t * dy));
                    if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) / (b.1 - a.1) * dx {
                        inside = !inside;
                    }
                    a = b;
                }
                if inside { -nearest } else { nearest }
            }
        }
    }
}

fn bar(x: f32, y: f32, w: f32, h: f32) -> Part {
    Part::Polygon(vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
}

/// A two-headed arrow through the middle, turned by `angle`.
fn double_arrow(angle: f32) -> Part {
    let points = [
        (16.0, 2.0),
        (22.0, 9.5),
        (17.8, 9.5),
        (17.8, 22.5),
        (22.0, 22.5),
        (16.0, 30.0),
        (10.0, 22.5),
        (14.2, 22.5),
        (14.2, 9.5),
        (10.0, 9.5),
    ];
    let (sin, cos) = angle.sin_cos();
    let turned = points.map(|(x, y): (f32, f32)| {
        let (x, y) = (x - 16.0, y - 16.0);
        (16.0 + x * cos - y * sin, 16.0 + x * sin + y * cos)
    });
    Part::Polygon(turned.to_vec())
}

/// The drawing and the point of it that does the clicking.
fn drawing(shape: Shape, style: usize) -> (Vec<Part>, (f32, f32)) {
    let poly = |points: &[(f32, f32)]| Part::Polygon(points.to_vec());
    let middle = (16.0, 16.0);
    match shape {
        Shape::Arrow => match style {
            1 => (vec![poly(&[(2.0, 2.0), (23.0, 10.5), (13.8, 13.8), (10.5, 23.0)])], (2.0, 2.0)),
            2 => (vec![Part::Disc((10.0, 10.0), 7.5)], (10.0, 10.0)),
            _ => (
                vec![poly(&[(2.0, 2.0), (2.0, 23.0), (7.2, 18.2), (10.8, 26.2), (14.8, 24.4), (11.3, 16.6), (18.4, 16.4)])],
                (2.0, 2.0),
            ),
        },
        Shape::Hand => (
            vec![poly(&[
                (10.4, 3.4), (11.4, 2.2), (13.0, 1.8), (14.6, 2.4), (15.4, 3.8), (15.4, 12.0), (17.4, 11.2),
                (19.2, 12.2), (20.8, 11.8), (22.8, 13.2), (24.6, 13.0), (26.4, 14.6), (26.4, 21.0), (23.6, 29.0),
                (13.2, 29.0), (5.6, 19.8), (5.4, 17.6), (7.0, 16.4), (8.8, 16.8), (10.4, 18.6),
            ])],
            (13.0, 2.0),
        ),
        Shape::Text => (vec![bar(14.9, 5.0, 2.2, 22.0), bar(10.5, 3.5, 11.0, 2.4), bar(10.5, 26.1, 11.0, 2.4)], middle),
        Shape::Cross => (vec![bar(14.9, 3.0, 2.2, 26.0), bar(3.0, 14.9, 26.0, 2.2)], middle),
        Shape::Move => (
            vec![poly(&[
                (16.0, 2.0), (21.0, 8.0), (17.6, 8.0), (17.6, 14.4), (24.0, 14.4), (24.0, 11.0), (30.0, 16.0),
                (24.0, 21.0), (24.0, 17.6), (17.6, 17.6), (17.6, 24.0), (21.0, 24.0), (16.0, 30.0), (11.0, 24.0),
                (14.4, 24.0), (14.4, 17.6), (8.0, 17.6), (8.0, 21.0), (2.0, 16.0), (8.0, 11.0), (8.0, 14.4),
                (14.4, 14.4), (14.4, 8.0), (11.0, 8.0),
            ])],
            middle,
        ),
        Shape::SizeNs => (vec![double_arrow(0.0)], middle),
        Shape::SizeWe => (vec![double_arrow(2.0 * FRAC_PI_4)], middle),
        Shape::SizeNwse => (vec![double_arrow(-FRAC_PI_4)], middle),
        Shape::SizeNesw => (vec![double_arrow(FRAC_PI_4)], middle),
        Shape::No => (vec![Part::Ring(middle, 10.5, 3.4), poly(&[(7.6, 10.0), (10.0, 7.6), (24.4, 22.0), (22.0, 24.4)])], middle),
    }
}

/// A square picture of one pointer, straight-alpha BGRA, with its clicking point in pixels.
pub fn image(config: Config, shape: Shape, side: u32) -> (Vec<u8>, (u32, u32)) {
    const SAMPLES: u32 = 4;
    let (parts, hot) = drawing(shape, config.style);
    // The square is 32 units with a unit of margin around it for the outline.
    let scale = side as f32 / 34.0;
    let edge = 1.6;
    let rgb = |c: u32| [(c & 255) as f32, ((c >> 8) & 255) as f32, ((c >> 16) & 255) as f32];
    let (fill, line) = (rgb(config.color), rgb(config.outline));
    let distance = |x: f32, y: f32| parts.iter().map(|p| p.distance(x, y)).fold(f32::MAX, f32::min);
    let mut out = Vec::with_capacity((side * side * 4) as usize);
    for row in 0..side {
        for column in 0..side {
            let (mut sum, mut alpha) = ([0.0f32; 3], 0.0f32);
            for i in 0..SAMPLES * SAMPLES {
                let step = |n: u32| (n as f32 + 0.5) / SAMPLES as f32;
                let x = (column as f32 + step(i % SAMPLES)) / scale - 1.0;
                let y = (row as f32 + step(i / SAMPLES)) / scale - 1.0;
                let d = distance(x, y);
                let (color, a) = if d <= 0.0 {
                    (fill, 1.0)
                } else if d <= edge {
                    (line, 1.0)
                } else {
                    // A soft shadow below and to the right.
                    let shade = distance(x - 0.7, y - 1.3);
                    ([0.0; 3], 0.28 * (1.0 - (shade - edge).max(0.0) / 1.6).max(0.0))
                };
                (0..3).for_each(|k| sum[k] += color[k] * a);
                alpha += a;
            }
            let pixel = if alpha > 0.0 { sum.map(|v| (v / alpha).round() as u8) } else { [0; 3] };
            out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], (alpha / (SAMPLES * SAMPLES) as f32 * 255.0).round() as u8]);
        }
    }
    let spot = |v: f32| ((v + 1.0) * scale).round() as u32;
    (out, (spot(hot.0), spot(hot.1)))
}

/// The same picture, ready for the island to draw.
pub fn preview(config: Config, shape: Shape, side: u32) -> Thumb {
    let (mut pixels, _) = image(config, shape, side);
    for p in pixels.chunks_exact_mut(4) {
        let a = u16::from(p[3]);
        for c in &mut p[..3] {
            *c = (u16::from(*c) * a / 255) as u8;
        }
    }
    Thumb::new(side, side, pixels)
}

unsafe fn cursor(pixels: &[u8], side: u32, hot: (u32, u32)) -> Option<HCURSOR> {
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side as i32,
                biHeight: -(side as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let color = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), pixels.len());
        // Unused beside an alpha channel, but required.
        let blank = vec![0u8; (side.div_ceil(16) * 2 * side) as usize];
        let mask = CreateBitmap(side as i32, side as i32, 1, 1, Some(blank.as_ptr().cast()));
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: false.into(),
            xHotspot: hot.0,
            yHotspot: hot.1,
            hbmMask: mask,
            hbmColor: color,
        });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon.ok().map(|i| HCURSOR(i.0))
    }
}

fn reload() {
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
}

/// Puts the pointers on and takes them off, only when something has changed.
pub struct Pointer {
    applied: Option<(Config, u32)>,
    /// Present while the pointers are on, so a run that ended badly is put right by the next.
    marker: PathBuf,
}

impl Pointer {
    pub fn new(data_dir: PathBuf) -> Self {
        let marker = data_dir.join("pointer.on");
        if marker.exists() {
            reload();
            let _ = std::fs::remove_file(&marker);
        }
        Self { applied: None, marker }
    }

    pub fn configure(&mut self, wanted: Option<Config>) {
        let Some(config) = wanted else { return self.restore() };
        let dpi = unsafe { GetDpiForSystem() }.max(96);
        if self.applied == Some((config, dpi)) {
            return;
        }
        let _ = std::fs::write(&self.marker, "");
        let side = config.size * dpi / 96;
        for (shape, id) in REPLACED {
            let (pixels, hot) = image(config, shape, side);
            if let Some(cursor) = unsafe { cursor(&pixels, side, hot) } {
                // Windows takes ownership of the cursor.
                let _ = unsafe { SetSystemCursor(cursor, SYSTEM_CURSOR_ID(id)) };
            }
        }
        self.applied = Some((config, dpi));
    }

    pub fn restore(&mut self) {
        if self.applied.take().is_some() {
            reload();
            let _ = std::fs::remove_file(&self.marker);
        }
    }
}

/// For a crash: puts the user's own pointers back without any state.
pub fn restore_after_crash() {
    reload();
}

#[cfg(test)]
mod tests {
    use super::*;

    // Only the drawing is tested: applying a pointer would change the machine running the test.
    #[test]
    fn every_pointer_draws_inside_its_square_with_the_tip_on_it() {
        for style in 0..STYLES.len() {
            let config = Config { style, color: 0xffffff, outline: 0x111114, size: 32 };
            for (shape, _) in REPLACED {
                let (pixels, hot) = image(config, shape, 48);
                assert_eq!(pixels.len(), 48 * 48 * 4);
                assert!(hot.0 < 48 && hot.1 < 48, "{shape:?}");
                assert!(pixels.chunks_exact(4).any(|p| p[3] == 255), "{shape:?} is empty");
                // The corners stay clear.
                assert_eq!(pixels[pixels.len() - 1], 0, "{shape:?}");
            }
        }
    }

    #[test]
    fn the_automatic_outline_stands_out() {
        let mut s = Settings::default();
        assert_eq!(config(&s).outline, 0x111114);
        s.pointer_color = 0x111114;
        assert_eq!(config(&s).outline, 0xffffff);
        s.pointer_outline_auto = false;
        s.pointer_outline = 0x5ad8ac;
        s.pointer_size = 500;
        assert_eq!((config(&s).outline, config(&s).size), (0x5ad8ac, LARGEST));
    }
}
