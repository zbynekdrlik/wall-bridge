//! The few things the overview of the sockets needs from a display's EDID (#47): which display
//! it is, its name, and the best picture it takes. A display that gives no valid base block says
//! nothing here.

use crate::preset::Mode;
use serde::{Deserialize, Serialize};

const BLOCK: usize = 128;
const DETAILED: usize = 18;
/// The four 18-byte descriptors of the base block; the first is the preferred timing.
const DESCRIPTORS: std::ops::Range<usize> = 54..126;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edid {
    /// Display.Core's StableMonitorId without its last part: vendor and product, the serial
    /// number in decimal, week and year ("GSM7794575846_01_07EA_").
    pub key: String,
    /// What the display calls itself.
    pub name: Option<String>,
    /// The preferred size at the highest rate that the display lists for it.
    pub best: Option<Mode>,
}

impl Edid {
    pub fn parse(bytes: &[u8]) -> Option<Edid> {
        let base = bytes.get(..BLOCK)?;
        if base[..8] != [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0] {
            return None;
        }
        let vendor = u16::from_be_bytes([base[8], base[9]]);
        let letter = |shift: u16| char::from(b'@' + (vendor >> shift & 0x1f) as u8);
        let product = u16::from_le_bytes([base[10], base[11]]);
        let serial = u32::from_le_bytes([base[12], base[13], base[14], base[15]]);
        let (week, year) = (base[16], 1990 + u32::from(base[17]));
        let descriptors = || base[DESCRIPTORS].as_chunks::<DETAILED>().0.iter();
        let key = format!(
            "{}{}{}{product:04X}{serial}_{week:02X}_{year:04X}_",
            letter(10),
            letter(5),
            letter(0)
        );
        Some(Edid {
            key,
            name: descriptors().find_map(name),
            best: best(descriptors().map_while(detailed), &bytes[BLOCK..]),
        })
    }
}

/// `timings` are those of the base block, `extensions` the blocks behind it.
fn best(timings: impl Iterator<Item = Timing>, extensions: &[u8]) -> Option<Mode> {
    let mut all: Vec<Timing> = timings.collect();
    let first = all.first()?.mode;
    for block in extensions
        .as_chunks::<BLOCK>()
        .0
        .iter()
        .filter(|b| b[0] == 0x02)
    {
        // Data blocks from byte 4 to `start`, detailed timings from there.
        let start = usize::from(block[2]);
        let mut data = block.get(4..start.min(BLOCK)).unwrap_or_default();
        while let Some((&head, rest)) = data.split_first() {
            let (body, next) = rest.split_at(usize::from(head & 0x1f).min(rest.len()));
            if head >> 5 == 2 {
                let codes = body.iter().filter_map(|&code| video_code(code));
                all.extend(codes.map(|mode| Timing {
                    mode,
                    interlaced: false,
                }));
            }
            data = next;
        }
        if start >= 4 {
            let timings = block.get(start..BLOCK - 1).unwrap_or_default();
            all.extend(timings.as_chunks::<DETAILED>().0.iter().map_while(detailed));
        }
    }
    let same = |m: &Mode| (m.width, m.height) == (first.width, first.height);
    all.iter()
        .filter(|t| !t.interlaced)
        .map(|t| t.mode)
        .filter(same)
        .max_by_key(|m| m.hz_milli)
}

struct Timing {
    mode: Mode,
    interlaced: bool,
}

/// `None` = not a timing (its clock is 0).
fn detailed(d: &[u8; DETAILED]) -> Option<Timing> {
    let clock = u64::from(u16::from_le_bytes([d[0], d[1]])) * 10_000;
    // Two 12-bit numbers: the low bytes, then a byte with both high halves.
    let pair = |i: usize| {
        let (high, low) = (u32::from(d[i + 2]), |b: u8| u32::from(b));
        (
            low(d[i]) + (high >> 4) * 256,
            low(d[i + 1]) + (high & 15) * 256,
        )
    };
    let ((width, h_blank), (height, v_blank)) = (pair(2), pair(5));
    if width == 0 || height == 0 {
        return None;
    }
    let total = u64::from(width + h_blank) * u64::from(height + v_blank);
    if clock == 0 {
        return None;
    }
    Some(Timing {
        mode: Mode {
            width,
            height,
            hz_milli: u32::try_from(clock * 1000 / total).ok()?,
        },
        interlaced: d[17] & 0x80 != 0,
    })
}

/// The display's name, when this descriptor is the one with it.
fn name(d: &[u8; DETAILED]) -> Option<String> {
    let text = d.strip_prefix(&[0, 0, 0, 0xfc, 0])?;
    let text = text.split(|&b| b == b'\n').next().unwrap_or_default();
    let text = String::from_utf8_lossy(text).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// CTA-861's codes of the sizes a screen or LED processor prefers. 60 Hz also stands for 59.94.
/// 4096 is left out: a preferred size has 12 bits.
pub fn video_code(code: u8) -> Option<Mode> {
    // Up to 64 the top bit only marks a native mode.
    let code = if (129..=192).contains(&code) {
        code & 0x7f
    } else {
        code
    };
    let (width, height, hz) = match code {
        60 | 65 => (1280, 720, 24),
        61 | 66 => (1280, 720, 25),
        62 | 67 => (1280, 720, 30),
        19 | 68 => (1280, 720, 50),
        4 | 69 => (1280, 720, 60),
        41 | 70 => (1280, 720, 100),
        47 | 71 => (1280, 720, 120),
        32 | 72 => (1920, 1080, 24),
        33 | 73 => (1920, 1080, 25),
        34 | 74 => (1920, 1080, 30),
        31 | 75 => (1920, 1080, 50),
        16 | 76 => (1920, 1080, 60),
        64 | 77 => (1920, 1080, 100),
        63 | 78 => (1920, 1080, 120),
        86 => (2560, 1080, 24),
        87 => (2560, 1080, 25),
        88 => (2560, 1080, 30),
        89 => (2560, 1080, 50),
        90 => (2560, 1080, 60),
        91 => (2560, 1080, 100),
        92 => (2560, 1080, 120),
        93 | 103 => (3840, 2160, 24),
        94 | 104 => (3840, 2160, 25),
        95 | 105 => (3840, 2160, 30),
        96 | 106 => (3840, 2160, 50),
        97 | 107 => (3840, 2160, 60),
        117 | 119 => (3840, 2160, 100),
        118 | 120 => (3840, 2160, 120),
        _ => return None,
    };
    Some(Mode {
        width,
        height,
        hz_milli: hz * 1000,
    })
}
