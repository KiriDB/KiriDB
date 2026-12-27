mod backend;
#[cfg(feature = "bench-internals")]
#[doc(hidden)]
pub mod bench_support;
mod error;

pub use error::ScanError;

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
use backend::Avx2;
use backend::{Backend, Block, Mask, Scalar};
use std::ops::Range;

/// Scans one append-only receive buffer, returning absolute byte ranges without CRLF.
///
/// Pass the same buffer on each call. Appending bytes (even if the allocation moves) is fine. Start
/// a new scanner if you remove a prefix or replace existing bytes, since the scanner caches offsets
/// and matches from earlier calls.
///
/// Both operations return `Ok(None)` when more bytes are needed. Append more input and retry the
/// same operation.
///
/// Only a complete field advances [`Self::position`].
///
/// ```
/// use kiridb_proto_resp3::Scanner;
///
/// let input = b"*2\r\n$3\r\nGET\r\n$4\r\na\r\nb\r\n";
/// let mut scanner = Scanner::new();
/// assert_eq!(scanner.next_line(input)?, Some(0..2)); // *2
/// assert_eq!(scanner.next_line(input)?, Some(4..6)); // $3
///
/// let command = scanner.take_bulk(input, 3)?.unwrap();
/// assert_eq!(scanner.next_line(input)?, Some(13..15)); // $4
///
/// let key = scanner.take_bulk(input, 4)?.unwrap();
/// assert_eq!(&input[command], b"GET");
/// assert_eq!(&input[key], b"a\r\nb");
/// assert_eq!(scanner.position(), input.len());
///
/// # Ok::<(), kiridb_proto_resp3::ScanError>(())
/// ```
pub struct Scanner {
    /// Start of the next unconsumed field, even during an incomplete line.
    cursor: usize,

    /// Keeps the selected backend and its cached CR and LF positions together.
    candidates: Selected,
}

impl Scanner {
    /// Starts scanning at byte zero, selecting AVX2 on supported x86 CPUs and scalar elsewhere.
    /// The selected backend stays with this scanner for the lifetime of its buffer.
    #[inline]
    pub fn new() -> Self {
        Self {
            cursor: 0,
            candidates: Selected::detect(),
        }
    }

    /// Number of bytes consumed, including validated terminators.
    #[inline]
    pub fn position(&self) -> usize {
        self.cursor
    }

    /// Reads one line, including its type prefix and excluding the trailing CRLF.
    ///
    /// A bare LF or a CR followed by anything other than LF is an error.
    #[inline]
    pub fn next_line(&mut self, input: &[u8]) -> Result<Option<Range<usize>>, ScanError> {
        let Some(end) = self.candidates.first_from(input, self.cursor) else {
            return Ok(None);
        };
        self.finish(input, end)
    }

    /// Reads exactly `len` payload bytes followed by CRLF. Call this after decoding the bulk length
    /// header. Payload bytes may contain arbitrary CR and LF bytes.
    #[inline]
    pub fn take_bulk(
        &mut self,
        input: &[u8],
        len: usize,
    ) -> Result<Option<Range<usize>>, ScanError> {
        let end = self
            .cursor
            .checked_add(len)
            .ok_or(ScanError::LengthOverflow)?;
        self.finish(input, end)
    }

    /// Validate against the original buffer so CR and LF can straddle two blocks.
    #[inline]
    fn finish(&mut self, input: &[u8], end: usize) -> Result<Option<Range<usize>>, ScanError> {
        let next = end.checked_add(2).ok_or(ScanError::LengthOverflow)?;
        match input.get(end..) {
            Some([b'\r', b'\n', ..]) => {
                let range = self.cursor..end;
                self.cursor = next;
                Ok(Some(range))
            }
            // The payload, the entire trailer, or just the LF is still missing.
            None | Some([] | [b'\r']) => Ok(None),
            Some([b'\r', ..]) => Err(ScanError::InvalidTerminator { offset: end + 1 }),
            Some(_) => Err(ScanError::InvalidTerminator { offset: end }),
        }
    }
}

impl Default for Scanner {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

/// Each variant keeps its native mask and a statically specialized search loop.
enum Selected {
    /// Portable fallback on every architecture.
    Scalar(Candidates<Scalar>),

