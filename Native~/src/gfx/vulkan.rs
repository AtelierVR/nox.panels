//! Vulkan backend: blits the Unity RenderTexture into a per-window swapchain.
//! The blit is recorded into our command buffer and submitted through an IUnityGraphicsVulkan AccessQueue callback
//! once Unity has flushed (and barriered) its command buffers. Port of gfx_vulkan.cpp.
#![allow(unused_must_use)]

use std::ffi::{c_char, c_void};
use std::mem;
use std::ptr;
use std::sync::atomic::Ordering;
use std::sync::Mutex;

use ash::vk;
use ash::vk::Handle;
use once_cell::sync::Lazy;

use crate::event::log;
use crate::unity::*;
use crate::window::{finalize_destroy, get, snapshot, NativeHandle, Window};

type RawProc = unsafe extern "system" fn(usize, *const c_char) -> *const c_void;

const K_UNITY_VULKAN_RESOURCE_ACCESS_PIPELINE_BARRIER: i32 = 1;

#[cfg(windows)]
type CreateSurfacePfn = vk::PFN_vkCreateWin32SurfaceKHR;
#[cfg(all(unix, not(target_os = "macos")))]
type CreateSurfacePfn = vk::PFN_vkCreateXlibSurfaceKHR;

#[derive(Clone, Copy)]
#[allow(dead_code)]
struct Fns {
    destroy_surface: vk::PFN_vkDestroySurfaceKHR,
    get_surface_caps: vk::PFN_vkGetPhysicalDeviceSurfaceCapabilitiesKHR,
    get_surface_formats: vk::PFN_vkGetPhysicalDeviceSurfaceFormatsKHR,
    get_surface_present_modes: vk::PFN_vkGetPhysicalDeviceSurfacePresentModesKHR,
    get_surface_support: vk::PFN_vkGetPhysicalDeviceSurfaceSupportKHR,
    create_surface: CreateSurfacePfn,
    create_swapchain: vk::PFN_vkCreateSwapchainKHR,
    destroy_swapchain: vk::PFN_vkDestroySwapchainKHR,
    get_swapchain_images: vk::PFN_vkGetSwapchainImagesKHR,
    acquire_next_image: vk::PFN_vkAcquireNextImageKHR,
    queue_present: vk::PFN_vkQueuePresentKHR,
    queue_submit: vk::PFN_vkQueueSubmit,
    queue_wait_idle: vk::PFN_vkQueueWaitIdle,
    device_wait_idle: vk::PFN_vkDeviceWaitIdle,
    create_command_pool: vk::PFN_vkCreateCommandPool,
    destroy_command_pool: vk::PFN_vkDestroyCommandPool,
    allocate_command_buffers: vk::PFN_vkAllocateCommandBuffers,
    begin_command_buffer: vk::PFN_vkBeginCommandBuffer,
    end_command_buffer: vk::PFN_vkEndCommandBuffer,
    reset_command_buffer: vk::PFN_vkResetCommandBuffer,
    cmd_pipeline_barrier: vk::PFN_vkCmdPipelineBarrier,
    cmd_blit_image: vk::PFN_vkCmdBlitImage,
    create_fence: vk::PFN_vkCreateFence,
    destroy_fence: vk::PFN_vkDestroyFence,
    wait_for_fences: vk::PFN_vkWaitForFences,
    reset_fences: vk::PFN_vkResetFences,
    create_semaphore: vk::PFN_vkCreateSemaphore,
    destroy_semaphore: vk::PFN_vkDestroySemaphore,
}

struct Gpu {
    vk_iface: *mut IUnityGraphicsVulkan,
    inst: UnityVulkanInstance,
    fns: Option<Fns>,
}

unsafe impl Send for Gpu {}
unsafe impl Sync for Gpu {}

static GPU: Lazy<Mutex<Gpu>> = Lazy::new(|| {
    Mutex::new(Gpu {
        vk_iface: ptr::null_mut(),
        inst: unsafe { mem::zeroed() },
        fns: None,
    })
});

