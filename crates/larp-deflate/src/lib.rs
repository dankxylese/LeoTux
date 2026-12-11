//! libdeflate's whole-buffer zlib decompression (libdeflate 1.27, Eric Biggers,
//! MIT; its `COPYING` beside its sources), built from its source folder by
//! `build.rs`, behind a small safe type: one decompressor per thread.
//!
//! The storage's read path hands `Decompressor::zlib` a whole zlib stream and
//! the buffer it belongs in, and gets the bytes written (or an [`Error`]). The
//! decompressor holds a few KB of tables and the C library keeps nothing
//! between calls, so a thread makes one and reuses it for every stream it
//! reads; `LARP_INFLATE` in `larp-hle`'s dstorage module picks this inflater
//! over zlib-rs, and `build.rs` says which C files are in it.

use std::ffi::c_void;

unsafe extern "C" {
    fn libdeflate_alloc_decompressor() -> *mut c_void;
    fn libdeflate_free_decompressor(d: *mut c_void);
    fn libdeflate_zlib_decompress_ex(
        d: *mut c_void,
        input: *const c_void,
        in_nbytes: usize,
        out: *mut c_void,
        out_nbytes_avail: usize,
        actual_in_nbytes_ret: *mut usize,
        actual_out_nbytes_ret: *mut usize,
    ) -> i32;
}

/// What a decompression ended with (`enum libdeflate_result`): the three
/// failures libdeflate reports, as its own numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Error(pub i32);

impl Error {
    /// `LIBDEFLATE_BAD_DATA`: the input is not a valid zlib stream, or its
    /// Adler-32 does not match the bytes it produced.
    pub const BAD_DATA: Error = Error(1);
    /// `LIBDEFLATE_SHORT_OUTPUT`: the stream ended short of the buffer and the
    /// actual size was not asked for. [`Decompressor::zlib`] always asks, so
    /// this one cannot come back from it.
    pub const SHORT_OUTPUT: Error = Error(2);
    /// `LIBDEFLATE_INSUFFICIENT_SPACE`: `out` is smaller than the stream.
    pub const INSUFFICIENT_SPACE: Error = Error(3);
}

/// A decompressor (a few KB of tables); not shared between threads, one per
/// thread that reads.
pub struct Decompressor(*mut c_void);

impl Decompressor {
    /// Makes a decompressor, or `None` when its tables cannot be allocated —
    /// the storage treats that as "zlib-rs takes this thread's streams", so it
    /// is an answer, not a failure.
    #[allow(clippy::new_without_default)] // allocation can fail: there is no infallible `Default`
    pub fn new() -> Option<Decompressor> {
        // SAFETY: a plain call; null when out of memory.
        let d = unsafe { libdeflate_alloc_decompressor() };
        (!d.is_null()).then_some(Decompressor(d))
    }

    /// Decompresses the zlib stream at the start of `input` into `out`: the
    /// bytes written (the stream may be shorter than `out`; bytes after the
    /// stream in `input` are left alone). Its Adler-32 is checked.
    pub fn zlib(&mut self, input: &[u8], out: &mut [u8]) -> Result<usize, Error> {
        let (mut used, mut written) = (0usize, 0usize);
        // SAFETY: a live decompressor; the input and output hold what is
        // passed, and both counts are ours to write.
        let r = unsafe {
            libdeflate_zlib_decompress_ex(
                self.0,
                input.as_ptr().cast(),
                input.len(),
                out.as_mut_ptr().cast(),
                out.len(),
                &mut used,
                &mut written,
            )
        };
        if r == 0 { Ok(written) } else { Err(Error(r)) }
    }
}

impl Drop for Decompressor {
    fn drop(&mut self) {
        // SAFETY: the decompressor this owns, freed once.
        unsafe { libdeflate_free_decompressor(self.0) }
    }
}

#[cfg(test)]
mod tests;
