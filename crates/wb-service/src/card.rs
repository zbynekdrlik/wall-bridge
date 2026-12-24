//! `wall-bridge.exe --sockets`: a small process that asks the driver what hangs on the card's
//! sockets (#47) and prints the answers, and the engine's side of it.
//!
//! An NVAPI question in the engine's own process can hold up the picture's read for several ms;
//! the same question from another process does not (#34, SNV 24.12.2026).

use crate::inventory::InventorySource;
use std::io::BufRead;
use wb_core::sockets::CardLine;

/// Takes what the process prints until it ends; the answer is why it did.
pub fn follow(source: &InventorySource, lines: impl BufRead) -> String {
    for line in lines.lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => return format!("sockets process: {e}"),
        };
        match serde_json::from_str(&line) {
            Ok(CardLine::Ids(ids)) => {
                tracing::info!(?ids, "display ids of the card");
                source.name_sockets(&ids);
            }
            Ok(CardLine::Read(read)) => source.look_at_sockets(read),
            Err(e) => return format!("sockets process said {line:?}: {e}"),
        }
    }
    "sockets process ended".into()
}

#[cfg(windows)]
pub use process::{serve, watch};

#[cfg(windows)]
mod process {
    use super::*;
    use crate::inventory::LOOK_EVERY;
    use std::io::{BufReader, Read, Write};
    use std::process::{Command, Stdio};
    use std::time::Duration;
    use tracing::{error, info};
    use wb_topology::sockets::Sockets;

    /// The process is started again this long after it ended.
    const AGAIN: Duration = Duration::from_secs(60);

    fn say(line: &CardLine) -> std::io::Result<()> {
        let mut out = std::io::stdout().lock();
        writeln!(out, "{}", serde_json::to_string(line)?)?;
        out.flush()
    }

    /// The process itself. It ends as soon as the engine is gone, which closes its input.
    pub fn serve() -> std::io::Result<()> {
        std::thread::spawn(|| {
            let _ = std::io::stdin().read_to_end(&mut Vec::new());
            std::process::exit(0);
        });
        let (card, ids) = match Sockets::load().and_then(|s| Ok((s.list()?, s))) {
            Ok((ids, card)) => (card, ids),
            Err(e) => return say(&CardLine::Read(Err(e))),
        };
        say(&CardLine::Ids(ids.clone()))?;
        loop {
            say(&CardLine::Read(card.read(&ids)))?;
            std::thread::sleep(LOOK_EVERY);
        }
    }

    fn run(source: &InventorySource) -> std::io::Result<String> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg("--sockets")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        info!(pid = child.id(), "sockets process started");
        let out = child.stdout.take().expect("piped stdout");
        let why = follow(source, BufReader::new(out));
        // It may still run after a line that nobody understands.
        let _ = child.kill();
        let status = child.wait()?;
        Ok(format!("{why} ({status})"))
    }

    /// Keeps the process running for good.
    pub fn watch(source: &InventorySource) {
        loop {
            let why = run(source).unwrap_or_else(|e| format!("sockets process: {e}"));
            error!(%why, "nobody asks for the card's sockets now, trying again in a minute");
            // Two equal reads count; the page then says that the card does not answer.
            for _ in 0..2 {
                source.look_at_sockets(Err(why.clone()));
            }
            std::thread::sleep(AGAIN);
        }
    }
}
