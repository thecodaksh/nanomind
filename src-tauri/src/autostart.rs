//! Start with Windows, through the per-user Run key.
//!
//! HKCU, not HKLM: the NSIS installer is per-user (`installMode:
//! "currentUser"`) and nothing here needs elevation. The uninstaller removes
//! the same value (`src-tauri/nsis/hooks.nsh`), so a removed app does not try
//! to launch on sign-in.

/// Launch argument for a start with no window: the app sits in the tray.
pub const HIDDEN_ARG: &str = "--hidden";

#[cfg(windows)]
mod imp {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW,
    };

    use super::HIDDEN_ARG;

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE: &str = "NanoMind";

    fn wide(text: &str) -> Vec<u16> {
        OsStr::new(text).encode_wide().chain(Some(0)).collect()
    }

    /// The exact command Windows runs at sign-in.
    fn command() -> Result<String, String> {
        let exe = std::env::current_exe()
            .map_err(|error| format!("cannot read the app path: {error}"))?;
        Ok(format!("\"{}\" {HIDDEN_ARG}", exe.display()))
    }

    pub fn apply(on: bool) -> Result<(), String> {
        let key = wide(RUN_KEY);
        let name = wide(VALUE);
        let status = unsafe {
            if on {
                let value = wide(&command()?);
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    value.as_ptr().cast(),
                    (value.len() * 2) as u32,
                )
            } else {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
            }
        };
        // An absent value is already the state an "off" switch asks for.
        if status == ERROR_SUCCESS || (!on && status == ERROR_FILE_NOT_FOUND) {
            Ok(())
        } else {
            Err(format!(
                "Windows refused the Run key change (error {status})"
            ))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn apply(_on: bool) -> Result<(), String> {
        Ok(())
    }
}

pub use imp::apply;
