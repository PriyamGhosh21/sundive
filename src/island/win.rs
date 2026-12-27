//! The raw Win32 side: monitors, layered windows and their messages.

use std::cell::{Cell, RefCell};

use std::ffi::c_void;

use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::System::LibraryLoader::GetProcAddress;
use windows::core::s;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::Com::{IBindCtx, IDataObject};
use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, IDropSource, OleInitialize};
use windows::Win32::UI::Shell::{
    ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA, BHID_DataObject, DragAcceptFiles, DragFinish,
    DragQueryFileW, HDROP, IShellItem, SHAppBarMessage, SHCreateItemFromParsingName, SHDoDragDrop,
};
use windows::core::HSTRING;
use windows::Win32::Graphics::Gdi::{
    BLACK_BRUSH, GetStockObject, HBRUSH, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW,
    MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::{GetCurrentInputMessageSource, IMO_HARDWARE, INPUT_MESSAGE_SOURCE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL,
    VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetWindowDisplayAffinity, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, DestroyWindow, GWL_EXSTYLE, GWLP_USERDATA, GetCursorPos, GetForegroundWindow,
    GetWindowLongPtrW, HWND_TOPMOST, PostMessageW, IDC_ARROW, IDC_HAND, LoadCursorW, MA_NOACTIVATE, RegisterClassExW, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetCursor, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, WM_CAPTURECHANGED, WM_CHAR, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{BOOL, w};

const WM_MOUSELEAVE: u32 = 0x02A3;
/// Posted to ourselves, so the drag runs from the window and not from inside the event loop.
const WM_DRAG_OUT: u32 = 0x8000 + 40;

#[derive(Debug, Clone)]
pub enum WinEvent {
    /// Pointer position in window pixels.
    Move(i32, i32),
    Leave,
    /// Position, and whether a real mouse sent it rather than a program.
    Down(i32, i32, bool),
    Up,
    Wheel(i32),
    Key { code: u32, ctrl: bool, shift: bool, real: bool },
    Char(u16),
    Blur,
    Displays,
    /// Files were dropped on the island.
    Dropped(Vec<String>),
    /// A file dragged out of the island has been let go.
    DragEnded,
}

type Sink = Box<dyn Fn(isize, WinEvent)>;

thread_local! {
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
    static TRACKING: Cell<isize> = const { Cell::new(0) };
    static DRAGGED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Drags a file out of the island once the current message has been handled.
pub fn start_drag(hwnd: HWND, path: String) {
    DRAGGED.with(|d| *d.borrow_mut() = Some(path));
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_DRAG_OUT, WPARAM(0), LPARAM(0));
    }
}

/// Hands the file to whatever it is let go over. It is copied or linked, never moved.
fn drag_out(hwnd: HWND, path: &str) -> windows::core::Result<()> {
    unsafe {
        OleInitialize(None)?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>)?;
        let data: IDataObject = item.BindToHandler(None::<&IBindCtx>, &BHID_DataObject)?;
        SHDoDragDrop(Some(hwnd), &data, None::<&IDropSource>, DROPEFFECT_COPY | DROPEFFECT_LINK)?;
        Ok(())
    }
}

fn dropped_files(drop: HDROP) -> Vec<String> {
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None);
        let paths = (0..count.min(64))
            .filter_map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let length = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                (length > 0).then(|| String::from_utf16_lossy(&name[..length]))
            })
            .collect();
        DragFinish(drop);
        paths
    }
}

pub fn set_sink(sink: impl Fn(isize, WinEvent) + 'static) {
    SINK.with(|s| *s.borrow_mut() = Some(Box::new(sink)));
}

fn emit(hwnd: HWND, event: WinEvent) {
    SINK.with(|s| {
        if let Some(sink) = s.borrow().as_ref() {
            sink(hwnd.0 as isize, event);
        }
    });
}