struct WinState {
    surface: vk::SurfaceKHR,
    sc: vk::SwapchainKHR,
    images: Vec<vk::Image>,
    render_done: Vec<vk::Semaphore>,
    fmt: vk::Format,
    ext: vk::Extent2D,
    srgb: bool,
    pool: vk::CommandPool,
    cb: vk::CommandBuffer,
    fence: vk::Fence,
    acquire: vk::Semaphore,
}

impl Default for WinState {
    fn default() -> Self {
        WinState {
            surface: vk::SurfaceKHR::null(),
            sc: vk::SwapchainKHR::null(),
            images: Vec::new(),
            render_done: Vec::new(),
            fmt: vk::Format::UNDEFINED,
            ext: vk::Extent2D::default(),
            srgb: false,
            pool: vk::CommandPool::null(),
            cb: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
            acquire: vk::Semaphore::null(),
        }
    }
}

struct Job {
    op: i32,
    id: i32,
    image: vk::Image,
    format: vk::Format,
    extent: vk::Extent3D,
}

// ---------------------------------------------------------------- function loading

unsafe fn load_fns(inst: &UnityVulkanInstance) -> Option<Fns> {
    let gipa: RawProc = inst.get_instance_proc_addr?;
    let gdpa_ptr = gipa(
        inst.instance,
        b"vkGetDeviceProcAddr\0".as_ptr() as *const c_char,
    );
    if gdpa_ptr.is_null() {
        return None;
    }
    let gdpa: RawProc = mem::transmute(gdpa_ptr);

    macro_rules! gi {
        ($ty:ty, $name:literal) => {{
            let p = gipa(
                inst.instance,
                concat!($name, "\0").as_ptr() as *const c_char,
            );
            if p.is_null() {
                log(concat!("uwin: missing Vulkan proc ", $name));
                return None;
            }
            mem::transmute::<*const c_void, $ty>(p)
        }};
    }
    macro_rules! gd {
        ($ty:ty, $name:literal) => {{
            let p = gdpa(inst.device, concat!($name, "\0").as_ptr() as *const c_char);
            if p.is_null() {
                log(concat!("uwin: missing Vulkan proc ", $name));
                return None;
            }
            mem::transmute::<*const c_void, $ty>(p)
        }};
    }

    let destroy_surface = gi!(vk::PFN_vkDestroySurfaceKHR, "vkDestroySurfaceKHR");
    let get_surface_caps = gi!(
        vk::PFN_vkGetPhysicalDeviceSurfaceCapabilitiesKHR,
        "vkGetPhysicalDeviceSurfaceCapabilitiesKHR"
    );
    let get_surface_formats = gi!(
        vk::PFN_vkGetPhysicalDeviceSurfaceFormatsKHR,
        "vkGetPhysicalDeviceSurfaceFormatsKHR"
    );
    let get_surface_present_modes = gi!(
        vk::PFN_vkGetPhysicalDeviceSurfacePresentModesKHR,
        "vkGetPhysicalDeviceSurfacePresentModesKHR"
    );
    let get_surface_support = gi!(
        vk::PFN_vkGetPhysicalDeviceSurfaceSupportKHR,
        "vkGetPhysicalDeviceSurfaceSupportKHR"
    );
    #[cfg(windows)]
    let create_surface = gi!(vk::PFN_vkCreateWin32SurfaceKHR, "vkCreateWin32SurfaceKHR");
    #[cfg(all(unix, not(target_os = "macos")))]
    let create_surface = gi!(vk::PFN_vkCreateXlibSurfaceKHR, "vkCreateXlibSurfaceKHR");

    let create_swapchain = gd!(vk::PFN_vkCreateSwapchainKHR, "vkCreateSwapchainKHR");
    let destroy_swapchain = gd!(vk::PFN_vkDestroySwapchainKHR, "vkDestroySwapchainKHR");
    let get_swapchain_images = gd!(vk::PFN_vkGetSwapchainImagesKHR, "vkGetSwapchainImagesKHR");
    let acquire_next_image = gd!(vk::PFN_vkAcquireNextImageKHR, "vkAcquireNextImageKHR");
    let queue_present = gd!(vk::PFN_vkQueuePresentKHR, "vkQueuePresentKHR");
    let queue_submit = gd!(vk::PFN_vkQueueSubmit, "vkQueueSubmit");
    let queue_wait_idle = gd!(vk::PFN_vkQueueWaitIdle, "vkQueueWaitIdle");
    let device_wait_idle = gd!(vk::PFN_vkDeviceWaitIdle, "vkDeviceWaitIdle");
    let create_command_pool = gd!(vk::PFN_vkCreateCommandPool, "vkCreateCommandPool");
    let destroy_command_pool = gd!(vk::PFN_vkDestroyCommandPool, "vkDestroyCommandPool");
    let allocate_command_buffers =
        gd!(vk::PFN_vkAllocateCommandBuffers, "vkAllocateCommandBuffers");
    let begin_command_buffer = gd!(vk::PFN_vkBeginCommandBuffer, "vkBeginCommandBuffer");
    let end_command_buffer = gd!(vk::PFN_vkEndCommandBuffer, "vkEndCommandBuffer");
    let reset_command_buffer = gd!(vk::PFN_vkResetCommandBuffer, "vkResetCommandBuffer");
    let cmd_pipeline_barrier = gd!(vk::PFN_vkCmdPipelineBarrier, "vkCmdPipelineBarrier");
    let cmd_blit_image = gd!(vk::PFN_vkCmdBlitImage, "vkCmdBlitImage");
    let create_fence = gd!(vk::PFN_vkCreateFence, "vkCreateFence");
    let destroy_fence = gd!(vk::PFN_vkDestroyFence, "vkDestroyFence");
    let wait_for_fences = gd!(vk::PFN_vkWaitForFences, "vkWaitForFences");
    let reset_fences = gd!(vk::PFN_vkResetFences, "vkResetFences");
    let create_semaphore = gd!(vk::PFN_vkCreateSemaphore, "vkCreateSemaphore");
    let destroy_semaphore = gd!(vk::PFN_vkDestroySemaphore, "vkDestroySemaphore");

    Some(Fns {
        destroy_surface,
        get_surface_caps,
        get_surface_formats,
        get_surface_present_modes,
        get_surface_support,
        create_surface,
        create_swapchain,
        destroy_swapchain,
        get_swapchain_images,
        acquire_next_image,
        queue_present,
        queue_submit,
        queue_wait_idle,
        device_wait_idle,
        create_command_pool,
        destroy_command_pool,
        allocate_command_buffers,
        begin_command_buffer,
        end_command_buffer,
        reset_command_buffer,
        cmd_pipeline_barrier,
        cmd_blit_image,
        create_fence,
        destroy_fence,
        wait_for_fences,
        reset_fences,
        create_semaphore,
        destroy_semaphore,
    })
}

