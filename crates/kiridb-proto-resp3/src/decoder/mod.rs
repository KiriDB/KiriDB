//! Incremental framing for nonempty command arrays of fixed-length bulk strings.

mod error;
mod frame;
mod length;
mod limits;
mod state;

pub use error::DecodeError;
pub use frame::CommandFrame;
pub use limits::DecodeLimits;

use crate::{ScanError, Scanner};
use state::DecodeState;
use std::ops::Range;

/// The smallest encoded field is an empty bulk string, `$0\r\n\r\n`.
const MIN_FIELD_LEN: usize = 6;

/// Decodes one command at a time from an append-only receive buffer.
///
/// Lengths are unsigned decimal integers. Nested arrays, nulls, streamed strings and inline
/// commands are unsupported. The command name and arguments are arbitrary bytes.
///
/// Command semantics, including which arguments are keys, belong to the caller.
///
/// Keep the same buffer contents between calls, appending more bytes as needed. Reallocation is
/// fine.
///
/// Use [`Self::position`] and [`Self::reset`] when removing a completed prefix.
pub struct CommandDecoder {
    /// Tracks individual headers and payloads, including partially received commands.
    scanner: Scanner,

    /// Next operation to attempt when the caller supplies more data.
    state: DecodeState,

    /// End of the last complete command, also the start of the next one.
    position: usize,

    /// Reused across frames. Only completed payloads add entries.
    offsets: Vec<Range<usize>>,

    /// Per-command bounds checked before accepting declared lengths.
    limits: DecodeLimits,
}

impl Default for CommandDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandDecoder {
    /// Start with default limits and allocate offset storage only when a field arrives.
    pub fn new() -> Self {
        Self::with_limits(DecodeLimits::default())
    }

    /// Start with custom per-command limits.
    pub fn with_limits(limits: DecodeLimits) -> Self {
        Self::with_storage(Vec::new(), limits)
    }

    /// Take ownership of reusable storage. Existing entries are discarded, retaining capacity.
    pub fn with_storage(mut offsets: Vec<Range<usize>>, limits: DecodeLimits) -> Self {
        offsets.clear();
        Self {
            scanner: Scanner::new(),
            state: DecodeState::ArrayHeader,
            position: 0,
            offsets,
            limits,
        }
    }

    /// Length of the complete prefix safe to remove, excluding any unfinished command.
    #[inline]
    pub fn position(&self) -> usize {
        self.position
    }

    /// Number of fields that fit in the current allocation without growing it.
    pub fn capacity(&self) -> usize {
        self.offsets.capacity()
    }

    /// Release excess capacity at a caller-chosen time, for example after a large pipeline.
    ///
    /// Offsets belonging to an unfinished command are preserved.
    pub fn shrink_to(&mut self, min_capacity: usize) {
        if matches!(self.state, DecodeState::ArrayHeader) {
            self.offsets.clear();
        }
        self.offsets.shrink_to(min_capacity);
    }

    /// Restart at byte zero, retaining limits and offset capacity.
    ///
    /// To compact the buffer after a partial read, first remove exactly `position()` bytes, then
    /// reset.
    ///
    /// The retained, unfinished command will be parsed from its beginning.
    ///
    /// After an error, discard the malformed stream before restarting.
    #[inline]
    pub fn reset(&mut self) {
        self.scanner = Scanner::new();
        self.state = DecodeState::ArrayHeader;
        self.position = 0;
        self.offsets.clear();
    }

    /// Return one complete frame or `Ok(None)` when more bytes are needed.
    ///
    /// A frame borrows the decoder's offset storage until its last use. Payload slices borrow only
    /// `input`. An error is repeated on subsequent calls until [`Self::reset`].
    #[inline]
    pub fn decode<'input, 'frame>(
        &'frame mut self,
        input: &'input [u8],
    ) -> Result<Option<CommandFrame<'input, 'frame>>, DecodeError> {
        self.decode_with::<true>(input, Scanner::next_line)
    }

