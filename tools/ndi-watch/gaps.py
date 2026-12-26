"""Frame gap tracking for one NDI source (pure, no NDI import).

Two clocks per frame:
- recv: when the frame reached us (our wall clock, seconds);
- send: the sender's NDI timestamp (100 ns units), stamped on songs-snv.

A gap in both clocks means the sender produced no frames (songs-snv side), unless our own
receiver let pictures go: the library counts those, and they jump on both clocks too. A gap on
recv while send stays even means frames were produced but arrived late (network or
transport). Each summary covers one minute so a service can be read at a glance.
"""

from dataclasses import dataclass, field

# A gap is an interval of more than this many expected frame intervals.
GAP_FACTOR = 2.5
# NDIlib_recv_timestamp_undefined: the sender did not stamp the frame.
TIMESTAMP_UNDEFINED = 0x7FFFFFFFFFFFFFFF
# A picture let go shows as a jump within this time, or not at all.
DROP_SEEN_S = 1.0
# A source gone for longer gets a new receiver, found by name (reconnect_due).
RECONNECT_S = 5.0


def reconnect_due(now: float, last_frame: float, connected_at: float, connections: int) -> bool:
    """A receiver that lost its source goes back to the old port, whoever sends there now.

    One that is still connected keeps its source: that only sends nothing at the moment.
    """
    return connections == 0 and now - max(last_frame, connected_at) > RECONNECT_S


@dataclass
class Gap:
    at: float  # recv time of the frame that ended the gap
    recv_ms: float
    send_ms: float | None  # None when either frame had no sender timestamp
    expected_ms: float
    dropped: int = 0  # pictures our receiver let go inside this gap

    @property
    def side(self) -> str:
        """Where the gap came from, judged by the two clocks and our own drops."""
        if self.send_ms is None:
            return "unknown"
        limit = self.expected_ms * GAP_FACTOR
        if self.send_ms - self.dropped * self.expected_ms > limit:
            return "sender"
        if self.dropped:
            return "receiver"
        return "transport"


@dataclass
class Summary:
    start: float
    frames: int = 0
    gaps: int = 0
    max_recv_ms: float = 0.0
    max_send_ms: float = 0.0
    sender_gaps: int = 0
    dropped: int = 0


@dataclass
class Tracker:
    """Feed every received video frame; returns a Gap when one ended."""

    expected_ms: float = 1000 / 60
    last_recv: float | None = None
    last_send: int | None = None
    summary: Summary | None = None
    pending_drops: int = 0  # let go, their jump not seen yet
    pending_since: float = 0.0
    finished: list = field(default_factory=list)

    def set_rate(self, n: int, d: int) -> None:
        if n > 0 and d > 0:
            self.expected_ms = 1000 * d / n

    def reset(self) -> None:
        """Forget the last frame, e.g. after a reconnect (that pause is logged apart)."""
        self.last_recv = None
        self.last_send = None
        self.pending_drops = 0

    def feed(self, recv: float, send: int, dropped: int = 0) -> Gap | None:
        """dropped: pictures the library let go since the last call."""
        self._roll(recv)
        s = self.summary
        s.frames += 1
        s.dropped += dropped
        if dropped and self.last_recv is not None:
            self.pending_drops += dropped
            self.pending_since = recv
        elif recv - self.pending_since > DROP_SEEN_S:
            self.pending_drops = 0
        gap = None
        if self.last_recv is not None:
            recv_ms = (recv - self.last_recv) * 1000
            stamped = TIMESTAMP_UNDEFINED not in (send, self.last_send)
            send_ms = (send - self.last_send) / 1e4 if stamped else None
            s.max_recv_ms = max(s.max_recv_ms, recv_ms)
            if send_ms is not None:
                s.max_send_ms = max(s.max_send_ms, send_ms)
            jump = max(round((send_ms or 0) / self.expected_ms) - 1, 0)
            own = min(jump, self.pending_drops)
            self.pending_drops -= own
            limit = self.expected_ms * GAP_FACTOR
            if recv_ms > limit or (send_ms or 0) > limit:
                gap = Gap(recv, recv_ms, send_ms, self.expected_ms, own)
                s.gaps += 1
                if gap.side == "sender":
                    s.sender_gaps += 1
        self.last_recv = recv
        self.last_send = send
        return gap

    def tick(self, now: float) -> None:
        """Close the minute even when no frame comes (during a stall)."""
        if self.summary is not None:
            self._roll(now)

    def _roll(self, now: float) -> None:
        minute = now - now % 60
        if self.summary is None:
            self.summary = Summary(minute)
        elif minute > self.summary.start:
            self.finished.append(self.summary)
            self.summary = Summary(minute)

    def take_finished(self) -> list:
        out, self.finished = self.finished, []
        return out
