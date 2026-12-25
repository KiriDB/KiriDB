use super::Mask;

/// The result of classifying one contiguous region of input.
pub(in crate::scanner) struct Block<M: Mask> {
    /// CR and LF candidates, relative to the start of this block.
    pub(in crate::scanner) mask: M,

    /// Number of input bytes classified, excluding any padding.
    pub(in crate::scanner) len: usize,
}

#[cfg(test)]
mod tests {
    use crate::scanner::backend::{Block, Mask, mask::TestMask};

    #[test]
    fn partial_block_keeps_its_length_after_discarding_matches() {
        let input = b"$12\r\n";
        let mut block = Block {
            mask: TestMask(0b0001_1000),
            len: input.len(),
        };

        let cr = block.mask.first().unwrap();
        assert_eq!(&input[cr..cr + 2], b"\r\n");

        block.mask.discard_before(cr + 2);
        assert_eq!(block.mask.first(), None);
        assert_eq!(block.len, 5);
    }
}
