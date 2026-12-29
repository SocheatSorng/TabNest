//! COM, which Windows needs set up on a thread before that thread can talk to Explorer.

use std::marker::PhantomData;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::core::Result;

/// Keeps COM ready on this thread. Can't be sent to another thread.
pub struct Com(PhantomData<*const ()>);

impl Com {
    /// # Errors
    /// If this thread already uses COM in another mode.
    pub fn start() -> Result<Self> {
        // SAFETY: no pointers are passed, and `Drop` balances this call on the same thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
        Ok(Self(PhantomData))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: balances the successful CoInitializeEx in `start`, on the same thread.
        unsafe { CoUninitialize() };
    }
}
