use std::{fmt, ops::Range};

/// One complete command. Payloads borrow the receive buffer, while ranges borrow the decoder.
///
/// A payload returned by [`Self::command`] or [`Self::argument`] can outlive the frame. Finish
/// using the frame and its offsets before decoding the next command into the same storage.
pub struct CommandFrame<'input, 'offsets> {
    /// Original buffer. Absolute ranges remain valid even for a later command in a pipeline.
    input: &'input [u8],

    /// Nonempty list of payload ranges, starting with the command name.
    fields: &'offsets [Range<usize>],

    /// Complete encoded command, including the array header and final CRLF.
    wire: Range<usize>,
}

impl<'input, 'offsets> CommandFrame<'input, 'offsets> {
    /// The decoder has already validated every range and the nonzero field count.
    pub(super) fn new(
        input: &'input [u8],
        fields: &'offsets [Range<usize>],
        wire: Range<usize>,
    ) -> Self {
        debug_assert!(!fields.is_empty());
        Self {
            input,
            fields,
            wire,
        }
    }

    /// Original command bytes, with case and encoding preserved.
    pub fn command(&self) -> &'input [u8] {
        &self.input[self.fields[0].clone()]
    }

    /// Number of arguments after the command name.
    pub fn argument_count(&self) -> usize {
        self.fields.len() - 1
    }

    /// Return one argument by zero-based index, excluding the command name.
    pub fn argument(&self, index: usize) -> Option<&'input [u8]> {
        let range = self.fields[1..].get(index)?;
        Some(&self.input[range.clone()])
    }

    /// Iterate over borrowed arguments in wire order.
    pub fn arguments(
        &self,
    ) -> impl ExactSizeIterator<Item = &'input [u8]> + DoubleEndedIterator + '_ {
        self.fields[1..]
            .iter()
            .map(|range| &self.input[range.clone()])
    }

    /// Absolute payload ranges, including the command name at index zero.
    pub fn offsets(&self) -> &'offsets [Range<usize>] {
        self.fields
    }

    /// Absolute range of this command, including its framing bytes.
    pub fn wire_range(&self) -> Range<usize> {
        self.wire.clone()
    }

    /// Borrow the original encoded command without the rest of the pipeline.
    pub fn wire_bytes(&self) -> &'input [u8] {
        &self.input[self.wire.clone()]
    }
}

impl fmt::Debug for CommandFrame<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Avoid logging payloads or unrelated commands from the receive buffer.
        f.debug_struct("CommandFrame")
            .field("wire", &self.wire)
            .field("fields", &self.fields)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use crate::CommandDecoder;

    #[test]
    fn payloads_borrow_input_even_after_reusing_offsets() {
        let input = b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$3\r\nbar\r\n*1\r\n$4\r\nPING\r\n";
        let mut decoder = CommandDecoder::new();
        let set = decoder.decode(input).unwrap().unwrap();
        assert_eq!(set.command(), b"SET");
        assert_eq!(set.command().as_ptr(), input[8..].as_ptr());
        assert_eq!(set.argument_count(), 2);
        assert_eq!(set.arguments().len(), 2);
        assert!(set.arguments().eq([b"foo", b"bar"]));
        assert_eq!(set.argument(usize::MAX), None);
        assert_eq!(set.offsets(), [8..11, 17..20, 26..29]);
        assert_eq!(set.wire_range(), 0..31);
        assert_eq!(set.wire_bytes(), &input[..31]);
        let key = set.argument(0).unwrap();

        let ping = decoder.decode(input).unwrap().unwrap();
        assert_eq!(ping.command(), b"PING");
        assert_eq!(ping.offsets().len(), 1);
        assert_eq!(ping.offsets()[0], 39..43);
        assert_eq!(ping.wire_range(), 31..45);
        assert_eq!(ping.wire_bytes(), &input[31..]);
        assert_eq!(ping.arguments().next(), None);
        assert_eq!(ping.argument(0), None);
        assert_eq!(key, b"foo");
        assert_eq!(key.as_ptr(), input[17..].as_ptr());
    }
}
