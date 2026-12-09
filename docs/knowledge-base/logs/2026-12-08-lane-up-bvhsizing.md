# Session 2026-12-08 — lane/up-bvhsizing: upstream `e94d3ce` (packed index-buffer sizing)

Lane C of the upstream-tip import (`docs/knowledge-base/2026-12-08-upstream-tip-review.md`,
TAKE row `e94d3ce`). One worktree, one branch off master `26065db5`, one cherry-pick, one
doc commit. No cargo, no launch, no run.

## Commits

- `c08ae87c` — `fix(gpu/rt): scan all block records when sizing packed index buffers (#2282)`,
  `git cherry-pick -x e94d3ce`: **clean**, no conflict, one file, +70 −9,
  `crates/larp-gpu/src/bvh.rs` (not `src/rt/bvh.rs` — the module is top level in the crate).
- the doc commit that carries this log.

## Change

`bvh::packed_indices` sizes the host copy of a format-53 (packed) index buffer: 12-byte header,
16-byte block records, a dword per triangle, then the 16-bit indices, whose furthest placement is
`2 * max(record placement)` past the index start. The old body sized its record read with
`blocks.min(4096)`; the commit removes the cap (`vec![0u8; (blocks * 16) as usize]`, `blocks` is
header dword 0 bits 16:0, up to 131071) and moves the header+record arithmetic into a new private,
pure `packed_indices_len(d0: u32, d1: u32, records: &[u8]) -> u64`, which scans every record it is
handed. `packed_indices` reads the records from the piece's system copy
(`host::read_into`) and passes either the whole buffer or `&[]`.

Coherence, checked by reading (not by a run):

- **The `0x1FFFF` fallback survives both of its old entries.** Zero blocks: `records.is_empty()`
  short-circuits before any read and `packed_indices_len` sees `&[]`, so `furthest` is set to the
  format's maximum — the same path as before. Unreadable records: `read_into` is one
  `ReadProcessMemory` over the whole array and returns false if any page is missing, and the
  caller then passes `&[]`, which takes the same maximum path. Old and new agree on both.
- **The decode pass is still bounded by the returned length.** `DECODE` (`rt.rs:3851`) reads
  record `tri >> 21`, then `at = first + 4*words` and indices at `at + 2*(base + c)` with
  `base <= 0x1FFFF` and `c <= 0x7F`; the largest address it can touch is
  `first + 4*words + 2*0x1FFFF + 254`, which is `len - 2` for `len`'s `+ 256 + 4` tail. The
  identity holds for every `furthest` the function can return, including the fallback.
- **No caller kept the old length.** `packed_indices` has exactly one caller, `rt.rs:2801`, which
  uses it for `copy_of(ib, len)` and for `0 => Refusal::Unreadable`; the value is not cached,
  stored or derived from anywhere else. The decoded destination is sized from `triangles`
  (`decoded_indices`), not from this length. The diagnostics probe `packed()` (`rt.rs:4596`)
  re-reads the header itself and is unaffected.
- **A larger length can only be safe-direction.** `copy_of` requires `Shadow::left(at) >= len`
  and otherwise refuses (`Refusal::NoCopy`, counted); so a length that grew past what the copy
  covers turns a silent under-copy into a counted refusal, never into a read past the copy.

## Purity / host-testability

`packed_indices_len` is pure: three values in, `u64` out, no `crate::host` call, no global, no
allocation. Its test logic is host-testable in that sense — **but `larp-gpu` is a Windows-target
crate** (`windows`/`windows-sys` deps plus a `build.rs` that compiles D3D12MemAlloc.cpp), so a
host `cargo test -p larp-gpu` dies inside `windows-future` on a target error, not a test failure.
The unit test is therefore a Windows test binary run under Wine by the orchestrator; it was not run
here, on the host or otherwise.

## Tests the commit adds

Both in a new `#[cfg(test)] mod tests` at the end of `bvh.rs` (top level of the `bvh` module, so
the paths are as written):

- `bvh::tests::packed_indices_len_preserved_within_old_cap` — 100 records, the furthest placement
  in record 30; asserts the full length against a hand-computed expression. Pins "identical for
  every buffer the old cap handled".
- `bvh::tests::packed_indices_len_scans_past_4096_records` — **5000 records, the furthest
  placement in record 4500**, i.e. past the old 4096-record window; asserts the length reaches it
  (`2 * 0xFFFF` in the sum) and that the literal total is 251342 (the pre-fix capped scan gave
  120272, as the commit message states). This is the >4096 case, so **no second commit was
  needed**; the arithmetic was re-derived by hand — `12 + 16*5000 + 4*10000 + 2*0xFFFF + 256 + 4
  = 251342`, and with `furthest = 0`, `120272`.

