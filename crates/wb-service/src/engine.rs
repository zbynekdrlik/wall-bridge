//! The loop of one output: Spout → pacing → Display.Core scanout, on the display's vblanks.
//! `supervisor` runs one for each output of the active preset (#40).
//!
//! Recovery without a process restart:
//! - the display target is lost or cannot be opened → retry with back-off, status `failed`;
//! - the sender's handle changes (Arena restart) → re-open, the last picture stays meanwhile;
//! - the graphics driver resets → new D3D11 device, then the display and the sender again;
//! - the sender disappears → hold the last picture, status `degraded`; after an Arena crash until
//!   the new Arena plays (`freeze`, #48).

use crate::api::{Shared, SharedArrivals, SharedWindows};
use crate::freeze::{self, Board};
use crate::numbers::{Numbers, OnOutput};
use crate::pass;
use crate::scaler::Scaler;
use crate::taken::Taken;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tracing::{debug, error, info, warn};
use wb_core::arrivals::Looks;
use wb_core::config::Config;
use wb_core::freeze::Step as FreezeStep;
use wb_core::miss_diag::{join_labels, Miss, ReportTime, SlowPoll, SLOW_POLL_US};
use wb_core::numbers::Step;
use wb_core::pacing::{Pacer, Show};
use wb_core::plan::OutputPlan;
use wb_core::preset::MAX_OUTPUTS;
use wb_core::region_watch::{
    break_chain, clamp_region, FailAction, FailStreak, GapWatch, MonoMs, RegionWatch, StageRing,
    MAP_FAIL_LIMIT, STAGES,
};
use wb_core::sender::{SenderAction, SenderWatch};
use wb_core::slow_show::{SlowShowRing, SLOW_SHOW_RING_LEN};
use wb_core::spout_wire::Content;
use wb_core::status::{specialized_from_targets, DisplayState, WindowReport};
use wb_core::timefmt::hms_utc;
use wb_core::vblank::{missed_between, percentiles_ms};
use wb_core::window_log::{WindowRecord, WindowSpan};
use wb_scanout::Scanout;
use wb_spout::{Probe, Reader};
use windows::core::{Interface, Result};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Media::timeBeginPeriod;

/// Back-off between attempts to open the display target.
const REOPEN_BACKOFF_S: [u64; 4] = [1, 2, 5, 10];
/// Reporting window.
const WINDOW_S: u64 = 10;
/// Sleep between sender probes when the picture did not change.
const PROBE_SLEEP_US: u64 = 800;
/// Sleep while the GPU is still looking at the picture.
const BUSY_SLEEP_US: u64 = 200;

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// D3D11 device on the NVIDIA adapter that drives the wall (as the MVP), else the default one.
fn create_device() -> Result<(ID3D11Device, ID3D11DeviceContext, String)> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };
    let mut chosen: Option<(IDXGIAdapter1, String)> = None;
    let mut i = 0;
    while let Ok(ad) = unsafe { factory.EnumAdapters1(i) } {
        let d = unsafe { ad.GetDesc1()? };
        let name = String::from_utf16_lossy(&d.Description)
            .trim_end_matches('\0')
            .to_string();
        debug!(adapter = i, name = %name, "dxgi adapter");
        if chosen.is_none() && name.contains("NVIDIA") {
            chosen = Some((ad, name));
        }
        i += 1;
    }
    let mut device = None;
    let mut ctx = None;
    let name = match &chosen {
        Some((ad, name)) => {
            let ad: IDXGIAdapter = ad.cast()?;
            unsafe {
                D3D11CreateDevice(
                    &ad,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut ctx),
                )?
            };
            name.clone()
        }
        None => {
            unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut ctx),
                )?
            };
            "default hardware adapter".to_string()
        }
    };
    Ok((device.expect("device"), ctx.expect("context"), name))
}

fn ring(device: &ID3D11Device, n: usize, w: u32, h: u32) -> Result<Vec<ID3D11Texture2D>> {
    // Render target: slots are cleared when a smaller sender would leave old edges, and a scaled
    // picture is drawn into them. Shader resource: the fade after a freeze reads them (#48).
    let bind = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
    (0..n)
        .map(|_| pass::texture(device, (w, h), bind))
        .collect()
}

/// Black slots, so a sender smaller than the wall leaves no old picture at the edges.
fn clear(device: &ID3D11Device, ctx: &ID3D11DeviceContext, slots: &[ID3D11Texture2D]) {
    for t in slots {
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        match unsafe { device.CreateRenderTargetView(t, None, Some(&mut rtv)) } {
            Ok(()) => {
                if let Some(v) = rtv {
                    unsafe { ctx.ClearRenderTargetView(&v, &[0.0, 0.0, 0.0, 1.0]) };
                }
            }
            Err(e) => warn!(err = ?e, "could not clear a ring slot"),
        }
    }
}

