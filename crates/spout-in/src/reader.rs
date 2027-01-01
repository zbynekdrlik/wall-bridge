//! Reads a sender's shared texture (DX11 legacy shared handle) and detects new pictures by a
//! signature of the whole picture (`look`, #60).

use crate::gate::LockGate;
use crate::look;
use crate::wire::{self, INFO_LEN, Signature, TextureInfo};
use crate::{Crop, Look, PollSteps, SenderSeen};
use std::ffi::CString;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use windows::Win32::Foundation::{CloseHandle, E_FAIL, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D11::*;
#[cfg(feature = "wgpu")]
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::core::{Error, PCSTR, PCWSTR, Result};

/// Reads a whole named file mapping of `len` bytes (0 = the whole mapping).
fn read_mapping(name: &str, len: usize) -> Option<Vec<u8>> {
    let c = CString::new(name).ok()?;
    unsafe {
        let h = OpenFileMappingA(FILE_MAP_READ.0, false, PCSTR(c.as_ptr() as _)).ok()?;
        let view = MapViewOfFile(h, FILE_MAP_READ, 0, 0, len);
        let out = if view.Value.is_null() {
            None
        } else {
            let size = if len > 0 {
                len
            } else {
                let mut mbi = MEMORY_BASIC_INFORMATION::default();
                VirtualQuery(
                    Some(view.Value),
                    &mut mbi,
                    std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
                );
                mbi.RegionSize
            };
            let bytes = std::slice::from_raw_parts(view.Value as *const u8, size).to_vec();
            let _ = UnmapViewOfFile(view);
            Some(bytes)
        };
        let _ = CloseHandle(h);
        out
    }
}

/// Names in Spout's `SpoutSenderNames` list.
pub fn list_senders() -> Vec<String> {
    read_mapping("SpoutSenderNames", 0)
        .map(|b| wire::parse_names(&b))
        .unwrap_or_default()
}

/// The sender's texture info, if it has published one.
pub fn read_info(name: &str) -> Option<TextureInfo> {
    read_mapping(name, INFO_LEN).and_then(|b| wire::parse_info(&b))
}

/// Result of one probe of the sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// Arena held the mutex longer than the probe may wait.
    LockTimeout,
    /// The GPU has not finished looking at the picture yet; ask again shortly.
    Busy,
    /// Same picture as last time.
    Same,
    /// A new picture was copied into the destination.
    New,
}

struct Open {
    handle: u32,
    tex: ID3D11Texture2D,
    mutex: Option<HANDLE>,
    /// `None` when the slice lies wholly outside the picture.
    own: Option<Own>,
}

/// The reader's own copy of what it reads. The look and the copy to `dst` both take this one:
/// Arena can publish the next picture while the GPU still looks (#63).
struct Own {
    tex: ID3D11Texture2D,
    view: ID3D11ShaderResourceView,
    region: Crop,
}

impl Own {
    fn new(device: &ID3D11Device, sender: &D3D11_TEXTURE2D_DESC, region: Crop) -> Result<Own> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: region.width,
            Height: region.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: sender.Format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut tex = None;
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex))? };
        let tex: ID3D11Texture2D = tex.ok_or_else(|| Error::from(E_FAIL))?;
        Ok(Own {
            view: look::view(device, &tex)?,
            tex,
            region,
        })
    }
}

pub struct Reader {
    name: String,
    device: ID3D11Device,
    looker: look::Looker,
    open: Option<Open>,
    /// The slice to read; `None` = the whole picture (#40).
    crop: Option<Crop>,
    /// Of the last new picture.
    prev_sig: Option<Signature>,
    /// A look is queued on the GPU and not read back yet.
    pending: bool,
    /// Bypasses Arena's mutex when it stays unobtainable (an abandoned, kept owner, #20).
    gate: LockGate,
    /// Reads made without the mutex since the last `take_bypassed`.
    bypassed: u64,
    epoch: std::time::Instant,
    /// What the last `poll` spent its time on (#38).
    steps: PollSteps,
    /// When the last look at the texture was asked and answered.
    look: Look,
}

