//! Search for CR and LF and retain one candidate bit per byte of the first matching block.

use crate::scanner::backend::{Backend, Block, Mask, util::load_tail};
#[cfg(target_arch = "x86")]
use std::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64 as arch;
use std::num::NonZeroUsize;

use arch::{
    __m128i, __m256i, _mm_cmpeq_epi8, _mm_loadu_si128, _mm_movemask_epi8, _mm_or_si128,
    _mm_set_epi64x, _mm_set1_epi8, _mm256_cmpeq_epi8, _mm256_loadu_si256, _mm256_movemask_epi8,
    _mm256_or_si256, _mm256_shuffle_epi8,
};

/// One byte per lane of a 256-bit register, one bit per lane in the result.
const LANES: usize = u32::BITS as usize;

/// Number of bytes in a 128-bit window used for short inputs.
const HALF: usize = LANES / 2;

/// Expected byte for each low nibble, repeated for the two independent 128-bit shuffles.
/// Only CR and LF can equal their lookup result. Other entries reject every ASCII byte.
const DELIMITERS: [u8; LANES] = {
    let mut table = [u8::MAX; LANES];
    table[b'\r' as usize] = b'\r';
    table[b'\n' as usize] = b'\n';
    table[HALF + b'\r' as usize] = b'\r';
    table[HALF + b'\n' as usize] = b'\n';
    table
};

/// An AVX2 backend that can only be constructed after checking CPU support.
#[derive(Clone, Copy)]
pub(in crate::scanner) struct Avx2 {
    /// A zero-sized field prevents other modules from bypassing feature detection.
    _private: (),
}

/// Bit i marks a CR or LF at byte offset i, including bit 31.
pub(in crate::scanner) struct Avx2Mask(u32);

impl Avx2 {
    /// Returns a reusable backend when the host machine supports AVX2.
    #[inline]
    pub(in crate::scanner) fn new() -> Option<Self> {
        if is_x86_feature_detected!("avx2") {
            Some(Self { _private: () })
        } else {
            None
        }
    }
}

impl Backend for Avx2 {
    type Mask = Avx2Mask;

    #[inline]
    fn classify(&self, input: &[u8]) -> Block<Self::Mask> {
        // Candidates::new starts with an empty block. Skip the SIMD call in that case.
        let bits = if input.is_empty() {
            0
        } else {
            // SAFETY: Avx2::new verifies AVX2 support before constructing this backend.
            unsafe { classify_bytes(input) }
        };

        Block {
            mask: Avx2Mask(bits),
            len: input.len().min(LANES),
        }
    }

    #[inline]
    fn scan_block(&self, input: &[u8]) -> (usize, Block<Self::Mask>) {
        // SAFETY: Only Avx2::new can construct this backend, after checking CPU support.
        let (skipped, bits) = unsafe { find_bytes(input) };
        let block = Block {
            mask: Avx2Mask(bits),
            // Even a short tail uses a full overlapping window once input reaches LANES.
            len: input.len().min(LANES),
        };
        (skipped, block)
    }

    fn width(&self) -> NonZeroUsize {
        const { NonZeroUsize::new(LANES).unwrap() }
    }
}

impl Mask for Avx2Mask {
    #[inline]
    fn first(&self) -> Option<usize> {
        (self.0 != 0).then(|| self.0.trailing_zeros() as usize)
    }

    #[inline]
    fn discard_before(&mut self, offset: usize) {
        if offset >= LANES {
            // A bulk skip can advance beyond this block. Never shift by 32 or more.
            self.0 = 0;
        } else {
            // Preserve the original offsets of all remaining candidates.
            self.0 &= u32::MAX << offset;
        }
    }
}