/// Diagnostic copy of one region of each new picture (#24): queued after the picture lands in
/// its ring slot, read back in order without waiting on a later vblank, compared with the one
/// before.
struct RegionProbe {
    region: [u32; 4],
    stages: Vec<ID3D11Texture2D>,
    /// Which stage holds which picture, oldest first, and where the chain broke.
    ring: StageRing,
    /// Previous region, BGRA rows packed; preallocated.
    prev: Vec<u8>,
    cur: Vec<u8>,
    watch: RegionWatch,
    /// New pictures not read because every stage was still in flight.
    skipped: u64,
    read_us_max: u64,
    /// Map failures in a row; the first one is logged, MAP_FAIL_LIMIT turn the probe off.
    fails: FailStreak,
}

impl RegionProbe {
    fn new(device: &ID3D11Device, region: [u32; 4]) -> Result<RegionProbe> {
        let [x0, y0, x1, y1] = region;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: x1 - x0,
            Height: y1 - y0,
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
        let stages = (0..STAGES)
            .map(|_| {
                let mut t = None;
                unsafe { device.CreateTexture2D(&desc, None, Some(&mut t))? };
                Ok(t.expect("staging texture"))
            })
            .collect::<Result<Vec<_>>>()?;
        let bytes = ((x1 - x0) * (y1 - y0) * 4) as usize;
        Ok(RegionProbe {
            region,
            stages,
            ring: StageRing::new(),
            prev: vec![0; bytes],
            cur: vec![0; bytes],
            watch: RegionWatch::new(),
            skipped: 0,
            read_us_max: 0,
            fails: FailStreak::new(),
        })
    }

    /// Queues the region copy of a picture that just landed in `slot`.
    fn queue(&mut self, ctx: &ID3D11DeviceContext, slot: &ID3D11Texture2D, at_ms: u64) {
        let Some(k) = self.ring.queue(at_ms) else {
            self.skipped += 1;
            return;
        };
        let [x0, y0, x1, y1] = self.region;
        let b = D3D11_BOX {
            left: x0,
            top: y0,
            front: 0,
            right: x1,
            bottom: y1,
            back: 1,
        };
        unsafe {
            ctx.CopySubresourceRegion(&self.stages[k], 0, 0, 0, 0, slot, 0, Some(&b));
            ctx.Flush();
        }
    }

    /// Reads every finished copy, oldest first; stops at the first one the GPU still owns.
    fn try_read(&mut self, ctx: &ID3D11DeviceContext) {
        while !self.fails.dead() && self.ring.in_flight() > 0 && self.read_one(ctx) {}
    }

    /// Reads the oldest copy in flight if the GPU is done with it; never waits. Returns whether
    /// a copy left the queue.
    fn read_one(&mut self, ctx: &ID3D11DeviceContext) -> bool {
        let Some((k, at_ms, broke)) = self.ring.oldest() else {
            return false;
        };
        let t = Instant::now();
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        match unsafe {
            ctx.Map(
                &self.stages[k],
                0,
                D3D11_MAP_READ,
                D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                Some(&mut mapped),
            )
        } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => return false,
            Err(e) => {
                // Counted as a skip; only the first failure in a row is logged.
                match self.fails.fail() {
                    FailAction::Log => warn!(err = ?e, "region probe map failed"),
                    FailAction::Stop => warn!(
                        err = ?e,
                        fails = MAP_FAIL_LIMIT,
                        "region probe off after map failures in a row"
                    ),
                    FailAction::Quiet => {}
                }
                self.ring.release();
                self.skipped += 1;
                self.watch.reset();
                return true;
            }
        }
        self.fails.ok();
        let [x0, _, x1, _] = self.region;
        let row = ((x1 - x0) * 4) as usize;
        for (r, chunk) in self.cur.chunks_exact_mut(row).enumerate() {
            unsafe {
                let p = (mapped.pData as *const u8).add(r * mapped.RowPitch as usize);
                chunk.copy_from_slice(std::slice::from_raw_parts(p, row));
            }
        }
        unsafe { ctx.Unmap(&self.stages[k], 0) };
        self.ring.release();
        if broke {
            self.watch.reset();
        }
        let same = self.cur == self.prev;
        std::mem::swap(&mut self.cur, &mut self.prev);
        self.watch.observe(at_ms, same);
        self.read_us_max = self.read_us_max.max(t.elapsed().as_micros() as u64);
        true
    }
}

/// Asks a worker to end: the whole engine stops, or only the workers of this preset.
#[derive(Clone)]
pub struct Halt {
    pub engine: Arc<AtomicBool>,
    pub workers: Arc<AtomicBool>,
}

impl Halt {
    fn now(&self) -> bool {
        self.engine.load(Ordering::SeqCst) || self.workers.load(Ordering::SeqCst)
    }
}

