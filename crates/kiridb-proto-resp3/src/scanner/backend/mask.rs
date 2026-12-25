/// Represents CR and LF candidates within a classified block.
///
/// All positions are byte offsets relative to the beginning of the original block.
pub(in crate::scanner) trait Mask {
    /// Returns the lowest remaining matching byte offset.
    ///
    /// Returns `[None]` when no candidates remain.
    fn first(&self) -> Option<usize>;

    /// Discards all matching positions strictly below `offset`.
    ///
    /// Remaining positions retain their original offsets. An offset at or beyond the block length
    /// clears the mask.
    fn discard_before(&mut self, offset: usize);
}

#[cfg(test)]
mod tests {
    use super::Mask;

    struct TestMask(u8);

    impl Mask for TestMask {
        fn first(&self) -> Option<usize> {
            if self.0 == 0 {
                return None;
            }

            Some(self.0.trailing_zeros() as usize)
        }

        fn discard_before(&mut self, offset: usize) {
            if offset >= 8 {
                self.0 = 0;
            } else {
                self.0 &= u8::MAX << offset;
            }
        }
    }

    #[test]
    fn first_returns_none_for_empty_mask() {
        assert_eq!(TestMask(0).first(), None);
    }

    #[test]
    fn first_returns_lowest_matching_offset() {
        assert_eq!(TestMask(0b1111_1111).first(), Some(0));
    }

    #[test]
    fn first_does_not_consume_matches() {
        let mask = TestMask(0b0100_0100);

        assert_eq!(mask.first(), Some(2));
        assert_eq!(mask.first(), Some(2));
    }

    #[test]
    fn discard_before_zero_preserves_mask() {
        let mut mask = TestMask(0b1111_1111);

        mask.discard_before(0);

        for offset in 0..8 {
            assert_eq!(mask.first(), Some(offset));
            mask.discard_before(offset + 1);
        }
    }

    #[test]
    fn discard_before_last_position_preserves_last_bit() {
        let mut mask = TestMask(0b1111_1111);

        mask.discard_before(7);
        assert_eq!(mask.first(), Some(7));
    }

    #[test]
    fn discard_before_beyond_width_clears_mask() {
        let mut mask = TestMask(0b1111_1111);

        mask.discard_before(100);
        assert_eq!(mask.first(), None);
    }

    #[test]
    fn discard_before_removes_lower_matches() {
        let mut mask = TestMask(0b1000_0001);

        mask.discard_before(1);
        assert_eq!(mask.first(), Some(7));
    }

    #[test]
    fn discard_before_preserves_match_at_offset() {
        let mut mask = TestMask(0b0100_0100);

        mask.discard_before(2);
        assert_eq!(mask.first(), Some(2));
    }

    #[test]
    fn discard_before_is_idempotent() {
        let mut mask = TestMask(0b1100_1100);

        mask.discard_before(4);
        assert_eq!(mask.first(), Some(6));

        mask.discard_before(4);
        assert_eq!(mask.first(), Some(6));

        mask.discard_before(7);
        assert_eq!(mask.first(), Some(7));
    }

    #[test]
    fn discard_before_preserves_original_offsets() {
        let mut mask = TestMask(0b1100_1100);

        assert_eq!(mask.first(), Some(2));

        mask.discard_before(4);
        assert_eq!(mask.first(), Some(6));

        mask.discard_before(6);
        assert_eq!(mask.first(), Some(6));

        mask.discard_before(8);
        assert_eq!(mask.first(), None);
    }

    #[test]
    fn discard_before_never_restores_discarded_matches() {
        let mut mask = TestMask(0b1100_1100);

        mask.discard_before(6);
        mask.discard_before(2);
        assert_eq!(mask.first(), Some(6));
    }
}
