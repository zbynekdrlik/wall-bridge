//! The card's output sockets and the displays on them, read from nvapi64.dll (#47). It works
//! while the wall is joined and off the Windows desktop, where Windows shows one display.
//!
//! [`Sockets::list`] costs 130-270 ms, so it is called once. [`Sockets::read`] takes 7 ms for
//! seven ids. Never call either in the engine's process (#34): the questions can hold up the
//! picture there, from another process they cost a running wall no refresh.

use wb_core::preset::Mode;

const fn version<T>(number: u32) -> u32 {
    std::mem::size_of::<T>() as u32 | (number << 16)
}

/// NV_GPU_DISPLAYIDS v3.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RawDisplayId {
    pub version: u32,
    pub signal: u32,
    pub display_id: u32,
    pub flags: u32,
}

impl Default for RawDisplayId {
    fn default() -> Self {
        RawDisplayId {
            version: version::<RawDisplayId>(3),
            signal: 0,
            display_id: 0,
            flags: 0,
        }
    }
}

/// Bytes of an EDID that one call gives.
pub const EDID_PAGE: usize = 256;

/// NV_EDID v3.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RawEdid {
    pub version: u32,
    pub data: [u8; EDID_PAGE],
    /// Of the whole EDID.
    pub size: u32,
    /// Changes when another display answers.
    pub edid_id: u32,
    pub offset: u32,
}

impl Default for RawEdid {
    fn default() -> Self {
        RawEdid {
            version: version::<RawEdid>(3),
            data: [0; EDID_PAGE],
            size: 0,
            edid_id: 0,
            offset: 0,
        }
    }
}

/// NV_TIMING_INPUT v1; all zero after the version = the timing in use now.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RawTimingInput {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub rate: f32,
    pub flags: [u32; 3],
    /// NV_TIMING_OVERRIDE; 0 = NV_TIMING_OVERRIDE_CURRENT.
    pub kind: u32,
}

impl Default for RawTimingInput {
    fn default() -> Self {
        RawTimingInput {
            version: version::<RawTimingInput>(1),
            width: 0,
            height: 0,
            rate: 0.0,
            flags: [0; 3],
            kind: 0,
        }
    }
}

/// NV_TIMING.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RawTiming {
    pub h_visible: u16,
    /// Border, front porch, sync width, total, polarity.
    pub h_rest: [u16; 5],
    pub v_visible: u16,
    /// The same for the lines.
    pub v_rest: [u16; 5],
    pub interlaced: u16,
    /// In 10 kHz.
    pub pixel_clock: u32,
    pub flag: u32,
    pub rate: u16,
    /// Refresh rate in mHz.
    pub rate_milli: u32,
    pub aspect: u32,
    pub repeated: u16,
    pub status: u32,
    pub name: [u8; 40],
}

impl Default for RawTiming {
    fn default() -> Self {
        RawTiming {
            h_visible: 0,
            h_rest: [0; 5],
            v_visible: 0,
            v_rest: [0; 5],
            interlaced: 0,
            pixel_clock: 0,
            flag: 0,
            rate: 0,
            rate_milli: 0,
            aspect: 0,
            repeated: 0,
            status: 0,
            name: [0; 40],
        }
    }
}

impl RawTiming {
    pub fn mode(&self) -> Option<Mode> {
        let m = Mode {
            width: self.h_visible.into(),
            height: self.v_visible.into(),
            hz_milli: self.rate_milli,
        };
        let read = m.width > 0 && m.height > 0 && m.hz_milli > 0;
        (read && self.interlaced == 0).then_some(m)
    }
}

/// The answer of NvAPI_GPU_GetConnectorInfo. Not in the public header: found through
/// NvAPIWrapper and confirmed on SNV (581.57).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RawConnector {
    pub version: u32,
    pub unknown: u32,
    pub count: u32,
    /// NV_GPU_CONNECTOR_TYPE of the first entry.
    pub connector: u32,
    pub location: u32,
    pub rest: [u32; 6],
}