// ---------------------------------------------------------------- backend lifecycle

pub fn plugin_load(ifaces: *mut IUnityInterfaces) {
    unsafe {
        let vk_iface = get_interface(ifaces, GUID_VULKAN) as *mut IUnityGraphicsVulkan;
        GPU.lock().unwrap().vk_iface = vk_iface;
    }
}

pub fn init(ifaces: *mut IUnityInterfaces) -> bool {
    unsafe {
        let vk_iface = get_interface(ifaces, GUID_VULKAN) as *mut IUnityGraphicsVulkan;
        if vk_iface.is_null() {
            return false;
        }
        let Some(get_instance) = (*vk_iface).instance else {
            return false;
        };
        let inst = get_instance();
        GPU.lock().unwrap().vk_iface = vk_iface;
        match load_fns(&inst) {
            Some(fns) => {
                let mut g = GPU.lock().unwrap();
                g.inst = inst;
                g.fns = Some(fns);
                true
            }
            None => {
                log("uwin: Vulkan surface/swapchain functions unavailable. Mark the plugin 'Load on startup' so the required extensions can be enabled.");
                false
            }
        }
    }
}

fn gpu_snapshot() -> (*mut IUnityGraphicsVulkan, UnityVulkanInstance, Option<Fns>) {
    let g = GPU.lock().unwrap();
    (g.vk_iface, g.inst, g.fns)
}

