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
