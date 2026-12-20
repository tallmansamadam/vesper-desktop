//! Single-instance guard.
//!
//! Without this, launching the shortcut twice gives you two tray icons, two
//! audio engines and two apps issuing conflicting commands to the same bulbs.
//! A named mutex (Windows) or a local socket (Linux, macOS) detects the first
//! instance; the second brings that window
//! back to the front (it may be hidden in the tray, which is exactly when
//! someone would click the shortcut again) and exits.
//!
//! Only the GUI takes the lock - the headless modes must still run while the
//! app is open, since that is how scheduled tasks apply scenes.

pub use imp::{already_running, raise_on_relaunch};

#[cfg(windows)]
#[allow(non_snake_case)]
mod imp {
    type Handle = usize;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(attrs: usize, owner: i32, name: *const u16) -> Handle;
        fn GetLastError() -> u32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> Handle;
        fn ShowWindow(hwnd: Handle, cmd: i32) -> i32;
        fn SetForegroundWindow(hwnd: Handle) -> i32;
        fn IsIconic(hwnd: Handle) -> i32;
    }

    const ERROR_ALREADY_EXISTS: u32 = 183;
    const SW_SHOW: i32 = 5;
    const SW_RESTORE: i32 = 9;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Returns true if another instance already owns the app, after nudging its
    /// window to the front. The caller should exit immediately in that case.
    ///
    /// The mutex handle is deliberately leaked: it must live for the whole
    /// process, and Windows releases it on exit.
    pub fn already_running(window_title: &str) -> bool {
        let name = wide("Local\\VesperSingleInstance");
        let taken = unsafe {
            let h = CreateMutexW(0, 1, name.as_ptr());
            h == 0 || GetLastError() == ERROR_ALREADY_EXISTS
        };
        if !taken {
            return false;
        }
        // Bring the running instance forward instead of silently doing nothing.
        let title = wide(window_title);
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
            if hwnd != 0 {
                ShowWindow(hwnd, if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW });
                SetForegroundWindow(hwnd);
            }
        }
        true
    }

    /// The second launch raises the window itself, so there's nothing to do.
    pub fn raise_on_relaunch(_ctx: &egui::Context) {}
}

#[cfg(unix)]
mod imp {
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::sync::Mutex;

    /// The first instance's socket, held from startup until the window exists
    /// to be raised.
    static LISTENER: Mutex<Option<UnixListener>> = Mutex::new(None);

    fn socket_path() -> PathBuf {
        std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|d| d.is_dir())
            .unwrap_or_else(crate::config::dir)
            .join("vesper.sock")
    }

    /// Returns true if another instance is running, after asking it to come
    /// forward (connecting is the request). The caller should exit then.
    pub fn already_running(_window_title: &str) -> bool {
        let path = socket_path();
        if UnixStream::connect(&path).is_ok() {
            return true;
        }
        // Nobody answered, so any socket file is left over from a crash.
        let _ = std::fs::remove_file(&path);
        *LISTENER.lock().unwrap() = UnixListener::bind(&path).ok();
        false
    }

    /// Bring the window forward whenever another launch connects.
    pub fn raise_on_relaunch(ctx: &egui::Context) {
        let Some(listener) = LISTENER.lock().unwrap().take() else { return };
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for _ in listener.incoming().flatten() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
            }
        });
    }
}
