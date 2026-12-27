//! Draws a scene with Direct2D into a 32-bit bitmap, then hands it to a layered window.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_GRADIENT_STOP, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL,
    D2D1_BITMAP_BRUSH_PROPERTIES, D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1Factory,
    ID2D1SolidColorBrush, ID2D1StrokeStyle, ID2D1LinearGradientBrush, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};
use windows::core::{Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

use super::scene::{Align, Color, Font, Rect, Scene, Shape};
use crate::picture::Thumb;

struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    /// Read back only by tests.
    #[cfg_attr(not(test), allow(dead_code))]
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub struct Renderer {
    d2d: ID2D1Factory,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle,
    dwrite: IDWriteFactory,
    fonts: HashMap<Font, IDWriteTextFormat>,
    widths: RefCell<HashMap<(Font, String), f32>>,
    wic: Option<IWICImagingFactory>,
    art: Option<(u64, ID2D1Bitmap)>,
    /// Small pictures already uploaded, by their id.
    pictures: RefCell<HashMap<u64, ID2D1Bitmap>>,
    canvas: Option<Canvas>,
}

fn create_target(d2d: &ID2D1Factory) -> Result<(ID2D1DCRenderTarget, ID2D1SolidColorBrush)> {
    let properties = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        ..Default::default()
    };
    unsafe {
        let target = d2d.CreateDCRenderTarget(&properties)?;
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let brush = target.CreateSolidColorBrush(&color(Color(1.0, 1.0, 1.0, 1.0)), None)?;
        Ok((target, brush))
    }
}

fn color(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: c.3 }
}

fn rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }
}

fn rounded(r: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    D2D1_ROUNDED_RECT { rect: rect(r), radiusX: radius, radiusY: radius }
}

