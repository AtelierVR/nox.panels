//! D3D11 backend: blits the Unity RenderTexture into a swapchain backbuffer created for
//! each window HWND, then presents. Port of gfx_d3d11.cpp.

use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};

use windows::core::{Interface, BOOL};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

use crate::event::log;
use crate::unity::{get_interface, IUnityGraphicsD3D11, IUnityInterfaces, GUID_D3D11};
use crate::window::{finalize_destroy, snapshot, Window};

static DEVICE_RAW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static CONTEXT_RAW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

const BLIT_SHADER: &str = r#"
struct VOut {
    float4 pos : SV_POSITION;
    float2 uv : TEXCOORD0;
};

VOut vs_main(uint id : SV_VertexID) {
    float2 uv = float2((id << 1) & 2, id & 2);
    VOut o;
    o.pos = float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    return o;
}

Texture2D<float4> source : register(t0);
SamplerState sourceSampler : register(s0);

float4 ps_main(VOut input) : SV_Target {
    return source.Sample(sourceSampler, float2(input.uv.x, 1.0 - input.uv.y));
}
"#;

struct Pipes {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    raster: ID3D11RasterizerState,
}

struct State {
    sc: Option<IDXGISwapChain1>,
    fmt: DXGI_FORMAT,
    w: i32,
    h: i32,
    pipes: Option<Pipes>,
}

impl Default for State {
    fn default() -> Self {
        State {
            sc: None,
            fmt: DXGI_FORMAT_UNKNOWN,
            w: 0,
            h: 0,
            pipes: None,
        }
    }
}

pub fn init(ifaces: *mut IUnityInterfaces) {
    unsafe {
        let d3d = get_interface(ifaces, GUID_D3D11) as *mut IUnityGraphicsD3D11;
        if d3d.is_null() {
            return;
        }
        let device = match (*d3d).get_device {
            Some(f) => f(),
            None => std::ptr::null_mut(),
        };
        DEVICE_RAW.store(device, Ordering::SeqCst);
        if device.is_null() {
            return;
        }
        if let Some(dev) = ID3D11Device::from_raw_borrowed(&device) {
            if let Ok(ctx) = dev.GetImmediateContext() {
                CONTEXT_RAW.store(ctx.into_raw(), Ordering::SeqCst);
            }
        }
    }
}

fn swap_format(f: DXGI_FORMAT) -> DXGI_FORMAT {
    if f == DXGI_FORMAT_R8G8B8A8_TYPELESS
        || f == DXGI_FORMAT_R8G8B8A8_UNORM
        || f == DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
    {
        return DXGI_FORMAT_R8G8B8A8_UNORM;
    }
    if f == DXGI_FORMAT_B8G8R8A8_TYPELESS
        || f == DXGI_FORMAT_B8G8R8A8_UNORM
        || f == DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
    {
        return DXGI_FORMAT_B8G8R8A8_UNORM;
    }
    if f == DXGI_FORMAT_R10G10B10A2_TYPELESS || f == DXGI_FORMAT_R10G10B10A2_UNORM {
        return DXGI_FORMAT_R10G10B10A2_UNORM;
    }
    if f == DXGI_FORMAT_R16G16B16A16_TYPELESS || f == DXGI_FORMAT_R16G16B16A16_FLOAT {
        return DXGI_FORMAT_R16G16B16A16_FLOAT;
    }
    DXGI_FORMAT_UNKNOWN
}

unsafe fn ensure_state(w: &Window) -> &'static mut State {
    let p = w.gfx.load(Ordering::SeqCst) as *mut State;
    if p.is_null() {
        let b = Box::into_raw(Box::new(State::default()));
        w.gfx.store(b as *mut c_void, Ordering::SeqCst);
        &mut *b
    } else {
        &mut *p
    }
}

unsafe fn drop_state(w: &Window) {
    let p = w.gfx.swap(std::ptr::null_mut(), Ordering::SeqCst) as *mut State;
    if !p.is_null() {
        drop(Box::from_raw(p));
    }
}

