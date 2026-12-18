//! Pure sans-I/O algorithm and format kernel for `evmedia`.
//!
//! This crate carries no network client, no async runtime, no CLI/GUI contract, and no platform
//! bindings:
//! - [`crypto`] — AES-256-ECB segment decryption, key derivation, and key-schedule inversion.
//! - [`evs`] — EVS descriptor and encrypted manifest decoding.
//! - [`keyscan`] — segment-key probing and verification against encrypted `.ts` bytes.
//! - [`paths`] — safe filename and path sanitization.

pub mod crypto;
pub mod evs;
pub mod keyscan;
pub mod paths;
pub mod vod;

pub use evs as evs_manifest;
