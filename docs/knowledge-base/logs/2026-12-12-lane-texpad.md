# Lane texpad — the 3.7× is not padding: what a texture copy lays out, and the copies nothing reads

Branch `lane/texpad`, worktree `worktrees/texpad`, from master `b8e558b6`. Brief: the hospital
entry's fill laid **168.48 MB** out to copy **45.44 MB** of textures (3.71×) and took **119.09 ms**
of the submitting thread a frame (`submit: texture_send / mips / send`), with the card 6 % busy
while the title slept 1,001 ms. The measurement is `run-dirs/leotux-645cc19/home/fourlanes-2.play.log`,
line 36782 (17:07:12.654237, 4-frame window to frame 75637):

```
texsend: what texture_send made (LARP_CARD_TIMES), per frame over 4 frames, to frame 75637:
  176.2 textures (45.44 MB), 8.8 upload buffers, 168.48 MB copied, 413.5 slots shown
```

and the dig that read it, `run-dirs/fleet/2026-12-12-hospital-spike-dig.md` §4(c), which priced the
padding as "if that ratio is real padding and not an accounting artefact".

**Nothing was built, nothing was launched, no Wine binary was run.** A game run is live and cargo is
held for it. This lane is read, edit, `rustfmt` (parse only, output discarded) and `git` only.

## Commits

| commit | what |
|---|---|
| `58488d71` | `test(larp-gpu)`: `crate::texpad`, the copy's footprint arithmetic and the copies nothing reads, **tests first with `unimplemented!()` bodies** |
| `e5205c50` | `perf(larp-gpu)`: the arithmetic — `Level`, `plan`, `laid_per_tight`, `superseded` |
| `5af33e28` | `instrument(larp-gpu)`: `texsend` counts the copies and the levels' own bytes, and the line prints laid-out-per-level-byte |
| `9470f187` | `perf(larp-gpu)`: `LARP_TEX_DEDUPE` — a drain records no copy a later upload of the same texture in the same drain covers whole; the `docs/environment-variables.md` row |
| `3efdfb79` | `docs(knowledge-base)`: the record |
| its follow-up | `chore(larp-gpu)`: `texpad`'s model declares its readers — `#[allow(dead_code)]` with the reason on the five items a build does not call, and the module comment saying the two staging sites keep the driver's numbers while the model is a check on them |

## 1. The 3.7× is not the driver's padding. It cannot be.

