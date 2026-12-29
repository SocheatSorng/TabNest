//! Reads the real Windows version, and whether this program has administrator rights.

use tabnest_core::support::WindowsVersion;
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION_TYPE, TokenElevationType, TokenElevationTypeFull,
};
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

/// Whether the user chose **Run as administrator**. False if Windows gives every program these rights,
/// because then there is no other way to start one.
#[must_use]
pub fn runs_as_administrator() -> bool {
    elevation() == Some(TokenElevationTypeFull)
}

fn elevation() -> Option<TOKEN_ELEVATION_TYPE> {
    // -4, what Windows calls GetCurrentProcessToken: a fixed value that needs no closing.
    let token = HANDLE(std::ptr::without_provenance_mut(usize::MAX - 3));
    let mut kind = TOKEN_ELEVATION_TYPE::default();
    let mut written = 0;
    // SAFETY: `kind` and `written` are live and writable, and 4 is the size of `kind`.
    let known = unsafe {
        GetTokenInformation(
            token,
            TokenElevationType,
            Some((&raw mut kind).cast()),
            4,
            &raw mut written,
        )
    };
    known.is_ok().then_some(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_real_build_number() {
        let version = current().unwrap();
        assert!(version.build > 10_000, "{version:?}");
    }

    #[test]
    fn windows_says_which_rights_this_program_has() {
        let kind = elevation().unwrap();
        assert!((1..=3).contains(&kind.0), "{kind:?}");
    }
}
