//! Takes the pictures back from the card, sends them and counts them.

use crate::count::Counter;
use crate::draw::{News, SIZE};
use crate::memory;
use crate::pulse::Pulse;
use gpu_card::{Drawn, Picture, Still};
use ndi_stream::{Frame, Stream};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};
use tracing::info;
use wall_api::Output;

/// The numbers are told so often.
const ROUND: Duration = Duration::from_secs(10);

/// A picture on its way.
pub struct Going {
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
