//! The list of displays taken off the desktop, on a real filesystem (#40).

use std::cell::RefCell;
use wb_service::taken::Taken;

#[test]
fn only_our_displays_that_no_output_uses_go_back_also_after_a_restart() {
    let path = std::env::temp_dir().join(format!("wb-taken-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let t = Taken::open(path.clone());
    assert!(t.ids().is_empty());
    t.add(vec![]);
    assert!(!path.exists());
    t.add(vec!["GRABBER".into(), "LED1".into()]);
    t.add(vec!["LED1".into(), "LED2".into()]);

    let t = Taken::open(path.clone());
    assert_eq!(t.ids(), ["GRABBER", "LED1", "LED2"]);
    let asked = RefCell::new(vec![]);
    let put_back = |id: &str| {
        asked.borrow_mut().push(id.to_string());
        // LED2 is unplugged.
        id == "GRABBER"
    };
    t.give_back(|id| id == "LED1", put_back);
    assert_eq!(*asked.borrow(), ["GRABBER", "LED2"]);
    assert_eq!(t.ids(), ["LED1", "LED2"]);
    assert_eq!(Taken::open(path.clone()).ids(), ["LED1", "LED2"]);
    t.give_back(|_| false, |_| true);
    assert!(Taken::open(path.clone()).ids().is_empty());
    std::fs::remove_file(&path).unwrap();
}
