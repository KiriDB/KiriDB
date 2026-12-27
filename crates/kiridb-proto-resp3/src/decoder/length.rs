use super::DecodeError;

/// Decode an unsigned decimal field directly from the wire. `start` is the first digit's absolute
/// offset. Signs, whitespace and streamed or null lengths are unsupported.
#[inline]
pub(super) fn parse(digits: &[u8], start: usize) -> Result<usize, DecodeError> {
    if digits.is_empty() {
        return Err(DecodeError::InvalidLength { offset: start });
    }

    let mut value = 0usize;
    for (i, &byte) in digits.iter().enumerate() {
        let digit = byte.wrapping_sub(b'0');
        if digit > 9 {
            return Err(DecodeError::InvalidLength { offset: start + i });
        }

        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(usize::from(digit)))
            .ok_or(DecodeError::LengthOverflow { offset: start + i })?;
    }

    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::{DecodeError, parse};

    #[test]
    fn accepts_unsigned_lengths_up_to_the_platform_maximum() {
        assert_eq!(parse(b"0", 0), Ok(0));
        assert_eq!(parse(b"00042", 0), Ok(42));
        let max = usize::MAX.to_string();
        assert_eq!(parse(max.as_bytes(), 5), Ok(usize::MAX));
        let overflow = (usize::MAX as u128 + 1).to_string();
        assert_eq!(
            parse(overflow.as_bytes(), 5),
            Err(DecodeError::LengthOverflow {
                offset: 5 + overflow.len() - 1
            })
        );
    }

    #[test]
    fn rejects_missing_digits_and_all_non_decimal_bytes_at_absolute_offsets() {
        assert_eq!(parse(b"", 7), Err(DecodeError::InvalidLength { offset: 7 }));
        for byte in 0..=u8::MAX {
            if !byte.is_ascii_digit() {
                assert_eq!(
                    parse(&[b'1', byte], 7),
                    Err(DecodeError::InvalidLength { offset: 8 })
                );
            }
        }
    }
}
