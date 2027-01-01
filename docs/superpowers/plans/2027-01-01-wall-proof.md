# Proof on songs-snv: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans (the tasks lean on each other's interfaces, one session does them; a fresh reviewer reads the whole branch at the end). Steps use checkbox (`- [ ]`) syntax.

**Goal:** Show on the real computer that a 4K film, a 4K Spout picture and a text can be put together by our own program and sent over NDI, 60 a second, before anything is built on it.

**Architecture:** Two crates that stand alone and go to vstack (`spout-in`, `layers`), and a program `wall-proof` that joins them with the films (vstack), the card (wall-songs, then vstack) and NDI. Drawing is done by wgpu on Direct3D 12; a Spout picture is copied once by Direct3D 11 into a texture that both share, and fences on the card keep the order.

**Tech stack:** Rust, `wgpu` 31, `windows` 0.62, film-source (vstack#223), card (wall-songs#122), nstack.

**Spec:** `docs/superpowers/specs/2027-01-01-resolume-bridge-replacement-design.md`, "Order of work" 1. Ticket #69.

## Global constraints

- Passed means: 60 pictures a second for 30 minutes, 99 of 100 pictures drawn and read back in 8 ms, under 1.5 GB of memory. Canvas 2580x360.
- `spout-in` and `layers` have no dependency on wall-bridge and know no wall, scene, file or clock. Edition 2024, as in the stacks.
- `layers` is filled in only after vstack agreed to its interface on vstack#223.
- songs-snv belongs to wall-songs; nothing is started there without its word and dasio's (the hall's sound runs on it). Arena keeps running, cam3 keeps taking Arena's picture.
- The computer has two graphics cards (RTX 4060 Laptop, Radeon 760M). Everything is opened on the one that the senders use.
- Nothing waits for the card on the drawing thread.

## Review focus

1. The sender stops and comes back with another texture or size: the last picture stays, the new one is taken up by itself (Task 2).
2. The sender is on the other graphics card: a plain error that names both cards, no crash and no black picture without a word (Task 2).
3. A sender whose picture is BGRA beside one that is RGBA: the colours are right for both (Task 2).
4. A layer that lies partly or wholly outside the canvas, or has no size: drawn as far as it is seen, no error of the card (Task 3).
5. Two layers that use the same picture at different sizes, one of them blurred (Task 3).

---

### Task 1: `spout-in`, and `windows` 0.62 everywhere

**Files:** move `crates/wb-spout` to `crates/spout-in` (`lib.rs`, `receiver.rs`, `look.rs`, `shader.rs`); move `crates/wb-core/src/spout_wire.rs` to `spout-in/src/wire.rs` and `spout_lock.rs` to `spout-in/src/gate.rs`, with their tests; modify the `Cargo.toml` of every Windows crate, `wb-core/src/{arrivals,freeze,miss_diag,preset,sender,lib}.rs`, `wb-service/src/*`, `.github/workflows/ci.yml`.

**Produces:** crate `spout_in`:
- on every system: `wire::{parse_info, parse_names, TextureInfo, Signature, Content}`, `gate::LockGate`, `Crop { x, y, width, height }` with `within`, `Look { opening, asked, read }`, `PollSteps`, `SenderSeen`;
- on Windows: `list_senders()`, `read_info(name)`, `Reader` (as today), `Probe`, `shader::compile`.

`wb-core` takes `Crop`, `Look`, `PollSteps`, `SenderSeen`, `Content` from there. `Crop` is in the preset file, so it keeps its serde form, behind the feature `serde`.

- [x] Move the files, set `windows` 0.62 (without `implement`), `Error::from_thread`, `windows_collections::IIterable`.
- [x] `cargo test -p spout-in -p wb-core -p wb-service -p wb-tray -p wb-topology`: every test that was there is there and passes. Count before and after is the same.
- [x] CI: `spout-in` in `PURE_CRATES`, `COVERAGE_CRATES` and the paths of the mutation gate.
- [x] `cargo clippy` for Linux and `x86_64-pc-windows-gnu`, `-D warnings`. Commit.

### Task 2: a Spout picture as a texture of wgpu

**Files:** create `crates/spout-in/src/live.rs`, `crates/spout-in/tests/live.rs`; feature `wgpu`.

**Consumes:** `Reader`, `read_info`.

**Produces:**
```rust
pub struct Live;
pub enum Seen { Nothing, Same, New, Waiting }
impl Live {
    /// Opens Direct3D 11 on the same graphics card as `device`, which has to be one of Direct3D 12.
    pub fn follow(device: &wgpu::Device, name: &str) -> Result<Live, LiveError>;
    /// Asks the sender once. Waits until the card has copied a new picture, while it has the sender's
    /// lock: so it is called on a thread of its own, or where a few milliseconds do no harm.
    pub fn look(&mut self) -> Result<Seen, LiveError>;
    /// The newest picture that is there completely, also after the sender is gone.
    pub fn newest(&mut self) -> Option<wgpu::Texture>;
    /// The work that draws from it: until it is done nothing is written into that texture.
    pub fn used(&mut self, by: wgpu::SubmissionIndex);
}
```

