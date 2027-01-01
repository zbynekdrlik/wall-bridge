# The new program on the show computer: implementation plan

> Steps use checkbox (`- [ ]`) syntax for tracking. Built in this session, a fresh reviewer reads the whole branch at the end.

**Goal:** `wall-bridge.exe` 2.0.0 is installed on songs-snv by its own installer, comes back after every end, and the trial beside Arena can begin.

**Architecture:** The old program leaves the repository first, so the new one takes over its name, port, tasks, icon and release. The installer has the shape of wall-songs', which runs on the same computer. Arena stays as it is: which of the two the wall shows is decided by the name of the NDI source that cam3 takes.

**Tech stack:** as before; `wstack-tray`, `rig-service` of vstack, PowerShell 5.1 with Pester 5.

**Spec:** `docs/superpowers/specs/2027-01-01-resolume-bridge-replacement-design.md`, "Order of work" 4. **Ticket:** #69. Decision about the old program: https://github.com/zbynekdrlik/wall-bridge/issues/69#issuecomment-8272777239

**Stack parts:** taken: `wstack-tray`, `rig-service` (vstack); asked of airuleset on 1.1.2027: whether the installer belongs to a stack; at home until then: the installer, in the shape of wall-songs'.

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

### Task 1: The old program leaves

- [ ] `crates/wb-core`, `wb-scanout`, `wb-topology`, `wb-service`, `wb-ui`, `installer/*.ps1`, `*.psm1`, `installer/tests`, `installer/tools`, `e2e/tests`, `e2e/snv`, `docs/reference/nvapi`, `.github/workflows/hardware.yml` and their jobs in `ci.yml` are deleted; `e2e/` tests the page of `wall-server` by its usual config.
- [ ] `.claude/rules/snv-windows.md` keeps what holds on any Windows PC with Arena, Spout or the icon; what was true only of the sold PC and of Display.Core goes.
- [ ] `CLAUDE.md` and `README.md` say what the program is now. Version 2.0.0.

### Task 2: One program with its own settings

- [ ] `wall-server` builds `wall-bridge.exe`, without a console window; `--version` prints the version.
- [ ] `--root FOLDER` in the place of all the arguments. `FOLDER\config.toml`, every key optional: `port`, `card`, `ffmpeg`, `[ndi] name, library`, `[machine] name`. An unknown key or a wrong value ends the start with the line and the reason.
- [ ] Tests: every key is read; a mistake is told with its line; the example file that the installer writes is read and is the default.

### Task 3: The contract of the rig

- [ ] `GET /api/status` has `contract: 2`, `run_id`, `machine`, `state`, `switchable`, and in `links` the NDI output (`down`), Presenter and SongPlayer (`up`).
- [ ] `PUT /api/state` turns the function off and on. Off: no picture is drawn or sent, no film is open, no program is listened to; it is kept in a file and survives a restart.
- [ ] `GET` and `PUT /api/config` with `ETag`, `GET /api/schema`: the settings of task 2 that hold without a restart are none, so the answer to a change says that it holds after the next start.
- [ ] Tests over HTTP for each, also: turned off, ended, started again: still off.

### Task 4: The icon

- [ ] `crates/wb-tray` becomes `crates/wall-tray` (`wall-bridge-tray.exe`): colour and line from `health`, `problems` and `state`; open, copy the address, end. The port comes from `config.toml`. `--end` stays, the installer calls it.

### Task 5: The installer

- [ ] `installer/install.ps1`, `uninstall.ps1`, `WallBridge.Install.psm1` in the shape of wall-songs': version folders, current and previous, wait until it draws, else back to the version before; tasks at the logon and every minute with `IgnoreNew`, normal priority; a firewall rule for the local network; rights for the desktop user on `wall` and `logs`.
- [ ] Scenes, look and sources go into `wall\` only when the file is not there or is still the one that an install wrote (its hash is kept); otherwise the new one lies beside it as `<name>.new` and the log says so.
- [ ] ffmpeg 8 comes from its own address, pinned by version and SHA-256, into `C:\ProgramData\WallBridge\ffmpeg\`; an install that has it does not load it again.
- [ ] Pester tests for each function; `real-install.ps1` in CI installs the bundle for real, kills the program, sees it come back, installs over it, removes it.
- [ ] CI: the bundle `wall-bridge-<version>.zip` with both programs, the installer, the scenes and `SHA256SUMS`.

### Task 6: On songs-snv, when it is free

- [ ] The fonts and the films that the scenes name are there; the file names in `look.toml` are the real ones.
- [ ] Each of the 14 scenes beside Arena's picture of the same scene; what differs is mended or written down.
- [ ] 30 minutes with all sources: 60 pictures a second, 99 of 100 in 8 ms, under 1.5 GB; wall-songs and dasio as before.
- [ ] Installed by the installer, started by the logon, the page opens over the network.

### Task 7: The trial

- [ ] The keys of the Stream Deck press both programs, the key of the scene has a light (companion-updater#135).
- [ ] One key gives the wall Arena's source or ours (cam3).
- [ ] An evening in the empty hall, then a service with Arena ready beside it: #69.