The two counters are not the same population, and the arithmetic says the gap cannot be padding at
all. `MADE_BYTES` is `GetResourceAllocationInfo(…).SizeInBytes` of the textures **made in the
frame** (`texevents.rs:586`, the host texture's allocation, 64 KiB-aligned).
`COPIED_BYTES` is the sum of `RowPitch × Height × Depth` over **every footprint every upload in the
frame recorded** (`host.rs:8924`, `:9103`), most of which go into textures made in earlier frames.

The driver's layout of one texture can never exceed that texture's own allocation, and its padding
over the levels' own bytes is small for anything big enough to carry a frame's bytes:

```
1024×1024 BC1, full 11-level chain   tight 699,064 B   laid out 705,280 B   1.0089×
  of the 6,216 B of padding:  5,704 B of pitch on the seven levels below 128 texels
                                512 B of placement (footprints' 512-byte starts)
                                  0 B of block rows (a BC level's row is its block row)
256×256 R8, full 9-level chain       tight  87,381 B   laid out 130,816 B   1.4971×   ← worst real case
 64×64 R8, full 7-level chain        tight   5,461 B   laid out  32,512 B   5.9535×   ← 5 KB of levels
```

(Formulas, from the code: a level's footprint is `pitch(row bytes) × rows × depth` with
`pitch = row.next_multiple_of(256)`, `rows` the level's *block* rows, each footprint starting on
`next_multiple_of(512)`; `crate::texpad::Level`/`plan`, and the tests
`a_1024_square_bc1_chain_pads_by_under_one_percent`,
`a_chain_topping_out_at_256_texels_stays_under_three_halves`,
`a_64_square_r8_chain_pays_the_pitch_on_every_row` pin all three.)

So the ceiling for a frame that laid out its own new textures: **45.44 MB × 1.5 = 68.2 MB**, and the
denominator is an allocation, which is larger than the chain inside it — the real figure is lower.
The frame laid out **168.48 MB**: **at least 100 MB, 60 % of it, is copies of levels the frame's
new textures did not bring** — either the same levels staged more than once in the frame, or stages
into textures allocated in an earlier frame. At 119.09 ms for 168.48 MB that is 0.71 ms a MB
(1.41 GB/s), and every one of those bytes is a copy that either repeats another or belongs to
another texture's allocation.

The reading the dig left open is therefore closed in the direction that changes the fix: **the
padding is not the lever** (it is 0.9 % of a body, 50 % of a 5 KB chain), and the repeats are.

## 2. Named byte by byte: what of it is owed, and to whom

| source | where it is charged | bytes, one 1024² BC1 chain | owed to |
|---|---|---|---|
| **row pitch rounded to 256** | `GetCopyableFootprints`, then `mips::detile` (`mips.rs:1332`), `texevents::footprints`, `mips::plan` (`:2521`); `crate::texpad::Level::pitch` | 5,704 | **the API.** `D3D12_TEXTURE_COPY_LOCATION`'s `PlacedFootprint.Footprint.RowPitch` must be a multiple of `D3D12_TEXTURE_DATA_PITCH_ALIGNMENT` (256) and at least the row's bytes. There is no tighter copy: one copy a row would still need a 256-byte pitch and would cost a call a row. Zero for every level whose row is already a multiple of 256 — every level of a texture ≥ 256 texels wide in an 8-bit format, ≥ 128 in BC. |
| **block rows** | the format and `texture::detile_into` | 0 extra | **our correctness, and the format's.** A BC level is stored and detiled in whole 4×4 blocks, so a 2×2 level is one block row of one block; the "row" in the arithmetic is already the block row. |
| **512-byte placement per footprint** | `mips.rs:1336`, `mips.rs:2519`, `texevents.rs:216` (`total.next_multiple_of(PLACEMENT)`) | 512 | **the API.** `PlacedFootprint.Offset` must be a multiple of `D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT` (512). At most 511 B a subresource. |
| **upload-arena slice rounding** | `texevents.rs:1060` (`len.next_multiple_of(PLACEMENT)` in `upload_then`) | ≤ 511 an upload | **ours** — and it buys the first footprint's 512 start. The only padding in the tree that is ours and not the copy's; it is bytes of address space, not of a copy. |
| **texture allocation, 64 KiB** | `GetResourceAllocationInfo` (`texevents.rs:586`) | in `MADE_BYTES`, not in `COPIED_BYTES` | the driver (`D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT`). |
| **a copy of levels the same submission already copied** | `texevents::take` queues one upload an event, `read_late` detiles and `texture_drain` copies the *whole* chain each time (`host.rs:8926`) | the remaining ~100 MB of the frame | **nothing. This is the slack.** |

Two things the brief asked after are **not** sources here: there is no detiling scratch (the
detiling writes straight into the upload memory at the footprint's pitch, `texture::detile_into`,
and never writes the padding), and there is no per-texture minimum buffer (an upload is a slice of
one arena, `texevents::upload_then`, so 8.8 "upload buffers" a frame are 8.8 arena resources holding
~19 MB of slices each).

One thing this lane did not measure: **whether the padding costs bandwidth at all** on this host.
The copy engine reads each row's own bytes at the pitch's stride, so the pitch padding is address
space and allocation rather than bytes moved. The copies themselves are the unit of cost, which is
why the copy *count* is the figure that had to be printed (below).

## 3. The reduction: the copies nothing reads

`texevents` queues **one upload per event at a texture's address**, and each upload detiles and then
copies the texture's **whole** chain (`Shape::footprints`: every subresource from `first`). A
texture filled several times before one submission — a streamed texture landing in pieces is exactly
that — therefore stages and copies the same levels once per piece, in one list, from the same title
memory, each read at a later time than the last. Every copy but the last writes bytes the next one
overwrites before any list can read the texture: the frame pays the driver to lay out those bytes
again and nothing sees them. The code already models the case (`Hosted::queued`: "copies into it
queued and not drained yet", and the diagnostics line's "its first … a later one …"), so this is not
a hypothetical shape; it is the shape `texsend`'s new figure will count.

`crate::texpad::superseded` names them: for each run of uploads into the same host texture (its
`Arc` address) with the same layout (the `Shape`'s `Arc` address — the same destination
subresources with the same parts), all but the last. `texevents::take` marks them and
`Upload::copies` returns none for one, so no `CopyTextureRegion` is recorded and no footprint is
counted; the upload's memory is still retired exactly as any upload's is (`Upload::buffer` is
untouched, so `retire_unique_upload_buffers` is unchanged).

Why it is provably the same picture: both copies are recorded one after the other in **one** list
(`texture_drain`'s loop over `drained.uploads`, in queue order), from the same title memory range,
the later one read later, and both cover the same subresources. The destination ends with the later
one's bytes with or without the earlier copy, and no list submitted before this one can have read
either.

Fail-closed, as asked:

- the two uploads must be the **same texture and the same layout** (`Arc::ptr_eq` on both) — another
  texture, or the same one in another layout, supersedes nothing;
- an upload whose bytes were never read (`from == None`: its memory was released under it) neither
  supersedes an earlier one nor is superseded — a copy is dropped only where a later copy of the
  same parts replaces it;
- the switch is **off by default** (`LARP_TEX_DEDUPE`): a mistake in it is a stale level on the
  card, not a slow one, and this lane cannot run the picture to look at. The row is in
  `docs/environment-variables.md`; the wording of a typo'd value leaves the default, as
  `LARP_CARD_BUFFERS_PLACED`'s does.

**What the line prints now** (so a run reads the A/B with no new code):

```
... 176.2 textures (45.44 MB), 8.8 upload buffers, 168.48 MB copied,
    1760.0 copies (92.00 MB of levels, 1.83 laid out per byte of levels), 413.5 slots shown
```

- `laid out per byte of levels` over 1.00 is padding (bounded ~1.5 for anything carrying real
  bytes); it is the figure the brief asked to keep, now with a denominator of the same copies;
- `copies` against `textures made` is the repeats: a texture copied four times shows as four
  copies;
- with `LARP_TEX_DEDUPE=1`, the copies and the MB copied fall while `MB of levels` stays — that
  difference is what the repeats cost, and it is the A/B.

The line keeps its old clauses word for word (`N textures (X MB)`, `MB copied`, `slots shown`), so
runs before and after this lane compare directly.

## Predicted RED, and what the gate would see

`58488d71` is the test-first commit: fourteen `#[test]`s in `texpad` with `unimplemented!()` bodies.
A `cargo test -p larp-gpu texpad` on it fails **fourteen** — `panicked at 'the arithmetic lands in
the commit after its tests'` — which is the RED this lane can state and cannot run. `e5205c50` and
the two after it are the GREEN. Three theses the tests carry, in case they are wrong:

- `a_1024_square_bc1_chain_pads_by_under_one_percent` — 705,280 / 699,064 (1.009);
- `a_chain_topping_out_at_256_texels_stays_under_three_halves` — 130,816 / 87,381 (1.497), the
  bound the record's arithmetic rests on;
- `a_64_square_r8_chain_pays_the_pitch_on_every_row` — 32,512 / 5,461 (5.95), the worst a real
  texture reaches, on 5 KB of levels.

`texsend`'s four tests keep their old assertions (the line's clauses are unchanged) and gain one for
the new clause. Total new `#[test]`s: **15** (14 in `texpad`, 1 in `texsend`); the existing
`texsend` three are edited only where `uploads` grew arguments.

## Gate — what was run here, and what was not

Run from the worktree:

| command | result |
|---|---|
| `rustfmt --emit stdout --edition 2024` over `texpad.rs`, `texsend.rs`, `texevents.rs`, `mips.rs`, `host.rs`, output discarded | exit 0 on all five: they parse |
| the eleven `tests/test_*.py` | ten pass; `test_docs_cli_flags.py` fails on `docs/knowledge-base/logs/2026-12-12-lane-audio-deadline.md:274` (`--emit`) — **the same failure on master `b8e558b6`**, another lane's record, not this diff |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |

Not run, and this is the whole of the gate: **no `cargo check`, no `cargo test`, no Wine, no run.**
The three shapes most likely to need a fix at the gate: `tight += own` where `own` is a `&u64` out
of `&Op` (`host.rs:9102`; `u64: AddAssign<&u64>` is in `core`, but it is the one place a reference
is added); the `Vec<(usize, usize, bool)>` built by `uploads.iter().map(Upload::identity)` (a `&
Upload` receiver into a tuple of `usize`s); and `crate::texpad::Level { rows, row_bytes, depth:
f.Footprint.Depth }` inside `mips::detile`, where `rows` is `u32`, `row_bytes` is `u64` and the
footprint is destructured by `&&`.

## Risks, said plainly

- **The dedupe's premise is the queue's order, not a lock.** It compares two pointers of uploads
  that are both in this drain's `Vec`, so both `Arc`s are alive and cannot alias; but if a future
  path ever records a copy of the same texture between two uploads of it — a card copy, a
  `Shows` — the "later copy replaces the earlier" argument still holds (the later is still last)
  only as long as the intervening op does not read the texture. Nothing does today; nothing checks
  it.
- **The tight figure on the events path is the shape's own byte count** (`Shape::len`, the entry's
  range), not a sum of per-row bytes: for a shape whose layout rounds a slice up, it can exceed the
  parts' `row bytes × rows` by that rounding. The mips path sums per level and is exact. Both are
  labelled the same on the line, so a ratio read off the events path is very slightly optimistic.
- **`MADE_BYTES` is an allocation** and `COPIED_BYTES` is a sum of footprints: the ratio the line
  now prints uses copies against levels, which is sound; the *old* pairing (copied against made) is
  the one this record argues is meaningless, and the line does not print it as a ratio at all.
- **The dedupe can only pay where a texture is filled more than once a drain.** If the hospital's
  3.7× is instead largely stages into textures made in *earlier* frames, the switch will move the
  copies little and the next lever is not this one — it is copying only the levels an event's write
  touched (`Shape::runs` against the write range, which `Late` does not carry today).
- **Off by default means an idle commit** until a run sets `LARP_TEX_DEDUPE=1`. That is deliberate:
  the picture is what tells whether it is right.

## Pending

- `cargo test -p larp-gpu` (`--tests`, and with `--features diagnostics`): 15 new tests, the
  existing `texsend` three, and whatever `host`/`mips`/`texevents` hold.
- One run at an interior entry with `LARP_CARD_TIMES=1`, reading the new clause twice — once as is,
  once with `LARP_TEX_DEDUPE=1`. **What decides it:** `copies` against `textures made` (if it is near
  one, this lane's slack is not there and the record's §3 is wrong about the shape); `laid out per
  byte of levels` (over ~1.6 on a frame with bodies means a population of narrow textures, and the
  next dig is the format mix); and `submit: texture_send / mips / send` beside `MB copied`, which is
  the 119.09 ms the brief started from.
- What cannot be verified from here at all: whether the 119 ms is the driver's per-copy work or the
  bytes, and whether vkd3d-proton's `CopyTextureRegion` from a placed footprint pays for the pitch
  padding. Neither is answerable without a run, and neither changes what was removed.
