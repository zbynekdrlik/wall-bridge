# Scenes, look and Sundays: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans (the tasks lean on each other's types, one session does them; a fresh reviewer reads the whole branch at the end). Steps use checkbox (`- [ ]`) syntax.

**Goal:** A person prepares a Sunday on a page: picks films, writes texts, sees the wall as it will be, and starts scenes; the program draws them and sends one NDI source.

**Architecture:** The rules (scenes, Sundays, look, what is on the wall at which moment) are pure and live in the crate `wall-core`. A crate `wall-draw` turns a moment into a picture with the shared parts. A new program `wall-server` joins files, drawing, sending and the page `wall-ui`. The old program (`wb-service`, `wb-ui`, `wb-tray`, `wb-scanout`, `wb-topology`) is not touched: it goes as a whole in step 5 of the design, and the new one gets its name then.

**Tech stack:** Rust, wgpu 31, `layers`, film-source (vstack), `gpu-card` and `lettering` (wall-songs), axum, Leptos with wstack, `toml`.

**Spec:** `docs/superpowers/specs/2027-01-01-resolume-bridge-replacement-design.md`, "How it works" and "Order of work" 2. Mockup: `docs/mockups/nahrada-bridge-v1.html`. Ticket #69.

## Global constraints

- Canvas 2580x360, three screens of 860 points. Places are in these points, from the top left corner, and need not be whole.
- Nothing that is prepared changes the wall. The wall changes when a scene is started, or when somebody presses "put on the wall".
- Every save keeps the file before it. A file that cannot be read never takes the wall down: the last good one counts, and the page says what is wrong and where.
- The drawing thread waits for nobody: no file, no lock that a request can hold, no network.
- Words on the page are Slovak. Keys in the files are English.
- No sound. No second copy of a part that a stack has.
- The program runs at normal priority, without a processor mask (dasio, 1.1.2027).

## Review focus

1. A scene is started while the one before is still fading in: nothing jumps, nothing stays behind (Task 2).
2. A film of a scene is gone from the disk, or is no film: the scene starts without it, the page names the file (Tasks 3, 4).
3. Two people prepare the same Sunday on two phones: neither loses what the other wrote (Task 3, 5).
4. A text is far too long for its box, has one endless word, or is empty (Task 4).
5. The program restarts in the middle of a service: it comes back in the scene that was on the wall, without a fade from black over what cam3 still shows (Task 5).

---

### Task 1: scenes, look and Sundays

**Files:** create `crates/wall-core/{Cargo.toml,src/{lib,scene,look,sunday,day}.rs,tests/files.rs}`.

**Produces** (all `Serialize + Deserialize + Clone + PartialEq + Debug`, unknown keys refused):
```rust
pub const CANVAS: [f32; 2] = [2580.0, 360.0];
pub struct Scene { pub name: String, pub fade: f32, pub elements: Vec<Element> } // back to front; key in the file: element
pub struct Element { pub name: String, pub source: Source, pub place: Place, pub fit: Fit, pub style: Option<String>,
                     pub paint: Paint, pub prepared: bool, pub gives_way: bool, pub fade: Option<f32> }
pub enum Source { File(String), Text(String), Colour(Colour), Live(String), Words(Words) } // a film or a still is a file
pub enum Words { Title, Line, NextLine, LineSk, NextLineSk, Verse, VersePlace, VerseEn, VersePlaceEn, Countdown }
pub struct Place { pub left: f32, pub top: f32, pub width: f32, pub height: f32, pub turn: f32 }
pub enum Fit { Cover, Whole }   // fill the box and cut, or be seen whole in it
pub struct Paint { share, brightness, contrast, saturation, blur: f32, tint: Option<Colour>, soft: [f32; 4], vignette: Option<Vignette>, shadow: Option<Shadow> }
pub struct Look { pub seam: f32, pub styles: BTreeMap<String, Style> }
pub struct Style { font /* a file */, size, colour, outline: Option<Outline>, shadow: Option<Shadow>, across: Across, down: Down, line: f32, capitals: bool }
pub struct Prepared(pub BTreeMap<String, BTreeMap<String, String>>); // scene, element, film or text
impl Scene { pub fn check(&self, look: &Look) -> Vec<Wrong>; }
pub struct Days(pub BTreeMap<Day, Prepared>);
impl Days { pub fn chosen(&self, day: Day, scene: &str, element: &str) -> Option<Chosen>; // value, and the day it is from
            pub fn resolve(&self, day: Day, key: &str, scene: &Scene) -> Scene; }
```
A Sunday holds only what was chosen for it. What it does not hold comes from the newest Sunday before it, so "from last time" is `chosen.from < day` and nobody has to set or clear a mark. `check` names: two elements with the same name, a place without size, a style that the look does not have, a text without style, `fade` below 0 or above 10 s, `prepared` on a source that nobody can choose (only films, pictures and texts can).

