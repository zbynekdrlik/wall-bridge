//! The fonts that this computer has, found as Resolume Arena names them: by family and face.

use crate::films::is_name;
use lettering::Fonts;
use skrifa::raw::{FileRef, FontRef, TableProvider, types::Tag};
use skrifa::{MetadataProvider, string::StringId};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use tracing::{info, warn};
use wall_core::Down;

/// A font that was found, and how large its letters are, in parts of its size.
#[derive(Debug, Clone, PartialEq)]
pub struct Typeface {
    /// The name of its file here.
    pub file: String,
    /// From the top of a line to what its letters stand on, and from there to its bottom.
    pub above: f32,
    pub below: f32,
    /// Between the bottom of a line and the top of the next one. Arena has it below the last one too.
    pub between: f32,
    capital: f32,
    /// How far accents and tails go: our lines are laid by them.
    room: [f32; 2],
}

impl Typeface {
    /// For a font that is not there: as most of them are. When somebody brings it, it has to be called so.
    pub fn usual(family: &str, face: &str) -> Typeface {
        Typeface {
            file: file(family, face),
            above: 0.93,
            below: 0.24,
            between: 0.0,
            capital: 0.71,
            room: [0.24, 0.93],
        }
    }

    /// From one line to the next.
    pub fn line(&self) -> f32 {
        self.above + self.below + self.between
    }

    /// So much lower than here the letters stand in Arena, in the same box.
    pub fn lower(&self, down: Down) -> f32 {
        let [tails, accents] = self.room;
        let below = self.below + self.between;
        match down {
            Down::Top => self.above - accents,
            Down::Middle => (self.above - below - self.capital) / 2.0,
            Down::Bottom => tails - below,
        }
    }
}

/// Where Windows keeps its fonts, those of all people first.
pub fn folders(said: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let of = |name: &str, rest: &str| Some(PathBuf::from(said(name)?).join(rest));
    let all = [
        of("SystemRoot", "Fonts"),
        of("LOCALAPPDATA", "Microsoft/Windows/Fonts"),
    ];
    all.into_iter().flatten().collect()
}

/// Brings the fonts of these families and faces into the folder `to`, each as a file of its own. None for
/// one that is nowhere.
pub fn bring(wanted: &[(&str, &str)], from: &[PathBuf], to: &Path) -> Vec<Option<Typeface>> {
    let mut found: Vec<Option<Typeface>> = vec![None; wanted.len()];
    // One that is there already is the best.
    let folders = std::iter::once(to).chain(from.iter().map(PathBuf::as_path));
    let files = folders.flat_map(|folder| {
        let read = fs::read_dir(folder);
        let read = read.inspect_err(|why| info!(folder = %folder.display(), %why, "no fonts"));
        let mut files: Vec<PathBuf> = { read.into_iter().flatten() }
            .filter_map(|one| Some(one.ok()?.path()))
            .filter(|path| {
                let end = path.extension().and_then(|end| end.to_str()).unwrap_or("");
                ["ttf", "otf", "ttc"].contains(&end.to_lowercase().as_str())
            })
            .collect();
        files.sort();
        files
    });
    for path in files {
        if found.iter().all(Option::is_some) {
            break;
        }
        let Ok(data) = fs::read(&path) else {
            continue;
        };
        let Ok(file) = FileRef::new(&data) else {
            continue;
        };
        for font in file.fonts().filter_map(Result::ok) {
            let names = Names::of(&font);
            for (wanted, found) in wanted.iter().zip(&mut found) {
                if found.is_none() && names.are(wanted.0, wanted.1) {
                    let brought = take(&font, &path, &data, *wanted, to);
                    let brought = brought.inspect_err(|why| {
                        warn!(path = %path.display(), %why, "this font cannot be taken");
                    });
                    *found = brought.ok();
                }
            }
        }
    }
    found
}

/// What the file of a font is called that has no name of its own.
fn file(family: &str, face: &str) -> String {
    let name = format!("{family} {face}");
    let name = name.trim().replace(|one: char| !one.is_alphanumeric(), " ");
    format!("{name}.ttf")
}

