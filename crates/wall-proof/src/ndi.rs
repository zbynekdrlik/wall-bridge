//! Sends pictures over NDI with nstack's library, opened while the program runs. Only for the proof:
//! the wall gets vstack's `av-ndi`, when it is there for Windows (vstack#223).

use gpu_card::Picture;
use libloading::Library;
use std::ffi::{CString, c_char, c_int, c_void};
use std::path::Path;

/// `NDIlib_send_create_t`
#[repr(C)]
struct Wanted {
    name: *const c_char,
    groups: *const c_char,
    clock_video: bool,
    clock_audio: bool,
}

/// `NDIlib_video_frame_v2_t`
#[repr(C)]
struct Frame {
    width: c_int,
    height: c_int,
    points: u32,
    rate: c_int,
    of_seconds: c_int,
    aspect: f32,
    /// 1 is a whole picture, not one of its fields.
    kind: c_int,
    timecode: i64,
    data: *const u8,
    stride: c_int,
    metadata: *const c_char,
    timestamp: i64,
}

/// The library takes the time by itself.
const NOW: i64 = i64::MAX;

pub struct Sender {
    source: *mut c_void,
    send: unsafe extern "C" fn(*mut c_void, *const Frame),
    end: unsafe extern "C" fn(*mut c_void),
    /// Last: the functions are in it.
    _library: Library,
}

// SAFETY: a source may be used from any thread, one at a time.
unsafe impl Send for Sender {}

impl Sender {
    pub fn open(library: &Path, name: &str) -> Result<Sender, String> {
        let failed = |e: libloading::Error| format!("{}: {e}", library.display());
        let name = CString::new(name).map_err(|e| e.to_string())?;
        // SAFETY: it is nstack's library, whose functions have these forms (those of NDI 6).
        unsafe {
            let library = Library::new(library).map_err(failed)?;
            type Start = unsafe extern "C" fn() -> bool;
            type Make = unsafe extern "C" fn(*const Wanted) -> *mut c_void;
            let start = *library
                .get::<Start>(b"NDIlib_initialize\0")
                .map_err(failed)?;
            let make = *library
                .get::<Make>(b"NDIlib_send_create\0")
                .map_err(failed)?;
            let send = *library
                .get(b"NDIlib_send_send_video_v2\0")
                .map_err(failed)?;
            let end = *library.get(b"NDIlib_send_destroy\0").map_err(failed)?;
            if !start() {
                return Err("the library does not start".into());
            }
            let source = make(&Wanted {
                name: name.as_ptr(),
                groups: std::ptr::null(),
                clock_video: false,
                clock_audio: false,
            });
            if source.is_null() {
                return Err(format!("no source {name:?} could be made"));
            }
            Ok(Sender {
                source,
                send,
                end,
                _library: library,
            })
        }
    }

    /// Comes back when the picture is packed.
    pub fn send(&self, picture: &Picture, [width, height]: [u32; 2], rate: u32) {
        let frame = Frame {
            width: width as c_int,
            height: height as c_int,
            points: u32::from_le_bytes(*b"RGBX"),
            rate: rate as c_int,
            of_seconds: 1,
            aspect: 0.0,
            kind: 1,
            timecode: NOW,
            data: picture.rgba().as_ptr(),
            stride: picture.stride() as c_int,
            metadata: std::ptr::null(),
            timestamp: 0,
        };
        // SAFETY: the picture has so many rows of so many bytes, and lives as long as the call.
        unsafe { (self.send)(self.source, &frame) };
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        // SAFETY: nobody uses the source any more.
        unsafe { (self.end)(self.source) };
    }
}
