mod fixtures;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use kiridb_proto_resp3::bench_support::{scalar, swar};
use std::hint::black_box;

/// Convert memchr2's suffix-relative result to an absolute offset.
fn baseline(input: &[u8], cursor: usize) -> Option<usize> {
    memchr::memchr2(b'\r', b'\n', &input[cursor..]).map(|relative| cursor + relative)
}

/// Measure one search with a fresh classification cache.
fn first(c: &mut Criterion) {
    let mut group = c.benchmark_group("first");

    for (name, data) in fixtures::probes() {
        let input = data.as_slice();

        let expected = input.iter().position(|&b| matches!(b, b'\r' | b'\n'));

        // Validate correctness before entering the timed loops.
        assert_eq!(scalar()(input, 0), expected);
        assert_eq!(swar()(input, 0), expected);
        assert_eq!(baseline(input, 0), expected);

        group.bench_function(BenchmarkId::new("scalar", name), |b| {
            b.iter(|| scalar()(black_box(input), 0))
        });

        group.bench_function(BenchmarkId::new("swar", name), |b| {
            b.iter(|| swar()(black_box(input), 0))
        });

        group.bench_function(BenchmarkId::new("memchr2", name), |b| {
            b.iter(|| baseline(black_box(input), 0))
        });
    }

    group.finish();
}

/// Search every header and jump over known payload lengths.
///
/// Payload lengths are prepared before benchmarking so that
/// decimal parsing does not influence the measurements.
fn walk(
    input: &[u8],
    skips: &[usize],
    mut find: impl FnMut(&[u8], usize) -> Option<usize>,
) -> usize {
    let mut cursor = 0;

    for &skip in skips {
        let end = find(input, cursor).expect("missing header delimiter");

        assert!(input[end..].starts_with(b"\r\n"));

        cursor = end + 2 + skip;
    }

    cursor
}

/// One cache per buffer. Reuse it for every header in that buffer.
fn headers(c: &mut Criterion) {
    let mut group = c.benchmark_group("headers");

    for (name, requests) in fixtures::requests() {
        let input = requests.input.as_slice();
        let skips = requests.skips.as_slice();
        assert_eq!(walk(input, skips, scalar()), input.len());
        assert_eq!(walk(input, skips, swar()), input.len());
        assert_eq!(walk(input, skips, baseline), input.len());

        // Count headers rather than bytes, as a large payload is skipped.
        group.throughput(Throughput::Elements(skips.len() as u64));
        group.bench_function(BenchmarkId::new("scalar", name), |b| {
            b.iter(|| walk(black_box(input), black_box(skips), scalar()))
        });
        group.bench_function(BenchmarkId::new("swar", name), |b| {
            b.iter(|| walk(black_box(input), black_box(skips), swar()))
        });
        group.bench_function(BenchmarkId::new("memchr2", name), |b| {
            b.iter(|| walk(black_box(input), black_box(skips), baseline))
        });
    }

    group.finish();
}

criterion_group!(benches, first, headers);
criterion_main!(benches);
