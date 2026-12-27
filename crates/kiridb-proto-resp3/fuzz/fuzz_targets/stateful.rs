//! Generate legal sequences of receive-buffer and decoder operations.
#![no_main]

use arbitrary::Arbitrary;
use kiridb_proto_resp3::CommandDecoder;
use kiridb_proto_resp3_fuzz::{Command, encode, support::Model};
use libfuzzer_sys::fuzz_target;

/// Bound the cost of repeatedly reparsing a growing buffer in the reference model.
const MAX_OPERATIONS: usize = 128;

#[derive(Arbitrary, Debug)]
enum Operation<'a> {
    /// Supply raw bytes, including malformed or partial requests.
    Append(&'a [u8]),
    /// Supply a complete well-formed array.
    Command(Command<'a>),
    /// Pause inside a valid command to exercise partial offsets and cache reuse.
    Split(Command<'a>, u16),
    /// Attempt exactly one frame, even when the previous attempt failed.
    Decode,
    /// Remove only the committed prefix, retaining any unfinished frame.
    Compact,
    /// Drop the stream and reuse the decoder with an empty buffer.
    Reset,
    /// Release unused offset storage, including during an incomplete read.
    Shrink(u16),
}

fuzz_target!(|operations: Vec<Operation<'_>>| {
    let mut decoder = CommandDecoder::new();
    let mut model = Model::default();
    let mut wire = Vec::new();
    for operation in operations.into_iter().take(MAX_OPERATIONS) {
        match operation {
            Operation::Append(bytes) => wire.extend_from_slice(bytes),
            Operation::Command(command) => {
                encode(&mut wire, &command.fields);
            }
            Operation::Split(command, cut) => {
                let range = encode(&mut wire, &command.fields);
                let end = range.start + usize::from(cut) % range.len();
                model.step(&mut decoder, &wire[..end]);
            }
            Operation::Decode => {
                model.step(&mut decoder, &wire);
            }
            Operation::Compact | Operation::Reset => {
                if matches!(operation, Operation::Compact) && !model.failed() {
                    wire.drain(..decoder.position());
                } else {
                    // Protocol errors require discarding the malformed stream.
                    wire.clear();
                }
                let capacity = decoder.capacity();
                decoder.reset();
                model = Model::default();
                assert_eq!(decoder.capacity(), capacity);
                assert_eq!(decoder.position(), 0);
            }
            Operation::Shrink(minimum) => {
                let position = decoder.position();
                decoder.shrink_to(usize::from(minimum));
                assert_eq!(decoder.position(), position);
            }
        }
    }

    // Make trailing appends observable even when the input has no final Decode.
    while model.step(&mut decoder, &wire) {}
    assert!(!model.step(&mut decoder, &wire));
});
