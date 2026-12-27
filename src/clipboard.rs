//! Clipboard history for the island: text and pictures, held in memory, never written to disk.
//! Items that password managers mark as private are skipped.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
    OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG, PostMessageW, RegisterClassExW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSEXW,
};
use windows::core::w;

use crate::picture::{Imaging, Thumb};

/// How many copies are remembered, not counting pinned ones.
pub const KEPT: usize = 30;
pub const PINNED: usize = 10;
/// Pictures are heavier than text, so fewer are kept.
const PICTURES: usize = 6;
const MAX_UNITS: usize = 16_000;
const MAX_PICTURE_BYTES: usize = 64 << 20;
const THUMB_SIDE: u32 = 320;
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const WM_CLIPBOARDUPDATE: u32 = 0x031D;
const WM_COMMAND_WAITING: u32 = 0x8000 + 1;

/// A copied picture: kept compressed, with a small copy to draw.
#[derive(Debug, PartialEq)]
pub struct Picture {
    png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub thumb: Arc<Thumb>,
}

#[cfg(test)]
impl Picture {
    pub fn sample(width: u32, height: u32, thumb: Thumb) -> Arc<Picture> {
        Arc::new(Picture { png: Vec::new(), width, height, thumb: Arc::new(thumb) })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Text(Arc<str>),
    Picture(Arc<Picture>),
}

impl Content {
    fn same(&self, other: &Content) -> bool {
        match (self, other) {
            (Content::Text(a), Content::Text(b)) => a == b,
            (Content::Picture(a), Content::Picture(b)) => a.png == b.png,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: u64,
    /// When it was copied, in Unix seconds.
    pub at: i64,
    pub pinned: bool,
    pub content: Content,
}

/// What a copy looks like, for its label and the list's filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Link,
    Picture,
    Color,
    Code,
}

/// Another way of copying an item back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    Upper,
    Lower,
    OneLine,
    Hex,
    Rgb,
    Hsl,
}

impl Item {
    pub fn new(content: Content, at: i64) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self { id: NEXT.fetch_add(1, Ordering::Relaxed), at, pinned: false, content }
    }

    #[cfg(test)]
    pub fn text(text: &str, at: i64) -> Self {
        Self::new(Content::Text(text.into()), at)
    }

    pub fn kind(&self) -> Kind {
        match &self.content {
            Content::Picture(_) => Kind::Picture,
            Content::Text(t) if color(t).is_some() => Kind::Color,
            Content::Text(t) if is_link(t) => Kind::Link,
            Content::Text(t) if is_code(t) => Kind::Code,
            Content::Text(_) => Kind::Text,
        }
    }
}

/// Newest first.
pub type History = Arc<Vec<Item>>;

pub fn is_link(text: &str) -> bool {
    let t = text.trim();
    !t.contains(char::is_whitespace)
        && ["http://", "https://", "www."].iter().any(|p| t.len() > p.len() && t.starts_with(p))
}

fn is_code(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).take(40).collect();
    let marks = lines
        .iter()
        .filter(|l| {
            l.ends_with([';', '{', '}'])
                || ["fn ", "def ", "const ", "let ", "function ", "import ", "#include", "pub ", "class ", "</"]
                    .iter()
                    .any(|start| l.starts_with(start))
        })
        .count();
    lines.len() > 1 && marks * 3 >= lines.len()
}

