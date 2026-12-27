//! Benchmark-only entry points.
//!
//! Each searcher belongs to one buffer and expects monotonically increasing absolute offsets, just
//! like the scanner.

use super::{
    Candidates, Scanner, Selected,
    backend::{Backend, Scalar, Swar},
};
use crate::{CommandDecoder, CommandFrame, DecodeError, ScanError};

/// Force a scanner lookup even for headers with one-digit lengths.
#[inline]
pub fn decode_scanning<'input, 'frame>(
    decoder: &'frame mut CommandDecoder,
    input: &'input [u8],
) -> Result<Option<CommandFrame<'input, 'frame>>, DecodeError> {
    decoder.decode_with::<false>(input, Scanner::next_line)
}

/// Benchmark a suffix-relative CR/LF search with the production decoder and trailer checks.
///
/// Use a dedicated decoder per search implementation so cached candidates never cross runs.
#[inline]
pub fn decode_with_search<'input, 'frame, const DIRECT: bool>(
    decoder: &'frame mut CommandDecoder,
    input: &'input [u8],
    mut find: impl FnMut(&[u8]) -> Option<usize>,
) -> Result<Option<CommandFrame<'input, 'frame>>, DecodeError> {
    decoder.decode_with::<DIRECT>(input, |scanner, bytes| {
        let start = scanner.position();
        let Some(relative) = find(&bytes[start..]) else {
            return Ok(None);
        };
        let end = start
            .checked_add(relative)
            .ok_or(ScanError::LengthOverflow)?;

        scanner.finish(bytes, end)
    })
}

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