/// What one output's worker is given.
pub struct Job {
    pub cfg: Config,
    /// Its place in the preset and in `Status::outputs`.
    pub index: usize,
    pub output: OutputPlan,
    /// It writes `/api/windows` and runs the region diagnostics.
    pub lead: bool,
    pub status: Shared,
    pub windows: SharedWindows,
    /// The lead output writes `/api/arrivals` (#33).
    pub arrivals: SharedArrivals,
    /// The keeper re-specialized the wall; drop the target and acquire it again.
    pub reacquire: Arc<Reacquire>,
    pub taken: Arc<Taken>,
    /// The page wants the outputs to show their numbers (#40).
    pub numbers: Arc<Numbers>,
    /// What the scene watch and the page say about a frozen picture (#48).
    pub freeze: Arc<Board>,
    pub halt: Halt,
    /// The engine's start.
    pub started: Instant,
}

/// One display is opened at a time: applying a mode fails when another output changed the
/// display state in between. The keeper holds it while it parts or joins the wall: a worker that takes a
/// panel meanwhile makes the driver refuse the new layout (22.12.2026, #40).
pub static OPENING: Mutex<()> = Mutex::new(());

const OPENING_LOOK: std::time::Duration = std::time::Duration::from_millis(20);

/// For each output: drop the display and open it again, because Windows put it on the desktop.
pub type Reacquire = [AtomicBool; MAX_OUTPUTS];

impl Job {
    fn publish(&self, scanout: Option<&Scanout>, error: Option<String>) -> DisplayState {
        let display = display_state(&self.output.monitor, scanout);
        self.status.write().expect("status lock").set_display(
            self.index,
            display.clone(),
            error,
            self.started.elapsed().as_secs(),
        );
        display
    }
}

fn display_state(monitor: &str, scanout: Option<&Scanout>) -> DisplayState {
    let targets = wb_scanout::list_targets().unwrap_or_else(|e| {
        warn!(err = ?e, "list display targets failed");
        vec![]
    });
    DisplayState {
        specialized: specialized_from_targets(&targets, monitor),
        target_acquired: scanout.is_some(),
        width: scanout.map(|s| s.width).unwrap_or(0),
        height: scanout.map(|s| s.height).unwrap_or(0),
        hz: scanout.map(|s| s.refresh).unwrap_or(0.0),
    }
}

