//! The preset editor's own helpers (#40); the editing itself is tested in wb-core.
use wb_core::config::Config;
use wb_core::preset::{Crop, Mode, PresetFile, Source};
use wb_core::preset_edit::{Inventory, SenderInfo};
use wb_ui::presets::{mode_of_size, sender_size, with_draft};

#[test]
fn a_draft_replaces_its_preset_or_goes_to_the_end() {
    let file = PresetFile::from_config(&Config::default());
    let mut p = file.presets[0].clone();
    p.name = "Akcia".into();
    let added = with_draft(&file, 1, &p);
    assert_eq!(added.active, "SNV");
    assert_eq!(added.presets.len(), 2);
    let renamed = with_draft(&added, 0, &p);
    assert_eq!(renamed.active, "Akcia");
    assert_eq!(renamed.presets.len(), 2);
}

#[test]
fn a_sender_that_is_gone_is_as_large_as_its_slices_reach() {
    let slice = |x, y| Source {
        sender: "4K".into(),
        crop: Some(Crop {
            x,
            y,
            width: 1920,
            height: 1080,
        }),
    };
    let pictures = [slice(0, 1080), slice(1920, 0)];
    let mut inv = Inventory::default();
    assert_eq!(sender_size("4K", &inv, &pictures), (3840, 2160));
    assert_eq!(sender_size("other", &inv, &pictures), (0, 0));
    inv.senders.push(SenderInfo {
        name: "4K".into(),
        width: 1280,
        height: 720,
    });
    assert_eq!(sender_size("4K", &inv, &pictures), (1280, 720));
}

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
