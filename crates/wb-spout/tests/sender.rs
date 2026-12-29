//! Runs on Windows (CI windows-latest, WARP device): an in-process Spout sender built from the
//! same shared-memory layout Arena publishes, read back through `Reader`.
//! Never run the whole file on a PC with a live Spout sender: `sender()` overwrites the real
//! `SpoutSenderNames` list. The tests that never call `sender()` publish nothing and are safe
//! there, one by one (`--exact`), like `a_slice_is_read_alone`.
#![cfg(windows)]

use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};
use wb_core::preset::Crop;
use wb_core::spout_wire::{Content, INFO_LEN, NAME_SLOT};
use wb_spout::{list_senders, Probe, Reader};
use windows::core::{Interface, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, INVALID_HANDLE_VALUE};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIResource;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::CreateMutexW;

fn device() -> (ID3D11Device, ID3D11DeviceContext) {
    let mut d = None;
    let mut c = None;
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

fn texture(dev: &ID3D11Device, w: u32, h: u32, shared: bool) -> ID3D11Texture2D {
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
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: if shared {
            D3D11_RESOURCE_MISC_SHARED.0 as u32
        } else {
            0
        },
    };
    let mut t = None;
    unsafe { dev.CreateTexture2D(&desc, None, Some(&mut t)).unwrap() };
    t.unwrap()
}

fn fill(ctx: &ID3D11DeviceContext, tex: &ID3D11Texture2D, w: u32, h: u32, v: u8) {
    let data = vec![v; (w * h * 4) as usize];
    unsafe { ctx.UpdateSubresource(tex, 0, None, data.as_ptr() as _, w * 4, 0) };
    unsafe { ctx.Flush() };
}

/// A named mapping kept alive for the test; filled with `bytes`.
struct Mapping(HANDLE);

fn mapping(name: &str, bytes: &[u8]) -> Mapping {
    let c = CString::new(name).unwrap();
    unsafe {
        let h = CreateFileMappingA(
            INVALID_HANDLE_VALUE,
            None,
            PAGE_READWRITE,
            0,
            bytes.len() as u32,
            PCSTR(c.as_ptr() as _),
        )
        .unwrap();
        let v = MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, bytes.len());
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), v.Value as *mut u8, bytes.len());
        let _ = UnmapViewOfFile(v);
        Mapping(h)
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// The list of senders is one for the whole session: two tests at once would overwrite it.
static LIST: Mutex<()> = Mutex::new(());

struct TestSender {
    _info: Mapping,
    _names: Mapping,
    _mutex: HANDLE,
    tex: ID3D11Texture2D,
    handle: u32,
    /// Last: given back when the mappings are gone.
    _list: MutexGuard<'static, ()>,
}

fn sender(dev: &ID3D11Device, name: &str, w: u32, h: u32) -> TestSender {
    let list = LIST.lock().unwrap_or_else(|e| e.into_inner());
    let tex = texture(dev, w, h, true);
    let res: IDXGIResource = tex.cast().unwrap();
    let handle = unsafe { res.GetSharedHandle().unwrap() }.0 as usize as u32;
    let mut info = vec![0u8; INFO_LEN];
    info[0..4].copy_from_slice(&handle.to_le_bytes());
    info[4..8].copy_from_slice(&w.to_le_bytes());
    info[8..12].copy_from_slice(&h.to_le_bytes());
    info[12..16].copy_from_slice(&87u32.to_le_bytes());
    let mut names = vec![0u8; NAME_SLOT * 4];
    names[..name.len()].copy_from_slice(name.as_bytes());
    let mutex_name: Vec<u16> = format!("{name}_SpoutAccessMutex")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mutex = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())).unwrap() };
    TestSender {
        _list: list,
        _info: mapping(name, &info),
        _names: mapping("SpoutSenderNames", &names),
        _mutex: mutex,
        tex,
        handle,
    }
}

/// Polls until the probe is no longer `Busy` (the GPU finished the look).
fn poll(r: &mut Reader, ctx: &ID3D11DeviceContext, dst: &ID3D11Texture2D) -> Probe {
    for _ in 0..10_000 {
        match r.poll(ctx, 2, || dst.clone()).unwrap() {
            Probe::Busy => std::thread::sleep(std::time::Duration::from_micros(100)),
            p => return p,
        }
    }
    panic!("probe stayed busy");
}

