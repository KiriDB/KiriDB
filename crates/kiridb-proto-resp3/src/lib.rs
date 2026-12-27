#![doc = include_str!("../README.md")]

mod decoder;
mod scanner;

pub use decoder::{CommandDecoder, CommandFrame, DecodeError, DecodeLimits};
pub use scanner::{ScanError, Scanner};

/// Scanner backends and interchangeable header searches for external benchmarks.
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub use scanner::bench_support;
