use crate::ScanError;
use std::fmt;

/// A command cannot be decoded. Offsets are absolute within the current receive buffer.
///
/// Incomplete commands are reported separately as `Ok(None)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The scanner found a malformed trailer or an unrepresentable byte offset.
    Scan(ScanError),

    /// The array or bulk header starts with an unsupported type marker.
    UnexpectedType {
        /// Position of the marker.
        offset: usize,

        /// Required marker, either `*` or `$`.
        expected: u8,

        /// Byte encountered in the input.
        found: u8,
    },

    /// Missing decimal digit or a non-digit in a length.
    InvalidLength {
        /// First invalid byte, or the CR where a digit was required.
        offset: usize,
    },

    /// A decimal length does not fit in a `usize`.
    LengthOverflow {
        /// Digit that caused the overflow.
        offset: usize,
    },

    /// A command must have at least one field.
    EmptyArray {
        /// Start of the array.
        offset: usize,
    },

    /// A length header exceeds the configured byte limit.
    HeaderTooLong {
        /// Start of the header.
        offset: usize,
    },

    /// The array declares more fields than allowed.
    TooManyFields {
        /// Start of the array.
        offset: usize,
    },

    /// A bulk string declares more payload bytes than allowed.
    BulkTooLarge {
        /// Start of the bulk header.
        offset: usize,
    },

    /// The encoded command cannot fit in the configured byte budget.
    CommandTooLarge {
        /// Start of the command.
        offset: usize,
    },

    /// The decoder could not grow the reusable offset vector.
    AllocationFailed,
}

impl From<ScanError> for DecodeError {
    fn from(error: ScanError) -> Self {
        Self::Scan(error)
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scan(error) => error.fmt(f),
            Self::UnexpectedType {
                offset,
                expected,
                found,
            } => {
                write!(
                    f,
                    "expected '{}' at byte {offset}, found {found:#04x}",
                    *expected as char
                )
            }
            Self::InvalidLength { offset } => {
                write!(f, "expected a decimal digit at byte {offset}")
            }
            Self::LengthOverflow { offset } => write!(f, "length overflow at byte {offset}"),
            Self::EmptyArray { offset } => write!(f, "empty command array at byte {offset}"),
            Self::HeaderTooLong { offset } => write!(f, "header at byte {offset} is too long"),
            Self::TooManyFields { offset } => {
                write!(f, "too many fields in array at byte {offset}")
            }
            Self::BulkTooLarge { offset } => write!(f, "bulk string at byte {offset} is too large"),
            Self::CommandTooLarge { offset } => write!(f, "command at byte {offset} is too large"),
            Self::AllocationFailed => f.write_str("could not reserve command offset storage"),
        }
    }
}

impl std::error::Error for DecodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Scan(error) => Some(error),
            _ => None,
        }
    }
}
