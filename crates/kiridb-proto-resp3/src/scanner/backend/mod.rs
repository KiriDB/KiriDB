mod block;
mod mask;
mod portable;
#[cfg(any(
    test,
    feature = "bench-internals",
    target_arch = "x86",
    target_arch = "x86_64"
))]
mod util;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
mod x86;

pub(in crate::scanner) use block::Block;
pub(in crate::scanner) use mask::Mask;
pub(in crate::scanner) use portable::scalar::Scalar;
#[cfg(any(test, feature = "bench-internals"))]
pub(in crate::scanner) use portable::swar::Swar;
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(in crate::scanner) use x86::avx2::Avx2;

use std::num::NonZeroUsize;

/// Locates and classifies blocks containing CR and LF bytes.
pub(in crate::scanner) trait Backend {
    /// The representation this backend uses for matching byte offsets.
    type Mask: Mask;

    /// Classifies the first `input.len().min(self.width().get())` bytes.
    ///
    /// The mask contains exactly the offsets of CR and LF in that prefix. Offsets are relative to
    /// the start of `input`.
    ///
    /// Empty input produces a zero-length block with an empty mask.
    fn classify(&self, input: &[u8]) -> Block<Self::Mask>;

    /// Classifies a block, optionally skipping a prefix known to contain no CR or LF.
    ///
    /// Returns `(skipped, block)` where `block` is equivalent to `classify(&input[skipped..])`.
    /// With nonempty input, `skipped + block.len` must be positive. This lets the scanner
    /// advance even when the entire suffix has no candidates.
    #[inline]
    fn scan_block(&self, input: &[u8]) -> (usize, Block<Self::Mask>) {
        (0, self.classify(input))
    }

    /// Returns the maximum number of bytes in one block. Always nonzero.
    fn width(&self) -> NonZeroUsize;
}