    /// Production consumes one-digit lengths directly. The benchmark can disable this shortcut for
    /// both searches to measure the cost of scanning every header.
    #[inline]
    pub(crate) fn decode_with<'input, 'frame, const DIRECT: bool>(
        &'frame mut self,
        input: &'input [u8],
        mut next_line: impl FnMut(&mut Scanner, &[u8]) -> Result<Option<Range<usize>>, ScanError>,
    ) -> Result<Option<CommandFrame<'input, 'frame>>, DecodeError> {
        let start = self.position;

        // Only expose this command's budget to the scanner. Later pipelined commands get their own
        // budget, even when all of them arrived in the same read.
        let limit = start.saturating_add(self.limits.max_command_len);
        let bounded = &input[..input.len().min(limit)];
        let error = match self.advance::<DIRECT>(bounded, &mut next_line) {
            Ok(true) => {
                self.position = self.scanner.position();
                return Ok(Some(CommandFrame::new(
                    input,
                    &self.offsets,
                    start..self.position,
                )));
            }
            Ok(false) if input.len() < limit || input.len() == start => return Ok(None),
            Ok(false) => DecodeError::CommandTooLarge { offset: start },
            Err(error) => error,
        };

        self.state = DecodeState::Failed(error);

        Err(error)
    }

    /// Advance through as many complete fields as possible, stopping at one command boundary.
    fn advance<const DIRECT: bool>(
        &mut self,
        input: &[u8],
        next_line: &mut impl FnMut(&mut Scanner, &[u8]) -> Result<Option<Range<usize>>, ScanError>,
    ) -> Result<bool, DecodeError> {
        // Keep progress local while a whole command is available. Only incomplete fields need to be
        // saved for the next call.
        let (mut remaining, mut pending) = match self.state {
            DecodeState::ArrayHeader => {
                let Some(count) = self.header::<DIRECT>(input, b'*', next_line)? else {
                    return Ok(false);
                };
                let offset = self.position;
                if count == 0 {
                    return Err(DecodeError::EmptyArray { offset });
                }
                if count > self.limits.max_fields {
                    return Err(DecodeError::TooManyFields { offset });
                }
                if count > self.remaining_bytes() / MIN_FIELD_LEN {
                    return Err(DecodeError::CommandTooLarge { offset });
                }
                // A declared count alone must never trigger an allocation.
                self.offsets.clear();
                (count, None)
            }
            DecodeState::BulkHeader { remaining } => (remaining, None),
            DecodeState::BulkPayload { remaining, len } => (remaining, Some(len)),
            DecodeState::Failed(error) => return Err(error),
        };

        loop {
            let len = if let Some(len) = pending.take() {
                // A previous read already consumed and validated this payload's length.
                len
            } else {
                let offset = self.scanner.position();
                let Some(len) = self.header::<DIRECT>(input, b'$', next_line)? else {
                    self.state = DecodeState::BulkHeader { remaining };
                    return Ok(false);
                };
                if len > self.limits.max_bulk_len {
                    return Err(DecodeError::BulkTooLarge { offset });
                }

                // Subtract from the budget so even usize::MAX on the wire cannot wrap.
                //
                // Leave two trailer bytes and space for the smallest possible later fields.
                let budget = self.remaining_bytes();
                if budget < 2
                    || len > budget - 2
                    || remaining - 1 > (budget - 2 - len) / MIN_FIELD_LEN
                {
                    return Err(DecodeError::CommandTooLarge {
                        offset: self.position,
                    });
                }
                len
            };

            let Some(payload) = self.scanner.take_bulk(input, len)? else {
                self.state = DecodeState::BulkPayload { remaining, len };
                return Ok(false);
            };
            if self.offsets.len() == self.offsets.capacity() {
                self.offsets
                    .try_reserve(1)
                    .map_err(|_| DecodeError::AllocationFailed)?;
            }

            self.offsets.push(payload);
            remaining -= 1;
            if remaining == 0 {
                self.state = DecodeState::ArrayHeader;
                return Ok(true);
            }
        }
    }

    /// The scanner only sees input up to the current command's byte limit.
    fn remaining_bytes(&self) -> usize {
        self.limits.max_command_len - (self.scanner.position() - self.position)
    }

