# Lane s5-rtas-barriers — a structure copy waits on the copy stage under Wine

Branch `lane/s5-rtas-barriers`, worktree `worktrees/s5-rtas-barriers`, cut from master `c0940b50`.
Four commits: the tests alone (the measured RED), the change, this record, and the verifier's notes on it.
Port of upstream `7ef5a17b` (#5996, `fix(gpu): add RTAS copy-stage barriers on Wine`).

Nothing was launched, no Windows test binary was built or run (a lane may not), no game data was read or
written, nothing merged or pushed, and `AGENTS.md`, `TODO.md`, the register and the tracker are untouched —
S5's row (`docs/knowledge-base/work-register-2026-12-13.md`) still reads `queued`, and this is the text it
gets instead.

## Why this lane

Host ray tracing is live on this box: the series-x profile asks for it, the layer places acceleration
structures every frame (`layer: ray-tracing structure builds` in the card-times line), and `rt::copied` is
the path a compaction or a clone takes (`host ray tracing, the title's calls per frame: builds <n>,
rehydrates <n>, copies <n>; compaction copies <n>`). A copy on the card bracketed only by UAV barriers on
the structures, on a driver that does not order the copy stage from those, is the kind of hole that presents
as an entry-frame device removal (`host GPU device removed after a submission of <n> lists`).

## The barrier's exact shape

Two waits of the layer's own, recorded through `barriers::wait` like its other waits — one global barrier
each, one call, counted and (under `diagnostics`) named in the dump's ops file:

| wait | sync before (`Global::sync[0]`) | sync after (`sync[1]`) | access before | access after |
|---|---|---|---|---|
| `Wait::StructureCopyBefore` | `0x80_0000 \| 0x100_0000` (BUILD_RTAS \| COPY_RTAS) | `0x100_0000` (COPY_RTAS) | `0x8000` (RTAS_WRITE) | `0x4000` (RTAS_READ) |
| `Wait::StructureCopyAfter` | `0x100_0000 \| 0x80_0000` | `0x1` (ALL) | `0x8000` (RTAS_WRITE) | `0` (COMMON) |

- **Before the copy**: everything that built or copied a structure before it (write) is ordered against the
  copy's *read* of its source, and the copy itself is named by `SYNC_COPY_RAYTRACING_ACCELERATION_STRUCTURE`
  — the bit vkd3d-proton turns into Vulkan's acceleration-structure copy stage.
- **After the copy**: the copy's write, and earlier builds, before anything that follows on the queue. The
  after-side producer is the write, not COMMON: a global barrier whose access before is any (COMMON) must
  name what follows by its sync, and here what follows is not known to the recorder.
- The constants are `SYNC_BUILD_RTAS = 0x80_0000`, `SYNC_COPY_RTAS = 0x100_0000`,
  `ACCESS_RTAS_READ = 0x4000`, `ACCESS_RTAS_WRITE = 0x8000`, private to `barriers.rs` like the other stage
  bits there (`SYNC_DEPTH_STENCIL`, `ACCESS_DEPTH_STENCIL_WRITE`).
- Sites: `stats::SITE_STRUCTURE_COPY_BEFORE = 34`, `SITE_STRUCTURE_COPY_AFTER = 35`, `COUNTERS` 34 → 36;
  the frame's barrier line now reads `… {:.1} after copies on the card, {:.1} before and {:.1} after copies
  of ray-tracing structures, {:.1} before the dump's copies, …`. Both are new numbers, so they do not
  collide with a site the tree already had; neither is named in `passes::by`, though, so both fall into its
  `BARRIER_OTHER` bucket and the pass report's "other" count gains them — as upstream leaves it. A run
  reading the pass report must not take that rise for something going wrong.
- **Under Wine only.** `rt::structure_copy_wait` asks `structure_copy_barriers(crate::host::on_wine())`;
  on Windows nothing is recorded and the UAV barriers around the copy stay as they were.

The two call sites in `rt::copied` are the ones upstream used: after `l.noted_barrier()` and before the
first `uav_barrier_for(&from_resource)` + `CopyRaytracingAccelerationStructure`, and after the second UAV
barrier block (the write of the destination) and before `l.keep(&from_resource)`.

## What the brief's "identical file" was not

`barriers.rs` is **not** identical to upstream `7ef5a17b`'s parent: the two copies differ in 493 lines (82
this tree has and upstream's parent does not, 411 the other way), or 428 against `7ef5a17b` itself (20 and
408, once upstream's own hunk is in). The parts this hunk
touches are identical in shape (the sync/access constant block, `Wait`, `Wait::global`, `name`, `site`, the
`stats` table and the barrier line), but upstream's parent carries four things this tree's base does not:
`after_side` (the ID-1417 after-side of a title texture entry), `scope_cut` (the per-list cut it implies),
`subresource_in_range` and `resolve_subresource_layout`. This tree's `side()` also writes the same
normalisation as two branches instead of one, with the same result. So the hunk was lifted from **our**
file's shape rather than pasted: same two `Wait` arms, same names, same sites, same stats line, fitted to a
`site()` whose other arms are byte-identical to upstream's and a `global()` that is identical.

`rt.rs` drifts ~11 lines from upstream's parent, and in exactly the place the hunk lands: our `copied` has
no `pre_targets`/`pre_barriers`/`note_rt_write` (upstream's parent records a list of pre-copy UAV barriers
and marks the list's read/write; this tree records one barrier, inline), and our structure carries no
`build_flags`/`geom_sig`. The hook points therefore name our lines, not upstream's, and the change is two
lines at each side either way.

## The measured RED

Commit `0d893bf3` — the two tests alone, ahead of the change they pin:

| test | what it pins |
|---|---|
| `barriers::tests::structure_copy_waits_name_the_copy_stage` | the four bits against the `windows` crate's own `D3D12_BARRIER_*` values (so a transposed hex literal fails), and the before/after globals: the producer set covers build and copy of a structure, the consumer is the copy stage before and ALL after, with write → read before and write → COMMON after |
| `rt::structure_copy_tests::a_structure_copy_records_its_waits_under_wine_only` | the gate, as far as it can be held without a device: `structure_copy_barriers(true)` and not `structure_copy_barriers(false)`, i.e. the predicate is not inverted and not constant |

`cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` on that commit: **rc=101, 17
errors, lib test target only**, no warnings:

```
error[E0432]: unresolved import `super::structure_copy_barriers`
   --> crates/larp-gpu/src/rt.rs:3731:9
    |
3731 |     use super::structure_copy_barriers;
     |         ^^^^^^^----------------------- no `structure_copy_barriers` in `rt`

error[E0425]: cannot find value `SYNC_BUILD_RTAS` in this scope        (×3)
error[E0425]: cannot find value `SYNC_COPY_RTAS` in this scope         (×6)
error[E0425]: cannot find value `ACCESS_RTAS_READ` in this scope       (×2)
error[E0425]: cannot find value `ACCESS_RTAS_WRITE` in this scope      (×3)

error[E0599]: no variant, associated function, or constant named `StructureCopyBefore` found for enum
              `barriers::Wait`
error[E0599]: no variant, associated function, or constant named `StructureCopyAfter` found for enum
              `barriers::Wait`

error: could not compile `larp-gpu` (lib test) due to 17 previous errors
```

The RED is a compile failure, not an assertion: the tests cannot *run* here (below), which is how this
tree's lanes record a RED for a Windows-target crate.

## Gates

From the worktree root, the brief's xwin environment (`CC_x86_64_pc_windows_msvc` /
`CXX_x86_64_pc_windows_msvc` through `scripts/clang-cl-xwin`, `AR_x86_64_pc_windows_msvc=llvm-lib`,
`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`, the three `LIB` paths), `CARGO_BUILD_JOBS=1 nice
-n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`, `--locked`, no `CARGO_TARGET_DIR`, and no `leotux*`
unit active:

| gate | tree | result |
|---|---|---|
| `cargo check -p larp-gpu --target x86_64-pc-windows-msvc --tests` | `0d893bf3` (RED) | **rc=101**, 17 errors (above), lib test target only |
| the same | `46e82452` (the change) | **rc=0**, 0 warnings, 0 errors, first run `Finished … in 17.57s` |
| the same, `--features diagnostics` | `46e82452` | **rc=0**, 0 warnings, 0 errors, first run `Finished … in 30.26s` |
| the same without `--tests` | `46e82452` | **rc=0**, 0 warnings |
| the same without `--tests`, `--features diagnostics` | `46e82452` | **rc=0**, 0 warnings |
| the Windows test binary, and any run of the two tests | — | **not run** (a lane may not; the orchestrator gates) |

All four green arms were re-run after the record was written (the crate identical to `46e82452`'s), each
forced past its fingerprint so it printed `Checking larp-gpu`: **rc=0, 0 warnings, 0 errors** in 5.61 s
(`--tests`), 7.38 s (`--tests --features diagnostics`), 2.21 s and 3.79 s (the two without `--tests`). The
17.57 s / 30.26 s above are those two arms' first runs, before the dependencies were warm; the source is
the same. A lane's gate log must be written to its own path — a first attempt at this table wrote to a
shared name under `/tmp` and read another lane's run back, which is why the figures here are from per-arm
logs in the session's scratch directory.

The tests' names, for the gate run: `barriers::tests::structure_copy_waits_name_the_copy_stage` and
`rt::structure_copy_tests::a_structure_copy_records_its_waits_under_wine_only`.

`rustfmt --check` is not this file's gate: the worktree has no formatting workflow and master's own lines
already do not pass it. The added lines follow the file's wrapping; the longest is the `assert_eq!` over
`D3D12_BARRIER_SYNC_COPY_RAYTRACING_ACCELERATION_STRUCTURE`, 107 characters, beside lines of 125 already
in the file.

The docs loop is a gate, and it caught this page twice: `tests/test_docs_cli_flags.py` reads any word opening
with two dashes in a page as one of *this tree's* flags, so a `git` option quoted in prose (the one that
counts lines changed between two files) failed the run until the sentence was rewritten without it — and so
did a sentence that described the rule by example. Say it in words, or inside a fence.

## Commits

Base `c0940b50`, branch `lane/s5-rtas-barriers`:

| commit | what |
|---|---|
| `0d893bf3` | `test(gpu/rt)`: the two tests alone — the measured RED above |
| `46e82452` | `fix(gpu/rt)`: the two `Wait` arms, the four bits, the sites and the stats line; `rt::copied`'s two call points and the Wine gate |
| `82ef4750` | `docs(knowledge-base)`: this record |
| this commit | the verifier's five notes (`barriers.rs`'s diff figure, the caller unpinned, the four gate arms, the diagnostics-only line, the `noted_barrier` citation) and the `BARRIER_OTHER` line |