impl Default for RawConnector {
    fn default() -> Self {
        RawConnector {
            version: version::<RawConnector>(1),
            unknown: 0,
            count: 0,
            connector: 0,
            location: 0,
            rest: [0; 6],
        }
    }
}

impl RawConnector {
    /// (connector type, location)
    pub fn place(&self) -> Option<(u32, u32)> {
        (self.count > 0).then_some((self.connector, self.location))
    }
}

#[cfg(windows)]
mod nv {
    use super::*;
    use crate::nv::{interface, query};
    use std::ffi::c_void;
    use wb_core::edid::Edid;
    use wb_core::sockets::{Display, OutputId, Read};

    type Gpu = *mut c_void;
    type EnumGpus = unsafe extern "C" fn(*mut Gpu, *mut u32) -> i32;
    type AllDisplayIds = unsafe extern "C" fn(Gpu, *mut RawDisplayId, *mut u32) -> i32;
    type OutputOfId = unsafe extern "C" fn(u32, *mut Gpu, *mut u32) -> i32;
    type ConnectorInfo = unsafe extern "C" fn(Gpu, u32, *mut RawConnector) -> i32;
    type GetEdid = unsafe extern "C" fn(Gpu, u32, *mut RawEdid) -> i32;
    type GetTiming = unsafe extern "C" fn(u32, *const RawTimingInput, *mut RawTiming) -> i32;

    const ID_ENUM_GPUS: u32 = 0xE5AC_921F;
    const ID_ALL_DISPLAY_IDS: u32 = 0x7852_10A2;
    const ID_OUTPUT_OF_ID: u32 = 0x112B_A1A5;
    const ID_CONNECTOR_INFO: u32 = 0x4ECA_2C10;
    const ID_GET_EDID: u32 = 0x37D3_2E69;
    const ID_GET_TIMING: u32 = 0x1751_67E9;

    /// NVAPI_MAX_PHYSICAL_GPUS.
    const MAX_GPUS: usize = 64;
    /// What GetEDID answers for an id without a display.
    const NO_DISPLAY: i32 = -121;

    pub struct Sockets {
        gpu: Gpu,
        all_display_ids: AllDisplayIds,
        /// Both are needed for the name of a socket.
        connector: Option<(OutputOfId, ConnectorInfo)>,
        get_edid: GetEdid,
        get_timing: GetTiming,
    }

    // SAFETY: the handle and the functions belong to the driver, not to a thread, and NVAPI may be
    // called from any thread.
    unsafe impl Send for Sockets {}

    fn done(what: &str, code: i32) -> Result<(), String> {
        match code {
            0 => Ok(()),
            _ => Err(format!("{what} = {code}")),
        }
    }

    impl Sockets {
        /// The first card's; SNV has one.
        pub fn load() -> Result<Sockets, String> {
            unsafe {
                let qi = query()?;
                let enum_gpus: EnumGpus = std::mem::transmute(interface(qi, ID_ENUM_GPUS)?);
                let (mut gpus, mut n) = ([std::ptr::null_mut(); MAX_GPUS], 0u32);
                done("EnumPhysicalGPUs", enum_gpus(gpus.as_mut_ptr(), &mut n))?;
                if n == 0 {
                    return Err("no NVIDIA card".into());
                }
                let connector = || -> Result<(OutputOfId, ConnectorInfo), String> {
                    Ok((
                        std::mem::transmute::<*const c_void, OutputOfId>(interface(
                            qi,
                            ID_OUTPUT_OF_ID,
                        )?),
                        std::mem::transmute::<*const c_void, ConnectorInfo>(interface(
                            qi,
                            ID_CONNECTOR_INFO,
                        )?),
                    ))
                };
                Ok(Sockets {
                    gpu: gpus[0],
                    all_display_ids: std::mem::transmute::<*const c_void, AllDisplayIds>(
                        interface(qi, ID_ALL_DISPLAY_IDS)?,
                    ),
                    connector: connector()
                        .inspect_err(|e| tracing::warn!(err = %e, "the sockets have no names"))
                        .ok(),
                    get_edid: std::mem::transmute::<*const c_void, GetEdid>(interface(
                        qi,
                        ID_GET_EDID,
                    )?),
                    get_timing: std::mem::transmute::<*const c_void, GetTiming>(interface(
                        qi,
                        ID_GET_TIMING,
                    )?),
                })
            }
        }

