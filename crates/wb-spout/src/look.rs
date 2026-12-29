//! One look at the sender's picture, taken on the GPU (#60): a signature of 32 bytes that differs
//! when the picture does.
//!
//! The shader reads one pixel of every 4×4 tile, at a spot that differs from tile to tile, so a
//! regular pattern in the picture cannot hide between the pixels. A changed area of 7×7 px holds a
//! whole tile, wherever it lies, and is always seen. Reading every pixel would cost 16 times as
//! much, up to 1000 times a second, on the GPU that Arena draws with.

use crate::shader;
use wb_core::preset::Crop;
use wb_core::spout_wire::{Signature, SIGNATURE_WORDS};
use windows::core::{s, Error, Interface, Result};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// Pixels along one side of a shader group: 8×8 threads of 4×4 tiles of 4×4 pixels.
const GROUP: u32 = 128;
const BYTES: u32 = (SIGNATURE_WORDS * 4) as u32;

/// `result` is `Signature`'s words. The sums are the same in whatever order the GPU works. A
/// thread adds up its 16 tiles, a group its 64 threads, and only then all groups together, so few
/// writes meet at the same address.
const SHADER: &str = "
Texture2D<float4> picture : register(t0);
RWByteAddressBuffer result : register(u0);
cbuffer Region : register(b0) { uint2 origin; uint2 size; };
groupshared uint sum0, sum1, r0, g0, b0_, r1, g1, b1;

uint mix(uint h) {
    h ^= h >> 16; h *= 0x85ebca6b;
    h ^= h >> 13; h *= 0xc2b2ae35;
    return h ^ (h >> 16);
}

[numthreads(8, 8, 1)]
void cs(uint3 id : SV_DispatchThreadID, uint index : SV_GroupIndex) {
    if (index == 0) {
        sum0 = 0; sum1 = 0;
        r0 = 255; g0 = 255; b0_ = 255;
        r1 = 0; g1 = 0; b1 = 0;
    }
    GroupMemoryBarrierWithGroupSync();
    uint2 sum = 0;
    uint3 lo = 255, hi = 0;
    for (uint i = 0; i < 16; i++) {
        uint2 corner = (id.xy * 4 + uint2(i & 3, i >> 2)) * 4;
        if (any(corner >= size)) continue;
        uint place = mix(corner.x | (corner.y << 16));
        uint2 at = min(corner + uint2(place & 3, (place >> 2) & 3), size - 1);
        uint3 c = uint3(picture.Load(int3(origin + at, 0)).rgb * 255.0 + 0.5);
        uint value = c.r | (c.g << 8) | (c.b << 16);
        sum += uint2(mix(value ^ place), mix(value * 0x9e3779b1 + ~place));
        lo = min(lo, c);
        hi = max(hi, c);
    }
    InterlockedAdd(sum0, sum.x);
    InterlockedAdd(sum1, sum.y);
    InterlockedMin(r0, lo.r); InterlockedMin(g0, lo.g); InterlockedMin(b0_, lo.b);
    InterlockedMax(r1, hi.r); InterlockedMax(g1, hi.g); InterlockedMax(b1, hi.b);
    GroupMemoryBarrierWithGroupSync();
    if (index == 0) {
        result.InterlockedAdd(0, sum0);
        result.InterlockedAdd(4, sum1);
        result.InterlockedMin(8, r0); result.InterlockedMin(12, g0); result.InterlockedMin(16, b0_);
        result.InterlockedMax(20, r1); result.InterlockedMax(24, g1); result.InterlockedMax(28, b1);
    }
}
";

pub struct Looker {
    shader: ID3D11ComputeShader,
    region: ID3D11Buffer,
    result: ID3D11Buffer,
    result_view: ID3D11UnorderedAccessView,
    stage: ID3D11Buffer,
}