- [x] Tests: a scene as a person writes it is read and written back the same; each of the things above is named with the element; an unknown key is refused with its line; `chosen` takes the day itself, then the newest before it, never a later one; a chosen film does not turn a text element into a film; an element that the scene does not have any more is ignored.
- [x] See them fail, write it, see them pass, commit.

### Task 2: what is on the wall at a moment

**Files:** create `crates/wall-core/src/stage.rs`, tests in `crates/wall-core/tests/stage.rs`.

**Produces:**
```rust
pub struct Stage;
pub struct Shown<'a> { pub element: &'a Element, pub share: f32, pub adds: bool, pub since: f64 }
impl Stage {
    pub fn go(&mut self, scene: Scene, at: f64);
    pub fn cover(&mut self, on: bool, at: f64);              // a verse is there: who gives way goes
    pub fn at(&self, at: f64) -> Vec<Shown<'_>>;             // back to front, nothing with share 0
}
```
Elements belong together by their name. The same source, place and appearance in both scenes: it goes on, `since` stays, so a film does not start again. Something else under the same name: the old one goes from its share of now to 0 while the new one comes, and the new one `adds`, so a change between two opaque films has no dark middle. Only in the old scene: fades out, at its place in the order. The time is that of the element, or else of the scene that comes.

- [x] Tests: the first scene fades in from nothing; the same element goes on with its `since`; two films under one name always add up to 1; a third scene in the middle of a fade starts from the shares of now and ends with only its own elements; the order while both are there; who gives way is at 0 after its time and back after the verse; `at` does not change anything.
- [x] See them fail, write it, see them pass, commit.

### Task 3: the files

**Files:** create `crates/wall-server/{Cargo.toml,src/{lib,store}.rs}`, tests in `crates/wall-server/tests/store.rs`.

**Produces:** `Store::open(dir) -> Store`, `Store::now() -> Arc<Book>` (look, scenes, days, media, and what is wrong), `Store::changes() -> watch::Receiver<Arc<Book>>`, `Store::look_again()` (called every 2 s), `Store::choose(day, scene, element, value, was)`, `Store::style(name, style, was)`. Who saves says what they saw there before (`was`); when something else is there now it is `SaveError::Changed` with what is there, so two people who prepare different things never meet, and two who write the same field are told. Written beside, flushed, renamed; the file before goes to `old\<folder>-<name>.<time>.toml`, 30 of each are kept. A scene has an `order`, so the page shows them as they come in a service.

- [x] Tests on a real folder: a save is there after a new `open`; the one before is kept, the 31st goes; a broken scene file leaves the last good one in the `Book` and is named in it; a save over something that the writer did not see is refused, one of another element is not; a file changed by hand is seen.
- [x] See them fail, write it, see them pass, commit. `wall-server` in `PURE_CRATES`, `COVERAGE_CRATES` and the mutation gate.

### Task 4: a moment as a picture

**Files:** create `crates/wall-draw/{Cargo.toml,src/{lib,reels,lines,letters,still}.rs}`, `crates/wall-draw/tests/wall.rs`. `wall-proof` keeps its own film and text until its 30 minutes are over; then the whole crate goes.

**Produces:** `Wall::new(&Card, media: &Path, fonts: &Path)`, `Wall::get_ready(&mut self, elements: &[&Element], look: &Look) -> bool`, `Wall::draw(&mut self, encoder, to: &TextureView, shown: &[Shown], look: &Look, now: f64) -> Vec<Trouble>`, `Stills::new(&Card, media, fonts)`, `Stills::take(&mut self, scene: &Scene, look: &Look) -> Result<(Still, Vec<Trouble>), GpuError>` for the page's preview, on a card of its own. `Stage::lacks(&scene)` says which elements a scene still needs.

- Films and stills are read on a thread of their own, letters painted on another; an element without its picture yet is left out. Before a scene comes, the program asks `get_ready` at each picture, for at most 1 s.
- A text is set as large as its style says, and smaller until it fits into its box. Words keep off the edge between two screens as long as they stay together: where that would tear a row apart, move words far or make the letters smaller than three quarters, a word lies on the edge (found with the real scenes, 1.1.2027: the strict rule left holes as wide as a word). A row may end up to four words earlier for it, and one row that cannot do it does not spoil the others.
- The text is painted once and kept until the words, the style, the box or the seam change. The outline comes from the distance fields of `lettering`, the shadow from `layers`. A font that is not there is replaced by another one, and that is told.
- Elements that turn into each other are put together by adding, in a picture of their own, and laid over what is under them.

