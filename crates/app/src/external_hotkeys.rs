//! Registered desktop shortcuts, active only while the external painting controls are enabled.
#![allow(unsafe_code)]

use std::{
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread::{self, JoinHandle},
};

use eframe::egui;
use windows_sys::Win32::{
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{
            MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey, VK_F8, VK_F9,
            VK_F10,
        },
        WindowsAndMessaging::{
            GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
        },
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Capture,
    StartResume,
}

const SHORTCUTS: [(i32, u16, &str); 3] = [
    (1, VK_F8, "Ctrl+Shift+F8"),
    (2, VK_F9, "Ctrl+Shift+F9"),
    (3, VK_F10, "Ctrl+Shift+F10"),
];

pub(crate) struct Hotkeys {
    thread_id: u32,
    events: Receiver<Key>,
    thread: Option<JoinHandle<()>>,
}

impl Hotkeys {
    pub(crate) fn register(ctx: &egui::Context, stop: Arc<AtomicBool>) -> Result<Self, String> {
        let ctx = ctx.clone();
        let (ready, opened) = mpsc::sync_channel(0);
        let (sender, events) = mpsc::sync_channel(8);
        let thread = thread::Builder::new()
            .name("external-paint-hotkeys".into())
            .spawn(move || {
                let mut msg = MSG::default();
                // SAFETY: this dedicated thread owns its message queue and every registration made on it.
                unsafe {
                    PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                }
                for (index, (id, vk, label)) in SHORTCUTS.into_iter().enumerate() {
                    // SAFETY: a null HWND registers for this thread only. No hook or input synthesis is installed.
                    if unsafe {
                        RegisterHotKey(
                            null_mut(),
                            id,
                            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
                            u32::from(vk),
                        )
                    } == 0
                    {
                        unregister(index);
                        let _ = ready.send(Err(format!(
                            "Cannot register {label}. Release its existing assignment and retry."
                        )));
                        return;
                    }
                }
                // SAFETY: this call reads the current thread identity and does not dereference pointers.
                if ready.send(Ok(unsafe { GetCurrentThreadId() })).is_ok() {
                    // SAFETY: GetMessageW writes a stack MSG in this thread. No filter references another window.
                    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
                        if msg.message != WM_HOTKEY {
                            continue;
                        }
                        match msg.wParam {
                            1 => {
                                let _ = sender.try_send(Key::Capture);
                            }
                            2 => {
                                let _ = sender.try_send(Key::StartResume);
                            }
                            3 => stop.store(true, Ordering::Release),
                            _ => continue,
                        }
                        ctx.request_repaint();
                    }
                }
                unregister(SHORTCUTS.len());
            })
            .map_err(|error| format!("Cannot start external painting shortcuts: {error}"))?;
        let thread_id = opened
            .recv()
            .map_err(|_| "Desktop shortcut setup was interrupted.")??;
        Ok(Self {
            thread_id,
            events,
            thread: Some(thread),
        })
    }

    pub(crate) fn events(&self) -> impl Iterator<Item = Key> + '_ {
        self.events.try_iter()
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        // SAFETY: this is the exact thread that sent readiness and has initialized its queue.
        unsafe {
            PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn unregister(count: usize) {
    for (id, _, _) in SHORTCUTS.into_iter().take(count) {
        // SAFETY: each ID was registered by the calling thread, with a null HWND.
        unsafe {
            UnregisterHotKey(null_mut(), id);
        }
    }
}
