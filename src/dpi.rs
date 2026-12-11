//! Moving the window to a screen with other scaling (Windows).
//!
//! Windows tells a window its screen's scaling changed while it is still being
//! dragged. The window library then resizes it and pushes it back onto that
//! screen mid-drag, which fights the mouse: the window gets stuck halfway
//! between both screens. PortHub holds that message back until the window is
//! let go, and then hands over the scaling of the screen it landed on, once.

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, SendMessageW, WM_DPICHANGED, WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE};

    static DRAGGING: AtomicBool = AtomicBool::new(false);
    static PENDING: AtomicBool = AtomicBool::new(false);
    /// The scaling the window library was last told about.
    static APPLIED: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
        match msg {
            WM_ENTERSIZEMOVE => DRAGGING.store(true, Ordering::Relaxed),
            WM_DPICHANGED if DRAGGING.load(Ordering::Relaxed) => {
                PENDING.store(true, Ordering::Relaxed);
                return LRESULT(0);
            }
            WM_DPICHANGED => APPLIED.store((wparam.0 & 0xffff) as u32, Ordering::Relaxed),
            WM_EXITSIZEMOVE => {
                DRAGGING.store(false, Ordering::Relaxed);
                let r = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
                if PENDING.swap(false, Ordering::Relaxed) {
                    let (mut x, mut y) = (0u32, 0u32);
                    let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
                    let dpi = if unsafe { GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.is_ok() && x > 0 { x } else { unsafe { GetDpiForWindow(hwnd) } };
                    if dpi > 0 && dpi != APPLIED.load(Ordering::Relaxed) {
                        // Where it was let go: the new size grows from its top-left corner.
                        let mut rect = RECT::default();
                        if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
                            let w = WPARAM((dpi as usize) | ((dpi as usize) << 16));
                            unsafe { SendMessageW(hwnd, WM_DPICHANGED, Some(w), Some(LPARAM(&rect as *const RECT as isize))) };
                        }
                    }
                }
                return r;
            }
            _ => {}
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    pub fn install(hwnd: isize) {
        let hwnd = HWND(hwnd as *mut _);
        APPLIED.store(unsafe { GetDpiForWindow(hwnd) }, Ordering::Relaxed);
        let _ = unsafe { SetWindowSubclass(hwnd, Some(proc), 0x5048_4442, 0) };
    }
}

/// Watches the main window's moves between screens (Windows only).
pub fn install(cc: &eframe::CreationContext<'_>) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = cc.window_handle()
            && let RawWindowHandle::Win32(w) = h.as_raw()
        {
            imp::install(w.hwnd.get());
        }
    }
    #[cfg(not(windows))]
    let _ = cc;
}
