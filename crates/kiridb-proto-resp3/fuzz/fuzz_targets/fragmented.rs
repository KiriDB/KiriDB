//! Vary read boundaries independently of the wire bytes. Equal cuts retry the same prefix.
#![no_main]

use kiridb_proto_resp3_fuzz::{encode, support};
use libfuzzer_sys::fuzz_target;

/// Map the same eight controls into each buffer, including its empty and full prefixes.
fn check_reads(wire: &[u8], cuts: [u16; 8]) {
    let mut splits = cuts.map(|cut| usize::from(cut) % (wire.len() + 1));
    splits.sort_unstable();
    support::check(wire, &splits);
}

fuzz_target!(|case: ([u16; 8], &[u8])| {
    let (cuts, bytes) = case;
    check_reads(bytes, cuts);

    // Even garbage at byte zero can exercise payload skips, a split trailer and a
    // following command when placed inside a correctly framed bulk string.
    let mut wire = Vec::new();
    let echo = encode(&mut wire, &[b"ECHO", bytes]);
    encode(&mut wire, &[b"PING"]);
    check_reads(&wire, cuts);
    support::check(&wire, &[echo.end - 2 - bytes.len() / 2, echo.end - 1]);
});