/// A colour written the way CSS writes it: `#f80`, `#ff8800`, `rgb(…)` or `hsl(…)`.
pub fn color(text: &str) -> Option<(u8, u8, u8)> {
    let t = text.trim();
    if t.len() > 32 || !t.is_ascii() {
        return None;
    }
    if let Some(hex) = t.strip_prefix('#') {
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        let single = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok().map(|v| v * 17);
        return match hex.len() {
            3 => Some((single(0)?, single(1)?, single(2)?)),
            6 | 8 => Some((pair(0)?, pair(2)?, pair(4)?)),
            _ => None,
        };
    }
    let lower = t.to_ascii_lowercase();
    let parts = |name: &str| -> Option<Vec<f32>> {
        let body = lower.strip_prefix(name)?.strip_suffix(')')?;
        let body = body.strip_prefix('a').unwrap_or(body).strip_prefix('(')?;
        let values: Vec<f32> =
            body.split([',', ' ', '/']).filter(|s| !s.is_empty()).map(|s| s.trim_end_matches('%').parse().ok()).collect::<Option<_>>()?;
        (values.len() >= 3).then_some(values)
    };
    let byte = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    if let Some(v) = parts("rgb") {
        return Some((byte(v[0]), byte(v[1]), byte(v[2])));
    }
    let v = parts("hsl")?;
    let (h, s, l) = (v[0].rem_euclid(360.0), (v[1] / 100.0).clamp(0.0, 1.0), (v[2] / 100.0).clamp(0.0, 1.0));
    let a = s * l.min(1.0 - l);
    let channel = |n: f32| {
        let k = (n + h / 30.0) % 12.0;
        byte((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0)
    };
    Some((channel(0.0), channel(8.0), channel(4.0)))
}

fn hsl(r: u8, g: u8, b: u8) -> (u32, u32, u32) {
    let [r, g, b] = [r, g, b].map(|v| f32::from(v) / 255.0);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let (light, spread) = ((high + low) / 2.0, high - low);
    if spread == 0.0 {
        return (0, 0, (light * 100.0).round() as u32);
    }
    let saturation = spread / (1.0 - (2.0 * light - 1.0).abs());
    let hue = if high == r {
        ((g - b) / spread).rem_euclid(6.0)
    } else if high == g {
        (b - r) / spread + 2.0
    } else {
        (r - g) / spread + 4.0
    } * 60.0;
    (hue.round() as u32 % 360, (saturation * 100.0).round() as u32, (light * 100.0).round() as u32)
}

pub fn transform(text: &str, how: Transform) -> Option<String> {
    Some(match how {
        Transform::Upper => text.to_uppercase(),
        Transform::Lower => text.to_lowercase(),
        Transform::OneLine => text.split_whitespace().collect::<Vec<_>>().join(" "),
        Transform::Hex => color(text).map(|(r, g, b)| format!("#{r:02X}{g:02X}{b:02X}"))?,
        Transform::Rgb => color(text).map(|(r, g, b)| format!("rgb({r}, {g}, {b})"))?,
        Transform::Hsl => {
            let (r, g, b) = color(text)?;
            let (h, s, l) = hsl(r, g, b);
            format!("hsl({h}, {s}%, {l}%)")
        }
    })
}

/// Puts `content` first, dropping an older copy of it and anything past the limits.
fn remember(items: &mut Vec<Item>, content: Content, at: i64) {
    let mut item = Item::new(content, at);
    if let Some(old) = items.iter().position(|i| i.content.same(&item.content)) {
        let old = items.remove(old);
        (item.id, item.pinned) = (old.id, old.pinned);
    }
    items.insert(0, item);
    let (mut all, mut pictures) = (0, 0);
    items.retain(|i| {
        if i.pinned {
            return true;
        }
        all += 1;
        if matches!(i.content, Content::Picture(_)) {
            pictures += 1;
            return all <= KEPT && pictures <= PICTURES;
        }
        all <= KEPT
    });
}

enum Command {
    /// Everything that is not pinned.
    Clear,
    /// Everything, for when the history is turned off.
    Forget,
    Pin(u64),
    Remove(u64),
}

fn apply(items: &mut Vec<Item>, command: Command) {
    match command {
        Command::Clear => items.retain(|i| i.pinned),
        Command::Forget => items.clear(),
        Command::Pin(id) => {
            let pinned = items.iter().filter(|i| i.pinned).count();
            if let Some(item) = items.iter_mut().find(|i| i.id == id) {
                item.pinned = !item.pinned && pinned < PINNED;
            }
        }
        Command::Remove(id) => items.retain(|i| i.id != id),
    }
}

struct Listener {
    items: Vec<Item>,
    enabled: Arc<AtomicBool>,
    on_change: Box<dyn Fn(History)>,
    imaging: Option<Imaging>,
}

thread_local! {
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

fn open() -> bool {
    // Whoever just copied may still hold the clipboard.
    for _ in 0..5 {
        if unsafe { OpenClipboard(None) }.is_ok() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

/// True when the copying app asked for this item to stay out of histories.
fn is_private() -> bool {
    unsafe {
        let excluded = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        if IsClipboardFormatAvailable(excluded).is_ok() {
            return true;
        }
        let history = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        if IsClipboardFormatAvailable(history).is_err() {
            return false;
        }
        // The value is a DWORD; zero means no.
        GetClipboardData(history).ok().is_some_and(|handle| {
            let memory = HGLOBAL(handle.0);
            let ptr = GlobalLock(memory).cast::<u32>();
            let no = !ptr.is_null() && GlobalSize(memory) >= 4 && *ptr == 0;
            let _ = GlobalUnlock(memory);
            no
        })
    }
}

/// Must be called with the clipboard open.
fn read_open() -> Option<String> {
    unsafe {
        let memory = HGLOBAL(GetClipboardData(CF_UNICODETEXT).ok()?.0);
        let ptr = GlobalLock(memory).cast::<u16>();
        if ptr.is_null() {
            return None;
        }
        let units = std::slice::from_raw_parts(ptr, GlobalSize(memory) / 2);
        let end = units.iter().take(MAX_UNITS).position(|&c| c == 0).unwrap_or(units.len().min(MAX_UNITS));
        let out = String::from_utf16_lossy(&units[..end]);
        let _ = GlobalUnlock(memory);
        Some(out)
    }
}

/// The bytes of one clipboard format. Must be called with the clipboard open.
fn read_bytes(format: u32) -> Option<Vec<u8>> {
    unsafe {
        IsClipboardFormatAvailable(format).ok()?;
        let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
        let size = GlobalSize(memory);
        if size == 0 || size > MAX_PICTURE_BYTES {
            return None;
        }
        let ptr = GlobalLock(memory).cast::<u8>();
        if ptr.is_null() {
            return None;
        }
        let out = std::slice::from_raw_parts(ptr, size).to_vec();
        let _ = GlobalUnlock(memory);
        Some(out)
    }
}

/// A clipboard bitmap is a .bmp file without its first fourteen bytes; this puts them back.
fn bitmap_file(dib: &[u8]) -> Option<Vec<u8>> {
    let long = |at: usize| Some(u32::from_le_bytes(dib.get(at..at + 4)?.try_into().ok()?));
    let header = long(0)? as usize;
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let (compression, used) = (long(16)?, long(32)? as usize);
    let masks = match (header, compression) {
        (40, 3) => 12,
        (40, 6) => 16,
        _ => 0,
    };
    let colors = if bits <= 8 && used == 0 { 1usize << bits } else { used };
    let start = 14usize.checked_add(header)?.checked_add(masks)?.checked_add(colors.checked_mul(4)?)?;
    let mut out = Vec::with_capacity(dib.len() + 14);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&u32::try_from(dib.len() + 14).ok()?.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&u32::try_from(start).ok()?.to_le_bytes());
    out.extend_from_slice(dib);
    Some(out)
}

/// What was copied, read with the clipboard open and turned into a picture after it is closed.
enum Raw {
    Text(String),
    Png(Vec<u8>),
    Bitmap(Vec<u8>),
}

fn read_raw() -> Option<Raw> {
    if let Some(text) = read_open().filter(|t| !t.trim().is_empty()) {
        return Some(Raw::Text(text));
    }
    let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    read_bytes(png).map(Raw::Png).or_else(|| read_bytes(CF_DIB).map(Raw::Bitmap))
}

fn content(raw: Raw, imaging: Option<&Imaging>) -> Option<Content> {
    let png = match raw {
        Raw::Text(text) => return Some(Content::Text(text.into())),
        Raw::Png(png) => png,
        Raw::Bitmap(dib) => imaging?.png(&bitmap_file(&dib)?)?,
    };
    let (width, height, thumb) = imaging?.thumbnail(&png, THUMB_SIDE)?;
    Some(Content::Picture(Arc::new(Picture { png, width, height, thumb: Arc::new(thumb) })))
}

/// The text on the clipboard now, for pasting into the island.
pub fn text() -> Option<String> {
    if !open() {
        return None;
    }
    let out = read_open();
    unsafe {
        let _ = CloseClipboard();
    }
    out
}

/// Hands `bytes` to the clipboard as one format. Must be called with the clipboard open.
fn put(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
        let ptr = GlobalLock(memory).cast::<u8>();
        if ptr.is_null() {
            let _ = GlobalFree(Some(memory));
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(memory);
        // On success the system owns the memory.
        if SetClipboardData(format, Some(HANDLE(memory.0))).is_err() {
            let _ = GlobalFree(Some(memory));
            return false;
        }
        true
    }
}

/// Replaces the clipboard. The window becomes its owner, which Windows requires for writing.
fn replace(owner: HWND, formats: &[(u32, &[u8])]) -> bool {
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return false;
        }
        let ok = EmptyClipboard().is_ok() && formats.iter().all(|(format, bytes)| put(*format, bytes));
        let _ = CloseClipboard();
        ok
    }
}

pub fn set_text(owner: HWND, text: &str) -> bool {
    let wide: Vec<u8> = text.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect();
    replace(owner, &[(CF_UNICODETEXT, &wide)])
}

/// Copies a picture back, both as a bitmap and as the PNG it is kept as.
pub fn set_picture(owner: HWND, picture: &Picture) -> bool {
    let Some(imaging) = Imaging::new() else { return false };
    let Some((width, height, pixels)) = imaging.straight(&picture.png) else { return false };
    let row = width as usize * 4;
    let mut dib = Vec::with_capacity(40 + pixels.len());
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(width as i32).to_le_bytes());
    dib.extend_from_slice(&(height as i32).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&[0; 24]);
    // Bottom row first.
    for line in pixels.chunks_exact(row).rev() {
        dib.extend_from_slice(line);
    }
    let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    replace(owner, &[(CF_DIB, &dib), (png, &picture.png)])
}

