//! Every integration test of the crate in one program: each file directly in `tests/` would link
//! the whole crate again (#45).

mod api;
mod crash_keep;
mod freeze;
mod presets;
mod scaler;
mod scene;
mod sockets;
mod subsystem;
mod taken;
