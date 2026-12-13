# Lane s3-texheap-refuse — a heap with no room refuses a texture without walking its free pieces

Branch `lane/s3-texheap-refuse`, worktree `worktrees/s3-texheap-refuse`, cut from master `3138e4eb`.
Five commits, this record and the notes on it among them. Port of upstream `8a462bc6` (#3700), which vendors
VulkanMemoryAllocator's `59734bb` (its issue #343) into the D3D12 Memory Allocator v3.3.0 this tree
keeps under `crates/larp-gpu/d3d12ma/`, hand-fitted: here the allocation is a texture of one of three
pools of the layer's, and upstream's hunk for `texheap.rs` does not apply.

The register's row S3 (`docs/knowledge-base/work-register-2026-12-13.md`) is why: at world entry we
place hundreds of textures, into every heap of a pool fullest first, and a refusal in a heap of 32,768
free pieces costs about 300 times one in a heap of 8. The entry frame is the 547 ms frame of the best
run (`docs/knowledge-base/logs/2026-12-13-seventeen-lanes-and-the-cap.md`: 547.3 ms once at world entry,
435 ms in `ninelanes-2`).

Nothing was launched, no Windows test binary was run (a lane may not; the orchestrator gates), no game
data was read or written, nothing merged or pushed, and `AGENTS.md`, `TODO.md`, the register and the
tracker are untouched — S3's row still reads `queued`, and this record is the text it gets instead.

## What was wrong

`BlockMetadata_TLSF::CreateAllocationRequest` (`crates/larp-gpu/d3d12ma/D3D12MemAlloc.cpp:4845`) is the
search a texture placed in a heap pays. As released it starts its two list indices at 0:

```cpp
UINT32 nextListIndex = 0;
UINT32 prevListIndex = 0;
```

`FindFreeBlock` (`:5393`) writes the index it is handed **only** where it finds a list of a big-enough
size class; on a refusal it returns `NULL` and leaves the index as it was. The function's own last
resort — `// Worst case, full search has to be done`, `:4988` — is

```cpp
while (++nextListIndex < m_ListsCount)
```

so on a refusal from 0 it starts at list **1** and walks every free block of the heap, each of them too
small for the request. That is the whole free list of the heap, once per refusal — and a texture pays it
in every heap that refuses it: `shim.cpp`'s `place()` asks the pool, and the pool's
`BlockVector::AllocatePage` (`:8948`) tries **every** heap it holds in turn, fullest first (`:8947`,
`// Forward order in m_Blocks - prefer blocks with smallest amount of free space`), calling
`CreateAllocationRequest` on each.

## The change

| file | what |
|---|---|
| `crates/larp-gpu/d3d12ma/D3D12MemAlloc.cpp` | the two initializers become `m_ListsCount`, marked `larp:` with the provenance and the reason (this is the third-party change; nothing else in the file moves) |
| `crates/larp-gpu/d3d12ma/shim.cpp` | the header's note: the vendored file is "as released but for one change, marked `larp:`" (upstream's own wording of the same note) |
| `crates/larp-gpu/d3d12ma/test_shim.cpp` | new: five `larp_d3d12ma_test_*` helpers, heaps on the allocator's virtual blocks (no device, no memory), compiled for the tests alone |
| `crates/larp-gpu/src/texheap.rs` | the tests' Rust side: `testheap` (the five declarations and a safe function over each) and `search_tests` (the four tests) |
| `crates/larp-gpu/build.rs` | `d3d12ma/test_shim.cpp` is a source only with the crate's `test-shim` feature |
| `crates/larp-gpu/Cargo.toml` | the `test-shim` feature, and the crate's own dev-dependency on itself that turns it on for its tests and for nothing else; `Cargo.lock` gains one line for it |

Register row S3 says "4 files, `texheap.rs` hand-fit"; it is four code files upstream touched plus the
new test translation unit and the lock, because the tests here needed the helpers upstream put in the
same shape. Nothing under `third-party/` is involved: this tree's vendored allocator is `d3d12ma/`.

