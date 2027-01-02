//! Films that somebody sends to the page. They come in parts, because what lies between the page and
//! the program takes no large ones, and ffmpeg makes them into DXV, which the card reads by itself.

use crate::store::Store;
use film_source::{Film, Picture, is_photo};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use tracing::{info, warn};
use wall_api::{Arriving, Step};
use wall_core::LARGEST;

/// What the wall can show of a 4K film.
const WIDE: u32 = 3840;

/// A rate above 30 is halved as often as it takes, and nothing is wider than this many points. The codec
/// needs sides that can be divided by 4.
fn pictures(wide: u32) -> String {
    format!(
        "fps=source_fps/ceil(source_fps/30.01),\
         scale=trunc(min({wide}\\,iw)/4)*4:trunc(ih*min(1\\,{wide}/iw)/4)*4"
    )
}

/// A film may last so many seconds.
const LONGEST: f64 = 600.0;
/// So much of the disk a second of it takes, when it is a large one: 2 GB a minute.
const A_SECOND: f64 = (2_u64 << 30) as f64 / 60.0;

/// What ffmpeg makes, and what it says. Nobody can send files with such names. When the program breaks
/// down its ffmpeg goes on, so each start has names of its own.
fn own_names() -> [String; 2] {
    let id = std::process::id();
    [format!(".made-{id}.mov"), format!(".said-{id}.txt")]
}

const FULL: &str = "Na disku počítača so stenou nie je na toto video dosť miesta";
const NOT_SAVED: &str = "Nedá sa to uložiť na disk počítača so stenou";

/// The last part of a finished film can still come again for so long: only the answer was lost.
const REPEAT: Duration = Duration::from_secs(60);

