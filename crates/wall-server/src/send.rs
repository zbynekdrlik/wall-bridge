//! Takes the pictures back from the card, sends them and counts them.

use crate::count::Counter;
use crate::draw::News;
use crate::memory;
use crate::pulse::Pulse;
use gpu_card::{Drawn, Picture, RING, Still};
use ndi_stream::{Frame, NdiError, Stream};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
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

/// A part of the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    /// Left and top.
    pub begin: [u32; 2],
    pub size: [u32; 2],
}

impl Part {
    /// Its rows, each with what lies beside it in the picture up to where the next one begins.
    fn of<'a>(&self, picture: &'a Picture) -> &'a [u8] {
        let [top, long] =
            [self.begin[1], self.size[1]].map(|rows| rows as usize * picture.stride());
        let from = top + self.begin[0] as usize * 4;
        &picture.rgba()[from..from + long]
    }

    fn copy(&self, picture: &Picture) -> Still {
        let [width, height] = self.size;
        let rows = self.of(picture).chunks_exact(picture.stride());
        let rows = rows.flat_map(|row| &row[..width as usize * 4]);
        Still {
            width,
            height,
            rgba: rows.copied().collect(),
        }
    }
}

/// A picture that is back from the card, for all who send a part of it.
struct Back {
    late: Duration,
    began: Instant,
    picture: Picture,
}

/// Who needs the pictures besides the streams.
pub struct Others<'a> {
    /// What of them people look at.
    pub view: Part,
    /// Whoever asks gets the next one.
    pub asked: &'a mut mpsc::Receiver<oneshot::Sender<Still>>,
    pub news: &'a mpsc::UnboundedSender<News>,
    pub pulse: &'a Pulse,
}

/// Until no more pictures come. Every stream has a thread of its own: a large one takes some milliseconds
/// for a picture, and the others do not wait for it.
pub fn run(
    take: &Receiver<Going>,
    streams: &[(Part, &Stream)],
    others: Others,
) -> anyhow::Result<()> {
    thread::scope(|scope| {
        let mut gives = Vec::new();
        let mut threads = Vec::new();
        for (number, (part, stream)) in streams.iter().enumerate() {
            // Nobody waits here: there are never more pictures than the ring has. One who is slow keeps
            // them, and then some are left out for all.
            let (give, back) = sync_channel(RING);
            let thread = thread::Builder::new().name(format!("send {number}"));
            threads.push(thread.spawn_scoped(scope, move || send(&back, *part, stream))?);
            gives.push(give);
        }
        let done = collect(take, gives, others);
        for thread in threads {
            let sent = thread.join();
            sent.map_err(|_| anyhow::anyhow!("the sending broke down"))??;
        }
        done
    })
}

fn send(back: &Receiver<Arc<Back>>, part: Part, stream: &Stream) -> Result<(), NdiError> {
    for one in back {
        wait(one.late, one.began);
        let [width, height] = part.size;
        stream.send(Frame {
            width,
            height,
            stride: one.picture.stride(),
            rgba: part.of(&one.picture),
            solid: true,
        })?;
    }
    Ok(())
}

fn collect(
    take: &Receiver<Going>,
    gives: Vec<SyncSender<Arc<Back>>>,
    others: Others,
) -> anyhow::Result<()> {
    let mut counter = Counter::default();
    let mut round = Instant::now();
    for going in take {
        let (late, began) = (going.late, going.began);
        let picture = going.drawn.wait()?;
        counter.drawn(going.wrote, began.elapsed(), going.missed);
        let back = Arc::new(Back {
            late,
            began,
            picture,
        });
        for give in &gives {
            // Who does not take it any more has the reason.
            if give.send(back.clone()).is_err() {
                return Ok(());
            }
        }
        others.pulse.beat();
        while let Ok(who) = others.asked.try_recv() {
            let _ = who.send(others.view.copy(&back.picture));
        }
        if round.elapsed() >= ROUND {
            round = Instant::now();
            let report = std::mem::take(&mut counter).report();
            let memory = memory::used();
            info!(%report, memory, "the last ten seconds");
            let _ = others.news.send(News::Output(Output {
                pictures: report.pictures as u32,
                missed: report.missed as u32,
                p99_ms: report.p99 as f32,
                memory_mb: memory.unwrap_or_default() as u32,
            }));
        }
    }
    Ok(())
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
