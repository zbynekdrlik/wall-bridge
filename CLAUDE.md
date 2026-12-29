# wall-bridge — Project Instructions

A Windows process on the SNV Resolume PC (`win-resolume`, 10.77.9.21). It reads Resolume Arena's Spout output (`Arena - Screen 2`, 7680×1080) and shows it on the LED/TV wall (NVIDIA Surround 7680×1080@60).

How it works:
- It takes the wall display off the Windows desktop (Display.Core "specialized" display).
- It paces each picture onto the wall's vblanks itself.

It started as an MVP inside songplayer (zbynekdrlik/songplayer#259, 29.10.2026). Measured there:
- the old judder on ytfast 25 fps songs is gone;
- it adds ~2–3 ms latency compared with Arena's direct output.

## Build
- Rust 2021 workspace, `windows` 0.58. Pure logic lives in `crates/wb-core` and is tested and mutated on Linux; the Windows crates sit beside it.
  - `wb-spout`: Spout reader.
  - `wb-scanout`: Display.Core.
  - `wb-topology`: NVAPI Mosaic.
  - `wb-service`: `wall-bridge.exe`, the engine, keeper and API.
  - `wb-tray`: `wall-bridge-tray.exe`.
  - `wb-ui`: the dashboard, Leptos 0.8 CSR built to WASM by Trunk (house stack, #31). wb-service embeds its `dist/` (rust-embed), so build it first: `cd crates/wb-ui && trunk build --release` (system trunk + wasm32 target on dev1). `wstack-page` answers for the files and brings the page's loader, so `trunk serve` cannot show the page: use the `dashboard_fixture` example. Live state over `GET /api/ws`; the text comes from `wb_core::dashboard`.
- Local cross-build on dev1: `cargo build --release --target x86_64-pc-windows-gnu --workspace`. The target and mingw are system-wide; do not install toolchains in the account.
- Local checks before a push: `cargo fmt --all --check`, `cargo clippy -p wb-core -p wb-service -p wb-tray -p wb-topology --all-targets -- -D warnings`, the same clippy with `--target x86_64-pc-windows-gnu`, `cargo test -p wb-core -p wb-service -p wb-tray -p wb-topology`.
- CI (`.github/workflows/ci.yml`) is the merge gate:
  - fmt, clippy, Linux tests, coverage floor (`.github/coverage-floor`, wb-core), diff-scoped mutants (wb-core), version check;
  - Windows build + tests, Pester installer tests, Playwright dashboard test (`e2e/`);
  - release: `dev-latest` from dev, `v<version>` from main.
  - snv-e2e (dev pushes only): the self-hosted runner on SNV installs the bundle over production and runs `e2e/snv/verify.ps1` (status ok with the new version, specialized 7680, sender connected, an `/api/windows` window since the install, no engine window, tray icon in the taskbar or hidden by the operator, dashboard version). Runner: `docs/runner.md`.
- Spec: `docs/superpowers/specs/2026-10-29-wall-bridge-production-design.md`. Plan: `docs/superpowers/plans/2026-10-29-wall-bridge-production.md`. Ticket #2.

## Deploy / test
- SNV (`win-resolume`, 10.77.9.21) is reached only through the `win-resolume` MCP.
- Install / upgrade: download a release zip (verify `SHA256SUMS`), expand it, run `install.ps1 -Source <dir>`.
  - It installs into `C:\ProgramData\WallBridge\app\<version>` and keeps one rollback version.
  - It registers the tasks `\WallBridge\` Engine (logon of `Resolume`, restart every minute), Tray, Watchdog (SYSTEM, every minute) and Update (SYSTEM, hourly).
- Autoupgrade follows the stable release, installs only 03:00–05:00, and rolls back when unhealthy. `autoupdate.disabled` stops it; `channel.txt` = `dev` follows `dev-latest`.
- Status: `http://10.77.9.21:8930/api/status`, the last hour of 10 s pacing windows `/api/windows?since_ms=<unix ms>` (#36, read by songplayer's wall gate), the instants of the last 128 pictures `/api/arrivals` (QPC ticks, #33, for songplayer's sender), every socket of the card and what hangs on it `/api/sockets` (#47), dashboard `http://10.77.9.21:8930/`. Logs: `C:\ProgramData\WallBridge\logs\` (engine, install, watchdog); tray log `%LOCALAPPDATA%\WallBridge\logs`.
- Diagnostics on the PC: `wall-bridge.exe --topology read` (and `separate` for a restore test, wall goes dark).
  - `wall-bridge.exe` is a GUI-subsystem exe (no console window at logon). From PowerShell, send its output to a file: `Start-Process -Wait -NoNewWindow -RedirectStandardOutput out.txt`. `& exe` loses the output (os error 232). The installer uses `Get-ExeVersion`.
- The old MVP stays in `C:\ProgramData\SongPlayer\diag\wall-bridge\mvp\` for rollback.
- Diagnostics ship in the bundle under `tools\diag\`: `displays.ps1`, grabber latency `grab_ts.py` + `lat_pair.py` (sources: `installer/tools/diag/`).

## Playbook router
- SNV / Windows / Arena gotchas → `.claude/rules/snv-windows.md` (auto-loads on its `paths:`)
- NDI monitor of the songs-snv sources on dev1 → `.claude/rules/ndi-watch.md` (auto-loads on its `paths:`)

## Owner rules (carried over from songplayer)
- Never change the operator's Arena composition permanently without his OK.
- Clips run only from his Stream Deck. One exception (owner, 22.12.2026, #39): after an Arena crash the engine connects the scene that played before it.
- Event mode = hands off.

## Related projects
- songplayer: reach it through the peer channel (`peer_send`), only about the SNV wall on the Resolume PC.
- wall-songs (peer, 24.11.2026, zbynekdrlik/wall-songs#1): the songs PC (songs-snv) sends 3 NDI 1920×1080 streams (`BG`, `TXT`, `SONGS BOTH`, Arena preset "SONGS NDI") to the bridge PC's Resolume, which puts them on the wall. wall-songs replaces the songs-side Resolume and keeps NDI out. If wall-bridge ever replaces the bridge-side Resolume, NDI input from songs-snv is part of its contract.
- airuleset: its `rules/house-stack.md` (Tray and Install rows, since airuleset 0.1.697; before: `rust-web-tray.md`) names `crates/wb-tray` and `installer/` as references. Tell airuleset (`peer_send`) before removing or renaming that crate.