/// Why a part was not taken.
#[derive(Debug, thiserror::Error)]
pub enum NoPart {
    #[error("{0:?} cannot be the name of a file here")]
    Name(String),
    #[error("this part does not follow the one before")]
    Order,
    #[error("the disk is too full for it")]
    Full,
    #[error(transparent)]
    File(#[from] io::Error),
}

/// A film on its way.
#[derive(Debug, Clone)]
pub struct One {
    pub told: Arriving,
    /// So much of it is here, of so much.
    have: u64,
    of: u64,
    last: Instant,
}

/// What ffmpeg does now.
#[derive(Default)]
struct Work {
    has_ended: bool,
    child: Option<Child>,
}

pub struct Films {
    ffmpeg: PathBuf,
    /// In bytes: what other programs need of the disk.
    keep_free: u64,
    /// What is not finished lies here.
    new: PathBuf,
    media: PathBuf,
    all: watch::Sender<Vec<One>>,
    /// Files that are films now: the name, the size, and since when.
    finished: Mutex<Vec<(String, u64, Instant)>>,
    /// Parts are written one after the other.
    writing: Mutex<()>,
    /// One film is converted after the other.
    converting: Mutex<()>,
    work: Mutex<Work>,
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Films {
    /// What an earlier start has not finished is gone.
    pub fn new(store: &Store, ffmpeg: PathBuf, keep_free_gb: u32) -> io::Result<Films> {
        let (new, media) = (store.folder("new"), store.folder("media"));
        for left in fs::read_dir(&new)? {
            let left = left?.path();
            if let Err(why) = fs::remove_file(&left) {
                warn!(left = %left.display(), %why, "it stays");
            }
        }
        Ok(Films {
            ffmpeg,
            keep_free: u64::from(keep_free_gb) << 30,
            new,
            media,
            all: watch::Sender::default(),
            finished: Mutex::default(),
            writing: Mutex::default(),
            converting: Mutex::default(),
            work: Mutex::default(),
        })
    }

    pub fn watch(&self) -> watch::Receiver<Vec<One>> {
        self.all.subscribe()
    }

    /// Takes a part of a file that has `of` bytes, and says whether that was the last one: then it is
    /// to be converted. The first part begins anew. One that came already is fine, because who
    /// sends does not know it when only the answer was lost.
    pub fn take(&self, file: &str, from: u64, of: u64, part: &[u8]) -> Result<bool, NoPart> {
        if !is_name(file) {
            return Err(NoPart::Name(file.into()));
        }
        let _writing = lock(&self.writing);
        let now = self
            .all
            .borrow()
            .iter()
            .find(|one| one.told.file == file)
            .cloned();
        let coming = now.filter(|one| one.told.trouble.is_none());
        let to = from + part.len() as u64;
        let is_all = to == of;
        let is_known = match &coming {
            Some(one) => one.told.step == Step::Converting && one.of == of,
            None => self.is_finished(file, of),
        };
        if is_all && is_known {
            return Ok(false);
        }
        let have = match &coming {
            Some(one) if one.told.step == Step::Converting => return Err(NoPart::Order),
            Some(one) if one.of != of && from > 0 => return Err(NoPart::Order),
            Some(one) => one.have,
            None => 0,
        };
        if to > of || part.is_empty() {
            return Err(NoPart::Order);
        }
        if from == 0 && !self.has_room(of) {
            return Err(NoPart::Full);
        }
        let path = self.new.join(file);
        if from == 0 || from == have {
            let mut options = OpenOptions::new();
            let options = options.write(true).create(from == 0).truncate(false);
            let mut file = options.open(&path)?;
            // Of a part that was not written to its end nothing stays.
            file.set_len(from)?;
            file.seek(SeekFrom::End(0))?;
            file.write_all(part)?;
        } else if to != have {
            return Err(NoPart::Order);
        }
        self.all.send_modify(|all| {
            // Who sends something new has seen what went wrong before.
            all.retain(|one| one.told.file != file && (from > 0 || one.told.trouble.is_none()));
            all.push(One {
                told: Arriving {
                    file: file.into(),
                    step: if is_all {
                        Step::Converting
                    } else {
                        Step::Coming
                    },
                    part: if is_all { 0.0 } else { to as f32 / of as f32 },
                    trouble: None,
                },
                have: to,
                of,
                last: Instant::now(),
            });
        });
        Ok(is_all)
    }

    /// So much can be written without taking from others what they need.
    fn has_room(&self, bytes: u64) -> bool {
        match fs4::available_space(&self.new) {
            Ok(free) => free.saturating_sub(self.keep_free) >= bytes,
            Err(why) => {
                warn!(%why, "how much of the disk is free is not known");
                true
            }
        }
    }

    /// A file of this name and size has become a film a moment ago.
    fn is_finished(&self, file: &str, of: u64) -> bool {
        let mut finished = lock(&self.finished);
        finished.retain(|(.., since)| REPEAT.checked_sub(since.elapsed()).is_some());
        finished
            .iter()
            .any(|(name, size, _)| name == file && *size == of)
    }

    /// Gives up what has not gone on for so long.
    pub fn give_up(&self, after: Duration) {
        let _writing = lock(&self.writing);
        let has_stopped = |one: &One| {
            one.told.step == Step::Coming
                && one.told.trouble.is_none()
                && one.last.elapsed() >= after
        };
        let stopped: Vec<_> = {
            let all = self.all.borrow();
            let stopped = all.iter().filter(|one| has_stopped(one));
            stopped.map(|one| one.told.file.clone()).collect()
        };
        for file in stopped {
            self.fail(&file, "Nahrávanie sa prerušilo, skús to znova");
        }
    }

    /// Makes a film that is here into one that can be chosen, for the stage of this show first of all. This
    /// takes its time.
    pub fn convert(&self, file: &str, by: &Store) {
        let _converting = lock(&self.converting);
        let made = self.finish(file, width_for(by));
        for left in own_names() {
            let _ = fs::remove_file(self.new.join(left));
        }
        match made {
            Ok(name) => {
                info!(file, name, "a new film");
                let _ = fs::remove_file(self.new.join(file));
                // First it is in the menu, and then it is not on its way any more.
                by.look_again();
                let _writing = lock(&self.writing);
                self.all.send_modify(|all| {
                    for one in all.extract_if(.., |one| one.told.file == file) {
                        lock(&self.finished).push((one.told.file, one.of, Instant::now()));
                    }
                });
            }
            Err(why) => self.fail(file, why),
        }
    }

    /// The name for a film that lies elsewhere on this computer: that of the same one, when it is here
    /// already, and otherwise one that nobody has.
    pub fn name_for(&self, from: &Path, is_taken: impl Fn(&str) -> bool) -> Option<String> {
        let file = from.file_name()?.to_str()?;
        let (title, end) = file.rsplit_once('.').unwrap_or((file, ""));
        let end = if is_photo(from) {
            &end.to_lowercase()
        } else {
            "mov"
        };
        let about = |path: &Path| fs::metadata(path).ok();
        let own = about(from)?;
        // One that was converted has the time of the one that it was made from.
        let is_same = |other: &fs::Metadata| {
            other.len() == own.len() || other.modified().ok() == own.modified().ok()
        };
        let mut names = names(title, end);
        let name = names.find(|name| {
            let other = about(&self.media.join(name));
            !is_taken(name) && other.is_none_or(|other| is_same(&other))
        });
        name.filter(|name| is_name(name))
    }

    /// Takes over films that lie elsewhere on this computer, each under a name of [`Films::name_for`]. This
    /// takes its time, and how it goes on is told as of those that somebody sends.
    pub fn adopt(&self, wanted: &[(String, PathBuf)], by: &Store) {
        let is_here = |name: &str| self.media.join(name).exists();
        let wanted: Vec<_> = wanted.iter().filter(|(name, _)| !is_here(name)).collect();
        self.all.send_modify(|all| {
            all.retain(|one| !wanted.iter().any(|(name, _)| one.told.file == *name));
            all.extend(wanted.iter().map(|(name, _)| One {
                told: Arriving {
                    file: name.clone(),
                    step: Step::Converting,
                    part: 0.0,
                    trouble: None,
                },
                have: 0,
                of: 0,
                last: Instant::now(),
            }));
        });
        let wide = width_for(by);
        for (name, from) in wanted {
            let _converting = lock(&self.converting);
            let taken = self.take_over(name, from, wide);
            for left in own_names() {
                let _ = fs::remove_file(self.new.join(left));
            }
            match taken {
                Ok(()) => {
                    info!(name, from = %from.display(), "a film of this computer");
                    by.look_again();
                    let is_it = |one: &One| one.told.file == *name;
                    self.all.send_modify(|all| all.retain(|one| !is_it(one)));
                }
                Err(why) => {
                    warn!(name, from = %from.display(), why, "no new film");
                    self.tell(name, |told| told.trouble = Some(why.into()));
                }
            }
        }
    }

    fn take_over(&self, name: &str, from: &Path, wide: u32) -> Result<(), &'static str> {
        let target = self.media.join(name);
        let [made, said] = own_names().map(|name| self.new.join(name));
        let not_saved = |why: io::Error| {
            warn!(name, %why, "not saved");
            NOT_SAVED
        };
        match read(from) {
            Ok(()) => {
                // On the same disk it takes no room, and it stays here when somebody throws that one away.
                if fs::hard_link(from, &target).is_ok() {
                    return Ok(());
                }
                let size = fs::metadata(from).map_err(not_saved)?.len();
                if !self.has_room(size) {
                    return Err(FULL);
                }
                fs::copy(from, &made).map_err(not_saved)?;
            }
            Err(why) if is_photo(from) => {
                warn!(name, why, "no photo");
                return Err("Obrázok sa nedá otvoriť");
            }
            Err(why) => {
                info!(name, why, "it has to be converted");
                self.make(name, from, wide, &made, &said)?;
                // So the next show that wants the same one finds it, see `name_for`.
                let marked = fs::metadata(from).and_then(|one| one.modified());
                let marked = marked.and_then(|at| {
                    let made = File::options().write(true).open(&made)?;
                    made.set_modified(at)
                });
                if let Err(why) = marked {
                    warn!(name, %why, "it will be converted again for another show");
                }
            }
        }
        fs::rename(made, target).map_err(not_saved)
    }

