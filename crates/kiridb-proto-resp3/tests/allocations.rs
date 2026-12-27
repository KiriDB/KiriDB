//! Count allocator calls in this integration test binary only. Thread-local counters exclude
//! allocations made by the test runner on other threads.

use kiridb_proto_resp3::CommandDecoder;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counts {
    /// Fresh allocations, including zeroed allocations.
    alloc: usize,
    /// Changes to existing allocations.
    realloc: usize,
    /// Released allocations.
    dealloc: usize,
}

thread_local! {
    // Const initialization and a Copy value avoid allocating inside the allocator.
    static COUNTS: Cell<Counts> = const { Cell::new(Counts { alloc: 0, realloc: 0, dealloc: 0 }) };
}

struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

// SAFETY: Every operation forwards its original pointer, layout and size to System.
//
// Counter updates use no allocation, locks or formatting.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNTS.update(|c| Counts {
            alloc: c.alloc.wrapping_add(1),
            ..c
        });

        // SAFETY: The caller provides a valid allocation layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        COUNTS.update(|c| Counts {
            dealloc: c.dealloc.wrapping_add(1),
            ..c
        });

        // SAFETY: The pointer was allocated through System with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        COUNTS.update(|c| Counts {
            alloc: c.alloc.wrapping_add(1),
            ..c
        });

        // SAFETY: The caller provides a valid allocation layout.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        COUNTS.update(|c| Counts {
            realloc: c.realloc.wrapping_add(1),
            ..c
        });

        // SAFETY: The pointer was allocated through System with this layout.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

/// Include reset, all frames in the pipeline and iteration over every payload.
fn consume(decoder: &mut CommandDecoder, input: &[u8]) {
    decoder.reset();
    while let Some(frame) = decoder.decode(input).unwrap() {
        black_box(frame.command());
        for argument in frame.arguments() {
            black_box(argument);
        }
    }
    assert_eq!(decoder.position(), input.len());
}

#[test]
fn warmed_decoder_performs_no_heap_operations() {
    let get = b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n";
    let set = b"*3\r\n$3\r\nSET\r\n$3\r\nfoo\r\n$4\r\na\r\nb\r\n";
    let pipeline = get.repeat(128);
    let mut mget = b"*65\r\n$4\r\nMGET\r\n".to_vec();
    mget.extend_from_slice(&b"$1\r\nk\r\n".repeat(64));

    for (name, input) in [
        ("GET", get.as_slice()),
        ("SET", set.as_slice()),
        ("GET x128", &pipeline),
        ("MGET 64", &mget),
    ] {
        let mut decoder = CommandDecoder::new();
        consume(&mut decoder, input);
        COUNTS.set(Counts::default());
        for _ in 0..100 {
            consume(&mut decoder, black_box(input));
        }

        let counts = COUNTS.get();
        println!("{name} x100: {counts:?}");
        assert_eq!(counts, Counts::default());
    }
}
