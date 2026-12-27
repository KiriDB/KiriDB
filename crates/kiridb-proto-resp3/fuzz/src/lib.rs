//! Shared assertions and input generators for the RESP3 fuzz targets.

// Keep the independent wire parser identical in cargo test and cargo fuzz.
#[path = "../../tests/support/mod.rs"]
pub mod support;

use arbitrary::{Arbitrary, Unstructured};
use kiridb_proto_resp3::CommandDecoder;
use std::{io::Write, ops::Range};

/// Bound the expansion from many short encoded fields in a generated pipeline.
pub const MAX_FIELDS: u8 = 32;

/// Keep generated payloads small enough to fit the default command budget even with many fields.
pub const MAX_PAYLOAD: usize = 4096;

/// A nonempty array of arbitrary binary fields. The first field is the command name.
#[derive(Debug)]
pub struct Command<'a> {
    /// Borrow directly from the fuzzer's input, including empty and non-UTF-8 strings.
    pub fields: Vec<&'a [u8]>,
}

/// A read boundary and three independently generated commands. Keeping the last command separate
/// lets it consume the remaining input exactly once.
pub type Pipeline<'a> = (u16, Command<'a>, Command<'a>, Command<'a>);

impl<'a> Arbitrary<'a> for Command<'a> {
    fn arbitrary(input: &mut Unstructured<'a>) -> arbitrary::Result<Self> {
        let count = input.int_in_range(1..=MAX_FIELDS)?;
        let mut fields = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            // Take lengths from the fuzzer's remaining bytes, never from the RESP header.
            let len = input.arbitrary_len::<u8>()?.min(MAX_PAYLOAD);
            fields.push(input.bytes(len)?);
        }

        Ok(Self { fields })
    }
}

/// Append a valid RESP request independently of the decoder. Return its absolute wire range.
pub fn encode(wire: &mut Vec<u8>, fields: &[&[u8]]) -> Range<usize> {
    assert!(!fields.is_empty());
    let start = wire.len();
    write!(wire, "*{}\r\n", fields.len()).unwrap();

    for field in fields {
        write!(wire, "${}\r\n", field.len()).unwrap();
        wire.extend_from_slice(field);
        wire.extend_from_slice(b"\r\n");
    }

    start..wire.len()
}

/// Check one generated frame against the original fields without parsing its headers again.
pub fn check_command(
    decoder: &mut CommandDecoder,
    wire: &[u8],
    range: Range<usize>,
    fields: &[&[u8]],
) {
    assert_eq!(decoder.position(), range.start);
    let frame = decoder.decode(wire).unwrap().expect("complete command");
    assert_eq!(frame.wire_range(), range);
    assert!(std::ptr::eq(frame.wire_bytes(), &wire[range.clone()]));
    assert_eq!(frame.command(), fields[0]);
    assert!(frame.arguments().eq(fields[1..].iter().copied()));
    assert_eq!(frame.offsets().len(), fields.len());

    let mut previous = range.start;
    for (offset, expected) in frame.offsets().iter().zip(fields) {
        assert!(previous < offset.start && offset.end + 2 <= range.end);
        assert_eq!(&wire[offset.clone()], *expected);
        previous = offset.end + 2;
    }

    assert_eq!(previous, range.end);
    assert_eq!(decoder.position(), range.end);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_fixture_preserves_all_three_commands() {
        let bytes = include_bytes!("../corpus/pipeline/seed-commands");
        let (cut, first, second, last) =
            Pipeline::arbitrary_take_rest(Unstructured::new(bytes)).unwrap();
        let mut wire = Vec::new();
        encode(&mut wire, &first.fields);
        encode(&mut wire, &second.fields);
        let tail = encode(&mut wire, &last.fields);

        assert_eq!(
            wire,
            b"*2\r\n$3\r\nGET\r\n$1\r\nk\r\n*1\r\n$4\r\nPING\r\n*2\r\n$4\r\nECHO\r\n$4\r\na\r\nb\r\n"
        );
        assert!(usize::from(cut) < tail.len());
        for end in tail {
            support::check(&wire, &[end, end]);
        }
    }

    #[test]
    fn roundtrip_fixture_preserves_binary_payload() {
        let bytes = include_bytes!("../corpus/roundtrip/seed-binary");
        let command = Command::arbitrary_take_rest(Unstructured::new(bytes)).unwrap();
        let mut wire = Vec::new();
        let range = encode(&mut wire, &command.fields);
        assert_eq!(wire, b"*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$4\r\n\0\xff\r\n\r\n");
        check_command(&mut CommandDecoder::new(), &wire, range, &command.fields);
    }
}