    /// Ends ffmpeg, and lets nothing begin any more.
    pub fn end(&self) {
        let mut work = lock(&self.work);
        work.has_ended = true;
        if let Some(child) = &mut work.child {
            let _ = child.kill();
        }
    }

    fn fail(&self, file: &str, why: &str) {
        warn!(file, why, "no new film");
        let _ = fs::remove_file(self.new.join(file));
        self.tell(file, |told| told.trouble = Some(why.into()));
    }

    fn tell(&self, file: &str, what: impl FnOnce(&mut Arriving)) {
        self.all.send_modify(|all| {
            if let Some(one) = all.iter_mut().find(|one| one.told.file == file) {
                what(&mut one.told);
            }
        });
    }

    /// Gives the name that it has in the menu. What went wrong is for people.
    fn finish(&self, file: &str, wide: u32) -> Result<String, &'static str> {
        let from = self.new.join(file);
        let [made, said] = own_names().map(|name| self.new.join(name));
        let (title, end) = file.rsplit_once('.').unwrap_or((file, ""));
        let (ready, end) = match read(&from) {
            Ok(_) if is_photo(&from) => (from, end),
            Ok(_) => (from, "mov"),
            Err(why) if is_photo(&from) => {
                warn!(file, why, "no photo");
                return Err("Obrázok sa nedá otvoriť");
            }
            Err(why) => {
                info!(file, why, "it has to be converted");
                self.make(file, &from, wide, &made, &said)?;
                (made, "mov")
            }
        };
        let media = &self.media;
        let name = names(title, end).find(|name| !media.join(name).exists());
        let name = name.expect("there is always another number");
        fs::rename(ready, media.join(&name)).map_err(|why| {
            warn!(name, %why, "not saved");
            NOT_SAVED
        })?;
        Ok(name)
    }