/// Search multiple blocks inside one AVX2 call. Return the block's byte offset and full mask.
#[target_feature(enable = "avx2")]
fn find_bytes(input: &[u8]) -> (usize, u32) {
    // Most RESP headers end within the first block. Avoid reading ahead on that path.
    let bits = classify_bytes(input);
    if bits != 0 || input.len() <= LANES {
        return (0, bits);
    }

    // One movemask can rule out 128 bytes. Combining lanes loses block order, so a hit
    // leaves the group in place for the ordered search below.
    let (mut blocks, tail) = input[LANES..].as_chunks::<LANES>();
    let mut skipped = LANES;
    while let [a, b, c, d, rest @ ..] = blocks {
        let ab = _mm256_or_si256(matches32(a), matches32(b));
        let cd = _mm256_or_si256(matches32(c), matches32(d));
        if _mm256_movemask_epi8(_mm256_or_si256(ab, cd)) != 0 {
            break;
        }
        skipped += 4 * LANES;
        blocks = rest;
    }

    // Recover the first matching mask in input order or scan the last few full blocks.
    for block in blocks {
        let bits = _mm256_movemask_epi8(matches32(block)) as u32;
        if bits != 0 {
            return (skipped, bits);
        }
        skipped += LANES;
    }

    // Keep a full final window. Its overlap with previously checked blocks contains no
    // matches, so neither masking nor shifting is needed. On a miss it ends at input.len().
    let last = input.len() - LANES;
    if tail.is_empty() {
        return (last, 0);
    }

    let bytes = input.last_chunk::<LANES>().unwrap();
    (last, _mm256_movemask_epi8(matches32(bytes)) as u32)
}

/// Return 0xff for each CR or LF byte and zero for every other byte.
#[inline]
#[target_feature(enable = "avx2")]
fn matches32(bytes: &[u8; LANES]) -> __m256i {
    // SAFETY: Both arrays contain 32 readable bytes. Neither load requires alignment.
    let data = unsafe { _mm256_loadu_si256(bytes.as_ptr().cast()) };
    let table = unsafe { _mm256_loadu_si256(DELIMITERS.as_ptr().cast()) };

    // The shuffle indexes by the low nibble. A set high bit produces zero, which can
    // never equal the original high-bit byte. Comparing all eight bits rejects aliases
    // such as 0x1d that share a nibble with CR (0x0d).
    _mm256_cmpeq_epi8(data, _mm256_shuffle_epi8(table, data))
}

/// Return the CR and LF bits for the first 32 bytes or the entire shorter input.
#[inline]
#[target_feature(enable = "avx2")]
fn classify_bytes(input: &[u8]) -> u32 {
    if let Some(bytes) = input.first_chunk::<LANES>() {
        // Extract one high bit per byte. The unsigned cast preserves a hit at offset 31.
        return _mm256_movemask_epi8(matches32(bytes)) as u32;
    }

    if let Some(first) = input.first_chunk::<HALF>() {
        // For 16..=31 bytes, the first and last 16-byte windows cover the entire input.
        let last = input.last_chunk::<HALF>().unwrap();

        // SAFETY: Both arrays contain 16 readable bytes. Neither load requires alignment.
        let (head, tail) = unsafe {
            (
                _mm_loadu_si128(first.as_ptr().cast()),
                _mm_loadu_si128(last.as_ptr().cast()),
            )
        };

        // Align both masks to the start of the input so overlapping hits share a bit.
        return mask16(head) | (mask16(tail) << (input.len() - HALF));
    }

    // For fewer than 16 bytes, fill the low word first and zero unused lanes.
    // A zero byte cannot match CR or LF.
    let (low, high) = match input.split_first_chunk::<8>() {
        Some((bytes, rest)) => (u64::from_le_bytes(*bytes), load_tail(rest)),
        None => (load_tail(input), 0),
    };

    // The intrinsic takes the high word first. Byte zero belongs in the low word.
    mask16(_mm_set_epi64x(high as i64, low as i64))
}

/// Classify a 128-bit window, leaving the upper 16 result bits clear.
#[inline]
#[target_feature(enable = "avx2")]
fn mask16(data: __m128i) -> u32 {
    let cr = _mm_cmpeq_epi8(data, _mm_set1_epi8(b'\r' as i8));
    let lf = _mm_cmpeq_epi8(data, _mm_set1_epi8(b'\n' as i8));
    _mm_movemask_epi8(_mm_or_si128(cr, lf)) as u32
}

#[cfg(test)]
mod tests {
    use super::{Avx2Mask, Backend, LANES, Mask};
    use crate::scanner::backend::Avx2;

    /// Compare the entire block with a byte-by-byte scan, including unused mask bits.
    fn check(backend: Avx2, input: &[u8]) {
        let prefix = &input[..input.len().min(32)];
        let mut expected = 0u32;
        for (offset, &byte) in prefix.iter().enumerate() {
            if matches!(byte, b'\r' | b'\n') {
                expected |= 1 << offset;
            }
        }

        let block = backend.classify(input);
        assert_eq!(block.len, prefix.len());
        assert_eq!(block.mask.0, expected, "input = {input:?}");
    }

