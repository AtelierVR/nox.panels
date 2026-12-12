//! Event queue (windows + input) and log queue, pumped by Unity through `UW_PollEvents` /
//! `UW_PollLog`. Replaces the C++ core `std::deque<UWEvent>` / `std::deque<std::string>`.

use std::collections::VecDeque;
use std::sync::Mutex;

use once_cell::sync::Lazy;

/// Blittable mirror of `UWEvent` (nox_panel.h): field order and types must stay identical.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct UWEvent {
    pub r#type: i32,
    pub window: i32,
    pub x: i32,
    pub y: i32,
    pub fx: f32,
    pub fy: f32,
    pub key: i32,
    pub button: i32,
    pub mods: u32,
    pub character: u32,
}

#[allow(dead_code)]
pub const EVENT_NONE: i32 = 0;
pub const EVENT_CLOSE: i32 = 1;
pub const EVENT_RESIZE: i32 = 2;
pub const EVENT_MOVE: i32 = 3;
pub const EVENT_FOCUS: i32 = 4;
pub const EVENT_MOUSE_MOVE: i32 = 5;
pub const EVENT_MOUSE_DOWN: i32 = 6;
pub const EVENT_MOUSE_UP: i32 = 7;
pub const EVENT_MOUSE_WHEEL: i32 = 8;
pub const EVENT_KEY_DOWN: i32 = 9;
pub const EVENT_KEY_UP: i32 = 10;
pub const EVENT_CHAR: i32 = 11;
pub const EVENT_MOUSE_ENTER: i32 = 12;
pub const EVENT_MOUSE_LEAVE: i32 = 13;
pub const EVENT_STATE: i32 = 14;

pub const MOD_SHIFT: u32 = 1;
pub const MOD_CTRL: u32 = 2;
pub const MOD_ALT: u32 = 4;
pub const MOD_META: u32 = 8;

const MAX_EVENTS: usize = 16384;
const MAX_LOG: usize = 512;

static EVENTS: Lazy<Mutex<VecDeque<UWEvent>>> = Lazy::new(|| Mutex::new(VecDeque::new()));
static LOG: Lazy<Mutex<VecDeque<String>>> = Lazy::new(|| Mutex::new(VecDeque::new()));

pub fn push_event(e: UWEvent) {
    let mut q = EVENTS.lock().unwrap();
    if q.len() < MAX_EVENTS {
        q.push_back(e);
    }
}

pub fn log(msg: impl Into<String>) {
    let mut q = LOG.lock().unwrap();
    if q.len() < MAX_LOG {
        q.push_back(msg.into());
    }
}

/// Rewrites the events still tagged `window == 0` (emitted by the window thread before the id
/// was assigned) with the final id.
pub fn patch_window_id(id: i32) {
    let mut q = EVENTS.lock().unwrap();
    for e in q.iter_mut() {
        if e.window == 0 {
            e.window = id;
        }
    }
}

/// Copies up to `cap` events into `out`; returns the number written.
pub fn poll_events(out: *mut UWEvent, cap: i32) -> i32 {
    if out.is_null() || cap <= 0 {
        return 0;
    }
    let mut q = EVENTS.lock().unwrap();
    let mut n = 0;
    while n < cap as usize && !q.is_empty() {
        unsafe { *out.add(n) = q.pop_front().unwrap() };
        n += 1;
    }
    n as i32
}

/// Copies at most one log line (UTF-8, no NUL) into `out`; returns the number of bytes written.
pub fn poll_log(out: *mut u8, cap: i32) -> i32 {
    if out.is_null() || cap < 2 {
        return 0;
    }
    let mut q = LOG.lock().unwrap();
    let Some(s) = q.pop_front() else {
        return 0;
    };
    let bytes = s.as_bytes();
    let n = bytes.len().min(cap as usize - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, n);
        *out.add(n) = 0;
    }
    n as i32
}
