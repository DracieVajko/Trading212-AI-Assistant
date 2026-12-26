//! Showing and hiding the main window directly through Windows.
//!
//! winit remembers whether *it* showed or hid the window and ignores a command
//! that would not change that. A second launch shows the window from another
//! process, so winit keeps thinking it is hidden and a later "hide" does
//! nothing: the X button looked dead. These calls always act on the real window.

#[cfg(target_os = "windows")]
pub use windows::{activate_existing, another_copy_runs, NativeWindow};

#[cfg(target_os = "windows")]
mod windows {
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> *mut c_void;
        fn IsIconic(hwnd: *mut c_void) -> i32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
        fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(attributes: *const c_void, owner: i32, name: *const u16) -> *mut c_void;
        fn GetLastError() -> u32;
    }
    const SW_HIDE: i32 = 0;
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;
    const ERROR_ALREADY_EXISTS: u32 = 183;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The app's own window. Used only on the thread that owns it.
    #[derive(Clone, Copy)]
    pub struct NativeWindow(*mut c_void);

    impl NativeWindow {
        pub fn of(frame: &eframe::Frame) -> Option<Self> {
            match frame.window_handle().ok()?.as_raw() {
                RawWindowHandle::Win32(handle) => Some(Self(handle.hwnd.get() as *mut c_void)),
                _ => None,
            }
        }

        pub fn is_visible(self) -> bool {
            // SAFETY: a stale handle only makes the call return 0.
            unsafe { IsWindowVisible(self.0) != 0 }
        }

        pub fn hide(self) {
            // SAFETY: a stale handle only makes the call fail.
            unsafe { ShowWindow(self.0, SW_HIDE) };
        }

        /// Show and focus the window. A maximized window stays maximized.
        pub fn show(self) {
            // SAFETY: a stale handle only makes the calls fail.
            unsafe {
                ShowWindow(self.0, SW_SHOW);
                if IsIconic(self.0) != 0 {
                    ShowWindow(self.0, SW_RESTORE);
                }
                SetForegroundWindow(self.0);
            }
        }
    }

    /// Bring the window of an already running copy to the front.
    pub fn activate_existing(title: &str) -> bool {
        // The class is matched too: an Explorer window showing a folder with
        // the same name must not be mistaken for the app.
        let (class, title) = (wide("Window Class"), wide(title));
        // SAFETY: both strings are NUL-terminated and outlive the call.
        let hwnd = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
        if hwnd.is_null() {
            return false;
        }
        NativeWindow(hwnd).show();
        true
    }

    /// Mark this process as the running copy. When another one already is, but
    /// has no window yet (two quick clicks), wait for its window and show it.
    pub fn another_copy_runs(title: &str, limit: Duration) -> bool {
        let name = wide("Local\\PortfolioConsoleDesktop");
        // SAFETY: the name is NUL-terminated. The handle stays open on purpose:
        // Windows releases it when this process ends.
        let taken = unsafe {
            let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            !handle.is_null() && GetLastError() == ERROR_ALREADY_EXISTS
        };
        if !taken {
            return false;
        }
        let deadline = Instant::now() + limit;
        while Instant::now() < deadline {
            if activate_existing(title) {
                // A copy starting next to the clock hides itself after its
                // first frame; the user asked to see it, so show it again.
                std::thread::sleep(Duration::from_millis(900));
                activate_existing(title);
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        // The other copy never showed a window: open normally.
        false
    }
}