## What a run must read

1. **No device removal at world entry, across runs.** The falsifier is the layer's own line —
   `host GPU device removed after a submission of <n> lists` (or `… while <what> waited for the card`) and,
   with it, the aftermath/DRED report. A run that reaches the world with none of those, twice, is the
   evidence; one that still loses the device there says the copy stage was not this frame's cause (or not
   its only one).
2. **`copies` unchanged or better.** The ray-tracing report's `the title's calls per frame: builds <n>,
   rehydrates <n>, copies <n>; compaction copies <n>` must not fall, and
   `host ray tracing, vertex positions: … per frame: copies written <n> … copies refused (no room) <n>`
   must not rise: a copy that stops being made is a structure that is not compacted, which this change
   must not cause.
3. **The new barriers are there at all, and only under Wine.** The frame's barrier line must read
   `… <n> before and <m> after copies of ray-tracing structures …` with `n` and `m` close to the copies
   per frame of item 2 (each copy records one of each), and on Windows the same fields must read `0.0`.
   If `n` stays `0.0` under Wine the hook is not being reached — that, not the device, is the first thing
   to check, because `copied` returns early for a structure the map does not hold. That line is printed by
   `barriers::stats::report`, which only a `#[cfg(feature = "diagnostics")]` call site reaches
   (`host.rs:16061`), so it exists in a diagnostics build only — a plain run cannot read item 3 at all,
   while items 1 and 2 need no feature.