#[test]
fn reads_new_and_same_pictures() {
    let (dev, ctx) = device();
    let s = sender(&dev, "wb-test-a", 640, 360);
    assert!(list_senders().contains(&"wb-test-a".to_string()));
    let mut r = Reader::new(&dev, "wb-test-a", None).unwrap();
    let seen = r.seen().unwrap();
    assert_eq!(seen.handle, s.handle);
    assert!(seen.listed);
    r.open(seen.handle).unwrap();
    let dst = texture(&dev, 640, 360, false);
    fill(&ctx, &s.tex, 640, 360, 10);
    assert_eq!(poll(&mut r, &ctx, &dst), Probe::New);
    assert_eq!(poll(&mut r, &ctx, &dst), Probe::Same);
    fill(&ctx, &s.tex, 640, 360, 200);
    assert_eq!(poll(&mut r, &ctx, &dst), Probe::New);
}

#[test]
fn size_mismatch_reported() {
    let (dev, ctx) = device();
    let s = sender(&dev, "wb-test-b", 3840, 540);
    let mut r = Reader::new(&dev, "wb-test-b", None).unwrap();
    let seen = r.seen().unwrap();
    assert_eq!((seen.width, seen.height), (3840, 540));
    r.open(s.handle).unwrap();
    assert_eq!(r.size(), Some((3840, 540)));
    let dst = texture(&dev, 7680, 1080, false);
    fill(&ctx, &s.tex, 3840, 540, 77);
    assert_eq!(poll(&mut r, &ctx, &dst), Probe::New);
}

#[test]
fn missing_sender_is_not_seen() {
    let (dev, _ctx) = device();
    let r = Reader::new(&dev, "wb-test-nobody", None).unwrap();
    assert!(r.seen().is_none());
}

/// Fills one rectangle of the texture with `v`.
fn fill_rect(ctx: &ID3D11DeviceContext, tex: &ID3D11Texture2D, c: Crop, v: u8) {
    let data = vec![v; (c.width * c.height * 4) as usize];
    let b = D3D11_BOX {
        left: c.x,
        top: c.y,
        front: 0,
        right: c.x + c.width,
        bottom: c.y + c.height,
        back: 1,
    };
    unsafe {
        ctx.UpdateSubresource(tex, 0, Some(&b), data.as_ptr() as _, c.width * 4, 0);
        ctx.Flush();
    }
}

/// The blue value of every pixel.
fn pixels(
    dev: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    t: &ID3D11Texture2D,
    w: u32,
    h: u32,
) -> Vec<u8> {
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
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut stage = None;
    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
    let mut out = vec![];
    unsafe {
        dev.CreateTexture2D(&desc, None, Some(&mut stage)).unwrap();
        let stage = stage.unwrap();
        ctx.CopyResource(&stage, t);
        ctx.Map(&stage, 0, D3D11_MAP_READ, 0, Some(&mut m)).unwrap();
        for y in 0..h {
            let row = (m.pData as *const u8).add((y * m.RowPitch) as usize);
            out.extend((0..w).map(|x| *row.add(x as usize * 4)));
        }
        ctx.Unmap(&stage, 0);
    }
    out
}

#[test]
fn a_slice_is_read_alone() {
    let (dev, ctx) = device();
    let quarter = |x, y| Crop {
        x,
        y,
        width: 320,
        height: 180,
    };
    // Four pictures in one texture; the slice is the bottom right one.
    let tex = texture(&dev, 640, 360, true);
    fill(&ctx, &tex, 640, 360, 10);
    fill_rect(&ctx, &tex, quarter(320, 180), 200);
    let res: IDXGIResource = tex.cast().unwrap();
    let handle = unsafe { res.GetSharedHandle().unwrap() }.0 as usize as u32;
    let mut r = Reader::new(&dev, "wb-test-slice", Some(quarter(320, 180))).unwrap();
    r.open(handle).unwrap();
    assert_eq!(r.size(), Some((320, 180)));
    let dst = texture(&dev, 320, 180, false);
    assert_eq!(poll(&mut r, &ctx, &dst), Probe::New);
    assert!(pixels(&dev, &ctx, &dst, 320, 180).iter().all(|&v| v == 200));

    // A change in a neighbour is no new picture here; a change in the slice is.
    fill_rect(&ctx, &tex, quarter(0, 180), 90);
    assert_eq!(poll(&mut r, &ctx, &dst), Probe::Same);
    fill_rect(&ctx, &tex, quarter(320, 180), 55);
    assert_eq!(poll(&mut r, &ctx, &dst), Probe::New);
    assert!(pixels(&dev, &ctx, &dst, 320, 180).iter().all(|&v| v == 55));

    // A slice outside the picture has no size and never gives a picture.
    let mut off = Reader::new(&dev, "wb-test-slice", Some(quarter(640, 0))).unwrap();
    off.open(handle).unwrap();
    assert_eq!(off.size(), None);
    assert_eq!(poll(&mut off, &ctx, &dst), Probe::Same);
}

