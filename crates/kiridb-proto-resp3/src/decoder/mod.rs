//! Incremental framing for nonempty command arrays of fixed-length bulk strings.

mod error;
mod limits;

pub use error::DecodeError;
pub use limits::DecodeLimits;
