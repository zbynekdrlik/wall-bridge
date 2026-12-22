//! Draws a picture of another size over the whole output (#40): the reader copies the sender's
//! picture or slice into `input`, one shader pass draws it into the ring slot. Arena's mutex is
//! held only for the copy, as without scaling.

use tracing::{error, info};
use windows::core::{s, w, Error, Interface, Result, PCSTR};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCOMPILE_OPTIMIZATION_LEVEL3;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

/// One triangle that covers the target; `uv` runs 0–1 over it from the top left.
const SHADER: &str = "
Texture2D picture : register(t0);
SamplerState linear_clamp : register(s0);
struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
V vs(uint id : SV_VertexID) {
    V o;
    o.uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(o.uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return o;
}
float4 ps(V i) : SV_Target { return float4(picture.Sample(linear_clamp, i.uv).rgb, 1); }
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

/// Loaded when an output first scales, never linked: without the DLL the engine still starts.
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

fn compile(f: D3DCompileFn, entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let (mut code, mut errors) = (None, None);
    let bytes = |b: &ID3DBlob| unsafe {
        std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec()
    };
    let r = unsafe {
        f(
            SHADER.as_ptr(),
            SHADER.len(),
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

struct Input {
    texture: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    size: (u32, u32),
}

pub struct Scaler {
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    /// One for each ring slot.
    targets: Vec<ID3D11RenderTargetView>,
    /// Size of the slots.
    size: (u32, u32),
    /// The picture to scale; `None` while its size is the output's, or nothing is open.
    input: Option<Input>,
}

impl Scaler {
    pub fn new(device: &ID3D11Device, slots: &[ID3D11Texture2D]) -> Result<Scaler> {
        let f = compiler()?;
        let (vs_code, ps_code) = (
            compile(f, s!("vs"), s!("vs_4_0"))?,
            compile(f, s!("ps"), s!("ps_4_0"))?,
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
        let targets = slots
            .iter()
            .map(|t| {
                let mut v = None;
                unsafe { device.CreateRenderTargetView(t, None, Some(&mut v))? };
                v.ok_or_else(|| Error::from(E_FAIL))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe {
            slots
                .first()
                .ok_or_else(|| Error::from(E_FAIL))?
                .GetDesc(&mut d)
        };
        Ok(Scaler {
            vs: vs.ok_or_else(|| Error::from(E_FAIL))?,
            ps: ps.ok_or_else(|| Error::from(E_FAIL))?,
            sampler: sampler.ok_or_else(|| Error::from(E_FAIL))?,
            targets,
            size: (d.Width, d.Height),
            input: None,
        })
    }

    /// Prepares for pictures of this size (`None` = nothing open). Returns whether they are
    /// scaled; a picture of the output's size is copied straight into the slot.
    pub fn fit(&mut self, device: &ID3D11Device, picture: Option<(u32, u32)>) -> bool {
        let Some(size) = picture.filter(|p| *p != self.size) else {
            self.input = None;
            return false;
        };
        if self.input.as_ref().is_some_and(|i| i.size == size) {
            return true;
        }
        self.input = match input(device, size) {
            Ok(i) => {
                info!(from = ?size, to = ?self.size, "picture is scaled to the output");
                Some(i)
            }
            Err(e) => {
                error!(err = ?e, ?size, "no texture to scale from, the picture is cropped");
                None
            }
        };
        self.input.is_some()
    }

    /// Where the reader copies the picture; `None` = straight into the ring slot.
    pub fn input(&self) -> Option<&ID3D11Texture2D> {
        self.input.as_ref().map(|i| &i.texture)
    }

    /// Draws `input` over ring slot `slot`; nothing to do when the picture was copied there.
    pub fn draw(&self, ctx: &ID3D11DeviceContext, slot: usize) {
        let Some(i) = &self.input else { return };
        let port = D3D11_VIEWPORT {
            Width: self.size.0 as f32,
            Height: self.size.1 as f32,
            MaxDepth: 1.0,
            ..Default::default()
        };
        unsafe {
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetShader(&self.ps, None);
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.PSSetShaderResources(0, Some(&[Some(i.view.clone())]));
            ctx.RSSetViewports(Some(&[port]));
            ctx.OMSetRenderTargets(Some(&[Some(self.targets[slot].clone())]), None);
            ctx.Draw(3, 0);
            // The slot is copied from and `input` is copied into: neither stays bound.
            ctx.OMSetRenderTargets(None, None);
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.Flush();
        }
    }
}

fn input(device: &ID3D11Device, size: (u32, u32)) -> Result<Input> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let (mut texture, mut view) = (None, None);
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture))? };
    let texture: ID3D11Texture2D = texture.ok_or_else(|| Error::from(E_FAIL))?;
    let resource: ID3D11Resource = texture.cast()?;
    unsafe { device.CreateShaderResourceView(&resource, None, Some(&mut view))? };
    Ok(Input {
        texture,
        view: view.ok_or_else(|| Error::from(E_FAIL))?,
        size,
    })
}
