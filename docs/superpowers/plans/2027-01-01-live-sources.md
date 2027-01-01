# Live sources: implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans (one session does all of it; a fresh reviewer reads the whole branch at the end). Steps use checkbox (`- [ ]`) syntax.

**Goal:** The wall shows what other programs give: verses and the countdown of Presenter, the words of SongPlayer, and the pictures of SongPlayer and wall-songs.

**Architecture:** What is said and how one text turns into the next is pure and lives in `wall-core` (`Said`, `Stage::hear`). `wall-server` keeps one line to each program that talks (`lines.rs`) and hands the whole newest state to the drawing thread. Pictures come through a trait of `wall-draw` (`Live`), which `wall-server` fills with `spout-in` on Windows. Which program is where stands in one file, `sources.toml`.

**Tech stack:** as `2027-01-01-scenes-and-sundays.md`, and `tokio-tungstenite` for the lines.

**Spec:** `docs/superpowers/specs/2027-01-01-resolume-bridge-replacement-design.md`, "How it works" (sources) and "Order of work" 3. Ticket #69.

## Global constraints

- The global constraints of `2027-01-01-scenes-and-sundays.md` hold, above all: the drawing thread waits for nobody.
- Nothing changes in Presenter. Its line is `/live/ws`; the words of SongPlayer are `/api/v1/wall/text/ws` (songplayer#451).
- Nothing runs on songs-snv before songplayer says that its tests are over. All tasks here are proved with programs of the tests.

## What the programs say

- Presenter, JSON with `type`. Read: `timers` (`overview.countdownToStart.secondsRemaining`), `bible_slide` (`output.mainText`, `mainReference`, `secondaryText`, `secondaryReference`), `bible_cleared`. Everything else is left unread. A new line is told at once what is on; it says something at least every 1.5 s, and 5 s of silence mean that it is dead.
- The countdown is written as Presenter writes it for Arena (`format_countdown`): under -10 s nothing, to 0 `0`, under a minute `59`, under an hour `12:05`, above `1h 5m`.
- A slide with four empty texts takes the verse away, as `bible_cleared` does.
- SongPlayer, JSON, each message the whole state: `title` (`null`: none), `line`, `next_line`, `line_sk`, `next_line_sk`. It is silent as long as nothing changes, so its line is asked with a ping.

## Review focus

1. A verse follows a verse within the time of the change, three times: nothing jumps, nothing stays behind (Task 1).
2. Presenter or SongPlayer starts again in the middle of a service: the wall keeps its words, and has the new ones when the line is back (Task 2).
3. A program says something that is no JSON, or has another shape: the line lives on (Task 2).
4. A sender of pictures is not there, goes, comes back in another size: the scene stands without it, and it comes when it is there (Task 4).
5. Letters that are not painted yet: the old words stay until the new ones can be drawn (Task 3).

---

### Task 1: words on the stage

**Files:** modify `crates/wall-core/src/stage.rs`, `scene.rs`, `lib.rs`; create `crates/wall-core/src/said.rs`; test `crates/wall-core/tests/stage.rs`.

**Produces:** `Said` (`get(Words) -> &str`, `set(Words, impl Into<String>)`, `Default`), `Stage::hear(&mut self, said: &Said, at: f64)`, `Shown::text: &str` (what an element of words says). `Stage::cover` goes: a verse in `Said` covers.

- [x] An element of words shows its text with its scene at once. A new text comes in the time of the element while the old one goes, both with `adds`; an empty one only goes. The countdown changes at once, its digits do not turn into each other.
- [x] `Shown` has one entry for each text that is seen. Tests: first text, change, change in the middle of a change, empty, the same text again, a scene that comes while a text changes, a verse that covers and goes.

### Task 2: lines to the programs

**Files:** create `crates/wall-server/src/lines.rs`, `crates/wall-server/src/sources.rs`; test `crates/wall-server/tests/lines.rs`.

**Produces:** `Sources` (read from `sources.toml`: `presenter`, `songplayer` addresses, `[pictures]` name to Spout sender), `lines::follow(program, address, lines: Arc<Lines>, pace: Pace)`, `Lines { said, silent }`.

- [x] A line asks with a ping every 2 s, ends after 5 s without a word, and is opened again after 1, 2, 4, then every 5 s. Words stay as they are meanwhile.
- [x] Tests against a WebSocket server of the test: the first state, a change, no JSON, a closed line and the same address again, a server that goes silent without closing.
- [x] A line that is not there is a trouble on the page after 5 s: „Presenter neodpovedá“, „SongPlayer neodpovedá“.

### Task 3: words on the wall

**Files:** modify `crates/wall-draw/src/lib.rs`, `crates/wall-server/src/draw.rs`, `lib.rs`; test `crates/wall-draw/tests/wall.rs`, `crates/wall-server/tests/server.rs`.

**Produces:** the drawing thread reads `Lines::said` itself (a `watch`, held only while a text is exchanged), so a save of a page cannot hold up a verse; `Wall::get_ready` takes the texts too.

- [x] New words go on the stage when their letters are painted, at the latest after 1 s.
- [x] The whole way in one test: a server of the test says a verse, and the picture of the wall has its letters; it says that the verse is gone, and they go.

### Task 4: pictures of other programs

**Files:** modify `crates/wall-draw/src/lib.rs`, `crates/wall-server/src/draw.rs`; create `crates/wall-draw/src/live.rs`, `crates/wall-server/src/pictures.rs`, `crates/wall-server/src/spout.rs`.

**Produces:** in `wall-draw`: `trait Live { fn look(&mut self, names: &[&str], now: f64); fn newest(&mut self, name: &str) -> Newest; fn used(&mut self, work: &wgpu::SubmissionIndex) }`, where `Newest` has the picture and what is wrong.

- [x] A picture is looked for right after the one before went away, as films are (`look_ahead`). One that nobody shows is looked at once a second, so it is open when a scene needs it.
- [x] The last picture of a program that went away stays while it is on the wall, and the page says so. It does not come back in a scene that starts later.
- [x] Two elements of one source (the blurred one and the one in front) show the same picture.
- [x] Tests: a source of the test on Linux (size, cut, another size, none); on Windows the sender of `spout-in`'s tests through `wall-server`.

### Task 5: shared parts from their releases

- [x] `gpu-card` and `lettering` from wall-songs 1.10.6 (`main`, commit `9213577`; there are no tags) in place of the commit `4a9c788`.
- [x] `sources.toml` of this wall lies in `installer/wall/`, and the test that reads the scenes checks that each `live` name is in it.
