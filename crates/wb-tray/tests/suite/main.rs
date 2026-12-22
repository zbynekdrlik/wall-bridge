//! Every integration test of the crate in one program: each file directly in `tests/` would link
//! the whole crate again (#45).

mod promote;
mod url;
mod view;