impl Reader {
    pub fn new(device: &ID3D11Device, name: &str, crop: Option<Crop>) -> Result<Reader> {
        Ok(Reader {
            name: name.to_string(),
            device: device.clone(),
            looker: look::Looker::new(device)?,
            open: None,
            crop,
            prev_sig: None,
            pending: false,
            gate: LockGate::default(),
            bypassed: 0,
            epoch: std::time::Instant::now(),
            steps: PollSteps::default(),
            look: Look {
                opening: 0,
                asked: std::time::Instant::now(),
                read: std::time::Instant::now(),
            },
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// What the sender looks like right now (for `SenderWatch::tick`).
    pub fn seen(&self) -> Option<SenderSeen> {
        let i = read_info(&self.name)?;
        Some(SenderSeen {
            handle: i.handle,
            width: i.width,
            height: i.height,
            listed: list_senders().iter().any(|n| n == &self.name),
        })
    }

    /// Opens the shared texture behind `handle` (replacing any open one).
    pub fn open(&mut self, handle: u32) -> Result<()> {
        self.close();
        let mut tex: Option<ID3D11Texture2D> = None;
        unsafe {
            self.device
                .OpenSharedResource(HANDLE(handle as usize as *mut _), &mut tex)?;
        }
        let tex = tex.ok_or_else(|| Error::from(E_FAIL))?;
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut d) };
        let whole = Crop {
            x: 0,
            y: 0,
            width: d.Width,
            height: d.Height,
        };
        let own = self
            .crop
            .unwrap_or(whole)
            .within(d.Width, d.Height)
            .map(|region| Own::new(&self.device, &d, region))
            .transpose()?;
        self.open = Some(Open {
            handle,
            own,
            tex,
            mutex: open_mutex(&self.name),
        });
        self.reset_samples();
        self.gate = LockGate::default();
        Ok(())
    }

    /// Starts reading the open texture afresh without opening it again (#34: every
    /// `OpenSharedResource` costs the texture's size in GPU memory for good): a new mutex
    /// handle, no pending probe, and a resample as the next picture. The lock gate stays: it
    /// describes Arena's mutex, and a bypass in force must not restart its 1 s of timeouts.
    pub fn refresh(&mut self) {
        let name = self.name.clone();
        if let Some(o) = &mut self.open {
            if let Some(m) = o.mutex.take() {
                unsafe {
                    let _ = CloseHandle(m);
                }
            }
            o.mutex = open_mutex(&name);
        }
        self.reset_samples();
    }

    /// Forget the last signature and any readback in flight.
    fn reset_samples(&mut self) {
        self.prev_sig = None;
        self.pending = false;
        // Unique among all readers: a new one replaces this one after a driver reset.
        static OPENINGS: AtomicU64 = AtomicU64::new(1);
        self.look.opening = OPENINGS.fetch_add(1, Ordering::Relaxed);
    }

    pub fn close(&mut self) {
        if let Some(m) = self.open.take().and_then(|o| o.mutex) {
            unsafe {
                let _ = CloseHandle(m);
            }
        }
    }

    /// Handle of the open texture.
    pub fn open_handle(&self) -> Option<u32> {
        self.open.as_ref().map(|o| o.handle)
    }

    /// The size and the format of what is read: of `dst`, when it shall get all of it.
    #[cfg(feature = "wgpu")]
    pub(crate) fn kind(&self) -> Option<(u32, u32, DXGI_FORMAT)> {
        let (width, height) = self.size()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { self.open.as_ref()?.tex.GetDesc(&mut desc) };
        Some((width, height, desc.Format))
    }

    /// Size of what is read: the slice as far as it lies in the open texture, or all of it.
    pub fn size(&self) -> Option<(u32, u32)> {
        let own = self.open.as_ref()?.own.as_ref()?;
        Some((own.region.width, own.region.height))
    }

    /// Probes the sender once and never blocks on the GPU: it queues a copy of the picture and a
    /// look at that copy, and reads the look back only when the GPU is done (`Busy` until then).
    /// Waits for Arena's mutex at most `max_wait_ms`. On a new picture, `dst()` names the texture
    /// that gets the very picture that was looked at; one larger than `dst` is cropped top-left.
    /// A slice that lies wholly outside the picture never gives a new one: `size` is `None`.
    pub fn poll(
        &mut self,
        ctx: &ID3D11DeviceContext,
        max_wait_ms: u32,
        dst: impl FnOnce() -> ID3D11Texture2D,
    ) -> Result<Probe> {
        let mut steps = PollSteps::default();
        let r = self.poll_steps(ctx, max_wait_ms, dst, || Ok(true), &mut steps);
        self.steps = steps;
        r
    }

    /// Like `poll`, but the sender cannot write before `copied` comes back: it waits until the card
    /// has made the copy. Without that the sender gets the mutex while the copy is only queued, and
    /// when the card is late, half of its next picture is in it. `false` gives the copy up.
    #[cfg(feature = "wgpu")]
    pub(crate) fn poll_whole(
        &mut self,
        ctx: &ID3D11DeviceContext,
        max_wait_ms: u32,
        dst: impl FnOnce() -> ID3D11Texture2D,
        copied: impl FnOnce() -> Result<bool>,
    ) -> Result<Probe> {
        self.poll_steps(ctx, max_wait_ms, dst, copied, &mut PollSteps::default())
    }

    /// Where the last `poll` spent its time (#38).
    pub fn last_steps(&self) -> PollSteps {
        self.steps
    }

    /// The look that the last `Same` or `New` of `poll` describes: it can have been asked before
    /// that call, even before the last vblank, when the GPU answered late (#33).
    pub fn last_look(&self) -> Look {
        self.look
    }

    fn poll_steps(
        &mut self,
        ctx: &ID3D11DeviceContext,
        max_wait_ms: u32,
        dst: impl FnOnce() -> ID3D11Texture2D,
        copied: impl FnOnce() -> Result<bool>,
        steps: &mut PollSteps,
    ) -> Result<Probe> {
        let Some(o) = &self.open else {
            return Ok(Probe::Same);
        };
        let Some(own) = &o.own else {
            return Ok(Probe::Same);
        };
        let now = self.epoch.elapsed().as_millis() as u64;
        let gate = &mut self.gate;
        let bypassed = &mut self.bypassed;
        // Some(true) = locked (release after), Some(false) = go on without the mutex,
        // None = timed out, try again later.
        let mut lock = |m: Option<HANDLE>| -> Option<bool> {
            let Some(m) = m else {
                return Some(false);
            };
            let r = unsafe { WaitForSingleObject(m, gate.wait_ms(max_wait_ms, now)) };
            if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
                gate.on_locked();
                return Some(true);
            }
            gate.on_timeout(now);
            if gate.bypass(now) {
                *bypassed += 1;
                Some(false)
            } else {
                None
            }
        };
        let unlock = |m: Option<HANDLE>, held: bool| {
            if let (Some(m), true) = (m, held) {
                unsafe {
                    let _ = ReleaseMutex(m);
                }
            }
        };

        if !self.pending {
            let t = Instant::now();
            let got = lock(o.mutex);
            steps.lock_us += t.elapsed().as_micros() as u64;
            let Some(held) = got else {
                return Ok(Probe::LockTimeout);
            };
            let t = Instant::now();
            self.look.asked = t;
            copy(ctx, &own.tex, &o.tex, own.region);
            self.looker
                .ask(ctx, &own.view, (own.region.width, own.region.height));
            let flush_t = Instant::now();
            steps.ask_us += flush_t.duration_since(t).as_micros() as u64;
            unsafe { ctx.Flush() };
            steps.ask_flush_us += flush_t.elapsed().as_micros() as u64;
            let copied = copied();
            unlock(o.mutex, held);
            self.pending = copied?;
            if !self.pending {
                return Ok(Probe::Busy);
            }
        }

        let t = Instant::now();
        let answer = self.looker.answer(ctx);
        steps.map_us += t.elapsed().as_micros() as u64;
        let sig = match answer {
            Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => return Ok(Probe::Busy),
            r => {
                self.pending = false;
                r?
            }
        };
        self.look.read = Instant::now();
        if self.prev_sig == Some(sig) {
            return Ok(Probe::Same);
        }

        let dst = dst();
        let t = Instant::now();
        let whole = Crop {
            x: 0,
            y: 0,
            ..own.region
        };
        copy(ctx, &dst, &own.tex, whole);
        let flush_t = Instant::now();
        steps.copy_us += flush_t.duration_since(t).as_micros() as u64;
        unsafe { ctx.Flush() };
        steps.copy_flush_us += flush_t.elapsed().as_micros() as u64;
        self.prev_sig = Some(sig);
        Ok(Probe::New)
    }

