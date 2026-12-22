//! Scanout to a SPECIALIZED display ("Remove display from desktop") through
//! Windows.Devices.Display.Core: the wall is not part of the Windows desktop, the bridge owns it.

#![cfg(windows)]

use wb_core::connector::{Connector, TargetName};
use wb_core::preset::{pick_mode, Mode};
use wb_core::preset_edit::rate_text;
use windows::core::{Interface, HRESULT, HSTRING};
use windows::Devices::Display::Core::*;
use windows::Devices::Display::{DisplayMonitor, DisplayMonitorUsageKind};
use windows::Foundation::Collections::IIterable;
use windows::Graphics::DirectX::{DirectXColorSpace, DirectXPixelFormat};
use windows::Graphics::SizeInt32;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::System::WinRT::Display::IDisplayDeviceInterop;

pub struct Scanout {
    pub device: DisplayDevice,
    pub source: DisplaySource,
    pub textures: Vec<ID3D11Texture2D>,
    scanouts: Vec<DisplayScanout>,
    pool: DisplayTaskPool,
    query: ID3D11Query,
    next: usize,
    pub width: u32,
    pub height: u32,
    pub refresh: f64,
    pub adapter_luid: (u32, i32),
    _manager: DisplayManager,
}

pub fn list_targets() -> windows::core::Result<Vec<String>> {
    let m = DisplayManager::Create(DisplayManagerOptions::None)?;
    let mut out = vec![];
    for t in m.GetCurrentTargets()? {
        let usage = t.UsageKind().map(|u| u.0).unwrap_or(-1);
        let id = t
            .StableMonitorId()
            .map(|h| h.to_string())
            .unwrap_or_default();
        out.push(format!(
            "{} usage={} connected={}",
            id,
            usage,
            t.IsConnected().unwrap_or(false)
        ));
    }
    Ok(out)
}

/// How long Windows may take until a display is off the desktop or back on it.
const SWITCH_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

fn connected(
    m: &DisplayManager,
    pick: impl Fn(&str) -> bool,
) -> windows::core::Result<Vec<DisplayTarget>> {
    let mut out = vec![];
    for t in m.GetCurrentTargets()? {
        if t.IsConnected()? && pick(&t.StableMonitorId()?.to_string()) {
            out.push(t);
        }
    }
    Ok(out)
}

fn is_special(t: &DisplayTarget) -> windows::core::Result<bool> {
    Ok(t.UsageKind()? == DisplayMonitorUsageKind::SpecialPurpose)
}

