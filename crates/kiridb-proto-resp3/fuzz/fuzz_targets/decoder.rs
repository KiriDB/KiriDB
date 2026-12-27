//! Feed raw, possibly malformed requests to the decoder and the independent parser.
#![no_main]

use kiridb_proto_resp3_fuzz::support;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &[u8]| {
    support::check(input, &[]);
});
