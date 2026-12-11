# Lane libdeflate — libdeflate 1.27 takes the dstorage inflate

Branch `lane/libdeflate`, worktree `worktrees/libdeflate`, from master `1a836334`. Master moved to
`821c5665` while this lane ran (the `lane/mimalloc` merge, `6e488356`); nothing here touches
`apps/larp`, the register or `docs/knowledge-base/TODO.md`, so the delta is additive.

Nothing was launched. No Windows test binary was run under Wine. No game data is in any commit
(`python3 -I scripts/check_no_game_data.py`, exit 0, over the vendored C as well).

Why: `inflate` is 25–32 % of the in-phase wall in every 2026-12-11 run (`run-stutter-phases` 17 %,
`run-stutter-cpu2` 25 %, `run-stutter-sda` 29 %, `run-stutter-prio` 32 %). The sibling project
`skuza-oss/vodka` (same base, `8c65543`) replaced zlib-rs with libdeflate 1.27 for exactly this phase;
this lane ports that, keeping the zlib-rs arm whole behind a switch so a run can price the two.

## Commits

| commit | what |
|---|---|
| `52e72827` | `test(larp-deflate)`: the four tests, and the crate declared — RED |
| `608b05b0` | `feat(larp-deflate)`: libdeflate 1.27 vendored, `build.rs`, `Decompressor` |
| `8ea4493d` | `test(hle/dstorage)`: the switch's grammar and the no-decompressor fallback — RED |
| `75e4099d` | `feat(hle/dstorage)`: `LARP_INFLATE`, libdeflate by default, zlib-rs as the fallback |

`git diff 1a836334..HEAD --stat`: **50 files, 12,609 insertions, 0 deletions** — 40 files of vendored
C (39 upstream + the provenance `README.md`), and 495 lines over nine files of our own:
`crates/larp-deflate/{Cargo.toml,build.rs,src/lib.rs,src/tests.rs}` (305),
`crates/larp-hle/src/modules/dstorage.rs` (+176), `crates/larp-hle/Cargo.toml` (+1),
`Cargo.toml` (+3), `Cargo.lock` (+9), `docs/environment-variables.md` (+1).

## What was copied, and from where

`third-party/libdeflate-1.27` — 536 KB, 39 files, **unmodified** from
`~/.hermes/cache/scratch/vodka-scout` (a clone of `skuza-oss/vodka` at `8c65543`), same path as there.
`diff -r` against the clone reports the added `README.md` and nothing else. `COPYING` (MIT, Eric
Biggers; Google LLC for 2024) is in the folder; the `README.md` is one paragraph naming libdeflate 1.27,
the vendoring commit, the licence and the fact that the only added file is itself. The rest of the
folder is `libdeflate.h`, `common_defs.h` and `lib/` — the decompressors, Adler-32, utilities and the
x86/ARM feature detection. It is third-party C source, not game data.

## The crate

`crates/larp-deflate` (`build = "build.rs"`, `links = "deflate"`, `cc = "1"`): `build.rs` compiles
`lib/utils.c`, `lib/x86/cpu_features.c`, `lib/arm/cpu_features.c`, `lib/deflate_decompress.c`,
`lib/zlib_decompress.c`, `lib/adler32.c` with `/std:c11` (its `stdatomic.h`), warnings off,
`opt_level(2)`; the fast paths are chosen at run time, so one binary suits every processor. No
compression, no gzip, no CRC-32 — the read path only inflates. `LARP_DEFLATE_SRC` overrides the source
folder; the default is `third-party/libdeflate-1.27` relative to the manifest, so the crate is built by
the workspace and by nothing else.

`src/lib.rs` is the safe face, the sibling's: `Decompressor::new() -> Option<Decompressor>` (null from
`libdeflate_alloc_decompressor` is `None`), `zlib(&mut self, input, out) -> Result<usize, Error>` over
`libdeflate_zlib_decompress_ex` with both actual-size outputs, `Error` carrying libdeflate's own result
code with `BAD_DATA`/`SHORT_OUTPUT`/`INSUFFICIENT_SPACE` named, and `Drop` freeing it. `zlib` passes the
actual-output pointer, so a stream shorter than `out` is a success with its count, and only a stream
that does not fit (or does not validate) is an error.

## The wiring (`crates/larp-hle/src/modules/dstorage.rs`, inflate path only)

- `inflater(word)` — the switch's grammar, pure like `worker_priority`: `zlib`, `zlib-rs` and `0`
  (trimmed) are `Inflater::Zlib`; unset, empty and every other word are `Inflater::Libdeflate`.
