use crate::scanner::backend::{Backend, Block, Mask};
use std::num::NonZeroUsize;

/// Number of independent byte lanes in a single SWAR register.
///
/// Each lane occupies eight bits, allowing a `u64` to classify eight input bytes simultaneously.
const LANES: usize = size_of::<u64>();

/// Mask retaining the lowest seven bits of every byte lane.
///
/// Clearing the highest bit before addition prevents arithmetic carries from propagating into
/// adjacent lanes during zero-byte detection.
///
/// Equivalent to `0x7F7F7F7F7F7F7F7F`.
const LOW: u64 = u64::from_le_bytes([0x7f; LANES]);

/// Mask retaining only the highest bit of every byte lane.
///
/// Each retained bit represents a matching candidate at the corresponding byte offset.
///
/// Equivalent to `0x8080808080808080`.
const HIGH: u64 = !LOW;

/// Carriage return (`\r`, ASCII `0x0D`) broadcast across all lanes.
///
/// XORing the input word with this constant produces zero bytes wherever a carriage return occurs.
const CR: u64 = u64::from_le_bytes([b'\r'; LANES]);

/// Line feed (`\n`, ASCII `0x0A`) broadcast across all lanes.
///
/// XORing the input word with this constant produces zero bytes wherever a line feed occurs.
const LF: u64 = u64::from_le_bytes([b'\n'; LANES]);

/// Portable backend that classifies eight bytes using integer operations.
pub(in crate::scanner) struct Swar;

/// A sparse mask where bit 7 of each byte marks a candidate.
pub(in crate::scanner) struct SwarMask(u64);

impl Backend for Swar {
    type Mask = SwarMask;

    fn classify(&self, input: &[u8]) -> Block<Self::Mask> {
        let bytes = match input.first_chunk::<LANES>() {
            Some(full) => *full,

            None => {
                // Zero padding matches neither CR nor LF.
                let mut tail = [0; LANES];

                tail[..input.len()].copy_from_slice(input);

                tail
            }
        };

        // Keep the first input byte in the least significant lane regardless of the processor's
        // native byte order.
        let word = u64::from_le_bytes(bytes);

        // XOR turns matching bytes into zero bytes. Combine the resulting masks to retain both CR
        // and LF candidates.
        let bits = zero_bytes(word ^ CR) | zero_bytes(word ^ LF);

        Block {
            mask: SwarMask(bits),
            len: input.len().min(LANES),
        }
    }

    fn width(&self) -> NonZeroUsize {
        const { NonZeroUsize::new(LANES).unwrap() }
    }
}

impl Mask for SwarMask {
    fn first(&self) -> Option<usize> {
        if self.0 == 0 {
            return None;
        }

        // Match bits are at 7, 15, 23, ... 63. Convert to byte offsets.
        Some(self.0.trailing_zeros() as usize / 8)
    }

    fn discard_before(&mut self, offset: usize) {
        if offset >= LANES {
            self.0 = 0;
        } else {
            // Clear whole lanes without renumbering the remaining matches.
            self.0 &= u64::MAX << (offset * 8);
        }
    }
}

/// Set the high bit of each lane whose entire byte is zero.
fn zero_bytes(x: u64) -> u64 {
    // Each lane sums to at most 0xfe, so no carry reaches its neighbor.
    let sum = (x & LOW) + LOW;

    // Restore the original high bits to distinguish 0x80 from 0x00.
    !(sum | x) & HIGH
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::backend::Scalar;

    /// Compare observable mask behavior against the scalar reference.
    fn check(input: &[u8]) {
        let mut expected = Scalar.classify(input);
        let mut actual = Swar.classify(input);

        assert_eq!(actual.len, expected.len);

        for offset in 0..=LANES {
            expected.mask.discard_before(offset);
            actual.mask.discard_before(offset);

            assert_eq!(
                actual.mask.first(),
                expected.mask.first(),
                "{input:?} at {offset}"
            );
        }
    }

    #[test]
    fn handles_tails_and_stops_at_eight_bytes() {
        let input = b"\r\x0c\n\x0b\x80\xff\r\n\n";

        for end in 0..=input.len() {
            check(&input[..end]);
        }
    }

    #[test]
    fn adjacent_bytes_do_not_affect_each_other() {
        for pair in 0..=u16::MAX {
            let mut bytes = [0; LANES];

            bytes[3..5].copy_from_slice(&pair.to_le_bytes());

            check(&bytes);
        }
    }
}
