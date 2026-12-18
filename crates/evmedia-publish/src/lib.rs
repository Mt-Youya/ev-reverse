//! Application facade for course-media publishing: live progress HTTP server and CLI entry point.

pub mod server;

pub use evmedia_publish_core::{bili, collections, norm, r2, verify};
