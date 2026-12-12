//! Window registry and shared state. Replaces the C++ core `g_windows` / `Window`.
//! `platform` and `gfx` are raw pointers owned by the matching layer
//! (the window thread and the Unity render thread respectively).

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicI32, AtomicPtr, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use once_cell::sync::Lazy;

#[allow(dead_code)]
pub struct NativeHandle {
    pub hwnd: *mut c_void,
    pub display: *mut c_void,
    pub xwindow: u64,
}

pub struct Window {
    pub id: AtomicI32,
    #[allow(dead_code)]
    pub flags: AtomicU32,
    pub width: AtomicI32,
    pub height: AtomicI32,
    pub texture: AtomicPtr<c_void>,
    pub cursor: AtomicI32,
    pub platform: AtomicPtr<c_void>,
    pub gfx: AtomicPtr<c_void>,
}

// Non-atomic fields are reached through raw pointers on dedicated threads;
// synchronization is handled by the layer (Win32 messages / Unity render events).
unsafe impl Send for Window {}
unsafe impl Sync for Window {}

impl Window {
    pub fn new(flags: u32, width: i32, height: i32) -> Self {
        Window {
            id: AtomicI32::new(0),
            flags: AtomicU32::new(flags),
            width: AtomicI32::new(width),
            height: AtomicI32::new(height),
            texture: AtomicPtr::new(std::ptr::null_mut()),
            cursor: AtomicI32::new(0),
            platform: AtomicPtr::new(std::ptr::null_mut()),
            gfx: AtomicPtr::new(std::ptr::null_mut()),
        }
    }

    pub fn id(&self) -> i32 {
        self.id.load(Ordering::SeqCst)
    }
}

static WINDOWS: Lazy<Mutex<HashMap<i32, Arc<Window>>>> = Lazy::new(|| Mutex::new(HashMap::new()));
static NEXT_ID: AtomicI32 = AtomicI32::new(1);

pub fn next_id() -> i32 {
    NEXT_ID.fetch_add(1, Ordering::SeqCst)
}

pub fn register(w: Arc<Window>) {
    let id = w.id();
    WINDOWS.lock().unwrap().insert(id, w);
}

#[allow(dead_code)]
pub fn unregister(id: i32) {
    WINDOWS.lock().unwrap().remove(&id);
}
pub fn get(id: i32) -> Option<Arc<Window>> {
    WINDOWS.lock().unwrap().get(&id).cloned()
}

pub fn snapshot() -> Vec<Arc<Window>> {
    WINDOWS.lock().unwrap().values().cloned().collect()
}

#[allow(dead_code)]
pub fn count() -> usize {
    WINDOWS.lock().unwrap().len()
}
/// Removes the window from the registry, then destroys the OS window.
pub fn finalize_destroy(id: i32) {
    let w = WINDOWS.lock().unwrap().remove(&id);
    if let Some(w) = w {
        crate::platform::platform_destroy(&w);
    }
}