/// The instants behind `/api/arrivals` (#33).
#[test]
fn a_look_tells_when_it_was_asked_and_answered() {
    let (dev, ctx) = device();
    let tex = texture(&dev, 640, 360, true);
    let res: IDXGIResource = tex.cast().unwrap();
    let handle = unsafe { res.GetSharedHandle() }.unwrap().0 as usize as u32;
    let dst = texture(&dev, 640, 360, false);
    let mut r = Reader::new(&dev, "wb-test-look", None).unwrap();
    r.open(handle).unwrap();
    fill(&ctx, &tex, 640, 360, 10);
    let before = std::time::Instant::now();
    // The answer is there only in the call that returns it, not when the copy was queued.
    let answered = loop {
        let call = std::time::Instant::now();
        match r.poll(&ctx, 2, || dst.clone()).unwrap() {
            Probe::Busy => std::thread::sleep(std::time::Duration::from_millis(1)),
            p => {
                assert_eq!(p, Probe::New);
                break call;
            }
        }
    };
    let first = r.last_look();
    assert!(before <= first.asked && first.asked <= first.read);
    assert!(answered <= first.read);
    assert!(first.read <= std::time::Instant::now());
    assert_eq!(poll(&mut r, &ctx, &dst), Probe::Same);
    let second = r.last_look();
    assert_eq!(second.opening, first.opening);
    assert!(second.asked >= first.read);
    // Read afresh, or by another reader: not comparable.
    r.refresh();
    assert_eq!(poll(&mut r, &ctx, &dst), Probe::New);
    let third = r.last_look();
    assert_ne!(third.opening, first.opening);
    let mut other = Reader::new(&dev, "wb-test-look", None).unwrap();
    other.open(handle).unwrap();
    assert_eq!(poll(&mut other, &ctx, &dst), Probe::New);
    assert_ne!(other.last_look().opening, third.opening);
}

/// Arena can publish the next picture while the GPU still looks at the last one.
#[test]
fn a_picture_published_during_a_look_is_neither_lost_nor_doubled() {
    let (dev, ctx) = device();
    let (w, h) = (640, 360);
    let tex = texture(&dev, w, h, true);
    let res: IDXGIResource = tex.cast().unwrap();
    let handle = unsafe { res.GetSharedHandle() }.unwrap().0 as usize as u32;
    let dst = texture(&dev, w, h, false);
    let mut r = Reader::new(&dev, "wb-test-race", None).unwrap();
    r.open(handle).unwrap();
    fill(&ctx, &tex, w, h, 10);
    // `dst` is asked for once the look at 10 is answered, before the picture is copied there.
    let first = loop {
        let publish = || {
            fill(&ctx, &tex, w, h, 200);
            dst.clone()
        };
        match r.poll(&ctx, 2, publish).unwrap() {
            Probe::Busy => std::thread::sleep(std::time::Duration::from_micros(100)),
            p => break p,
        }
    };
    assert_eq!(first, Probe::New);
    assert_eq!(r.last_content(), Content::Black);
    assert!(pixels(&dev, &ctx, &dst, w, h).iter().all(|&v| v == 10));
    assert_eq!(poll(&mut r, &ctx, &dst), Probe::New);
    assert_eq!(r.last_content(), Content::Solid);
    assert!(pixels(&dev, &ctx, &dst, w, h).iter().all(|&v| v == 200));
    assert_eq!(poll(&mut r, &ctx, &dst), Probe::Same);
}

#[test]
fn one_changed_pixel_anywhere_is_a_new_picture() {
    // No multiple of a shader group, and the wall's own size.
    one_changed_pixel(642, 361, 60);
    one_changed_pixel(7680, 1080, 12);
}

fn one_changed_pixel(w: u32, h: u32, all_over: u32) {
    let (dev, ctx) = device();
    let tex = texture(&dev, w, h, true);
    let res: IDXGIResource = tex.cast().unwrap();
    let handle = unsafe { res.GetSharedHandle() }.unwrap().0 as usize as u32;
    let dst = texture(&dev, w, h, false);
    let mut r = Reader::new(&dev, "wb-test-small", None).unwrap();
    r.open(handle).unwrap();
    fill(&ctx, &tex, w, h, 100);
    assert_eq!(poll(&mut r, &ctx, &dst), Probe::New);
    // One pixel: in every corner, side by side, and all over the picture.
    let mut spots = vec![(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)];
    spots.extend((0..16).map(|i| (100 + i % 4, 60 + i / 4)));
    spots.extend((0..all_over).map(|i| (i * 997 % w, i * 61 % h)));
    for (x, y) in spots {
        let spot = Crop {
            x,
            y,
            width: 1,
            height: 1,
        };
        // One step of brightness is enough, there and back.
        for v in [101, 100] {
            fill_rect(&ctx, &tex, spot, v);
            assert_eq!(poll(&mut r, &ctx, &dst), Probe::New, "({x},{y}) to {v}");
            assert_eq!(poll(&mut r, &ctx, &dst), Probe::Same, "({x},{y}) at {v}");
        }
    }
}

