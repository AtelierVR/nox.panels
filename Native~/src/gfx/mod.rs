//! Graphics backend dispatch (D3D11 / Vulkan) and global renderer state.

#[cfg(windows)]
pub mod d3d11;
pub mod vulkan;

use std::sync::atomic::{AtomicI32, Ordering};

use crate::event::log;
use crate::unity::{IUnityInterfaces, K_UNITY_GFX_RENDERER_VULKAN};
use crate::window::Window;

pub const BACKEND_NONE: i32 = 0;
#[cfg(windows)]
pub const BACKEND_D3D11: i32 = 1;
pub const BACKEND_VULKAN: i32 = 2;

static BACKEND: AtomicI32 = AtomicI32::new(BACKEND_NONE);

pub fn backend() -> i32 {
    BACKEND.load(Ordering::SeqCst)
}

/// Vulkan initialization hooks: must run before `kUnityGfxDeviceEventInitialize`.
pub fn plugin_load(ifaces: *mut IUnityInterfaces) {
    vulkan::plugin_load(ifaces);
}

pub fn device_init(ifaces: *mut IUnityInterfaces, renderer: i32) {
    match renderer {
        #[cfg(windows)]
        crate::unity::K_UNITY_GFX_RENDERER_D3D11 => {
            d3d11::init(ifaces);
            BACKEND.store(BACKEND_D3D11, Ordering::SeqCst);
        }
        K_UNITY_GFX_RENDERER_VULKAN => {
            let ok = vulkan::init(ifaces);
            BACKEND.store(
                if ok { BACKEND_VULKAN } else { BACKEND_NONE },
                Ordering::SeqCst,
            );
        }
        other => {
            BACKEND.store(BACKEND_NONE, Ordering::SeqCst);
            log(format!(
                "uwin: graphics API {other} is not supported (D3D11 and Vulkan only); windows open but nothing is presented"
            ));
        }
    }
}

pub fn device_shutdown() {
    match BACKEND.load(Ordering::SeqCst) {
        #[cfg(windows)]
        BACKEND_D3D11 => d3d11::shutdown(),
        BACKEND_VULKAN => vulkan::shutdown(),
        _ => {}
    }
    BACKEND.store(BACKEND_NONE, Ordering::SeqCst);
}

pub fn present(w: &Window) {
    match BACKEND.load(Ordering::SeqCst) {
        #[cfg(windows)]
        BACKEND_D3D11 => d3d11::present(w),
        BACKEND_VULKAN => vulkan::present(w),
        _ => {}
    }
}

pub fn destroy(w: &Window) {
    match BACKEND.load(Ordering::SeqCst) {
        #[cfg(windows)]
        BACKEND_D3D11 => d3d11::destroy(w),
        BACKEND_VULKAN => vulkan::destroy(w),
        _ => crate::window::finalize_destroy(w.id()),
    }
}
