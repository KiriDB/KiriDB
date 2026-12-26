//! Shared byte-loading helpers for scanner backends.

/// Loads a tail of zero to seven bytes into the low bytes of a little-endian word.
///
/// Callers handle complete eight-byte words first. Unused high bytes stay zero, so they cannot
/// produce CR or LF candidates.
#[inline]
pub(super) fn load_tail(mut input: &[u8]) -> u64 {
    debug_assert!(input.len() < size_of::<u64>());
    let mut word = 0u64;
    let mut shift = 0;

    // Append each smaller chunk above the bytes already loaded.
    if let Some((bytes, rest)) = input.split_first_chunk::<4>() {
        word = u64::from(u32::from_le_bytes(*bytes));
        input = rest;
        shift = 32;
    }

    if let Some((bytes, rest)) = input.split_first_chunk::<2>() {
        word |= u64::from(u16::from_le_bytes(*bytes)) << shift;
        input = rest;
        shift += 16;
    }

    if let Some(&byte) = input.first() {
        word |= u64::from(byte) << shift;
    }

    word
}

#[cfg(test)]
mod tests {
    use super::load_tail;

    #[test]
    fn preserves_byte_order_and_zero_fills_every_tail_length() {
        let input = [0x80, 0xff, 0x0d, 0x0a, 0x01, 0x7f, 0x42];

        for len in 0..=input.len() {
            let mut expected = [0; 8];
            expected[..len].copy_from_slice(&input[..len]);

            assert_eq!(
                load_tail(&input[..len]).to_le_bytes(),
                expected,
                "len = {len}"
            );
        }
    }
}