unsafe fn create_swapchain(w: &Window, st: &mut State, fmt: DXGI_FORMAT, cw: i32, ch: i32) -> bool {
    let device = DEVICE_RAW.load(Ordering::SeqCst);
    if device.is_null() {
        return false;
    }
    let Some(dev) = ID3D11Device::from_raw_borrowed(&device) else {
        return false;
    };
    let nh = crate::platform::platform_get_native_handle(w);
    let hwnd = HWND(nh.hwnd);
    if hwnd.is_invalid() {
        return false;
    }
    let Ok(dxgi_dev) = dev.cast::<IDXGIDevice>() else {
        return false;
    };
    let Ok(adapter) = dxgi_dev.GetAdapter() else {
        return false;
    };
    let Ok(factory) = adapter.GetParent::<IDXGIFactory2>() else {
        return false;
    };
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: cw as u32,
        Height: ch as u32,
        Format: fmt,
        Stereo: BOOL(0),
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_NONE,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
        AlphaMode: DXGI_ALPHA_MODE_IGNORE,
        Flags: 0,
    };
    let Ok(unknown) = dev.cast::<windows::core::IUnknown>() else {
        return false;
    };
    let no_output: Option<&IDXGIOutput> = None;
    let sc = match factory.CreateSwapChainForHwnd(&unknown, hwnd, &desc, None, no_output) {
        Ok(sc) => sc,
        Err(_) => {
            log("uwin: D3D11 CreateSwapChainForHwnd failed");
            return false;
        }
    };
    let _ = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES);
    st.sc = Some(sc);
    st.fmt = fmt;
    st.w = cw;
    st.h = ch;
    true
}

pub fn present(w: &Window) {
    unsafe {
        let tex = w.texture.load(Ordering::SeqCst);
        if tex.is_null() || DEVICE_RAW.load(Ordering::SeqCst).is_null() {
            return;
        }
        let Some(src_tex) = ID3D11Texture2D::from_raw_borrowed(&tex) else {
            return;
        };
        let mut sd = D3D11_TEXTURE2D_DESC::default();
        src_tex.GetDesc(&mut sd);
        if sd.SampleDesc.Count > 1 {
            log("uwin: MSAA render textures cannot be presented (use antiAliasing = 1)");
            return;
        }
        let fmt = swap_format(sd.Format);
        if fmt == DXGI_FORMAT_UNKNOWN {
            log(format!(
                "uwin: unsupported render texture format {}",
                sd.Format.0
            ));
            return;
        }
        let cw = w.width.load(Ordering::SeqCst);
        let ch = w.height.load(Ordering::SeqCst);
        if cw <= 0 || ch <= 0 {
            return;
        }

        let st = ensure_state(w);
        if st.sc.is_none() || st.fmt != fmt {
            if !create_swapchain(w, st, fmt, cw, ch) {
                return;
            }
        } else if st.w != cw || st.h != ch {
            let sc = st.sc.as_ref().unwrap();
            let resized = sc.ResizeBuffers(
                0,
                cw as u32,
                ch as u32,
                DXGI_FORMAT_UNKNOWN,
                DXGI_SWAP_CHAIN_FLAG(0),
            );
            if resized.is_err() {
                st.sc = None;
                if !create_swapchain(w, st, fmt, cw, ch) {
                    return;
                }
            } else {
                st.w = cw;
                st.h = ch;
            }
        }

        let ctx_raw = CONTEXT_RAW.load(Ordering::SeqCst);
        if ctx_raw.is_null() {
            return;
        }
        let Some(ctx) = ID3D11DeviceContext::from_raw_borrowed(&ctx_raw) else {
            return;
        };
        let device_raw = DEVICE_RAW.load(Ordering::SeqCst);
        let Some(dev) = ID3D11Device::from_raw_borrowed(&device_raw) else {
            return;
        };
        let st = ensure_state(w);
        if !ensure_pipes(&dev, st) {
            return;
        }
        let Some(sc) = st.sc.clone() else {
            return;
        };
        let width = st.w;
        let height = st.h;
        let Ok(backbuffer) = sc.GetBuffer::<ID3D11Texture2D>(0) else {
            return;
        };
        let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
            Format: fmt,
            ViewDimension: windows::Win32::Graphics::Direct3D::D3D11_SRV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_SRV {
                    MostDetailedMip: 0,
                    MipLevels: 1,
                },
            },
        };
        let Ok(src) = src_tex.cast::<ID3D11Resource>() else {
            return;
        };
        let mut srv: Option<ID3D11ShaderResourceView> = None;
        if dev
            .CreateShaderResourceView(&src, Some(&srv_desc), Some(&mut srv))
            .is_err()
        {
            return;
        }
        let Some(srv) = srv else {
            return;
        };
        let Ok(dst) = backbuffer.cast::<ID3D11Resource>() else {
            return;
        };
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        if dev
            .CreateRenderTargetView(&dst, None, Some(&mut rtv))
            .is_err()
        {
            return;
        }
        let Some(rtv) = rtv else {
            return;
        };
        let Some(pipes) = st.pipes.as_ref() else {
            return;
        };
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.0,
            TopLeftY: 0.0,
            Width: width as f32,
            Height: height as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        ctx.OMSetRenderTargets(Some(&[Some(rtv)]), None::<&ID3D11DepthStencilView>);
        ctx.RSSetViewports(Some(&[viewport]));
        ctx.RSSetState(&pipes.raster);
        ctx.IASetPrimitiveTopology(
            windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
        );
        ctx.IASetInputLayout(None::<&ID3D11InputLayout>);
        ctx.VSSetShader(&pipes.vs, None);
        ctx.PSSetShader(&pipes.ps, None);
        ctx.PSSetShaderResources(0, Some(&[Some(srv)]));
        ctx.PSSetSamplers(0, Some(&[Some(pipes.sampler.clone())]));
        ctx.Draw(3, 0);
        ctx.PSSetShaderResources(0, Some(&[None]));
        let _ = sc.Present(0, DXGI_PRESENT(0));
    }
}

