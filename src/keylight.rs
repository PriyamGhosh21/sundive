//! Keyboard backlight on HP laptops. HP's firmware interface answers only an administrator, so
//! each press runs one small fixed script that Windows asks the user to approve. Nothing stays
//! elevated afterwards.

use std::thread;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{PCWSTR, w};

/// Reads the light (command type 4) and writes the opposite (type 5). Exit 10: now on, 11: now off.
/// The values are those the open-source OmenMon project uses. Keep it free of double quotes.
const SCRIPT: &str = "$ErrorActionPreference='Stop'; \
try { \
$b=Get-CimInstance -Namespace root\\wmi -ClassName hpqBIntM; \
$c=Get-CimClass -Namespace root\\wmi -ClassName hpqBDataIn; \
function Send($type,$value,$out){ \
$in=New-CimInstance -CimClass $c -ClientOnly -Property @{Sign=[byte[]](0x53,0x45,0x43,0x55);Command=[uint32]0x20009;CommandType=[uint32]$type;hpqBData=[byte[]]($value,0,0,0);Size=[uint32]4}; \
(Invoke-CimMethod -InputObject $b -MethodName ('hpqBIOSInt'+$out) -Arguments @{InData=[CimInstance]$in}).OutData }; \
$now=Send 4 0 4; if($now.rwReturnCode -ne 0){exit 2}; \
$next=if($now.Data[0] -eq 0xE4){0x64}else{0xE4}; \
if((Send 5 $next 0).rwReturnCode -ne 0){exit 3}; \
if($next -eq 0xE4){exit 10}else{exit 11} \
} catch { exit 1 }";

/// Whether this is an HP machine, the only kind the command is for.
pub fn supported() -> bool {
    let mut text = [0u16; 64];
    let mut bytes = size_of_val(&text) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("HARDWARE\\DESCRIPTION\\System\\BIOS"),
            w!("SystemManufacturer"),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    let maker = String::from_utf16_lossy(&text).trim_end_matches('\0').to_ascii_uppercase();
    status.is_ok() && (maker.starts_with("HP") || maker.starts_with("HEWLETT"))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `Ok` says whether the light is now on. `Err(false)` means the request was declined.
fn run() -> Result<bool, bool> {
    // Full path, no profile: nothing the user's folders hold can run elevated.
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let program = wide(&format!("{root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"));
    let arguments = wide(&format!("-NoProfile -NonInteractive -WindowStyle Hidden -Command \"{SCRIPT}\""));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|_| false)?;
        let mut code = 1;
        WaitForSingleObject(info.hProcess, INFINITE);
        let read = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        read.map_err(|_| true)?;
        match code {
            10 => Ok(true),
            11 => Ok(false),
            _ => Err(true),
        }
    }
}

/// Switches the light over, off the window thread while Windows waits for the answer.
pub fn toggle(done: impl FnOnce(Result<bool, bool>) + Send + 'static) {
    thread::Builder::new().name("dayglass-keylight".into()).spawn(move || done(run())).ok();
}
