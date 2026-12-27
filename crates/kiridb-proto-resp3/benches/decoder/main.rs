mod fixtures;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use kiridb_proto_resp3::{CommandDecoder, CommandFrame, bench_support};
use std::hint::black_box;

/// Specialize each timed loop so there is no runtime choice between the two searches.
#[inline]
fn next<'input, 'frame, const DIRECT: bool, const MEMCHR: bool>(
    decoder: &'frame mut CommandDecoder,
    input: &'input [u8],
) -> CommandFrame<'input, 'frame> {
    let result = if MEMCHR {
        bench_support::decode_with_search::<DIRECT>(decoder, input, |suffix| {
            memchr::memchr2(b'\r', b'\n', suffix)
        })
    } else if DIRECT {
        decoder.decode(input)
    } else {
        bench_support::decode_scanning(decoder, input)
    };
    result
        .expect("invalid fixture")
        .expect("incomplete fixture")
}

/// Verify all offsets before timing and warm both decoders' reusable storage.
fn check<const DIRECT: bool>(
    input: &[u8],
    scanner: &mut CommandDecoder,
    baseline: &mut CommandDecoder,
) -> u64 {
    let mut commands = 0;
    while scanner.position() < input.len() {
        let actual = next::<DIRECT, false>(scanner, input);
        let expected = next::<DIRECT, true>(baseline, input);
        assert_eq!(actual.wire_range(), expected.wire_range());
        assert_eq!(actual.offsets(), expected.offsets());
        commands += 1;
    }
    assert_eq!(baseline.position(), input.len());
    commands
}

/// Include reset, decimal parsing, CRLF validation and writing every payload range.
fn run<const DIRECT: bool, const MEMCHR: bool>(decoder: &mut CommandDecoder, input: &[u8]) {
    decoder.reset();
    while decoder.position() < input.len() {
        let frame = next::<DIRECT, MEMCHR>(decoder, input);
        black_box(frame.offsets());
    }
}

/// Report commands per second. A known-length bulk value is skipped in constant time.
fn compare<const DIRECT: bool>(c: &mut Criterion, group_name: &str) {
    let mut group = c.benchmark_group(group_name);
    for (name, input) in fixtures::requests() {
        let mut scanner = CommandDecoder::new();
        let mut baseline = CommandDecoder::new();
        let count = check::<DIRECT>(&input, &mut scanner, &mut baseline);
        group.throughput(Throughput::Elements(count));
        group.bench_function(BenchmarkId::new("scanner", name), |b| {
            b.iter(|| run::<DIRECT, false>(&mut scanner, black_box(input.as_slice())))
        });
        group.bench_function(BenchmarkId::new("memchr2", name), |b| {
            b.iter(|| run::<DIRECT, true>(&mut baseline, black_box(input.as_slice())))
        });
    }
    group.finish();
}

/// First use the production one-digit shortcut on both sides. Then force both decoders
/// to find every terminator, including the common four-byte headers in GET and PING.
fn decoder(c: &mut Criterion) {
    compare::<true>(c, "decoder");
    compare::<false>(c, "decoder-search");
}

criterion_group!(benches, decoder);
criterion_main!(benches);
