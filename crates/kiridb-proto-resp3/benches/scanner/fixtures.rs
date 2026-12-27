//! Inputs are built once, outside the timed loops.

/// Each probe asks for the first CR or LF. Include full blocks, short tails, early matches in a
/// longer buffer, and no-match paths.
pub fn probes() -> Vec<(&'static str, Vec<u8>)> {
    // The length includes CRLF, so CR is always at offset len - 2.
    let line = |len: usize| {
        let mut bytes = vec![b'x'; len - 2];
        bytes.extend_from_slice(b"\r\n");
        bytes
    };

    vec![
        ("header-4", b"$3\r\n".to_vec()),
        ("header-7", b"$1234\r\n".to_vec()),
        ("header-8", b"$12345\r\n".to_vec()),
        ("header-9", b"$123456\r\n".to_vec()),
        ("get-22", b"*2\r\n$3\r\nGET\r\n$3\r\nfoo\r\n".to_vec()),
        // Exercise short tails, overlapping 16-byte windows and a complete AVX2 block.
        ("late-15", line(15)),
        ("late-16", line(16)),
        ("late-31", line(31)),
        ("late-32", line(32)),
        // With 33 bytes CR is in lane 31. At 34 bytes finding CR requires a refill.
        ("split-33", line(33)),
        ("late-34", line(34)),
        ("late-64", line(64)),
        // Exercise long runs of empty blocks ending in a full block or a short tail.
        ("late-4096", line(4096)),
        ("late-4099", line(4099)),
        ("miss-32", vec![b'x'; 32]),
        ("miss-128", vec![b'x'; 128]),
        ("miss-4096", vec![b'x'; 4096]),
    ]
}

/// A valid RESP request or pipeline with predecoded payload sizes.
///
/// A zero skip follows an array header. A bulk skip includes its payload CRLF.
#[derive(Default)]
pub struct Requests {
    /// Wire bytes of the complete input buffer.
    pub input: Vec<u8>,

    /// Bytes to skip after each header terminator.
    pub skips: Vec<usize>,
}

impl Requests {
    /// Append one array of bulk strings, preserving embedded CR and LF.
    fn push(&mut self, args: &[&[u8]]) {
        self.input
            .extend_from_slice(format!("*{}\r\n", args.len()).as_bytes());
        self.skips.push(0);

        for arg in args {
            self.input
                .extend_from_slice(format!("${}\r\n", arg.len()).as_bytes());
            self.input.extend_from_slice(arg);
            self.input.extend_from_slice(b"\r\n");
            self.skips.push(arg.len() + 2);
        }
    }
}

/// Vary delimiter density, payload size, and block alignment across commands.
pub fn requests() -> Vec<(&'static str, Requests)> {
    let mut get = Requests::default();
    get.push(&[b"GET", b"foo"]);

    let mut set = Requests::default();
    set.push(&[b"SET", b"foo", b"a\r\nb\0\xff"]);

    // The four headers and binary key from the scanner cache test fit in exactly 32 bytes.
    let mut exact = Requests::default();
    exact.push(&[b"SET", b"\0\r\n\xff", b"val"]);
    assert_eq!(exact.input.len(), 32);

    let mut large = Requests::default();
    large.push(&[b"SET", b"foo", &vec![b'x'; 4096]]);

    let mut mget = Requests::default();
    let mut args: Vec<&[u8]> = vec![b"MGET"];
    let keys: Vec<_> = (0..64).map(|i| format!("key:{i}")).collect();
    args.extend(keys.iter().map(String::as_bytes));
    mget.push(&args);

    let mut pipeline = Requests::default();
    for _ in 0..128 {
        pipeline.push(&[b"GET", b"foo"]);
    }

    vec![
        ("get", get),
        ("set-binary", set),
        ("set-32", exact),
        ("set-4096", large),
        ("mget-64", mget),
        ("get-x128", pipeline),
    ]
}