/// Programs call the plain one differently.
fn is_face(one: &str, other: &str) -> bool {
    let plain = |name: &str| ["regular", "normal", "roman", "book", ""].contains(&name);
    one == other || plain(one) && plain(other)
}

/// The names of a font in small letters.
struct Names {
    /// The family and the face, by the names of today and by those of old programs.
    pairs: Vec<(String, String)>,
    /// "Nexa Heavy" is the family "Nexa Heavy" for an old program, and "Nexa" with the face "Heavy" for
    /// another one.
    whole: String,
}

impl Names {
    fn of(font: &FontRef) -> Names {
        let name = |id| {
            let name = font.localized_strings(id).english_or_first()?;
            Some(name.chars().collect::<String>().to_lowercase())
        };
        // What a font does not say of today's names is as the old ones have it.
        let pairs = [
            (
                StringId::TYPOGRAPHIC_FAMILY_NAME,
                StringId::TYPOGRAPHIC_SUBFAMILY_NAME,
            ),
            (StringId::WWS_FAMILY_NAME, StringId::WWS_SUBFAMILY_NAME),
            (StringId::FAMILY_NAME, StringId::SUBFAMILY_NAME),
        ];
        let pair = |(family, face)| {
            let family = name(family).or_else(|| name(StringId::FAMILY_NAME))?;
            let face = name(face).or_else(|| name(StringId::SUBFAMILY_NAME));
            Some((family, face.unwrap_or_default()))
        };
        Names {
            pairs: pairs.into_iter().filter_map(pair).collect(),
            whole: name(StringId::FULL_NAME)
                .unwrap_or_default()
                .replace('-', " "),
        }
    }

    fn are(&self, family: &str, face: &str) -> bool {
        let (family, face) = (family.to_lowercase(), face.to_lowercase());
        let is_it = |(one, its): &(String, String)| *one == family && is_face(its, &face);
        let whole = format!("{family} {face}").replace('-', " ");
        self.pairs.iter().any(is_it) || self.whole == whole.trim()
    }
}

fn take(
    font: &FontRef,
    path: &Path,
    data: &[u8],
    (family, face): (&str, &str),
    to: &Path,
) -> io::Result<Typeface> {
    let is_alone = font.ttc_index().is_none();
    let own = path.file_name().and_then(|name| name.to_str());
    let file = match own.filter(|name| is_alone && is_name(name)) {
        Some(name) => name.to_owned(),
        None => file(family, face),
    };
    let alone = (!is_alone).then(|| alone(font));
    let data = alone.as_deref().unwrap_or(data);
    let broken = || io::Error::new(io::ErrorKind::InvalidData, "its letters cannot be read");
    let (above, below, between) = heights(font).ok_or_else(broken)?;
    let letters = Fonts::new(data.to_vec()).ok_or_else(broken)?.fallback();
    let target = to.join(&file);
    if fs::read(&target).ok().as_deref() != Some(data) {
        fs::write(&target, data)?;
        info!(file, from = %path.display(), "a new font");
    }
    Ok(Typeface {
        file,
        above,
        below,
        between,
        capital: letters.capital(),
        room: letters.room(),
    })
}

/// How high a line is for Arena: as the font says for all systems, whatever Windows would take.
fn heights(font: &FontRef) -> Option<(f32, f32, f32)> {
    /// The font wants to be measured by its other numbers.
    const TYPOGRAPHIC: u16 = 1 << 7;
    let units = f32::from(font.head().ok()?.units_per_em()).max(1.0);
    let lines = font.hhea().ok()?;
    let [high, deep, gap] = match font.os2() {
        Ok(os2) if os2.fs_selection().bits() & TYPOGRAPHIC != 0 => [
            os2.s_typo_ascender(),
            os2.s_typo_descender(),
            os2.s_typo_line_gap(),
        ],
        _ => [lines.ascender(), lines.descender(), lines.line_gap()].map(|one| one.to_i16()),
    }
    .map(|one| f32::from(one) / units);
    Some((high, -deep, gap.max(0.0)))
}

