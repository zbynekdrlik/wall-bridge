//! What the page saves while others may have changed the presets (#40).

use wb_core::config::Config;
use wb_core::preset::{Preset, PresetFile};
use wb_core::preset_save::{moved, with_draft, Moved};

fn preset(name: &str) -> Preset {
    let mut p = PresetFile::from_config(&Config::default())
        .presets
        .remove(0);
    p.name = name.into();
    p
}

#[test]
fn a_draft_takes_the_place_of_the_preset_it_was_opened_from() {
    let list = [preset("A"), preset("B"), preset("C")];
    let mut draft = preset("B2");
    draft.outputs[0].source = None;
    let next = with_draft(&list, Some(&list[1]), &draft).unwrap();
    assert_eq!(next, [preset("A"), draft.clone(), preset("C")]);
    let next = with_draft(&list, None, &draft).unwrap();
    assert_eq!(next[..3], list);
    assert_eq!(next[3], draft);
}

#[test]
fn a_preset_that_someone_changed_or_deleted_is_not_overwritten_unasked() {
    let opened = preset("B");
    let mut theirs = opened.clone();
    theirs.outputs[0].source = None;
    let list = [preset("A"), theirs];
    assert_eq!(moved(&list, &opened), Some(Moved::Changed));
    assert_eq!(moved(&list[..1], &opened), Some(Moved::Gone));
    assert_eq!(moved(&list, &preset("A")), None);
    let draft = preset("B");
    assert_eq!(
        with_draft(&list, Some(&opened), &draft),
        Err(Moved::Changed)
    );
    assert_eq!(
        with_draft(&list[..1], Some(&opened), &draft),
        Err(Moved::Gone)
    );
    assert!(Moved::Changed.text().contains("prepíšeš"));
    assert!(Moved::Gone.text().contains("zmazal"));
}
