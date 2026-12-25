use std::fmt;

/// A framing error. Incomplete input is reported separately as `Ok(None)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanError {
    /// The byte at this absolute offset disagrees with the expected CRLF.
    InvalidTerminator { offset: usize },
    /// The declared length, cursor and trailing CRLF cannot fit in a byte offset.
    LengthOverflow,
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTerminator { offset } => write!(f, "invalid CRLF at byte {offset}"),
            Self::LengthOverflow => f.write_str("bulk length overflows the buffer offset"),
        }
    }
}

impl std::error::Error for ScanError {}
