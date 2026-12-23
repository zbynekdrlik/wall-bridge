//! What a display says about itself (#47). The bytes are those of the wall's HDMI panel on SNV.
use wb_core::edid::Edid;
use wb_core::preset::Mode;

/// LG ULTRAWIDE, read from the card on 23.12.2026. It also lists 2560x1440 and
/// 3840x2160.
pub const LG: &str = "00ffffffffffff001e6d947766c908000124010380502278eea5e5a8554aa0250f5054210800d1c00101010101010101010101010101cd4600a0a0381f4030203a00204f3100001a023a801871382d40582c4500204f3100001e000000fd0038641e731e010a202020202020000000fc004c4720554c545241574944450a018a020331f323090707830100004b101f2220041203015d5e5f6d030c001000b83c200060010203e305c000e60605016060502d75008ca0381f400820c800204f3100001a295900a0a038274030203a00204f3100001a565e00a0a0a0295030203500204f3100001a000000ff003630314e54524c47583834360a00000000000058";

pub fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

/// The LG with another serial number, as the wall's other panels.
pub fn lg(serial: u32) -> Vec<u8> {
    let mut b = bytes(LG);
    b[12..16].copy_from_slice(&serial.to_le_bytes());
    b
}

/// The mode's size and its rate in whole Hz.
fn rough(m: Option<Mode>) -> Option<(u32, u32, u32)> {
    m.map(|m| (m.width, m.height, (m.hz_milli + 500) / 1000))
}

/// An 18-byte detailed timing with this clock (10 kHz) and 100 × 10 blanking.
fn detailed(clock: u16, w: u32, h: u32, flags: u8) -> [u8; 18] {
    let mut d = [0u8; 18];
    d[..2].copy_from_slice(&clock.to_le_bytes());
    (d[2], d[3], d[4]) = (w as u8, 100, ((w >> 8) << 4) as u8);
    (d[5], d[6], d[7]) = (h as u8, 10, ((h >> 8) << 4) as u8);
    d[17] = flags;
    d
}

/// A display that prefers `w` × `h`, with an extension of these data blocks and timings.
fn made(first: [u8; 18], data: &[u8], timings: &[[u8; 18]]) -> Vec<u8> {
    let mut b = bytes(LG)[..128].to_vec();
    b[54..72].copy_from_slice(&first);
    b[72..126].fill(0);
    let mut ext = vec![0x02, 0x03, 4 + data.len() as u8, 0];
    ext.extend(data);
    ext.extend(timings.iter().flatten());
    ext.resize(128, 0);
    b.extend(ext);
    b
}

#[test]
fn the_wall_panel_is_read() {
    let e = Edid::parse(&bytes(LG)).unwrap();
    assert_eq!(e.name.as_deref(), Some("LG ULTRAWIDE"));
    assert_eq!(e.key, "GSM7794575846_01_07EA_");
    // Display.Core's id of the same panel.
    assert!("GSM7794575846_01_07EA_8A".starts_with(&e.key));
    // Its timings of that size are 59.978, 74.991 and 100 Hz. Not the bigger pictures it takes.
    assert_eq!(
        e.best,
        Some(Mode {
            width: 2560,
            height: 1080,
            hz_milli: 100_000
        })
    );
    let other = Edid::parse(&lg(551_252)).unwrap();
    assert_eq!(other.key, "GSM7794551252_01_07EA_");
}

#[test]
fn week_and_year_are_hexadecimal_as_windows_writes_them() {
    let mut b = lg(551_252);
    (b[16], b[17]) = (11, 35);
    // SNV: GSM7794551252_0B_07E9_F3.
    assert_eq!(Edid::parse(&b).unwrap().key, "GSM7794551252_0B_07E9_");
}

#[test]
fn the_base_block_alone_is_enough() {
    let e = Edid::parse(&bytes(LG)[..128]).unwrap();
    assert_eq!(rough(e.best), Some((2560, 1080, 60)));
}

#[test]
fn what_is_no_edid_is_not_read() {
    let good = bytes(LG);
    assert!(Edid::parse(&good[..127]).is_none());
    assert!(Edid::parse(&[]).is_none());
    let mut bad = good.clone();
    bad[0] = 1;
    assert!(Edid::parse(&bad).is_none());
    assert!(Edid::parse(&[0; 256]).is_none());
}

#[test]
fn a_display_without_a_name_or_a_timing_has_none() {
    let e = Edid::parse(&made([0; 18], &[], &[])).unwrap();
    assert_eq!((e.name, e.best), (None, None));
    // A blank name is none.
    let mut b = made([0; 18], &[], &[]);
    b[72..90].copy_from_slice(b"\0\0\0\xfc\0\n            ");
    assert_eq!(Edid::parse(&b).unwrap().name, None);
    b[72..90].copy_from_slice(b"\0\0\0\xfc\0ABCDEFGHIJKLM");
    assert_eq!(
        Edid::parse(&b).unwrap().name.as_deref(),
        Some("ABCDEFGHIJKLM")
    );
}

