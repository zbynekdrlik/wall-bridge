---
paths:
  - "crates/spout-in/**"
  - "crates/wall-server/**"
  - "crates/wall-tray/**"
  - "installer/**"
---

# songs-snv, Windows, Arena and Spout (measured, keep)

What was known of the old computer's own output (NVIDIA Surround, Display.Core, NVAPI, vblanks) is in the git history of this file before 2.0.0.

## The computer

- **songs-snv (10.77.9.26, user `newlevel`) is shared:** wall-songs, SongPlayer, Arena and dasio run there. dasio's sound card plays for the hall.
  - Our programs run at Normal priority and without a processor mask; processors 2 and 3 are dasio's. At most about 600 Mb/s go over the network card in total.
  - Tell dasio before settings of Windows, installs, restarts and measurements. `GraphicsPerfSvc` is not switched off without its word, although it stops the whole card for 8 to 20 ms every 167 s (#38).
  - The computer is also in Dante's network, where nothing of ours may be: `NSTACK_KEEP_OFF=10.77.7.0/24` for nstack's library.
- **The fleet's shell runs BelowNormal**, and what it starts inherits that: set the priority of a program you measure.
- Two graphics cards, RTX 4060 Laptop and Radeon 760M. A Spout picture can be taken over only on the card where it lies.
- **Clocks:** our log is UTC (`…Z`), file times and `Get-Date` are local.

## Windows

- **`wall-bridge.exe` has no console:** `& exe --version` in PowerShell loses the words (os error 232). `Start-Process -Wait -NoNewWindow -RedirectStandardOutput out.txt`.
- **Scheduled tasks:** the default priority (7) runs a program BelowNormal. `Stop-ScheduledTask` on a task of `conhost.exe --headless` ends conhost and leaves its PowerShell running: end that by its pid too.
- **`Stop-Process` comes back before the program is gone:** wait for the pid before copying over its file.
- **The icon:** Windows 11 keys it by the path of the program, so each `app\<version>\` would be a new, hidden one; `wstack-tray` carries the choice over. End it with `wall-bridge-tray.exe --end` in the session of the user; a kill leaves a dead icon.
- A log that a program holds open is read with a shared `FileStream`, not with `Get-Content`.
- **Finding what holds the card:** 6 s of `logman start … -p Microsoft-Windows-DxgKrnl 0x8001 4 -ets`, then `tracerpt -of CSV`; look for a gap without event 451 and for events 360 with their PID. Each start of such a trace stops the card once itself.

## Spout

- **Names are local to the session** (`SpoutSenderNames`, the 280 B mapping, `<name>_SpoutAccessMutex`): a program in session 0 sees no senders, so ours runs in the session of the user.
- **Never kill a program that reads Spout (#20):** a kill inside a read leaves the mutex abandoned, Arena takes it and never gives it back, and every other reader is locked out until Arena is started again. Ours ends with `POST /api/v1/stop` from the same computer.
- **Every `OpenSharedResource` costs memory of the card for good (#34),** also when the texture is dropped: open a handle when it is first seen, after a failure, and when it changes, and wait longer after each failure.
- Arena publishes no frame counter, so a still picture and a frozen one look the same.

## Arena (until Resolume is switched off)

- **Never `GET /api/v1/composition` on the live Arena (#39):** the 15.6 MB answer stopped the wall for 4 s. One clip (16 KB) or one column (1.6 KB) is fine.
- **Never overwrite a media file that Arena has loaded:** it crashes. Exchange it with Arena closed.
- Clicks in Arena's window can start a clip, and clips come only from the owner's Stream Deck. After a start nothing plays until somebody presses a scene.
- Quitting asks "Do you really want to quit?": never answer for the operator; Escape cancels. A kill saves nothing.
- **`.avc` files** have raw CR/LF in attributes, which every XML parser turns into spaces: read with `newline=""` and escape them to `&#13;`/`&#10;`/`&#9;` first.
- **A film whose picture starts after 0** (`ffprobe -show_entries stream=start_time`) has no thumbnail in Arena, which opens it again every 0.7 s (#55). Repair without new compression: `ffmpeg -i in -map 0:v:0 -c copy -bsf:v "setts=pts=PTS-STARTPTS:dts=DTS-STARTDTS" out.mov`.

## The wall

- It hangs on cam3 (vdisplay), which takes one NDI source of 2580x360. Its TVs are off by default (owner, 6.11.2026): for a test press TELKY on the Stream Deck, and press it again afterwards.