    /// Only constructed with the token returned by a successful AVX2 feature check.
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    Avx2(Candidates<Avx2>),
}

impl Selected {
    /// Choose once per scanner. A failed feature check never enters AVX2 code.
    #[inline]
    fn detect() -> Self {
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        if let Some(backend) = Avx2::new() {
            return Self::Avx2(Candidates::new(backend));
        }

        Self::Scalar(Candidates::new(Scalar))
    }

    /// Dispatch once for the entire search, including any refills after empty blocks.
    #[inline]
    fn first_from(&mut self, input: &[u8], cursor: usize) -> Option<usize> {
        match self {
            Self::Scalar(cache) => cache.first_from(input, cursor),
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            Self::Avx2(cache) => cache.first_from(input, cursor),
        }
    }
}

/// A forward-only search for the next CR or LF, specialized for each backend.
struct Candidates<B: Backend> {
    /// Classifies new input blocks when the cached mask runs out of matches.
    backend: B,

    /// Absolute offset corresponding to bit (or lane) zero of the cached block.
    base: usize,

    /// Cached block length and remaining matches, with offsets relative to `base`.
    block: Block<B::Mask>,
}

impl<B: Backend> Candidates<B> {
    fn new(backend: B) -> Self {
        // An empty block starts exhausted, so the first lookup uses the normal refill path.
        let block = backend.classify(&[]);
        Self {
            backend,
            base: 0,
            block,
        }
    }

