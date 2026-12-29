//! Every Windows API call `TabNest` makes. All unsafe code in the project lives here.
#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]

pub mod com;
pub mod cover;
pub mod emoji_box;
pub mod events;
pub mod explorer;
pub mod ghost;
pub mod launch;
pub mod look;
mod menu;
mod shortcuts;
pub mod startup;
pub mod strip;
pub mod tabs;
pub mod taskbar;
#[cfg(feature = "test-hooks")]
pub mod test_hooks;
pub mod theme;
pub mod titlebar;
pub mod tray;
pub mod version;

/// True only in the desktop tests' build.
#[must_use]
pub fn has_test_hooks() -> bool {
    cfg!(feature = "test-hooks")
}
