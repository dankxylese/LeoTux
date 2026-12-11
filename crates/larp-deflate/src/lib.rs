//! libdeflate's whole-buffer zlib decompression (libdeflate 1.27, Eric
//! Biggers, MIT), built from its source folder by `build.rs`, behind a small
//! safe type: one decompressor per thread.

#[cfg(test)]
mod tests;