    fn ffmpeg(&self) -> Command {
        let mut command = Command::new(&self.ffmpeg);
        command.args(["-hide_banner", "-nostdin", "-y"]);
        command.stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // IDLE_PRIORITY_CLASS and CREATE_NO_WINDOW: everything that plays is more important.
            command.creation_flags(0x0800_0040);
        }
        command
    }

    /// Makes the film in `from` into one for the card. People know it as `file`.
    fn make(
        &self,
        file: &str,
        from: &Path,
        wide: u32,
        to: &Path,
        said: &Path,
    ) -> Result<(), &'static str> {
        const MISSING: &str = "Na počítači so stenou chýba ffmpeg, bez neho sa video nedá prerobiť";
        const FAILED: &str = "Video sa nepodarilo prerobiť";
        let told = self.ffmpeg().arg("-i").arg(from).output();
        let told = told.map_err(|why| {
            warn!(ffmpeg = %self.ffmpeg.display(), %why, "it does not start");
            MISSING
        })?;
        let told = String::from_utf8_lossy(&told.stderr);
        if !told.contains("Video: ") {
            return Err("V tomto súbore nie je video ani obrázok");
        }
        let seconds = seconds(&told);
        if !seconds.is_none_or(|seconds| (0.0..=LONGEST).contains(&seconds)) {
            return Err("Video je dlhšie ako 10 minút, zabralo by priveľa miesta na disku");
        }
        if !self.has_room((seconds.unwrap_or(LONGEST) * A_SECOND) as u64) {
            return Err(FULL);
        }
        // Into a file: a pipe that nobody reads would hold ffmpeg up.
        let out = {
            let mut work = lock(&self.work);
            if work.has_ended {
                return Err(FAILED);
            }
            let errors = File::create(said).map_err(|_| FAILED)?;
            let mut command = self.ffmpeg();
            command.args(["-v", "error", "-nostats", "-progress", "pipe:1", "-i"]);
            command.arg(from);
            command.args(["-map", "0:v:0", "-an", "-map_metadata", "-1"]);
            // For one that does not tell how long it is.
            command.args(["-t", &LONGEST.to_string()]);
            command.args(["-vf", &pictures(wide), "-c:v", "dxv"]);
            command.arg(to);
            command.stdout(Stdio::piped()).stderr(errors);
            let child = work.child.insert(command.spawn().map_err(|_| MISSING)?);
            child.stdout.take()
        };
        for line in out.into_iter().flat_map(|out| BufReader::new(out).lines()) {
            if let Some(done) = line.ok().as_deref().and_then(done) {
                self.tell(file, |told| {
                    let part = seconds.map_or(0.0, |seconds| done / seconds);
                    told.part = part.clamp(0.0, 1.0) as f32;
                });
            }
        }
        let child = lock(&self.work).child.take();
        let ended = child.map(|mut child| child.wait());
        if !matches!(ended, Some(Ok(status)) if status.success()) {
            let said = fs::read_to_string(said).unwrap_or_default();
            let said: String = said.chars().take(2000).collect();
            warn!(file, said, "ffmpeg");
            return Err(FAILED);
        }
        read(to).map_err(|why| {
            warn!(file, why, "what ffmpeg made cannot be used");
            FAILED
        })
    }
}

