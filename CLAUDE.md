# wall-bridge — Project Instructions

wall-bridge draws the LED wall at SNV: scenes of films, pictures, texts and the live words of Presenter and SongPlayer, 2580x360 at 60 pictures a second, as one NDI source that vdisplay on cam3 shows on three screens. It takes the place of Resolume Arena's composition `Bridge` on songs-snv (#69), and after that of everything Resolume is used for, large events such as Goodfest included (owner, 1.1.2027; #73 to #77).

**Where it stands (1.1.2027):** the program draws all fourteen scenes of `Bridge`; on songs-snv it is installed and turned off, and the wall still shows Arena. Stages of other events can be laid out and sent to several outputs (#73). Next for the hall: the plan `docs/superpowers/plans/2027-01-01-on-the-show-computer.md`. Design: `docs/superpowers/specs/2027-01-01-resolume-bridge-replacement-design.md`.

Until 2.0.0 this repository had another program, which brought Arena's picture to the card of resolume-snv. That computer is sold and the program is only in the history.

Owner, 1.1.2027: what other projects need too is kept in the stack projects (picture in vstack, page, icon and installing in wstack, network video in nstack). wall-bridge pins a release and keeps no copy.

## Parts
- `crates/wall-core`: scenes, look, days, timing and the stage (`layout.rs`: panels, and where their points are in the outputs). `wall-arena`: reads output presets and decks of Arena; its examples `stage` and `deck` print what comes out. `wall-api`: what the program says and is asked. `wall-draw`: a scene to a picture of the card (wgpu). `wall-server`: `wall-bridge.exe`. `wall-ui`: the page (Leptos, Trunk). `wall-tray`: `wall-bridge-tray.exe`.
- From vstack, all by one tag: `film-source`, `gpu-card`, `layers`, `lettering`, `ndi-in`, `ndi-stream`, `rig-service`, and on Windows `spout-in` (its `spout-out` is the sender of a test). Work goes to the card only with `gpu_card::Card::submit` (`clippy.toml`).
- `installer/wall`: the hall as it is put on a new computer: look, stage, layers, scenes and the other programs. Its numbers are those of `Bridge` of 2.1.2027, compared on the wall; what is written for one day is not in it. `installer/config.toml`: what belongs to the computer. `installer/app.ps1`: what there is to install, for the scripts of `wstack-install`, which the example `bundle` of `wall-server` writes beside it.

## Build and test
- The page first, the program has it in itself: `cd crates/wall-ui && trunk build --release`.
- The tests make films with `ffmpeg` 8 or later, named in `WALL_FFMPEG`; on dev1 `~/.cache/wall-bridge/ffmpeg` (`pip install imageio-ffmpeg==0.8.2`). Ubuntu's 6.1 cannot write DXV, and 7 writes films that cannot be read. They draw on a software card (lavapipe).
- `cargo nextest run -p <crate>`; the page in a browser: `cargo build -p wall-server --example wall_fixture`, then `npx playwright test` in `e2e/`.
- Before a push: `cargo fmt --all --check`, clippy `-D warnings` for the crates, for `x86_64-pc-windows-gnu` (with `CXX_x86_64_pc_windows_gnu=/bin/true AR_x86_64_pc_windows_gnu=/bin/true`: dev1 has no mingw for the C++ of `spout-out`) and for the page (`--target wasm32-unknown-unknown`). The runner's clippy is older and stricter: `cargo +1.98.1 clippy`. Targets and mingw are system-wide on dev1; do not install toolchains in the account.
- CI (`.github/workflows/ci.yml`) is the merge gate: also coverage (`.github/coverage-floor`), mutants of the diff in twenty parts, Windows with a real Spout sender and a real installation (`installer/tests/real-install.ps1`). It publishes `dev-latest` from dev and `v<version>` from main.

## Running
- `wall-bridge --root FOLDER`: `FOLDER\config.toml`, `FOLDER\wall\` (films, fonts and the show of the hall, `sala`: scenes, look, days, `stage.toml`), `FOLDER\wall\shows\<key>\` (the same of other shows), `FOLDER\wall\shows.toml` (which there are, and which one has the wall), `FOLDER\logs\`. `[arena]` in `config.toml` says where Arena has its files, when a show is made out of one of its decks. On the show computer FOLDER is `C:\ProgramData\WallBridge`.
- Page and API on port 8930. Every show has its own below `/show/<key>/`; without it an address is of the show that has the wall, and its WebSocket ends when another one gets it. `/api/v1/…` (state, commands, pictures; described at `/api/v1/openapi.json`), `/api/status` and `PUT /api/state` as dcontroller's contract wants them. `/mcp`: the tools for preparing a day and for making scenes and styles (look, draw, save); none of them changes what is on the wall. Under a public name neither `/mcp` nor `stop` is there. `[tls]` in `config.toml` gives the page its public name over HTTPS on port 443, which the programs of one computer share (`wstack-https`); the token of Cloudflare comes with `--cloudflare-token`, and `https` in `/api/status` says how it is. `POST /api/v1/stop` from the same computer ends it; never kill it.
- songs-snv is reached only through the `fleet` MCP (machine `win-songs-snv`) and belongs to wall-songs: agree installs and tests with it.

## Playbook router
- songs-snv, Windows, Arena, Spout → `.claude/rules/snv-windows.md` (auto-loads on its `paths:`)
- Receiving NDI of songs-snv on dev1, gaps and stills → `.claude/rules/ndi-watch.md` (auto-loads on its `paths:`)

## Owner rules
- Never change the operator's Arena composition permanently without his OK.
- Clips run only from his Stream Deck.
- Event mode = hands off.

## Related projects
- songplayer (peer): the words of the songs; runs on songs-snv too. Tell it before anything on the wall changes.
- wall-songs (peer): the songs wall on the same computer. Its NDI sources have the ports 5990 and 5995, ours has 6000.
- vstack, wstack, nstack, airuleset (peers): the shared parts and the rules.
- companion-updater#135: the keys of the Stream Deck.