pub fn present(w: &Window) {
    let (vk_iface, _inst, _fns) = gpu_snapshot();
    if vk_iface.is_null() || _fns.is_none() {
        return;
    }
    unsafe {
        let tex = w.texture.load(Ordering::SeqCst);
        if tex.is_null() {
            return;
        }
        if let Some(ensure_outside) = (*vk_iface).ensure_outside_render_pass {
            ensure_outside();
        }
        let Some(access_texture) = (*vk_iface).access_texture else {
            return;
        };
        let mut image: UnityVulkanImage = mem::zeroed();
        let ok = access_texture(
            tex,
            ptr::null(),
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL.as_raw(),
            vk::PipelineStageFlags::TRANSFER.as_raw(),
            vk::AccessFlags::TRANSFER_READ.as_raw(),
            K_UNITY_VULKAN_RESOURCE_ACCESS_PIPELINE_BARRIER,
            &mut image,
        );
        if !ok {
            return;
        }
        let Some(access_queue) = (*vk_iface).access_queue else {
            return;
        };
        let job = Box::new(Job {
            op: 0,
            id: w.id(),
            image: vk::Image::from_raw(image.image),
            format: vk::Format::from_raw(image.format),
            extent: vk::Extent3D {
                width: image.extent.width,
                height: image.extent.height,
                depth: image.extent.depth,
            },
        });
        access_queue(
            queue_callback,
            w.id(),
            Box::into_raw(job) as *mut c_void,
            true,
        );
    }
}

pub fn destroy(w: &Window) {
    let (vk_iface, _inst, _fns) = gpu_snapshot();
    if vk_iface.is_null() {
        finalize_destroy(w.id());
        return;
    }
    unsafe {
        let Some(access_queue) = (*vk_iface).access_queue else {
            finalize_destroy(w.id());
            return;
        };
        let job = Box::new(Job {
            op: 1,
            id: w.id(),
            image: vk::Image::null(),
            format: vk::Format::UNDEFINED,
            extent: vk::Extent3D::default(),
        });
        access_queue(
            queue_callback,
            w.id(),
            Box::into_raw(job) as *mut c_void,
            false,
        );
    }
}

pub fn shutdown() {
    let (_, inst, fns) = gpu_snapshot();
    if let Some(fns) = fns {
        for w in snapshot() {
            unsafe {
                destroy_state(&fns, &inst, &w);
            }
        }
    }
    let mut g = GPU.lock().unwrap();
    g.fns = None;
    g.vk_iface = ptr::null_mut();
}

// ---------------------------------------------------------------- per-window state

unsafe fn ensure_state(w: &Window) -> &'static mut WinState {
    let p = w.gfx.load(Ordering::SeqCst) as *mut WinState;
    if p.is_null() {
        let b = Box::into_raw(Box::new(WinState::default()));
        w.gfx.store(b as *mut c_void, Ordering::SeqCst);
        &mut *b
    } else {
        &mut *p
    }
}

unsafe fn destroy_state(fns: &Fns, inst: &UnityVulkanInstance, w: &Window) {
    let p = w.gfx.swap(ptr::null_mut(), Ordering::SeqCst) as *mut WinState;
    if p.is_null() {
        return;
    }
    let st = &mut *p;
    let device = vk::Device::from_raw(inst.device as u64);
    let instance = vk::Instance::from_raw(inst.instance as u64);
    (fns.device_wait_idle)(device);
    destroy_swapchain_resources(fns, inst, st);
    if st.acquire != vk::Semaphore::null() {
        (fns.destroy_semaphore)(device, st.acquire, ptr::null());
    }
    if st.fence != vk::Fence::null() {
        (fns.destroy_fence)(device, st.fence, ptr::null());
    }
    if st.pool != vk::CommandPool::null() {
        (fns.destroy_command_pool)(device, st.pool, ptr::null());
    }
    if st.surface != vk::SurfaceKHR::null() {
        (fns.destroy_surface)(instance, st.surface, ptr::null());
    }
    drop(Box::from_raw(p));
}

