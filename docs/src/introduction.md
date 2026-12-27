# Introduction to KiriDB

The RESP3 decoder reads a command name and its arguments from an array of
bulk strings. A client can send several commands in one buffer or split a
single command across reads.

For example, this request asks for the key `foo`. The first read ends partway
through the key. The second call passes the entire buffer, including the bytes
already received.

```rust
# extern crate kiridb_proto_resp3;
use kiridb_proto_resp3::CommandDecoder;

let mut decoder = CommandDecoder::new();
let input = b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n";

assert!(decoder.decode(&input[..18]).unwrap().is_none());
let frame = decoder.decode(input).unwrap().unwrap();
assert_eq!(frame.command(), b"GET");
assert_eq!(frame.argument(0).unwrap(), b"foo");
assert_eq!(frame.offsets(), [8..11, 17..20]);
```

The ranges point into the original buffer. Keep that buffer available while
using the borrowed slices. See the [command decoder](api/kiridb_proto_resp3/struct.CommandDecoder.html)
for details on buffer reuse and partial reads.
