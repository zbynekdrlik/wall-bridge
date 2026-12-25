"""Watch NDI sources for frame gaps and log them as JSON lines (ticket #15).

Runs on dev1, on the SNV LAN, so the production PCs carry no extra load beyond one more
NDI connection on the sender. Each source gets its own process: libndi-python holds the whole
process for about 1 s when it drops a receiver whose source is missing.

    ndi_watch.py --log-dir DIR "SONGS-SNV (Arena - BG)" ...

Sources go by name only: their ports change with every restart of the songs PC.

Log: DIR/ndi-watch.YYYY-MM-DD.jsonl (UTC). Events: start, connect, format, gap, stall
(no frame for STALL_S), resume, minute, error.
"""

import argparse
import json
import multiprocessing
import os
import sys
import time
from datetime import datetime, timezone

import NDIlib as ndi

from gaps import Tracker, reconnect_due

STALL_S = 1.0  # no frame for this long: log a stall, log the resume with its length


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


def connect(name: str):
    """A new receiver for the source of this name, or None."""
    src = ndi.Source()
    src.ndi_name = name
    cfg = ndi.RecvCreateV3()
    cfg.color_format = ndi.RECV_COLOR_FORMAT_FASTEST
    cfg.bandwidth = ndi.RECV_BANDWIDTH_HIGHEST
    cfg.ndi_recv_name = "wall-bridge ndi-watch (dev1)"
    recv = ndi.recv_create_v3(cfg)
    if recv is not None:
        ndi.recv_connect(recv, src)
    return recv


def watch(name: str, log: Log) -> None:
    if not ndi.initialize():
        log.write(name, "error", reason="NDI initialize failed")
        return
    recv = connect(name)
    if recv is None:
        log.write(name, "error", reason="recv_create_v3 returned None")
        return
    log.write(name, "connect")
    connected_at = time.time()
    reconnects = 0  # new receivers since the last frame

    tracker = Tracker()
    fmt = None
    last_frame = time.time()
    stalled = False
    # Longest time our own loop spent outside recv_capture since the last frame: a gap
    # with a large loop_ms is on this receiver, not on the network or the sender.
    busy_ms = 0.0
    while True:
        kind, v, a, m = ndi.recv_capture_v2(recv, 200)
        now = time.time()
        try:
            if kind == ndi.FRAME_TYPE_VIDEO:
                cur = (v.xres, v.yres, v.frame_rate_N, v.frame_rate_D, str(v.FourCC))
                stamp, timecode = v.timestamp, v.timecode
                loop_ms, busy_ms = busy_ms, 0.0
                kind = None  # freed here, never again in finally
                ndi.recv_free_video_v2(recv, v)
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
                gap = tracker.feed(now, stamp)
                if gap:
                    send = None if gap.send_ms is None else round(gap.send_ms, 1)
                    log.write(name, "gap", now, side=gap.side, recv_ms=round(gap.recv_ms, 1),
                              send_ms=send, expected_ms=round(gap.expected_ms, 2),
                              loop_ms=round(loop_ms, 1), timecode=timecode)
                last_frame = now
            elif kind == ndi.FRAME_TYPE_STATUS_CHANGE:
                log.write(name, "status_change", now,
                          connections=ndi.recv_get_no_connections(recv))
            if not stalled and now - last_frame > STALL_S:
                stalled = True
                tracker.reset()
                log.write(name, "stall", now, since=utc(last_frame),
                          connections=ndi.recv_get_no_connections(recv))
            if kind == ndi.FRAME_TYPE_NONE and reconnect_due(
                now, last_frame, connected_at, ndi.recv_get_no_connections(recv)
            ):
                ndi.recv_destroy(recv)
                recv = connect(name)
                if recv is None:
                    log.write(name, "error", reason="recv_create_v3 returned None")
                    return
                connected_at = time.time()
                reconnects += 1
            tracker.tick(now)
            for s in tracker.take_finished():
                log.write(name, "minute", s.start, frames=s.frames, gaps=s.gaps,
                          sender_gaps=s.sender_gaps, max_recv_ms=round(s.max_recv_ms, 1),
                          max_send_ms=round(s.max_send_ms, 1))
        except Exception as e:  # keep receiving; a dead watcher would end the whole service
            print(f"{utc(now)} {name} loop error: {e!r}", file=sys.stderr, flush=True)
            time.sleep(1)
        finally:
            if kind == ndi.FRAME_TYPE_VIDEO:
                ndi.recv_free_video_v2(recv, v)
            elif kind == ndi.FRAME_TYPE_AUDIO:
                ndi.recv_free_audio_v2(recv, a)
            elif kind == ndi.FRAME_TYPE_METADATA:
                ndi.recv_free_metadata(recv, m)
        busy_ms = max(busy_ms, (time.time() - now) * 1000)


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--log-dir", required=True)
    p.add_argument("sources", nargs="+", help="NDI source names")
    args = p.parse_args()
    log = Log(args.log_dir)
    log.write("-", "start", sources=args.sources, stall_s=STALL_S, pid=os.getpid())
    watchers = []
    for name in args.sources:
        t = multiprocessing.Process(target=watch, args=(name, log), name=name, daemon=True)
        t.start()
        watchers.append(t)
    while all(t.is_alive() for t in watchers):
        time.sleep(5)
    log.write("-", "error", reason="a watcher ended")
    return 1


if __name__ == "__main__":
    sys.exit(main())