## Why no placement moves

Upstream's message says the search "returns the same block and offset for every request; only the cost
of a refusal changes", and their review of it was about tests, not about that claim. It is checkable
here, because the skipped lists are exactly the ones no block that fits can be in. The vendored file's
three constants decide it: `SMALL_BUFFER_SIZE = 256` (bytes), `MEMORY_CLASS_SHIFT = 7`,
`SECOND_LEVEL_INDEX = 5`.

1. **A list index is a monotone function of a block's size, and each size class owns a contiguous run
   of indices.** `GetListIndex(size)` (`:5324`) is `GetListIndex(SizeToMemoryClass(size),
   SizeToSecondIndex(size, class))`. For class `k > 0` the index is `(k-1)*32 + second + (virtual ? 32 :
   4)` and the class spans 32 consecutive indices (`second` is 0..31); class 0 spans `256 / step`
   indices — 32 with the virtual 8-byte step, 4 with the real 64-byte step — and the class-1 offset is
   exactly that count. So indices run class 0, class 1, … with no hole, and a block in a list below
   `GetListIndex(allocSize)` is in a class below `allocSize`'s, i.e. **smaller than `allocSize`** and
   refused by `CheckBlock` (`:5414`) whatever the alignment.
2. **`sizeForNextList` is exactly one list above `allocSize`, in every branch of `:4867-4876`.** For
   `allocSize > 256` the step added is `1 << (BitScanMSB(allocSize) - 5)`, and class `k = msb - 7`'s
   own step is `1 << (k + 2)` — the same number, so the index rises by one (and where the addition
   crosses the class boundary, by one into the next class's first list, the classes being contiguous).
   For `allocSize <= 256` the step is `256 / (virtual ? 32 : 4)` = 8 or 64 bytes, which is class 0's
   step — one list. The `allocSize > SMALL_BUFFER_SIZE - step` branch sets `sizeForNextList = 257`,
   the first list of class 1, which is also one list above class 0's last.
3. **So the best-fit list (`p`, the lowest non-empty list at or above `GetListIndex(allocSize)`) and
   the next-list list (`n`, the lowest non-empty at or above that one) are adjacent at worst, and
   nothing non-empty lies between them.** Both are walked in full by the strategies before the full
   search is reached. The released file's full search from list 1 could therefore find only what it
   was meant to find — a list **above** `n`, which the search starting at `n + 1` still reaches — and
   the lists it now skips are `p` (already walked and failed) and the lists below
   `GetListIndex(allocSize)` (which no block that fits can be in).

Where `p` is `NULL` there is no fitting block at all, and the released search's walk of the small lists
could only fail; where `n` is `NULL`, everything non-empty is below it and `p` was walked. The
`MIN_TIME`, `MIN_MEMORY` and default strategies make the same two `FindFreeBlock` calls and differ only
in order; `MIN_OFFSET` returns before the full search and never reads the two indices.

One consequence worth naming: the guarantee rests on those three constants. A future bump of the
vendored allocator that changes any of them re-opens the argument — and the tests would not carry it on
their own: every request they make is 64 KiB or more, so the first class's arithmetic is never entered
(§“The tests”, first limit).

## The tests, and the measured RED

Four tests in `crates/larp-gpu/src/texheap.rs`, `mod search_tests`, on heaps of virtual blocks — the
same metadata a heap of a device's has, so the search runs as code with no device and no memory:

| test | what it pins |
|---|---|
| `a_fragmented_heap_places_what_fits_and_refuses_what_does_not` | 512 free 64 KiB pieces, no two adjacent: a quarter piece and a whole one are placed, `PIECE + 1` and two pieces are refused, and a refusal leaves the heap as it was |
| `a_piece_in_a_later_list_is_found_when_the_first_fails_alignment` | a 96 KiB hole at 64 KiB cannot hold 64 KiB on 256 KiB and the 128 KiB hole at 256 KiB can: what the full search still has to reach is reached, for the default strategy, `MIN_TIME` and `MIN_MEMORY`; and no hole starts on 512 KiB |
| `a_hole_one_list_above_the_best_fit_is_still_placed` | the verifier's case: 64 KiB at 0 cannot hold 65 KiB and the 66 KiB hole at 64 KiB can, in the list just above the best fit's — so a list above the one that was walked and refused is not lost by the skip, for the default strategy, `MIN_TIME` and `MIN_MEMORY`; 66 KiB too, 66 KiB + 1 not |
| `a_refusal_does_not_walk_the_free_pieces` | one refusal by a heap of 8 free pieces against one by a heap of 32,768: `many < few * 32`, each the least of seven timed runs. Upstream measured 113 µs against 0.36 µs (~300×) with the released file |

Two limits on what those four can see, said here because they are easy to read past:

- **The adjacency argument is not pinned by any of them.** Every request they make is 64 to 130 KiB —
  size classes 9 and 10 — so the first class's arithmetic (a 256-byte boundary, an 8-byte step with 32
  lists on a virtual block, 64 with 4 on a real one) is never entered, and no test frees a block in a
  list *between* the best-fit list and where the skip starts (there is none, which is the argument, but
  a test cannot say so). The fourth case above is the closest reach: one list above a refused best fit.
  The rest is prose, and a change to the three constants is a re-argument, not a failing test.
