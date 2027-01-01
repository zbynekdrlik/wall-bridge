//! The whole program on the software card, with a film of its own. Without Spout, which only Windows has,
//! and without a network.

use film_source::Kind;
use film_source::write::{Loop, alike, plain};
use std::process::Command;

#[test]
fn it_draws_a_film_and_says_how_long_the_pictures_took() {
    let folder = std::env::temp_dir().join(format!("wall-proof-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (film, still) = (folder.join("film.mov"), folder.join("still.png"));
    let size = [64, 32];
    // Pure green: 5, 6 and 5 bits.
    let green = plain(Kind::Bc1, &alike(size, 0b111111 << 5));
    let pictures = vec![green; 4];
    let green = Loop {
        size,
        rate: 30,
        pictures,
    };
    green.save(&film).unwrap();

    let program = Command::new(env!("CARGO_BIN_EXE_wall-proof"))
        .args(["--seconds", "1", "--film"])
        .arg(&film)
        .arg("--still")
        .arg(&still)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&program.stdout);
    let wrong = String::from_utf8_lossy(&program.stderr);
    assert!(program.status.success(), "{said}{wrong}");
    for line in [
        "drawn and back: pictures ",
        "sent: pictures ",
        "came late: ",
    ] {
        assert!(said.contains(line), "{line:?} is not in {said}");
    }
    assert!(std::fs::metadata(&still).unwrap().len() > 100);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_film_that_is_not_there_ends_it_with_the_reason() {
    let program = Command::new(env!("CARGO_BIN_EXE_wall-proof"))
        .args(["--seconds", "1", "--film", "nowhere.mov"])
        .output()
        .unwrap();
    assert!(!program.status.success());
    let wrong = String::from_utf8_lossy(&program.stderr);
    assert!(wrong.contains("nowhere.mov"), "{wrong}");
}

#[test]
fn it_ends_soon_when_it_is_told_to() {
    let stop = std::env::temp_dir().join(format!("wall-proof-stop-{}", std::process::id()));
    std::fs::write(&stop, "").unwrap();
    let program = Command::new(env!("CARGO_BIN_EXE_wall-proof"))
        .args(["--seconds", "600", "--stop"])
        .arg(&stop)
        .output()
        .unwrap();
    std::fs::remove_file(&stop).unwrap();
    let said = String::from_utf8_lossy(&program.stdout);
    assert!(
        program.status.success() && said.contains("stopped after 1 s"),
        "{said}"
    );
}
