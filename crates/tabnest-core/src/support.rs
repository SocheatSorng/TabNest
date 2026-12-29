//! Which Windows versions `TabNest` runs on.

/// Windows 10 22H2, the only version `TabNest` supports.
pub const SUPPORTED_BUILD: u32 = 19045;

/// The Windows version a program is running on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowsVersion {
    pub build: u32,
    /// False on Windows Server.
    pub workstation: bool,
}

impl WindowsVersion {
    /// Explorer's windows differ between versions, so anything untested is refused.
    #[must_use]
    pub fn is_supported(self) -> bool {
        self.workstation && self.build == SUPPORTED_BUILD
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desktop(build: u32) -> WindowsVersion {
        WindowsVersion {
            build,
            workstation: true,
        }
    }

    #[test]
    fn windows_10_22h2_is_supported() {
        assert!(desktop(19045).is_supported());
    }

    #[test]
    fn older_windows_10_and_windows_11_are_refused() {
        for build in [0, 17763, 19044, 19046, 22000, 26100] {
            assert!(!desktop(build).is_supported(), "build {build}");
        }
    }

    #[test]
    fn windows_server_is_refused() {
        let server = WindowsVersion {
            build: SUPPORTED_BUILD,
            workstation: false,
        };
        assert!(!server.is_supported());
    }
}
