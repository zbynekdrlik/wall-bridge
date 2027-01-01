//! A sender of Spout inside the test.
#![allow(dead_code)] // each test program uses a part of it

use spout_in::wire::{INFO_LEN, NAME_SLOT};
use std::ffi::CString;
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HMODULE, INVALID_HANDLE_VALUE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIResource;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::core::{BOOL, Interface, PCSTR, PCWSTR};

/// The software card that every Windows has.
pub fn device() -> (ID3D11Device, ID3D11DeviceContext) {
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

pub fn texture(dev: &ID3D11Device, w: u32, h: u32, shared: bool) -> ID3D11Texture2D {
    texture_of(dev, w, h, shared, DXGI_FORMAT_B8G8R8A8_UNORM)
}

fn texture_of(
    dev: &ID3D11Device,
    w: u32,
    h: u32,
    shared: bool,
    format: DXGI_FORMAT,
) -> ID3D11Texture2D {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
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

pub fn fill(ctx: &ID3D11DeviceContext, tex: &ID3D11Texture2D, w: u32, h: u32, v: u8) {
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

/// The turn of one test. Each test can be a program of its own, so it is a lock of the system, and the
/// same one that the tests of vstack's `spout-out` take.
struct Turn(HANDLE);

fn alone() -> Turn {
    let lock = mutex("spout-out one test at a time");
    let got = unsafe { WaitForSingleObject(lock, 300_000) };
    assert!(got == WAIT_OBJECT_0 || got == WAIT_ABANDONED, "{got:?}");
    let turn = Turn(lock);
    let there = spout_in::list_senders();
    assert!(
        there.is_empty(),
        "somebody sends over Spout here: {there:?}"
    );
    turn
}

impl Drop for Turn {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

fn mutex(name: &str) -> HANDLE {
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())).unwrap() }
}

/// It is gone for everybody when it is dropped.
pub struct TestSender {
    _info: Mapping,
    _names: Mapping,
    mutex: HANDLE,
    pub tex: ID3D11Texture2D,
    pub handle: u32,
    /// Last: given back when the mappings are gone.
    _turn: Turn,
}

pub fn sender(dev: &ID3D11Device, name: &str, w: u32, h: u32) -> TestSender {
    sender_of(dev, name, w, h, DXGI_FORMAT_B8G8R8A8_UNORM)
}

pub fn sender_of(
    dev: &ID3D11Device,
    name: &str,
    w: u32,
    h: u32,
    format: DXGI_FORMAT,
) -> TestSender {
    let tex = texture_of(dev, w, h, true, format);
    let res: IDXGIResource = tex.cast().unwrap();
    let handle = unsafe { res.GetSharedHandle().unwrap() }.0 as usize as u32;
    let entry = [handle, w, h, format.0 as u32];
    TestSender::new(name, entry, tex)
}

impl TestSender {
    /// `entry` is what it says about its picture `tex`: handle, width, height, format.
    pub fn new(name: &str, entry: [u32; 4], tex: ID3D11Texture2D) -> TestSender {
        let turn = alone();
        let mut info = vec![0u8; INFO_LEN];
        for (to, number) in info.chunks_mut(4).zip(entry) {
            to.copy_from_slice(&number.to_le_bytes());
        }
        let mut names = vec![0u8; NAME_SLOT * 4];
        names[..name.len()].copy_from_slice(name.as_bytes());
        TestSender {
            _info: mapping(name, &info),
            _names: mapping("SpoutSenderNames", &names),
            mutex: mutex(&format!("{name}_SpoutAccessMutex")),
            tex,
            handle: entry[0],
            _turn: turn,
        }
    }

    /// Does `work` as the library of Spout writes a picture: nobody else reads meanwhile, and the
    /// card has finished it before the next one may.
    pub fn write(&self, dev: &ID3D11Device, ctx: &ID3D11DeviceContext, work: impl FnOnce()) {
        let asked = D3D11_QUERY_DESC {
            Query: D3D11_QUERY_EVENT,
            MiscFlags: 0,
        };
        let mut done = None;
        unsafe {
            dev.CreateQuery(&asked, Some(&mut done)).unwrap();
            let done = done.unwrap();
            let got = WaitForSingleObject(self.mutex, 10_000);
            assert_eq!(got, WAIT_OBJECT_0);
            work();
            ctx.End(&done);
            let mut is_done = BOOL(0);
            while !is_done.as_bool() {
                let to = Some((&raw mut is_done).cast());
                ctx.GetData(&done, to, size_of::<BOOL>() as u32, 0).unwrap();
                std::thread::yield_now();
            }
            ReleaseMutex(self.mutex).unwrap();
        }
    }
}

impl Drop for TestSender {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.mutex);
        }
    }
}
