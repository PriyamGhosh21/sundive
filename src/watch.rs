//! Watches Caps Lock and the battery. It reads the lock's on/off state, never keystrokes.

use std::thread;
use std::time::Duration;

use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    Caps(bool),
    /// Charge in percent, and whether the charger is connected.
    Power(u8, bool),
}

fn caps() -> bool {
    unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) & 1 != 0 }
}

fn power() -> Option<(u8, bool)> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    let present = status.BatteryFlag & 128 == 0 && status.BatteryLifePercent <= 100;
    present.then(|| (status.BatteryLifePercent, status.ACLineStatus == 1))
}

pub fn spawn(on_change: impl Fn(Change) + Send + 'static) {
    thread::Builder::new()
        .name("dayglass-watch".into())
        .spawn(move || {
            let mut lock = caps();
            let mut last = None;
            for tick in 0u64.. {
                let now = caps();
                if now != lock {
                    lock = now;
                    on_change(Change::Caps(now));
                }
                // The battery moves slowly: about every two seconds is plenty.
                if tick % 14 == 0 {
                    let reading = power();
                    if reading != last {
                        last = reading;
                        if let Some((charge, plugged)) = reading {
                            on_change(Change::Power(charge, plugged));
                        }
                    }
                }
                thread::sleep(Duration::from_millis(150));
            }
        })
        .ok();
}
