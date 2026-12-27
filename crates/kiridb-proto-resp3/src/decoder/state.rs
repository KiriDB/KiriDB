use super::DecodeError;

/// Work remaining in the current command. The scanner tracks the next unread byte.
#[derive(Clone, Copy)]
pub(super) enum DecodeState {
    /// No array header has been consumed yet.
    ArrayHeader,

    /// Read the length of the next field.
    BulkHeader {
        /// Number of fields still required, including this one.
        remaining: usize,
    },

    /// A complete length header was consumed, even if the payload has yet to arrive.
    BulkPayload {
        /// Number of fields still required, including this one.
        remaining: usize,

        /// Payload byte count, excluding its CRLF.
        len: usize,
    },

    /// A framing error cannot be recovered by searching for CRLF inside binary data.
    Failed(DecodeError),
}