How: four textures of `D3D11_RESOURCE_MISC_SHARED | SHARED_NTHANDLE`, opened in Direct3D 12 by `OpenSharedHandle` and given to wgpu by `texture_from_raw` and `create_texture_from_hal` with the state `RESOURCE`, so that wgpu sets no barrier and the texture is back in `COMMON` after every submission. Nobody waits on the card for the other: `slots.rs` (pure) takes the newest texture whose copy a fence has confirmed, and writes only into one that no unfinished work draws from.

- [x] Tests on the software card, in `tests/live.rs`, each with a sender made as in `tests/receiver.rs`:
  - `a_picture_arrives_with_its_colours`: a BGRA sender with one red and one blue half; read back through wgpu both are right; the same with an RGBA sender.
  - `the_last_picture_stays_when_the_sender_is_gone_and_another_size_is_taken_up`: 640x360, then a new handle with 320x180.
  - `a_picture_that_cannot_be_opened_is_told_and_tried_again_later`
  - `thousands_of_pictures_in_a_row_are_whole`: every picture is one colour; none that is read back has two.
- [x] See them fail, write `live.rs`, see them pass in CI (`windows-build`). Commit test and code apart.
- [ ] Say on vstack#223 that `spout-in` is ready to be taken over.

### Task 3: `layers`

**Files:** create `crates/layers/{Cargo.toml,src/{lib,composer,layer,share,look}.rs,src/layers.wgsl,src/blur.wgsl}`, `crates/layers/tests/points.rs`.

**Interface:** the one on vstack#223 (comment of 1.1.2027) as vstack agrees to it.

- [x] `share.rs`: `Share::of(part, whole)`; tests with the numbers of vswitcher's `plan.rs` (0/25 is 0, 1/4 is 16384, 25/25, 26/25 and 0/0 are 65536).
- [x] Tests in `tests/points.rs` on a software card, canvas 64x32, single points to within 1 of 255: an opaque layer covers; half a share of white over black is 128; `Add` of 100 and 100 is 200 and of 200 and 200 is 255; `Screen` of 128 and 128 is 192; a straight picture and a multiplied one look the same; a layer half outside on each side; no size and no share draw nothing; `cut` shows its quarter; a turn of 90 degrees; brightness, contrast, saturation, tint; soft edges; vignette; a blurred edge is between both sides and as far as its radius; a shadow lies where it is said and under its layer.
- [x] See them fail, write it, see them pass. Commit test and code apart.
- [x] CI: `layers` in the pure crates; the Linux jobs get `mesa-vulkan-drivers` for the software card.

### Task 4: `wall-proof`

**Files:** create `crates/wall-proof/{Cargo.toml,src/{main,args,beat,count,film,text,ndi,memory}.rs,tests/runs.rs}`.

**Consumes:** `Live`, `Composer`, film-source (vstack#223), `gpu-card` and `lettering` (wall-songs#122), the C functions of nstack's library.

`wall-proof --film <file> --spout <sender> --text <words> --font <file> --ndi <name> --library <nstack.dll> --card <part of its name> --seconds <n> --still <png>` draws the film on the whole canvas, the Spout picture in the middle screen and the text in the left one, sends it, and writes a line every 10 s and a summary. What is not named is left out.

- [x] `count.rs`, `beat.rs`, `args.rs` (pure) with their tests: a picture that is too late is counted as missed, never made up for; nothing adds up over hours.
- [x] `tests/runs.rs`: the whole program on the software card with a film that the test writes.
- [x] The still of a text looked at.
- [x] Green in CI on Linux and on Windows (run 53069615054).

`ndi.rs` opens nstack's library by itself, because vstack's `av-ndi` is not there for Windows yet and the proof should come before that work. It goes when `av-ndi` is there.

### Task 5: the run on songs-snv

- [x] Agree the time with wall-songs and, through it, with dasio; lease `songs-snv`; `airuleset.py measure preflight songs-snv`, `measure window open`.
- [x] Two minutes first, with dasio's word that the sound is clean; then 30 minutes with Arena, wall-songs and SongPlayer running.
- [x] Look at the sent picture (a still from the NDI source) beside what should be there.
- [x] Numbers on #69, against the limits above. Not passed: the reason is found and written down before anything else is built. — 1.1.2027 03:13 to 03:43: 108,000 pictures, none left out, 460 MB, but 9.13 ms instead of 8 (https://github.com/zbynekdrlik/wall-bridge/issues/69#issuecomment-8271404401). The long ones come from the processor's side: reading the film's picture and looking at Spout in the picture's own time.
- [ ] The same 30 minutes with `wall-server`, which brings the films to the card ahead of time (`Wall::look_ahead`), and the Spout pictures too when they are there. The program `wall-proof` is deleted; it is in the history until 68ad4f9.