- **`a_refusal_does_not_walk_the_free_pieces` has never been observed red in this tree.** The RED commit
  `52932007` failed to *compile*, not on an assertion: no run of these tests has happened on this box at
  all (below), so the 300× side of the ratio is upstream's measurement and the orchestrator's first Wine
  run of it is this test's first measurement.

The RED is commit `52932007`, the tests alone. Their seam is the shim's, so on that tree the names they
ask do not exist and this crate's test target does not build — which is the failure the repo's lanes
record for a Windows-target crate whose tests cannot be executed here:

```
error[E0432]: unresolved import `super::testheap`
   --> crates/larp-gpu/src/texheap.rs:201:9
    |
201 |     use super::testheap;
    |         ^^^^^^^--------
    |                |        no `testheap` in `texheap`

error: could not compile `larp-gpu` (lib test) due to 1 previous error
```

(rc=101, from the plain `--tests` check below.) Commit `aa779bf4` fills the seam and the tests then
type-check; commit `cc6390b7` is the change they exist for.

## Gates

From the worktree root, the brief's xwin environment (`CC_x86_64_pc_windows_msvc` /
`CXX_x86_64_pc_windows_msvc` through `scripts/clang-cl-xwin`, `AR_…=llvm-lib`, lld-link, the three
`LIB` paths), `CARGO_BUILD_JOBS=1 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`, `--locked`,
no `CARGO_TARGET_DIR`, and no `leotux*` unit active:

| gate | tree | result |
|---|---|---|
| `cargo check -p larp-gpu --target x86_64-pc-windows-msvc --tests` | `52932007` (RED) | **rc=101**, `error[E0432]: unresolved import super::testheap`, one error, lib test target only |
| the same | `aa779bf4` (the seam) | **rc=0**, 0 warnings, 0 errors, 25 s |
| the same | `cc6390b7` (the change) | **rc=0**, 0 warnings, 0 errors |
| the same, no `--tests` | `cc6390b7` | **rc=0**, 0 warnings, 0 errors |
| the same, `--features diagnostics` | `cc6390b7` | **rc=0**, 0 warnings, 0 errors |
| the same, `--tests --features diagnostics` | `cc6390b7` | **rc=0**, 0 warnings, 0 errors |
| `llvm-nm` over the `larp_d3d12ma.lib` of each build script's `out/` | `cc6390b7` | the tests' build defines the five `larp_d3d12ma_test_*` functions (5), the plain build defines none (0) |
| the Windows test binary, and any run of these four tests | — | **not run** (a lane may not; see below) |