/// The name of a film, and what it is called when others have that already.
fn names(title: &str, end: &str) -> impl Iterator<Item = String> {
    (1..=u16::MAX).map(move |number| match number {
        1 => format!("{title}.{end}"),
        _ => format!("{title} ({number}).{end}"),
    })
}

/// So many points a film can have at most. One for the map of the stage keeps every point of it.
fn width_for(by: &Store) -> u32 {
    by.now().stage.map_width().clamp(WIDE, LARGEST)
}

/// A still is read for a place of this size when it is tried.
const TRIED: [u32; 2] = [1920, 1080];

/// Whether the card gets pictures out of it. ffmpeg before version 8 wrote some that nobody can read.
fn read(path: &Path) -> Result<(), String> {
    Film::open(path, TRIED)?.read(0, &mut Picture::default())
}

/// Whether Windows takes it as the name of a file, and nothing else than a file.
pub fn is_name(file: &str) -> bool {
    let is_bad = |one: char| one.is_control() || r#"<>:"/\|?*"#.contains(one);
    !file.starts_with(['.', ' '])
        && !file.ends_with(['.', ' '])
        && (1..=150).contains(&file.chars().count())
        && !file.contains(is_bad)
}

/// How long a film is, from what ffmpeg tells of it: `Duration: 00:01:02.50, start: …`.
fn seconds(told: &str) -> Option<f64> {
    let (_, rest) = told.split_once("Duration: ")?;
    let parts = rest.split(',').next()?.split(':');
    parts
        .map(|part| part.parse::<f64>().ok())
        .try_fold(0.0, |all, part| Some(all * 60.0 + part?))
}

/// How far ffmpeg is, in seconds of the film.
fn done(line: &str) -> Option<f64> {
    let micros = line.strip_prefix("out_time_us=")?;
    Some(micros.parse::<f64>().ok()? / 1e6)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_ffmpeg_tells_is_understood() {
        let told = "Input #0\n  Duration: 01:02:03.50, start: 0.0, bitrate: 97 kb/s\n";
        assert_eq!(seconds(told), Some(3723.5));
        assert_eq!(seconds("  Duration: N/A, start: 0.0"), None);
        assert_eq!(seconds("nothing"), None);
        assert_eq!(done("out_time_us=1500000"), Some(1.5));
        assert_eq!(done("out_time_us=N/A"), None);
        assert_eq!(done("frame=12"), None);
    }

    #[test]
    fn a_name_is_only_a_name() {
        for good in ["a.mp4", "Kázeň 3. 1. (nová).mov", "bez konca"] {
            assert!(is_name(good), "{good}");
        }
        let long = "a".repeat(151);
        for bad in [
            "", ".a", " a", "a.", "a ", "a/b", "..\\b", "C:a", "a\n", "a?", &long,
        ] {
            assert!(!is_name(bad), "{bad:?}");
        }
    }
}
