//! One shader pass that covers a whole texture, for the scaler (#40) and the fade (#48).

use windows::core::{s, w, Error, Interface, Result, PCSTR};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCOMPILE_OPTIMIZATION_LEVEL3;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

/// One triangle that covers the target; `uv` runs 0–1 over it from the top left. The pixel
/// shader of the pass follows, with the entry `ps`.
const COMMON: &str = "
SamplerState linear_clamp : register(s0);
struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
V vs(uint id : SV_VertexID) {
    V o;
    o.uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(o.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return o;
}
";

type D3DCompileFn = unsafe extern "system" fn(
    data: *const u8,
    size: usize,
    name: PCSTR,
    defines: *const D3D_SHADER_MACRO,
    include: *mut core::ffi::c_void,
    entry: PCSTR,
    target: PCSTR,
    flags1: u32,
    flags2: u32,
    code: *mut Option<ID3DBlob>,
    errors: *mut Option<ID3DBlob>,
) -> windows::core::HRESULT;

/// Loaded when an output is opened, never linked: without the DLL the engine still starts.
fn compiler() -> Result<D3DCompileFn> {
    unsafe {
        let dll = LoadLibraryExW(w!("d3dcompiler_47.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let f = GetProcAddress(dll, s!("D3DCompile")).ok_or_else(Error::from_win32)?;
        Ok(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            D3DCompileFn,
        >(f))
    }
}

fn compile(f: D3DCompileFn, source: &str, entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let (mut code, mut errors) = (None, None);
    let bytes = |b: &ID3DBlob| unsafe {
        std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec()
    };
    let r = unsafe {
        f(
            source.as_ptr(),
            source.len(),
            PCSTR::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            entry,
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            &mut errors,
        )
    };
    if let Err(e) = r.ok() {
        let text = errors.as_ref().map(bytes).unwrap_or_default();
        return Err(Error::new(e.code(), String::from_utf8_lossy(&text)));
    }
    code.as_ref().map(bytes).ok_or_else(|| Error::from(E_FAIL))
}

pub struct Pass {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
}

impl Pass {
    /// `ps` = the source of the pixel shader.
    pub fn new(device: &ID3D11Device, ps: &str) -> Result<Pass> {
        let f = compiler()?;
        let source = format!("{COMMON}{ps}");
        let (vs_code, ps_code) = (
            compile(f, &source, s!("vs"), s!("vs_4_0"))?,
            compile(f, &source, s!("ps"), s!("ps_4_0"))?,
        );
        let (mut vs, mut ps, mut sampler) = (None, None, None);
        let desc = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        unsafe {
            device.CreateVertexShader(&vs_code, None, Some(&mut vs))?;
            device.CreatePixelShader(&ps_code, None, Some(&mut ps))?;
            device.CreateSamplerState(&desc, Some(&mut sampler))?;
        }
        let missing = || Error::from(E_FAIL);
        Ok(Pass {
            vs: vs.ok_or_else(missing)?,
            ps: ps.ok_or_else(missing)?,
            sampler: sampler.ok_or_else(missing)?,
        })
    }

    /// Draws over the whole `target` of this size from `pictures` (t0, t1, …).
    pub fn draw<const N: usize>(
        &self,
        ctx: &ID3D11DeviceContext,
        target: &ID3D11RenderTargetView,
        size: (u32, u32),
        pictures: [&ID3D11ShaderResourceView; N],
    ) {
        let port = D3D11_VIEWPORT {
            Width: size.0 as f32,
            Height: size.1 as f32,
            MaxDepth: 1.0,
            ..Default::default()
        };
        unsafe {
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.PSSetShaderResources(0, Some(&pictures.map(|p| Some(p.clone()))));
            ctx.RSSetViewports(Some(&[port]));
            ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            ctx.Draw(3, 0);
            // The target is copied from and the pictures are copied into: none stays bound.
            ctx.OMSetRenderTargets(None, None);
            ctx.PSSetShaderResources(0, Some(&[const { None }; N]));
            ctx.Flush();
        }
    }
}

/// An empty BGRA texture that the CPU never touches.
pub fn texture(
    device: &ID3D11Device,
    (w, h): (u32, u32),
    bind: D3D11_BIND_FLAG,
) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut t = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut t))? };
    t.ok_or_else(|| Error::from(E_FAIL))
}

/// To draw from `t`.
pub fn view(device: &ID3D11Device, t: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
    let resource: ID3D11Resource = t.cast()?;
    let mut v = None;
    unsafe { device.CreateShaderResourceView(&resource, None, Some(&mut v))? };
    v.ok_or_else(|| Error::from(E_FAIL))
}

/// To draw into `t`.
pub fn target(device: &ID3D11Device, t: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
    let mut v = None;
    unsafe { device.CreateRenderTargetView(t, None, Some(&mut v))? };
    v.ok_or_else(|| Error::from(E_FAIL))
}

pub fn size(t: &ID3D11Texture2D) -> (u32, u32) {
    let mut d = D3D11_TEXTURE2D_DESC::default();
    unsafe { t.GetDesc(&mut d) };
    (d.Width, d.Height)
}