/// The same pixels, two of them in each other's place.
#[test]
fn two_swapped_pixels_are_a_new_picture() {
    let (dev, ctx) = device();
    let tex = texture(&dev, 640, 360, true);
    let res: IDXGIResource = tex.cast().unwrap();
    let handle = unsafe { res.GetSharedHandle() }.unwrap().0 as usize as u32;
    let dst = texture(&dev, 640, 360, false);
    let mut r = Reader::new(&dev, "wb-test-swap", None).unwrap();
    r.open(handle).unwrap();
    fill(&ctx, &tex, 640, 360, 100);
    let at = |(x, y)| Crop {
        x,
        y,
        width: 1,
        height: 1,
    };
    // Neighbours, one thread and one group apart, and across the picture.
    for (a, b) in [
        ((0, 0), (1, 0)),
        ((3, 5), (11, 5)),
        ((20, 20), (84, 20)),
        ((20, 20), (20, 84)),
        ((0, 0), (639, 359)),
    ] {
        for (va, vb) in [(10, 250), (250, 10)] {
            fill_rect(&ctx, &tex, at(a), va);
            fill_rect(&ctx, &tex, at(b), vb);
            assert_eq!(poll(&mut r, &ctx, &dst), Probe::New, "{a:?} {b:?} {va}");
            assert_eq!(poll(&mut r, &ctx, &dst), Probe::Same, "{a:?} {b:?} {va}");
        }
    }
}

#[test]
fn a_shape_that_only_moves_is_a_new_picture() {
    let (dev, ctx) = device();
    let tex = texture(&dev, 640, 360, true);
    let res: IDXGIResource = tex.cast().unwrap();
    let handle = unsafe { res.GetSharedHandle() }.unwrap().0 as usize as u32;
    let dst = texture(&dev, 640, 360, false);
    let mut r = Reader::new(&dev, "wb-test-move", None).unwrap();
    r.open(handle).unwrap();
    // The same colours in the same amount at every step: only the place tells.
    for x in 0..40 {
        fill(&ctx, &tex, 640, 360, 0);
        fill_rect(
            &ctx,
            &tex,
            Crop {
                x: 300 + x,
                y: 200,
                width: 16,
                height: 16,
            },
            255,
        );
        assert_eq!(poll(&mut r, &ctx, &dst), Probe::New, "step {x}");
    }
}

/// What the holds in the log and the freeze after a crash go by (#15, #48).
#[test]
fn a_look_tells_black_and_one_colour_from_an_image() {
    let (dev, ctx) = device();
    let tex = texture(&dev, 640, 360, true);
    let res: IDXGIResource = tex.cast().unwrap();
    let handle = unsafe { res.GetSharedHandle() }.unwrap().0 as usize as u32;
    let dst = texture(&dev, 640, 360, false);
    let mut r = Reader::new(&dev, "wb-test-content", None).unwrap();
    assert_eq!(r.last_content(), Content::Unknown);
    r.open(handle).unwrap();
    let mut shows = |bgra: [u8; 4]| {
        let half = bgra.repeat(640 * 180);
        for top in [0, 180] {
            let b = D3D11_BOX {
                left: 0,
                top,
                front: 0,
                right: 640,
                bottom: top + 180,
                back: 1,
            };
            // The upper half stays grey 100 for the pictures of two colours.
            if top == 180 || bgra[3] == 255 {
                unsafe { ctx.UpdateSubresource(&tex, 0, Some(&b), half.as_ptr() as _, 640 * 4, 0) };
            }
        }
        unsafe { ctx.Flush() };
        assert_eq!(poll(&mut r, &ctx, &dst), Probe::New, "{bgra:?}");
        r.last_content()
    };
    assert_eq!(shows([16, 16, 16, 255]), Content::Black);
    // One channel above black, each in turn.
    assert_eq!(shows([17, 0, 0, 255]), Content::Solid);
    assert_eq!(shows([0, 17, 0, 255]), Content::Solid);
    assert_eq!(shows([0, 0, 17, 255]), Content::Solid);
    assert_eq!(shows([100, 100, 100, 255]), Content::Solid);
    // One channel differs in the lower half, down and up.
    for c in 0..3 {
        for v in [95, 105] {
            let mut bgra = [100, 100, 100, 0];
            bgra[c] = v;
            assert_eq!(shows(bgra), Content::Image, "channel {c} at {v}");
        }
    }
}
