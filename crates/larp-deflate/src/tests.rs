//! The crate's tests, run on the host: the crate is pure Rust plus a C library
//! `build.rs` compiles, so nothing here needs the title, a device or a stream
//! from disk. What they hold is the contract the storage's `inflate` phase
//! relies on — the two inflaters agree byte for byte, bad input is an error and
//! never a panic or a silent success, and the output buffer's size is the one
//! the stream has to fit.

use crate::{Decompressor, Error};

/// The sizes both inflaters are compared at: nothing, one byte, a few KB and a
/// whole MiB.
const SIZES: [usize; 4] = [0, 1, 4 << 10, 1 << 20];

/// Deterministic bytes with enough repetition that deflate has real work: every
/// fourth byte is the same, the rest is a rolling word, so a stream holds both
/// matches and literal runs as a title's chunk does.
fn payload(size: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(size);
    let mut word = 0x1234_5678_u32;
    while bytes.len() < size {
        word = word.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        bytes.push(if bytes.len() % 4 == 0 { b'G' } else { (word >> 24) as u8 });
    }
    bytes
}

/// A zlib stream of `bytes`, made by zlib-rs — the other arm's own deflater, so
/// the tests compare libdeflate against the inflater the storage falls back to.
fn compressed(bytes: &[u8]) -> Vec<u8> {
    let mut buf = vec![0u8; zlib_rs::compress_bound(bytes.len())];
    let (stream, rc) = zlib_rs::compress_slice(&mut buf, bytes, zlib_rs::DeflateConfig::default());
    assert_eq!(rc, zlib_rs::ReturnCode::Ok, "zlib-rs compressing {} bytes: {rc:?}", bytes.len());
    stream.to_vec()
}

/// zlib-rs's one-shot inflate of `stream` into a buffer of `size` bytes.
fn through_zlib_rs(stream: &[u8], size: usize) -> Result<Vec<u8>, zlib_rs::ReturnCode> {
    let mut out = vec![0u8; size];
    let (written, rc) = zlib_rs::decompress_slice(&mut out, stream, zlib_rs::InflateConfig::default());
    match rc {
        zlib_rs::ReturnCode::Ok => Ok(written.to_vec()),
        other => Err(other),
    }
}

/// A decompressor (a few KB of tables) for one test's thread.
fn decompressor() -> Decompressor {
    Decompressor::new().expect("a libdeflate decompressor")
}

/// Every size, both directions: libdeflate and zlib-rs read the same stream to
/// the same bytes, and both to the bytes that went in.
#[test]
fn both_inflaters_agree_on_every_size() {
    let mut d = decompressor();
    for size in SIZES {
        let original = payload(size);
        let stream = compressed(&original);

        let mut out = vec![0u8; size];
        let written = d
            .zlib(&stream, &mut out)
            .unwrap_or_else(|e| panic!("libdeflate on {size} bytes: {e:?}"));
        assert_eq!(written, size, "libdeflate's count on {size} bytes");
        assert_eq!(out, original, "libdeflate's bytes at {size}");

        let through_rs = through_zlib_rs(&stream, size)
            .unwrap_or_else(|e| panic!("zlib-rs on {size} bytes: {e:?}"));
        assert_eq!(through_rs, original, "zlib-rs's bytes at {size}");
        assert_eq!(out, through_rs, "the two inflaters at {size} bytes");
    }
}

/// A stream cut short — at its first byte, halfway, all but its last byte and
/// all but its Adler-32 — is an error from libdeflate, and an error is all it
/// is: no panic, no partial success reported as one.
///
/// Not always the same error: a cut before the stream's end can come back
/// `INSUFFICIENT_SPACE` (measured: one byte short does), because from inside
/// the decompressor a stream that has not ended looks like one that wants more
/// room. Either code is a read that fails, which is the thing asserted.
#[test]
fn a_truncated_stream_is_an_error_never_a_panic() {
    let mut d = decompressor();
    let original = payload(64 << 10);
    let stream = compressed(&original);
    let cuts = [0, 1, stream.len() / 2, stream.len() - 1, stream.len() - 4];
    for cut in cuts {
        let mut out = vec![0u8; original.len()];
        let result = d.zlib(&stream[..cut], &mut out);
        assert!(
            matches!(result, Err(Error::BAD_DATA) | Err(Error::INSUFFICIENT_SPACE)),
            "a stream cut at {cut} of {} bytes read as {result:?}",
            stream.len()
        );
    }
}

/// A corrupt stream is an error too: a flipped byte in the deflate data, and a
/// flipped byte in the trailing Adler-32 — the checksum the format has for
/// exactly this, which a decompressor that skipped it would report as success.
#[test]
fn a_corrupt_stream_is_an_error_not_a_silent_success() {
    let mut d = decompressor();
    let original = payload(64 << 10);
    let stream = compressed(&original);
    // Room to spare, so a corrupted stream that decodes to *more* bytes is
    // still caught as bad data rather than as a full buffer.
    let mut out = vec![0u8; original.len() * 2];

    let mut payload_flip = stream.clone();
    payload_flip[3] ^= 0xff;
    let result = d.zlib(&payload_flip, &mut out);
    assert!(result.is_err(), "a flipped deflate byte read as {result:?}");

    let mut checksum_flip = stream.clone();
    let last = checksum_flip.len() - 1;
    checksum_flip[last] ^= 0xff;
    let result = d.zlib(&checksum_flip, &mut out);
    assert!(
        matches!(result, Err(Error::BAD_DATA)),
        "a flipped Adler-32 byte read as {result:?}"
    );
}

/// The buffer's size is the stream's: exactly the decompressed size succeeds,
/// one byte short is `INSUFFICIENT_SPACE`, and a longer one succeeds with its
/// tail untouched — a stream shorter than the destination is not an error,
/// which is what the title's chunks rely on.
#[test]
fn an_exact_output_buffer_succeeds_and_one_byte_short_fails() {
    let mut d = decompressor();
    let original = payload(64 << 10);
    let stream = compressed(&original);

    let mut exact = vec![0u8; original.len()];
    assert_eq!(d.zlib(&stream, &mut exact), Ok(original.len()));
    assert_eq!(exact, original, "the exact buffer's bytes");

    let mut short = vec![0u8; original.len() - 1];
    assert_eq!(
        d.zlib(&stream, &mut short),
        Err(Error::INSUFFICIENT_SPACE),
        "one byte short must be insufficient space, not a short success"
    );

    let mut roomy = vec![0u8; original.len() + 1024];
    assert_eq!(d.zlib(&stream, &mut roomy), Ok(original.len()));
    assert_eq!(&roomy[..original.len()], &original[..], "the stream's bytes");
    assert!(
        roomy[original.len()..].iter().all(|&b| b == 0),
        "bytes past the stream must be left alone"
    );
}
