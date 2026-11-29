//! Laptop battery and Energy saver state.
use super::Battery;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// Battery flag bits from `SYSTEM_POWER_STATUS`.
const CHARGING: u8 = 8;
const NO_BATTERY: u8 = 128;

pub fn read() -> (Option<Battery>, bool) {
    let mut status = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
        return (None, false);
    }
    // 255 means "unknown", which also has the no-battery bit set.
    let battery = (status.BatteryFlag & NO_BATTERY == 0 && status.BatteryLifePercent <= 100)
        .then_some(Battery { percent: status.BatteryLifePercent, charging: status.BatteryFlag & CHARGING != 0 });
    (battery, status.SystemStatusFlag == 1)
}
