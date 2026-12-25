/// Represents CR and LF candidates within a classified block.
///
/// All positions are byte offsets relative to the beginning of the original block.
pub(in crate::scanner) trait Mask {
    /// Returns the lowest remaining matching byte offset.
    ///
    /// Returns `None` when no candidates remain.
    fn first(&self) -> Option<usize>;

    /// Discards all matching positions strictly below `offset`.
    ///
    /// Remaining positions retain their original offsets. An offset at or beyond the block length
    /// clears the mask.
    fn discard_before(&mut self, offset: usize);
}
