//! A folder with files of the program that people may change by hand as well.
//!
//! A file that cannot be read never takes anything away: the last good one counts until it is right again.
//! Every save keeps the file before it.

use crate::store::SaveError;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{info, warn};

/// So many old versions of each file are kept.
const KEPT: usize = 30;
/// So many names are tried for an old version.
const TRIES: usize = 1000;
/// Where they are.
const OLD: &str = "old";

pub struct Folder {
    dir: PathBuf,
}

impl Folder {
    /// What is missing in it is made.
    pub fn open(dir: impl Into<PathBuf>, folders: &[&str]) -> io::Result<Folder> {
        let dir = dir.into();
        for folder in folders.iter().chain([&OLD]) {
            fs::create_dir_all(dir.join(folder))?;
        }
        Ok(Folder { dir })
    }

    pub fn path(&self, file: &str) -> PathBuf {
        self.dir.join(file)
    }

    /// When one of them cannot be written, those before it are as they were.
    pub fn write_all(&self, files: &[(String, String)]) -> Result<(), SaveError> {
        let mut done: Vec<(&String, Option<String>)> = Vec::new();
        for (file, text) in files {
            let was = fs::read_to_string(self.dir.join(file)).ok();
            if let Err(why) = self.write_over(file, text) {
                for (file, was) in done.into_iter().rev() {
                    let back = match was {
                        Some(was) => self.write_new(file, &was),
                        None => fs::remove_file(self.dir.join(file)),
                    };
                    if let Err(why) = back {
                        warn!(file, %why, "it stays changed, and what belongs to it is not");
                    }
                }
                return Err(SaveError::File(file.clone(), why));
            }
            done.push((file, was));
        }
        Ok(())
    }

    /// At no moment there is half a file.
    pub fn write_new(&self, file: &str, text: &str) -> io::Result<()> {
        let path = self.dir.join(file);
        let new = path.with_extension("new");
        let mut written = fs::File::create(&new)?;
        written.write_all(text.as_bytes())?;
        written.sync_all()?;
        drop(written);
        fs::rename(new, path)
    }

    /// What was there goes to the old ones.
    pub fn write_over(&self, file: &str, text: &str) -> io::Result<()> {
        let path = self.dir.join(file);
        if path.exists() {
            self.put_by(file, &fs::read(&path)?)?;
        }
        self.write_new(file, text)
    }

    /// Puts a version of a file to the old ones.
    fn put_by(&self, file: &str, version: &[u8]) -> io::Result<()> {
        let name = old_name(file);
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |since| since.as_millis());
        // Two may be saved at the same moment.
        let names = (now..).map(|at| self.dir.join(format!("{OLD}/{name}{at:013}.toml")));
        let free = names.take(TRIES).find(|kept| !kept.exists());
        fs::write(free.ok_or(io::ErrorKind::AlreadyExists)?, version)?;
        let old = self.old(file)?;
        for too_old in &old[..old.len().saturating_sub(KEPT)] {
            fs::remove_file(too_old)?;
        }
        Ok(())
    }

    /// Somebody has broken a file by hand: after a restart only the old ones know how it was. This is
    /// asked as long as it is broken, and the version is put by once.
    fn rescue(&self, file: &str, good: &impl Serialize) -> io::Result<()> {
        let good = toml::to_string(good).map_err(io::Error::other)?;
        let old = self.old(file)?;
        let is_there = old
            .last()
            .is_some_and(|last| fs::read_to_string(last).is_ok_and(|last| last == good));
        if is_there {
            return Ok(());
        }
        info!(file, "it is broken, and its last good version is put by");
        self.put_by(file, good.as_bytes())
    }

    /// The old versions of a file, the oldest first.
    fn old(&self, file: &str) -> io::Result<Vec<PathBuf>> {
        let begin = old_name(file);
        let mut old: Vec<_> = names(&self.dir.join(OLD))?
            .into_iter()
            .filter(|name| name.starts_with(&begin))
            .collect();
        old.sort();
        Ok((old.iter().map(|name| self.dir.join(OLD).join(name))).collect())
    }

    /// The files of a folder that end with one of these, in order.
    pub fn with_end(
        &self,
        folder: &str,
        ends: &[&str],
        trouble: &mut impl FnMut(&str, String),
    ) -> Vec<String> {
        let found = names(&self.dir.join(folder));
        let mut names = found.unwrap_or_else(|why| {
            trouble(folder, why.to_string());
            Vec::new()
        });
        names.retain(|name| {
            let end = Path::new(name).extension().unwrap_or_default();
            !name.starts_with('.') && ends.iter().any(|one| end.eq_ignore_ascii_case(one))
        });
        names.sort();
        names
    }

    /// The files of a folder, each with its name without the end.
    pub fn files(
        &self,
        folder: &str,
        trouble: &mut impl FnMut(&str, String),
    ) -> Vec<(String, String)> {
        let names = self.with_end(folder, &["toml"], trouble);
        let keys = names.iter().filter_map(|name| name.strip_suffix(".toml"));
        keys.map(|key| (format!("{folder}/{key}.toml"), key.into()))
            .collect()
    }

    /// One file; when it is broken the last good one, and at the start the newest good one of the old.
    pub fn part<T: DeserializeOwned + Serialize + Clone>(
        &self,
        file: &str,
        last: Option<&T>,
        trouble: &mut impl FnMut(&str, String),
    ) -> Option<T> {
        let why = match fs::read_to_string(self.dir.join(file)) {
            Ok(text) => match toml::from_str(&text) {
                Ok(part) => return Some(part),
                Err(why) => why.to_string(),
            },
            Err(why) if why.kind() == io::ErrorKind::NotFound => return None,
            Err(why) => why.to_string(),
        };
        trouble(file, why);
        if let Some(Err(why)) = last.map(|last| self.rescue(file, last)) {
            warn!(file, %why, "its last good version is only in memory");
        }
        last.cloned().or_else(|| {
            let old = self.old(file).unwrap_or_default();
            let read = |path: &PathBuf| toml::from_str(&fs::read_to_string(path).ok()?).ok();
            old.iter().rev().find_map(read)
        })
    }
}

/// How the names of the old versions of a file begin.
fn old_name(file: &str) -> String {
    let name = file.strip_suffix("toml").unwrap_or(file);
    name.replace('/', "-")
}

fn names(folder: &Path) -> io::Result<Vec<String>> {
    fs::read_dir(folder)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect()
}
