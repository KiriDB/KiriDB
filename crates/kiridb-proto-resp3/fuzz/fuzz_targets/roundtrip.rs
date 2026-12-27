//! Independently encode a generated array, then recover the original binary fields.
#![no_main]

use kiridb_proto_resp3::CommandDecoder;
use kiridb_proto_resp3_fuzz::{Command, check_command, encode};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|command: Command<'_>| {
    let mut wire = Vec::new();
    let range = encode(&mut wire, &command.fields);
    let mut decoder = CommandDecoder::new();
    check_command(&mut decoder, &wire, range, &command.fields);
    assert!(decoder.decode(&wire).unwrap().is_none());
});
