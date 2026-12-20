//! Portable course-media publishing and dual-platform verification engine.
//!
//! No CLI parser and no HTTP server live here: this crate holds the reusable R2/Bilibili clients,
//! title normalization, collection mappings, gap analysis, and verification/cleanup logic.

pub mod bili;
pub mod collections;
pub mod gaps;
pub mod norm;
pub mod r2;
pub mod verify;
