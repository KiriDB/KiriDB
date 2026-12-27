//! Decode adjacent commands, then resume a truncated final command in the same buffer.
#![no_main]

use kiridb_proto_resp3::CommandDecoder;
use kiridb_proto_resp3_fuzz::{Pipeline, check_command, encode};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|case: Pipeline<'_>| {
    let (cut, first, second, last) = case;
    let mut wire = Vec::new();
    let a = encode(&mut wire, &first.fields);
    let b = encode(&mut wire, &second.fields);
    let c = encode(&mut wire, &last.fields);
    let prefix = &wire[..c.start + usize::from(cut) % c.len()];

    let mut decoder = CommandDecoder::new();
    check_command(&mut decoder, prefix, a, &first.fields);
    check_command(&mut decoder, prefix, b, &second.fields);
    assert!(decoder.decode(prefix).unwrap().is_none());
    assert_eq!(decoder.position(), c.start);
    check_command(&mut decoder, &wire, c, &last.fields);
    assert!(decoder.decode(&wire).unwrap().is_none());
});