impl Looker {
    pub fn new(device: &ID3D11Device) -> Result<Looker> {
        let code = shader::compile(SHADER, s!("cs"), s!("cs_5_0"))?;
        let mut cs = None;
        unsafe { device.CreateComputeShader(&code, None, Some(&mut cs))? };
        let result = buffer(
            device,
            D3D11_BUFFER_DESC {
                ByteWidth: BYTES,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
                MiscFlags: D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS.0 as u32,
                ..Default::default()
            },
        )?;
        let raw = D3D11_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32_TYPELESS,
            ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
            Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
                Buffer: D3D11_BUFFER_UAV {
                    FirstElement: 0,
                    NumElements: SIGNATURE_WORDS as u32,
                    Flags: D3D11_BUFFER_UAV_FLAG_RAW.0 as u32,
                },
            },
        };
        let mut result_view = None;
        unsafe { device.CreateUnorderedAccessView(&result, Some(&raw), Some(&mut result_view))? };
        Ok(Looker {
            shader: cs.ok_or_else(|| Error::from(E_FAIL))?,
            region: buffer(
                device,
                D3D11_BUFFER_DESC {
                    ByteWidth: 16,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
            )?,
            result,
            result_view: result_view.ok_or_else(|| Error::from(E_FAIL))?,
            stage: buffer(
                device,
                D3D11_BUFFER_DESC {
                    ByteWidth: BYTES,
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..Default::default()
                },
            )?,
        })
    }

    /// Queues a look at `region` of the picture; `answer` has it when the GPU is done. The caller
    /// flushes.
    pub fn ask(&self, ctx: &ID3D11DeviceContext, picture: &ID3D11ShaderResourceView, region: Crop) {
        let place = [region.x, region.y, region.width, region.height];
        unsafe {
            ctx.UpdateSubresource(&self.region, 0, None, place.as_ptr() as _, 0, 0);
            ctx.UpdateSubresource(&self.result, 0, None, Signature::START.as_ptr() as _, 0, 0);
            ctx.CSSetShader(&self.shader, None);
            ctx.CSSetConstantBuffers(0, Some(&[Some(self.region.clone())]));
            ctx.CSSetShaderResources(0, Some(&[Some(picture.clone())]));
            let view = Some(self.result_view.clone());
            ctx.CSSetUnorderedAccessViews(0, 1, Some(&view), None);
            ctx.Dispatch(
                region.width.div_ceil(GROUP),
                region.height.div_ceil(GROUP),
                1,
            );
            // Arena draws into the picture: it does not stay bound here.
            ctx.CSSetShaderResources(0, Some(&[None]));
            ctx.CSSetUnorderedAccessViews(0, 1, Some(&None), None);
            ctx.CopyResource(&self.stage, &self.result);
        }
    }

    /// The signature of the last look. Never waits: `DXGI_ERROR_WAS_STILL_DRAWING` until the GPU
    /// is done.
    pub fn answer(&self, ctx: &ID3D11DeviceContext) -> Result<Signature> {
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            ctx.Map(
                &self.stage,
                0,
                D3D11_MAP_READ,
                D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                Some(&mut m),
            )?;
            let words = *(m.pData as *const [u32; SIGNATURE_WORDS]);
            ctx.Unmap(&self.stage, 0);
            Ok(Signature::from_words(words))
        }
    }
}

fn buffer(device: &ID3D11Device, desc: D3D11_BUFFER_DESC) -> Result<ID3D11Buffer> {
    let mut b = None;
    unsafe { device.CreateBuffer(&desc, None, Some(&mut b))? };
    b.ok_or_else(|| Error::from(E_FAIL))
}

/// To look at `t`.
pub fn view(device: &ID3D11Device, t: &ID3D11Texture2D) -> Result<ID3D11ShaderResourceView> {
    let resource: ID3D11Resource = t.cast()?;
    let mut v = None;
    unsafe { device.CreateShaderResourceView(&resource, None, Some(&mut v))? };
    v.ok_or_else(|| Error::from(E_FAIL))
}
