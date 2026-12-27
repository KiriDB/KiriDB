//! Wire buffers only. Unlike the scanner benchmarks, these provide no predecoded lengths.

/// Encode one array outside the timed loop, preserving arbitrary binary arguments.
fn array(fields: &[&[u8]]) -> Vec<u8> {
    let mut bytes = format!("*{}\r\n", fields.len()).into_bytes();
    for field in fields {
        bytes.extend_from_slice(format!("${}\r\n", field.len()).as_bytes());
        bytes.extend_from_slice(field);
        bytes.extend_from_slice(b"\r\n");
    }
    bytes
}

/// Exercise short commands, binary payloads, large skips, many fields and pipelining.
pub fn requests() -> Vec<(&'static str, Vec<u8>)> {
    let get = array(&[b"GET", b"foo"]);
    let keys: Vec<_> = (0..64).map(|i| format!("key:{i}")).collect();
    let mut fields: Vec<&[u8]> = vec![b"MGET"];
    fields.extend(keys.iter().map(String::as_bytes));
    // Every key in this version has a multi-digit length and requires a header search.
    let long_keys: Vec<_> = (0..64).map(|i| format!("cache:record:{i}")).collect();
    let mut long_fields: Vec<&[u8]> = vec![b"MGET"];
    long_fields.extend(long_keys.iter().map(String::as_bytes));
    vec![
        ("ping", array(&[b"PING"])),
        ("get", get.clone()),
        ("set-binary", array(&[b"SET", b"foo", b"a\r\nb\0\xff"])),
        ("set-4096", array(&[b"SET", b"foo", &[b'x'; 4096]])),
        ("set-1mib", array(&[b"SET", b"foo", &vec![b'x'; 1 << 20]])),
        ("mget-64", array(&fields)),
        ("mget-long-64", array(&long_fields)),
        ("get-x128", get.repeat(128)),
    ]
}
