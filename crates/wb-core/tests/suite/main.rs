//! Every integration test of the crate in one program: each file directly in `tests/` would link
//! the whole crate again (#45).

mod arrivals;
mod connector;
mod crash_keep;
mod dashboard;
mod display_watch;
mod edid;
mod freeze;
mod miss_diag;
mod numbers;
mod outputs;
mod pacing;
mod plan;
mod preset;
mod preset_edit;
mod preset_save;
mod region_watch;
mod scene;
mod sender;
mod slow_show;
mod sockets;
mod spout_lock;
mod spout_wire;
mod status;
mod switcher;
mod text_cache;
mod topology;
mod vblank;
mod window_log;