/// Whether the message being handled came from a physical device. Posted messages and
/// `SendInput` do not.
fn from_hardware() -> bool {
    let mut source = INPUT_MESSAGE_SOURCE::default();
    unsafe { GetCurrentInputMessageSource(&mut source) }.is_ok() && source.originId == IMO_HARDWARE
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let x = i32::from(lparam.0 as u16 as i16);
    let y = i32::from((lparam.0 >> 16) as u16 as i16);
    match message {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            if TRACKING.get() != hwnd.0 as isize {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if unsafe { TrackMouseEvent(&mut track) }.is_ok() {
                    TRACKING.set(hwnd.0 as isize);
                }
            }
            emit(hwnd, WinEvent::Move(x, y));
        }
        WM_MOUSELEAVE => {
            TRACKING.set(0);
            emit(hwnd, WinEvent::Leave);
        }
        WM_LBUTTONDOWN => {
            unsafe {
                SetCapture(hwnd);
            }
            emit(hwnd, WinEvent::Down(x, y, from_hardware()));
        }
        WM_LBUTTONUP => {
            unsafe {
                let _ = ReleaseCapture();
            }
            emit(hwnd, WinEvent::Up);
        }
        // Another window took the mouse mid-drag.
        WM_CAPTURECHANGED => emit(hwnd, WinEvent::Up),
        WM_MOUSEWHEEL => emit(hwnd, WinEvent::Wheel(i32::from((wparam.0 >> 16) as u16 as i16))),
        WM_KEYDOWN => {
            let down = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
            emit(hwnd, WinEvent::Key { code: wparam.0 as u32, ctrl: down(VK_CONTROL.0), shift: down(VK_SHIFT.0), real: from_hardware() });
        }
        WM_CHAR => emit(hwnd, WinEvent::Char(wparam.0 as u16)),
        WM_KILLFOCUS => emit(hwnd, WinEvent::Blur),
        WM_DISPLAYCHANGE | WM_DPICHANGED => emit(hwnd, WinEvent::Displays),
        WM_DROPFILES => {
            let paths = dropped_files(HDROP(wparam.0 as *mut c_void));
            emit(hwnd, WinEvent::Dropped(paths));
        }
        WM_DRAG_OUT => {
            if let Some(path) = DRAGGED.with(|d| d.borrow_mut().take()) {
                unsafe {
                    let _ = ReleaseCapture();
                }
                let _ = drag_out(hwnd, &path);
                emit(hwnd, WinEvent::DragEnded);
            }
        }
        WM_SETCURSOR => unsafe {
            let hand = GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 1;
            if let Ok(cursor) = LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }) {
                SetCursor(Some(cursor));
            }
            return LRESULT(1);
        },
        _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
    LRESULT(0)
}

pub fn create_window() -> Option<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: instance.into(),
            lpszClassName: w!("DayGlassIsland"),
            ..Default::default()
        };
        // Fails harmlessly once the class exists.
        RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("DayGlassIsland"),
            w!("Sundive Island"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .ok()?;
        DragAcceptFiles(hwnd, true);
        Some(hwnd)
    }
}

unsafe extern "system" fn plain(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    /// Tint as 0xAABBGGRR.
    color: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionAttribute {
    attribute: u32,
    data: *mut c_void,
    size: usize,
}

/// A window that only blurs what is behind it. The blur call is one Windows keeps
/// undocumented, so it is looked up at run time and skipped if it has gone.
pub fn create_backdrop() -> Option<HWND> {
    const ACCENT_POLICY: u32 = 19;
    const BLUR_BEHIND: u32 = 3;
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(plain),
            hInstance: instance.into(),
            lpszClassName: w!("DayGlassBackdrop"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("DayGlassBackdrop"),
            w!("Sundive Backdrop"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .ok()?;
        let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
        if let Some(address) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) {
            type Set = unsafe extern "system" fn(HWND, *mut CompositionAttribute) -> i32;
            let set: Set = std::mem::transmute(address);
            let mut policy = AccentPolicy { state: BLUR_BEHIND, flags: 0, color: 0, animation: 0 };
            let mut data = CompositionAttribute {
                attribute: ACCENT_POLICY,
                data: (&raw mut policy).cast(),
                size: size_of::<AccentPolicy>(),
            };
            set(hwnd, &mut data);
        }
        let corners = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const corners).cast(), size_of_val(&corners) as u32);
        let no_border: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&raw const no_border).cast(), 4);
        Some(hwnd)
    }
}

/// A black strip along the top of one screen. It is registered as an app bar, so Windows
/// keeps other windows below it, and gives the space back when it is dropped.
pub struct Bar {
    pub monitor: isize,
    hwnd: HWND,
    /// Left, top, right and height last asked for.
    placed: Option<(i32, i32, i32, i32)>,
    visible: bool,
}