- `applied_inflater()` — read once (`OnceLock`), with one INFO line per arm, either
  `dstorage: zlib streams inflated with libdeflate 1.27 (LARP_INFLATE=zlib for zlib-rs)` or
  `dstorage: zlib streams inflated with zlib-rs (LARP_INFLATE)`. The sibling prints only the first;
  both are printed here so an A/B run's log says which arm it was without a second switch.
- `inflate_into` — one `larp_deflate::Decompressor` per thread (`thread_local`, made on first use),
  handed to `inflate_through`.
- `inflate_through(d, source, out, fallback)` — `Some` decompresses; `None` calls the fallback
  (`inflate_zlib`), so a thread whose decompressor could not be allocated still reads. Both the empty
  destination and libdeflate's success are handled as the zlib arm handles them (1-byte scratch, then
  `written <= out_len`).
- `inflate_zlib` — the old `inflate_into` body, unchanged (stateful `zlib_rs::Inflate`, reset, the
  no-progress `BufError` break, `StreamEnd` and `written <= out_len`).
- `inflate` keeps `stats::timed(Phase::Inflate, …)` and the tracy zone outside both arms, so the
  phases' line prices whichever arm ran without knowing which.

Untouched in that file: the pool's start line, staging/workers/priority instruments, the four-class
scheduler (`56ddf359`), the store and the queue machinery. `git diff` on `dstorage.rs` is insertions
only.

`docs/environment-variables.md` gains the `LARP_INFLATE` row (values, default, the INFO line, the
fallback).

## Tests