/// Only a D3D device or a shader that cannot be made at startup returns an error.
/// Runs until `halt` (graceful stop, `POST /api/stop`, or another preset), then returns `Ok(())`
/// with the Spout texture closed and the display target dropped; never inside a probe, so Arena's
/// SpoutAccessMutex is never held at exit (#20).
pub fn run(job: Job) -> Result<()> {
    let (cfg, halt, started) = (&job.cfg, &job.halt, job.started);
    // A black output has no sender: nothing is looked up, and its name stays empty.
    let black = job.output.source.is_none();
    let (sender_name, crop) = match &job.output.source {
        Some(s) => (s.sender.as_str(), s.crop),
        None => ("", None),
    };
    unsafe {
        timeBeginPeriod(1);
    }
    if let Err(e) = crate::priority::vblank_thread() {
        warn!(err = ?e, "could not raise vblank thread priority");
    }
    let (class, thread, tid) = crate::priority::effective();
    info!(class, vblank_thread = thread, tid, "scheduling priority");
    let (mut device, mut ctx, adapter) = create_device()?;
    info!(adapter = %adapter, "d3d11 device created");
    let mut reader = Reader::new(&device, sender_name, crop)?;
    let mut watch = SenderWatch::new(sender_name);
    let mut looks = Looks::default();
    // Last listed state of a readable sender, to log each change once (#29).
    let mut was_listed: Option<bool> = None;
    // Every present of 8 ms or more, read on /api/status (#22). Kept across re-acquires;
    // `present` restarts at 1 with each acquire.
    let mut slow_ring = SlowShowRing::new(SLOW_SHOW_RING_LEN);
    // Windows the busy `/api/windows` log could not take yet (#36). Preallocated (no allocation
    // on the vblank path) and kept across re-acquires, so the windows before one are not lost.
    const MAX_UNSENT: usize = 6;
    let mut unsent: Vec<WindowRecord> = Vec::with_capacity(MAX_UNSENT);
    // Wall-clock spans of the windows for `/api/windows` (#36): within one acquire each starts
    // where the last ended; a re-acquire restarts it, never before the last end.
    let mut span = WindowSpan::new(now_ms());
    let mut attempt = 0usize;

    loop {
        if halt.now() {
            reader.close();
            info!("graceful stop: before acquiring the wall");
            return Ok(());
        }
        // A driver reset kills the device for good (0x887A0005): make a new one (#38).
        if let Err(lost) = unsafe { device.GetDeviceRemovedReason() } {
            reader.close();
            let made = create_device()
                .and_then(|(d, c, name)| Ok((Reader::new(&d, sender_name, crop)?, d, c, name)));
            match made {
                Ok((r, d, c, adapter)) => {
                    warn!(reason = ?lost, adapter = %adapter, "graphics device was lost, made a new one");
                    (reader, device, ctx) = (r, d, c);
                    watch.device_replaced();
                }
                Err(e) => {
                    let wait = REOPEN_BACKOFF_S[attempt.min(REOPEN_BACKOFF_S.len() - 1)];
                    error!(reason = ?lost, err = ?e, retry_s = wait, "graphics device lost, no new one yet");
                    attempt += 1;
                    job.publish(None, Some(format!("grafická karta sa resetovala: {e}")));
                    sleep_unless_stopped(halt, wait);
                    continue;
                }
            }
        }
        // 1) Acquire the wall.
        let opened = {
            // The outputs before this one, or the keeper, may take long.
            let _one = loop {
                if halt.now() {
                    return Ok(());
                }
                match OPENING.try_lock() {
                    Ok(l) => break l,
                    Err(TryLockError::Poisoned(l)) => break l.into_inner(),
                    Err(TryLockError::WouldBlock) => std::thread::sleep(OPENING_LOOK),
                }
            };
            // Meant for the display as it was before this open.
            job.reacquire[job.index].store(false, Ordering::SeqCst);
            let monitor = &job.output.monitor;
            let mine = |id: &str| id.contains(monitor.as_str());
            let free = if job.output.take {
                wb_scanout::set_off_desktop(mine, true, |id| job.taken.add(id)).map(|_| ())
            } else {
                Ok(())
            };
            free.and_then(|()| wb_scanout::open(monitor, job.output.mode, &device))
        };
        let mut scanout = match opened {
            Ok(s) => {
                info!(
                    w = s.width,
                    h = s.height,
                    hz = s.refresh,
                    "display target acquired"
                );
                attempt = 0;
                s
            }
            Err(e) => {
                let wait = REOPEN_BACKOFF_S[attempt.min(REOPEN_BACKOFF_S.len() - 1)];
                error!(err = ?e, monitor = %job.output.monitor, retry_s = wait, "display target not acquired");
                attempt += 1;
                job.publish(None, Some(e.message()));
                if e.code() == wb_scanout::NO_SUCH_MODE {
                    let mut st = job.status.write().expect("status lock");
                    st.set_hopeless(job.index);
                }
                // The keeper has just joined the wall: it is there now.
                sleep_until(wait, || {
                    let joined = job.reacquire[job.index].swap(false, Ordering::SeqCst);
                    if joined {
                        // Windows may still need a moment (22.12.2026: 1.4 s after it, not yet).
                        attempt = 0;
                    }
                    joined || halt.now()
                });
                continue;
            }
        };
        let period_us = (1_000_000.0 / scanout.refresh.max(1.0)) as u64;
        let guard_us = cfg.pacing.guard_us;
        let ring_t = Instant::now();
        let slots = match ring(&device, cfg.pacing.ring, scanout.width, scanout.height) {
            Ok(s) => s,
            Err(e) => {
                error!(err = ?e, "ring allocation failed, re-acquiring");
                sleep_unless_stopped(halt, REOPEN_BACKOFF_S[1]);
                continue;
            }
        };
        clear(&device, &ctx, &slots);
        info!(
            slots = cfg.pacing.ring,
            ms = ring_t.elapsed().as_millis() as u64,
            "picture ring allocated and cleared"
        );
        // Only presets that scale: today's wall has no scaler and no pass (#40).
        let (mut scaler, scaler_error) = match job
            .output
            .scale
            .then(|| Scaler::new(&device, &slots))
            .transpose()
        {
            Ok(s) => (s, None),
            Err(e) => {
                error!(err = ?e, "scaling not available, a picture of another size is cropped");
                (None, Some(format!("obraz sa nedá prispôsobiť: {e}")))
            }
        };
        // Its textures are made here, so the refresh path makes none.
        let mut frozen = if black {
            None
        } else {
            let (hz, open) = (scanout.refresh, reader.open_handle());
            let output = (job.index, sender_name);
            freeze::OnOutput::new(&device, &slots, hz, open, &job.freeze, output)
        };
        if black {
            if let Err(e) = scanout.show(&ctx, &slots[0]) {
                error!(err = ?e, "black picture not shown, re-acquiring the display");
                drop(scanout);
                job.publish(None, Some(e.message()));
                sleep_unless_stopped(halt, 1);
                continue;
            }
        }
        let mut pacer = Pacer::new(cfg.pacing.ring);
        // Publish at once: the keeper and the updater's health check read it.
        let display = job.publish(Some(&scanout), scaler_error);
        // The sender may still be open from before a re-acquire.
        if let Some(s) = scaler.as_mut() {
            s.fit(&device, reader.size());
        }
        let mut arrivals: Vec<u64> = vec![];
        // Holds of LONG_HOLD_VB+ vblanks in this window: (Unix ms the new picture ended it,
        // length in vblanks). Preallocated: no allocation on the vblank path (#15).
        const MAX_HOLDS: usize = 32;
        let mut holds: Vec<(u64, u64, Content)> = Vec::with_capacity(MAX_HOLDS);
        // What each ring slot holds (set when a picture is copied into it), and the slot on the
        // wall: a hold is tagged with the slot that stayed on the wall (#15).
        let mut slot_content = vec![Content::Unknown; slots.len()];
        let mut on_wall: Option<usize> = None;
        let mut holds_dropped = 0u64;
        // Presents slower than SLOW_SHOW_US: (Unix ms at its start, µs, present number since
        // the target was acquired), so a box-wide stall can be timed exactly (#20).
        const SLOW_SHOW_US: u64 = 20_000;
        const MAX_SLOW: usize = 16;
        let mut slow_shows: Vec<(u64, u64, u64)> = Vec::with_capacity(MAX_SLOW);
        let mut presents = 0u64;
        let mut missed = 0u64;
        let mut lock_timeouts = 0u64;
        // Per-window maxima (µs) of the steps on the vblank path, to see where time goes.
        let mut show_us_max = 0u64;
        let mut probe_us_max = 0u64;
        let mut check_us_max = 0u64;
        let mut loop_end_us_max = 0u64;
        let mut last_vblank: Option<Instant> = None;
        // Slow polls and late wakes in this window, to tell where a miss came from (#38).
        // Preallocated: nothing is allocated on the vblank path.
        const MAX_SLOW_POLLS: usize = 16;
        const MAX_MISSES: usize = 16;
        let mut slow_polls: Vec<SlowPoll> = Vec::with_capacity(MAX_SLOW_POLLS);
        let mut slow_polls_dropped = 0u64;
        let mut misses: Vec<Miss> = Vec::with_capacity(MAX_MISSES);
        let mut misses_dropped = 0u64;
        // The window report that ran after the last wake, if one did.
        let mut report_ran: Option<ReportTime> = None;
        let mut window_start = Instant::now();
        span.restart(now_ms());
        // Gaps of 45 ms or more between Arena's new pictures (a late publish, #24).
        let mut gaps = GapWatch::new();
        let mut region = cfg.diag.region.filter(|_| job.lead).and_then(|r| {
            let Some(c) = clamp_region(r, scanout.width, scanout.height) else {
                warn!(region = ?r, w = scanout.width, h = scanout.height, "diag region is outside the picture, off");
                return None;
            };
            match RegionProbe::new(&device, c) {
                Ok(p) => {
                    info!(region = ?c, "diag region probe on (#24)");
                    Some(p)
                }
                Err(e) => {
                    warn!(err = ?e, region = ?c, "diag region probe could not start, off");
                    None
                }
            }
        });

        // The output's number, from a press of the button on the page until the picture is back
        // (#40). A request that is still young is taken up again after a re-acquire.
        let mut number: Option<OnOutput> = None;
        let mut numbers_seen = 0u64;

        // 2) Run on the wall's vblanks until the target is lost.
        loop {
            // Between probes: Arena's mutex is not held here.
            if halt.now() {
                reader.close();
                info!(presents, "graceful stop: Spout closed, releasing the wall");
                return Ok(());
            }
            let wait_at_us = last_vblank.map_or(0, |p| p.elapsed().as_micros() as u64);
            if let Err(e) = scanout.wait_vblank() {
                error!(err = ?e, "wait for vblank failed, re-acquiring the display");
                break;
            }
            let wake = Instant::now();
            let report = report_ran.take();
            if let Some(prev) = last_vblank {
                // Counted only; the window line reports it (no log write on the vblank path).
                let dt_us = wake.duration_since(prev).as_micros() as u64;
                let m = missed_between(dt_us, period_us);
                missed += m;
                if m > 0 {
                    if misses.len() < MAX_MISSES {
                        misses.push(Miss {
                            at_ms: now_ms(),
                            missed: m,
                            dt_us,
                            wait_at_us,
                            report,
                        });
                    } else {
                        misses_dropped += 1;
                    }
                }
            }
            last_vblank = Some(wake);

            if let Some(rp) = region.as_mut() {
                rp.try_read(&ctx);
            }
            if region.as_ref().is_some_and(|rp| rp.fails.dead()) {
                region = None;
            }

            let on_wall_before = on_wall;
            let mut present = None;
            if let Show::New(slot) = pacer.on_vblank() {
                on_wall = Some(slot);
                present = Some(&slots[slot]);
            }
            // The frozen picture and the fade from it, likewise only presented instead (#48).
            let mut cover = None;
            if let Some(f) = frozen.as_mut() {
                let step = f.on_vblank(&ctx, present.is_some(), on_wall);
                cover = f.cover();
                match step {
                    FreezeStep::Normal => {}
                    FreezeStep::Hold => present = None,
                    FreezeStep::Blend(_) => present = cover,
                    FreezeStep::Restore => present = on_wall.map(|s| &slots[s]),
                }
            }
            // `None` but for the seconds after a press of the button: the pacer goes on, only
            // what is presented changes.
            if let Some(step) = number.as_mut().map(|n| n.on_vblank(job.numbers.now_ms())) {
                match step {
                    Step::Normal => {}
                    Step::Show => present = number.as_ref().and_then(OnOutput::texture),
                    Step::Hold => present = None,
                    Step::Restore => {
                        // The pacer never hands out the slot on the wall, so it still holds its
                        // picture. Without one yet slot 0 is black or about to be shown.
                        present = cover.or(Some(&slots[on_wall.unwrap_or(0)]));
                        number = None;
                    }
                    Step::Drop => number = None,
                }
            }
            if let Some(picture) = present {
                let t = Instant::now();
                let t_ms = now_ms();
                if let Err(e) = scanout.show(&ctx, picture) {
                    error!(err = ?e, "scanout show failed, re-acquiring the display");
                    break;
                }
                let us = t.elapsed().as_micros() as u64;
                presents += 1;
                show_us_max = show_us_max.max(us);
                slow_ring.record(t_ms, us, presents);
                if us >= SLOW_SHOW_US && slow_shows.len() < MAX_SLOW {
                    slow_shows.push((t_ms, us, presents));
                }
            }
            if let Some(len) = pacer.take_long_hold() {
                if holds.len() < MAX_HOLDS {
                    let held = on_wall_before.map_or(Content::Unknown, |s| slot_content[s]);
                    holds.push((now_ms(), len, held));
                } else {
                    holds_dropped += 1;
                }
            }

            // Sender check every N vblanks.
            if pacer
                .vb_index()
                .is_multiple_of(cfg.sender.check_every_vb.max(1))
            {
                let t = Instant::now();
                if job.reacquire[job.index].swap(false, Ordering::SeqCst) {
                    warn!("the keeper re-specialized the wall, re-acquiring the display");
                    break;
                }
                if let Err(e) = unsafe { device.GetDeviceRemovedReason() } {
                    error!(err = ?e, "graphics device lost, starting over with a new one");
                    break;
                }
                if let Some((n, asked_ms)) =
                    job.numbers.newer(&mut numbers_seen, &job.output.monitor)
                {
                    let size = (scanout.width, scanout.height);
                    number = Some(OnOutput::start(number.take(), &device, n, size, asked_ms));
                }
                let seen = if black { None } else { reader.seen() };
                let listed_now = seen.map(|s| s.listed);
                if listed_now.is_some() && listed_now != was_listed && was_listed.is_some() {
                    if listed_now == Some(false) {
                        warn!(sender = %sender_name, "sender unlisted in SpoutSenderNames, reading it by its mapping");
                    } else {
                        info!(sender = %sender_name, "sender listed again");
                    }
                }
                if listed_now.is_some() {
                    was_listed = listed_now;
                }
                match watch.tick(now_ms(), seen) {
                    SenderAction::Keep => {}
                    SenderAction::Open(h) | SenderAction::Reopen(h) => {
                        let what = if reader.open_handle().is_some() {
                            "reopen"
                        } else {
                            "open"
                        };
                        match reader.open(h) {
                            Ok(()) => {
                                if let Some(f) = frozen.as_mut() {
                                    f.opened(&ctx, h, on_wall.map(|s| &slots[s]));
                                }
                                info!(
                                    action = what,
                                    handle = format_args!("0x{h:x}"),
                                    size = ?reader.size(),
                                    "sender opened"
                                );
                                break_chain(&mut gaps, region.as_mut().map(|rp| &mut rp.ring));
                                let scaled = scaler
                                    .as_mut()
                                    .is_some_and(|s| s.fit(&device, reader.size()));
                                if !scaled && reader.size() != Some((display.width, display.height))
                                {
                                    clear(&device, &ctx, &slots);
                                    slot_content.fill(Content::Unknown);
                                }
                            }
                            Err(e) => {
                                error!(action = what, handle = format_args!("0x{h:x}"), err = ?e, "sender open failed, retrying at the next check");
                                reader.close();
                                watch.forget();
                            }
                        }
                    }
                    SenderAction::Refresh => {
                        reader.refresh();
                        info!(
                            handle = format_args!("0x{:x}", reader.open_handle().unwrap_or(0)),
                            "sender refreshed after no new picture (texture kept, #34)"
                        );
                        break_chain(&mut gaps, region.as_mut().map(|rp| &mut rp.ring));
                    }
                    SenderAction::Hold => {
                        break_chain(&mut gaps, region.as_mut().map(|rp| &mut rp.ring));
                        if reader.open_handle().is_some() {
                            warn!(sender = %sender_name, "sender lost, holding the last picture");
                            reader.close();
                        }
                        if let Some(f) = frozen.as_mut() {
                            f.lost(&ctx, on_wall.map(|s| &slots[s]));
                        }
                    }
                }
                if let Some(f) = frozen.as_mut() {
                    f.check(&job.status);
                }
                check_us_max = check_us_max.max(t.elapsed().as_micros() as u64);
            }

            // Watch the sender until shortly before the next vblank.
            let budget = std::time::Duration::from_micros(period_us.saturating_sub(guard_us));
            while wake.elapsed() < budget {
                let mut arrived_off_us = None;
                let mut arrived_slot = None;
                let t = Instant::now();
                // Never wait for Arena's mutex past the guard.
                let left_ms = budget.saturating_sub(wake.elapsed()).as_millis() as u32;
                let probe = reader.poll(&ctx, left_ms.min(2), || {
                    let off_us = wake.elapsed().as_micros() as u64;
                    arrived_off_us = Some(off_us);
                    let slot = pacer.arrive(off_us as f64 / period_us as f64);
                    arrived_slot = Some(slot);
                    match scaler.as_ref().and_then(Scaler::input) {
                        Some(input) => input.clone(),
                        None => slots[slot].clone(),
                    }
                });
                let us = t.elapsed().as_micros() as u64;
                probe_us_max = probe_us_max.max(us);
                if us >= SLOW_POLL_US {
                    if slow_polls.len() < MAX_SLOW_POLLS {
                        slow_polls.push(SlowPoll {
                            at_ms: now_ms().saturating_sub(us / 1000),
                            offset_us: t.duration_since(wake).as_micros() as u64,
                            total_us: us,
                            outcome: poll_outcome(&probe),
                            steps: reader.last_steps(),
                        });
                    } else {
                        slow_polls_dropped += 1;
                    }
                }
                match probe {
                    Ok(Probe::New) => {
                        if let Some(us) = arrived_off_us {
                            arrivals.push(us);
                            // Never waits: a reader of the page costs at most one entry.
                            if job.lead {
                                let look = reader.last_look();
                                let qpc = crate::qpc::at(look.asked);
                                if let Some(a) = looks.new_picture(look, qpc, guard_us) {
                                    if let Ok(mut log) = job.arrivals.try_lock() {
                                        log.push(sender_name, a);
                                    }
                                }
                            }
                        }
                        let at = now_ms();
                        watch.picture(at);
                        gaps.picture(MonoMs::since(started), at);
                        if let Some(s) = arrived_slot {
                            if let Some(sc) = &scaler {
                                sc.draw(&ctx, s);
                            }
                            slot_content[s] = reader.last_content();
                            if let Some(f) = frozen.as_mut() {
                                f.picture(slot_content[s]);
                            }
                            if let Some(rp) = region.as_mut() {
                                rp.queue(&ctx, &slots[s], now_ms());
                            }
                        }
                        break;
                    }
                    Ok(Probe::Same) => {
                        if job.lead {
                            looks.same(reader.last_look());
                        }
                        std::thread::sleep(std::time::Duration::from_micros(PROBE_SLEEP_US))
                    }
                    Ok(Probe::LockTimeout) => lock_timeouts += 1,
                    Ok(Probe::Busy) => {
                        std::thread::sleep(std::time::Duration::from_micros(BUSY_SLEEP_US))
                    }
                    Err(e) => {
                        error!(err = ?e, "sender probe failed, re-opening at the next check");
                        reader.close();
                        watch.forget();
                        break;
                    }
                }
            }

            loop_end_us_max = loop_end_us_max.max(wake.elapsed().as_micros() as u64);

            // Reporting window.
            if window_start.elapsed().as_secs() >= WINDOW_S {
                let report_t = Instant::now();
                let mut w = pacer.window();
                w.missed_vblanks = missed;
                (w.arrival_ms_p50, w.arrival_ms_p90) = percentiles_ms(&mut arrivals);
                let mut sender = watch.state(now_ms());
                // A slice that lies outside the open picture shows nothing (never the whole one).
                sender.connected &= reader.open_handle().is_none() || reader.size().is_some();
                // Each hold as "<start>-<end>/<vblanks>/<black|solid|image>" in UTC; start = end -
                // length; the content says whether a still picture explains it (#15). Both are
                // wall times; Arena's own pictures came ~SHOW_DELAY (2 vblanks) earlier.
                let period_ms = period_us as f64 / 1000.0;
                let holds_txt = holds
                    .iter()
                    .map(|&(end, len, content)| {
                        let start = end.saturating_sub((len as f64 * period_ms) as u64);
                        format!(
                            "{}-{}/{len}/{}",
                            hms_utc(start),
                            hms_utc(end),
                            content.label()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                // Each slow present as "<UTC start>/<µs>@<present number since acquire>".
                let slow_txt = slow_shows
                    .iter()
                    .map(|&(at, us, n)| format!("{}/{us}@{n}", hms_utc(at)))
                    .collect::<Vec<_>>()
                    .join(",");
                // Each late picture as "<UTC of its arrival>/<ms since the one before>".
                let (late, late_dropped) = gaps.take_window();
                let late_txt = late
                    .iter()
                    .map(|&(at, gap)| format!("{}/{gap}", hms_utc(at)))
                    .collect::<Vec<_>>()
                    .join(",");
                info!(
                    vblanks = w.vblanks,
                    new = w.new,
                    repeats = w.repeats,
                    drops = w.drops,
                    missed_vblanks = w.missed_vblanks,
                    lock_timeouts,
                    show_us_max,
                    probe_us_max,
                    check_us_max,
                    loop_end_us_max,
                    runs = ?w.runs,
                    interval_vb = w.interval_vb,
                    phase_mean = w.phase_mean,
                    queue = w.queue,
                    arrival_ms_p50 = w.arrival_ms_p50,
                    arrival_ms_p90 = w.arrival_ms_p90,
                    sender_connected = sender.connected,
                    picture_age_ms = ?sender.last_picture_age_ms,
                    holds = %holds_txt,
                    holds_dropped,
                    slow_shows = %slow_txt,
                    late_gaps = %late_txt,
                    late_gaps_dropped = late_dropped,
                    lock_bypassed = reader.take_bypassed(),
                    slow_polls = %join_labels(&slow_polls, SlowPoll::label),
                    slow_polls_dropped,
                    misses = %join_labels(&misses, Miss::label),
                    misses_dropped,
                    "window"
                );
                if let Some(rp) = region.as_mut() {
                    let rw = rp.watch.take_window();
                    // Each run as "<UTC of its first repeated picture>/<pictures in a row>".
                    let runs_txt = rw
                        .runs
                        .iter()
                        .map(|r| format!("{}/{}", hms_utc(r.start_ms), r.pictures))
                        .collect::<Vec<_>>()
                        .join(",");
                    info!(
                        region = ?rp.region,
                        pictures = rw.pictures,
                        repeats = rw.repeats,
                        runs = %runs_txt,
                        runs_dropped = rw.runs_dropped,
                        skipped = rp.skipped,
                        read_us_max = rp.read_us_max,
                        "region"
                    );
                    rp.skipped = 0;
                    rp.read_us_max = 0;
                }
                holds.clear();
                holds_dropped = 0;
                slow_shows.clear();
                slow_polls.clear();
                slow_polls_dropped = 0;
                misses.clear();
                misses_dropped = 0;
                let (start_ms, end_ms) = span.close(now_ms());
                // `/api/windows` describes the lead output only.
                if job.lead {
                    if unsent.len() == MAX_UNSENT {
                        unsent.remove(0);
                        warn!(
                            MAX_UNSENT,
                            "window log busy for a minute, dropping its oldest window"
                        );
                    }
                    unsent.push(WindowRecord {
                        start_ms,
                        end_ms,
                        pacing: w.clone(),
                        lock_timeouts,
                        show_us_max,
                    });
                    // Never wait here for an API read of the log (this thread runs TIME_CRITICAL,
                    // the API's BELOW_NORMAL): a busy log takes the window with the next one.
                    match job.windows.try_write() {
                        Ok(mut log) => unsent.drain(..).for_each(|r| log.push(r)),
                        Err(TryLockError::WouldBlock) => {
                            debug!(
                                unsent = unsent.len(),
                                "window log busy, window kept for the next"
                            );
                        }
                        Err(TryLockError::Poisoned(_)) => panic!("window log lock poisoned"),
                    }
                }
                let lock_t = Instant::now();
                let mut st = job.status.write().expect("status lock");
                let status_lock_us = lock_t.elapsed().as_micros() as u64;
                st.set_window(
                    job.index,
                    WindowReport {
                        display: display.clone(),
                        sender,
                        pacing: w,
                        slow_shows: slow_ring.snapshot(),
                        slow_shows_total: slow_ring.total(),
                        uptime_s: started.elapsed().as_secs(),
                    },
                );
                drop(st);
                arrivals.clear();
                missed = 0;
                lock_timeouts = 0;
                show_us_max = 0;
                probe_us_max = 0;
                check_us_max = 0;
                loop_end_us_max = 0;
                window_start = Instant::now();
                report_ran = Some(ReportTime {
                    total_us: report_t.elapsed().as_micros() as u64,
                    status_lock_us,
                });
            }
        }
        drop(scanout);
        job.publish(None, None);
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// The outcome of one `Reader::poll`, for a slow poll's record (#38).
fn poll_outcome(p: &Result<Probe>) -> &'static str {
    match p {
        Ok(Probe::New) => "new",
        Ok(Probe::Same) => "same",
        Ok(Probe::Busy) => "busy",
        Ok(Probe::LockTimeout) => "lock_timeout",
        Err(_) => "error",
    }
}

/// Sleeps `secs`, in 100 ms steps, returning early when a graceful stop is requested, so the
/// installer's 10 s grace is enough while the wall is not acquired (TVs off, #20).
fn sleep_unless_stopped(halt: &Halt, secs: u64) {
    sleep_until(secs, || halt.now());
}

fn sleep_until(secs: u64, mut woken: impl FnMut() -> bool) {
    let end = Instant::now() + std::time::Duration::from_secs(secs);
    while Instant::now() < end && !woken() {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
