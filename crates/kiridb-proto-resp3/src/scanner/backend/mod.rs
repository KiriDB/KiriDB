mod block;
mod mask;
mod portable;

pub(in crate::scanner) use block::Block;
pub(in crate::scanner) use mask::Mask;

use std::num::NonZeroUsize;

/// Classifies CR and LF bytes in a prefix of the input.
pub(in crate::scanner) trait Backend {
    /// The representation this backend uses for matching byte offsets.
    type Mask: Mask;

    /// Classifies the first `min(input.len(), self.width())` bytes.
    ///
    /// The mask contains exactly the offsets of CR and LF in that prefix.  Offsets are relative to
    /// the start of `input`.
    ///
    /// Empty input produces a zero-length block with an empty mask.
    fn classify(&self, input: &[u8]) -> Block<Self::Mask>;

    /// Returns the maximum number of bytes in one block. Always nonzero.
    fn width(&self) -> NonZeroUsize;
}
