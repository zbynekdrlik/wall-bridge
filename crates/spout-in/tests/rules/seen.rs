use spout_in::Crop;

#[test]
fn a_crop_is_cut_to_the_picture_that_really_came() {
    let c = Crop {
        x: 1920,
        y: 1080,
        width: 1920,
        height: 1080,
    };
    assert_eq!(c.within(3840, 2160), Some(c));
    assert_eq!(
        c.within(2880, 1620),
        Some(Crop {
            x: 1920,
            y: 1080,
            width: 960,
            height: 540,
        })
    );
    // The slice starts at or past the picture's edge: nothing to show.
    assert_eq!(c.within(1920, 2160), None);
    assert_eq!(c.within(3840, 1080), None);
}

#[test]
fn a_crop_near_the_number_limit_does_not_overflow() {
    let c = Crop {
        x: 10,
        y: 10,
        width: u32::MAX,
        height: u32::MAX,
    };
    assert_eq!(
        c.within(100, 50),
        Some(Crop {
            x: 10,
            y: 10,
            width: 90,
            height: 40,
        })
    );
}
