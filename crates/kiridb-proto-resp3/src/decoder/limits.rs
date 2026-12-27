/// Inclusive per-command limits. Apply a separate receive-buffer limit to an entire pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeLimits {
    /// Maximum number of bulk strings, including the command name. Defaults to 65,536.
    pub max_fields: usize,

    /// Maximum payload length in bytes, excluding the trailing CRLF. Defaults to 32 MB.
    pub max_bulk_len: usize,

    /// Maximum encoded command size, including headers and trailers. Defaults to 32 MB.
    pub max_command_len: usize,

    /// Maximum bytes in a length header, including its marker and excluding CRLF. Defaults to 32.
    pub max_header_len: usize,
}

impl Default for DecodeLimits {
    fn default() -> Self {
        // Match the default request byte budget in kiridb-config without depending on it.
        Self {
            max_fields: 65_536,
            max_bulk_len: 32_000_000,
            max_command_len: 32_000_000,
            max_header_len: 32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DecodeLimits;
    use crate::{CommandDecoder, DecodeError};

    #[test]
    fn exact_limits_apply_separately_to_each_pipelined_command() {
        let wire = b"*1\r\n$4\r\nPING\r\n";
        let mut decoder = CommandDecoder::with_limits(DecodeLimits {
            max_fields: 1,
            max_bulk_len: 4,
            max_command_len: wire.len(),
            max_header_len: 2,
        });
        let input = wire.repeat(2);
        for end in [3, 7, 13] {
            assert!(decoder.decode(&input[..end]).unwrap().is_none());
        }

        for _ in 0..2 {
            assert_eq!(decoder.decode(&input).unwrap().unwrap().command(), b"PING");
        }

        assert_eq!(decoder.position(), input.len());
    }

    #[test]
    fn rejects_excessive_declarations_before_waiting_for_payloads_or_allocating() {
        let limits = DecodeLimits {
            max_fields: 3,
            max_bulk_len: 8,
            max_command_len: 15,
            max_header_len: 2,
        };
        let cases: &[(&[u8], DecodeError)] = &[
            (b"*4\r\n", DecodeError::TooManyFields { offset: 0 }),
            (b"*2\r\n", DecodeError::CommandTooLarge { offset: 0 }),
            (b"*1\r\n$9\r\n", DecodeError::BulkTooLarge { offset: 4 }),
            (b"*1\r\n$6\r\n", DecodeError::CommandTooLarge { offset: 0 }),
            (b"*11", DecodeError::HeaderTooLong { offset: 0 }),
            (b"*1\r\n$11\r\n", DecodeError::HeaderTooLong { offset: 4 }),
        ];
        for &(input, expected) in cases {
            let mut decoder = CommandDecoder::with_limits(limits);
            assert_eq!(decoder.decode(input).unwrap_err(), expected);
            assert_eq!(decoder.capacity(), 0);
        }
    }

    #[test]
    fn a_one_digit_header_cannot_bypass_the_configured_limit() {
        let mut decoder = CommandDecoder::with_limits(DecodeLimits {
            max_header_len: 1,
            ..DecodeLimits::default()
        });
        assert_eq!(
            decoder.decode(b"*1\r\n$4\r\nPING\r\n").unwrap_err(),
            DecodeError::HeaderTooLong { offset: 0 }
        );
    }

    #[test]
    fn large_field_counts_do_not_reserve_storage_until_fields_arrive() {
        let mut decoder = CommandDecoder::new();
        assert!(decoder.decode(b"*65536\r\n").unwrap().is_none());
        assert_eq!(decoder.capacity(), 0);
    }

    #[test]
    fn byte_budget_also_bounds_an_unterminated_header() {
        let mut decoder = CommandDecoder::with_limits(DecodeLimits {
            max_command_len: 10,
            ..DecodeLimits::default()
        });
        assert!(decoder.decode(b"").unwrap().is_none());
        assert_eq!(
            decoder.decode(b"*1\r\n$00000").unwrap_err(),
            DecodeError::CommandTooLarge { offset: 0 }
        );
    }

    #[test]
    fn extreme_limits_and_lengths_do_not_wrap() {
        let mut decoder = CommandDecoder::with_limits(DecodeLimits {
            max_fields: usize::MAX,
            max_header_len: usize::MAX,
            max_bulk_len: usize::MAX,
            max_command_len: usize::MAX,
        });

        for input in [
            format!("*{}\r\n", usize::MAX),
            format!("*1\r\n${}\r\n", usize::MAX),
        ] {
            decoder.reset();
            assert_eq!(
                decoder.decode(input.as_bytes()).unwrap_err(),
                DecodeError::CommandTooLarge { offset: 0 }
            );
        }
    }
}