fn is_srgb(f: vk::Format) -> bool {
    f == vk::Format::R8G8B8A8_SRGB
        || f == vk::Format::B8G8R8A8_SRGB
        || f == vk::Format::A8B8G8R8_SRGB_PACK32
}

unsafe fn destroy_swapchain_resources(fns: &Fns, inst: &UnityVulkanInstance, st: &mut WinState) {
    let device = vk::Device::from_raw(inst.device as u64);
    for s in st.render_done.drain(..) {
        (fns.destroy_semaphore)(device, s, ptr::null());
    }
    st.images.clear();
    if st.sc != vk::SwapchainKHR::null() {
        (fns.destroy_swapchain)(device, st.sc, ptr::null());
        st.sc = vk::SwapchainKHR::null();
    }
}

// ---------------------------------------------------------------- surface / swapchain

#[cfg(windows)]
unsafe fn create_surface(
    fns: &Fns,
    inst: &UnityVulkanInstance,
    nh: &NativeHandle,
) -> vk::SurfaceKHR {
    let instance = vk::Instance::from_raw(inst.instance as u64);
    let hinst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None)
        .map(|h| h.0)
        .unwrap_or(ptr::null_mut());
    let ci = vk::Win32SurfaceCreateInfoKHR::default()
        .hinstance(hinst as vk::HINSTANCE)
        .hwnd(nh.hwnd as vk::HWND);
    let mut surface = vk::SurfaceKHR::null();
    if (fns.create_surface)(instance, &ci, ptr::null(), &mut surface) == vk::Result::SUCCESS {
        surface
    } else {
        vk::SurfaceKHR::null()
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
unsafe fn create_surface(
    fns: &Fns,
    inst: &UnityVulkanInstance,
    nh: &NativeHandle,
) -> vk::SurfaceKHR {
    let instance = vk::Instance::from_raw(inst.instance as u64);
    let ci = vk::XlibSurfaceCreateInfoKHR::default()
        .dpy(nh.display)
        .window(nh.xwindow as vk::Window);
    let mut surface = vk::SurfaceKHR::null();
    if (fns.create_surface)(instance, &ci, ptr::null(), &mut surface) == vk::Result::SUCCESS {
        surface
    } else {
        vk::SurfaceKHR::null()
    }
}

unsafe fn ensure_common(
    fns: &Fns,
    inst: &UnityVulkanInstance,
    w: &Window,
    st: &mut WinState,
) -> bool {
    let device = vk::Device::from_raw(inst.device as u64);
    if st.surface == vk::SurfaceKHR::null() {
        let nh = crate::platform::platform_get_native_handle(w);
        st.surface = create_surface(fns, inst, &nh);
        if st.surface == vk::SurfaceKHR::null() {
            log("uwin: vkCreate*SurfaceKHR failed");
            return false;
        }
        let pd = vk::PhysicalDevice::from_raw(inst.physical_device as u64);
        let mut supported = vk::FALSE;
        (fns.get_surface_support)(pd, inst.queue_family_index, st.surface, &mut supported);
        if supported == vk::FALSE {
            log("uwin: Unity's graphics queue cannot present to this surface");
            return false;
        }
    }
    if st.pool == vk::CommandPool::null() {
        let pi = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
            .queue_family_index(inst.queue_family_index);
        if (fns.create_command_pool)(device, &pi, ptr::null(), &mut st.pool) != vk::Result::SUCCESS
        {
            return false;
        }
        let ai = vk::CommandBufferAllocateInfo::default()
            .command_pool(st.pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        if (fns.allocate_command_buffers)(device, &ai, &mut st.cb) != vk::Result::SUCCESS {
            return false;
        }
        let fi = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
        (fns.create_fence)(device, &fi, ptr::null(), &mut st.fence);
        let si = vk::SemaphoreCreateInfo::default();
        (fns.create_semaphore)(device, &si, ptr::null(), &mut st.acquire);
    }
    true
}

unsafe fn current_extent(
    fns: &Fns,
    inst: &UnityVulkanInstance,
    w: &Window,
    st: &WinState,
) -> Option<(vk::SurfaceCapabilitiesKHR, vk::Extent2D)> {
    let pd = vk::PhysicalDevice::from_raw(inst.physical_device as u64);
    let mut caps = vk::SurfaceCapabilitiesKHR::default();
    if (fns.get_surface_caps)(pd, st.surface, &mut caps) != vk::Result::SUCCESS {
        return None;
    }
    let mut ext = caps.current_extent;
    if ext.width == u32::MAX {
        ext.width = w.width.load(Ordering::SeqCst).max(0) as u32;
        ext.height = w.height.load(Ordering::SeqCst).max(0) as u32;
    }
    ext.width = ext.width.clamp(
        caps.min_image_extent.width,
        caps.max_image_extent.width.max(caps.min_image_extent.width),
    );
    ext.height = ext.height.clamp(
        caps.min_image_extent.height,
        caps.max_image_extent
            .height
            .max(caps.min_image_extent.height),
    );
    if ext.width == 0 || ext.height == 0 {
        None
    } else {
        Some((caps, ext))
    }
}

unsafe fn create_swapchain(
    fns: &Fns,
    inst: &UnityVulkanInstance,
    st: &mut WinState,
    caps: &vk::SurfaceCapabilitiesKHR,
    ext: vk::Extent2D,
    src_srgb: bool,
) -> bool {
    if !caps
        .supported_usage_flags
        .contains(vk::ImageUsageFlags::TRANSFER_DST)
    {
        log("uwin: surface does not support TRANSFER_DST");
        return false;
    }
    let pd = vk::PhysicalDevice::from_raw(inst.physical_device as u64);
    let device = vk::Device::from_raw(inst.device as u64);

    let mut n = 0u32;
    (fns.get_surface_formats)(pd, st.surface, &mut n, ptr::null_mut());
    let mut formats = vec![vk::SurfaceFormatKHR::default(); n as usize];
    (fns.get_surface_formats)(pd, st.surface, &mut n, formats.as_mut_ptr());
    if formats.is_empty() {
        return false;
    }
    let wanted = if src_srgb {
        [vk::Format::B8G8R8A8_SRGB, vk::Format::R8G8B8A8_SRGB]
    } else {
        [vk::Format::B8G8R8A8_UNORM, vk::Format::R8G8B8A8_UNORM]
    };
    let mut chosen = formats[0];
    'outer: for f in wanted {
        for sf in &formats {
            if sf.format == f {
                chosen = *sf;
                break 'outer;
            }
        }
    }

    let mut n = 0u32;
    (fns.get_surface_present_modes)(pd, st.surface, &mut n, ptr::null_mut());
    let mut modes = vec![vk::PresentModeKHR::FIFO; n as usize];
    (fns.get_surface_present_modes)(pd, st.surface, &mut n, modes.as_mut_ptr());
    let mut mode = vk::PresentModeKHR::FIFO;
    if modes.contains(&vk::PresentModeKHR::MAILBOX) {
        mode = vk::PresentModeKHR::MAILBOX;
    } else if modes.contains(&vk::PresentModeKHR::IMMEDIATE) {
        mode = vk::PresentModeKHR::IMMEDIATE;
    }

    let mut count = caps.min_image_count + 1;
    if caps.max_image_count > 0 {
        count = count.min(caps.max_image_count);
    }
    let composite = if caps
        .supported_composite_alpha
        .contains(vk::CompositeAlphaFlagsKHR::OPAQUE)
    {
        vk::CompositeAlphaFlagsKHR::OPAQUE
    } else {
        vk::CompositeAlphaFlagsKHR::INHERIT
    };
    (fns.device_wait_idle)(device);
    let ci = vk::SwapchainCreateInfoKHR::default()
        .surface(st.surface)
        .min_image_count(count)
        .image_format(chosen.format)
        .image_color_space(chosen.color_space)
        .image_extent(ext)
        .image_array_layers(1)
        .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_DST)
        .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
        .pre_transform(caps.current_transform)
        .composite_alpha(composite)
        .present_mode(mode)
        .clipped(true)
        .old_swapchain(st.sc);
    let mut fresh = vk::SwapchainKHR::null();
    let r = (fns.create_swapchain)(device, &ci, ptr::null(), &mut fresh);
    for s in st.render_done.drain(..) {
        (fns.destroy_semaphore)(device, s, ptr::null());
    }
    if st.sc != vk::SwapchainKHR::null() {
        (fns.destroy_swapchain)(device, st.sc, ptr::null());
    }
    st.sc = fresh;
    if r != vk::Result::SUCCESS {
        log(format!(
            "uwin: vkCreateSwapchainKHR failed ({})",
            r.as_raw()
        ));
        return false;
    }

    let mut n = 0u32;
    (fns.get_swapchain_images)(device, st.sc, &mut n, ptr::null_mut());
    st.images.resize(n as usize, vk::Image::null());
    (fns.get_swapchain_images)(device, st.sc, &mut n, st.images.as_mut_ptr());
    let si = vk::SemaphoreCreateInfo::default();
    for _ in 0..n {
        let mut sem = vk::Semaphore::null();
        (fns.create_semaphore)(device, &si, ptr::null(), &mut sem);
        st.render_done.push(sem);
    }
    st.fmt = chosen.format;
    st.ext = ext;
    st.srgb = src_srgb;
    true
}

