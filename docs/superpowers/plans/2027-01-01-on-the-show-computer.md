# The new program on the show computer: implementation plan

> Steps use checkbox (`- [ ]`) syntax for tracking. Built in this session, a fresh reviewer reads the whole branch at the end.

**Goal:** `wall-bridge.exe` 2.0.0 is installed on songs-snv by its own installer, comes back after every end, and the trial beside Arena can begin.

**Architecture:** The old program leaves the repository first, so the new one takes over its name, port, tasks, icon and release. It is installed by `wstack-install`, which wstack writes out of wall-songs' installer (zbynekdrlik/wstack#80); wall-bridge is its first user. Arena stays as it is: which of the two the wall shows is decided by the name of the NDI source that cam3 takes.

**Tech stack:** as before; `wstack-tray`, `rig-service` of vstack, `wstack-install`.

**Spec:** `docs/superpowers/specs/2027-01-01-resolume-bridge-replacement-design.md`, "Order of work" 4. **Ticket:** #69. Decision about the old program: https://github.com/zbynekdrlik/wall-bridge/issues/69#issuecomment-8272777239

**Stack parts:** taken: `wstack-tray`, `rig-service` (vstack); new in wstack: installing on Windows, wall-songs and smixer have it today (airuleset's decision, 1.1.2027); at home: nothing new.

## Global constraints

- songs-snv is shared with wall-songs, SongPlayer, Arena and dasio. Nothing of ours is installed, started or measured there before songplayer's tests are over and wall-songs and dasio know of it. Normal priority, no processor mask, no script that runs every minute (wall-songs#118), no change of Windows settings.
- The program is never killed while it can end by itself: `POST /api/v1/stop` first.
- Nothing of ours may appear in the Dante network: `NSTACK_KEEP_OFF=10.77.7.0/24`.
- Arena and its composition are not touched.
- Folder `C:\ProgramData\WallBridge`: `config.toml`, `app\<version>\`, `wall\` (scenes, look, days, media, fonts, sources), `logs\`. What people prepared is never overwritten by an install.
- A program in use is not `0.x`; this release is 2.0.0.

## Review focus

- The PC restarts in the middle of a service: the program comes back by itself with the scene and the day it had.
- An install fails half way (a locked file, a full disk): the version before runs again.
- Somebody changed a scene or the look on the PC: an update leaves their file as it is.
- The program is off (`PUT /api/state`): it stays off over an update and a restart, sends nothing and takes nothing of the card.
- `config.toml` has a mistake: the program says which line, in the log and in the icon, and does not start with half of the settings.

## Tasks

Tasks 1 to 5: every job of CI run 53093594167 (`eefe854`) is green, with all sixteen parts of the mutants and a real installation on Windows: installed, killed and back with its scene, installed again while it was off, removed.

### Task 1: The old program leaves

- [x] `crates/wb-core`, `wb-scanout`, `wb-topology`, `wb-service`, `wb-ui`, `installer/*.ps1`, `*.psm1`, `installer/tests`, `installer/tools`, `e2e/tests`, `e2e/snv`, `docs/reference/nvapi`, `.github/workflows/hardware.yml` and their jobs in `ci.yml` are deleted; `e2e/` tests the page of `wall-server` by its usual config.
- [x] `.claude/rules/snv-windows.md` keeps what holds on any Windows PC with Arena, Spout or the icon; what was true only of the sold PC and of Display.Core goes.
- [x] `CLAUDE.md` and `README.md` say what the program is now. Version 2.0.0.

### Task 2: One program with its own settings

- [x] `wall-server` builds `wall-bridge.exe`, without a console window; `--version` prints the version.
- [x] `--root FOLDER` in the place of all the arguments. `FOLDER\config.toml`, every key optional: `port`, `card`, `ffmpeg`, `[ndi] name, library`, `[machine] name`. An unknown key or a wrong value ends the start with the line and the reason.
- [x] Tests: every key is read; a mistake is told with its line; the example file that the installer writes is read and is the default.

### Task 3: The contract of the rig

- [x] `GET /api/status` has `contract: 2`, `run_id`, `machine`, `state`, `switchable`, and in `links` the NDI output (`down`), Presenter and SongPlayer (`up`).
- [x] `PUT /api/state` turns the function off and on. Off: no picture is drawn or sent, no film is open, no program is listened to; it is kept in a file and survives a restart.
- No `/api/config`: what is in `config.toml` belongs to the computer and no event needs it otherwise. It comes when dcontroller has something to set here.
- [x] Tests over HTTP for each, also: turned off, ended, started again: still off.

### Task 4: The icon

- [x] `crates/wb-tray` becomes `crates/wall-tray` (`wall-bridge-tray.exe`): colour and line from `health`, `problems` and `state`; open, copy the address, end. The port comes from `config.toml`. `--end` stays, the installer calls it.

### Task 5: The installer

What is asked of `wstack-install`: https://github.com/zbynekdrlik/wstack/issues/80#issuecomment-8272814729

- [x] `wstack-install` is pinned and given our names: programs, tasks, port, stop, and the question whether it works.
- [x] Scenes, look and sources go into `wall\` only when the file is not there or is still the one that an install wrote; otherwise the new one lies beside it as `<name>.new` and the log says so.
- [x] ffmpeg 8 comes from its own address, pinned by version and SHA-256, into `C:\ProgramData\WallBridge\ffmpeg\`.
- [x] CI makes the bundle `wall-bridge-<version>.zip` with both programs, the installer, the scenes and `SHA256SUMS`, installs it for real on the Windows runner, kills the program, sees it come back, installs over it and removes it.

### Task 6: On songs-snv, when it is free

- [x] The fonts and the films that the scenes name are there; the file names in `look.toml` are the real ones.
- [ ] Each of the 14 scenes beside Arena's picture of the same scene; what differs is mended or written down.
- [x] 30 minutes with all sources: 60 pictures a second, 99 of 100 in 8 ms, under 1.5 GB; wall-songs and dasio as before. 1.1.2027, 09:07 to 09:43: all of it but the 8 ms (#69); 12:50 to 13:21 with `26084cd`: 4.54 ms in the middle, 178 of 183 rounds within 8 ms, 1 picture of 109,909 left out.
- [x] Installed by the installer, and the page opens over the network. The start by the logon is tried on the runner of CI only: nobody logs off on songs-snv for it.

### Task 7: The trial

- [x] The keys of the Stream Deck press both programs, the key of the scene has a light (companion-updater#135). 1.1.2027, 14:13: 13 keys went green and red. No script presses them, because they start Arena's columns, so the two together are first seen under the hand of the operator.
- [x] One key gives the wall Arena's source or ours (cam3): `STENA`, 1.1.2027, also while our program is off.
- [ ] An evening in the empty hall, then a service with Arena ready beside it: #69.
