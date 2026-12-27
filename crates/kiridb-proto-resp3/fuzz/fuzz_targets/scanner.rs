//! Compare each available backend with byte iteration over the same growing input.
#![no_main]

use kiridb_proto_resp3::bench_support;
use libfuzzer_sys::fuzz_target;

/// Reuse each backend's cache across retries, appends and jumps past binary payloads.
fn check(
    mut find: impl FnMut(&[u8], usize) -> Option<usize>,
    bytes: &[u8],
    split: usize,
    skip: usize,
) {
    let mut cursor = 0;
    for input in [&bytes[..split], bytes] {
        loop {
            let expected = input[cursor..]
                .iter()
                .position(|&b| b == b'\r' || b == b'\n')
                .map(|i| cursor + i);
            assert_eq!(find(input, cursor), expected);
            assert_eq!(find(input, cursor), expected);
            let Some(offset) = expected else { break };
            cursor = (offset + 1 + skip).min(input.len());
        }
    }
}

fuzz_target!(|case: (u16, u8, &[u8])| {
    let (cut, jump, bytes) = case;
    let split = usize::from(cut) % (bytes.len() + 1);
    // Walk every candidate once and also try skipping potential cached matches.
    for skip in [0, usize::from(jump)] {
        check(bench_support::scalar(), bytes, split, skip);
        check(bench_support::swar(), bytes, split, skip);
        check(bench_support::selected(), bytes, split, skip);

        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        if let Some(factory) = bench_support::Avx2Factory::detect() {
            check(factory.searcher(), bytes, split, skip);
        }
    }
});
