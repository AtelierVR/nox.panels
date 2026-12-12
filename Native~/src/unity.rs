//! FFI definitions of the Unity plugin interfaces (IUnityInterfaces, IUnityGraphics,
//! IUnityGraphicsD3D11, IUnityGraphicsVulkan): Rust equivalents of the headers from
//! `third_party/unity`. GUIDs come from `UNITY_REGISTER_INTERFACE_GUID`.
#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_void};

pub type UnityGfxDeviceEventCallback = unsafe extern "system" fn(i32);
#[allow(dead_code)]
pub type UnityRenderingEvent = unsafe extern "system" fn(i32);
pub type UnityRenderingEventAndData = unsafe extern "system" fn(i32, *mut c_void);

pub type PFN_vkVoidFunction = Option<unsafe extern "system" fn()>;
pub type PFN_vkGetInstanceProcAddr =
    Option<unsafe extern "system" fn(usize, *const c_char) -> *const c_void>;
pub type UnityVulkanInitCallback =
    unsafe extern "system" fn(PFN_vkGetInstanceProcAddr, *mut c_void) -> PFN_vkGetInstanceProcAddr;

#[cfg(windows)]
pub const K_UNITY_GFX_RENDERER_D3D11: i32 = 2;
pub const K_UNITY_GFX_RENDERER_NULL: i32 = 4;
pub const K_UNITY_GFX_RENDERER_VULKAN: i32 = 21;

pub const K_UNITY_GFX_DEVICE_EVENT_INITIALIZE: i32 = 0;
pub const K_UNITY_GFX_DEVICE_EVENT_SHUTDOWN: i32 = 1;

pub const GUID_UNITY_GRAPHICS: (u64, u64) = (0x7CBA_0A9C_A4DD_B544, 0x8C5A_D492_6EB1_7B11);
#[cfg(windows)]
pub const GUID_D3D11: (u64, u64) = (0xAAB3_7EF8_7A87_D748, 0xBF76_967F_07EF_B177);
pub const GUID_VULKAN: (u64, u64) = (0x9535_5348_d4ef_4e11, 0x9789_313d_fcff_cc87);

#[repr(C)]
pub struct IUnityInterfaces {
    pub get_interface: Option<unsafe extern "system" fn(u64, u64) -> *mut c_void>,
    pub register_interface: Option<unsafe extern "system" fn(u64, u64, *mut c_void)>,
    pub get_interface_split: Option<unsafe extern "system" fn(u64, u64) -> *mut c_void>,
    pub register_interface_split: Option<unsafe extern "system" fn(u64, u64, *mut c_void)>,
}

#[repr(C)]
pub struct IUnityGraphics {
    pub get_renderer: Option<unsafe extern "system" fn() -> i32>,
    pub register_device_event_callback:
        Option<unsafe extern "system" fn(Option<UnityGfxDeviceEventCallback>)>,
    pub unregister_device_event_callback:
        Option<unsafe extern "system" fn(Option<UnityGfxDeviceEventCallback>)>,
    pub reserve_event_id_range: Option<unsafe extern "system" fn(i32) -> i32>,
}

#[cfg(windows)]
#[repr(C)]
pub struct IUnityGraphicsD3D11 {
    pub get_device: Option<unsafe extern "system" fn() -> *mut c_void>,
    pub texture_from_render_buffer: Option<unsafe extern "system" fn(*mut c_void) -> *mut c_void>,
    pub texture_from_native_texture: Option<unsafe extern "system" fn(u64) -> *mut c_void>,
    pub rtv_from_render_buffer: Option<unsafe extern "system" fn(*mut c_void) -> *mut c_void>,
    pub srv_from_native_texture: Option<unsafe extern "system" fn(u64) -> *mut c_void>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct UnityVulkanMemory {
    pub memory: u64,
    pub offset: u64,
    pub size: u64,
    pub mapped: *mut c_void,
    pub flags: u32,
    pub memory_type_index: u32,
    pub reserved: [*mut c_void; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct UnityVulkanExtent3D {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct UnityVulkanImage {
    pub memory: UnityVulkanMemory,
    pub image: u64,
    pub layout: i32,
    pub aspect: u32,
    pub usage: u32,
    pub format: i32,
    pub extent: UnityVulkanExtent3D,
    pub tiling: i32,
    pub image_type: i32,
    pub samples: i32,
    pub layers: i32,
    pub mip_count: i32,
    pub reserved: [*mut c_void; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct UnityVulkanInstance {
    pub pipeline_cache: u64,
    pub instance: usize,
    pub physical_device: usize,
    pub device: usize,
    pub graphics_queue: usize,
    pub get_instance_proc_addr: PFN_vkGetInstanceProcAddr,
    pub queue_family_index: u32,
    pub reserved: [*mut c_void; 8],
}

#[repr(C)]
pub struct IUnityGraphicsVulkan {
    pub intercept_initialization:
        Option<unsafe extern "system" fn(UnityVulkanInitCallback, *mut c_void) -> bool>,
    pub intercept_vulkan_api:
        Option<unsafe extern "system" fn(*const c_char, PFN_vkVoidFunction) -> PFN_vkVoidFunction>,
    pub configure_event: Option<unsafe extern "system" fn(i32, *const c_void)>,
    pub instance: Option<unsafe extern "system" fn() -> UnityVulkanInstance>,
    pub command_recording_state: Option<unsafe extern "system" fn(*mut c_void, i32) -> bool>,
    pub access_texture: Option<
        unsafe extern "system" fn(
            *mut c_void,
            *const c_void,
            i32,
            u32,
            u32,
            i32,
            *mut UnityVulkanImage,
        ) -> bool,
    >,
    pub access_render_buffer_texture: Option<
        unsafe extern "system" fn(
            *mut c_void,
            *const c_void,
            i32,
            u32,
            u32,
            i32,
            *mut UnityVulkanImage,
        ) -> bool,
    >,
    pub access_render_buffer_resolve_texture: Option<
        unsafe extern "system" fn(
            *mut c_void,
            *const c_void,
            i32,
            u32,
            u32,
            i32,
            *mut UnityVulkanImage,
        ) -> bool,
    >,
    pub access_buffer:
        Option<unsafe extern "system" fn(*mut c_void, u32, u32, i32, *mut c_void) -> bool>,
    pub ensure_outside_render_pass: Option<unsafe extern "system" fn()>,
    pub ensure_inside_render_pass: Option<unsafe extern "system" fn()>,
    pub access_queue:
        Option<unsafe extern "system" fn(UnityRenderingEventAndData, i32, *mut c_void, bool)>,
    pub configure_swapchain: Option<unsafe extern "system" fn(*const c_void) -> bool>,
}

/// Fetches an interface by GUID through `GetInterfaceSplit` (third vtable slot).
pub unsafe fn get_interface(ifaces: *mut IUnityInterfaces, guid: (u64, u64)) -> *mut c_void {
    if ifaces.is_null() {
        return std::ptr::null_mut();
    }
    match (*ifaces).get_interface_split {
        Some(f) => f(guid.0, guid.1),
        None => std::ptr::null_mut(),
    }
}