unsafe fn compile_shader(
    source: &str,
    entry: windows::core::PCSTR,
    target: windows::core::PCSTR,
) -> Option<ID3DBlob> {
    let mut code: Option<ID3DBlob> = None;
    let mut error: Option<ID3DBlob> = None;
    let result = D3DCompile(
        source.as_ptr() as *const c_void,
        source.len(),
        windows::core::PCSTR::null(),
        None,
        None::<&windows::Win32::Graphics::Direct3D::ID3DInclude>,
        entry,
        target,
        0,
        0,
        &mut code,
        Some(&mut error),
    );
    if result.is_err() || code.is_none() {
        if let Some(blob) = error {
            let message =
                std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize());
            log(format!(
                "uwin: D3D11 blit shader compilation failed: {}",
                String::from_utf8_lossy(message)
            ));
        }
        return None;
    }
    code
}

unsafe fn ensure_pipes(dev: &ID3D11Device, st: &mut State) -> bool {
    if st.pipes.is_some() {
        return true;
    }
    let Some(vs_blob) = compile_shader(
        BLIT_SHADER,
        windows::core::s!("vs_main"),
        windows::core::s!("vs_4_0"),
    ) else {
        return false;
    };
    let Some(ps_blob) = compile_shader(
        BLIT_SHADER,
        windows::core::s!("ps_main"),
        windows::core::s!("ps_4_0"),
    ) else {
        return false;
    };
    let vs_bytes = std::slice::from_raw_parts(
        vs_blob.GetBufferPointer() as *const u8,
        vs_blob.GetBufferSize(),
    );
    let ps_bytes = std::slice::from_raw_parts(
        ps_blob.GetBufferPointer() as *const u8,
        ps_blob.GetBufferSize(),
    );
    let mut vs: Option<ID3D11VertexShader> = None;
    if dev
        .CreateVertexShader(vs_bytes, None::<&ID3D11ClassLinkage>, Some(&mut vs))
        .is_err()
    {
        return false;
    }
    let mut ps: Option<ID3D11PixelShader> = None;
    if dev
        .CreatePixelShader(ps_bytes, None::<&ID3D11ClassLinkage>, Some(&mut ps))
        .is_err()
    {
        return false;
    }
    let sampler_desc = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_MIN_MAG_MIP_POINT,
        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        ComparisonFunc: D3D11_COMPARISON_NEVER,
        MinLOD: 0.0,
        MaxLOD: f32::MAX,
        ..Default::default()
    };
    let mut sampler: Option<ID3D11SamplerState> = None;
    if dev
        .CreateSamplerState(&sampler_desc, Some(&mut sampler))
        .is_err()
    {
        return false;
    }
    let raster_desc = D3D11_RASTERIZER_DESC {
        FillMode: D3D11_FILL_SOLID,
        CullMode: D3D11_CULL_NONE,
        ..Default::default()
    };
    let mut raster: Option<ID3D11RasterizerState> = None;
    if dev
        .CreateRasterizerState(&raster_desc, Some(&mut raster))
        .is_err()
    {
        return false;
    }
    let (Some(vs), Some(ps), Some(sampler), Some(raster)) = (vs, ps, sampler, raster) else {
        return false;
    };
    st.pipes = Some(Pipes {
        vs,
        ps,
        sampler,
        raster,
    });
    true
}

pub fn destroy(w: &Window) {
    unsafe {
        drop_state(w);
        let ctx_raw = CONTEXT_RAW.load(Ordering::SeqCst);
        if !ctx_raw.is_null() {
            if let Some(ctx) = ID3D11DeviceContext::from_raw_borrowed(&ctx_raw) {
                ctx.Flush();
            }
        }
    }
    finalize_destroy(w.id());
}

pub fn shutdown() {
    unsafe {
        for w in snapshot() {
            drop_state(&w);
        }
        let ctx_raw = CONTEXT_RAW.swap(std::ptr::null_mut(), Ordering::SeqCst);
        if !ctx_raw.is_null() {
            drop(ID3D11DeviceContext::from_raw(ctx_raw));
        }
        DEVICE_RAW.store(std::ptr::null_mut(), Ordering::SeqCst);
    }
}
