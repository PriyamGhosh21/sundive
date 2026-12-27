use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tao::window::Window;

use crate::model::SystemA11y;

#[cfg(windows)]
use windows::Win32::Foundation::HWND;
#[cfg(windows)]
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMWCP_ROUND, DwmSetWindowAttribute,
};
#[cfg(windows)]
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    REG_SZ,
};
#[cfg(windows)]
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
    ShellExecuteW,
};
#[cfg(windows)]
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONINFORMATION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW, SPI_GETCLIENTAREAANIMATION,
    SPI_GETHIGHCONTRAST, SW_SHOW, SystemParametersInfoW,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};
#[cfg(windows)]
use windows::core::{PCWSTR, w};

pub fn hwnd_from_window(window: &Window) -> Option<isize> {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

#[cfg(windows)]
fn to_hwnd(raw: isize) -> HWND {
    HWND(raw as *mut c_void)
}

#[cfg(windows)]
pub fn apply_dashboard_chrome(raw_hwnd: isize, dark_mode: bool) {
    let hwnd = to_hwnd(raw_hwnd);
    unsafe {
        let dark_val: i32 = if dark_mode { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_val as *const _ as *const c_void,
            size_of::<i32>() as u32,
        );
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const c_void,
            size_of::<i32>() as u32,
        );
        let backdrop: DWM_SYSTEMBACKDROP_TYPE = DWMSBT_MAINWINDOW;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as *const c_void,
            size_of::<i32>() as u32,
        );
    }
}

#[cfg(not(windows))]
pub fn apply_dashboard_chrome(_raw_hwnd: isize, _dark_mode: bool) {}

#[cfg(windows)]
pub fn read_system_a11y() -> SystemA11y {
    let dark_mode = read_reg_dword(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("AppsUseLightTheme"),
    )
    .map(|v| v == 0)
    .unwrap_or(true);

    let transparency_enabled = read_reg_dword(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("EnableTransparency"),
    )
    .map(|v| v != 0)
    .unwrap_or(true);

    let reduce_motion = unsafe {
        let mut client_anim: i32 = 1;
        let ok = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut client_anim as *mut _ as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        ok.is_ok() && client_anim == 0
    };

    let high_contrast = unsafe {
        let mut hc = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let ok = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            size_of::<HIGHCONTRASTW>() as u32,
            Some(&mut hc as *mut _ as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        ok.is_ok() && (hc.dwFlags & HCF_HIGHCONTRASTON) != Default::default()
    };

    let fullscreen_active = unsafe {
        match SHQueryUserNotificationState() {
            Ok(state) => matches!(
                state,
                QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE | QUNS_BUSY
            ),
            Err(_) => false,
        }
    };

    SystemA11y {
        dark_mode,
        reduce_motion,
        reduce_transparency: !transparency_enabled,
        high_contrast,
        fullscreen_active,
    }
}

#[cfg(not(windows))]
pub fn read_system_a11y() -> SystemA11y {
    SystemA11y::default()
}

#[cfg(windows)]
fn read_reg_dword(subkey: PCWSTR, value: PCWSTR) -> Option<u32> {
    let mut data: u32 = 0;
    let mut size: u32 = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            value,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut _ as *mut c_void),
            Some(&mut size),
        )
    };
    if status.is_ok() { Some(data) } else { None }
}

/// Says that WebView2 is missing and offers its download page. On a thread of its own, so the
/// island carries on behind the box.
#[cfg(windows)]
pub fn offer_webview2() {
    static ASKING: AtomicBool = AtomicBool::new(false);
    if ASKING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let text = w!("Settings and the music player need Microsoft Edge WebView2 Runtime, which is not on this PC.\n\nOpen Microsoft's download page? Get the \"Evergreen Bootstrapper\", run it, then open Settings again.");
        // SAFETY: both strings are constants and the box has no owner.
        let answer = unsafe { MessageBoxW(None, text, w!("Sundive"), MB_YESNO | MB_ICONINFORMATION | MB_SETFOREGROUND | MB_TOPMOST) };
        if answer == IDYES {
            open_uri("https://developer.microsoft.com/microsoft-edge/webview2/#download-section");
        }
        ASKING.store(false, Ordering::SeqCst);
    });
}

