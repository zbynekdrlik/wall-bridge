//! wall-bridge service: engine (Windows), status API and dashboard, logging.

pub mod api;
pub mod crash_keep;
pub mod inventory;
pub mod logging;
pub mod presets;

#[cfg(windows)]
pub mod engine;
#[cfg(windows)]
pub mod instance;
#[cfg(windows)]
pub mod keeper;
#[cfg(windows)]
pub mod priority;
