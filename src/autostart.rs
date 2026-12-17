//! "Start at login": a value under HKCU\...\CurrentVersion\Run pointing at this exe.
//! The registry is the source of truth, so the menu stays right if the user turns the
//! entry off in Task Manager's Startup apps or Settings.

use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::core::{PCWSTR, w};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE_NAME: PCWSTR = w!("Image64 Tray");
// Task Manager's Startup apps and Settings > Apps > Startup turn an entry off here
// instead of deleting it. The first byte is odd (0x03) when it's turned off.
const APPROVED_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");

fn command_line() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\"", exe.display()))
}

fn stored_command() -> Option<String> {
    unsafe {
        let mut size = 0u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE_NAME,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        );
        if status.is_err() || size == 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE_NAME,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        );
        if status.is_err() {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

fn turned_off_in_windows() -> bool {
    unsafe {
        let mut data = [0u8; 12];
        let mut size = data.len() as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED_KEY,
            VALUE_NAME,
            RRF_RT_REG_BINARY,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        );
        status.is_ok() && size > 0 && data[0] & 1 == 1
    }
}

pub fn is_enabled() -> bool {
    stored_command().is_some() && !turned_off_in_windows()
}

pub fn set_enabled(enabled: bool) -> bool {
    unsafe {
        // Clear any "turned off" mark so the toggle in the menu wins.
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED_KEY, VALUE_NAME);
        if !enabled {
            let status = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE_NAME);
            return status.is_ok() || !is_enabled();
        }
    }
    write_run_value()
}

fn write_run_value() -> bool {
    let Some(cmd) = command_line() else {
        return false;
    };
    let data: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE_NAME,
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            (data.len() * 2) as u32,
        )
        .is_ok()
    }
}

/// If start at login is on but points at an old location (the exe was moved or
/// reinstalled elsewhere), point it at this copy.
pub fn refresh_path() {
    if let (Some(stored), Some(current)) = (stored_command(), command_line())
        && !stored.eq_ignore_ascii_case(&current)
    {
        // Keeps a "turned off" mark from Task Manager as it is.
        write_run_value();
    }
}
