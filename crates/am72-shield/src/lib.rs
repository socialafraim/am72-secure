//! Win32 shields: keep the player window out of screen capture, and notice
//! recorder or debugger processes while it runs.
//!
//! Both come from the owner's blueprint (ADR-0010). Neither is a security
//! boundary on its own: a determined attacker with kernel access can bypass
//! both. They raise the cost of the casual path - a screen recorder and a
//! process list - and the documentation says so.

#![deny(unsafe_code)]

use am72_core::{Am72Error, Code};

/// Names of processes that record the screen or debug other processes.
///
/// Only programs whose whole purpose is capturing or inspecting another process
/// belong here. Windows keeps several helpers resident all the time - the
/// Snipping Tool, the Xbox Game Bar, the graphics driver's own processes - and a
/// student must never be refused because of one of those. That is why
/// `snippingtool.exe` is not in the list even though it can take a screenshot:
/// Windows 11 runs it from login to shutdown.
///
/// The strings are obfuscated in the binary so a casual `strings` pass does not
/// reveal what the player looks for.
#[cfg(windows)]
fn blocked_process_names() -> [String; 10] {
    [
        obfstr::obfstr!("obs64.exe").to_string(),
        obfstr::obfstr!("obs32.exe").to_string(),
        obfstr::obfstr!("camtasia.exe").to_string(),
        obfstr::obfstr!("bdcam.exe").to_string(),
        obfstr::obfstr!("fraps.exe").to_string(),
        obfstr::obfstr!("x64dbg.exe").to_string(),
        obfstr::obfstr!("x32dbg.exe").to_string(),
        obfstr::obfstr!("ida64.exe").to_string(),
        obfstr::obfstr!("ida32.exe").to_string(),
        obfstr::obfstr!("cheatengine-x86_64.exe").to_string(),
    ]
}

/// Ask Windows to leave this window out of every capture.
///
/// Returns `true` when the stronger `WDA_EXCLUDEFROMCAPTURE` mode was accepted,
/// `false` when only `WDA_MONITOR` (black rectangle in older recorders) was.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn exclude_from_capture(window: isize) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR,
    };

    let hwnd = window as *mut core::ffi::c_void;
    // SAFETY: `window` is the HWND the player was given by the window system.
    // The call only sets a display attribute on that window.
    let strong = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) };
    if strong != 0 {
        return true;
    }
    // SAFETY: same handle, weaker attribute, used when the strong one is refused.
    let weak = unsafe { SetWindowDisplayAffinity(hwnd, WDA_MONITOR) };
    weak != 0
}

/// Ask Windows to leave this window out of every capture. Other platforms have
/// no equivalent, so this reports that the entry point is Windows-only.
#[cfg(not(windows))]
pub fn exclude_from_capture(_window: isize) -> bool {
    false
}

/// The first blocked process found, if any.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn blocked_process_running() -> Option<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    let blocked = blocked_process_names();
    // SAFETY: the snapshot handle is closed on every path below, and the entry
    // struct is a plain value that Windows fills in.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

        let mut found = None;
        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let name = exe_name(&entry);
                if let Some(hit) = blocked.iter().find(|b| b.eq_ignore_ascii_case(&name)) {
                    found = Some(hit.clone());
                    break;
                }
                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snapshot);
        found
    }
}

/// The first blocked process found, if any. Other platforms have no equivalent.
#[cfg(not(windows))]
pub fn blocked_process_running() -> Option<String> {
    None
}

/// Refuse to continue while a blocked process is running.
pub fn ensure_no_blocked_process() -> Result<(), Am72Error> {
    match blocked_process_running() {
        Some(name) => {
            let detail = format!("blocked process is running: {name}");
            Err(Am72Error::error(Code::TokenPlays).with_detail(&detail))
        }
        None => Ok(()),
    }
}

#[cfg(windows)]
fn exe_name(entry: &windows_sys::Win32::System::Diagnostics::ToolHelp::PROCESSENTRY32W) -> String {
    let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
    String::from_utf16_lossy(&entry.szExeFile[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clean_machine_reports_no_blocked_process() -> Result<(), Box<dyn std::error::Error>> {
        // The CI machine runs no recorder or debugger, so the guard passes.
        ensure_no_blocked_process()?;
        Ok(())
    }

    #[test]
    fn the_capture_shield_is_reported_honestly() {
        // No window handle here: the call must report failure rather than claim
        // the shield was applied.
        assert!(!exclude_from_capture(0));
    }
}