## What this lane could not verify

- **That the two tests pass.** No Windows test binary may be built or run here, so what is measured is that
  the test target does not build on the RED commit and does build on the change, both arms and both feature
  sets, warning-free.
- **That the barrier changes anything on this box.** Upstream's fault is an NVIDIA driver's: an MMU fault at
  an address never mapped, under loads that compact many structures. This box is RADV on RDNA 2, where the
  copy may already be ordered behind the UAV barrier and the same run would read identically before and
  after. Nothing here can show vkd3d-proton's translation of
  `D3D12_BARRIER_SYNC_COPY_RAYTRACING_ACCELERATION_STRUCTURE` into the SPIR-V/Vulkan copy stage; that is
  upstream's reading of vkd3d-proton and is taken on their word.
- **That the two globals are legal to record.** The D3D12 rules the rest of `barriers.rs` obeys — a global
  barrier whose access before is any (COMMON) must name what follows, NONE pairs only with NO_ACCESS — are
  respected by construction here (neither side is COMMON as a producer), but no Debug Layer or vkd3d-proton
  validation ran over the recording, and no run has.
- **That the gate test pins the caller.** It does not, and this is the one place a reader could over-read
  it. `structure_copy_barriers` is `|wine| wine`, and the test calls it directly with `true` and `false`:
  what it pins is that the predicate is not inverted and not constant — nothing about the caller. That
  `structure_copy_wait` passes `crate::host::on_wine()` is read at `rt.rs:3762`, not tested, and mutating
  that call to `if true` keeps both tests green. The caller cannot be held without a device
  (`structure_copy_wait` needs a `HostList`), so it is review's to keep. The substantive half of the
  decision is in `barriers.rs`, where the stage and access bits are pinned against the `windows` crate —
  that half a mutation does fail.
- **Nothing about double `l.noted_barrier()`, because there is nothing to it.** `barriers::wait` calls
  `list.noted_barrier()` itself, so a recorded structure wait marks the list twice at that point — and
  `noted_barrier` is one `bool` store (`host.rs:13440`, `self.has_barrier.store(true, Relaxed)`), so the
  second store writes what the first did. It was never a caveat; the citation is why.
