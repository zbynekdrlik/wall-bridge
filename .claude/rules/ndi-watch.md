---
paths:
  - "tools/ndi-watch/**"
---

# ndi-watch (ticket #15)

- Watches NDI sources of songs-snv (10.77.9.26). It began with `SONGS-SNV (Arena - BG)` and `SONGS-SNV (Arena - TXT)`, which Arena sent to resolume-snv until that computer was sold (12/2026).
  - Since 22.12.2026 also `SONGS-SNV (TXT)`, the output of wall-songs itself (zbynekdrlik/wall-songs#2 is judged on it).
- Sources go by name, never by port: NDI deals the ports out at each program start. On 24.12.2026 a restart of songs-snv swapped them, and the log had wall-songs' pictures under Arena's names from 18:36 to 18:41 CET. A receiver that lost its source returns to the old port, so a source gone for 5 s (0 connections) gets a new receiver. Not covered: another sender that takes the old port within those 5 s.
- It runs on dev1 (10.77.9.195, same LAN), not on the production PCs. Receiving at the highest bandwidth reuses the sender's single encode; the lowest bandwidth would make the songs-snv laptop encode an extra proxy stream.
- Service: systemd `--user` unit `ndi-watch` (linger is on). The unit file is a symlink from `~/.config/systemd/user/` to `tools/ndi-watch/ndi-watch.service`, so it runs the dev checkout.
  - Venv: `~/.local/share/ndi-watch/venv` (`pip install -r tools/ndi-watch/requirements.txt`). `ndi-python` bundles libndi; nothing system-wide.
  - The library is a path, `NDI_LIBRARY` in the unit (#54); `ndi.py` calls it over ctypes. nstack since 25.12.2026: `gh release download v<version> -R zbynekdrlik/nstack -p 'libnstack.so*'` into `~/.local/share/ndi-watch/nstack/<version>/`, then the path in the unit. The way back is the closed one, `NDIlib/libndi.so.6` in the venv. The `connect` event names the file and version in use.
  - `systemctl --user` needs `XDG_RUNTIME_DIR=/run/user/$(id -u)` in this shell.
- Log: `~/.local/state/ndi-watch/ndi-watch.YYYY-MM-DD.jsonl` (UTC).
  - `gap side=sender`: the sender's own timestamps jumped too, so songs-snv produced no frames. `side=transport`: frames were stamped on time but arrived late.
  - `side=receiver` (since 25.12.2026, #54): our own receiver let pictures go because dev1 was too busy (`dropped`). Before, such gaps stood in the log as `side=sender`: do not trust old sender gaps from times when dev1 was loaded. If `recv_ms` is far above `send_ms` and `loop_ms` is small, a burst after a network pause may have filled the queue instead.
  - `side=unknown`: a frame had no sender timestamp. `loop_ms` on a gap: the longest time ndi-watch itself spent outside `recv_capture` since the previous frame; a gap close to it is on dev1, not on the network.
  - `stall`/`resume`: no frame for 1 s or more, then its length and the number of new receivers in it. `minute`: frames, gaps and max intervals per minute.
  - At 60 fps a gap is over 41.7 ms (2.5 frames); single 42-43 ms gaps also occur on an idle picture and are noise. A visible freeze is 150 ms or more.
  - Many `status_change`, on BG with `format` UYVY/UYVA in turn: wall-songs' switch is changing the program (zbynekdrlik/wall-songs#23), not a network fault. On the evening of 24.12.2026 most gaps were such changes.
- `--stills DIR --every SECONDS` also keeps pictures, `DIR/<source>/<local time>.jpg`: for laying Arena's scenes beside ours (#69). About 100 KB each and nothing deletes them, so not for the standing service.
- Tests: `python -m unittest -v test_gaps test_ndi test_stills` in `tools/ndi-watch`, with the Python of the venv (no NDI needed; `test_ndi` compiles a stand-in library with `cc`); CI runs them in `test-linux`.