    #[test]
    fn construction_requires_avx2_support() {
        assert_eq!(Avx2::new().is_some(), is_x86_feature_detected!("avx2"));
    }

    #[test]
    fn discard_preserves_bit_31_and_handles_large_skips() {
        let mut mask = Avx2Mask(0x8000_0001);
        assert_eq!(mask.first(), Some(0));

        mask.discard_before(31);
        assert_eq!(mask.first(), Some(31));

        mask.discard_before(1);
        assert_eq!(mask.first(), Some(31));

        mask.discard_before(32);
        assert_eq!(mask.first(), None);

        let mut mask = Avx2Mask(u32::MAX);
        mask.discard_before(usize::MAX);
        assert_eq!(mask.first(), None);
    }

    #[test]
    fn classifies_every_byte_in_each_lane_and_stops_at_32() {
        let Some(backend) = Avx2::new() else { return };
        assert_eq!(backend.width().get(), 32);

        let mut input = [b'x'; 33];
        for i in 0..input.len() {
            for byte in 0..=u8::MAX {
                input[i] = byte;
                check(backend, &input);
            }

            input[i] = b'x';
        }
    }

    #[test]
    fn preserves_each_delimiter_offset_for_every_tail_length() {
        let Some(backend) = Avx2::new() else { return };
        let mut input = [b'x'; 32];

        for len in 0..=input.len() {
            check(backend, &input[..len]);

            for i in 0..len {
                for byte in *b"\r\n" {
                    input[i] = byte;
                    check(backend, &input[..len]);
                }

                input[i] = b'x';
            }
        }
    }

    #[test]
    fn handles_dense_binary_inputs_at_every_alignment() {
        let Some(backend) = Avx2::new() else { return };
        let pattern = *b"\0\r\n\x80\xff\n\x0c\r\x0b";
        let input: [u8; 96] = std::array::from_fn(|i| pattern[i % pattern.len()]);

        // Consecutive starting addresses cover every alignment modulo 32.
        for start in 0..32 {
            for len in 0..=65 {
                check(backend, &input[start..start + len]);
            }
        }
    }

    /// Compare the search with a byte-by-byte scan followed by one ordinary classification.
    fn check_search(backend: Avx2, input: &[u8]) {
        let (skipped, block) = backend.scan_block(input);
        let first = input.iter().position(|&b| matches!(b, b'\r' | b'\n'));
        assert_eq!(block.mask.first().map(|i| skipped + i), first);
        if first.is_none() {
            assert_eq!(skipped + block.len, input.len());
        }

        // The cache must keep every candidate in the selected block, even on a partial tail.
        let expected = backend.classify(&input[skipped..]);
        assert_eq!(block.len, expected.len);
        assert_eq!(block.mask.0, expected.mask.0);
    }

    #[test]
    fn skips_empty_blocks_at_every_alignment_and_tail_length() {
        let Some(backend) = Avx2::new() else { return };
        let mut bytes = [b'x'; 12 * LANES];
        check_search(backend, &[]);
        for start in 0..LANES {
            for len in 1..=11 * LANES {
                let input = &mut bytes[start..start + len];
                check_search(backend, input);
                for byte in *b"\r\n" {
                    input[len - 1] = byte;
                    check_search(backend, input);
                }
                input[len - 1] = b'x';
            }
        }
    }

    #[test]
    fn returns_the_earliest_matching_block_and_all_its_candidates() {
        let Some(backend) = Avx2::new() else { return };
        for index in 0..10 {
            let mut input = [b'x'; 12 * LANES];
            let start = index * LANES;
            // A lower lane in a later vector must never win over an earlier vector.
            input[start + 23] = b'\n';
            input[start + 31] = b'\r';
            input[start + LANES] = b'\n';
            check_search(backend, &input);
        }
    }

    #[test]
    fn reports_both_halves_of_a_split_crlf() {
        let Some(backend) = Avx2::new() else { return };
        let mut input = [b'x'; 33];
        input[31..].copy_from_slice(b"\r\n");

        assert_eq!(backend.classify(&input).mask.first(), Some(31));
        assert_eq!(backend.classify(&input[32..]).mask.first(), Some(0));
    }
}