/// Copies files, so that pasting in Explorer makes copies of them.
pub fn set_files(owner: HWND, paths: &[&str]) -> bool {
    // A DROPFILES header: where the names start, a point, and that they are wide.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&20u32.to_le_bytes());
    bytes.extend_from_slice(&[0; 12]);
    bytes.extend_from_slice(&1u32.to_le_bytes());
    for path in paths {
        bytes.extend(path.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes));
    }
    bytes.extend_from_slice(&[0; 2]);
    replace(owner, &[(CF_HDROP, &bytes)])
}

fn on_copy() {
    LISTENER.with(|l| {
        if let Some(listener) = l.borrow_mut().as_mut()
            && listener.enabled.load(Ordering::Relaxed)
            && open()
        {
            let raw = if is_private() { None } else { read_raw() };
            unsafe {
                let _ = CloseClipboard();
            }
            if let Some(content) = raw.and_then(|raw| content(raw, listener.imaging.as_ref())) {
                remember(&mut listener.items, content, chrono::Utc::now().timestamp());
                (listener.on_change)(Arc::new(listener.items.clone()));
            }
        }
    });
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message != WM_CLIPBOARDUPDATE {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }
    on_copy();
    LRESULT(0)
}

fn run_commands(commands: &Receiver<Command>) {
    LISTENER.with(|l| {
        if let Some(listener) = l.borrow_mut().as_mut() {
            let mut changed = false;
            for command in commands.try_iter() {
                apply(&mut listener.items, command);
                changed = true;
            }
            if changed {
                (listener.on_change)(Arc::new(listener.items.clone()));
            }
        }
    });
}

