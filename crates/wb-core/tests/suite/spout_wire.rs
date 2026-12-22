use wb_core::preset::Crop;
use wb_core::spout_wire::{
    parse_info, parse_names, sample_boxes, sample_boxes_in, INFO_LEN, NAME_SLOT, SAMPLES,
};

fn info_bytes(handle: u32, w: u32, h: u32, format: u32) -> Vec<u8> {
    let mut b = vec![0u8; INFO_LEN];
    b[0..4].copy_from_slice(&handle.to_le_bytes());
    b[4..8].copy_from_slice(&w.to_le_bytes());
    b[8..12].copy_from_slice(&h.to_le_bytes());
    b[12..16].copy_from_slice(&format.to_le_bytes());
    b
}

#[test]
fn info_is_280_bytes() {
    assert_eq!(INFO_LEN, 280);
}

#[test]
fn parses_texture_info() {
    let i = parse_info(&info_bytes(0x4000_2c42, 7680, 1080, 87)).unwrap();
    assert_eq!(i.handle, 0x4000_2c42);
    assert_eq!((i.width, i.height, i.format), (7680, 1080, 87));
}

#[test]
fn short_or_empty_info_is_none() {
    assert!(parse_info(&info_bytes(1, 7680, 1080, 87)[..279]).is_none());
    // A zero handle or zero size is a sender that has not published a texture yet.
    assert!(parse_info(&info_bytes(0, 7680, 1080, 87)).is_none());
    assert!(parse_info(&info_bytes(1, 0, 1080, 87)).is_none());
    assert!(parse_info(&info_bytes(1, 7680, 0, 87)).is_none());
}

fn names_bytes(names: &[&str]) -> Vec<u8> {
    let mut b = vec![0u8; NAME_SLOT * 64];
    for (k, n) in names.iter().enumerate() {
        b[k * NAME_SLOT..k * NAME_SLOT + n.len()].copy_from_slice(n.as_bytes());
    }
    b
}

#[test]
fn parses_sender_names_until_empty_slot() {
    let b = names_bytes(&["Arena - Screen 2", "SP-program-MAX"]);
    assert_eq!(parse_names(&b), vec!["Arena - Screen 2", "SP-program-MAX"]);
}

#[test]
fn names_stop_at_buffer_end() {
    let b = names_bytes(&["A", "B"]);
    assert_eq!(parse_names(&b[..NAME_SLOT + 10]), vec!["A"]);
    assert!(parse_names(&[]).is_empty());
}

#[test]
fn full_width_name_has_no_terminator() {
    let mut b = vec![b'x'; NAME_SLOT];
    b.extend(vec![0u8; NAME_SLOT]);
    assert_eq!(parse_names(&b), vec!["x".repeat(NAME_SLOT)]);
}

#[test]
fn sample_boxes_spread_inside_the_frame() {
    let boxes = sample_boxes(7680, 1080);
    assert_eq!(boxes.len(), SAMPLES as usize);
    assert_eq!(boxes[0], (240, 135)); // MVP: x = (2k+1) w / 32, y = ((k % 4) * 2 + 1) h / 8
    assert_eq!(boxes[4], (2160, 135)); // the y pattern repeats every 4 boxes
    assert_eq!(boxes[5], (2640, 405));
    assert_eq!(boxes[15], (7440, 945));
    for &(x, y) in &boxes {
        assert!(x + 8 <= 7680 && y + 8 <= 1080);
    }
}

#[test]
fn sample_boxes_clamp_on_tiny_frames() {
    for &(x, y) in &sample_boxes(16, 8) {
        assert!(x <= 8 && y == 0, "({x},{y})");
    }
}

#[test]
fn a_slice_is_probed_inside_itself_only() {
    let slice = Crop {
        x: 1920,
        y: 1080,
        width: 1920,
        height: 1080,
    };
    let boxes = sample_boxes_in(slice);
    assert_eq!(boxes.len(), SAMPLES as usize);
    assert_eq!(boxes[0], (1980, 1215));
    for &(x, y) in &boxes {
        assert!((1920..=3832).contains(&x) && (1080..=2152).contains(&y));
    }
    // The whole picture as a slice is probed as it always was.
    let whole = Crop {
        x: 0,
        y: 0,
        width: 7680,
        height: 1080,
    };
    assert_eq!(sample_boxes_in(whole), sample_boxes(7680, 1080));
}

mod held_content {
    use wb_core::spout_wire::{classify_sig, Content};

    /// BGRA bytes of `n` pixels, all of colour (b, g, r).
    fn px(n: usize, b: u8, g: u8, r: u8) -> Vec<u8> {
        (0..n).flat_map(|_| [b, g, r, 255]).collect()
    }

    #[test]
    fn all_black_is_black() {
        assert_eq!(classify_sig(&px(64, 0, 0, 0)), Content::Black);
        // Video black with a little noise, at the threshold.
        let mut s = px(64, 16, 16, 16);
        s[0] = 0;
        assert_eq!(classify_sig(&s), Content::Black);
    }

    #[test]
    fn one_colour_above_black_is_solid() {
        assert_eq!(classify_sig(&px(64, 17, 17, 17)), Content::Solid);
        assert_eq!(classify_sig(&px(64, 200, 10, 10)), Content::Solid);
        // Noise of up to 4 per channel still counts as one colour.
        let mut s = px(64, 100, 100, 100);
        s[4] = 102;
        s[8] = 98;
        assert_eq!(classify_sig(&s), Content::Solid);
    }

    #[test]
    fn varied_content_is_image() {
        let mut s = px(64, 100, 100, 100);
        s[4] = 105;
        assert_eq!(classify_sig(&s), Content::Image);
        let mut s = px(64, 0, 0, 0);
        s[2] = 17; // one red value above black
        assert_eq!(classify_sig(&s), Content::Image);
    }

    #[test]
    fn alpha_is_ignored_and_empty_is_unknown() {
        let mut s = px(4, 0, 0, 0);
        s[3] = 0;
        s[7] = 128;
        assert_eq!(classify_sig(&s), Content::Black);
        assert_eq!(classify_sig(&[]), Content::Unknown);
        assert_eq!(classify_sig(&[0, 0, 0]), Content::Unknown);
        // A single pixel is enough.
        assert_eq!(classify_sig(&px(1, 0, 0, 0)), Content::Black);
    }

    #[test]
    fn labels() {
        assert_eq!(Content::Black.label(), "black");
        assert_eq!(Content::Solid.label(), "solid");
        assert_eq!(Content::Image.label(), "image");
        assert_eq!(Content::Unknown.label(), "?");
    }
}
