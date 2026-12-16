//! Monitor geometry helpers.

use std::ffi::c_void;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};

/// Returns the top-left corner of a monitor on the virtual desktop, or `None` if Windows
/// cannot describe it.
///
/// `raw_monitor` is the monitor handle as a raw pointer (as returned by the capture crate).
/// The primary monitor is usually `(0, 0)`; a monitor to its left has a negative `x`.
pub fn monitor_origin(raw_monitor: *mut c_void) -> Option<(i32, i32)> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a valid, correctly sized MONITORINFO that lives for the whole call,
    // and `cbSize` is set as the API requires. A bad handle only makes the call return false.
    let ok = unsafe { GetMonitorInfoW(HMONITOR(raw_monitor), &mut info) };
    ok.as_bool()
        .then_some((info.rcMonitor.left, info.rcMonitor.top))
}
