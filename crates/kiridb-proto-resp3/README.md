# `kiridb-proto-resp3`

Incremental, zero-copy framing for RESP3 command requests. [`CommandDecoder`] accepts
nonempty arrays of fixed-length bulk strings. Command names, keys and values are binary
slices of the original input. The caller decides which arguments are keys and validates
command names and arity. Nested arrays, nulls, streamed values and inline commands are
outside this request format.

## Decoding a pipeline

Use one decoder per append-only receive buffer. Each successful call returns one
[`CommandFrame`]. A partial read returns `Ok(None)` and retains the current field's progress.

```rust
use kiridb_proto_resp3::CommandDecoder;

let mut decoder = CommandDecoder::new();
let input = b"*2\r\n$3\r\nGET\r\n$4\r\na\r\nb\r\n*1\r\n$4\r\nPING\r\n";

// The first read ends inside the key. Retry using the entire buffer.
assert!(decoder.decode(&input[..19])?.is_none());
assert_eq!(decoder.position(), 0);

let get = decoder.decode(input) ?.unwrap();
assert_eq!(get.command(), b"GET");
assert_eq!(get.offsets(), [8..11, 17..21]);
let key = get.argument(0).unwrap();

// Offsets are reused on the next decode. The key borrows only the original input.
let ping = decoder.decode(input) ?.unwrap();
assert_eq!(ping.command(), b"PING");
assert_eq!(ping.wire_range(), 23..37);
assert_eq!(key, b"a\r\nb");
assert!(decoder.decode(input)?.is_none());
# Ok::<(), kiridb_proto_resp3::DecodeError>(())
```

Append bytes without changing the existing prefix. Once all frame and payload borrows
are finished, you can remove exactly `decoder.position()` bytes and call `decoder.reset()`.
Keep any unfinished command in the buffer. Resetting causes that suffix to be parsed
again from byte zero. On a protocol error, discard the malformed stream before resetting.
An incomplete frame at end of stream is a truncated request.

## Storage and limits

The decoder owns one reusable vector of absolute payload ranges. It grows as fields arrive.
Use `CommandDecoder::with_storage(Vec::with_capacity(16), limits)` to reserve space for 16
fields, including the command name. `reset()` keeps the allocation. Call `shrink_to()` when
idle to release excess capacity after an unusually large request.

[`DecodeLimits`] bounds the header length, field count, individual payload bytes and total
encoded bytes per command. The defaults allow 32-byte headers excluding CRLF, 65,536 fields
and 32,000,000 bytes per payload and per command. Bound the entire receive buffer separately.
Lengths are unsigned ASCII digits. Leading zeros are accepted.

For lower-level line scanning and bulk extraction, use [`Scanner`].

## Verification

Run the following from the workspace root. Both decoder benchmark groups use warmed offset
storage and complete wire buffers. The `decoder` group handles a one-digit length directly
on both sides. GET and PING therefore require no delimiter search. The `decoder-search`
group forces the scanner and `memchr2` to search every header. Both groups include reset,
decimal parsing, trailer checks and offset storage.

```sh
cargo test -p kiridb-proto-resp3
cargo test -p kiridb-proto-resp3 --release --test allocations -- --nocapture
cargo bench -p kiridb-proto-resp3 --features bench-internals --bench decoder
```

The differential tests use an independent byte-by-byte parser. They check absolute
offsets, zero-copy slices, error locations and retries across fragmented reads.
See the [parser test guide](https://github.com/KiriDB/KiriDB/blob/master/crates/kiridb-proto-resp3/fuzz/README.md) for
the deterministic fixtures and
seven optional `cargo-fuzz` targets.
