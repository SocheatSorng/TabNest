//! Reads the real Windows version.

use tabnest_core::support::WindowsVersion;
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::SystemInformation::{OSVERSIONINFOEXW, OSVERSIONINFOW};

/// `VER_NT_WORKSTATION`: a desktop edition of Windows, not Server.
const WORKSTATION: u8 = 1;

/// The Windows version, or `None` if Windows won't say.
///
/// `RtlGetVersion` is used because `GetVersionEx` can report an older version for compatibility.
#[must_use]
pub fn current() -> Option<WindowsVersion> {
    let mut info = OSVERSIONINFOEXW {
        dwOSVersionInfoSize: u32::try_from(size_of::<OSVERSIONINFOEXW>()).ok()?,
        ..Default::default()
    };
    let pointer = (&raw mut info).cast::<OSVERSIONINFOW>();
    // SAFETY: `pointer` is to a live, writable OSVERSIONINFOEXW whose size field is set. That
    // struct starts with the same fields as OSVERSIONINFOW, and RtlGetVersion uses the size to
    // tell which one it was given.
    let status = unsafe { RtlGetVersion(pointer) };
    status.is_ok().then_some(WindowsVersion {
        build: info.dwBuildNumber,
        workstation: info.wProductType == WORKSTATION,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_real_build_number() {
        let version = current().unwrap();
        assert!(version.build > 10_000, "{version:?}");
    }
}