/// A font out of a collection as a file of its own.
fn alone(font: &FontRef) -> Vec<u8> {
    let directory = font.table_directory();
    let tables: Vec<(Tag, &[u8])> = { directory.table_records().iter() }
        .filter_map(|one| Some((one.tag(), font.table_data(one.tag())?.as_bytes())))
        .collect();
    let count = tables.len() as u16;
    let power = count.max(1).ilog2() as u16;
    let mut file = directory.sfnt_version().to_be_bytes().to_vec();
    for number in [count, 16 << power, power, count * 16 - (16 << power)] {
        file.extend(number.to_be_bytes());
    }
    let mut at = 12 + 16 * tables.len();
    for (tag, data) in &tables {
        file.extend(tag.to_be_bytes());
        // Nobody checks the sums, and a wrong one is worse than what the collection had.
        for number in [sum(data), at as u32, data.len() as u32] {
            file.extend(number.to_be_bytes());
        }
        at += data.len().next_multiple_of(4);
    }
    for (_, data) in &tables {
        file.extend(*data);
        file.resize(file.len().next_multiple_of(4), 0);
    }
    file
}

fn sum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0, |all: u32, four| {
        let mut whole = [0; 4];
        whole[..four.len()].copy_from_slice(four);
        all.wrapping_add(u32::from_be_bytes(whole))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANTON: &str = "Anton-Regular.ttf";
    /// The points of its square.
    const UNITS: f32 = 2048.0;

    #[test]
    fn windows_has_fonts_of_all_people_and_of_one() {
        let both = folders(|name| Some(format!("/{name}").into()));
        let wanted = ["/SystemRoot/Fonts", "/LOCALAPPDATA/Microsoft/Windows/Fonts"];
        assert_eq!(both, wanted.map(PathBuf::from));
        assert_eq!(folders(|_| None), [""; 0].map(PathBuf::from));
    }

    fn anton() -> Vec<u8> {
        let fonts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../wall-draw/tests/fonts");
        fs::read(fonts.join(ANTON)).unwrap()
    }

    /// Where a table of a font is in its file, and where the file says that.
    fn table(font: &[u8], tag: &[u8]) -> (usize, usize) {
        let count = usize::from(u16::from_be_bytes([font[4], font[5]]));
        let mut said = (0..count).map(|number| 12 + 16 * number);
        let said = said.find(|at| &font[*at..at + 4] == tag).unwrap();
        let at = font[said + 8..said + 12].try_into().unwrap();
        (u32::from_be_bytes(at) as usize, said)
    }

    fn put(font: &mut [u8], at: usize, numbers: &[i16]) {
        let numbers = numbers.iter().flat_map(|number| number.to_be_bytes());
        for (at, byte) in (at..).zip(numbers) {
            font[at] = byte;
        }
    }

    /// Anton with other heights. Programs of today have to look at the first three, when it says so.
    fn with_heights(says_so: bool) -> Vec<u8> {
        let mut font = anton();
        let (lines, _) = table(&font, b"hhea");
        let (os2, _) = table(&font, b"OS/2");
        put(&mut font, lines + 4, &[2000, -600, 1000]);
        put(&mut font, os2 + 68, &[1800, -500, 100, 2876, 674]);
        put(&mut font, os2 + 62, &[if says_so { 0xc0 } else { 0x40 }]);
        font
    }

    /// Two fonts in one file, which both have their tables in it.
    fn collection(fonts: [Vec<u8>; 2]) -> Vec<u8> {
        let first = 20;
        let second = first + fonts[0].len();
        let mut file = b"ttcf\x00\x01\x00\x00\x00\x00\x00\x02".to_vec();
        for (font, start) in fonts.iter().zip([first, second]) {
            file.extend((start as u32).to_be_bytes());
            assert_eq!(font.len() % 4, 0);
        }
        for (mut font, start) in fonts.into_iter().zip([first, second]) {
            let count = usize::from(u16::from_be_bytes([font[4], font[5]]));
            for number in 0..count {
                let at = 12 + 16 * number + 8;
                let was = u32::from_be_bytes(font[at..at + 4].try_into().unwrap());
                font[at..at + 4].copy_from_slice(&(was + start as u32).to_be_bytes());
            }
            file.extend(font);
        }
        file
    }

    fn files(folder: &Path) -> Vec<String> {
        let files = fs::read_dir(folder).unwrap();
        let mut names: Vec<String> = files
            .map(|one| one.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_font_is_found_by_its_family_and_its_face() {
        let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::write(from.path().join("niečo iné.TTF"), anton()).unwrap();
        fs::write(from.path().join("Anton.txt"), anton()).unwrap();
        fs::write(from.path().join("A.ttf"), "no font").unwrap();
        let folders = [from.path().join("nie je"), from.path().into()];
        let wanted = [
            ("Anton", "Regular"),
            ("Nexa", "Heavy"),
            ("ANTON", "Normal"),
            ("Anton", "Bold"),
            ("Anto", "Regular"),
        ];
        let found = bring(&wanted, &folders, to.path());
        let [Some(anton_), None, Some(same), None, None] = &found[..] else {
            panic!("{found:?}");
        };
        assert_eq!(anton_, same);
        assert_eq!(anton_.file, "niečo iné.TTF");
        assert_eq!(files(to.path()), ["niečo iné.TTF"]);
        assert_eq!(fs::read(to.path().join("niečo iné.TTF")).unwrap(), anton());
        // What is there already is taken before what another folder has.
        fs::rename(to.path().join("niečo iné.TTF"), to.path().join(ANTON)).unwrap();
        let again = bring(&wanted[..1], &folders, to.path());
        assert_eq!(again[0].as_ref().unwrap().file, ANTON);
        assert_eq!(files(to.path()), [ANTON]);
        assert_eq!(bring(&[("Nexa", "Heavy")], &[], to.path()), [None]);
    }

    /// An old program has no faces but four, so it calls each other one a family.
    #[test]
    fn the_names_of_a_font_are_known_in_all_their_ways() {
        let names = |pairs: &[(&str, &str)], whole: &str| Names {
            pairs: { pairs.iter() }
                .map(|(family, face)| ((*family).into(), (*face).into()))
                .collect(),
            whole: whole.into(),
        };
        let nexa = names(&[("nexa heavy", "regular")], "nexa heavy");
        assert!(nexa.are("Nexa", "Heavy"));
        assert!(nexa.are("Nexa Heavy", "Regular"));
        assert!(nexa.are("Nexa-Heavy", ""));
        assert!(!nexa.are("Nexa", "Regular") && !nexa.are("Nexa", "Heavy Italic"));
        let both = names(&[("roboto", "black"), ("roboto black", "")], "");
        assert!(both.are("Roboto", "Black") && both.are("Roboto Black", "Book"));
        assert!(!both.are("Roboto", "") && !both.are("Roboto", "Bold"));
        // One that has only a face of today, in the place of its number.
        let mut font = anton();
        let (at, _) = table(&font, b"name");
        let count = usize::from(u16::from_be_bytes([font[at + 2], font[at + 3]]));
        for record in (0..count).map(|number| at + 6 + 12 * number) {
            if font[record + 6..record + 8] == [0, 3] {
                font[record + 7] = 17;
            }
        }
        let today = Names::of(&FontRef::new(&font).unwrap());
        let of_anton = |pairs: &[(String, String)]| {
            let mut faces: Vec<String> = { pairs.iter() }
                .filter(|(family, _)| family == "anton")
                .map(|(_, face)| face.clone())
                .collect();
            faces.dedup();
            faces
        };
        let [face, regular] = &of_anton(&today.pairs)[..] else {
            panic!("{:?}", today.pairs);
        };
        assert!(face.contains("anton") && regular == "regular", "{face}");
        assert!(today.are("Anton", face) && today.are("Anton", "Regular"));
        let whole = Names::of(&FontRef::new(&anton()).unwrap());
        assert_eq!(whole.whole, "anton regular");
        assert!(whole.pairs.contains(&("anton".into(), "regular".into())));
    }

    #[test]
    fn a_line_is_as_high_as_in_arena() {
        let of = |font: &[u8]| {
            let (above, below, between) = heights(&FontRef::new(font).unwrap()).unwrap();
            [above, below, between].map(|one| one * UNITS)
        };
        assert_eq!(of(&anton()), [2409.0, 674.0, 0.0]);
        assert_eq!(of(&with_heights(true)), [1800.0, 500.0, 100.0]);
        // What Windows would take of it does not count: Roboto has lines of 1.172 in Arena, and not of 1.2.
        assert_eq!(of(&with_heights(false)), [2000.0, 600.0, 1000.0]);
        let mut old = with_heights(true);
        let (_, said) = table(&old, b"OS/2");
        old[said..said + 4].copy_from_slice(b"HHHH");
        assert_eq!(of(&old), [2000.0, 600.0, 1000.0]);
    }

    #[test]
    fn a_font_comes_out_of_a_collection_as_a_file_of_its_own() {
        let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut other = with_heights(true);
        // The second one has another name: each letter of it is two bytes there, or one.
        let (names, _) = table(&other, b"name");
        for at in names..other.len() {
            for (was, is) in [
                (&b"Anton"[..], &b"Druhy"[..]),
                (b"\0A\0n\0t\0o\0n", b"\0D\0r\0u\0h\0y"),
            ] {
                if other[at..].starts_with(was) {
                    other[at..at + is.len()].copy_from_slice(is);
                }
            }
        }
        let file = collection([anton(), other.clone()]);
        fs::write(from.path().join("obe.ttc"), file).unwrap();
        let wanted = [("Druhy", "Regular"), ("Anton", "Regular")];
        let found = bring(&wanted, &[from.path().into()], to.path());
        assert_eq!(files(to.path()), ["Anton Regular.ttf", "Druhy Regular.ttf"]);
        let druhy = found[0].as_ref().unwrap();
        assert_eq!(
            (druhy.file.as_str(), druhy.above),
            ("Druhy Regular.ttf", 1800.0 / UNITS)
        );
        // It has the same tables as before, and says so as a font has to.
        let made = fs::read(to.path().join("Druhy Regular.ttf")).unwrap();
        assert_eq!(made[..12], other[..12]);
        let (made_, other_) = (FontRef::new(&made).unwrap(), FontRef::new(&other).unwrap());
        for one in other_.table_directory().table_records() {
            let of = |font: &FontRef| font.table_data(one.tag()).unwrap().as_bytes().to_vec();
            assert_eq!(of(&made_), of(&other_), "{}", one.tag());
        }
        // Its tables say what they add up to. That of the whole file counts as nothing in this.
        let (_, said) = table(&made, b"hhea");
        let (_, its) = table(&other, b"hhea");
        let (lines, _) = table(&other, b"hhea");
        assert_ne!(made[said + 4..said + 8], other[its + 4..its + 8]);
        assert_eq!(
            made[said + 4..said + 8],
            sum(&other[lines..lines + 36]).to_be_bytes()
        );
        assert!(Fonts::new(made).is_some());
    }

    #[test]
    fn a_sum_goes_over_four_bytes_at_once() {
        assert_eq!(sum(&[0, 0, 1, 2, 0, 0, 1, 0]), 0x0202);
        assert_eq!(sum(&[0, 0, 0, 1, 1]), 0x0100_0001);
        assert_eq!(sum(&[255, 255, 255, 255, 0, 0, 0, 2]), 1);
    }

    #[test]
    fn letters_stand_as_much_lower_as_arena_gives_them_more_room() {
        let one = Typeface {
            file: ANTON.into(),
            above: 1.2,
            below: 0.2,
            between: 0.1,
            capital: 0.7,
            room: [0.2, 0.9],
        };
        for (down, by) in [(Down::Top, 0.3), (Down::Middle, 0.1), (Down::Bottom, -0.1)] {
            assert!((one.lower(down) - by).abs() < 1e-6, "{down:?}");
        }
        assert!((one.line() - 1.5).abs() < 1e-6);
    }

    #[test]
    fn a_font_that_is_nowhere_has_a_name_that_somebody_can_give_it() {
        assert_eq!(file("Nexa", "Heavy"), "Nexa Heavy.ttf");
        assert_eq!(file("A/B:C", ""), "A B C.ttf");
        let usual = Typeface::usual("Nexa", "Heavy");
        assert_eq!(usual.file, "Nexa Heavy.ttf");
        assert_eq!(usual.lower(Down::Top), 0.0);
    }
}
