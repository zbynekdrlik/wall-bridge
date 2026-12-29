//! Spout receiver: reads Arena's shared texture (DX11 legacy shared handle) and detects
//! new pictures by a signature of the whole picture (`look`, #60).
#![cfg(windows)]

pub mod look;
pub mod shader;

use std::ffi::CString;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use wb_core::arrivals::Look;
use wb_core::miss_diag::PollSteps;
use wb_core::preset::Crop;
use wb_core::sender::SenderSeen;
use wb_core::spout_lock::LockGate;
use wb_core::spout_wire::{self, Signature, TextureInfo, INFO_LEN};
use windows::core::{Error, Result, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, E_FAIL, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;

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
        .map(|b| spout_wire::parse_names(&b))
        .unwrap_or_default()
}

/// The sender's texture info, if it has published one.
pub fn read_info(name: &str) -> Option<TextureInfo> {
    read_mapping(name, INFO_LEN).and_then(|b| spout_wire::parse_info(&b))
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
    view: ID3D11ShaderResourceView,
    width: u32,
    height: u32,
    mutex: Option<HANDLE>,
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
        self.open = Some(Open {
            handle,
            view: look::view(&self.device, &tex)?,
            tex,
            width: d.Width,
            height: d.Height,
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
        if let Some(o) = self.open.take() {
            if let Some(m) = o.mutex {
                unsafe {
                    let _ = CloseHandle(m);
                }
            }
        }
    }

    /// Handle of the open texture.
    pub fn open_handle(&self) -> Option<u32> {
        self.open.as_ref().map(|o| o.handle)
    }

    /// Size of what is read: the slice as far as it lies in the open texture, or all of it.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.region().map(|r| (r.width, r.height))
    }

    fn region(&self) -> Option<Crop> {
        let o = self.open.as_ref()?;
        let whole = Crop {
            x: 0,
            y: 0,
            width: o.width,
            height: o.height,
        };
        self.crop.unwrap_or(whole).within(o.width, o.height)
    }

    /// Probes the sender once and never blocks on the GPU: it queues a look at
    /// the picture and reads it back only when the GPU is done (`Busy` until then). Waits for Arena's
    /// mutex at most `max_wait_ms`. On a new picture, `dst()` names the texture to copy it
    /// into (while Arena's mutex is held); a picture larger than `dst` is cropped top-left.
    /// A slice that lies wholly outside the picture never gives a new one: `size` is `None`.
    pub fn poll(
        &mut self,
        ctx: &ID3D11DeviceContext,
        max_wait_ms: u32,
        dst: impl FnOnce() -> ID3D11Texture2D,
    ) -> Result<Probe> {
        let mut steps = PollSteps::default();
        let r = self.poll_steps(ctx, max_wait_ms, dst, &mut steps);
        self.steps = steps;
        r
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
        steps: &mut PollSteps,
    ) -> Result<Probe> {
        let (Some(region), Some(o)) = (self.region(), &self.open) else {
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
            self.looker.ask(ctx, &o.view, region);
            let flush_t = Instant::now();
            steps.ask_us += flush_t.duration_since(t).as_micros() as u64;
            unsafe { ctx.Flush() };
            steps.ask_flush_us += flush_t.elapsed().as_micros() as u64;
            unlock(o.mutex, held);
            self.pending = true;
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

        let t = Instant::now();
        let got = lock(o.mutex);
        steps.lock_us += t.elapsed().as_micros() as u64;
        let Some(held) = got else {
            // prev_sig stays: the next probe sees the change again.
            return Ok(Probe::LockTimeout);
        };
        let dst = dst();
        let t = Instant::now();
        unsafe {
            let mut dd = D3D11_TEXTURE2D_DESC::default();
            dst.GetDesc(&mut dd);
            if (dd.Width, dd.Height) == (o.width, o.height)
                && (region.width, region.height) == (o.width, o.height)
            {
                ctx.CopyResource(&dst, &o.tex);
            } else {
                let b = D3D11_BOX {
                    left: region.x,
                    top: region.y,
                    front: 0,
                    right: region.x + region.width.min(dd.Width),
                    bottom: region.y + region.height.min(dd.Height),
                    back: 1,
                };
                ctx.CopySubresourceRegion(&dst, 0, 0, 0, 0, &o.tex, 0, Some(&b));
            }
        }
        let flush_t = Instant::now();
        steps.copy_us += flush_t.duration_since(t).as_micros() as u64;
        unsafe { ctx.Flush() };
        steps.copy_flush_us += flush_t.elapsed().as_micros() as u64;
        unlock(o.mutex, held);
        self.prev_sig = Some(sig);
        Ok(Probe::New)
    }

    /// Reads made without Arena's mutex since the last call (a stuck mutex, #20).
    pub fn take_bypassed(&mut self) -> u64 {
        std::mem::take(&mut self.bypassed)
    }

    /// What the last new picture showed (black, one colour, image).
    pub fn last_content(&self) -> spout_wire::Content {
        self.prev_sig
            .map_or(spout_wire::Content::Unknown, |s| s.content())
    }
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
