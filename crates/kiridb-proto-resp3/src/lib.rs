#![doc = include_str!("../README.md")]

mod scanner;

pub use scanner::{ScanError, Scanner};

/// Access to individual scanner backends for external benchmarks.
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub use scanner::bench_support;
