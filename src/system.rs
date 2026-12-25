//! Windows toggles and readings for the island: radios, sound, power and load.
//! One thread does all of it and only polls while the island is open.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole, eRender};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, GetSystemPowerStatus, SYSTEM_POWER_STATUS,
    SetThreadExecutionState,
};
use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::core::{Result, w};

/// Processor history kept for the graph.
pub const HISTORY: usize = 48;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SystemInfo {
    /// `None` when the PC has no such radio.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub muted: Option<bool>,
    pub volume: Option<f32>,
    pub mic_muted: Option<bool>,
    pub keep_awake: bool,
    /// Whether this maker's keyboard light can be asked for.
    pub keyboard_light: bool,
    pub cpu: u8,
    pub cpu_history: Vec<u8>,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disk_free: u64,
    pub disk_total: u64,
    /// Charge in percent, and whether the charger is connected.
    pub battery: Option<(u8, bool)>,
    /// Bytes per second.
    pub net_down: u64,
    pub net_up: u64,
    pub uptime_secs: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum SystemCmd {
    #[default]
    Poll,
    ToggleWifi,
    ToggleBluetooth,
    ToggleMute,
    ToggleMic,
    Volume(f32),
    KeepAwake,
}

/// How often the readings are wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watch {
    Off,
    /// For the summary in the closed bar.
    Slow,
    /// For an open panel.
    Fast,
}

pub struct System {
    tx: Sender<SystemCmd>,
    watching: Arc<AtomicU8>,
}

impl System {
    /// `on_change` gets fresh readings; `on_blocked` a settings page to open when Windows refuses a toggle.
    pub fn spawn(
        on_change: impl Fn(SystemInfo) + Send + 'static,
        on_blocked: impl Fn(&'static str) + Send + 'static,
    ) -> Self {
        let (tx, rx) = channel::<SystemCmd>();
        let watching = Arc::new(AtomicU8::new(Watch::Off as u8));
        let flag = watching.clone();
        thread::Builder::new()
            .name("dayglass-system".into())
            .spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
                let mut sampler = Sampler::default();
                let mut last = SystemInfo::default();
                loop {
                    let pace = if flag.load(Ordering::Relaxed) == Watch::Slow as u8 { 5000 } else { 1500 };
                    let cmd = match rx.recv_timeout(Duration::from_millis(pace)) {
                        Ok(cmd) => Some(cmd),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    match cmd {
                        Some(SystemCmd::ToggleWifi) => {
                            if !toggle_radio(RadioKind::WiFi) {
                                on_blocked("ms-settings:network-wifi");
                            }
                        }
                        Some(SystemCmd::ToggleBluetooth) => {
                            if !toggle_radio(RadioKind::Bluetooth) {
                                on_blocked("ms-settings:bluetooth");
                            }
                        }
                        Some(SystemCmd::ToggleMute) => {
                            let _ = endpoint(false).and_then(|e| unsafe { e.SetMute(!e.GetMute()?.as_bool(), std::ptr::null()) });
                        }
                        Some(SystemCmd::ToggleMic) => {
                            let _ = endpoint(true).and_then(|e| unsafe { e.SetMute(!e.GetMute()?.as_bool(), std::ptr::null()) });
                        }
                        Some(SystemCmd::Volume(level)) => {
                            let _ = endpoint(false)
                                .and_then(|e| unsafe { e.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null()) });
                        }
                        Some(SystemCmd::KeepAwake) => {
                            // Held by this thread, so it ends with the app.
                            sampler.keep_awake = !sampler.keep_awake;
                            let hold = if sampler.keep_awake { ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { Default::default() };
                            unsafe {
                                SetThreadExecutionState(ES_CONTINUOUS | hold);
                            }
                        }
                        Some(SystemCmd::Poll) => {}
                        None if flag.load(Ordering::Relaxed) == Watch::Off as u8 => continue,
                        None => {}
                    }
                    let now = sampler.read(&last);
                    if now != last || cmd == Some(SystemCmd::Poll) {
                        last = now.clone();
                        on_change(now);
                    }
                }
            })
            .ok();
        Self { tx, watching }
    }

    pub fn send(&self, cmd: SystemCmd) {
        let _ = self.tx.send(cmd);
    }

    /// Polling runs only while something shows the readings.
    pub fn watch(&self, pace: Watch) {
        // Faster than before: read at once rather than after the old wait.
        if self.watching.swap(pace as u8, Ordering::Relaxed) < pace as u8 {
            self.send(SystemCmd::Poll);
        }
    }
}

fn radios() -> Vec<Radio> {
    Radio::GetRadiosAsync().and_then(|op| op.join()).map(|list| list.into_iter().collect()).unwrap_or_default()
}

fn radio(list: &[Radio], kind: RadioKind) -> Option<&Radio> {
    list.iter().find(|r| r.Kind().is_ok_and(|k| k == kind))
}

fn radio_on(list: &[Radio], kind: RadioKind) -> Option<bool> {
    radio(list, kind)?.State().ok().map(|s| s == RadioState::On)
}

