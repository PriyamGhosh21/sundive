use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;

#[cfg(windows)]
use windows::Win32::Foundation::CloseHandle;
#[cfg(windows)]
use windows::Win32::System::SystemInformation::GetTickCount;
#[cfg(windows)]
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
};
#[cfg(windows)]
use windows::core::PWSTR;

#[derive(Debug, Clone)]
pub struct ForegroundSample {
    pub exe_name: String,
    pub window_title: String,
    pub idle_secs: u64,
}

#[cfg(windows)]
pub fn sample_foreground() -> Option<ForegroundSample> {
    unsafe {
        let idle_secs = query_idle_secs();
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }

        let exe_name = query_process_exe_name(pid).unwrap_or_else(|| "Windows".into());

        // Read title ephemerally inside memory solely to extract project/domain;
        // callers immediately discard the raw title.
        let mut title_buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut title_buf);
        let window_title = if len > 0 {
            OsString::from_wide(&title_buf[..len as usize])
                .to_string_lossy()
                .into_owned()
        } else {
            String::new()
        };

        Some(ForegroundSample {
            exe_name,
            window_title,
            idle_secs,
        })
    }
}

#[cfg(not(windows))]
pub fn sample_foreground() -> Option<ForegroundSample> {
    None
}

#[cfg(windows)]
unsafe fn query_process_exe_name(pid: u32) -> Option<String> {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()? };
    let mut path_buf = [0u16; 512];
    let mut size = path_buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path_buf.as_mut_ptr()),
            &mut size,
        )
    };
    let _ = unsafe { CloseHandle(handle) };
    if ok.is_err() || size == 0 {
        return None;
    }
    let full = OsString::from_wide(&path_buf[..size as usize])
        .to_string_lossy()
        .into_owned();
    Path::new(&full)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
}

#[cfg(windows)]
unsafe fn query_idle_secs() -> u64 {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        let now_ticks = unsafe { GetTickCount() };
        let diff_ms = now_ticks.wrapping_sub(info.dwTime);
        u64::from(diff_ms / 1000)
    } else {
        0
    }
}