    /// A one-digit length has a known trailer position. Inline this small check and keep the
    /// variable-length search out of the common field loop.
    #[inline(always)]
    fn header<const DIRECT: bool>(
        &mut self,
        input: &[u8],
        expected: u8,
        next_line: &mut impl FnMut(&mut Scanner, &[u8]) -> Result<Option<Range<usize>>, ScanError>,
    ) -> Result<Option<usize>, DecodeError> {
        let offset = self.scanner.position();
        if DIRECT
            && self.limits.max_header_len >= 2
            && let Some(&[marker, digit, b'\r', _]) =
                input.get(offset..).and_then(|s| s.first_chunk::<4>())
            && marker == expected
            && digit.is_ascii_digit()
        {
            // The two bytes before CR are known to be a marker and a digit. This validates the LF
            // too, and advances the cursor exactly as next_line would.
            self.scanner.take_bulk(input, 2)?;
            return Ok(Some(usize::from(digit - b'0')));
        }
        self.scan_header(input, expected, next_line)
    }

    /// Bound even an unterminated header. The two extra bytes allow a maximum-length header
    /// followed by CRLF, which can itself be split over two reads.
    #[inline(never)]
    fn scan_header(
        &mut self,
        input: &[u8],
        expected: u8,
        next_line: &mut impl FnMut(&mut Scanner, &[u8]) -> Result<Option<Range<usize>>, ScanError>,
    ) -> Result<Option<usize>, DecodeError> {
        let offset = self.scanner.position();
        let Some(&found) = input.get(offset) else {
            return Ok(None);
        };
        if found != expected {
            return Err(DecodeError::UnexpectedType {
                offset,
                expected,
                found,
            });
        }

        let end = offset.saturating_add(self.limits.max_header_len);
        let bounded = &input[..input.len().min(end.saturating_add(2))];
        let Some(line) = next_line(&mut self.scanner, bounded)? else {
            if let Some(&byte) = input.get(end)
                && byte != b'\r'
            {
                return Err(DecodeError::HeaderTooLong { offset });
            }

            return Ok(None);
        };

        length::parse(&input[offset + 1..line.end], offset + 1).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Binary payloads include embedded terminators and a zero-length final argument.
    const REQUEST: &[u8] = b"*3\r\n$3\r\nSET\r\n$4\r\n\0\r\n\xff\r\n$0\r\n\r\n";

    #[test]
    fn resumes_at_every_split_without_committing_an_incomplete_command() {
        for split in 0..REQUEST.len() {
            let mut decoder = CommandDecoder::default();
            for _ in 0..2 {
                assert!(decoder.decode(&REQUEST[..split]).unwrap().is_none());
                assert_eq!(decoder.position(), 0);
            }

            let frame = decoder.decode(REQUEST).unwrap().unwrap();
            assert_eq!(frame.command(), b"SET");
            assert!(frame.arguments().eq([b"\0\r\n\xff".as_slice(), b""]));
            assert_eq!(frame.wire_bytes(), REQUEST);
            assert_eq!(decoder.position(), REQUEST.len());
            assert!(decoder.decode(REQUEST).unwrap().is_none());
        }
    }

    #[test]
    fn appends_one_byte_at_a_time_even_if_the_allocation_moves() {
        let mut decoder = CommandDecoder::new();
        let mut bytes = Vec::new();
        for &byte in &REQUEST[..REQUEST.len() - 1] {
            bytes.push(byte);
            assert!(decoder.decode(&bytes).unwrap().is_none());
        }

        let replacement = REQUEST.to_vec();
        let frame = decoder.decode(&replacement).unwrap().unwrap();
        assert_eq!(frame.command().as_ptr(), replacement[8..].as_ptr());
        assert_eq!(frame.argument(1).unwrap(), b"");
    }

    #[test]
    fn compacting_a_pipeline_preserves_the_unfinished_command() {
        let mut decoder = CommandDecoder::new();
        let bytes = REQUEST.repeat(2);
        let end = REQUEST.len() + 18;
        decoder.decode(&bytes[..end]).unwrap().unwrap();
        assert!(decoder.decode(&bytes[..end]).unwrap().is_none());

        let consumed = decoder.position();
        assert_eq!(consumed, REQUEST.len());

        let capacity = decoder.capacity();
        decoder.reset();
        assert_eq!(decoder.capacity(), capacity);
        assert_eq!(decoder.position(), 0);
        assert!(decoder.decode(&bytes[consumed..end]).unwrap().is_none());

        let frame = decoder.decode(&bytes[consumed..]).unwrap().unwrap();
        assert_eq!(frame.wire_range(), 0..REQUEST.len());
        assert_eq!(frame.argument(0).unwrap(), b"\0\r\n\xff");
    }

    #[test]
    fn caller_storage_survives_reset_and_can_be_trimmed_between_reads() {
        let mut offsets = Vec::with_capacity(128);
        offsets.push(0..10);
        let mut decoder = CommandDecoder::with_storage(offsets, DecodeLimits::default());
        assert!(decoder.decode(&REQUEST[..13]).unwrap().is_none());
        assert!(decoder.capacity() >= 128);
        decoder.shrink_to(0);

        let frame = decoder.decode(REQUEST).unwrap().unwrap();
        assert_eq!(frame.command(), b"SET");
        assert_eq!(frame.argument_count(), 2);
        decoder.shrink_to(0);
        assert_eq!(decoder.capacity(), 0);
    }

    #[test]
    fn reports_invalid_types_lengths_and_terminators_at_absolute_offsets() {
        use DecodeError::*;
        let cases: &[(&[u8], DecodeError)] = &[
            (
                b"+OK\r\n",
                UnexpectedType {
                    offset: 0,
                    expected: b'*',
                    found: b'+',
                },
            ),
            (b"*0\r\n", EmptyArray { offset: 0 }),
            (b"*\r\n", InvalidLength { offset: 1 }),
            (b"*-1\r\n", InvalidLength { offset: 1 }),
            (
                b"*1\r\n*1\r\n",
                UnexpectedType {
                    offset: 4,
                    expected: b'$',
                    found: b'*',
                },
            ),
            (b"*1\r\n$-1\r\n", InvalidLength { offset: 5 }),
            (b"*1\r\n$?\r\n", InvalidLength { offset: 5 }),
            (b"*1\r\n$1x\r\n", InvalidLength { offset: 6 }),
            (b"*1\n", Scan(ScanError::InvalidTerminator { offset: 2 })),
            (
                b"*1\r\n$1\r\na\r!",
                Scan(ScanError::InvalidTerminator { offset: 10 }),
            ),
        ];
        for &(input, error) in cases {
            let mut decoder = CommandDecoder::new();
            assert_eq!(decoder.decode(input).unwrap_err(), error);
            assert_eq!(decoder.position(), 0);
            assert_eq!(decoder.decode(input).unwrap_err(), error);
            decoder.reset();
            assert!(decoder.decode(REQUEST).unwrap().is_some());
        }
    }

    #[test]
    fn mixed_header_widths_preserve_offsets_and_validate_the_short_trailer() {
        let wire = b"*03\r\n$3\r\nSET\r\n$10\r\n0123456789\r\n$1\r\nx\r\n";
        let mut decoder = CommandDecoder::new();
        let frame = decoder.decode(wire).unwrap().unwrap();
        assert_eq!(frame.command(), b"SET");
        assert_eq!(frame.argument(0).unwrap(), b"0123456789");
        assert_eq!(frame.argument(1).unwrap(), b"x");
        assert_eq!(frame.wire_range(), 0..wire.len());

        decoder.reset();
        assert_eq!(
            decoder.decode(b"*1\r\n$3\r!").unwrap_err(),
            DecodeError::Scan(ScanError::InvalidTerminator { offset: 7 })
        );
    }

    #[test]
    fn errors_in_a_later_command_preserve_the_completed_prefix() {
        let mut input = REQUEST.to_vec();
        input.extend_from_slice(b"*1\r\n$3\r\nGET!");
        let mut decoder = CommandDecoder::new();
        decoder.decode(&input).unwrap().unwrap();
        assert_eq!(
            decoder.decode(&input).unwrap_err(),
            DecodeError::Scan(ScanError::InvalidTerminator {
                offset: input.len() - 1
            })
        );
        assert_eq!(decoder.position(), REQUEST.len());
    }
}
