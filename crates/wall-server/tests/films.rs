//! New films, with the real ffmpeg.

mod folder;

use film_source::{Film, Kind, Picture};
use folder::{ffmpeg, folder};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use wall_api::{Arriving, Step};
use wall_core::{Layout, Place};
use wall_server::films::{Films, NoPart};
use wall_server::store::Store;

struct Kit {
    dir: TempDir,
    store: Arc<Store>,
    films: Arc<Films>,
}

fn kit_with(ffmpeg: &Path) -> Kit {
    kit_on(ffmpeg, |_| 0)
}

/// On a disk that has to keep so many gigabytes for others.
fn kit_on(ffmpeg: &Path, keep_free: impl Fn(&Path) -> u32) -> Kit {
    let dir = folder();
    let store = Arc::new(Store::open(dir.path()).unwrap());
    let films = Films::new(&store, ffmpeg.into(), keep_free(dir.path())).unwrap();
    let films = Arc::new(films);
    Kit { dir, store, films }
}

fn kit() -> Kit {
    kit_with(&ffmpeg())
}

impl Kit {
    fn arriving(&self) -> Vec<Arriving> {
        let all = self.films.watch().borrow().clone();
        all.into_iter().map(|one| one.told).collect()
    }

    /// A whole file at once.
    fn bring(&self, file: &str, bytes: &[u8]) {
        let of = bytes.len() as u64;
        assert!(self.films.take(file, 0, of, bytes).unwrap());
        self.films.convert(file, &self.store);
    }

    fn trouble(&self, file: &str, bytes: &[u8]) -> String {
        self.bring(file, bytes);
        let all = self.arriving();
        let one = all.iter().find(|one| one.file == file).unwrap();
        one.trouble.clone().unwrap()
    }