    /// Reads made without Arena's mutex since the last call (a stuck mutex, #20).
    pub fn take_bypassed(&mut self) -> u64 {
        std::mem::take(&mut self.bypassed)
    }

    /// What the last new picture showed (black, one colour, image).
    pub fn last_content(&self) -> wire::Content {
        self.prev_sig
            .map_or(wire::Content::Unknown, |s| s.content())
    }
}

/// Queues a copy of `region` of `src` to the top left of `dst`, as much as fits.
fn copy(ctx: &ID3D11DeviceContext, dst: &ID3D11Texture2D, src: &ID3D11Texture2D, region: Crop) {
    let mut d = D3D11_TEXTURE2D_DESC::default();
    unsafe { dst.GetDesc(&mut d) };
    let b = D3D11_BOX {
        left: region.x,
        top: region.y,
        front: 0,
        right: region.x + region.width.min(d.Width),
        bottom: region.y + region.height.min(d.Height),
        back: 1,
    };
    unsafe { ctx.CopySubresourceRegion(dst, 0, 0, 0, 0, src, 0, Some(&b)) };
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.close();
    }
}

/// Arena's `<sender>_SpoutAccessMutex`, if it has one.
fn open_mutex(name: &str) -> Option<HANDLE> {
    let mutex_name: Vec<u16> = format!("{name}_SpoutAccessMutex")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        OpenMutexW(
            SYNCHRONIZATION_SYNCHRONIZE,
            false,
            PCWSTR(mutex_name.as_ptr()),
        )
    }
    .ok()
}
