use wb_core::spout_wire::{parse_info, parse_names, INFO_LEN, NAME_SLOT};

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

mod held_content {
    use wb_core::spout_wire::{Content, Signature};

    /// What a picture shows whose R, G and B lie between `lo` and `hi`.
    fn shows(lo: [u32; 3], hi: [u32; 3]) -> Content {
        Signature::from_words([7, 9, lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]]).content()
    }

    #[test]
    fn all_black_is_black() {
        assert_eq!(shows([0; 3], [0; 3]), Content::Black);
        // Video black with noise, at the threshold.
        assert_eq!(shows([0; 3], [16; 3]), Content::Black);
    }

    #[test]
    fn one_colour_above_black_is_solid() {
        assert_eq!(shows([17; 3], [17; 3]), Content::Solid);
        assert_eq!(shows([10, 10, 200], [10, 10, 200]), Content::Solid);
        // Noise of up to 4 per channel still counts as one colour.
        assert_eq!(shows([98; 3], [102; 3]), Content::Solid);
    }

    #[test]
    fn varied_content_is_image() {
        for c in 0..3 {
            let mut hi = [100; 3];
            hi[c] = 105;
            assert_eq!(shows([100; 3], hi), Content::Image, "channel {c}");
            let mut hi = [0; 3];
            hi[c] = 17; // one value above black
            assert_eq!(shows([0; 3], hi), Content::Image, "channel {c}");
        }
    }

    #[test]
    fn a_picture_without_pixels_is_unknown() {
        assert_eq!(
            Signature::from_words(Signature::START).content(),
            Content::Unknown
        );
    }

    #[test]
    fn the_sums_tell_pictures_of_the_same_colours_apart() {
        let with = |s0, s1| Signature::from_words([s0, s1, 0, 0, 0, 255, 255, 255]);
        assert_eq!(with(1, 2), with(1, 2));
        assert_ne!(with(1, 2), with(3, 2));
        assert_ne!(with(1, 2), with(1, 3));
    }

    #[test]
    fn labels() {
        assert_eq!(Content::Black.label(), "black");
        assert_eq!(Content::Solid.label(), "solid");
        assert_eq!(Content::Image.label(), "image");
        assert_eq!(Content::Unknown.label(), "?");
    }
}