/// "Remove display from desktop" of Windows Settings, on or off, for every connected display
/// whose StableMonitorId `pick` takes (#40). Returns once Windows shows them so, with the ids of
/// those changed. Windows remembers it for the display. The last display of the desktop is never
/// taken. `before` gets the id right before its display is switched, so a caller that keeps a
/// list has it also when Windows then answers late.
pub fn set_off_desktop(
    pick: impl Fn(&str) -> bool,
    off: bool,
    mut before: impl FnMut(&str),
) -> windows::core::Result<Vec<String>> {
    let m = DisplayManager::Create(DisplayManagerOptions::None)?;
    let mut changed = vec![];
    for t in connected(&m, &pick)? {
        if is_special(&t)? == off {
            continue;
        }
        let monitor = t.StableMonitorId()?.to_string();
        if off {
            let mut desktop = 0;
            for d in connected(&m, |_| true)? {
                desktop += usize::from(!is_special(&d)?);
            }
            if desktop < 2 {
                return Err(windows::core::Error::new(
                    E_FAIL,
                    format!("displej {monitor} je jediná pracovná plocha, nedá sa z nej odobrať"),
                ));
            }
        }
        let adapter = t.Adapter()?.Id()?;
        let mut set = DISPLAYCONFIG_SET_MONITOR_SPECIALIZATION {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_SET_MONITOR_SPECIALIZATION,
                size: std::mem::size_of::<DISPLAYCONFIG_SET_MONITOR_SPECIALIZATION>() as u32,
                adapterId: LUID {
                    LowPart: adapter.LowPart,
                    HighPart: adapter.HighPart,
                },
                id: t.AdapterRelativeId()?,
            },
            // What the switch in Settings uses; any other type is refused (87).
            specializationType: GUID_MONITOR_OVERRIDE_PSEUDO_SPECIALIZED,
            ..Default::default()
        };
        set.Anonymous.value = u32::from(off);
        for (to, c) in set
            .specializationApplicationName
            .iter_mut()
            .zip("wall-bridge".encode_utf16())
        {
            *to = c;
        }
        before(&monitor);
        let code = unsafe { DisplayConfigSetDeviceInfo(&set.header) };
        step("desktop switch", WIN32_ERROR(code as u32).ok())?;
        tracing::info!(%monitor, off, "display taken off the desktop or put back");
        changed.push(monitor);
    }
    let started = std::time::Instant::now();
    if changed.is_empty() {
        return Ok(changed);
    }
    loop {
        let mut done = true;
        for t in connected(&m, &pick)? {
            done &= is_special(&t)? == off;
        }
        if done {
            return Ok(changed);
        }
        if started.elapsed() > SWITCH_LIMIT {
            return Err(windows::core::Error::new(
                E_FAIL,
                "Windows nezmenil zaradenie displeja na plochu",
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// A display the card sees now, read without taking it from anyone.
#[derive(Debug, Clone, PartialEq)]
pub struct Display {
    /// StableMonitorId.
    pub monitor: String,
    /// The name from its EDID.
    pub name: String,
    /// Off the desktop ("Remove display from desktop"), so the engine may open it.
    pub specialized: bool,
    /// PCI vendor of the adapter it hangs on; a virtual display's driver has none.
    pub vendor: u32,
    /// Progressive mono modes as (width, height, mHz), the display's preferred ones first.
    pub modes: Vec<(u32, u32, u32)>,
    /// `None` = the kind of its socket is unknown.
    pub connector: Option<Connector>,
}

/// The connected displays with the modes they offer. The mode query owns no target, so it may
/// run beside a live scanout, but it costs the picture there 1-2 refreshes (SNV, 22.12.2026).
/// A display that `known` (vendor, id) answers is not asked for anything but its place on the
/// desktop; when it knows all of them, the mode query is not made at all.
pub fn list_displays(
    known: impl Fn(u32, &str) -> Option<Display>,
) -> windows::core::Result<Vec<Display>> {
    let m = DisplayManager::Create(DisplayManagerOptions::None)?;
    let mut query: Option<DisplayState> = None;
    let mut out: Vec<Display> = vec![];
    for t in m.GetCurrentTargets()? {
        if !t.IsConnected()? {
            continue;
        }
        let monitor = t.StableMonitorId()?.to_string();
        if out.iter().any(|d| d.monitor == monitor) {
            continue;
        }
        let vendor = t.Adapter()?.PciVendorId()?;
        let specialized = t.UsageKind()? == DisplayMonitorUsageKind::SpecialPurpose;
        if let Some(d) = known(vendor, &monitor) {
            out.push(Display { specialized, ..d });
            continue;
        }
        let state = match &query {
            Some(s) => s.clone(),
            None => query.insert(mode_query(&m)?).clone(),
        };
        let modes = target_modes(&state, &t).unwrap_or_else(|e| {
            tracing::warn!(%monitor, err = ?e, "modes of a display not readable");
            vec![]
        });
        let seen = t.TryGetMonitor();
        let connector = seen.as_ref().ok().and_then(|m| connector(&t, m, &monitor));
        out.push(Display {
            monitor,
            connector,
            name: seen
                .and_then(|m| m.DisplayName())
                .map(|n| n.to_string())
                .unwrap_or_default(),
            specialized,
            vendor,
            modes,
        });
    }
    Ok(out)
}

fn mode_query(m: &DisplayManager) -> windows::core::Result<DisplayState> {
    let res = step("mode query", m.TryReadCurrentStateForModeQuery())?;
    if res.ErrorCode()? != DisplayManagerResult::Success {
        return Err(windows::core::Error::new(
            E_FAIL,
            format!("mode query failed: {:?}", res.ErrorCode()?.0),
        ));
    }
    res.State()
}

fn connector(t: &DisplayTarget, m: &DisplayMonitor, monitor: &str) -> Option<Connector> {
    let physical = m.PhysicalConnector().map_or(0, |k| k.0);
    let name = target_name(t)
        .inspect_err(
            |e| tracing::warn!(monitor, err = ?e, "connector number of a display not readable"),
        )
        .ok();
    let c = Connector::from_windows(physical, name);
    // All that Windows says, to compare with the print on the card (#40).
    tracing::info!(monitor, physical, target = ?t.AdapterRelativeId(), ?name, connector = ?c, "connector of a display");
    c
}

/// The driver's kind and number of the target's socket. Both are of the socket, not of the
/// display in it, so the other displays do not change them.
fn target_name(t: &DisplayTarget) -> windows::core::Result<TargetName> {
    let adapter = t.Adapter()?.Id()?;
    let mut n = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: LUID {
                LowPart: adapter.LowPart,
                HighPart: adapter.HighPart,
            },
            id: t.AdapterRelativeId()?,
        },
        ..Default::default()
    };
    let code = unsafe { DisplayConfigGetDeviceInfo(&mut n as *mut _ as *mut _) };
    WIN32_ERROR(code as u32).ok()?;
    Ok(TargetName {
        technology: n.outputTechnology.0,
        instance: n.connectorInstance,
    })
}

fn target_modes(
    state: &DisplayState,
    t: &DisplayTarget,
) -> windows::core::Result<Vec<(u32, u32, u32)>> {
    // The path of a display in use is pinned to its present mode and offers only that one. The
    // state is this query's own copy, so nothing happens to the display.
    if state.GetPathForTarget(t).is_ok() {
        step("disconnect", state.DisconnectTarget(t))?;
    }
    let path = step("connect", state.ConnectTarget(t))?;
    let mut out = vec![];
    for option in [
        DisplayModeQueryOptions::OnlyPreferredResolution,
        DisplayModeQueryOptions::None,
    ] {
        for (_, m) in plain_modes(&path, option)? {
            let mode = (m.width, m.height, m.hz_milli);
            if !out.contains(&mode) {
                out.push(mode);
            }
        }
    }
    Ok(out)
}

fn mode_text(m: Mode) -> String {
    format!("{} × {}, {}", m.width, m.height, rate_text(m.hz_milli))
}

/// Which of the wanted (display, mode) pairs the connected displays do not offer, in words. A
/// display that is not there is left out. Takes about 1 s for a display.
pub fn modes_not_offered(want: &[(&str, Mode)]) -> windows::core::Result<Vec<String>> {
    if want.is_empty() {
        return Ok(vec![]);
    }
    let m = DisplayManager::Create(DisplayManagerOptions::None)?;
    let state = mode_query(&m)?;
    let mut out = vec![];
    for (monitor, mode) in want {
        for t in connected(&m, |id| id.contains(monitor))?.iter().take(1) {
            let offered: Vec<Mode> = target_modes(&state, t)?
                .into_iter()
                .map(|(width, height, hz_milli)| Mode {
                    width,
                    height,
                    hz_milli,
                })
                .collect();
            // An empty list is an unread one.
            if !offered.is_empty() && pick_mode(&offered, *mode).is_none() {
                let mode = mode_text(*mode);
                out.push(format!("Displej {monitor} neponúka {mode}."));
            }
        }
    }
    Ok(out)
}

fn step<T>(name: &str, r: windows::core::Result<T>) -> windows::core::Result<T> {
    r.map_err(|e| windows::core::Error::new(e.code(), format!("{name}: {}", e.message())))
}

/// The mode as the presets write it; `None` = interlaced or stereo, never used.
fn plain_mode(m: &DisplayModeInfo) -> windows::core::Result<Option<Mode>> {
    if m.IsInterlaced()? || m.IsStereo()? {
        return Ok(None);
    }
    let r = m.PresentationRate()?.VerticalSyncRate;
    let s = m.SourceResolution()?;
    Ok(Some(Mode {
        width: s.Width as u32,
        height: s.Height as u32,
        hz_milli: (r.Numerator as u64 * 1000 / r.Denominator.max(1) as u64) as u32,
    }))
}

fn plain_modes(
    path: &DisplayPath,
    options: DisplayModeQueryOptions,
) -> windows::core::Result<Vec<(DisplayModeInfo, Mode)>> {
    let mut out = vec![];
    for m in step("modes", path.FindModes(options))? {
        if let Some(p) = plain_mode(&m)? {
            out.push((m, p));
        }
    }
    // Windows lists each one several times (675 entries for 123 modes, 22.12.2026).
    let mut modes: Vec<Mode> = vec![];
    for (_, m) in &out {
        if !modes.contains(m) {
            modes.push(*m);
        }
    }
    tracing::debug!(?modes, "display modes");
    Ok(out)
}

/// The preferred resolution at the rate nearest 60 Hz.
fn preferred_mode(path: &DisplayPath) -> windows::core::Result<(DisplayModeInfo, u32)> {
    let mut modes = plain_modes(path, DisplayModeQueryOptions::OnlyPreferredResolution)?;
    if modes.is_empty() {
        modes = plain_modes(path, DisplayModeQueryOptions::None)?;
    }
    modes
        .into_iter()
        .min_by_key(|(_, m)| m.hz_milli.abs_diff(60_000))
        .map(|(i, m)| (i, m.hz_milli))
        .ok_or_else(|| windows::core::Error::new(E_FAIL, "no mode"))
}

/// The display does not offer the mode: no retry helps.
pub const NO_SUCH_MODE: HRESULT = HRESULT(0xA004_0001_u32 as i32);

/// The mode a preset asks for, or an error: another one is never taken silently.
fn exact_mode(path: &DisplayPath, want: Mode) -> windows::core::Result<(DisplayModeInfo, u32)> {
    let mut modes = plain_modes(path, DisplayModeQueryOptions::None)?;
    let offered: Vec<Mode> = modes.iter().map(|(_, m)| *m).collect();
    let i = pick_mode(&offered, want).ok_or_else(|| {
        // Shown on the page as the reason a preset did not come up.
        windows::core::Error::new(
            NO_SUCH_MODE,
            format!("displej neponúka {}", mode_text(want)),
        )
    })?;
    let (info, m) = modes.swap_remove(i);
    Ok((info, m.hz_milli))
}

/// Opens the special-purpose target whose StableMonitorId contains `want` (or the first one),
/// in `want_mode` (`None` = its preferred resolution nearest 60 Hz).
pub fn open(
    want: &str,
    want_mode: Option<Mode>,
    d3d: &ID3D11Device,
) -> windows::core::Result<Scanout> {
    let manager = DisplayManager::Create(DisplayManagerOptions::EnforceSourceOwnership)?;
    let mut target: Option<DisplayTarget> = None;
    for t in manager.GetCurrentTargets()? {
        if t.UsageKind()? == DisplayMonitorUsageKind::SpecialPurpose && t.IsConnected()? {
            let id = t.StableMonitorId()?.to_string();
            if want.is_empty() || id.contains(want) {
                target = Some(t);
                break;
            }
        }
    }
    let target = target.ok_or_else(|| {
        windows::core::Error::new(E_FAIL, "no connected special-purpose display target")
    })?;

    let list: IIterable<DisplayTarget> = <IIterable<DisplayTarget> as TryFrom<
        Vec<Option<DisplayTarget>>,
    >>::try_from(vec![Some(target.clone())])?;
    let res = step(
        "acquire",
        manager.TryAcquireTargetsAndCreateEmptyState(&list),
    )?;
    if res.ErrorCode()? != DisplayManagerResult::Success {
        return Err(windows::core::Error::new(
            E_FAIL,
            format!("acquire failed: {:?}", res.ErrorCode()?.0),
        ));
    }
    let state = res.State()?;
    let path = step("connect", state.ConnectTarget(&target))?;
    let nointerlace: windows::Foundation::IReference<bool> =
        windows::Foundation::PropertyValue::CreateBoolean(false)?.cast()?;
    step("interlace", path.SetIsInterlaced(&nointerlace))?;
    step("scaling", path.SetScaling(DisplayPathScaling::Identity))?;
    let (mode, hz_milli) = match want_mode {
        Some(w) => exact_mode(&path, w)?,
        None => preferred_mode(&path)?,
    };
    let hz = hz_milli as f64 / 1000.0;
    step("applymode", path.ApplyPropertiesFromMode(&mode))?;
    let applied = step("tryapply", state.TryApply(DisplayStateApplyOptions::None))?;
    if applied.Status()? != DisplayStateOperationStatus::Success {
        return Err(windows::core::Error::new(
            E_FAIL,
            format!("apply failed: {:?}", applied.Status()?.0),
        ));
    }
    let size: SizeInt32 = mode.SourceResolution()?;
    let reread = step(
        "reread",
        manager.TryAcquireTargetsAndReadCurrentState(&list),
    )?;
    let _state2 = reread.State()?;
    let _path2 = step("path2", _state2.GetPathForTarget(&target))?;
    let target = step("ptarget", _path2.Target())?;
    let (w, h) = (size.Width as u32, size.Height as u32);

    let device = step("device", manager.CreateDisplayDevice(&target.Adapter()?))?;
    let source = step("source", device.CreateScanoutSource(&target))?;
    let desc = DisplayPrimaryDescription::CreateInstance(
        w,
        h,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        DirectXColorSpace::RgbFullG22NoneP709,
        false,
        windows::Graphics::DirectX::Direct3D11::Direct3DMultisampleDescription {
            Count: 1,
            Quality: 0,
        },
    );
    let desc = step("desc", desc)?;
    let interop: IDisplayDeviceInterop = device.cast()?;
    let d3d1: ID3D11Device1 = d3d.cast()?;
    let mut textures = vec![];
    let mut scanouts = vec![];
    for _ in 0..2 {
        let surface = step("primary", device.CreatePrimary(&target, &desc))?;
        let handle = unsafe {
            step(
                "sharedhandle",
                interop.CreateSharedHandle(
                    &surface,
                    std::ptr::null(),
                    GENERIC_ALL.0,
                    &HSTRING::new(),
                ),
            )?
        };
        let tex: ID3D11Texture2D = unsafe { step("openshared", d3d1.OpenSharedResource1(handle))? };
        unsafe {
            let _ = CloseHandle(handle);
        }
        scanouts.push(step(
            "scanout",
            device.CreateSimpleScanout(&source, &surface, 0, 1),
        )?);
        textures.push(tex);
    }
    let pool = device.CreateTaskPool()?;
    let mut query: Option<ID3D11Query> = None;
    unsafe {
        d3d.CreateQuery(
            &D3D11_QUERY_DESC {
                Query: D3D11_QUERY_EVENT,
                MiscFlags: 0,
            },
            Some(&mut query),
        )?
    };
    let luid = target.Adapter()?.Id()?;
    Ok(Scanout {
        device,
        source,
        textures,
        scanouts,
        pool,
        query: query.unwrap(),
        next: 0,
        width: w,
        height: h,
        refresh: hz,
        adapter_luid: (luid.LowPart, luid.HighPart),
        _manager: manager,
    })
}

impl Scanout {
    pub fn wait_vblank(&self) -> windows::core::Result<()> {
        self.device.WaitForVBlank(&self.source)
    }
    /// Copy `src` into the next primary and queue it for scanout on the next vblank.
    pub fn show(
        &mut self,
        ctx: &ID3D11DeviceContext,
        src: &ID3D11Texture2D,
    ) -> windows::core::Result<()> {
        let i = self.next;
        unsafe {
            let mut sd = D3D11_TEXTURE2D_DESC::default();
            src.GetDesc(&mut sd);
            if sd.Width == self.width && sd.Height == self.height {
                ctx.CopyResource(&self.textures[i], src);
            } else {
                // MVP: top-left crop when sizes differ (scaling comes with the shader pass).
                let b = D3D11_BOX {
                    left: 0,
                    top: 0,
                    front: 0,
                    right: sd.Width.min(self.width),
                    bottom: sd.Height.min(self.height),
                    back: 1,
                };
                ctx.CopySubresourceRegion(&self.textures[i], 0, 0, 0, 0, src, 0, Some(&b));
            }
            ctx.End(&self.query);
            ctx.Flush();
            let mut done = BOOL(0);
            loop {
                // "Not ready" is a success code; an error is a lost device, which never gets done.
                ctx.GetData(
                    &self.query,
                    Some(&mut done as *mut BOOL as *mut _),
                    std::mem::size_of::<BOOL>() as u32,
                    0,
                )?;
                if done.as_bool() {
                    break;
                }
                std::thread::yield_now();
            }
        }
        let task = self.pool.CreateTask()?;
        task.SetScanout(&self.scanouts[i])?;
        let _ = self.pool.TryExecuteTask(&task)?;
        self.next ^= 1;
        Ok(())
    }
}
