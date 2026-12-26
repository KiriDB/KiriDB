mod block;
mod mask;
mod portable;
mod util;

#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    any(test, feature = "bench-internals")
))]
mod x86;

pub(in crate::scanner) use block::Block;
pub(in crate::scanner) use mask::Mask;
pub(in crate::scanner) use portable::scalar::Scalar;
pub(in crate::scanner) use portable::swar::Swar;
#[cfg(all(
    any(target_arch = "x86", target_arch = "x86_64"),
    any(test, feature = "bench-internals")
))]
pub(in crate::scanner) use x86::avx2::Avx2;

use std::num::NonZeroUsize;

/// Classifies CR and LF bytes in a prefix of the input.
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

    /// Returns the maximum number of bytes in one block. Always nonzero.
    fn width(&self) -> NonZeroUsize;
}