#[test]
fn video_codes_raise_the_rate_of_the_preferred_size_only() {
    let hz = |w: u32, h: u32, clock: u16, codes: &[u8]| {
        let mut data = vec![0x40 | codes.len() as u8];
        data.extend(codes);
        // An audio block before it is skipped.
        let data = [&[0x23, 9, 7, 7], &data[..]].concat();
        rough(
            Edid::parse(&made(detailed(clock, w, h, 0x1a), &data, &[]))
                .unwrap()
                .best,
        )
    };
    // 1920 × 1080 at 50 Hz by its timing.
    let fhd = |codes: &[u8]| hz(1920, 1080, 11_009, codes).unwrap();
    assert_eq!(fhd(&[]), (1920, 1080, 50));
    assert_eq!(fhd(&[32, 33, 34]), (1920, 1080, 50));
    assert_eq!(fhd(&[16]), (1920, 1080, 60));
    // Bit 7 marks a native mode.
    assert_eq!(fhd(&[0x80 | 16]), (1920, 1080, 60));
    assert_eq!(fhd(&[16, 64]), (1920, 1080, 100));
    assert_eq!(fhd(&[63, 16]), (1920, 1080, 120));
    assert_eq!(fhd(&[78]), (1920, 1080, 120));
    // Other sizes, an interlaced and an unknown code.
    assert_eq!(fhd(&[4, 97, 5, 0, 127, 255]), (1920, 1080, 50));
    // 4K at 30 Hz by its timing.
    let uhd = |codes: &[u8]| hz(3840, 2160, 25_650, codes).unwrap();
    assert_eq!(uhd(&[95]), (3840, 2160, 30));
    assert_eq!(uhd(&[97]), (3840, 2160, 60));
    assert_eq!(uhd(&[107]), (3840, 2160, 60));
    // Codes above 192 have no native mark.
    assert_eq!(uhd(&[118, 199]), (3840, 2160, 120));
    assert_eq!(hz(1280, 720, 5_037, &[47]), Some((1280, 720, 120)));
    assert_eq!(hz(2560, 1080, 8_698, &[92]), Some((2560, 1080, 120)));
}

#[test]
fn every_video_code_has_the_rate_of_its_place() {
    use wb_core::edid::video_code;
    let m = |code| video_code(code).map(|m| (m.width, m.height, m.hz_milli / 1000));
    let rows: [(&[u8], (u32, u32)); 7] = [
        (&[60, 61, 62, 19, 4, 41, 47], (1280, 720)),
        (&[65, 66, 67, 68, 69, 70, 71], (1280, 720)),
        (&[32, 33, 34, 31, 16, 64, 63], (1920, 1080)),
        (&[72, 73, 74, 75, 76, 77, 78], (1920, 1080)),
        (&[86, 87, 88, 89, 90, 91, 92], (2560, 1080)),
        (&[93, 94, 95, 96, 97, 117, 118], (3840, 2160)),
        (&[103, 104, 105, 106, 107, 119, 120], (3840, 2160)),
    ];
    for (codes, (w, h)) in rows {
        for (code, hz) in codes.iter().zip([24, 25, 30, 50, 60, 100, 120]) {
            assert_eq!(m(*code), Some((w, h, hz)), "{code}");
        }
    }
    for other in [0, 1, 5, 20, 79, 98, 121, 127, 218] {
        assert_eq!(m(other), None, "{other}");
    }
}

#[test]
fn a_faster_timing_of_the_extension_counts_and_an_interlaced_one_does_not() {
    let first = detailed(11_009, 1920, 1080, 0x1a);
    let best = |t: &[[u8; 18]]| {
        let b = made(first, &[], t);
        rough(Edid::parse(&b).unwrap().best).unwrap().2
    };
    let fast = detailed(13_211, 1920, 1080, 0x1a);
    assert_eq!(best(&[]), 50);
    assert_eq!(best(&[fast]), 60);
    assert_eq!(best(&[detailed(5_037, 1280, 720, 0x1a), fast]), 60);
    assert_eq!(best(&[detailed(13_211, 1920, 1080, 0x9a)]), 50);
    // The list ends at the first entry without a clock.
    assert_eq!(best(&[[0; 18], fast]), 50);
}

#[test]
fn a_damaged_extension_is_read_as_far_as_it_goes() {
    let first = detailed(11_009, 1920, 1080, 0x1a);
    let best = |change: &dyn Fn(&mut [u8])| {
        let mut b = made(first, &[0x41, 16], &[detailed(26_422, 1920, 1080, 0x1a)]);
        change(&mut b[128..]);
        rough(Edid::parse(&b).unwrap().best).unwrap().2
    };
    assert_eq!(best(&|_| {}), 120);
    // Another kind of extension.
    assert_eq!(best(&|e| e[0] = 0x70), 50);
    // No data blocks and no timings.
    assert_eq!(best(&|e| e[2] = 0), 50);
    // The timings would start behind the end: only the codes are there.
    assert_eq!(best(&|e| e[2] = 200), 60);
    // A block longer than the rest.
    assert_eq!(best(&|e| e[4] = 0x5f), 120);
}

#[test]
fn a_timing_counts_its_whole_blanking() {
    // 1920 × 1080 at 60 Hz as in the standard: 2200 × 1125 with the blanking.
    let mut d = detailed(14_850, 1920, 1080, 0x1a);
    (d[3], d[4]) = (0x18, 0x71);
    d[6] = 45;
    let best = |d| Edid::parse(&made(d, &[], &[])).unwrap().best;
    assert_eq!(best(d).unwrap().hz_milli, 60_000);
    // A clock without a size is no timing.
    let mut empty = [0; 18];
    empty[0] = 1;
    assert_eq!(best(empty), None);
    for (w, h) in [(0, 1080), (1920, 0)] {
        assert_eq!(best(detailed(100, w, h, 0x1a)), None);
    }
}

#[test]
fn a_timing_does_not_reach_into_the_checksum() {
    let mut b = made(detailed(11_009, 1920, 1080, 0x1a), &[], &[]);
    b[128 + 2] = 110;
    b[128 + 110..].copy_from_slice(&detailed(13_211, 1920, 1080, 0x1a));
    assert_eq!(rough(Edid::parse(&b).unwrap().best), Some((1920, 1080, 50)));
}
