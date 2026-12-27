//! Reproducible differential tests, including structured mutations of binary requests.
mod support;

#[test]
fn every_byte_mutation_of_a_small_pipeline_matches_the_reference() {
    let mut wire = b"*2\r\n$3\r\nGET\r\n$4\r\na\r\nb\r\n*1\r\n$4\r\nPING\r\n".to_vec();
    for i in 0..wire.len() {
        let original = wire[i];
        for byte in 0..=u8::MAX {
            wire[i] = byte;
            support::check(&wire, &[i, i + 1]);
        }
        wire[i] = original;
    }
}

#[test]
fn binary_payloads_at_block_boundaries_match_the_reference() {
    let mut wire = Vec::new();
    for len in [
        0, 1, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65, 127, 128, 129, 4096,
    ] {
        wire.extend_from_slice(format!("*2\r\n$4\r\nECHO\r\n${len}\r\n").as_bytes());
        wire.extend((0..len).map(|i| i as u8));
        wire.extend_from_slice(b"\r\n");
    }
    for step in [1, 7, 32, 127, wire.len()] {
        let splits: Vec<_> = (0..wire.len()).step_by(step).collect();
        support::check(&wire, &splits);
    }
}
