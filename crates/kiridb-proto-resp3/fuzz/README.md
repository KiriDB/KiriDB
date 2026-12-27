# RESP3 parser tests

Run these commands from `crates/kiridb-proto-resp3`. The normal decoder tests
and the two fixture tests are deterministic and work on stable Rust.

```sh
cargo test --locked -p kiridb-proto-resp3
cargo test --locked --manifest-path fuzz/Cargo.toml --lib
```

The reference parser in [tests/support](../tests/support/mod.rs) starts each read
at the last complete command. It checks the decoder's absolute ranges, borrowed
slice addresses, committed position and exact errors. It uses byte iteration and
the standard decimal parser, independently of the scanner.

## Target selection

| Target       | What it checks                                                                                     |
|--------------|----------------------------------------------------------------------------------------------------|
| `decoder`    | Raw bytes, including malformed and incomplete commands, against the reference parser               |
| `fragmented` | Eight variable read boundaries, retries, and a binary ECHO followed by PING                        |
| `pipeline`   | Two complete arrays followed by a partial third array that resumes on the next read                |
| `limits`     | Inclusive limits across two frames and rejection when any one limit is a byte or field too small   |
| `scanner`    | Scalar, SWAR, selected and supported AVX2 searches against byte iteration across appends and jumps |
| `stateful`   | Up to 128 appends, reads, compactions, resets and storage changes checked against a model          |
| `roundtrip`  | Original binary fields recovered after independent RESP encoding                                   |

The generators in [src/lib.rs](src/lib.rs) bound structured commands to 32 fields
and 4 KiB per field. These bounds apply only to test generation. The standalone
Cargo workspace keeps the generators and runner out of the application build.
Its lockfile also records the version of `arbitrary` used to interpret the fixtures.

## CI and local runs

The **CI** workflow runs every registered target on each push to `master`,
including merges. You can also run it manually on `master`. Pull requests
compile and lint the targets and run the deterministic fixture tests.

Each target runs for up to 10,000 iterations or 30 seconds, whichever comes
first. GitHub Actions retains failing inputs for seven days. For a local run,
install the runner once and choose a target from the table.

```sh
rustup toolchain install nightly --profile minimal
cargo +nightly install cargo-fuzz --version 0.13.2 --locked
cargo +nightly fuzz list
cargo +nightly fuzz run pipeline -- -runs=10000 -max_len=4096 -max_total_time=30
```

Only `decoder` takes plain RESP bytes directly. The other targets also consume
control values or generated fields. Inspect a structured fixture with
`cargo +nightly fuzz fmt pipeline fuzz/corpus/pipeline/seed-commands`.
To repeat one input, give its path after the target name.

```sh
cargo +nightly fuzz run pipeline fuzz/corpus/pipeline/seed-commands
```

Keep small representative fixtures under `corpus/<target>/seed-*`. Git ignores
automatically generated entries, build output and local run artifacts. For a
reproducible parser regression, add a focused Rust test beside the affected
component or in [tests/differential.rs](../tests/differential.rs).
