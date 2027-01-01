"""Watch NDI sources for frame gaps and log them as JSON lines (ticket #15).

Runs on dev1, on the SNV LAN, so the production PCs carry no extra load beyond one more
NDI connection on the sender. Each source gets its own process: a library that takes long to
drop a receiver, or dies, does not hold up the others.

    ndi_watch.py --library libnstack.so --log-dir DIR "SONGS-SNV (Arena - BG)" ...

Sources go by name only: their ports change with every restart of the songs PC.

Log: DIR/ndi-watch.YYYY-MM-DD.jsonl (UTC). Events: start, connect, format, gap, stall
(no frame for STALL_S), resume, minute, error. With --stills a picture of each source is kept every
so many seconds, named by the local time.
"""

import argparse
import ctypes
import json
import multiprocessing
import os
import signal
import sys
import time
from datetime import datetime, timezone

import ndi
from gaps import Tracker, reconnect_due
from stills import Stills

STALL_S = 1.0  # no frame for this long: log a stall, log the resume with its length
RECV_NAME = "wall-bridge ndi-watch (dev1)"


def utc(ts: float) -> str:
    return datetime.fromtimestamp(ts, timezone.utc).isoformat(timespec="milliseconds")


class Log:
    def __init__(self, directory: str):
        self.dir = directory
        os.makedirs(directory, exist_ok=True)

    def write(self, source: str, event: str, ts: float | None = None, **fields) -> None:
        ts = time.time() if ts is None else ts
        rec = {"t": utc(ts), "source": source, "event": event, **fields}
        line = json.dumps(rec)
        day = utc(ts)[:10]
        # One write of one short line to a file opened for append: whole lines, from any process.
        with open(os.path.join(self.dir, f"ndi-watch.{day}.jsonl"), "ab", buffering=0) as f:
            f.write((line + "\n").encode())
        print(line, flush=True)


def watch(name: str, library: str, log: Log, stills: Stills | None) -> None:
    # The handler of the program waits until the library comes back, and perhaps it never does.
    signal.signal(signal.SIGTERM, signal.SIG_DFL)
    try:
        lib = ndi.Ndi(library)
        recv = lib.connect(name, RECV_NAME)
    except (OSError, AttributeError, RuntimeError) as e:
        log.write(name, "error", reason=str(e))
        return
    log.write(name, "connect", library=os.path.realpath(library), version=lib.version())
    connected_at = time.time()
    reconnects = 0  # new receivers since the last frame
    dropped = 0  # pictures this receiver let go so far

    tracker = Tracker()
    fmt = None
    last_frame = time.time()
    stalled = False
    # Longest time our own loop spent outside recv_capture since the last frame: a gap
    # with a large loop_ms is on this receiver, not on the network or the sender.
    busy_ms = 0.0
    while True:
        kind, v = lib.capture(recv, 200)
        now = time.time()
        try:
            if kind == ndi.FRAME_VIDEO:
                cur = (v.xres, v.yres, v.rate_n, v.rate_d, v.fourcc)
                stamp, timecode = v.timestamp, v.timecode
                loop_ms, busy_ms = busy_ms, 0.0
                if stills and v.data and stills.is_due(now):
                    data = ctypes.string_at(v.data, v.line_stride * v.yres)
                    stills.keep(now, data, v.xres, v.yres, v.line_stride)
                kind = None  # freed here, never again in finally
                lib.free(recv, v)
                if cur != fmt:
                    fmt = cur
                    tracker.set_rate(cur[2], cur[3])
                    log.write(name, "format", now, xres=cur[0], yres=cur[1],
                              rate_n=cur[2], rate_d=cur[3], fourcc=cur[4])
                if stalled:
                    log.write(name, "resume", now, stalled_ms=round((now - last_frame) * 1000),
                              reconnects=reconnects)
                    stalled = False
                reconnects = 0
                before, dropped = dropped, lib.dropped(recv)
                gap = tracker.feed(now, stamp, dropped - before)
                if gap:
                    send = None if gap.send_ms is None else round(gap.send_ms, 1)
                    log.write(name, "gap", now, side=gap.side, recv_ms=round(gap.recv_ms, 1),
                              send_ms=send, expected_ms=round(gap.expected_ms, 2),
                              dropped=gap.dropped, loop_ms=round(loop_ms, 1), timecode=timecode)
                last_frame = now
            elif kind == ndi.FRAME_STATUS_CHANGE:
                log.write(name, "status_change", now,
                          connections=lib.connections(recv))
            if not stalled and now - last_frame > STALL_S:
                stalled = True
                tracker.reset()
                log.write(name, "stall", now, since=utc(last_frame),
                          connections=lib.connections(recv))
            if kind == ndi.FRAME_ERROR:
                time.sleep(0.2)  # comes back at once, unlike a capture that found nothing
            if kind in (ndi.FRAME_NONE, ndi.FRAME_ERROR) and reconnect_due(
                now, last_frame, connected_at, lib.connections(recv)
            ):
                lib.destroy(recv)
                try:
                    recv = lib.connect(name, RECV_NAME)
                except RuntimeError as e:
                    log.write(name, "error", reason=str(e))
                    return
                connected_at = time.time()
                reconnects += 1
                dropped = 0
            tracker.tick(now)
            for s in tracker.take_finished():
                log.write(name, "minute", s.start, frames=s.frames, gaps=s.gaps,
                          sender_gaps=s.sender_gaps, dropped=s.dropped,
                          max_recv_ms=round(s.max_recv_ms, 1),
                          max_send_ms=round(s.max_send_ms, 1))
        except Exception as e:  # keep receiving; a dead watcher would end the whole service
            print(f"{utc(now)} {name} loop error: {e!r}", file=sys.stderr, flush=True)
            time.sleep(1)
        finally:
            if kind == ndi.FRAME_VIDEO:
                lib.free(recv, v)
        busy_ms = max(busy_ms, (time.time() - now) * 1000)


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--library", required=True, help="libnstack.so or libndi.so.6")
    p.add_argument("--log-dir", required=True)
    p.add_argument("--stills", help="the folder for stills, one folder in it for each source")
    p.add_argument("--every", type=float, default=10, help="seconds from one still to the next")
    p.add_argument("sources", nargs="+", help="NDI source names")
    args = p.parse_args()
    # Ended so, it goes through the end of Python, which ends the receivers too.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    log = Log(args.log_dir)
    log.write("-", "start", sources=args.sources, stall_s=STALL_S, pid=os.getpid())
    watchers = []
    for name in args.sources:
        stills = Stills(os.path.join(args.stills, name), args.every) if args.stills else None
        t = multiprocessing.Process(target=watch, args=(name, args.library, log, stills),
                                    name=name, daemon=True)
        t.start()
        watchers.append(t)
    while all(t.is_alive() for t in watchers):
        time.sleep(5)
    log.write("-", "error", reason="a watcher ended")
    return 1


if __name__ == "__main__":
    sys.exit(main())