unsafe extern "system" fn black(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

impl Bar {
    pub fn new(monitor: isize) -> Option<Bar> {
        unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(black),
                hInstance: instance.into(),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszClassName: w!("DayGlassBar"),
                ..Default::default()
            };
            RegisterClassExW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                w!("DayGlassBar"),
                w!("Sundive Bar"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .ok()?;
            let mut data = bar_data(hwnd);
            SHAppBarMessage(ABM_NEW, &mut data);
            Some(Bar { monitor, hwnd, placed: None, visible: false })
        }
    }

    pub fn place(&mut self, screen: (i32, i32, i32, i32), height: i32, show: bool) {
        let want = (screen.0, screen.1, screen.2, height);
        if self.placed != Some(want) {
            self.placed = Some(want);
            let mut data = bar_data(self.hwnd);
            data.uEdge = ABE_TOP;
            data.rc = RECT { left: screen.0, top: screen.1, right: screen.2, bottom: screen.1 + height };
            unsafe {
                SHAppBarMessage(ABM_QUERYPOS, &mut data);
                data.rc.bottom = data.rc.top + height;
                SHAppBarMessage(ABM_SETPOS, &mut data);
                let r = data.rc;
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
            }
        }
        if self.visible != show {
            self.visible = show;
            show_window(self.hwnd, show);
        }
    }

    pub fn hide_from_capture(&self, hide: bool) {
        hide_from_capture(self.hwnd, hide);
    }

    /// Keeps the strip directly under the island.
    pub fn put_below(&self, island: HWND) {
        put_below(self.hwnd, island);
    }
}

fn bar_data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() }
}

impl Drop for Bar {
    fn drop(&mut self) {
        let mut data = bar_data(self.hwnd);
        unsafe {
            SHAppBarMessage(ABM_REMOVE, &mut data);
        }
        destroy(self.hwnd);
    }
}

/// The radius Windows rounds a window's corners to, before scaling for the display.
const SYSTEM_CORNER: f32 = 8.0;

/// Fits the backdrop inside the island's body and keeps it directly underneath. The blur cannot
/// follow a custom outline, only Windows' small round corners, so it sits in far enough that
/// those stay within the body's larger curve.
pub fn place_backdrop(hwnd: HWND, above: HWND, at: (i32, i32), size: (i32, i32), radius: f32, dpi: f32, notch: bool) {
    let corner = SYSTEM_CORNER * dpi;
    let inset = ((radius - corner).max(0.0) * 0.293).ceil() as i32 + 1;
    // A notch is flush with the screen edge: its top corners go above it, out of sight.
    let above_edge = if notch { corner.ceil() as i32 + 1 } else { -inset };
    let width = (size.0 - inset * 2).max(1);
    let height = (size.1 - inset + above_edge).max(1);
    unsafe {
        let _ = SetWindowPos(hwnd, Some(above), at.0 + inset, at.1 - above_edge, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

pub fn put_below(hwnd: HWND, above: HWND) {
    unsafe {
        let _ = SetWindowPos(hwnd, Some(above), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

pub fn destroy(hwnd: HWND) {
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

fn show_window(hwnd: HWND, visible: bool) {
    show(hwnd, visible);
}

pub fn show(hwnd: HWND, visible: bool) {
    unsafe {
        let _ = ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}

pub fn keep_topmost(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

pub fn set_hand_cursor(hwnd: HWND, hand: bool) {
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, isize::from(hand));
        if let Ok(cursor) = LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }) {
            SetCursor(Some(cursor));
        }
    }
}

/// Leaves a window out of screen shares, recordings and screenshots, or puts it back. It
/// stays on the user's own screen either way.
pub fn hide_from_capture(hwnd: HWND, hide: bool) {
    let want = if hide { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
    unsafe {
        let mut now = 0;
        if GetWindowDisplayAffinity(hwnd, &mut now).is_ok() && now == want.0 {
            return;
        }
        let _ = SetWindowDisplayAffinity(hwnd, want);
    }
}

/// Allows the island to take the keyboard (typing a task name), or gives that up again.
pub fn set_keyboard(hwnd: HWND, on: bool) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let flag = WS_EX_NOACTIVATE.0 as isize;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if on { style & !flag } else { style | flag });
        if on {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
        }
    }
}

pub fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

pub fn restore_foreground(hwnd: HWND) {
    if !hwnd.is_invalid() {
        unsafe {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    pub handle: isize,
    /// Device name such as \\.\DISPLAY1, stable enough to remember a choice.
    pub id: String,
    pub primary: bool,
    pub rect: (i32, i32, i32, i32),
    pub scale: f32,
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let list = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) }.as_bool() {
        let r = info.monitorInfo.rcMonitor;
        let end = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
        list.push(Monitor {
            handle: monitor.0 as isize,
            id: String::from_utf16_lossy(&info.szDevice[..end]),
            primary: info.monitorInfo.dwFlags & 1 != 0,
            rect: (r.left, r.top, r.right, r.bottom),
            scale: dpi_x as f32 / 96.0,
        });
    }
    true.into()
}

/// All monitors, the primary one first.
pub fn monitors() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(collect), LPARAM((&raw mut list) as isize));
    }
    list.sort_by(|a, b| (!a.primary, &a.id).cmp(&(!b.primary, &b.id)));
    list
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

pub fn cursor_monitor() -> isize {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
        MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST).0 as isize
    }
}

pub fn foreground_monitor() -> isize {
    unsafe { MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST).0 as isize }
}
