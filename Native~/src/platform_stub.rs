//! Fallback platform for unsupported operating systems (macOS...). No window is created.

use std::ffi::c_void;
use std::ptr;

use crate::event::log;
use crate::window::{NativeHandle, Window};

pub fn platform_init() {}

pub fn platform_create(
    _w: &Window,
    _title: &str,
    _x: i32,
    _y: i32,
    _cw: i32,
    _ch: i32,
    _flags: u32,
) -> bool {
    log("uwin: this platform is not supported (Windows and Linux only)");
    false
}

pub fn platform_destroy(_w: &Window) {}
pub fn platform_set_title(_w: &Window, _title: &str) {}
pub fn platform_set_size(_w: &Window, _cw: i32, _ch: i32) {}
pub fn platform_set_position(_w: &Window, _x: i32, _y: i32) {}
pub fn platform_set_visible(_w: &Window, _visible: bool) {}

pub fn platform_set_state(_w: &Window, _state: i32) {}
pub fn platform_set_cursor(_w: &Window, _cursor: i32) {}

pub fn platform_get_native_handle(_w: &Window) -> NativeHandle {
    NativeHandle {
        hwnd: ptr::null_mut::<c_void>(),
        display: ptr::null_mut::<c_void>(),
        xwindow: 0,
    }
}
