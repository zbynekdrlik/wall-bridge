//! The small requests to Arena's REST API and SongPlayer's wall guard (#39).
//!
//! Never `GET /composition` here: the 15.6 MB answer stops Arena's output for seconds. The
//! websocket API is no way around it, it sends the same document on every connect.

use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::io::Read;
use std::time::Duration;
use wb_core::scene::{ArenaApi, LayerRead};

/// A small read takes ~25 ms on SNV; a hung Arena must not hold the thread for long.
const TIMEOUT: Duration = Duration::from_secs(2);

/// One clip is 16 KB. Anything near this is not an answer to a small read.
const MAX_BODY: u64 = 4 * 1024 * 1024;

/// An answer: the parsed body, or `None` for 404.
type Answer<T> = Result<Option<T>, String>;

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(TIMEOUT)
        .redirects(0)
        .build()
}

fn get(agent: &ureq::Agent, url: &str) -> Answer<Vec<u8>> {
    let resp = match agent.get(url).call() {
        Ok(r) if r.status() == 200 => r,
        Ok(r) => return Err(format!("GET {url}: status {}", r.status())),
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(e) => return Err(format!("GET {e}")),
    };
    let mut body = Vec::new();
    resp.into_reader()
        .take(MAX_BODY)
        .read_to_end(&mut body)
        .map_err(|e| format!("GET {url}: {e}"))?;
    Ok(Some(body))
}

fn get_json<T: DeserializeOwned>(agent: &ureq::Agent, url: &str) -> Answer<T> {
    get(agent, url)?
        .map(|b| serde_json::from_slice(&b).map_err(|e| format!("GET {url}: {e}")))
        .transpose()
}

#[derive(Deserialize)]
struct Clip {
    id: i64,
    connected: Choice,
}

#[derive(Deserialize)]
struct Choice {
    value: String,
}

/// Arena's REST API as the scene logic uses it. Failures are kept in `last_error` for the log.
pub struct ArenaRest {
    agent: ureq::Agent,
    base: String,
    pub last_error: Option<String>,
}

impl ArenaRest {
    pub fn new(port: u16) -> ArenaRest {
        ArenaRest {
            agent: agent(),
            base: format!("http://127.0.0.1:{port}/api/v1/composition"),
            last_error: None,
        }
    }

    fn note<T>(&mut self, r: Result<T, String>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                self.last_error = Some(e);
                None
            }
        }
    }

    fn exists(&mut self, path: &str) -> Option<bool> {
        let r = get(&self.agent, &format!("{}{path}", self.base));
        self.note(r).map(|body| body.is_some())
    }
}

impl ArenaApi for ArenaRest {
    fn active(&mut self, layer: u32) -> LayerRead {
        let url = format!("{}/layers/{layer}/clips/active", self.base);
        // A layer without an active clip answers 404 (or `null`).
        let r = get_json::<Option<Clip>>(&self.agent, &url);
        match self.note(r) {
            None => LayerRead::Failed,
            // "Connected" or "Connected & previewing"; "Previewing" alone is not on the wall.
            Some(Some(Some(c))) if c.connected.value.starts_with("Connected") => {
                LayerRead::Connected(c.id)
            }
            Some(_) => LayerRead::Empty,
        }
    }

    fn layer_exists(&mut self, layer: u32) -> Option<bool> {
        self.exists(&format!("/layers/{layer}/clips/1"))
    }

    fn clip_exists(&mut self, clip: i64) -> Option<bool> {
        self.exists(&format!("/clips/by-id/{clip}"))
    }

    /// Without a body Arena takes it as one short click.
    fn connect(&mut self, clip: i64) -> Result<(), String> {
        let url = format!("{}/clips/by-id/{clip}/connect", self.base);
        match self.agent.post(&url).send_bytes(&[]) {
            Ok(r) if (200..300).contains(&r.status()) => Ok(()),
            Ok(r) => Err(format!("POST {url}: status {}", r.status())),
            Err(e) => Err(format!("POST {e}")),
        }
    }
}

/// SongPlayer's wall guard, which ends a crashed or hung Arena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guard {
    /// Arenas ended since SongPlayer started.
    pub ends: u64,
    /// Why it ended the last one, for the log.
    pub why: Option<String>,
}

pub struct SongPlayer {
    agent: ureq::Agent,
    url: String,
}

impl SongPlayer {
    pub fn new(port: u16) -> SongPlayer {
        SongPlayer {
            agent: agent(),
            url: format!("http://127.0.0.1:{port}/api/v1/wall"),
        }
    }

    pub fn guard(&self) -> Result<Guard, String> {
        #[derive(Deserialize)]
        struct Wall {
            guard: Raw,
        }
        #[derive(Deserialize)]
        struct Raw {
            ends: u64,
            #[serde(default)]
            last: serde_json::Value,
        }
        let wall: Wall = get_json(&self.agent, &self.url)?.ok_or("no /api/v1/wall")?;
        let why = wall.guard.last.get("why").map(|w| match w.as_str() {
            Some(s) => s.to_string(),
            None => w.to_string(),
        });
        Ok(Guard {
            ends: wall.guard.ends,
            why,
        })
    }
}
