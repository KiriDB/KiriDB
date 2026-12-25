# `kiridb-proto-resp3`

The goal of this crate is to provide a *__really fast__* RESP3 parser implementation that leverages SIMD and smart
zero-copy access to avoid copies and clones of the underlying data buffers.

This way, leveraging Rust's safety we built a very efficient parser. Although not tested against the official C Redis
command parser in isolation, we benchmark against the `redis-protocol` and `resp-rs` libraries.
