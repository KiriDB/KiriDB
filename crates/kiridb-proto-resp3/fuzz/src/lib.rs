//! Shared assertions and input generators for the RESP3 fuzz targets.

// Keep the independent wire parser identical in cargo test and cargo fuzz.
#[path = "../../tests/support/mod.rs"]
pub mod support;
