//! Independent wire parser shared by the regression tests and coverage-guided fuzzing.
//!
//! Each attempt starts at the last committed boundary. The parser uses byte iteration and
//! Rust's decimal parser, and never reserves storage based on an untrusted length.

use kiridb_proto_resp3::{CommandDecoder, DecodeError, DecodeLimits, ScanError};
use std::ops::Range;

#[derive(Debug, PartialEq)]
enum Stop {
    /// More bytes are needed to decide whether this command is valid.
    Incomplete,

    /// The first framing or resource error, including its absolute offset.
    Invalid(DecodeError),
}

/// Read a decimal header. A malformed terminator takes priority over the digits it ends.
fn header(input: &[u8], cursor: &mut usize, expected: u8, limit: usize) -> Result<usize, Stop> {
    let offset = *cursor;
    let bytes = &input[offset..];
    let &found = bytes.first().ok_or(Stop::Incomplete)?;
    if found != expected {
        return Err(Stop::Invalid(DecodeError::UnexpectedType {
            offset,
            expected,
            found,
        }));
    }

    // A header at the limit can still have two trailer bytes. A bare LF anywhere
    // in that window is a framing error, even when the header is also too long.
    let n = bytes
        .iter()
        .take(limit + 2)
        .take_while(|&&b| b != b'\r' && b != b'\n')
        .count();
    if n > limit && (n == limit + 2 || bytes.get(n) != Some(&b'\n')) {
        return Err(Stop::Invalid(DecodeError::HeaderTooLong { offset }));
    }
    *cursor += n;
    trailer(input, cursor)?;

    if n == 1 {
        return Err(Stop::Invalid(DecodeError::InvalidLength {
            offset: offset + 1,
        }));
    }

    // Parsing each short prefix identifies the first overflowing digit, even if a
    // non-digit comes later. The default header limit bounds this extra work.
    let mut value = 0;
    for i in 1..n {
        if !bytes[i].is_ascii_digit() {
            return Err(Stop::Invalid(DecodeError::InvalidLength {
                offset: offset + i,
            }));
        }
        value = std::str::from_utf8(&bytes[1..=i])
            .unwrap()
            .parse()
            .map_err(|_| Stop::Invalid(DecodeError::LengthOverflow { offset: offset + i }))?;
    }
    Ok(value)
}

/// Check each trailer byte independently, including partial trailers.
fn trailer(input: &[u8], cursor: &mut usize) -> Result<(), Stop> {
    for expected in *b"\r\n" {
        if *input.get(*cursor).ok_or(Stop::Incomplete)? != expected {
            return Err(Stop::Invalid(DecodeError::Scan(
                ScanError::InvalidTerminator { offset: *cursor },
            )));
        }
        *cursor += 1;
    }
    Ok(())
}

/// Decode one command using the default limits and absolute buffer offsets.
fn reference(input: &[u8], start: usize) -> Result<(usize, Vec<Range<usize>>), Stop> {
    let limits = DecodeLimits::default();
    let mut cursor = start;
    let n = header(input, &mut cursor, b'*', limits.max_header_len)?;
    if n == 0 {
        return Err(Stop::Invalid(DecodeError::EmptyArray { offset: start }));
    }
    if n > limits.max_fields {
        return Err(Stop::Invalid(DecodeError::TooManyFields { offset: start }));
    }

    // Each outstanding field needs at least the six bytes of an empty bulk string.
    let too_large = || Stop::Invalid(DecodeError::CommandTooLarge { offset: start });
    if cursor - start + n * 6 > limits.max_command_len {
        return Err(too_large());
    }

    let mut offsets = Vec::new();
    for i in 0..n {
        let offset = cursor;
        let len = header(input, &mut cursor, b'$', limits.max_header_len)?;
        if len > limits.max_bulk_len {
            return Err(Stop::Invalid(DecodeError::BulkTooLarge { offset }));
        }
        if cursor - start + len + 2 + (n - i - 1) * 6 > limits.max_command_len {
            return Err(too_large());
        }

        let end = cursor.checked_add(len).ok_or_else(too_large)?;
        offsets.push(cursor..end);
        cursor = end;
        trailer(input, &mut cursor)?;
    }
    Ok((cursor, offsets))
}

/// Expected state across reads. No partial field or scanner cache is shared with the decoder.
#[derive(Default)]
pub struct Model {
    /// End of the last complete frame, relative to the current receive buffer.
    position: usize,

    /// The first error must survive retries, including retries with more input.
    failure: Option<DecodeError>,
}

impl Model {
    /// Compare a single decode attempt. Return true only when a frame was consumed.
    pub fn step(&mut self, decoder: &mut CommandDecoder, input: &[u8]) -> bool {
        let start = self.position;
        assert_eq!(decoder.position(), start);
        let expected = match self.failure {
            Some(error) => Err(Stop::Invalid(error)),
            None => {
                let end = start.saturating_add(DecodeLimits::default().max_command_len);
                match reference(&input[..input.len().min(end)], start) {
                    Err(Stop::Incomplete) if input.len() >= end => {
                        Err(Stop::Invalid(DecodeError::CommandTooLarge {
                            offset: start,
                        }))
                    }
                    result => result,
                }
            }
        };
        let consumed = match (expected, decoder.decode(input)) {
            (Ok((end, fields)), Ok(Some(frame))) => {
                assert!(end > start);
                assert_eq!(frame.wire_range(), start..end);
                assert_eq!(frame.wire_bytes(), &input[start..end]);
                assert_eq!(frame.offsets(), fields);
                assert_eq!(frame.argument_count(), fields.len() - 1);
                assert_eq!(frame.arguments().len(), fields.len() - 1);
                assert_eq!(frame.argument(frame.argument_count()), None);

                // Equal contents alone would miss an accidental copy or a repeated field
                // borrowed from the wrong place. Compare both slice address and length.
                let payloads = std::iter::once(frame.command()).chain(frame.arguments());
                for (i, (range, payload)) in fields.iter().zip(payloads).enumerate() {
                    assert!(std::ptr::eq(payload, &input[range.clone()]));
                    if i > 0 {
                        assert_eq!(frame.argument(i - 1), Some(payload));
                    }
                }

                self.position = end;
                true
            }
            (Err(Stop::Incomplete), Ok(None)) => false,
            (Err(Stop::Invalid(expected)), Err(actual)) => {
                assert_eq!(actual, expected);
                self.failure = Some(expected);
                false
            }
            (expected, actual) => {
                panic!(
                    "at {start} of {}, expected {expected:?}, got {actual:?}",
                    input.len()
                )
            }
        };
        assert_eq!(decoder.position(), self.position);
        consumed
    }

    /// A malformed stream must be discarded before a reset.
    pub fn failed(&self) -> bool {
        self.failure.is_some()
    }
}

/// Drain each growing prefix, then the final buffer, preserving errors across reads.
pub fn check(input: &[u8], splits: &[usize]) {
    let mut decoder = CommandDecoder::new();
    let mut model = Model::default();
    for end in splits.iter().copied().chain([input.len()]) {
        while model.step(&mut decoder, &input[..end]) {}
    }
    if model.failed() {
        assert!(!model.step(&mut decoder, input));
    }
}
