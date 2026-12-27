mod fixtures;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use kiridb_proto_resp3::bench_support::Avx2Factory;
use kiridb_proto_resp3::bench_support::{scalar, swar};
use std::hint::black_box;

/// Convert memchr2's suffix-relative result to an absolute offset.
fn baseline(input: &[u8], cursor: usize) -> Option<usize> {
    memchr::memchr2(b'\r', b'\n', &input[cursor..]).map(|relative| cursor + relative)
}

/// Independent byte-by-byte reference used only before timing.
fn reference(input: &[u8], cursor: usize) -> Option<usize> {
    input[cursor..]
        .iter()
        .position(|&byte| matches!(byte, b'\r' | b'\n'))
        .map(|relative| cursor + relative)
}

/// Measure one search with a fresh classification cache.
fn first(c: &mut Criterion) {
    let mut group = c.benchmark_group("first");
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    let avx2 = Avx2Factory::detect();

    for (name, data) in fixtures::probes() {
        let input = data.as_slice();

        let expected = reference(input, 0);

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

        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        if let Some(factory) = &avx2 {
            assert_eq!(factory.searcher()(input, 0), expected);
            group.bench_function(BenchmarkId::new("avx2", name), |b| {
                // A cache shared across iterations would turn this into a cached lookup.
                b.iter(|| factory.searcher()(black_box(input), 0))
            });
        }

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

/// Check every absolute header offset with a fresh searcher before timing.
fn check_headers(
    input: &[u8],
    skips: &[usize],
    mut find: impl FnMut(&[u8], usize) -> Option<usize>,
) {
    let end = walk(input, skips, |bytes, cursor| {
        let found = find(bytes, cursor);
        assert_eq!(found, reference(bytes, cursor), "header at byte {cursor}");
        found
    });
    assert_eq!(end, input.len());
}

/// One cache per buffer. Reuse it for every header in that buffer.
fn headers(c: &mut Criterion) {
    let mut group = c.benchmark_group("headers");
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    let avx2 = Avx2Factory::detect();

    for (name, requests) in fixtures::requests() {
        let input = requests.input.as_slice();
        let skips = requests.skips.as_slice();
        check_headers(input, skips, scalar());
        check_headers(input, skips, swar());
        check_headers(input, skips, baseline);

        // Count headers rather than bytes, as a large payload is skipped.
        group.throughput(Throughput::Elements(skips.len() as u64));
        group.bench_function(BenchmarkId::new("scalar", name), |b| {
            b.iter(|| walk(black_box(input), black_box(skips), scalar()))
        });
        group.bench_function(BenchmarkId::new("swar", name), |b| {
            b.iter(|| walk(black_box(input), black_box(skips), swar()))
        });
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        if let Some(factory) = &avx2 {
            check_headers(input, skips, factory.searcher());
            group.bench_function(BenchmarkId::new("avx2", name), |b| {
                // Reuse the cache for every header within this single walk.
                b.iter(|| walk(black_box(input), black_box(skips), factory.searcher()))
            });
        }
        group.bench_function(BenchmarkId::new("memchr2", name), |b| {
            b.iter(|| walk(black_box(input), black_box(skips), baseline))
        });
    }

    group.finish();
}

criterion_group!(benches, first, headers);
criterion_main!(benches);