The tests' count when the orchestrator runs them is four, all in `texheap::search_tests`:
`cargo test -p larp-gpu --lib --target x86_64-pc-windows-msvc -- --exact
texheap::search_tests::a_refusal_does_not_walk_the_free_pieces` is the one that carries the claim, and
`a_fragmented_heap_places_what_fits_and_refuses_what_does_not`,
`a_piece_in_a_later_list_is_found_when_the_first_fails_alignment` and
`a_hole_one_list_above_the_best_fit_is_still_placed` are the ones that would notice a placement moving.

`rustfmt --check` is not this file's gate: the worktree has no formatting workflow, and rustfmt already
wants to rewrap master's own lines (`texheap.rs:40`, `:48`). The lane's longest added line is 107
characters — the alignment assert in the second test — beside lines of 125 already in the file.

The docs gates on the committed tree: `tests/test_docs_*.py` (cli flags, design rows, links, list items,
pr template, repeated lines, repo paths, table ids, table rows) all `OK`,
`tests/test_check_no_game_data.py` `OK`, `python3 -I scripts/check_no_game_data.py` rc=0.

The verifier's four notes (the added test, the two comment sentences, and the vendored comment's first
clause corrected) changed no production behaviour, and the four arms were run again on the tree that
carries them: rc=0, 0 warnings each, and the archives still read five `larp_d3d12ma_test_*` symbols in
the tests' build and none in the plain one. The docs loop and `check_no_game_data.py` were re-run after
the record's own edits as well, and read `OK` and rc=0.

## Commits

Branch `lane/s3-texheap-refuse` on base `3138e4eb`:

| commit | what | `git show --stat` |
|---|---|---|
| `52932007` | `test(gpu/texheap)`: the three tests alone — the measured RED above | 1 file changed, 89 insertions(+) |
| `aa779bf4` | `test(gpu/texheap)`: `d3d12ma/test_shim.cpp`, its Rust side `testheap`, the `test-shim` feature and build.rs's gate, the dev-dependency that turns it on, `Cargo.lock` | 5 files changed, 158 insertions(+), 4 deletions(-) |
| `cc6390b7` | `fix(gpu/texheap)`: the two initializers, marked `larp:`; `shim.cpp`'s header note | 2 files changed, 12 insertions(+), 3 deletions(-) |
| `9ddbd3ef` | `docs(knowledge-base)`: this record | 1 file changed |
| this commit | the verifier's four notes: the fourth test (`a_hole_one_list_above_the_best_fit_is_still_placed`), `testheap`'s doc sentence on virtual against non-virtual heaps, the vendored comment's first clause corrected (the old search re-covered the best-fit list too), and this record's two "what the tests cannot see" limits | 3 files changed |

## Provenance

