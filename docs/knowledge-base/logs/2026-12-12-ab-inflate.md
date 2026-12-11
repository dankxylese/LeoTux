# A/B — `LARP_INFLATE`: zlib-rs against libdeflate (2026-12-11/12)

Same binary (master `586c6024`, `larp.exe` `ecb738c0…`), same switches, the game on the Misiats SSD,
swap on `sdd` — different devices. Run `ab-inflate-zlib` with `LARP_INFLATE=zlib`, run
`ab-inflate-deflate` with it unset (libdeflate, which was the default at the time). Both arms name
themselves in their own logs:

```
dstorage: zlib streams inflated with zlib-rs (LARP_INFLATE)
dstorage: zlib streams inflated with libdeflate 1.27 (LARP_INFLATE=zlib for zlib-rs)
```

## Results

| | zlib-rs | libdeflate |
|---|---|---|
| in-world samples | 20 | 16 |
| min fps | **9.7** | 7.6 |
| p10 | **15.7** | 10.3 |
| median | **23.4** | 20.8 |
| max | **40.9** | 38.8 |
| worst frame | **3,337 ms** | 5,093 ms |
| µs a read (whole run) | 2,495 | **2,392** |
| `inflate` µs per inflated read (whole run) | 271 | **231** |
| `inflate` µs per inflated read (floor seconds) | 2,077 | **1,373** |
| `inflate` share of phase time (floor) | 30 % | 49 % |
| `read` µs per read (floor) | 1,386 | 1,654 |

**The decompressor itself is cheaper with libdeflate — 34 % less per inflated read at the floor — and
the run was worse in every frame percentile.** The owner felt it without seeing the table.

## The confound, stated plainly

The two drives differ (20 against 16 in-world samples, 6 s against 17 s at the floor), so the fps
columns cannot be attributed. What the numbers do say is that the cost did not lie in the
decompressor: libdeflate saved ~700 µs on each inflated read and the frames got worse anyway, which
means the floor is not made of decompression — matching every other finding tonight.

## The library on equal data

A host benchmark of both crates on one 4.1 MiB corpus (1.3 MiB zlib stream, 3.06× ratio, mix of runs,
noise and structure), best of 30:

```
libdeflate 1.27: 1.44 ms -> 2,846 MiB/s
zlib-rs 0.6:     1.71 ms -> 2,389 MiB/s
```

**19 % apart**, not the 2–4× the crate's reputation suggests — and under Wine libdeflate's CPUID-based
dispatch may take its scalar path, where that margin would shrink or invert. The corpus is synthetic
(`~/.hermes/cache/scratch/inflate-bench`), so it measures the libraries, not this title's streams.

## Decision

**The default moves to zlib-rs; libdeflate stays behind `LARP_INFLATE=libdeflate`.** Reasons, in order:
the only same-binary comparison we have put libdeflate worse at the floor; the library advantage on
equal data is 19 %, not a category change; and zlib-rs is the arm every earlier run of the night used,
so keeping it makes tonight's records comparable with tomorrow's. The switch, the crate and the vendored
sources all stay — if a matched A/B ever shows libdeflate ahead, one word brings it back.

`crates/larp-hle/src/modules/dstorage.rs`'s `inflater()` now opts in on exactly `libdeflate` (any case,
space ignored) and takes zlib-rs otherwise; the INFO line names the arm either way; the grammar test is
rewritten to that rule; `docs/environment-variables.md`'s row says so. Gate after the change:
`larp-hle` 359 / 0 / 8 under Wine.
