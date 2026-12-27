//! Exercise each inclusive limit independently, with all other limits exactly met.
#![no_main]

use kiridb_proto_resp3::{CommandDecoder, DecodeError, DecodeLimits};
use kiridb_proto_resp3_fuzz::{MAX_FIELDS, MAX_PAYLOAD, check_command, encode};
use libfuzzer_sys::fuzz_target;

/// A rejection must leave the first command uncommitted and persist until reset.
fn reject(wire: &[u8], limits: DecodeLimits, expected: DecodeError) {
    let mut decoder = CommandDecoder::with_limits(limits);
    for _ in 0..2 {
        assert_eq!(decoder.decode(wire).unwrap_err(), expected);
        assert_eq!(decoder.position(), 0);
        // Every oversized declaration in this fixture precedes the first payload.
        assert_eq!(decoder.capacity(), 0);
    }
}

fuzz_target!(|case: (u8, &[u8])| {
    let (count, bytes) = case;
    let count = usize::from(count % MAX_FIELDS) + 1;
    let payload = &bytes[..bytes.len().min(MAX_PAYLOAD)];

    // Put the longest payload first. Every remaining field is exactly six wire bytes,
    // so even a one-byte budget shortfall is knowable before storing any offsets.
    let mut fields = vec![&[][..]; count];
    fields[0] = payload;
    let mut wire = Vec::new();
    let first = encode(&mut wire, &fields);
    let array_header = 1 + count.to_string().len();
    let bulk_header = 1 + payload.len().to_string().len();
    let bulk_start = array_header + 2;
    let limits = DecodeLimits {
        max_fields: count,
        max_bulk_len: payload.len(),
        max_header_len: array_header.max(bulk_header),
        max_command_len: first.len(),
    };

    let mut decoder = CommandDecoder::with_limits(limits);
    let second = encode(&mut wire, &fields);
    check_command(&mut decoder, &wire, first, &fields);
    check_command(&mut decoder, &wire, second, &fields);

    reject(
        &wire,
        DecodeLimits {
            max_fields: count - 1,
            ..limits
        },
        DecodeError::TooManyFields { offset: 0 },
    );
    reject(
        &wire,
        DecodeLimits {
            max_header_len: limits.max_header_len - 1,
            ..limits
        },
        DecodeError::HeaderTooLong {
            offset: if array_header >= bulk_header {
                0
            } else {
                bulk_start
            },
        },
    );
    reject(
        &wire,
        DecodeLimits {
            max_command_len: limits.max_command_len - 1,
            ..limits
        },
        DecodeError::CommandTooLarge { offset: 0 },
    );
    if !payload.is_empty() {
        reject(
            &wire,
            DecodeLimits {
                max_bulk_len: payload.len() - 1,
                ..limits
            },
            DecodeError::BulkTooLarge { offset: bulk_start },
        );
    }
});
