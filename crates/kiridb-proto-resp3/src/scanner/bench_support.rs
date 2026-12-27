//! Benchmark-only entry points.
//!
//! Each searcher belongs to one buffer and expects monotonically increasing absolute offsets, just
//! like the scanner.

use super::{
    Candidates, Selected,
    backend::{Backend, Scalar, Swar},
};

/// Give each buffer its own cache, specialized for the selected backend.
#[inline]
fn searcher<B: Backend>(backend: B) -> impl FnMut(&[u8], usize) -> Option<usize> {
    let mut cache = Candidates::new(backend);
    move |input, cursor| cache.first_from(input, cursor)
}

/// Use the same runtime-selected cache as the public scanner, without CRLF validation.
#[inline]
pub fn selected() -> impl FnMut(&[u8], usize) -> Option<usize> {
    let mut cache = Selected::detect();
    move |input, cursor| cache.first_from(input, cursor)
}

/// Start a fresh scalar search with its own classification cache.
#[inline]
pub fn scalar() -> impl FnMut(&[u8], usize) -> Option<usize> {
    searcher(Scalar)
}

/// Start a fresh SWAR search with its own classification cache.
#[inline]
pub fn swar() -> impl FnMut(&[u8], usize) -> Option<usize> {
    searcher(Swar)
}

/// Reuse a successful AVX2 feature check across benchmark iterations.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub struct Avx2Factory {
    /// The checked backend carries no cached offsets or input data.
    backend: super::backend::Avx2,
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
impl Avx2Factory {
    /// Return a factory only when the host supports AVX2.
    pub fn detect() -> Option<Self> {
        super::backend::Avx2::new().map(|backend| Self { backend })
    }

    /// Copy the checked backend into a fresh cache for one buffer.
    #[inline]
    pub fn searcher(&self) -> impl FnMut(&[u8], usize) -> Option<usize> {
        searcher(self.backend)
    }
}