fn point(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn bezier(c1: (f32, f32), c2: (f32, f32), end: (f32, f32)) -> D2D1_BEZIER_SEGMENT {
    D2D1_BEZIER_SEGMENT { point1: point(c1.0, c1.1), point2: point(c2.0, c2.1), point3: point(end.0, end.1) }
}

impl Renderer {
    pub fn new() -> Result<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let (target, brush) = create_target(&d2d)?;
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = HashMap::new();
            // Windows 11 ships the Fluent glyphs; Windows 10 has the same code points in MDL2.
            let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
            let icons = if std::path::Path::new(&windows).join("Fonts\\SegoeIcons.ttf").exists() {
                w!("Segoe Fluent Icons")
            } else {
                w!("Segoe MDL2 Assets")
            };
            for (font, size, weight, family) in [
                (Font::Small, 11.5, 400, w!("Segoe UI Variable Text")),
                (Font::Label, 12.5, 500, w!("Segoe UI Variable Text")),
                (Font::Strong, 13.0, 600, w!("Segoe UI Variable Text")),
                (Font::Mono, 12.0, 400, w!("Consolas")),
                (Font::Metric, 20.0, 600, w!("Segoe UI Variable Display")),
                (Font::Timer, 42.0, 300, w!("Segoe UI Variable Display")),
                (Font::Title, 15.0, 600, w!("Segoe UI Variable Text")),
                (Font::Icon, 14.0, 400, icons),
                (Font::IconLarge, 19.0, 400, icons),
            ] {
                let format = dwrite.CreateTextFormat(
                    family,
                    None,
                    DWRITE_FONT_WEIGHT(weight),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-us"),
                )?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                let ellipsis = dwrite.CreateEllipsisTrimmingSign(&format)?;
                let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                format.SetTrimming(&trimming, &ellipsis)?;
                fonts.insert(font, format);
            }
            let wic = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok();
            Ok(Self { d2d, target, brush, round, dwrite, fonts, widths: RefCell::default(), wic, art: None, pictures: RefCell::default(), canvas: None })
        }
    }

    pub fn text_width(&self, text: &str, font: Font) -> f32 {
        if let Some(w) = self.widths.borrow().get(&(font, text.to_string())) {
            return *w;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        let measured = unsafe {
            self.dwrite
                .CreateTextLayout(&wide, &self.fonts[&font], 4000.0, 100.0)
                .and_then(|layout| layout.GetMetrics(&mut metrics))
        };
        let width = if measured.is_ok() { metrics.widthIncludingTrailingWhitespace } else { 0.0 };
        let mut cache = self.widths.borrow_mut();
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert((font, text.to_string()), width);
        width
    }

    /// Decodes the artwork once per track.
    pub fn set_art(&mut self, id: u64, bytes: Option<&[u8]>) {
        if self.art.as_ref().is_some_and(|(have, _)| *have == id) {
            return;
        }
        self.art = bytes.and_then(|b| self.decode(b).ok()).map(|bitmap| (id, bitmap));
    }

    fn decode(&self, bytes: &[u8]) -> Result<ID2D1Bitmap> {
        let wic = self.wic.as_ref().ok_or_else(windows::core::Error::empty)?;
        unsafe {
            let stream = wic.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            let frame = decoder.GetFrame(0)?;
            let converter = wic.CreateFormatConverter()?;
            converter.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut)?;
            self.target.CreateBitmapFromWicBitmap(&converter, None)
        }
    }

    /// The bitmap only ever grows, so animation frames do not reallocate.
    fn canvas(&mut self, width: i32, height: i32) -> Result<HDC> {
        if let Some(c) = &self.canvas
            && c.width >= width
            && c.height >= height
        {
            return Ok(c.dc);
        }
        let (old_w, old_h) = self.canvas.as_ref().map_or((0, 0), |c| (c.width, c.height));
        let width = (width.max(old_w) + 63) / 64 * 64;
        let height = (height.max(old_h) + 63) / 64 * 64;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let old = SelectObject(dc, bitmap.into());
            self.canvas = Some(Canvas { dc, bitmap, old, bits: bits.cast(), width, height });
            Ok(dc)
        }
    }

    /// Draws `scene` so that logical x = `origin_x` lands on the bitmap's left edge.
    fn draw(&mut self, scene: &Scene, origin_x: f32, scale: f32, width: i32, height: i32) -> Result<HDC> {
        let dc = self.canvas(width, height)?;
        let area = RECT { left: 0, top: 0, right: width, bottom: height };
        unsafe {
            self.target.BindDC(dc, &area)?;
            self.target.SetDpi(96.0 * scale, 96.0 * scale);
            self.target.BeginDraw();
            self.target.Clear(None);
            let shift = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: -origin_x, M32: 0.0 };
            self.target.SetTransform(&shift);
            for shape in &scene.shapes {
                self.shape(shape, &shift)?;
            }
            if let Err(e) = self.target.EndDraw(None, None) {
                // The device was lost: rebuild so the next frame succeeds.
                (self.target, self.brush) = create_target(&self.d2d)?;
                self.art = None;
                self.pictures.borrow_mut().clear();
                return Err(e);
            }
        }
        Ok(dc)
    }

    fn upload(&self, thumb: &Thumb) -> Result<ID2D1Bitmap> {
        if let Some(bitmap) = self.pictures.borrow().get(&thumb.id) {
            return Ok(bitmap.clone());
        }
        let properties = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let size = D2D_SIZE_U { width: thumb.width, height: thumb.height };
        let bitmap = unsafe {
            self.target.CreateBitmap(size, Some(thumb.pixels.as_ptr().cast()), thumb.width * 4, &properties)?
        };
        let mut pictures = self.pictures.borrow_mut();
        // Old ones are cheap to upload again.
        if pictures.len() >= 96 {
            pictures.clear();
        }
        pictures.insert(thumb.id, bitmap.clone());
        Ok(bitmap)
    }

    /// Paints a bitmap into a rounded rectangle, scaled to fill it or to fit inside it.
    unsafe fn paint(&self, bitmap: &ID2D1Bitmap, mut r: Rect, radius: f32, cover: bool) -> Result<()> {
        unsafe {
            let size = bitmap.GetSize();
            if size.width <= 0.0 || size.height <= 0.0 {
                return Ok(());
            }
            let (wide, tall) = (r.w / size.width, r.h / size.height);
            let k = if cover { wide.max(tall) } else { wide.min(tall) };
            if !cover {
                let (w, h) = (size.width * k, size.height * k);
                r = Rect::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h);
            }
            let fill = self.target.CreateBitmapBrush(bitmap, Some(&D2D1_BITMAP_BRUSH_PROPERTIES::default()), None)?;
            let place = Matrix3x2 {
                M11: k,
                M12: 0.0,
                M21: 0.0,
                M22: k,
                M31: r.x - (size.width * k - r.w) / 2.0,
                M32: r.y - (size.height * k - r.h) / 2.0,
            };
            fill.cast::<windows::Win32::Graphics::Direct2D::ID2D1Brush>()?.SetTransform(&place);
            self.target.FillRoundedRectangle(&rounded(r, radius), &fill);
            Ok(())
        }
    }

    unsafe fn gradient(&self, from: (f32, f32), to: (f32, f32), stops: [(f32, Color); 3]) -> Result<ID2D1LinearGradientBrush> {
        let stops = stops.map(|(position, c)| D2D1_GRADIENT_STOP { position, color: color(c) });
        unsafe {
            let list = self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let ends = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: point(from.0, from.1), endPoint: point(to.0, to.1) };
            self.target.CreateLinearGradientBrush(&ends, None, &list)
        }
    }

    unsafe fn shape(&self, shape: &Shape, shift: &Matrix3x2) -> Result<()> {
        let t = &self.target;
        let brush = |c: Color| unsafe {
            self.brush.SetColor(&color(c));
            &self.brush
        };
        unsafe {
            match shape {
                Shape::Glass { rect: r, radius, notch } => {
                    // A notch's top corners are pushed above the screen edge, out of sight.
                    let r = if *notch { Rect::new(r.x, r.y - radius, r.w, r.h + radius) } else { *r };
                    let white = |a| Color(1.0, 1.0, 1.0, a);
                    let sheen = self.gradient((r.x, r.y), (r.x, r.y + r.h), [(0.0, white(0.13)), (0.45, white(0.015)), (1.0, white(0.07))])?;
                    t.FillRoundedRectangle(&rounded(r, *radius), &sheen);
                    // The blur stops a few pixels short of the edge: a darker bevel covers the gap.
                    for (depth, shade) in [(1.5, 0.22), (3.0, 0.14), (5.0, 0.08)] {
                        let band = Rect::new(r.x + depth / 2.0, r.y + depth / 2.0, r.w - depth, r.h - depth);
                        t.DrawRoundedRectangle(&rounded(band, *radius - depth / 2.0), brush(Color(0.02, 0.02, 0.03, shade)), depth, None);
                    }
                    let rim = self.gradient((r.x, r.y), (r.x + r.w, r.y + r.h), [(0.0, white(0.55)), (0.5, white(0.07)), (1.0, white(0.36))])?;
                    let inner = Rect::new(r.x + 0.6, r.y + 0.6, r.w - 1.2, r.h - 1.2);
                    t.DrawRoundedRectangle(&rounded(inner, *radius - 0.6), &rim, 1.2, None);
                }
                Shape::Fill { rect: r, radius, color: c } => t.FillRoundedRectangle(&rounded(*r, *radius), brush(*c)),
                Shape::Stroke { rect: r, radius, color: c, width } => {
                    let half = width / 2.0;
                    let inner = Rect::new(r.x + half, r.y + half, r.w - width, r.h - width);
                    t.DrawRoundedRectangle(&rounded(inner, *radius - half), brush(*c), *width, None);
                }
                Shape::Dot { x, y, r, color: c } => {
                    t.FillEllipse(&D2D1_ELLIPSE { point: point(*x, *y), radiusX: *r, radiusY: *r }, brush(*c));
                }
                Shape::Line { from, to, width, color: c } => {
                    t.DrawLine(point(from.0, from.1), point(to.0, to.1), brush(*c), *width, &self.round);
                }
                Shape::Arc { x, y, r, start, sweep, width, color: c } => {
                    if *sweep >= 359.9 {
                        let circle = D2D1_ELLIPSE { point: point(*x, *y), radiusX: *r, radiusY: *r };
                        t.DrawEllipse(&circle, brush(*c), *width, None);
                    } else if *sweep > 0.5 {
                        let at = |deg: f32| {
                            let a = deg.to_radians();
                            point(x + r * a.cos(), y + r * a.sin())
                        };
                        let path = self.d2d.CreatePathGeometry()?;
                        let sink = path.Open()?;
                        sink.BeginFigure(at(*start), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: at(start + sweep),
                            size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F { width: *r, height: *r },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: if *sweep > 180.0 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        sink.Close()?;
                        t.DrawGeometry(&path, brush(*c), *width, &self.round);
                    }
                }
                Shape::Triangle { points, color: c } => {
                    let path = self.d2d.CreatePathGeometry()?;
                    let sink = path.Open()?;
                    sink.BeginFigure(point(points[0].0, points[0].1), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(point(points[1].0, points[1].1));
                    sink.AddLine(point(points[2].0, points[2].1));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    sink.Close()?;
                    t.FillGeometry(&path, brush(*c), None);
                }
                Shape::Notch { rect: r, radius, ear, color: c } => {
                    // One path for body and ears, so translucent fills never overlap.
                    const K: f32 = 0.4477;
                    let (left, right, bottom) = (r.x, r.x + r.w, r.y + r.h);
                    let e = ear.min(r.h / 2.0);
                    let q = radius.min(r.h - e).min(r.w / 2.0);
                    let path = self.d2d.CreatePathGeometry()?;
                    let sink = path.Open()?;
                    sink.BeginFigure(point(left - e, r.y), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(point(right + e, r.y));
                    sink.AddBezier(&bezier((right + e * K, r.y), (right, r.y + e * K), (right, r.y + e)));
                    sink.AddLine(point(right, bottom - q));
                    sink.AddBezier(&bezier((right, bottom - q * K), (right - q * K, bottom), (right - q, bottom)));
                    sink.AddLine(point(left + q, bottom));
                    sink.AddBezier(&bezier((left + q * K, bottom), (left, bottom - q * K), (left, bottom - q)));
                    sink.AddLine(point(left, r.y + e));
                    sink.AddBezier(&bezier((left, r.y + e * K), (left - e * K, r.y), (left - e, r.y)));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    sink.Close()?;
                    t.FillGeometry(&path, brush(*c), None);
                }
                Shape::Text { rect: r, text, font, align, color: c } => {
                    let wide: Vec<u16> = text.encode_utf16().collect();
                    let layout = self.dwrite.CreateTextLayout(&wide, &self.fonts[font], r.w.max(0.0), r.h)?;
                    layout.SetTextAlignment(match align {
                        Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                        Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                        Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
                    })?;
                    t.DrawTextLayout(point(r.x, r.y), &layout, brush(*c), D2D1_DRAW_TEXT_OPTIONS_CLIP);
                }
                Shape::Art { rect: r, radius } => {
                    let Some((_, bitmap)) = &self.art else { return Ok(()) };
                    self.paint(bitmap, *r, *radius, true)?;
                }
                Shape::Picture { thumb, rect: r, radius, cover } => {
                    self.paint(&self.upload(thumb)?, *r, *radius, *cover)?;
                }
                Shape::Clip(r) => {
                    t.SetTransform(shift);
                    t.PushAxisAlignedClip(&rect(*r), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                Shape::Unclip => t.PopAxisAlignedClip(),
            }
        }
        Ok(())
    }

    /// Puts the scene on screen at the given physical position.
    pub fn present(&mut self, hwnd: HWND, scene: &Scene, origin_x: f32, scale: f32, at: POINT, size: SIZE) -> Result<()> {
        let dc = self.draw(scene, origin_x, scale, size.cx, size.cy)?;
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let source = POINT::default();
        unsafe { UpdateLayeredWindow(hwnd, None, Some(&at), Some(&size), Some(dc), Some(&source), COLORREF(0), Some(&blend), ULW_ALPHA) }
    }

    /// Premultiplied BGRA pixels of a scene, for tests that inspect the drawing.
    #[cfg(test)]
    pub fn pixels(&mut self, scene: &Scene, origin_x: f32, scale: f32, width: i32, height: i32) -> Result<Vec<u8>> {
        self.draw(scene, origin_x, scale, width, height)?;
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::GdiFlush();
        }
        let canvas = self.canvas.as_ref().ok_or_else(windows::core::Error::empty)?;
        let mut out = Vec::with_capacity((width * height * 4) as usize);
        for row in 0..height {
            let start = unsafe { canvas.bits.add((row * canvas.width * 4) as usize) };
            out.extend_from_slice(unsafe { std::slice::from_raw_parts(start, (width * 4) as usize) });
        }
        Ok(out)
    }
}
