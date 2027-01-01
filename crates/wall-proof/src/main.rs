//! The proof of wall-bridge#69: a 4K film, a 4K Spout picture and a text are drawn into one picture of
//! 2580x360 and sent over NDI, 60 times a second, while the rest of the computer does what it does
//! in a service. It says how long each picture took and how many were missed.

mod args;
mod beat;
mod count;
mod film;
mod memory;
mod ndi;
mod text;

use args::Args;
use beat::Beat;
use count::{Counter, Report};
use film::Film;
use gpu_card::{Card, Drawn, Ring, Still, Wanted};
use layers::{Composer, Form, Ground, Layer, Picture, Place};
use ndi::Sender;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

/// Three screens beside each other.
const CANVAS: [u32; 2] = [2580, 360];
const SCREEN: u32 = CANVAS[0] / 3;
const RATE: u32 = 60;
const OUT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// A line with numbers so often.
const LINE: Duration = Duration::from_secs(10);

fn main() -> ExitCode {
    let done = Args::read(std::env::args().skip(1))
        .map_err(|why| format!("{why}\n\n{}", args::USAGE))
        .and_then(|args| run(&args));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

struct Done {
    /// From the beginning of a picture until all of its points were back from the card.
    drawn: Report,
    /// The part of it after the card was given the work.
    card: Report,
    /// How long it then took to send it.
    sent: Report,
}

/// A picture on its way.
struct Going {
    began: Instant,
    given: Instant,
    missed: u64,
    drawn: Drawn,
}

fn run(args: &Args) -> Result<(), String> {
    let card = open(args)?;
    println!("card: {}", card.name);
    let ring = Ring::new(&card, OUT, CANVAS[0], CANVAS[1]).solid();
    let mut scene = Scene::new(&card, args)?;
    let sender = match &args.ndi {
        Some((name, library)) => Some(Sender::open(library, name)?),
        None => None,
    };
    let done = thread::scope(|scope| {
        // As many as the ring has: who draws never waits here.
        let (give, take) = sync_channel(gpu_card::RING);
        let still = args.still.as_deref();
        let sending = scope.spawn(move || receive(&take, sender.as_ref(), still));
        let drawing = draw(&ring, &mut scene, args, |going| give.send(going).is_ok());
        drop(give);
        let sent = sending.join().map_err(|_| "the sending broke down")?;
        // The reason for the end is most likely on the side where it began.
        drawing.and(sent)
    })?;
    println!("drawn and back: {}", done.drawn);
    println!("sent: {}", done.sent);
    println!("the film's part: {}", scene.films.report());
    #[cfg(windows)]
    println!(
        "looks at Spout: {}, new pictures {}",
        scene.looks.report(),
        scene.fresh
    );
    println!("until the card has the work: {}", scene.whole.report());
    println!("the card, and the way back: {}", done.card);
    if let Some(film) = &scene.film {
        println!("pictures of the film that came late: {}", film.missed());
    }
    Ok(())
}

/// The card on which the Spout sender draws, which only its name can say here.
fn open(args: &Args) -> Result<Card, String> {
    let fits = |adapter: &wgpu::Adapter| {
        let name = adapter.get_info().name;
        args.card.as_ref().is_none_or(|part| name.contains(part))
    };
    let wanted = Wanted {
        features: match args.film {
            Some(_) => wgpu::Features::TEXTURE_COMPRESSION_BC,
            None => wgpu::Features::empty(),
        },
        backends: cfg!(windows).then_some(wgpu::Backends::DX12),
        fits: Some(&fits),
    };
    Card::wanted(wanted).map_err(|e| e.to_string())
}

/// Draws until the time is over, somebody stops it, or nobody takes the pictures any more.
fn draw(
    ring: &Ring,
    scene: &mut Scene,
    args: &Args,
    mut give: impl FnMut(Going) -> bool,
) -> Result<(), String> {
    let start = Instant::now();
    let mut beat = Beat::new(RATE);
    // Those that the receiver was not told of yet.
    let mut missed = 0;
    let mut second = 0;
    loop {
        let (due, left_out) = beat.next(start.elapsed());
        missed += left_out;
        if due >= args.time {
            return Ok(());
        }
        // A look at the disk is not for every picture.
        if due.as_secs() != second {
            second = due.as_secs();
            if args.stop.as_ref().is_some_and(|file| file.exists()) {
                println!("stopped after {second} s");
                return Ok(());
            }
        }
        thread::sleep(due.saturating_sub(start.elapsed()));
        let began = Instant::now();
        let Some(room) = ring.room().map_err(|e| e.to_string())? else {
            missed += 1;
            continue;
        };
        scene.draw(&ring.view, due)?;
        scene.whole.drawn(began.elapsed(), 0);
        let encoder = scene
            .card
            .device
            .create_command_encoder(&Default::default());
        let drawn = ring.send(encoder, room).map_err(|e| e.to_string())?;
        let going = Going {
            began,
            given: Instant::now(),
            missed: std::mem::take(&mut missed),
            drawn,
        };
        if !give(going) {
            return Ok(());
        }
    }
}

/// Takes the pictures back from the card, sends them and counts.
fn receive(
    take: &Receiver<Going>,
    sender: Option<&Sender>,
    still: Option<&std::path::Path>,
) -> Result<Done, String> {
    let (mut drawn, mut sent) = (Counter::default(), Counter::default());
    let (mut drawn_all, mut sent_all) = (Counter::default(), Counter::default());
    let mut card = Counter::default();
    let mut line = Instant::now();
    let mut last = None;
    for going in take {
        let picture = going.drawn.wait().map_err(|e| e.to_string())?;
        drawn.drawn(going.began.elapsed(), going.missed);
        card.drawn(going.given.elapsed(), 0);
        let began = Instant::now();
        if let Some(sender) = sender {
            sender.send(&picture, CANVAS, RATE);
        }
        sent.drawn(began.elapsed(), 0);
        if line.elapsed() >= LINE {
            line = Instant::now();
            let memory = memory::used().map_or("unknown".into(), |mb| format!("{mb} MB"));
            println!(
                "{} | sent p99 {:.2} ms | {memory}",
                drawn.report(),
                sent.report().p99
            );
            drawn_all.add(std::mem::take(&mut drawn));
            sent_all.add(std::mem::take(&mut sent));
            if still.is_some() {
                last = Some(copy(&picture));
            }
        } else if still.is_some() && last.is_none() {
            last = Some(copy(&picture));
        }
    }
    if let (Some(path), Some(picture)) = (still, last) {
        let named = |why: String| format!("{}: {why}", path.display());
        let file = std::fs::File::create(path).map_err(|e| named(e.to_string()))?;
        picture.write_png(file).map_err(|e| named(e.to_string()))?;
    }
    drawn_all.add(drawn);
    sent_all.add(sent);
    Ok(Done {
        drawn: drawn_all.report(),
        card: card.report(),
        sent: sent_all.report(),
    })
}

/// Without the rest of its rows.
fn copy(picture: &gpu_card::Picture) -> Still {
    let row = CANVAS[0] as usize * 4;
    let rows = picture.rgba().chunks_exact(picture.stride());
    Still {
        width: CANVAS[0],
        height: CANVAS[1],
        rgba: rows.flat_map(|line| &line[..row]).copied().collect(),
    }
}

/// What is drawn.
struct Scene {
    composer: Composer,
    film: Option<Film>,
    text: Option<Picture>,
    /// How long it took to have the film's picture on its way to the card.
    films: Counter,
    /// How long all of it took until the card had the work.
    whole: Counter,
    #[cfg(windows)]
    live: Option<spout_in::Live>,
    /// How long it took to ask the sender, and to copy its picture when it was a new one.
    #[cfg(windows)]
    looks: Counter,
    #[cfg(windows)]
    fresh: u64,
    card: Card,
}

impl Scene {
    fn new(card: &Card, args: &Args) -> Result<Scene, String> {
        #[cfg(not(windows))]
        if args.spout.is_some() {
            return Err("Spout is there only on Windows".into());
        }
        let film = args
            .film
            .as_deref()
            .map(|path| Film::open(card, path, CANVAS));
        let text = args.text.as_ref().map(|(words, font)| {
            let size = [SCREEN, CANVAS[1]];
            upload(card, &text::paint(words, font, size)?, size)
        });
        #[cfg(windows)]
        let live = args
            .spout
            .as_ref()
            .map(|name| spout_in::Live::follow(&card.device, name).map_err(|e| e.to_string()));
        Ok(Scene {
            composer: Composer::new(&card.device, CANVAS, OUT).map_err(|e| e.to_string())?,
            film: film.transpose()?,
            text: text.transpose()?,
            films: Counter::default(),
            whole: Counter::default(),
            #[cfg(windows)]
            live: live.transpose()?,
            #[cfg(windows)]
            looks: Counter::default(),
            #[cfg(windows)]
            fresh: 0,
            card: card.clone(),
        })
    }

    fn draw(&mut self, to: &wgpu::TextureView, at: Duration) -> Result<(), String> {
        let mut layers = Vec::new();
        let place = |left: u32, width: u32| Place {
            left: left as f32,
            width: width as f32,
            height: CANVAS[1] as f32,
            ..Default::default()
        };
        let mut lay = |picture, place| {
            layers.push(Layer {
                picture,
                place,
                ..Default::default()
            });
        };
        if let Some(film) = &mut self.film {
            let began = Instant::now();
            let picture = film.at(at.as_secs_f64())?;
            self.films.drawn(began.elapsed(), 0);
            if let Some(picture) = picture {
                lay(picture, place(0, CANVAS[0]));
            }
        }
        #[cfg(windows)]
        if let Some(live) = &mut self.live {
            let began = Instant::now();
            let seen = live.look().map_err(|e| e.to_string())?;
            self.fresh += u64::from(seen == spout_in::Seen::New);
            self.looks.drawn(began.elapsed(), 0);
            if let Some(texture) = live.newest() {
                let size = [texture.width(), texture.height()];
                let picture = Picture::new(&texture, size, Form::Opaque);
                lay(picture.map_err(|e| e.to_string())?, place(SCREEN, SCREEN));
            }
        }
        if let Some(text) = &self.text {
            lay(text.clone(), place(0, SCREEN));
        }
        let mut encoder = self.card.device.create_command_encoder(&Default::default());
        self.composer.draw(&mut encoder, to, Ground::Black, &layers);
        let work = self
            .card
            .submit(encoder)
            .ok_or("the card refused the work")?;
        #[cfg(windows)]
        if let Some(live) = &mut self.live {
            live.used(work);
        }
        #[cfg(not(windows))]
        let _ = work;
        Ok(())
    }
}

fn upload(card: &Card, points: &[u8], [width, height]: [u32; 2]) -> Result<Picture, String> {
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    let texture = card.target("text", OUT, [width, height], usage);
    let layout = wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(width * 4),
        rows_per_image: None,
    };
    (card.queue).write_texture(texture.as_image_copy(), points, layout, texture.size());
    Picture::new(&texture, [width, height], Form::Multiplied).map_err(|e| e.to_string())
}