/// Changes the history, and turns collecting on or off.
#[derive(Clone)]
pub struct Control {
    enabled: Arc<AtomicBool>,
    window: Arc<AtomicIsize>,
    commands: Sender<Command>,
}

impl Control {
    pub fn set_enabled(&self, on: bool) {
        if self.enabled.swap(on, Ordering::Relaxed) && !on {
            self.send(Command::Forget);
        }
    }

    pub fn clear(&self) {
        self.send(Command::Clear);
    }

    pub fn pin(&self, id: u64) {
        self.send(Command::Pin(id));
    }

    pub fn remove(&self, id: u64) {
        self.send(Command::Remove(id));
    }

    fn send(&self, command: Command) {
        let window = self.window.load(Ordering::Relaxed);
        if self.commands.send(command).is_ok() && window != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(window as *mut _)), WM_COMMAND_WAITING, WPARAM(0), LPARAM(0));
            }
        }
    }
}

pub fn spawn(enabled: bool, on_change: impl Fn(History) + Send + 'static) -> Control {
    let (commands, waiting) = channel();
    let control = Control { enabled: Arc::new(AtomicBool::new(enabled)), window: Arc::default(), commands };
    let shared = control.clone();
    thread::Builder::new()
        .name("dayglass-clipboard".into())
        .spawn(move || unsafe {
            LISTENER.with(|l| {
                *l.borrow_mut() = Some(Listener {
                    items: Vec::new(),
                    enabled: shared.enabled.clone(),
                    on_change: Box::new(on_change),
                    imaging: Imaging::new(),
                });
            });
            let Ok(instance) = GetModuleHandleW(None) else { return };
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: instance.into(),
                lpszClassName: w!("DayGlassClipboard"),
                ..Default::default()
            };
            RegisterClassExW(&class);
            let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("DayGlassClipboard"),
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(instance.into()),
                None,
            ) else {
                return;
            };
            shared.window.store(hwnd.0 as isize, Ordering::Relaxed);
            if AddClipboardFormatListener(hwnd).is_err() {
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_COMMAND_WAITING {
                    run_commands(&waiting);
                    continue;
                }
                DispatchMessageW(&msg);
            }
        })
        .ok();
    control
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(items: &[Item]) -> Vec<&str> {
        items.iter().filter_map(|i| match &i.content { Content::Text(t) => Some(&**t), _ => None }).collect()
    }

    fn text(s: &str) -> Content {
        Content::Text(s.into())
    }

    #[test]
    fn history_keeps_the_newest_without_duplicates() {
        let mut items = Vec::new();
        for n in 0..KEPT + 4 {
            remember(&mut items, text(&format!("item {n}")), n as i64);
        }
        remember(&mut items, text("item 9"), 99);
        assert_eq!(items.len(), KEPT);
        assert_eq!(texts(&items)[..2], ["item 9", &format!("item {}", KEPT + 3)]);
        assert_eq!(texts(&items).iter().filter(|t| **t == "item 9").count(), 1);
    }

    #[test]
    fn pinned_items_outlast_the_limit_and_clearing() {
        let mut items = Vec::new();
        remember(&mut items, text("keep me"), 0);
        let id = items[0].id;
        apply(&mut items, Command::Pin(id));
        for n in 0..KEPT + 4 {
            remember(&mut items, text(&format!("item {n}")), 1);
        }
        assert_eq!(items.len(), KEPT + 1);
        // Copying it again brings it forward and leaves it pinned.
        remember(&mut items, text("keep me"), 2);
        assert_eq!((items[0].id, items[0].pinned), (id, true));
        apply(&mut items, Command::Clear);
        assert_eq!(texts(&items), ["keep me"]);
        apply(&mut items, Command::Forget);
        assert!(items.is_empty());
    }

    #[test]
    fn copies_are_sorted_into_kinds() {
        let kind = |s: &str| Item::text(s, 0).kind();
        assert_eq!(kind("#FF8A5B"), Kind::Color);
        assert_eq!(kind("rgb(255, 138, 91)"), Kind::Color);
        assert_eq!(kind("#hashtag"), Kind::Text);
        assert_eq!(kind("https://example.com/a?b=1"), Kind::Link);
        assert_eq!(kind("see https://example.com"), Kind::Text);
        assert_eq!(kind("fn main() {\n    println!();\n}"), Kind::Code);
        assert_eq!(kind("Dear Sam,\nsee you on Friday."), Kind::Text);
    }

    #[test]
    fn colours_convert_between_their_spellings() {
        assert_eq!(transform("#f00", Transform::Rgb).unwrap(), "rgb(255, 0, 0)");
        assert_eq!(transform("#FF8A5B", Transform::Hsl).unwrap(), "hsl(17, 100%, 68%)");
        assert_eq!(transform("hsl(120, 100%, 25%)", Transform::Hex).unwrap(), "#008000");
        assert_eq!(transform("a\n  b", Transform::OneLine).unwrap(), "a b");
        assert_eq!(transform("words", Transform::Hex), None);
    }

    #[test]
    fn a_copied_bitmap_becomes_a_picture_and_reads_back_the_same() {
        // 4 by 2, bottom row first: red underneath, blue on top.
        let mut dib = Vec::new();
        for value in [40u32, 4, 2, 1 | (32 << 16), 0, 0, 0, 0, 0, 0] {
            dib.extend_from_slice(&value.to_le_bytes());
        }
        dib.extend([0u8, 0, 255, 0].repeat(4));
        dib.extend([255u8, 0, 0, 0].repeat(4));
        let imaging = Imaging::new().expect("Windows imaging");
        let Some(Content::Picture(shot)) = content(Raw::Bitmap(dib), Some(&imaging)) else { panic!("not a picture") };
        assert_eq!((shot.width, shot.height, shot.thumb.width, shot.thumb.height), (4, 2, 4, 2));
        assert_eq!(&shot.png[1..4], b"PNG");
        let (_, _, pixels) = imaging.straight(&shot.png).unwrap();
        assert_eq!(&pixels[..4], [255, 0, 0, 255]);
        assert_eq!(&pixels[16..20], [0, 0, 255, 255]);
    }

    #[test]
    fn a_clipboard_bitmap_gets_its_file_header_back() {
        let mut dib = 40u32.to_le_bytes().to_vec();
        dib.resize(40, 0);
        dib[14] = 32;
        dib.extend_from_slice(&[1, 2, 3, 4]);
        let file = bitmap_file(&dib).unwrap();
        assert_eq!(&file[..2], b"BM");
        assert_eq!(u32::from_le_bytes(file[10..14].try_into().unwrap()), 54);
        assert_eq!(file.len(), dib.len() + 14);
    }
}
