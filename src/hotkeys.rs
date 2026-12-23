//! Opt-in per-pad Windows global shortcuts. No low-level keyboard hook.
use crate::model::Shortcut;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    },
    WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY},
};
pub struct Hotkeys {
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
    pub status: mpsc::Receiver<String>,
}
impl Hotkeys {
    pub fn start(keys: Vec<Shortcut>, mut trigger: impl FnMut(usize) + Send + 'static) -> Self {
        let (st, status) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let thread = thread::spawn(move || unsafe {
            let hwnd = std::ptr::null_mut();
            let mut registered = Vec::new();
            let mut failures = Vec::new();
            // Force creation of the thread's message queue before registering.
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, hwnd, 0, 0, 0);
            for (i, k) in keys.into_iter().enumerate() {
                if !k.valid() {
                    failures.push(k.label());
                    continue;
                }
                let mods = MOD_NOREPEAT
                    | (if k.ctrl { MOD_CONTROL } else { 0 })
                    | (if k.alt { MOD_ALT } else { 0 })
                    | (if k.shift { MOD_SHIFT } else { 0 })
                    | (if k.win { MOD_WIN } else { 0 });
                let id = i as i32 + 1;
                if id >= 0xBFFF {
                    failures.push(k.label());
                    continue;
                }
                if RegisterHotKey(hwnd, id, mods, k.vk) != 0 {
                    registered.push(id);
                } else {
                    failures.push(k.label());
                }
            }
            let _ = st.send(if failures.is_empty() {
                format!("{} global shortcuts registered", registered.len())
            } else {
                format!(
                    "{} shortcuts registered; unavailable: {}",
                    registered.len(),
                    failures.join(", ")
                )
            });
            while !done.load(Ordering::Relaxed) {
                while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_HOTKEY && msg.wParam > 0 {
                        trigger(msg.wParam - 1);
                    }
                }
                thread::sleep(Duration::from_millis(20));
            }
            for id in registered {
                UnregisterHotKey(hwnd, id);
            }
        });
        Self {
            stop,
            thread: Some(thread),
            status,
        }
    }
}
impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
