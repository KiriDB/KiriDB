# Overview

KiriDB is an in-memory database under development in Rust. Its goal is to
support key lookups and vector search in the same store.

Start with [decoding a command](introduction.md) to see how a client request
becomes a set of borrowed byte slices.

## Rust API reference

| Crate | What it covers |
| --- | --- |
| [`kiridb-config`](api/kiridb_config/index.html) | Networking, storage and persistence settings |
| [`kiridb-proto-resp3`](api/kiridb_proto_resp3/index.html) | Command decoding, payload ranges and line scanning |