fn set_radio(radio: &Radio, on: bool) -> bool {
    let allowed = Radio::RequestAccessAsync().and_then(|op| op.join()).is_ok_and(|s| s == RadioAccessStatus::Allowed);
    let state = if on { RadioState::On } else { RadioState::Off };
    allowed && radio.SetStateAsync(state).and_then(|op| op.join()).is_ok_and(|s| s == RadioAccessStatus::Allowed)
}

fn toggle_radio(kind: RadioKind) -> bool {
    let list = radios();
    radio(&list, kind).zip(radio_on(&list, kind)).is_some_and(|(radio, on)| set_radio(radio, !on))
}

fn endpoint(microphone: bool) -> Result<IAudioEndpointVolume> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = all.GetDefaultAudioEndpoint(if microphone { eCapture } else { eRender }, eConsole)?;
        device.Activate(CLSCTX_ALL, None)
    }
}

fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

#[derive(Default)]
struct Sampler {
    keep_awake: bool,
    /// Idle and total processor time at the last reading.
    cpu: Option<(u64, u64)>,
    /// Bytes received and sent, and when.
    net: Option<(u64, u64, Instant)>,
}

impl Sampler {
    fn read(&mut self, last: &SystemInfo) -> SystemInfo {
        let sound = endpoint(false).ok();
        let mic = endpoint(true).ok();
        let muted = |e: &IAudioEndpointVolume| unsafe { e.GetMute().ok().map(|m| m.as_bool()) };
        let list = radios();
        let mut info = SystemInfo {
            wifi: radio_on(&list, RadioKind::WiFi),
            bluetooth: radio_on(&list, RadioKind::Bluetooth),
            muted: sound.as_ref().and_then(muted),
            volume: sound
                .as_ref()
                .and_then(|e| unsafe { e.GetMasterVolumeLevelScalar().ok() })
                .map(|v| (v * 100.0).round() / 100.0),
            mic_muted: mic.as_ref().and_then(muted),
            keep_awake: self.keep_awake,
            keyboard_light: crate::keylight::supported(),
            cpu_history: last.cpu_history.clone(),
            uptime_secs: unsafe { GetTickCount64() } / 60_000 * 60,
            ..SystemInfo::default()
        };

        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok() {
            // Kernel time includes idle time.
            let now = (ticks(idle), ticks(kernel) + ticks(user));
            if let Some((idle0, total0)) = self.cpu {
                let total = now.1.saturating_sub(total0);
                if total > 0 {
                    let busy = total.saturating_sub(now.0.saturating_sub(idle0));
                    info.cpu = (busy * 100 / total).min(100) as u8;
                }
            }
            self.cpu = Some(now);
            info.cpu_history.push(info.cpu);
            let extra = info.cpu_history.len().saturating_sub(HISTORY);
            info.cpu_history.drain(..extra);
        }

        let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok() {
            info.mem_total = memory.ullTotalPhys;
            info.mem_used = memory.ullTotalPhys.saturating_sub(memory.ullAvailPhys);
        }

        let (mut free, mut total) = (0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut free), Some(&mut total), None) }.is_ok() {
            (info.disk_free, info.disk_total) = (free, total);
        }

        let mut power = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.BatteryFlag & 128 == 0 && power.BatteryLifePercent <= 100 {
            info.battery = Some((power.BatteryLifePercent, power.ACLineStatus == 1));
        }

        if let Some((received, sent)) = network_bytes() {
            let now = Instant::now();
            if let Some((r0, s0, at)) = self.net {
                let secs = now.duration_since(at).as_secs_f64().max(0.2);
                info.net_down = (received.saturating_sub(r0) as f64 / secs) as u64;
                info.net_up = (sent.saturating_sub(s0) as f64 / secs) as u64;
            }
            self.net = Some((received, sent, now));
        }
        info
    }
}

/// Totals over the physical network adapters that are up.
fn network_bytes() -> Option<(u64, u64)> {
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return None;
        }
        let rows = std::slice::from_raw_parts((&raw const (*table).Table).cast::<windows::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2>(), (*table).NumEntries as usize);
        let (mut received, mut sent) = (0u64, 0u64);
        for row in rows {
            // Bit 0 marks a hardware interface; the rest are filters and virtual adapters.
            if row.OperStatus == IfOperStatusUp && row.InterfaceAndOperStatusFlags._bitfield & 1 == 1 {
                received += row.InOctets;
                sent += row.OutOctets;
            }
        }
        FreeMibTable(table.cast());
        Some((received, sent))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads real values. Radios are never written; each mute gets its current value back.
    #[test]
    #[ignore = "talks to this PC's radios and sound devices"]
    fn probe() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut sampler = Sampler::default();
        let first = sampler.read(&SystemInfo::default());
        thread::sleep(Duration::from_millis(1100));
        let info = sampler.read(&first);
        println!("{info:?}");
        let access = Radio::RequestAccessAsync().and_then(|op| op.join());
        println!("radio control allowed: {}", access.is_ok_and(|a| a == RadioAccessStatus::Allowed));
        for (microphone, muted) in [(false, info.muted), (true, info.mic_muted)] {
            if let Some(muted) = muted {
                let write = endpoint(microphone).and_then(|e| unsafe { e.SetMute(muted, std::ptr::null()) });
                println!("mute (mic: {microphone}) writable: {}", write.is_ok());
            }
        }
    }
}