The vendored hunk is third-party code, read as third-party: AMD's D3D12 Memory Allocator v3.3.0 (MIT,
`LICENSE.txt` / `NOTICES.txt` beside it), which never took VulkanMemoryAllocator's fix. The fix is
VulkanMemoryAllocator `59734bb` (GPUOpen, MIT), committed 2023-06-12 for its issue #343
("Performance issues in TLSF CreateAllocationRequest When Fragmented With No Available Space"), which is
the same two lines and nothing else — checked against the upstream commit's own diff: `+2 −2`, two
initializers, no other hunk. It reaches this tree through larp `8a462bc6` (#3700), which added the
`larp:` marker, the `shim.cpp` header note, the virtual-block helpers and the three tests; the tests and
their helper shapes are ours from there, fitted to this tree's shim and its register of prose.

Line for a commit message, if the owner wants it shorter than `cc6390b7`'s:

```
VulkanMemoryAllocator 59734bb (its issue #343), via larp 8a462bc6 (#3700)
```

## What a run must read

Nothing is placed differently, so no counter of *what* was placed may move. The reading is therefore in
two halves, and the first is the one that can fail:

1. **The world-entry frame's longest single frame** — 547.3 ms in `tenlanes-1`, 435 ms in `ninelanes-2`
   (`2026-12-13-seventeen-lanes-and-the-cap.md`). The cap log says that frame is "textures and pipelines
   together; unmeasured as a split", so the split does not exist yet: what a run can show today is that
   frame coming down while the per-frame figures elsewhere hold, in a run loaded the same way.
2. **The budget line's placement figures, which must read as before** — `…; the streamed textures'
   heaps: <blocks> of 64 MB, <mb> MB in heaps of one texture …; since the last line: … <n> textures
   placed in a heap made past it, <n> given a heap of their own; of <n> streamed textures placed <n> on
   4 KiB, <mb> MB less than at 64 KiB` (`crates/larp-gpu/src/cardmem.rs` `line`). A run whose heap
   count or `past it` / `of their own` counts move has placed differently, which this change must not
   do — that, not the timing, is the falsifier.
3. **The refusal's own count or cost, which no instrument reports.** There is no counter of refusals and
   no zone around the placement call (`made`'s "texture placed in a heap" is charged after the shim
   call and times nothing), so the 300× → 1× claim is upstream's measurement and this lane's ratio test,
   not a figure a run can read. A lane that wants it needs one of: a per-heap refusal counter in
   `shim.cpp`'s `place()` printed on the budget line, or a Tracy zone around `larp_d3d12ma_texture`.

## What this lane could not verify

- **That the four tests pass.** No Windows test binary may be run here, so what is measured is that the
  test target does not build on the RED commit and does build on the change, and that the helpers are
  in the archive the tests link (5 symbols against 0). The numbers in the timing test are upstream's
  measurements on their box plus this test's own shape; the ratio they assert (32×) is a margin, not a
  measurement of this tree.
- **That the search is reached by a real placement.** `larp_d3d12ma_test_*` drives the allocator's own
  `VirtualBlock`, i.e. the same `BlockMetadata_TLSF` over a different heap object; nothing here proves
  that a pool's heaps of 64 MiB take the same path in a run. The difference is the one branch the tests
  never take: a virtual block is `IsVirtual()` **true** — an 8-byte step in the first size class, 32
  lists in it — while every heap a texture is placed in is non-virtual — a 64-byte step, 4 lists — so
  the non-virtual arithmetic is argued in §“Why no placement moves”, not tested (`testheap`'s doc
  comment says so where a reader meets it).
- **The exact cost of a refusal in this tree.** Upstream's 113 µs / 0.36 µs is their machine and their
  release file; this tree compiles the vendored C++ with the profile's own optimisation, so the ratio is
  the only portable part of it, which is why the test asserts a ratio — and that test has never been red
  here (the RED commit failed to compile), so its first real measurement is the orchestrator's run.
- **That no other pool behaviour depends on the released initializers.** A grep of the vendored file for
  `nextListIndex` / `prevListIndex` finds them only in `CreateAllocationRequest`, and the two indices
  are local to it; the change cannot reach `BlockMetadata_Linear` (`:3594`), which has its own search.

## Post-merge: the added case failed under Wine, and why

The gate ran the four `texheap::search_tests` on the merged tree and
`a_hole_one_list_above_the_best_fit_is_still_placed` **failed**: `left: 0, right: 65536` for a 65 KiB
request. The allocator was right and the test's premise was wrong. `larp_d3d12ma_test_place` frees the
piece it just placed before returning the offset, and the shim's two adjacent freed pieces
(`[64 KiB, 66 KiB]`, mask `0b11`) **coalesce** into a single 130 KiB block at 0 — a 65 KiB request
correctly lands there. The earlier test in the module avoids exactly this by keeping alternating pieces
allocated.

Fixed by keeping a hole's neighbour allocated: `[64 KiB, 8 KiB, 66 KiB]` with mask `0b101`, so the two
holes are 0 and 72 KiB apart. The test now passes (exact fit 0; 65 KiB and 66 KiB reach 72 KiB under
all three strategies; 66 KiB + 1 refused), and the coalescing lesson is in the test's doc comment.

The verifier's own note stands and is the reason the case exists at all: the class-0 adjacency argument
is still un-pinned by construction — every request the suite makes is 16–128 KiB — and what this case
adds is the skip's one dangerous edge, not the arithmetic the constants govern.

