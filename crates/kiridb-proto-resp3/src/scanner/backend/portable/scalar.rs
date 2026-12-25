use crate::scanner::backend::{Backend, Block, Mask};
use std::num::NonZeroUsize;

/// Maximum number of input bytes classified in a single scalar block.
///
/// Each bit of the underlying `u8` mask represents one input byte, allowing up to eight candidate
/// positions per block.
const WIDTH: NonZeroUsize = NonZeroUsize::new(u8::BITS as usize).unwrap();

/// Portable reference backend that examines one byte at a time.
pub(in crate::scanner) struct Scalar;

/// Bit i marks a CR or LF at byte offset i, starting at the least significant bit.
pub(in crate::scanner) struct ScalarMask(u8);

impl Backend for Scalar {
    type Mask = ScalarMask;

    #[inline]
    fn classify(&self, input: &[u8]) -> Block<Self::Mask> {
        let len = input.len().min(self.width().get());
        let mut bits = 0u8;

        // Limit offsets to 0..8 and leave unused bits clear on a short final block.
        for (offset, &byte) in input[..len].iter().enumerate() {
            // Report each byte independently. A CRLF pair can span two blocks.
            if matches!(byte, b'\r' | b'\n') {
                bits |= 1 << offset;
            }
        }

        Block {
            mask: ScalarMask(bits),
            len,
        }
    }

    fn width(&self) -> NonZeroUsize {
        WIDTH
    }
}

impl Mask for ScalarMask {
    fn first(&self) -> Option<usize> {
        // For zero, trailing_zeros() returns the bit width, which isn't an offset.
        if self.0 == 0 {
            return None;
        }

        Some(self.0.trailing_zeros() as usize)
    }

    fn discard_before(&mut self, offset: usize) {
        if offset >= WIDTH.get() {
            // Shifting by the full width or more would overflow.
            self.0 = 0;
        } else {
            // Shift the retention mask so surviving candidates keep their offsets.
            self.0 &= u8::MAX << offset;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Backend, Mask, Scalar, ScalarMask};

    fn assert_block(input: &[u8], expected: &[usize]) {
        let mut block = Scalar.classify(input);
        assert_eq!(block.len, input.len().min(8));

        for &offset in expected {
            assert_eq!(block.mask.first(), Some(offset));
            block.mask.discard_before(offset + 1);
        }

        // Also catch extra candidates, including any beyond a partial block.
        assert_eq!(block.mask.first(), None);
    }

    #[test]
    fn classifies_empty_and_partial_blocks() {
        assert_block(b"", &[]);
        assert_block(b"\0\xffabc", &[]);
        assert_block(b"$12\r", &[3]);
    }

    #[test]
    fn reports_both_halves_of_a_split_crlf() {
        let input = b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n";

        // The second $3 header ends with CR at byte 15 and LF at byte 16.
        assert_block(input, &[2, 3, 6, 7]);
        assert_block(&input[8..], &[3, 4, 7]);
        assert_block(&input[16..], &[0, 4, 5]);
    }

    #[test]
    fn only_cr_and_lf_are_candidates() {
        for byte in 0..=u8::MAX {
            let expected = match byte {
                b'\r' | b'\n' => Some(0),
                _ => None,
            };
            assert_eq!(
                Scalar.classify(&[byte]).mask.first(),
                expected,
                "byte {byte}"
            );
        }
    }

    #[test]
    fn first_returns_none_for_empty_mask() {
        assert_eq!(ScalarMask(0).first(), None);
    }

    #[test]
    fn first_returns_lowest_matching_offset() {
        assert_eq!(ScalarMask(0b1111_1111).first(), Some(0));
    }

    #[test]
    fn first_does_not_consume_matches() {
        let mask = ScalarMask(0b0100_0100);

        assert_eq!(mask.first(), Some(2));
        assert_eq!(mask.first(), Some(2));
    }

    #[test]
    fn discard_before_zero_preserves_mask() {
        let mut mask = ScalarMask(0b1111_1111);

        mask.discard_before(0);

        for offset in 0..8 {
            assert_eq!(mask.first(), Some(offset));
            mask.discard_before(offset + 1);
        }
    }

    #[test]
    fn discard_before_last_position_preserves_last_bit() {
        let mut mask = ScalarMask(0b1111_1111);

        mask.discard_before(7);
        assert_eq!(mask.first(), Some(7));
    }

    #[test]
    fn discard_before_beyond_width_clears_mask() {
        let mut mask = ScalarMask(0b1111_1111);

        mask.discard_before(100);
        assert_eq!(mask.first(), None);
    }

    #[test]
    fn discard_before_removes_lower_matches() {
        let mut mask = ScalarMask(0b1000_0001);

        mask.discard_before(1);
        assert_eq!(mask.first(), Some(7));
    }

    #[test]
    fn discard_before_preserves_match_at_offset() {
        let mut mask = ScalarMask(0b0100_0100);

        mask.discard_before(2);
        assert_eq!(mask.first(), Some(2));
    }

    #[test]
    fn discard_before_is_idempotent() {
        let mut mask = ScalarMask(0b1100_1100);

        mask.discard_before(4);
        assert_eq!(mask.first(), Some(6));

        mask.discard_before(4);
        assert_eq!(mask.first(), Some(6));

        mask.discard_before(7);
        assert_eq!(mask.first(), Some(7));
    }

    #[test]
    fn discard_before_preserves_original_offsets() {
        let mut mask = ScalarMask(0b1100_1100);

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
        let mut mask = ScalarMask(0b1100_1100);

        mask.discard_before(6);
        mask.discard_before(2);
        assert_eq!(mask.first(), Some(6));
    }
}
