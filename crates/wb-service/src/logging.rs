//! Daily rolling log files (14 kept).

use std::path::Path;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, EnvFilter};

pub const KEEP_FILES: usize = 14;

/// Our own lines at debug. The HTTP client writes six debug lines per request, and the scene
/// watch sends two requests a second (#39).
pub const FILTER: &str = "debug,ureq=info";

/// Keep the guard alive for the whole process, or buffered lines are lost.
pub fn init(dir: &Path) -> Result<WorkerGuard, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("log dir {}: {e:?}", dir.display()))?;
    let file = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("engine")
        .filename_suffix("log")
        .max_log_files(KEEP_FILES)
        .build(dir)
        .map_err(|e| format!("log appender {}: {e:?}", dir.display()))?;
    // The writer thread must not run at the High class's normal level (see priority.rs).
    #[cfg(windows)]
    let file = crate::priority::Lowered::new(file);
    let (writer, guard) = tracing_appender::non_blocking(file);
    tracing_subscriber::registry()
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(FILTER)))
        // File only: a console write blocks the engine thread for milliseconds.
        .with(fmt::layer().with_ansi(false).with_writer(writer))
        .try_init()
        .map_err(|e| format!("tracing init: {e:?}"))?;
    Ok(guard)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Buf(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Buf {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn the_http_client_does_not_fill_the_log() {
        let buf = Buf::default();
        let out = buf.clone();
        let sub = tracing_subscriber::registry()
            .with(EnvFilter::new(FILTER))
            .with(
                fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || out.clone()),
            );
        tracing::subscriber::with_default(sub, || {
            tracing::debug!(target: "ureq::unit", "sending request");
            tracing::warn!(target: "ureq::unit", "request failed");
            tracing::debug!(target: "wb_service::engine", "own line");
        });
        let text = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        assert!(!text.contains("sending request"), "{text}");
        assert!(
            text.contains("request failed") && text.contains("own line"),
            "{text}"
        );
    }
}
