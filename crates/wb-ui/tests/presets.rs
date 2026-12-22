//! The preset editor's own helpers (#40); the editing itself is tested in wb-core.
use wb_core::preset::Mode;
use wb_ui::presets::mode_of_size;

#[test]
fn a_new_size_keeps_the_nearest_rate_it_offers() {
    let mode = |width, height, hz_milli| Mode {
        width,
        height,
        hz_milli,
    };
    let modes = [
        mode(1920, 1080, 60_000),
        mode(3840, 2160, 30_000),
        mode(3840, 2160, 50_000),
    ];
    assert_eq!(mode_of_size(&modes, 3840, 2160, 60_000), Some(modes[2]));
    assert_eq!(mode_of_size(&modes, 3840, 2160, 25_000), Some(modes[1]));
    assert_eq!(mode_of_size(&modes, 1280, 720, 60_000), None);
}