    #[inline(always)]
    fn first_from(&mut self, input: &[u8], cursor: usize) -> Option<usize> {
        // Drop consumed delimiters and any matches inside a skipped payload.
        //
        // A long, unfinished line can leave the cursor behind the cached block.
        self.block
            .mask
            .discard_before(cursor.saturating_sub(self.base));

        loop {
            if let Some(relative) = self.block.mask.first() {
                return Some(self.base + relative);
            }

            // Resume at the end of the classified prefix, or jump directly past a bulk payload if
            // the caller has advanced farther than the cache.
            let next = (self.base + self.block.len).max(cursor);
            if next >= input.len() {
                return None;
            }

            // The backend may skip empty blocks. Rebase its result to the original buffer so
            // both cached matches and the next refill stay correct across appends.
            let (skipped, block) = self.backend.scan_block(&input[next..]);
            self.base = next + skipped;
            self.block = block;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Backend, Block, Candidates, Scalar, ScanError, Scanner, Selected, backend::Swar};
    use std::cell::Cell;
    use std::num::NonZeroUsize;

    #[test]
    fn new_and_default_select_the_supported_backend() {
        for scanner in [Scanner::new(), Scanner::default()] {
            assert_eq!(scanner.position(), 0);
            #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
            if is_x86_feature_detected!("avx2") {
                assert!(matches!(scanner.candidates, Selected::Avx2(_)));
                continue;
            }
            assert!(matches!(scanner.candidates, Selected::Scalar(_)));
        }
    }

    #[test]
    fn runtime_and_portable_searches_agree_across_payload_skips_and_refills() {
        let mut selected = Selected::detect();
        // Exercise the fallback on AVX2 hosts too, without overriding CPU detection.
        let mut scalar = Selected::Scalar(Candidates::new(Scalar));
        let mut swar = Candidates::new(Swar);
        let mut input = b"$4\r\n\0\r\n\xff\r\n+".to_vec();
        input.extend_from_slice(&[b'x'; 4096]);
        let cr = input.len();
        input.extend_from_slice(b"\r\n+OK\r\n");

        // The four-byte payload contains CRLF. The next line starts after its trailer at 10.
        for (cursor, end) in [
            (0, 10),
            (10, 31),
            (10, cr),
            (10, cr + 1),
            (10, input.len()),
            (cr + 2, input.len()),
            (input.len(), input.len()),
        ] {
            let bytes = &input[..end];
            let expected = (cursor..end).find(|&i| matches!(bytes[i], b'\r' | b'\n'));
            assert_eq!(scalar.first_from(bytes, cursor), expected);
            assert_eq!(swar.first_from(bytes, cursor), expected);
            assert_eq!(selected.first_from(bytes, cursor), expected);
        }
    }

    #[test]
    fn reports_absolute_errors_after_a_fragmented_line_on_each_backend() {
        let mut input = vec![b'x'; 319];
        input.extend_from_slice(b"\r\n+bad\r!");
        for candidates in [
            Selected::Scalar(Candidates::new(Scalar)),
            Selected::detect(),
        ] {
            let mut scanner = Scanner {
                cursor: 0,
                candidates,
            };
            assert_eq!(scanner.next_line(&input[..320]), Ok(None));
            assert_eq!(scanner.position(), 0);
            assert_eq!(scanner.next_line(&input), Ok(Some(0..319)));
            assert_eq!(
                scanner.next_line(&input),
                Err(ScanError::InvalidTerminator { offset: 326 })
            );
            assert_eq!(scanner.position(), 321);
        }
    }

    #[test]
    fn returns_absolute_ranges_for_empty_and_multiblock_lines() {
        let input = b"\r\n+0123456789abcdef\r\n:42\r\n";
        let mut scanner = Scanner::new();

        assert_eq!(scanner.next_line(input), Ok(Some(0..0)));
        assert_eq!(scanner.next_line(input), Ok(Some(2..19)));
        assert_eq!(scanner.next_line(input), Ok(Some(21..24)));
        assert_eq!(scanner.next_line(input), Ok(None));
        assert_eq!(scanner.position(), input.len());
    }

    #[test]
    fn resumes_a_line_at_every_input_split_including_between_cr_and_lf() {
        // The CR is the last byte of the second scalar block.
        let input = b"+0123456789abcd\r\n+OK\r\n";
        for split in 0..=16 {
            let mut scanner = Scanner::new();
            assert_eq!(scanner.next_line(&input[..split]), Ok(None));
            assert_eq!(scanner.position(), 0);
            assert_eq!(scanner.next_line(input), Ok(Some(0..15)));
            assert_eq!(scanner.next_line(input), Ok(Some(17..20)));
        }
    }

    #[test]
    fn rejects_the_first_malformed_terminator_without_consuming_the_line() {
        for (input, offset) in [(b"+x\r\na\nX\r\n", 5), (b"+x\r\na\rX\r\n", 6)] {
            let mut scanner = Scanner::new();
            assert_eq!(scanner.next_line(input), Ok(Some(0..2)));
            assert_eq!(
                scanner.next_line(input),
                Err(ScanError::InvalidTerminator { offset })
            );
            assert_eq!(scanner.position(), 4);
        }
    }

    #[test]
    fn preserves_binary_arguments_and_the_next_pipelined_command() {
        let input = b"*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$4\r\n\0\r\n\xff\r\n*1\r\n$4\r\nPING\r\n";
        let mut scanner = Scanner::new();

        assert_eq!(scanner.next_line(input), Ok(Some(0..2)));

        for (header, payload) in [(4..6, 8..11), (13..15, 17..18), (20..22, 24..28)] {
            assert_eq!(scanner.next_line(input), Ok(Some(header)));
            assert_eq!(scanner.take_bulk(input, payload.len()), Ok(Some(payload)));
        }

        assert_eq!(scanner.position(), 30);
        assert_eq!(scanner.next_line(input), Ok(Some(30..32)));
        assert_eq!(scanner.next_line(input), Ok(Some(34..36)));
        assert_eq!(scanner.take_bulk(input, 4), Ok(Some(38..42)));
        assert_eq!(scanner.position(), input.len());
    }

    #[test]
    fn skips_cached_payload_matches_and_accepts_empty_bulk_strings() {
        let input = b"$2\r\n\r\n\r\n$0\r\n\r\n+ok\r\n";
        let mut scanner = Scanner::new();

        assert_eq!(scanner.next_line(input), Ok(Some(0..2)));
        assert_eq!(scanner.take_bulk(input, 2), Ok(Some(4..6)));
        assert_eq!(scanner.next_line(input), Ok(Some(8..10)));
        assert_eq!(scanner.take_bulk(input, 0), Ok(Some(12..12)));
        assert_eq!(scanner.next_line(input), Ok(Some(14..17)));
    }

    #[test]
    fn bulk_waits_for_both_payload_and_terminator() {
        let input = b"$3\r\nabc\r\n";
        let mut scanner = Scanner::new();
        assert_eq!(scanner.next_line(&input[..4]), Ok(Some(0..2)));

        for end in 4..input.len() {
            assert_eq!(scanner.take_bulk(&input[..end], 3), Ok(None));
            assert_eq!(scanner.position(), 4);
        }

        assert_eq!(scanner.take_bulk(input, 3), Ok(Some(4..7)));
    }

    #[test]
    fn bulk_rejects_invalid_trailers_and_overflow() {
        for (input, offset) in [(&b"abc!"[..], 3), (&b"abc\r!"[..], 4)] {
            let mut scanner = Scanner::new();
            assert_eq!(
                scanner.take_bulk(input, 3),
                Err(ScanError::InvalidTerminator { offset })
            );
            assert_eq!(scanner.position(), 0);
        }

        let mut scanner = Scanner::new();
        let input = b"$3\r\n";
        assert_eq!(scanner.next_line(input), Ok(Some(0..2)));

        // Overflow either the payload end or the two bytes following it.
        for len in [usize::MAX, usize::MAX - 4] {
            assert_eq!(
                scanner.take_bulk(input, len),
                Err(ScanError::LengthOverflow)
            );
            assert_eq!(scanner.position(), 4);
        }
    }

    /// Track logical bytes classified so redundant work is visible even when offsets are correct.
    struct CountingBackend<B> {
        /// The real backend supplies the mask and block length.
        inner: B,
        /// Total input bytes skipped or classified, excluding padding.
        bytes: Cell<usize>,
    }

    impl<B: Backend> Backend for CountingBackend<B> {
        type Mask = B::Mask;

        fn classify(&self, input: &[u8]) -> Block<Self::Mask> {
            let block = self.inner.classify(input);
            self.bytes.set(self.bytes.get() + block.len);
            block
        }

        fn scan_block(&self, input: &[u8]) -> (usize, Block<Self::Mask>) {
            // Exercise the wrapped backend's optimized search and count only logical progress.
            let (skipped, block) = self.inner.scan_block(input);
            self.bytes.set(self.bytes.get() + skipped + block.len);
            (skipped, block)
        }

        fn width(&self) -> NonZeroUsize {
            self.inner.width()
        }
    }

    /// Create a fresh cache and byte counter for one append-only buffer.
    fn counted<B: Backend>(inner: B) -> Candidates<CountingBackend<B>> {
        Candidates::new(CountingBackend {
            inner,
            bytes: Cell::new(0),
        })
    }

    #[test]
    fn reuses_a_block_and_jumps_over_unclassified_payload_bytes() {
        let input = b"*1\r\n$9\r\n123456789\r\n+OK\r\n";
        let mut candidates = counted(Scalar);
        assert_eq!(candidates.first_from(input, 0), Some(2));
        assert_eq!(candidates.first_from(input, 4), Some(6));
        assert_eq!(candidates.backend.bytes.get(), 8);

        assert_eq!(candidates.first_from(input, 19), Some(22));
        assert_eq!(candidates.backend.bytes.get(), 8 + 5);
    }

    #[test]
    fn growing_an_unfinished_line_classifies_each_byte_once() {
        let input = b"+a line split across many reads\r";
        let mut candidates = counted(Scalar);

        for end in 0..input.len() {
            assert_eq!(candidates.first_from(&input[..end], 0), None);
        }

        assert_eq!(candidates.first_from(input, 0), Some(input.len() - 1));
        assert_eq!(candidates.backend.bytes.get(), input.len());
    }

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    mod avx2 {
        use super::{Candidates, counted};
        use crate::scanner::backend::Avx2;

        #[test]
        fn retains_a_cr_at_byte_31_until_the_caller_advances() {
            let Some(backend) = Avx2::new() else { return };
            let mut cache = Candidates::new(backend);
            let mut input = [b'x'; 38];
            input[0] = b'+';
            input[31..].copy_from_slice(b"\r\n+OK\r\n");

            // The first read ends on CR. The caller still needs LF to complete the line.
            assert_eq!(cache.first_from(&input[..32], 0), Some(31));
            assert_eq!(cache.first_from(&input, 0), Some(31));

            // Once CRLF is validated, the next line starts at 33. Its CR is at 33 + 3.
            assert_eq!(cache.first_from(&input, 33), Some(36));
            assert_eq!(cache.first_from(&input, 38), None);
        }

        #[test]
        fn reuses_one_block_for_four_headers_and_skips_a_binary_key() {
            let Some(backend) = Avx2::new() else { return };
            let mut cache = counted(backend);
            let input = b"*3\r\n$3\r\nSET\r\n$4\r\n\0\r\n\xff\r\n$3\r\nval\r\n";
            assert_eq!(input.len(), 32);

            // The key occupies 17..21. Its embedded CRLF at 18..20 is data.
            // After the key trailer at 21..23, the next header starts at 23.
            for (cursor, cr) in [(0, 2), (4, 6), (13, 15), (23, 25)] {
                assert_eq!(cache.first_from(input, cursor), Some(cr), "cursor {cursor}");
                assert_eq!(cache.backend.bytes.get(), 32);
            }
            assert_eq!(cache.first_from(input, input.len()), None);
        }

        #[test]
        fn jumps_over_the_uncached_part_of_a_bulk_payload() {
            let Some(backend) = Avx2::new() else { return };
            let mut cache = counted(backend);
            let mut input = b"$64\r\n".to_vec();
            input.extend_from_slice(&b"\0\r\n\xff".repeat(16));
            input.extend_from_slice(b"\r\n+OK\r\n");

            assert_eq!(cache.first_from(&input, 0), Some(3));
            assert_eq!(cache.backend.bytes.get(), 32);

            // Five header bytes, 64 payload bytes and two trailer bytes put +OK at 71.
            // Only the five bytes of that line should require another classification.
            assert_eq!(cache.first_from(&input, 71), Some(74));
            assert_eq!(cache.backend.bytes.get(), 32 + 5);
        }

        #[test]
        fn resumes_fragmented_input_without_reclassifying_the_prefix() {
            let Some(backend) = Avx2::new() else { return };
            let mut cache = counted(backend);
            let mut input = [b'x'; 66];
            input[0] = b'+';
            input[64..].copy_from_slice(b"\r\n");

            // Keep the line cursor at zero. Repeating 32 simulates a retry without new data.
            for end in [0, 32, 32, 35, 47, 63, 64] {
                assert_eq!(cache.first_from(&input[..end], 0), None, "end {end}");
                assert_eq!(cache.backend.bytes.get(), end);
            }

            // The cached CR is still the first candidate when LF arrives.
            assert_eq!(cache.first_from(&input[..65], 0), Some(64));
            assert_eq!(cache.first_from(&input, 0), Some(64));
            assert_eq!(cache.backend.bytes.get(), 65);
        }

        #[test]
        fn resumes_after_a_long_miss_and_reuses_the_first_matching_block() {
            let Some(backend) = Avx2::new() else { return };
            let mut cache = counted(backend);
            let mut input = vec![b'x'; 4099];

            // Retrying the same partial line must not search the empty prefix again.
            for _ in 0..2 {
                assert_eq!(cache.first_from(&input, 0), None);
                assert_eq!(cache.backend.bytes.get(), input.len());
            }

            // A second run of empty blocks ends in a short tail containing both headers.
            input.extend_from_slice(&[b'x'; 256]);
            let cr = input.len();
            input.extend_from_slice(b"\r\n+OK\r\n");
            assert_eq!(cache.first_from(&input, 0), Some(cr));
            assert_eq!(cache.backend.bytes.get(), input.len());
            assert_eq!(cache.first_from(&input, cr + 2), Some(cr + 5));
            assert_eq!(cache.backend.bytes.get(), input.len());
        }

        #[test]
        fn resumes_a_pipelined_array_header_across_a_block_boundary() {
            let Some(backend) = Avx2::new() else { return };
            let mut cache = Candidates::new(backend);
            let input = b"*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$4\r\n\0\r\n\xff\r\n*1\r\n$4\r\nPING\r\n";

            // The first read contains SET and only the two bytes "*1" of the next header.
            for (cursor, cr) in [(0, 2), (4, 6), (13, 15), (20, 22)] {
                assert_eq!(cache.first_from(&input[..32], cursor), Some(cr));
            }
            assert_eq!(cache.first_from(&input[..32], 30), None);

            // Continue from the same array header after more bytes arrive.
            assert_eq!(cache.first_from(input, 30), Some(32));
            assert_eq!(cache.first_from(input, 34), Some(36));
            assert_eq!(cache.first_from(input, input.len()), None);
        }
    }
}
