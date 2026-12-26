import unittest

from gaps import RECONNECT_S, TIMESTAMP_UNDEFINED, Tracker, reconnect_due

FRAME = 1 / 60  # seconds
TICK = 10_000_000 // 60  # NDI 100 ns units per frame


def run(tracker, frames):
    """frames: list of (recv_s, send_ticks); returns the gaps found."""
    return [g for g in (tracker.feed(r, s) for r, s in frames) if g]


class TrackerTest(unittest.TestCase):
    def test_even_frames_have_no_gap(self):
        t = Tracker()
        frames = [(100 + i * FRAME, i * TICK) for i in range(600)]
        self.assertEqual(run(t, frames), [])
        self.assertEqual(t.summary.frames, 600)

    def test_sender_pause_is_a_sender_gap(self):
        t = Tracker()
        frames = [(100 + i * FRAME, i * TICK) for i in range(10)]
        # 200 ms with no frames on either clock.
        frames.append((100 + 9 * FRAME + 0.2, 9 * TICK + 2_000_000))
        gaps = run(t, frames)
        self.assertEqual(len(gaps), 1)
        self.assertEqual(gaps[0].side, "sender")
        self.assertAlmostEqual(gaps[0].recv_ms, 200, delta=1)
        self.assertAlmostEqual(gaps[0].send_ms, 200, delta=1)

    def test_late_arrival_with_even_send_is_transport(self):
        t = Tracker()
        frames = [(100 + i * FRAME, i * TICK) for i in range(10)]
        # Next frame was sent on time but arrived 150 ms late.
        frames.append((100 + 9 * FRAME + 0.15, 10 * TICK))
        gaps = run(t, frames)
        self.assertEqual(len(gaps), 1)
        self.assertEqual(gaps[0].side, "transport")

    def test_pictures_our_receiver_let_go_are_not_the_senders_gap(self):
        t = Tracker()
        for i in range(10):
            t.feed(100 + i * FRAME, i * TICK)
        # Four pictures let go here: the next one is five frames later on both clocks.
        gap = t.feed(100 + 14 * FRAME, 14 * TICK, dropped=4)
        self.assertEqual((gap.side, gap.dropped), ("receiver", 4))
        self.assertEqual((t.summary.gaps, t.summary.sender_gaps, t.summary.dropped), (1, 0, 4))

    def test_the_count_may_come_a_frame_before_the_jump(self):
        t = Tracker()
        for i in range(10):
            t.feed(100 + i * FRAME, i * TICK, dropped=3 if i == 9 else 0)
        self.assertEqual(t.feed(100 + 13 * FRAME, 13 * TICK).side, "receiver")

    def test_a_sender_pause_with_one_picture_let_go_stays_the_senders(self):
        t = Tracker()
        for i in range(10):
            t.feed(100 + i * FRAME, i * TICK)
        self.assertEqual(t.feed(100 + 20 * FRAME, 20 * TICK, dropped=1).side, "sender")

    def test_an_old_count_does_not_excuse_a_later_sender_gap(self):
        t = Tracker()
        t.feed(100, 0, dropped=5)
        for i in range(1, 120):
            t.feed(100 + i * FRAME, i * TICK)
        self.assertEqual(t.feed(100 + 124 * FRAME, 124 * TICK).side, "sender")

    def test_pictures_let_go_during_a_stall_do_not_excuse_the_sender(self):
        t = Tracker()
        t.feed(99, 0)
        t.reset()
        for i in range(20):
            t.feed(100 + i * FRAME, i * TICK, dropped=10 if i == 0 else 0)
        self.assertEqual(t.feed(100 + 30 * FRAME, 30 * TICK).side, "sender")

    def test_two_frame_jitter_is_not_a_gap(self):
        t = Tracker()
        frames = [(100.0, 0), (100 + 2 * FRAME, 2 * TICK)]
        self.assertEqual(run(t, frames), [])

    def test_rate_sets_threshold(self):
        t = Tracker()
        t.set_rate(25, 1)  # 40 ms frames: 80 ms is normal-ish, not a gap
        frames = [(100.0, 0), (100.08, 800_000)]
        self.assertEqual(run(t, frames), [])

    def test_reset_skips_the_reconnect_pause(self):
        t = Tracker()
        run(t, [(100.0, 0), (100 + FRAME, TICK)])
        t.reset()
        self.assertEqual(run(t, [(105.0, 50_000_000)]), [])

    def test_summary_rolls_each_minute(self):
        t = Tracker()
        frames = [(59.5 + i * FRAME, i * TICK) for i in range(60)]  # crosses 60 s
        run(t, frames)
        done = t.take_finished()
        self.assertEqual(len(done), 1)
        self.assertEqual(done[0].start, 0)
        self.assertEqual(done[0].frames + t.summary.frames, 60)
        self.assertEqual(t.take_finished(), [])

    def test_summary_counts_gaps_and_max(self):
        t = Tracker()
        frames = [(100 + i * FRAME, i * TICK) for i in range(5)]
        frames.append((100 + 4 * FRAME + 0.3, 4 * TICK + 3_000_000))
        run(t, frames)
        s = t.summary
        self.assertEqual(s.gaps, 1)
        self.assertEqual(s.sender_gaps, 1)
        self.assertAlmostEqual(s.max_recv_ms, 300, delta=1)


    def test_unstamped_frame_is_unknown_not_sender(self):
        t = Tracker()
        frames = [(100.0, 0), (100.3, TIMESTAMP_UNDEFINED)]
        gaps = run(t, frames)
        self.assertEqual(len(gaps), 1)
        self.assertEqual(gaps[0].side, "unknown")
        self.assertIsNone(gaps[0].send_ms)
        self.assertEqual(t.summary.max_send_ms, 0.0)

    def test_tick_closes_the_minute_during_a_stall(self):
        t = Tracker()
        run(t, [(30.0, 0), (30 + FRAME, TICK)])
        t.tick(65.0)  # no frames since 30 s
        done = t.take_finished()
        self.assertEqual([s.start for s in done], [0])
        self.assertEqual(done[0].frames, 2)

    def test_tick_before_any_frame_does_nothing(self):
        t = Tracker()
        t.tick(65.0)
        self.assertIsNone(t.summary)
        self.assertEqual(t.take_finished(), [])


class ReconnectTest(unittest.TestCase):
    """The ports of the songs PC change at its restart, so a silent source is looked up again."""

    def test_a_source_that_sends_keeps_its_receiver(self):
        self.assertFalse(reconnect_due(now=1000.0, last_frame=999.9, connected_at=0.0, connections=0))

    def test_a_short_pause_keeps_the_receiver(self):
        self.assertFalse(reconnect_due(1000.0 + RECONNECT_S, last_frame=1000.0, connected_at=0.0, connections=0))

    def test_a_silent_source_gets_a_new_receiver(self):
        self.assertTrue(reconnect_due(1000.1 + RECONNECT_S, last_frame=1000.0, connected_at=0.0, connections=0))

    def test_the_new_receiver_gets_its_time_too(self):
        self.assertFalse(reconnect_due(1100.0, last_frame=1000.0, connected_at=1099.0, connections=0))
        self.assertTrue(reconnect_due(1100.0, last_frame=1000.0, connected_at=1094.0, connections=0))

    def test_a_connected_source_that_pauses_keeps_its_receiver(self):
        self.assertFalse(reconnect_due(1100.0, last_frame=1000.0, connected_at=0.0, connections=1))


if __name__ == "__main__":
    unittest.main()