#[cfg(not(windows))]
pub fn offer_webview2() {}

#[cfg(windows)]
pub fn open_uri(target: &str) {
    let wide: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOW,
        );
    }
}

#[cfg(not(windows))]
pub fn open_uri(_target: &str) {}

/// Opens the folder holding `path`, with it selected.
pub fn show_in_folder(path: &str) {
    use std::os::windows::process::CommandExt;
    // Windows paths cannot hold a quote, so this stays one argument.
    if !path.contains('"') {
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn();
    }
}

/// Brings up an app by the id Windows gives it, as the notification centre would.
#[cfg(windows)]
pub fn open_app(app_id: &str) {
    if app_id.is_empty() || app_id.len() > 260 || app_id.contains(['"', '\0']) {
        return;
    }
    let target: Vec<u16> = format!("\"shell:AppsFolder\\{app_id}\"").encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = ShellExecuteW(None, w!("open"), w!("explorer.exe"), PCWSTR(target.as_ptr()), None, SW_SHOW);
    }
}

#[cfg(not(windows))]
pub fn open_app(_app_id: &str) {}

#[cfg(windows)]
pub fn set_launch_at_startup(enabled: bool) -> Result<(), String> {
    let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let value_name = w!("Sundive");
    // The entry written under the app's earlier name is replaced by this one.
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, subkey, w!("DayGlassWin")) };
    if enabled {
        let exe = std::env::current_exe().map_err(|e| format!("exe path failed: {e}"))?;
        let quoted = format!("\"{}\"", exe.display());
        let wide: Vec<u16> = quoted.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes_len = (wide.len() * 2) as u32;
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                subkey,
                value_name,
                REG_SZ.0,
                Some(wide.as_ptr() as *const c_void),
                bytes_len,
            )
        };
        if status.is_ok() {
            Ok(())
        } else {
            Err(format!("registry write failed: {status:?}"))
        }
    } else {
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, subkey, value_name) };
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn set_launch_at_startup(_enabled: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub fn lock_screen() {
    unsafe {
        let _ = windows::Win32::System::Shutdown::LockWorkStation();
    }
}

#[cfg(not(windows))]
pub fn lock_screen() {}

/// Spawns a zero-CPU Win32 thread waiting on `WM_HOTKEY`: Ctrl+Alt+D opens the island and
/// Ctrl+Alt+V listens for a spoken task. `on_trigger` is told whether it was the voice key.
/// A key another program already holds is left to it.
#[cfg(windows)]
pub fn spawn_global_hotkey(on_trigger: impl Fn(bool) + Send + 'static) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

    std::thread::Builder::new()
        .name("dayglass-hotkey".into())
        .spawn(move || unsafe {
            const OPEN: i32 = 1;
            const VOICE: i32 = 2;
            let mut any = false;
            for (id, key) in [(OPEN, b'D'), (VOICE, b'V')] {
                any |= RegisterHotKey(None, id, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, u32::from(key)).is_ok();
            }
            if !any {
                return;
            }
            // Windows lets go of the keys when the thread ends.
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_HOTKEY {
                    on_trigger(msg.wParam.0 == VOICE as usize);
                }
            }
        })
        .ok();
}

#[cfg(not(windows))]
pub fn spawn_global_hotkey(_on_trigger: impl Fn(bool) + Send + 'static) {}

/// True when another copy of the app already holds the named mutex.
#[cfg(windows)]
pub fn already_running() -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    // The handle is deliberately never closed: Windows releases it when the process ends.
    unsafe { CreateMutexW(None, false, w!("Local\\DayGlassWin")).is_ok() && GetLastError() == ERROR_ALREADY_EXISTS }
}

#[cfg(not(windows))]
pub fn already_running() -> bool {
    false
}