## Gate command (the orchestrator's, not run here)

```sh
cd <repo>/worktrees/up-bvhsizing && \
WINEPREFIX="$HOME/.hermes/cache/scratch/wine-bvhsizing" WINEDEBUG=-all \
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine \
cargo test --locked -p larp-gpu --lib --target x86_64-pc-windows-msvc -- bvh::tests
```

Expected for the new filter: `running 2 tests` and `2 passed; 0 failed`. A filter that reports
`0 tests` is a gate failure, not a pass. The full serial is the orchestrator's own baseline for
this head plus these two — upstream's `274 passed` in the commit message is upstream's tree, not
ours. `--target x86_64-pc-windows-msvc` must be on the command: the runner variable alone builds
for the host and dies in `windows-future`.

## The log token this needs — and does not have

**There is none.** `packed_indices` logs nothing, the diagnostics `packed()` probe knows
`head & 0x1FFFF` but prints only when a read fails, and the per-run diagnostics summary line
(`rt.rs:4835`) counts "packed index buffers decoded N" — buffers, not their block counts. Nothing
in a normal or a diagnostics run can say whether the title's packed index buffers exceed 4096
block records, so the review's open question ("whether the title exceeds 4096 block records")
stays open after this import.

The token that would answer it is a line naming `blocks` per buffer — but `packed_indices` runs
per build geometry, so a per-call `INFO` would flood a run (INFO is the release cap). The honest
shape is a once-per-buffer-or-once-per-process maximum: e.g. a `max(blocks)` counter carried on
the frame/diagnostics line (`… packed index buffers: N decoded, most M block records`) plus an
INFO line the first time a buffer over 4096 records is seen. That is a separate change with its
own witness rule, not part of this cherry-pick, and it is the prerequisite for ever measuring
this lane on the box.

## Unverified

- No test was run, host or Wine. The RED quoted in the commit message (120272 → 251342) is
  upstream's; only its arithmetic was checked here, by hand, and it holds.
- No launch: whether the title ever exceeds 4096 block records, and what the change costs at
  run time, is unmeasured.
- Whether `copy_of` ever refuses on the larger length in a real run is unmeasured (the refusal is
  counted, `Refusal::NoCopy`).
- The reviewer's own verdict (fresh context) has not happened yet for this lane.

## Risk

- **The stated failure mode is not reachable through our decode pass.** `DECODE` names its record
  with the triangle dword's block field, `tri >> 21` — 11 bits, so records 0..2047 only — while
  the length now bounds placements drawn from records up to 131071. Every record a triangle can
  select was already inside the old 4096-record window, so the old length already bounded every
  read the shader makes. On this tree the commit is a bound widened past anything that can use it:
  the observable effect is the opposite direction from the message's — a **larger** `copy_of` for
  buffers with more than 4096 records (up to ~256 KiB more copied per such geometry (2 x 0x1FFFF bytes; the ~2 MiB figure is the host-side record array, not the copy)), which can turn
  a previously accepted geometry into a counted `Refusal::NoCopy` when the piece copy does not
  reach the furthest placement. Nothing regresses in correctness terms; the risk is a new refusal
  on the one input class the fix touches. If the intent was to protect a reader that *does* use
  records past 2047, that reader is not in this tree.
- **Allocation and read cost.** Up to `0x1FFFF * 16 = 2,097,136` bytes of zeroed `Vec` per call
  (was at most 64 KiB), and the record read is a single all-or-nothing `ReadProcessMemory`, so one
  unreadable page anywhere in the record array now discards the entire scan and falls back to the
  maximum placement. Over-size is the safe direction, but it is a bigger copy than the records
  actually justify.
- **Coverage gap.** Neither test pins the caller's read size — `packed_indices`'s `blocks * 16` is
  untestable without title memory, so a future edit that re-added `min(4096)` *there* would pass
  both tests. Both tests drive `packed_indices_len` only. The `&[]` → `0x1FFFF` fallback is also
  untested, as is a partial (non-multiple-of-16) record slice.
- **Doc mismatches to correct on integration:** the tip review lists this cherry-pick as "clean —
  2 files" (it is one file) and says "Log `blocks` once so we learn whether the title exceeds
  4096", which the commit does not do (see the token section). The review's table is the
  orchestrator's to amend; this lane did not touch it.
