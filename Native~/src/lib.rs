//! Nox Panels: cross-platform native windows Unity renders into (D3D11 / Vulkan),
//! exposed through a C ABI for P/Invoke. Rust port of the original C++ plugin.

mod event;
mod gfx;
mod unity;
mod window;

#[cfg(windows)]
#[path = "platform_win32.rs"]
mod platform;
#[cfg(all(unix, not(target_os = "macos")))]
#[path = "platform_x11.rs"]
mod platform;
#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
#[path = "platform_stub.rs"]
mod platform;

use std::ffi::{c_char, c_void, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Arc;

use event::*;
use unity::*;
use window::*;

static IFACES: AtomicPtr<IUnityInterfaces> = AtomicPtr::new(std::ptr::null_mut());
static UNITY_GFX: AtomicPtr<IUnityGraphics> = AtomicPtr::new(std::ptr::null_mut());

fn guard<T>(default: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(default)
}

unsafe fn title_arg(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    CStr::from_ptr(ptr).to_string_lossy().into_owned()
}

// ---------------------------------------------------------------- windows

#[no_mangle]
pub extern "C" fn UW_CreateWindow(
    title: *const c_char,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    flags: u32,
) -> i32 {
    guard(0, || {
        let title = unsafe { title_arg(title) };
        let width = width.max(1);
        let height = height.max(1);
        platform::platform_init();
        let w = Arc::new(Window::new(flags, width, height));
        if !platform::platform_create(&w, &title, x, y, width, height, flags) {
            return 0;
        }
        let id = next_id();
        w.id.store(id, Ordering::SeqCst);
        patch_window_id(id);
        register(w);
        id
    })
}

#[no_mangle]
pub extern "C" fn UW_Destroy(window: i32) {
    guard((), || finalize_destroy(window))
}

#[no_mangle]
pub extern "C" fn UW_SetTitle(window: i32, title: *const c_char) {
    guard((), || {
        let title = unsafe { title_arg(title) };
        if let Some(w) = get(window) {
            platform::platform_set_title(&w, &title);
        }
    })
}

#[no_mangle]
pub extern "C" fn UW_SetSize(window: i32, w: i32, h: i32) {
    guard((), || {
        if let Some(win) = get(window) {
            platform::platform_set_size(&win, w.max(1), h.max(1));
        }
    })
}

#[no_mangle]
pub extern "C" fn UW_SetPosition(window: i32, x: i32, y: i32) {
    guard((), || {
        if let Some(win) = get(window) {
            platform::platform_set_position(&win, x, y);
        }
    })
}

#[no_mangle]
pub extern "C" fn UW_SetVisible(window: i32, visible: i32) {
    guard((), || {
        if let Some(w) = get(window) {
            platform::platform_set_visible(&w, visible != 0);
        }
    })
}

#[no_mangle]
pub extern "C" fn UW_SetCursor(window: i32, cursor: i32) {
    guard((), || {
        if let Some(w) = get(window) {
            w.cursor.store(cursor, Ordering::SeqCst);
            platform::platform_set_cursor(&w, cursor);
        }
    })
}

#[no_mangle]
pub extern "C" fn UW_SetWindowState(window: i32, state: i32) {
    guard((), || {
        if let Some(w) = get(window) {
            platform::platform_set_state(&w, state);
        }
    })
}

#[no_mangle]
pub extern "C" fn UW_GetSize(window: i32, cw: *mut i32, ch: *mut i32) {
    guard((), || {
        let (mut w, mut h) = (0, 0);
        if let Some(win) = get(window) {
            w = win.width.load(Ordering::SeqCst);
            h = win.height.load(Ordering::SeqCst);
        }
        unsafe {
            if !cw.is_null() {
                *cw = w;
            }
            if !ch.is_null() {
                *ch = h;
            }
        }
    })
}

#[no_mangle]
pub extern "C" fn UW_SetPresentTexture(window: i32, native_texture: *mut c_void) {
    guard((), || {
        if let Some(w) = get(window) {
            w.texture.store(native_texture, Ordering::SeqCst);
        }
    })
}

#[no_mangle]
pub extern "C" fn UW_PollEvents(buffer: *mut UWEvent, capacity: i32) -> i32 {
    guard(0, || poll_events(buffer, capacity))
}

#[no_mangle]
pub extern "C" fn UW_PollLog(buffer: *mut u8, capacity: i32) -> i32 {
    guard(0, || poll_log(buffer, capacity))
}

#[no_mangle]
pub extern "C" fn UW_GetBackend() -> i32 {
    gfx::backend()
}

// ---------------------------------------------------------------- Unity plugin

unsafe extern "system" fn on_render_event(event_id: i32) {
    guard((), || {
        let id = event_id >> 1;
        let Some(w) = get(id) else {
            return;
        };
        if event_id & 1 != 0 {
            gfx::destroy(&w);
        } else {
            gfx::present(&w);
        }
    })
}

#[no_mangle]
pub extern "C" fn UW_GetRenderEventFunc() -> *mut c_void {
    on_render_event as *mut c_void
}

unsafe extern "system" fn on_gfx_event(ev: i32) {
    guard((), || match ev {
        K_UNITY_GFX_DEVICE_EVENT_INITIALIZE => {
            let ifaces = IFACES.load(Ordering::SeqCst);
            let renderer = {
                let g = UNITY_GFX.load(Ordering::SeqCst);
                if g.is_null() {
                    K_UNITY_GFX_RENDERER_NULL
                } else {
                    match (*g).get_renderer {
                        Some(f) => f(),
                        None => K_UNITY_GFX_RENDERER_NULL,
                    }
                }
            };
            gfx::device_init(ifaces, renderer);
        }
        K_UNITY_GFX_DEVICE_EVENT_SHUTDOWN => {
            gfx::device_shutdown();
            for w in snapshot() {
                finalize_destroy(w.id());
            }
        }
        _ => {}
    })
}

#[no_mangle]
pub extern "C" fn UnityPluginLoad(ifaces: *mut IUnityInterfaces) {
    guard((), || unsafe {
        IFACES.store(ifaces, Ordering::SeqCst);
        let gfx_iface = get_interface(ifaces, GUID_UNITY_GRAPHICS) as *mut IUnityGraphics;
        UNITY_GFX.store(gfx_iface, Ordering::SeqCst);
        gfx::plugin_load(ifaces);
        if !gfx_iface.is_null() {
            if let Some(register) = (*gfx_iface).register_device_event_callback {
                register(Some(on_gfx_event));
            }
        }
        on_gfx_event(K_UNITY_GFX_DEVICE_EVENT_INITIALIZE);
    })
}

#[no_mangle]
pub extern "C" fn UnityPluginUnload() {
    guard((), || unsafe {
        let g = UNITY_GFX.load(Ordering::SeqCst);
        if !g.is_null() {
            if let Some(unregister) = (*g).unregister_device_event_callback {
                unregister(Some(on_gfx_event));
            }
        }
    })
}