// ---------------------------------------------------------------- rendering

unsafe fn barrier(
    fns: &Fns,
    cb: vk::CommandBuffer,
    img: vk::Image,
    from: vk::ImageLayout,
    to: vk::ImageLayout,
    src_a: vk::AccessFlags,
    dst_a: vk::AccessFlags,
    src_s: vk::PipelineStageFlags,
    dst_s: vk::PipelineStageFlags,
) {
    let range = vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: 1,
        base_array_layer: 0,
        layer_count: 1,
    };
    let b = vk::ImageMemoryBarrier::default()
        .src_access_mask(src_a)
        .dst_access_mask(dst_a)
        .old_layout(from)
        .new_layout(to)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(img)
        .subresource_range(range);
    (fns.cmd_pipeline_barrier)(
        cb,
        src_s,
        dst_s,
        vk::DependencyFlags::empty(),
        0,
        ptr::null(),
        0,
        ptr::null(),
        1,
        &b,
    );
}

unsafe fn do_present(w: &Window, job: &Job) {
    let (vk_iface, inst, fns_opt) = gpu_snapshot();
    if vk_iface.is_null() {
        return;
    }
    let Some(fns) = fns_opt else {
        return;
    };
    let device = vk::Device::from_raw(inst.device as u64);
    let queue = vk::Queue::from_raw(inst.graphics_queue as u64);

    let st = ensure_state(w);
    if !ensure_common(&fns, &inst, w, st) {
        return;
    }
    let Some((caps, ext)) = current_extent(&fns, &inst, w, st) else {
        return;
    };
    let src_srgb = is_srgb(job.format);
    if st.sc == vk::SwapchainKHR::null()
        || st.srgb != src_srgb
        || st.ext.width != ext.width
        || st.ext.height != ext.height
    {
        if !create_swapchain(&fns, &inst, st, &caps, ext, src_srgb) {
            return;
        }
    }

    (fns.wait_for_fences)(device, 1, &st.fence, vk::TRUE, u64::MAX);
    let mut idx = 0u32;
    let r = (fns.acquire_next_image)(
        device,
        st.sc,
        u64::MAX,
        st.acquire,
        vk::Fence::null(),
        &mut idx,
    );
    if r == vk::Result::ERROR_OUT_OF_DATE_KHR {
        st.ext = vk::Extent2D::default();
        return;
    }
    if r != vk::Result::SUCCESS && r != vk::Result::SUBOPTIMAL_KHR {
        log(format!(
            "uwin: vkAcquireNextImageKHR failed ({})",
            r.as_raw()
        ));
        return;
    }

    (fns.reset_fences)(device, 1, &st.fence);
    (fns.reset_command_buffer)(st.cb, vk::CommandBufferResetFlags::empty());
    let bi =
        vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
    (fns.begin_command_buffer)(st.cb, &bi);

    let dst = st.images[idx as usize];
    barrier(
        &fns,
        st.cb,
        dst,
        vk::ImageLayout::UNDEFINED,
        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        vk::AccessFlags::empty(),
        vk::AccessFlags::TRANSFER_WRITE,
        vk::PipelineStageFlags::TRANSFER,
        vk::PipelineStageFlags::TRANSFER,
    );
    let blit = vk::ImageBlit {
        src_subresource: vk::ImageSubresourceLayers {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            mip_level: 0,
            base_array_layer: 0,
            layer_count: 1,
        },
        src_offsets: [
            vk::Offset3D::default(),
            vk::Offset3D {
                x: job.extent.width as i32,
                y: job.extent.height as i32,
                z: 1,
            },
        ],
        dst_subresource: vk::ImageSubresourceLayers {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            mip_level: 0,
            base_array_layer: 0,
            layer_count: 1,
        },
        dst_offsets: [
            vk::Offset3D {
                x: 0,
                y: st.ext.height as i32,
                z: 0,
            },
            vk::Offset3D {
                x: st.ext.width as i32,
                y: 0,
                z: 1,
            },
        ],
    };
    let same = job.extent.width == st.ext.width && job.extent.height == st.ext.height;
    let filter = if same {
        vk::Filter::NEAREST
    } else {
        vk::Filter::LINEAR
    };
    (fns.cmd_blit_image)(
        st.cb,
        job.image,
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        dst,
        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        1,
        &blit,
        filter,
    );
    barrier(
        &fns,
        st.cb,
        dst,
        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        vk::ImageLayout::PRESENT_SRC_KHR,
        vk::AccessFlags::TRANSFER_WRITE,
        vk::AccessFlags::empty(),
        vk::PipelineStageFlags::TRANSFER,
        vk::PipelineStageFlags::BOTTOM_OF_PIPE,
    );
    (fns.end_command_buffer)(st.cb);

    let wait_stage = vk::PipelineStageFlags::TRANSFER;
    let wait_sem = [st.acquire];
    let wait_stage_arr = [wait_stage];
    let cbs = [st.cb];
    let signal = [st.render_done[idx as usize]];
    let si = vk::SubmitInfo::default()
        .wait_semaphores(&wait_sem)
        .wait_dst_stage_mask(&wait_stage_arr)
        .command_buffers(&cbs)
        .signal_semaphores(&signal);
    if (fns.queue_submit)(queue, 1, &si, st.fence) != vk::Result::SUCCESS {
        log("uwin: vkQueueSubmit failed");
        return;
    }

    let present_sem = [st.render_done[idx as usize]];
    let swapchains = [st.sc];
    let indices = [idx];
    let pi = vk::PresentInfoKHR::default()
        .wait_semaphores(&present_sem)
        .swapchains(&swapchains)
        .image_indices(&indices);
    let r = (fns.queue_present)(queue, &pi);
    if r == vk::Result::ERROR_OUT_OF_DATE_KHR || r == vk::Result::SUBOPTIMAL_KHR {
        st.ext = vk::Extent2D::default();
    }
}

unsafe extern "system" fn queue_callback(_event_id: i32, data: *mut c_void) {
    if data.is_null() {
        return;
    }
    let job = Box::from_raw(data as *mut Job);
    if job.op == 1 {
        if let Some(w) = get(job.id) {
            let (_, inst, fns_opt) = gpu_snapshot();
            if let Some(fns) = fns_opt {
                destroy_state(&fns, &inst, &w);
            }
        }
        finalize_destroy(job.id);
        return;
    }
    if let Some(w) = get(job.id) {
        do_present(&w, &job);
    }
}
