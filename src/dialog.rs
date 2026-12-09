use std::cell::Cell;
use std::num::NonZeroIsize;

/// Opaque, `Send`-safe handle to the terminal window used as the parent of
/// native file dialogs so they open centered on the same monitor.
#[derive(Clone, Copy, Debug)]
pub struct ParentWindow(Option<NonZeroIsize>);

impl ParentWindow {
    /// Capture the current terminal/foreground window handle on the calling thread.
    pub fn capture() -> Self {
        #[cfg(windows)]
        {
            Self(capture_windows_hwnd())
        }
        #[cfg(not(windows))]
        {
            Self(None)
        }
    }

    /// Create an `rfd::FileDialog` attached to this parent window when available.
    pub fn file_dialog(self) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new();
        #[cfg(windows)]
        if let Some(hwnd) = self.0 {
            let wrapper = Win32Parent(hwnd);
            return dialog.set_parent(&wrapper);
        }
        dialog
    }

    /// Run a file-dialog closure while ensuring the Windows `#32770` dialog is
    /// centered over the captured terminal window on its monitor.
    pub fn with_dialog<R>(self, f: impl FnOnce(rfd::FileDialog) -> R) -> R {
        let dialog = self.file_dialog();
        #[cfg(windows)]
        let _dpi_guard = DpiAwarenessGuard::enter_per_monitor_v2();
        #[cfg(windows)]
        let _hook_guard = self.0.and_then(install_center_hook);
        f(dialog)
    }
}

#[cfg(windows)]
fn capture_windows_hwnd() -> Option<NonZeroIsize> {
    unsafe extern "system" {
        fn GetForegroundWindow() -> isize;
        fn GetConsoleWindow() -> isize;
        fn IsWindowVisible(hwnd: isize) -> i32;
    }

    // Prefer the foreground window (covers Windows Terminal, VS Code, WezTerm,
    // ConHost, etc. when the user triggers a dialog from the TUI).
    let fg = unsafe { GetForegroundWindow() };
    if let Some(hwnd) = NonZeroIsize::new(fg) {
        if unsafe { IsWindowVisible(fg) } != 0 {
            return Some(hwnd);
        }
    }

    // Fallback to the console window if it is actually visible (classic ConHost).
    let console = unsafe { GetConsoleWindow() };
    if let Some(hwnd) = NonZeroIsize::new(console) {
        if unsafe { IsWindowVisible(console) } != 0 {
            return Some(hwnd);
        }
    }

    None
}

#[cfg(windows)]
struct DpiAwarenessGuard(isize);

#[cfg(windows)]
impl DpiAwarenessGuard {
    fn enter_per_monitor_v2() -> Self {
        // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 == (DPI_AWARENESS_CONTEXT)-4
        const PER_MONITOR_AWARE_V2: isize = -4;
        unsafe extern "system" {
            fn SetThreadDpiAwarenessContext(dpi_context: isize) -> isize;
        }
        let prev = unsafe { SetThreadDpiAwarenessContext(PER_MONITOR_AWARE_V2) };
        Self(prev)
    }
}