- [x] Tests on the software card: a picture covers its place without being stretched, and is seen whole with `Whole`; letters lie inside their box for 1, 20 and 400 letters, one endless word and none; no light point on an edge of a screen; a film that is not there is a `Trouble` with its name and the rest is drawn; the still of a scene is the same as the wall after its fade; a change shows nothing of what is under it.
- [x] See them fail, write it, see them pass, commit.

### Task 5: the program

**Files:** `crates/wall-server/src/{main,run,api,send}.rs`, tests in `crates/wall-server/tests/api.rs`.

**Produces:** `wall-server` with its folder of scenes, the name of its NDI source and its port; over HTTP below `/api/v1`: `ws` (the whole state at each change, and the commands `start`, `again`, `choose`, `style`), `command` (the same commands for a button), `wall.jpg`, `still/{day}/{scene}`, `media/{file}` (a film alone); `/api/status` for the icon and for who watches over it.

`draw.rs` is the loop of the proof (`beat`, `count`, `Ring`), `send.rs` its other half. The scene that is on is written to `now.toml`; after a start it is there again at once, without a fade. Stills are drawn on a second card (`gpu-card` has one ring for each), one at a time, so nothing that goes wrong with a still holds up the wall.

- [x] Tests, over the real HTTP and the software card: a scene that is started is in the state and in a picture that is taken from the wall; something prepared is in the preview and not on the wall; `again` puts it there; after a restart the same scene is on; a start of a scene that does not exist is 404 with its name; the state comes over the socket at a change and not without one.
- [x] See them fail, write it, see them pass, commit.

### Task 6: the page

**Files:** create `crates/wall-ui` (Leptos, wstack), `e2e/tests/wall.spec.ts`; the fixture is `wall-server` itself on the software card with a folder of its own.

Two modes as in the mockup, `Príprava` and `Naživo`. Preparation: the scenes as a list with their pictures, for the chosen one the films (with a still each) and a field per text, the styles, a day picker that begins with the next Sunday; "z minulej nedele" at what is from last time. Live: what is on the wall, large, and every scene as a button. The version is shown. A phone of 390 points width is the first size.

- [x] Playwright in a real browser: write a text, see it in the preview, see the wall unchanged, start the scene, see it on the wall; choose another film; two pages open, what one saves is in the other; a scene with a missing film says so; no error in the console; the same on a phone's size.
- [x] See them fail, write it, see them pass, commit.

### Task 7: a new film

**Files:** `crates/wall-server/src/films.rs`, tests in `crates/wall-server/tests/films.rs`; the page's part in `crates/wall-ui/src/bring.rs`.

A film that is sent to the page is converted by `ffmpeg` to DXV, 30 a second, at most 3840 wide, without sound and with its picture starting at 0 (`.claude/rules/snv-windows.md`, "A film whose picture starts after 0"), at idle priority, one at a time; its progress is in the state. What is DXV already is only copied.

- [x] Look first at what wall-songs or vstack has for it; if one of them has it, it is pinned instead. None has one; the operator's own script on songs-snv makes films by hand.
- [x] Tests with a small film made by `ffmpeg` in the test: it plays afterwards; a file that is no film is refused with a sentence in Slovak; a restart in the middle leaves no half film.
- [x] See them fail, write it, see them pass, commit. `ffmpeg` must be version 8 or later: 7 writes films that nobody can read when a side is no multiple of 16.
- [x] The installation brings such an `ffmpeg` (9.0.2, by its SHA-256) and `config.toml` names it. Proven on the Windows runner: it ran and a new film went through it (CI run 53093594167).

### Task 8: the scenes of `Bridge`

- [x] The 14 scenes that were used in December and the look are written as files in `installer/wall/`, by the positions read from `Bridge.avc` (columns 1 to 21 of the deck `NewLevel`), with what Presenter, SongPlayer and wall-songs give named as `words` and `live`. No film of the owner goes into the repository. Checked by the test `the_scenes_that_come_with_the_program_are_right`. Sizes of letters are estimates until the comparison; the fonts of Windows and of the owner are named and not in the repository.
- [ ] Every one is drawn with the real films and looked at beside Arena's picture of it. The comparison point by point belongs to step 3 of the design.
