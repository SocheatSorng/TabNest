//! Starts `TabNest` when the user signs in: one value in the user's own part of the registry. This is
//! the only place where `TabNest` writes to the registry.

use std::ffi::c_void;
use std::io;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::core::{Error, HSTRING, PCWSTR, Result, w};

/// The one value.
const NAME: PCWSTR = w!("TabNest");
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager notes which programs it has switched off. Only read, never changed.
const SWITCHES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    On,
    Off,
    /// The value is there, but Task Manager doesn't let it start.
    SwitchedOff,
}

pub struct Startup {
    run: HSTRING,
    switches: HSTRING,
    command: HSTRING,
}

impl Startup {
    /// The user's real startup list, for this program.
    ///
    /// # Errors
    /// If Windows can't say where this program is.
    pub fn for_this_program() -> io::Result<Self> {
        Ok(Self::at(RUN, SWITCHES, &std::env::current_exe()?))
    }

    /// Other keys, so that tests never touch the real ones.
    #[must_use]
    pub fn at(run: &str, switches: &str, program: &Path) -> Self {
        let mut command = std::ffi::OsString::from("\"");
        command.push(program);
        command.push("\"");
        Self {
            run: run.into(),
            switches: switches.into(),
            command: command.into(),
        }
    }

    /// Asks the registry each time, because Task Manager and others can change it too. Off if it would
    /// start another copy.
    #[must_use]
    pub fn status(&self) -> Status {
        let mut text = [0u16; 1024];
        let read = read(&self.run, RRF_RT_REG_SZ, &mut text);
        // The size counts the zero at the end.
        let found = read.and_then(|bytes| text.get(..(bytes / 2).saturating_sub(1)));
        if found != Some(&*self.command) {
            return Status::Off;
        }
        let mut switch = [0u8; 12];
        let known = read_switch(&self.switches, &mut switch);
        // Task Manager writes an odd first byte when it switches a program off.
        if known && switch.first().is_some_and(|first| first % 2 == 1) {
            Status::SwitchedOff
        } else {
            Status::On
        }
    }

    /// Adds the value, or removes it.
    ///
    /// # Errors
    /// If Windows refuses.
    pub fn set(&self, on: bool) -> Result<()> {
        if !on {
            // SAFETY: fixed text and text that outlives the call.
            let removed = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &self.run, NAME) };
            return match removed {
                ERROR_FILE_NOT_FOUND => Ok(()),
                other => done(other),
            };
        }
        let size = (self.command.len() + 1) * size_of::<u16>();
        // SAFETY: `command` ends with a zero, which `size` counts, and outlives the call.
        done(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &self.run,
                NAME,
                REG_SZ.0,
                Some(self.command.as_ptr().cast::<c_void>()),
                u32::try_from(size).unwrap_or(0),
            )
        })
    }
}

fn done(result: WIN32_ERROR) -> Result<()> {
    if result.is_ok() {
        Ok(())
    } else {
        Err(Error::from_hresult(result.to_hresult()))
    }
}

fn read_switch(key: &HSTRING, into: &mut [u8]) -> bool {
    read(key, RRF_RT_REG_BINARY, into).is_some()
}

/// Reads our value from a key. Returns its size in bytes, or `None` if there is none that fits.
fn read<T>(
    key: &HSTRING,
    kind: windows::Win32::System::Registry::REG_ROUTINE_FLAGS,
    into: &mut [T],
) -> Option<usize> {
    let mut size = u32::try_from(size_of_val(into)).ok()?;
    // SAFETY: `into` is live and writable, and `size` is its size in bytes. Only plain numbers are
    // ever read into it.
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            NAME,
            kind,
            None,
            Some(into.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    found.is_ok().then_some(size as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{REG_BINARY, RegDeleteTreeW};

    /// A key of the test's own, removed at the end.
    struct Own(String);

    impl Drop for Own {
        fn drop(&mut self) {
            assert!(self.0.starts_with(r"Software\TabNest-test-"));
            // SAFETY: text that outlives the call. The key is this test's own.
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&*self.0)) };
        }
    }

    fn write_switch(key: &str, first: u8) {
        let mut bytes = [0u8; 12];
        bytes[0] = first;
        // SAFETY: the bytes are live, and the size is theirs.
        let written = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key),
                NAME,
                REG_BINARY.0,
                Some(bytes.as_ptr().cast()),
                12,
            )
        };
        assert!(written.is_ok());
    }

    #[test]
    fn the_tick_adds_and_removes_one_value_and_tells_the_truth() {
        let own = Own(format!(r"Software\TabNest-test-{}", std::process::id()));
        let (run, switches) = (format!(r"{}\Run", own.0), format!(r"{}\Switches", own.0));
        let startup = Startup::at(&run, &switches, Path::new(r"C:\Some where\tabnest.exe"));
        let other = Startup::at(&run, &switches, Path::new(r"C:\Else\tabnest.exe"));

        assert_eq!(startup.status(), Status::Off);
        startup.set(false).unwrap();
        startup.set(true).unwrap();
        assert_eq!(startup.status(), Status::On);
        assert_eq!(other.status(), Status::Off, "that is another copy");

        write_switch(&switches, 3);
        assert_eq!(startup.status(), Status::SwitchedOff);
        write_switch(&switches, 2);
        assert_eq!(startup.status(), Status::On);

        startup.set(false).unwrap();
        assert_eq!(startup.status(), Status::Off);
        startup.set(false).unwrap();

        // Task Manager's note can outlive the value.
        write_switch(&switches, 3);
        assert_eq!(startup.status(), Status::Off);
        startup.set(true).unwrap();
        assert_eq!(startup.status(), Status::SwitchedOff);
    }
}