        /// Every display id of the card, with a display or without.
        pub fn list(&self) -> Result<Vec<OutputId>, String> {
            let ask = |ids: *mut RawDisplayId, n: &mut u32| {
                let code = unsafe { (self.all_display_ids)(self.gpu, ids, n) };
                done("GetAllDisplayIds", code)
            };
            let mut n = 0u32;
            ask(std::ptr::null_mut(), &mut n)?;
            let mut raw = vec![RawDisplayId::default(); n as usize];
            if !raw.is_empty() {
                ask(raw.as_mut_ptr(), &mut n)?;
                raw.truncate(n as usize);
            }
            let connector = |id| {
                self.connector_of(id)
                    .inspect_err(|e| tracing::warn!(id, err = %e, "socket not known"))
                    .ok()
                    .flatten()
            };
            Ok(raw
                .iter()
                .map(|r| OutputId {
                    id: r.display_id,
                    connector: connector(r.display_id),
                })
                .collect())
        }

        fn connector_of(&self, id: u32) -> Result<Option<(u32, u32)>, String> {
            let Some((output_of_id, connector_info)) = self.connector else {
                return Ok(None);
            };
            let (mut gpu, mut output) = (std::ptr::null_mut(), 0u32);
            let mut info = RawConnector::default();
            unsafe {
                done(
                    "GetGpuAndOutputIdFromDisplayId",
                    output_of_id(id, &mut gpu, &mut output),
                )?;
                done(
                    "GetConnectorInfo",
                    connector_info(self.gpu, output, &mut info),
                )?;
            }
            Ok(info.place())
        }

        /// The displays that are there now, and the ids that answered with an error. It fails
        /// when all of them did.
        pub fn read(&self, ids: &[OutputId]) -> Read {
            let (mut out, mut errors) = (vec![], vec![]);
            for &OutputId { id, .. } in ids {
                match self.edid(id) {
                    Ok(None) => {}
                    Ok(Some(edid)) => out.push(Display {
                        id,
                        answered: true,
                        edid: Edid::parse(&edid),
                        now: self.timing(id),
                    }),
                    Err(e) => {
                        tracing::debug!(id, err = %e, "no answer about a socket");
                        out.push(Display {
                            id,
                            answered: false,
                            edid: None,
                            now: None,
                        });
                        errors.push(e);
                    }
                }
            }
            if errors.len() == ids.len() {
                return Err(errors.pop().unwrap_or("the card has no display ids".into()));
            }
            Ok(out)
        }

        /// `None` = no display.
        fn edid(&self, id: u32) -> Result<Option<Vec<u8>>, String> {
            let mut out = vec![];
            let mut first = None;
            loop {
                let mut page = RawEdid {
                    offset: out.len() as u32,
                    ..Default::default()
                };
                let code = unsafe { (self.get_edid)(self.gpu, id, &mut page) };
                if code == NO_DISPLAY {
                    return Ok(None);
                }
                done("GetEDID", code)?;
                if *first.get_or_insert(page.edid_id) != page.edid_id {
                    return Err("GetEDID: the display changed during the read".into());
                }
                let left = (page.size as usize).saturating_sub(out.len());
                out.extend(&page.data[..left.min(EDID_PAGE)]);
                if left <= EDID_PAGE {
                    return Ok(Some(out));
                }
            }
        }

        /// `None` = nothing is sent to it, or the driver did not say.
        fn timing(&self, id: u32) -> Option<Mode> {
            let mut t = RawTiming::default();
            let code = unsafe { (self.get_timing)(id, &RawTimingInput::default(), &mut t) };
            (code == 0).then(|| t.mode()).flatten()
        }
    }
}

#[cfg(windows)]
pub use nv::Sockets;