| test | file | what it asserts |
|---|---|---|
| `both_inflaters_agree_on_every_size` | `larp-deflate/src/tests.rs` | at 0, 1, 4 KiB and 1 MiB: a zlib stream (zlib-rs's deflater) reads to the bytes that went in through libdeflate **and** through zlib-rs, and the two agree |
| `a_truncated_stream_is_an_error_never_a_panic` | same | cuts at 0, 1, half, all-but-one and all-but-the-Adler-32 are `Err` (`BAD_DATA`, or `INSUFFICIENT_SPACE` where a not-yet-ended stream looks like a full buffer — measured, documented in the test) |
| `a_corrupt_stream_is_an_error_not_a_silent_success` | same | a flipped deflate byte errs; a flipped Adler-32 byte errs `BAD_DATA` — a decompressor that skipped the checksum would pass this |
| `an_exact_output_buffer_succeeds_and_one_byte_short_fails` | same | exact size `Ok(n)`; one short `INSUFFICIENT_SPACE`; a longer buffer `Ok(n)` with its tail untouched |
| `the_inflate_switch_reads_zlib_zlib_rs_and_zero_as_the_zlib_arm` | `dstorage.rs` `inflate_tests` | exactly the three off-words (space ignored) choose zlib-rs; `None`, `""`, `"   "`, `libdeflate`, `Zlib`, `no`, `1` keep the default |
| `a_decompressor_that_could_not_be_made_falls_back_to_zlib_rs` | same | `None` **injected** (not OOM): the fallback is proved to be the code that ran (`Cell`), the read succeeds and produces the input bytes |
| `a_decompressor_that_was_made_agrees_with_the_zlib_arm` | same | with one, the fallback is not consulted, and the bytes equal zlib-rs's at 64 KiB |

### Measured RED

- `52e72827`: `cargo test -p larp-deflate` (host) — `error[E0432]: unresolved imports
  crate::Decompressor, crate::Error`, one error, tests unbuilt.
- `8ea4493d`: `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests` — exit 101,
  `error[E0432]: unresolved imports super::Inflater, super::inflate_through, super::inflate_zlib,
  super::inflater` (dstorage.rs:1694).

### The tests bite

Two mutations, reverted after measuring:

- `Decompressor::zlib` returning `Ok(written)` whatever libdeflate said: **3 of the 4 tests fail**
  (truncated, corrupt, one-byte-short); only the agreement test passes, which is what it should do.
- The switch's `"0"` dropped from the zlib-rs arm, in a host copy of the two items cut verbatim from
  `dstorage.rs`: the grammar test fails on `"0" turns libdeflate off`.

## Gates measured

Windows target, the xwin environment of `AGENTS.md`, from the worktree root, `CARGO_BUILD_JOBS=4
nice -n 10`, all with `--locked` (one run without it first, which is the only thing that changed
`Cargo.lock`):

| check (`-p larp-hle -p larp`) | result |
|---|---|
| default | exit 0, 0 warnings, 1.3 s (cached) |
| `--features diagnostics` | exit 0, 0 warnings, 18.6 s |
| `--tests` | exit 0, 0 warnings, 0.4 s |
| `--tests --features diagnostics` | exit 0, 0 warnings, 3.8 s |
| first run, without `--locked` (cold, `--tests`) | exit 0, 0 warnings, 1 m 00 s wall / 4 m 24 s user |

The C compile went through `scripts/clang-cl-xwin` without a workaround:
`target/x86_64-pc-windows-msvc/debug/build/larp-deflate-*/out/larp_deflate.lib`, 158,616 bytes.
That `--tests` really compiles `inflate_tests` was proved by planting `let deliberate_error: () = 1;`
in one test: `error[E0308]` at dstorage.rs:1804, then reverted.

Host, `cargo test -p larp-deflate`: **4 passed, 0 failed**, 0.04 s, plus 0 doc-tests. `cargo check` and
the tests emit no warnings.

Docs and no-game-data: the nine `tests/test_docs_*.py` and `tests/test_check_no_game_data.py` each
exit 0; `python3 -I scripts/check_no_game_data.py` exit 0.

`Cargo.lock` did change, twice and both committed: `larp-deflate` (with `cc`, `zlib-rs`) as a
workspace package in `52e72827`, and `larp-deflate` in `larp-hle`'s dependency list in `8ea4493d`. A
`--locked` check then passed, which is the proof the lock is complete.

## Not verified

- **Nothing was run.** Whether this moves the frame is the orchestrator's drive; no figure here is
  measured behaviour.
- **The `larp-hle` tests were compiled, not run.** The crate builds only for `x86_64-pc-windows-msvc`,
  so `inflate_tests` is the Wine gate's. What ran on the host is the grammar, in a copy of the two
  items cut verbatim out of `dstorage.rs` (`rustc --test`: 1 passed) — a copy, not the crate.
- **No link was performed.** `cargo check` type-checks and builds the C archive; linking `larp.exe`
  (and the static lib's symbols) is `./linux/build.sh`'s, the orchestrator's.
- **libdeflate's own test suite was not run** — only the 4 tests here, over streams zlib-rs made.

## Next drive's reading

1. One INFO line, once a run, near the pool's start line:
   `dstorage: zlib streams inflated with libdeflate 1.27 (LARP_INFLATE=zlib for zlib-rs)`. If it is
   absent, no zlib stream was read (or the log level is above info) and nothing below applies; if it
   says `zlib-rs (LARP_INFLATE)`, the switch was set and this run is the old arm.
2. The phases' line's **`inflate`** row — `inflate <us in all>, <us a read> (<reads entering>)` — read
   against `stutter-prio`'s share (**32 %** of the in-phase wall) and, for a like-for-like per-read
   figure, `stutter-phases`' `inflate 101103, 82 (1101)`, i.e. **82 µs a read** on the zlib-rs arm.
   What to expect: the same reads entering, fewer µs each, so `µs a read` in the headline falls and
   `read`'s share rises. What would say the port did nothing: `inflate` µs unchanged, or the INFO line
   showing libdeflate while `inflate`'s per-read figure moves by less than its second-to-second noise.
3. An A/B on one route: the same build with `LARP_INFLATE=zlib` exported, then without, comparing the
   phases' line and the frame line. That is the only way to price the switch on this box; the sibling's
   numbers are theirs.
4. `unpack` should not move: the BCPack arm does not go through either inflater.

## Risks

- **libdeflate's failure codes are not zlib-rs's.** A stream longer than its destination is
  `INSUFFICIENT_SPACE` here and `BufError` there, and a stream cut before its end can also report
  `INSUFFICIENT_SPACE` (measured). Both arms turn any failure into `INVALID_DATA` on the request, so
  the title sees the same `HRESULT`; a log reader comparing the two arms' debug lines will see
  different words.
- **A per-thread decompressor is a few KB held for the thread's life** — up to `LARP_DSTORAGE_WORKERS`
  of them, allocated on first use, freed when the worker ends.
- **The C sources are new to this repository.** MIT is compatible with GPL-3.0-or-later and `COPYING`
  ships with them, but they are the first C under `third-party/`; a future audit should read them as
  third-party code, not as ours.
- **Under Wine the CPUID path is the one libdeflate's run-time dispatch uses.** It reads the same
  features the rest of the layer does; a host that hides AVX2 will take libdeflate's scalar path, which
  would show as a smaller `inflate` win, not as a fault.
- **`LARP_INFLATE` is read once per process**, on the first compressed read. Changing it mid-run does
  nothing, by design (the phases' line could not then say which arm priced a window).
