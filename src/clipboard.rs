//! Clipboard history for the island. Text only, held in memory, never written to disk.
//! Items that password managers mark as private are skipped.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, MSG, RegisterClassExW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSEXW,
};
use windows::core::w;

pub const KEPT: usize = 8;
const MAX_UNITS: usize = 16_000;
const CF_UNICODETEXT: u32 = 13;
const WM_CLIPBOARDUPDATE: u32 = 0x031D;

/// Newest first.
pub type History = Arc<Vec<Arc<str>>>;

struct Listener {
    items: Vec<Arc<str>>,
    enabled: Arc<AtomicBool>,
    on_change: Box<dyn Fn(History)>,
}

thread_local! {
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

/// Puts `text` first, dropping an older copy of it and anything past the limit.
fn remember(items: &mut Vec<Arc<str>>, text: String) {
    items.retain(|t| **t != *text);
    items.insert(0, text.into());
    items.truncate(KEPT);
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

/// Copies `text`. The window becomes the clipboard owner, which Windows requires for writing.
pub fn set_text(owner: HWND, text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return false;
        }
        let ok = (|| -> Option<()> {
            EmptyClipboard().ok()?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).ok()?;
            let ptr = GlobalLock(memory).cast::<u16>();
            if ptr.is_null() {
                let _ = GlobalFree(Some(memory));
                return None;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
            let _ = GlobalUnlock(memory);
            // On success the system owns the memory.
            if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(memory.0))).is_err() {
                let _ = GlobalFree(Some(memory));
                return None;
            }
            Some(())
        })();
        let _ = CloseClipboard();
        ok.is_some()
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message != WM_CLIPBOARDUPDATE {
        return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
    }
    LISTENER.with(|l| {
        if let Some(listener) = l.borrow_mut().as_mut()
            && listener.enabled.load(Ordering::Relaxed)
            && open()
        {
            let copied = if is_private() { None } else { read_open() };
            unsafe {
                let _ = CloseClipboard();
            }
            if let Some(text) = copied.filter(|t| !t.trim().is_empty()) {
                remember(&mut listener.items, text);
                (listener.on_change)(Arc::new(listener.items.clone()));
            }
        }
    });
    LRESULT(0)
}

/// Clears the history and turns collecting on or off.
#[derive(Clone)]
pub struct Control {
    enabled: Arc<AtomicBool>,
    window: Arc<std::sync::atomic::AtomicIsize>,
}

const WM_FORGET: u32 = 0x8000 + 1;

impl Control {
    pub fn set_enabled(&self, on: bool) {
        if self.enabled.swap(on, Ordering::Relaxed) && !on {
            self.clear();
        }
    }

    pub fn clear(&self) {
        let window = self.window.load(Ordering::Relaxed);
        if window != 0 {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    Some(HWND(window as *mut _)),
                    WM_FORGET,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

pub fn spawn(enabled: bool, on_change: impl Fn(History) + Send + 'static) -> Control {
    let control = Control { enabled: Arc::new(AtomicBool::new(enabled)), window: Arc::default() };
    let shared = control.clone();
    thread::Builder::new()
        .name("dayglass-clipboard".into())
        .spawn(move || unsafe {
            LISTENER.with(|l| {
                *l.borrow_mut() =
                    Some(Listener { items: Vec::new(), enabled: shared.enabled.clone(), on_change: Box::new(on_change) });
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
                if msg.message == WM_FORGET {
                    LISTENER.with(|l| {
                        if let Some(listener) = l.borrow_mut().as_mut() {
                            listener.items.clear();
                            (listener.on_change)(History::default());
                        }
                    });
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

    #[test]
    fn history_keeps_the_newest_without_duplicates() {
        let mut items = Vec::new();
        for n in 0..12 {
            remember(&mut items, format!("item {n}"));
        }
        remember(&mut items, "item 9".to_string());
        assert_eq!(items.len(), KEPT);
        assert_eq!(&*items[0], "item 9");
        assert_eq!(&*items[1], "item 11");
        assert_eq!(items.iter().filter(|t| &***t == "item 9").count(), 1);
    }
}