    fn left(&self) -> Vec<String> {
        let names = fs::read_dir(self.dir.path().join("new")).unwrap();
        names
            .map(|one| one.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    fn open(&self, file: &str) -> Film {
        Film::open(&self.dir.path().join("media").join(file), [2580, 360]).unwrap()
    }
}

/// A film of ffmpeg's own, as a telephone or a shop would give it.
fn film(source: &str, name: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(name);
    // Without an end of its own it would fill the disk, where there are no pictures to end it.
    let sound = ["-f", "lavfi", "-i", "sine=d=1"];
    let mut command = Command::new(ffmpeg());
    command.args(["-v", "error", "-f", "lavfi", "-i", source]);
    command.args(sound).args(["-pix_fmt", "yuv420p"]).arg(&path);
    assert!(command.status().expect("ffmpeg").success());
    fs::read(path).unwrap()
}

#[test]
fn a_film_comes_in_parts_and_can_be_chosen() {
    let kit = kit();
    let bytes = film("color=red:s=322x180:r=50:d=1", "a.mp4");
    let (of, half) = (bytes.len() as u64, bytes.len() / 2);
    assert!(!kit.films.take("Nový.mp4", 0, of, &bytes[..half]).unwrap());
    let coming = kit.arriving();
    assert_eq!(
        (&*coming[0].file, coming[0].step),
        ("Nový.mp4", Step::Coming)
    );
    assert!((coming[0].part - 0.5).abs() < 0.01);
    // The answer was lost, and the page sends it again.
    let from = half as u64;
    assert!(!kit.films.take("Nový.mp4", 0, of, &bytes[..half]).unwrap());
    let quarter = half + half / 2;
    for _ in 0..2 {
        let part = &bytes[half..quarter];
        assert!(!kit.films.take("Nový.mp4", from, of, part).unwrap());
    }
    let from = quarter as u64;
    assert!(
        kit.films
            .take("Nový.mp4", from, of, &bytes[quarter..])
            .unwrap()
    );
    let coming = &kit.arriving()[0];
    assert_eq!((coming.step, coming.part), (Step::Converting, 0.0));

    let mut watch = kit.films.watch();
    kit.films.convert("Nový.mp4", &kit.store);
    assert!(watch.has_changed().unwrap() && watch.borrow_and_update().is_empty());
    assert_eq!(kit.store.now().media, ["Nový.mov", "green.mov", "red.mov"]);
    assert_eq!(kit.left(), [""; 0]);
    let mut film = kit.open("Nový.mov");
    let facts = film.facts();
    assert_eq!((facts.size, facts.kind), ([320, 180], Kind::Bc1));
    assert_eq!(facts.count, 25);
    assert!((facts.seconds - 1.0).abs() < 0.01, "{}", facts.seconds);
    let mut picture = Picture::default();
    film.read(3, &mut picture).unwrap();
    // Red in 5, 6 and 5 bits.
    assert_eq!(picture.words[0] & 0xf800, 0xf800);
}

#[test]
fn a_large_film_gets_as_wide_as_is_needed() {
    let kit = kit();
    kit.bring("a.mkv", &film("color=blue:s=4096x2304:r=30:d=0.1", "a.mkv"));
    assert_eq!(kit.open("a.mov").facts().size, [3840, 2160]);
    // For a stage whose map is wider it stays as it is.
    let mut stage = Layout::default();
    stage.panels[2].map = Some(Place::from([3500.0, 0.0, 869.0, 840.0]));
    (kit.store)
        .stand(stage, &Layout::default(), &Default::default())
        .unwrap();
    kit.bring("b.mkv", &film("color=blue:s=4368x840:r=30:d=0.1", "b.mkv"));
    assert_eq!(kit.open("b.mov").facts().size, [4368, 840]);
}

#[test]
fn what_the_card_reads_already_stays_as_it_is() {
    let kit = kit();
    let red = fs::read(kit.dir.path().join("media/red.mov")).unwrap();
    let green = fs::read(kit.dir.path().join("media/green.mov")).unwrap();
    // There is one of this name. Another film of it is brought, and not the same once more: that was
    // how this test did it, and it cannot be told from a part whose answer was lost.
    kit.bring("red.mov", &red);
    kit.bring("red.mov", &[&green[..], &[0; 8]].concat());
    let found = ["green.mov", "red (2).mov", "red (3).mov", "red.mov"];
    assert_eq!(kit.store.now().media, found);
    assert_eq!(
        fs::read(kit.dir.path().join("media/red (2).mov")).unwrap(),
        red
    );
    // Under another name it gets the one of what it is.
    kit.bring("hotový.qt", &red);
    assert!(kit.store.now().media.contains(&"hotový.mov".into()));
    let photo = film("color=red:s=40x20:d=0.04", "a.png");
    kit.bring("Foto.PNG", &photo);
    assert_eq!(
        fs::read(kit.dir.path().join("media/Foto.PNG")).unwrap(),
        photo
    );
}

#[test]
fn what_cannot_be_used_says_why() {
    let kit = kit();
    let sound = film("color=red:s=40x20:d=0.1", "a.wav");
    assert!(kit.trouble("a.wav", &sound).contains("nie je video"));
    assert!(kit.trouble("b.mp4", b"no film").contains("nie je video"));
    assert!(kit.trouble("c.png", b"no photo").contains("Obrázok"));
    let long = film("color=red:s=32x16:r=1:d=601", "a.avi");
    assert!(kit.trouble("lang.avi", &long).contains("10 minút"));
    let missing = kit_with(Path::new("no-ffmpeg"));
    assert!(
        missing
            .trouble("d.mp4", b"no film")
            .contains("chýba ffmpeg")
    );
    // All its pictures are gone, only what is told of them is there.
    let mut empty = film("testsrc=s=320x180:r=30:d=1", "a.mp4");
    let place = |name: &[u8]| empty.windows(4).position(|four| four == name).unwrap();
    let (from, to) = (place(b"mdat") + 4, place(b"moov") - 4);
    empty[from..to].fill(0);
    assert!(kit.trouble("e.mp4", &empty).contains("nepodarilo"));
    assert_eq!(kit.store.now().media, ["green.mov", "red.mov"]);

    assert_eq!(kit.left(), [""; 0]);
    // Something new takes the old failures away.
    kit.films.take("f.mp4", 0, 10, b"12345").unwrap();
    let names: Vec<_> = kit.arriving().into_iter().map(|one| one.file).collect();
    assert_eq!(names, ["f.mp4"]);
}

#[test]
fn what_the_disk_has_no_room_for_is_refused() {
    let kit = kit_on(&ffmpeg(), |_| u32::MAX);
    let refused = kit.films.take("a.mp4", 0, 10, b"12345");
    assert!(matches!(refused, Err(NoPart::Full)), "{refused:?}");
    assert_eq!(kit.left(), [""; 0]);

    // The file has room, and the film that is made of it does not: nearly ten minutes take 19 GB.
    let free = |dir: &Path| (fs4::available_space(dir).unwrap() >> 30) as u32;
    let kit = kit_on(&ffmpeg(), |dir| free(dir) - 5);
    let long = film("color=red:s=64x32:r=1:d=580", "long.mp4");
    assert!(kit.trouble("long.mp4", &long).contains("dosť miesta"));
    kit.bring(
        "short.mp4",
        &film("color=red:s=64x32:r=30:d=1", "short.mp4"),
    );
    assert!(kit.store.now().media.contains(&"short.mov".into()));
}

#[test]
fn a_part_that_does_not_fit_is_refused() {
    let kit = kit();
    let take = |from, of, part: &[u8]| kit.films.take("a.mp4", from, of, part);
    assert!(matches!(take(5, 10, b"12345"), Err(NoPart::Order)));
    take(0, 10, b"12345").unwrap();
    assert!(matches!(take(6, 10, b"1"), Err(NoPart::Order)));
    assert!(matches!(take(4, 10, b"12"), Err(NoPart::Order)));
    assert!(matches!(take(5, 10, b"123456"), Err(NoPart::Order)));
    assert!(matches!(take(5, 10, b""), Err(NoPart::Order)));
    // Another file of the same name.
    assert!(matches!(take(5, 11, b"678901"), Err(NoPart::Order)));
    // The disk was full in the middle of a part, and now it is not any more.
    let path = kit.dir.path().join("new/a.mp4");
    fs::write(&path, b"12345678").unwrap();
    assert!(take(5, 10, b"67890").unwrap());
    assert_eq!(fs::read(&path).unwrap(), b"1234567890");
    // It is being converted.
    assert!(matches!(take(0, 10, b"12345"), Err(NoPart::Order)));
    assert!(matches!(
        kit.films.take("../a.mp4", 0, 1, b"1"),
        Err(NoPart::Name(_))
    ));
    assert_eq!(kit.left(), ["a.mp4"]);
}

/// Only the answer was lost, so who sends does not know that all of it is here.
#[test]
fn the_last_part_can_come_twice_and_makes_one_film() {
    let kit = kit();
    let bytes = film("testsrc=s=64x32:r=30:d=0.2", "a.mp4");
    let (of, half) = (bytes.len() as u64, bytes.len() / 2);
    let last = || kit.films.take("a.mp4", half as u64, of, &bytes[half..]);
    let whole = || kit.films.take("b.mp4", 0, of, &bytes);
    assert!(!kit.films.take("a.mp4", 0, of, &bytes[..half]).unwrap());
    assert!(last().unwrap() && whole().unwrap());
    // While it waits for ffmpeg, and when it is done.
    assert!(!last().unwrap() && !whole().unwrap());
    kit.films.convert("a.mp4", &kit.store);
    kit.films.convert("b.mp4", &kit.store);
    assert!(!last().unwrap() && !whole().unwrap());
    assert_eq!(kit.arriving(), []);
    let media = ["a.mov", "b.mov", "green.mov", "red.mov"];
    assert_eq!(kit.store.now().media, media);
    // Another file of this name is another film.
    assert!(!kit.films.take("b.mp4", 0, of, &bytes[..half]).unwrap());
    assert_eq!(kit.arriving().len(), 1);
}

#[test]
fn a_film_can_begin_again_with_another_size() {
    let kit = kit();
    kit.films.take("a.mp4", 0, 10, b"12345").unwrap();
    assert!(!kit.films.take("a.mp4", 0, 8, b"abcd").unwrap());
    assert_eq!(kit.arriving()[0].part, 0.5);
    assert!(kit.films.take("a.mp4", 4, 8, b"efgh").unwrap());
    let path = kit.dir.path().join("new/a.mp4");
    assert_eq!(fs::read(path).unwrap(), b"abcdefgh");
}

#[test]
fn a_failure_stays_until_somebody_sends_something_new() {
    let kit = kit();
    let names = || {
        let all = kit.arriving().into_iter();
        let mut names: Vec<_> = all.map(|one| (one.file, one.trouble.is_some())).collect();
        names.sort();
        names
    };
    let of = |file: &str, has_failed| (file.to_owned(), has_failed);
    kit.films.take("b.mp4", 0, 10, b"12345").unwrap();
    kit.bring("a.mp4", b"no film");
    assert_eq!(names(), [of("a.mp4", true), of("b.mp4", false)]);
    // It goes on, which says nothing about who saw what.
    kit.films.take("b.mp4", 5, 10, b"678").unwrap();
    assert_eq!(names(), [of("a.mp4", true), of("b.mp4", false)]);
    kit.films.take("c.mp4", 0, 10, b"12345").unwrap();
    assert_eq!(names(), [of("b.mp4", false), of("c.mp4", false)]);
}

#[test]
fn a_film_that_stops_coming_is_given_up_and_can_come_again() {
    let kit = kit();
    kit.films.take("a.mp4", 0, 10, b"12345").unwrap();
    kit.films.give_up(Duration::from_secs(60));
    assert_eq!(kit.arriving()[0].trouble, None);
    std::thread::sleep(Duration::from_millis(20));
    kit.films.give_up(Duration::from_millis(1));
    let trouble = kit.arriving()[0].trouble.clone().unwrap();
    assert!(trouble.contains("prerušilo"), "{trouble}");
    assert_eq!(kit.left(), [""; 0]);
    assert!(matches!(
        kit.films.take("a.mp4", 5, 10, b"67890"),
        Err(NoPart::Order)
    ));
    kit.films.take("a.mp4", 0, 10, b"12345").unwrap();
    assert_eq!(kit.arriving()[0].trouble, None);
    // One that is here waits for its turn however long that takes.
    assert!(kit.films.take("a.mp4", 5, 10, b"67890").unwrap());
    std::thread::sleep(Duration::from_millis(20));
    kit.films.give_up(Duration::from_millis(1));
    assert_eq!(kit.arriving()[0].trouble, None);
}

/// Starts to convert it, and waits until ffmpeg is at work.
fn begin(kit: &Kit, file: &'static str, bytes: &[u8]) -> std::thread::JoinHandle<()> {
    let of = bytes.len() as u64;
    assert!(kit.films.take(file, 0, of, bytes).unwrap());
    let (films, store) = (kit.films.clone(), kit.store.clone());
    let work = std::thread::spawn(move || films.convert(file, &store));
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let part = kit.arriving()[0].part;
        if part > 0.0 {
            assert!(part < 1.0, "{part}");
            return work;
        }
        assert!(Instant::now() < end, "it never goes on");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_film_that_is_given_up_does_no_harm_to_the_one_being_converted() {
    let kit = kit();
    let long = film("color=red:s=320x180:r=30:d=300", "a.avi");
    let work = begin(&kit, "a.avi", &long);
    kit.films.take("b.mp4", 0, 10, b"12345").unwrap();
    std::thread::sleep(Duration::from_millis(5));
    kit.films.give_up(Duration::from_millis(1));
    work.join().unwrap();
    let all = kit.arriving();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0].file, "b.mp4");
    // One more at the end is ffmpeg's.
    assert!(kit.open("a.mov").facts().count >= 9000);
}

#[test]
fn the_end_waits_for_no_film_and_a_new_start_has_nothing_of_it() {
    let kit = kit();
    let long = film("color=red:s=320x180:r=30:d=300", "a.avi");
    let work = begin(&kit, "a.avi", &long);
    let began = Instant::now();
    kit.films.end();
    work.join().unwrap();
    assert!(began.elapsed() < Duration::from_secs(5));
    assert!(kit.arriving()[0].trouble.is_some());
    // Nothing begins any more.
    assert!(kit.trouble("b.mp4", &long).contains("nepodarilo"));
    kit.films.take("c.mp4", 0, 10, b"12345").unwrap();
    assert_eq!(kit.store.now().media, ["green.mov", "red.mov"]);

    let films = Films::new(&kit.store, ffmpeg(), 0).unwrap();
    assert!(films.watch().borrow().is_empty());
    assert_eq!(kit.left(), [""; 0]);
}

/// Films that lie elsewhere on the computer, with the names that they get here.
fn adopt(kit: &Kit, wanted: &[&Path]) -> Vec<String> {
    let mut all: Vec<(String, PathBuf)> = Vec::new();
    for from in wanted {
        let is_taken = |name: &str| all.iter().any(|(other, _)| other == name);
        let name = kit.films.name_for(from, is_taken).unwrap();
        all.push((name, from.into()));
    }
    kit.films.adopt(&all, &kit.store);
    all.into_iter().map(|(name, _)| name).collect()
}

#[test]
fn films_of_this_computer_are_taken_over_and_stay_where_they_are() {
    let kit = kit();
    let elsewhere = kit.dir.path().join("inde");
    fs::create_dir_all(elsewhere.join("druhé")).unwrap();
    let put = |name: &str, bytes: &[u8]| {
        fs::write(elsewhere.join(name), bytes).unwrap();
        elsewhere.join(name)
    };
    let green = fs::read(kit.dir.path().join("media/green.mov")).unwrap();
    let ready = put("hotový.MOV", &green);
    let phone = put(
        "z mobilu.mp4",
        &film("color=red:s=322x180:r=50:d=1", "a.mp4"),
    );
    let photo = put("Foto.PNG", &film("color=red:s=40x20:d=0.04", "a.png"));
    // Another film that is called like one that is here, and another one of the same deck.
    let red = put("red.mov", &[&green[..], &[0; 8]].concat());
    let other = put("druhé/hotový.mov", &[&green[..], &[0; 16]].concat());
    let all = [&*ready, &phone, &photo, &red, &other];
    let names = adopt(&kit, &all);
    let wanted = [
        "hotový.mov",
        "z mobilu.mov",
        "Foto.png",
        "red (2).mov",
        "hotový (2).mov",
    ];
    assert_eq!(names, wanted);
    assert_eq!(kit.arriving(), []);
    for name in wanted {
        assert!(kit.store.now().media.contains(&name.into()), "{name}");
    }
    assert!(all.iter().all(|one| one.exists()));
    assert_eq!(kit.left(), [""; 0]);
    let media = |name: &str| kit.dir.path().join("media").join(name);
    assert_eq!(fs::read(media("hotový.mov")).unwrap(), green);
    let made = kit.open("z mobilu.mov").facts();
    assert_eq!(made.size, [320, 180]);
    // The next show that wants them finds them, also the one that was converted, and brings nothing.
    let was = fs::metadata(media("z mobilu.mov"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(adopt(&kit, &all), wanted);
    let is = fs::metadata(media("z mobilu.mov"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(was, is);
    assert_eq!(kit.films.name_for(Path::new("nie je.mov"), |_| false), None);
}

#[test]
fn a_film_of_this_computer_that_is_none_says_so() {
    let kit = kit_on(&ffmpeg(), |_| u32::MAX);
    let put = |name: &str, bytes: &[u8]| {
        let path = kit.dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    };
    let (film, photo) = (put("nič.mov", b"nothing"), put("nič.png", b"nothing"));
    let good = put(
        "dobrý.png",
        &self::film("color=red:s=40x20:d=0.04", "a.png"),
    );
    let names = adopt(&kit, &[&film, &photo, &good]);
    assert_eq!(names, ["nič.mov", "nič.png", "dobrý.png"]);
    // The good one is there, and what the others say stays.
    let troubles: Vec<(String, String)> = { kit.arriving().into_iter() }
        .map(|one| (one.file, one.trouble.unwrap()))
        .collect();
    assert_eq!(troubles.len(), 2, "{troubles:?}");
    assert_eq!(
        troubles[1],
        ("nič.png".into(), "Obrázok sa nedá otvoriť".into())
    );
    assert!(!kit.store.now().media.contains(&"nič.mov".into()));
    // Another try takes the place of the first one, and the other film still says what it said.
    adopt(&kit, &[&film]);
    let names: Vec<_> = kit.arriving().into_iter().map(|one| one.file).collect();
    assert_eq!(names, ["nič.png", "nič.mov"]);
}

/// On the same disk a film takes no more room. From another one it is copied, when there is room for it.
#[cfg(target_os = "linux")]
#[test]
fn a_film_of_another_disk_is_copied() {
    let other = tempfile::tempdir_in("/dev/shm").unwrap();
    let film = other.path().join("film.mov");
    for (keep_free, is_there) in [(0, true), (u32::MAX, false)] {
        let kit = kit_on(&ffmpeg(), |_| keep_free);
        fs::copy(kit.dir.path().join("media/green.mov"), &film).unwrap();
        adopt(&kit, &[&film]);
        let media = &kit.store.now().media;
        assert_eq!(media.contains(&"film.mov".into()), is_there);
        let troubles = kit.arriving().into_iter().filter_map(|one| one.trouble);
        let is_full = troubles.into_iter().any(|one| one.contains("dosť miesta"));
        assert_eq!(is_full, !is_there);
        assert_eq!(kit.left(), [""; 0]);
    }
}
