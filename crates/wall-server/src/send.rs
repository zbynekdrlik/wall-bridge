//! Takes the pictures back from the card, sends them and counts them.

use crate::count::Counter;
use crate::draw::{News, SIZE};
use crate::memory;
use crate::pulse::Pulse;
use gpu_card::{Drawn, Picture, Still};
use ndi_stream::{Frame, Stream};
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};
use tracing::info;
use wall_api::Output;

/// The numbers are told so often.
const ROUND: Duration = Duration::from_secs(10);

/// So long after its moment a picture is handed over, also when it is drawn sooner. vdisplay shows it by
/// when that was: the drawing takes 1 to 12 ms, and of uneven ones two fall into one refresh now and then.
/// What is up to 4.8 ms late it evens out itself (`HYSTERESIS_NS` in its `wall.rs`).
const HANDED_OVER: Duration = Duration::from_millis(8);

/// Waits until a picture may be handed over, whose drawing began then, so long after its moment.
fn wait(late: Duration, began: Instant) {
    thread::sleep(HANDED_OVER.saturating_sub(late + began.elapsed()));
}

/// A picture on its way.
pub struct Going {
    /// So long after the moment that it shows the drawing began.
    pub late: Duration,
    pub began: Instant,
    /// The card had the work after so long.
    pub wrote: Duration,
    /// So many before it were left out.
    pub missed: u64,
    pub drawn: Drawn,
}

/// Until no more pictures come. Whoever asks gets the next one.
pub fn run(
    take: &Receiver<Going>,
    stream: Option<&Stream>,
    asked: &mut mpsc::Receiver<oneshot::Sender<Still>>,
    news: &mpsc::UnboundedSender<News>,
    pulse: &Pulse,
) -> anyhow::Result<()> {
    let mut counter = Counter::default();
    let mut round = Instant::now();
    for going in take {
        let picture = going.drawn.wait()?;
        counter.drawn(going.wrote, going.began.elapsed(), going.missed);
        if let Some(stream) = stream {
            wait(going.late, going.began);
            let [width, height] = SIZE;
            stream.send(Frame {
                width,
                height,
                stride: picture.stride(),
                rgba: picture.rgba(),
                solid: true,
            })?;
        }
        pulse.beat();
        while let Ok(who) = asked.try_recv() {
            let _ = who.send(copy(&picture));
        }
        if round.elapsed() >= ROUND {
            round = Instant::now();
            let report = std::mem::take(&mut counter).report();
            let memory = memory::used();
            info!(%report, memory, "the last ten seconds");
            let _ = news.send(News::Output(Output {
                pictures: report.pictures as u32,
                missed: report.missed as u32,
                p99_ms: report.p99 as f32,
                memory_mb: memory.unwrap_or_default() as u32,
            }));
        }
    }
    Ok(())
}

/// Without the rest of its rows.
fn copy(picture: &Picture) -> Still {
    let row = SIZE[0] as usize * 4;
    let rows = picture.rgba().chunks_exact(picture.stride());
    Still {
        width: SIZE[0],
        height: SIZE[1],
        rgba: rows.flat_map(|line| &line[..row]).copied().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// cam3 shows a picture by when it was handed over. 18 of 11,106 fell into the refresh of another one
    /// while they came as soon as they were drawn (1.1.2027, #69).
    #[test]
    fn pictures_are_handed_over_evenly_however_long_they_take_to_draw() {
        let ms = Duration::from_millis;
        for (late, drawn) in [(0, 0), (0, 5), (3, 0), (3, 4)] {
            let began = Instant::now();
            thread::sleep(ms(drawn));
            wait(ms(late), began);
            let after = ms(late) + began.elapsed();
            assert!(
                after >= ms(8),
                "{late} ms late, drawn in {drawn}: {after:?}"
            );
        }
        // A late one goes at once. A whole second, so that a busy computer does not matter.
        let began = Instant::now();
        wait(ms(1000), began);
        assert!(began.elapsed() < ms(1000));
    }
}