#[cfg(windows)]
impl Drop for DpiAwarenessGuard {
    fn drop(&mut self) {
        unsafe extern "system" {
            fn SetThreadDpiAwarenessContext(dpi_context: isize) -> isize;
        }
        if self.0 != 0 {
            unsafe {
                SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
}

#[cfg(windows)]
#[derive(Clone, Copy)]
#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[cfg(windows)]
#[repr(C)]
struct MonitorInfo {
    cb_size: u32,
    rc_monitor: Rect,
    rc_work: Rect,
    dw_flags: u32,
}

#[cfg(windows)]
#[repr(C)]
struct CwpRetStruct {
    l_result: isize,
    l_param: isize,
    w_param: usize,
    message: u32,
    hwnd: isize,
}

#[cfg(windows)]
#[derive(Clone, Copy)]
struct CenterTarget {
    owner: Rect,
    work: Rect,
}

#[cfg(windows)]
thread_local! {
    static CENTER_TARGET: Cell<Option<CenterTarget>> = const { Cell::new(None) };
    static WND_HOOK: Cell<isize> = const { Cell::new(0) };
}

#[cfg(windows)]
struct HookGuard(isize);

#[cfg(windows)]
impl Drop for HookGuard {
    fn drop(&mut self) {
        unsafe extern "system" {
            fn UnhookWindowsHookEx(hhk: isize) -> i32;
        }
        CENTER_TARGET.with(|c| c.set(None));
        WND_HOOK.with(|h| h.set(0));
        if self.0 != 0 {
            unsafe {
                UnhookWindowsHookEx(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn install_center_hook(owner_hwnd: NonZeroIsize) -> Option<HookGuard> {
    const WH_CALLWNDPROCRET: i32 = 12;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;

    unsafe extern "system" {
        fn GetWindowRect(hwnd: isize, lp_rect: *mut Rect) -> i32;
        fn MonitorFromWindow(hwnd: isize, dw_flags: u32) -> isize;
        fn GetMonitorInfoW(hmonitor: isize, lpmi: *mut MonitorInfo) -> i32;
        fn GetCurrentThreadId() -> u32;
        fn SetWindowsHookExW(
            id_hook: i32,
            lpfn: unsafe extern "system" fn(i32, usize, isize) -> isize,
            hmod: isize,
            dw_thread_id: u32,
        ) -> isize;
    }

    if WND_HOOK.with(|h| h.get()) != 0 {
        return None;
    }

    let mut owner_rect = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    if unsafe { GetWindowRect(owner_hwnd.get(), &mut owner_rect) } == 0 {
        return None;
    }

    let monitor = unsafe { MonitorFromWindow(owner_hwnd.get(), MONITOR_DEFAULTTONEAREST) };
    let mut work_rect = owner_rect;
    if monitor != 0 {
        let mut mi = MonitorInfo {
            cb_size: std::mem::size_of::<MonitorInfo>() as u32,
            rc_monitor: owner_rect,
            rc_work: owner_rect,
            dw_flags: 0,
        };
        if unsafe { GetMonitorInfoW(monitor, &mut mi) } != 0 {
            work_rect = mi.rc_work;
        }
    }

    CENTER_TARGET.with(|c| {
        c.set(Some(CenterTarget {
            owner: owner_rect,
            work: work_rect,
        }));
    });

    let hook = unsafe {
        SetWindowsHookExW(
            WH_CALLWNDPROCRET,
            callwndprocret_hook_proc,
            0,
            GetCurrentThreadId(),
        )
    };
    if hook == 0 {
        CENTER_TARGET.with(|c| c.set(None));
        return None;
    }
    WND_HOOK.with(|h| h.set(hook));
    Some(HookGuard(hook))
}

#[cfg(windows)]
unsafe extern "system" fn callwndprocret_hook_proc(
    code: i32,
    wparam: usize,
    lparam: isize,
) -> isize {
    const WM_SHOWWINDOW: u32 = 0x0018;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;

    unsafe extern "system" {
        fn CallNextHookEx(hhk: isize, n_code: i32, wparam: usize, lparam: isize) -> isize;
        fn GetClassNameW(hwnd: isize, lp_class_name: *mut u16, n_max_count: i32) -> i32;
        fn GetWindowRect(hwnd: isize, lp_rect: *mut Rect) -> i32;
        fn SetWindowPos(
            hwnd: isize,
            hwnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
    }

    let hook = WND_HOOK.with(|h| h.get());
    if code >= 0 && lparam != 0 {
        let msg = unsafe { &*(lparam as *const CwpRetStruct) };
        if msg.message == WM_SHOWWINDOW && msg.w_param != 0 {
            if let Some(target) = CENTER_TARGET.with(|c| c.get()) {
                let mut class_buf = [0u16; 32];
                let len = unsafe {
                    GetClassNameW(msg.hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32)
                };
                if len > 0
                    && String::from_utf16_lossy(&class_buf[..len as usize]) == "#32770"
                {
                    let mut dlg_rect = Rect {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    if unsafe { GetWindowRect(msg.hwnd, &mut dlg_rect) } != 0 {
                        let dlg_w = dlg_rect.right - dlg_rect.left;
                        let dlg_h = dlg_rect.bottom - dlg_rect.top;
                        if dlg_w > 0 && dlg_h > 0 {
                            let owner_w = target.owner.right - target.owner.left;
                            let owner_h = target.owner.bottom - target.owner.top;
                            let mut x = target.owner.left + (owner_w - dlg_w) / 2;
                            let mut y = target.owner.top + (owner_h - dlg_h) / 2;
                            let max_x = (target.work.right - dlg_w).max(target.work.left);
                            let max_y = (target.work.bottom - dlg_h).max(target.work.top);
                            x = x.clamp(target.work.left, max_x);
                            y = y.clamp(target.work.top, max_y);
                            unsafe {
                                SetWindowPos(
                                    msg.hwnd,
                                    0,
                                    x,
                                    y,
                                    0,
                                    0,
                                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                            }
                            CENTER_TARGET.with(|c| c.set(None));
                        }
                    }
                }
            }
        }
    }
    unsafe { CallNextHookEx(hook, code, wparam, lparam) }
}

#[cfg(windows)]
struct Win32Parent(NonZeroIsize);

#[cfg(windows)]
impl raw_window_handle::HasWindowHandle for Win32Parent {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        unsafe extern "system" {
            fn IsWindow(hwnd: isize) -> i32;
        }
        if unsafe { IsWindow(self.0.get()) } == 0 {
            return Err(raw_window_handle::HandleError::Unavailable);
        }
        let handle = raw_window_handle::Win32WindowHandle::new(self.0);
        // SAFETY: `self.0` was obtained from Win32 `GetForegroundWindow` /
        // `GetConsoleWindow`, checked to be non-zero, and verified live with `IsWindow`.
        Ok(unsafe {
            raw_window_handle::WindowHandle::borrow_raw(raw_window_handle::RawWindowHandle::Win32(
                handle,
            ))
        })
    }
}

#[cfg(windows)]
impl raw_window_handle::HasDisplayHandle for Win32Parent {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::windows())
    }
}

#[cfg(test)]
mod tests {
    use super::ParentWindow;

    #[test]
    fn test_parent_window_capture_and_dialog_creation() {
        let parent = ParentWindow::capture();
        let _dialog = parent.file_dialog();
    }
}
