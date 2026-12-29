//! Takes a window's button off the taskbar, and puts it back. The window itself is not changed.

use crate::com::Com;
use crate::explorer::handle;
use tabnest_core::explorer::WindowId;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};
use windows::core::Result;

pub struct Taskbar {
    // Dropped before `_com`, which it needs.
    list: ITaskbarList,
    _com: Com,
}

impl Taskbar {
    /// # Errors
    /// If there is no taskbar, for example while Explorer restarts.
    pub fn connect() -> Result<Self> {
        let com = Com::start()?;
        // SAFETY: COM is ready on this thread, and the interface releases itself.
        let list: ITaskbarList = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_ALL) }?;
        // SAFETY: a live interface on the thread that made it.
        unsafe { list.HrInit() }?;
        Ok(Self { list, _com: com })
    }

    /// Does nothing if the window already has a button.
    ///
    /// # Errors
    /// If the taskbar can't be reached.
    pub fn add(&self, window: WindowId) -> Result<()> {
        // SAFETY: a live interface on its own thread, and a plain window number.
        unsafe { self.list.AddTab(handle(window)) }
    }

    /// # Errors
    /// If the taskbar can't be reached.
    pub fn remove(&self, window: WindowId) -> Result<()> {
        // SAFETY: a live interface on its own thread, and a plain window number.
        unsafe { self.list.DeleteTab(handle(window)) }
    }
}
