//! Runs on Windows (CI windows-latest, WARP device): a picture of another size covers the whole
//! ring slot (#40).
#![cfg(windows)]

use wb_service::scaler::Scaler;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;

const RED: [u8; 4] = [0, 0, 255, 255];
const BLUE: [u8; 4] = [255, 0, 0, 255];

fn device() -> (ID3D11Device, ID3D11DeviceContext) {
    let (mut d, mut c) = (None, None);
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d),
            None,
            Some(&mut c),
        )
        .unwrap();
    }
    (d.unwrap(), c.unwrap())
}

fn texture(dev: &ID3D11Device, w: u32, h: u32, staging: bool) -> ID3D11Texture2D {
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
        Usage: if staging {
            D3D11_USAGE_STAGING
        } else {
            D3D11_USAGE_DEFAULT
        },
        BindFlags: if staging {
            0
        } else {
            (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32
        },
        CPUAccessFlags: if staging {
            D3D11_CPU_ACCESS_READ.0 as u32
        } else {
            0
        },
        MiscFlags: 0,
    };
    let mut t = None;
    unsafe { dev.CreateTexture2D(&desc, None, Some(&mut t)).unwrap() };
    t.unwrap()
}

/// The pixel (x, y) of `tex` as BGRA.
fn pixel(
    dev: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    tex: &ID3D11Texture2D,
    (w, h): (u32, u32),
    (x, y): (u32, u32),
) -> [u8; 4] {
    let read = texture(dev, w, h, true);
    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe {
        ctx.CopyResource(&read, tex);
        ctx.Map(&read, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
        let p = (m.pData as *const u8).add((y * m.RowPitch + x * 4) as usize);
        let out = std::slice::from_raw_parts(p, 4).try_into().unwrap();
        ctx.Unmap(&read, 0);
        out
    }
}

#[test]
fn a_smaller_picture_covers_the_slot_the_right_way_up() {
    let (dev, ctx) = device();
    let slots = [texture(&dev, 64, 32, false), texture(&dev, 64, 32, false)];
    let mut s = Scaler::new(&dev, &slots).unwrap();
    assert!(s.input().is_none());
    assert!(s.fit(&dev, Some((16, 16))));

    // Red, with a blue top left quarter.
    let data: Vec<u8> = (0..16 * 16)
        .flat_map(|i| {
            let (x, y) = (i % 16, i / 16);
            if x < 8 && y < 8 {
                BLUE
            } else {
                RED
            }
        })
        .collect();
    unsafe {
        ctx.UpdateSubresource(s.input().unwrap(), 0, None, data.as_ptr() as _, 16 * 4, 0);
    }
    s.draw(&ctx, 1);
    let at = |x, y| pixel(&dev, &ctx, &slots[1], (64, 32), (x, y));
    assert_eq!(at(0, 0), BLUE);
    assert_eq!(at(24, 10), BLUE);
    assert_eq!(at(63, 0), RED);
    assert_eq!(at(0, 31), RED);
    assert_eq!(at(63, 31), RED);
    // Only the asked slot is drawn.
    assert_ne!(pixel(&dev, &ctx, &slots[0], (64, 32), (0, 0)), BLUE);
}

#[test]
fn a_picture_of_the_outputs_size_needs_no_pass() {
    let (dev, _ctx) = device();
    let slots = [texture(&dev, 64, 32, false)];
    let mut s = Scaler::new(&dev, &slots).unwrap();
    assert!(!s.fit(&dev, Some((64, 32))));
    assert!(s.input().is_none());
    assert!(s.fit(&dev, Some((64, 16))));
    assert!(s.input().is_some());
    // The sender is gone, or grew to the output's size.
    assert!(!s.fit(&dev, None));
    assert!(s.input().is_none());
}

/// The picture of an output's number (#40), made without the context.
#[test]
fn a_number_becomes_a_texture_of_the_outputs_size() {
    use wb_core::numbers::{BACKGROUND, DIGIT};
    let (dev, ctx) = device();
    let t = wb_service::numbers::texture(&dev, 1, 70, 90).unwrap();
    let at = |x, y| pixel(&dev, &ctx, &t, (70, 90), (x, y));
    assert_eq!(at(0, 0), BACKGROUND);
    assert_eq!(at(35, 45), DIGIT);
    assert_eq!(at(25, 25), DIGIT);
    assert_eq!(at(45, 25), BACKGROUND);
    assert_eq!(at(69, 89), BACKGROUND);
}

/// The frozen picture (#48) is a copy of its own: the slots are cleared and used again below it.
#[test]
fn a_frozen_picture_fades_to_the_live_slot_and_a_shown_blend_can_be_frozen() {
    let (dev, ctx) = device();
    let size = (64, 32);
    let slots = [texture(&dev, 64, 32, false), texture(&dev, 64, 32, false)];
    let fill = |t: &ID3D11Texture2D, bgra: [u8; 4]| {
        let data = bgra.repeat(64 * 32);
        unsafe { ctx.UpdateSubresource(t, 0, None, data.as_ptr() as _, 64 * 4, 0) };
    };
    let f = wb_service::freeze::Fade::new(&dev, &slots).unwrap();
    fill(&slots[0], [200, 100, 0, 255]);
    f.freeze(&ctx, &slots[0]);
    fill(&slots[0], [0, 0, 0, 255]);
    fill(&slots[1], [0, 100, 200, 255]);
    let near = |t: &ID3D11Texture2D, want: [u8; 4]| {
        for at in [(0, 0), (63, 31)] {
            let got = pixel(&dev, &ctx, t, size, at);
            let off = got.iter().zip(want).map(|(a, b)| a.abs_diff(b)).max();
            assert!(off <= Some(1), "{got:?} is not {want:?}");
        }
    };
    near(f.frozen(), [200, 100, 0, 255]);
    f.mix(&ctx, 1, 0.25);
    near(f.blend(), [150, 100, 50, 255]);
    f.mix(&ctx, 1, 0.5);
    near(f.blend(), [100, 100, 100, 255]);
    f.mix(&ctx, 0, 0.5);
    near(f.blend(), [100, 50, 0, 255]);
    f.freeze_blend(&ctx);
    near(f.frozen(), [100, 50, 0, 255]);
    f.mix(&ctx, 1, 0.5);
    near(f.blend(), [50, 75, 100, 255]);
    // The live slot is only read.
    near(&slots[1], [0, 100, 200, 255]);
}
