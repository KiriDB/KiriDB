//! Benchmark-only entry points.
//!
//! Each searcher belongs to one buffer and expects monotonically increasing absolute offsets, just
//! like the scanner.

use super::{
    Candidates,
    backend::{Scalar, Swar},
};

/// Start a fresh scalar search with its own classification cache.
#[inline]
pub fn scalar() -> impl FnMut(&[u8], usize) -> Option<usize> {
    let mut cache = Candidates::new(Scalar);

    move |input, cursor| cache.first_from(input, cursor)
}

/// Start a fresh SWAR search with its own classification cache.
#[inline]
pub fn swar() -> impl FnMut(&[u8], usize) -> Option<usize> {
    let mut cache = Candidates::new(Swar);

    move |input, cursor| cache.first_from(input, cursor)
}
