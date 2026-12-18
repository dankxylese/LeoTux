# Lane s30-inplace-objects — in-place uploads for buffer objects and taken buffers (T30-36; room-exit dig lever 2, gap-defaults dig lever 5)

Branch `lane/s30-inplace-objects`, worktree `worktrees/s30-inplace-objects`, cut at master `fc90f848`
(code `9c079212`). Brief: `../run-dirs/fleet/2026-12-18-room-exit-dig.md` §(e)2 and
`../run-dirs/fleet/2026-12-17-gap-defaults-dig.md` §(d)5 and §(d)6. The digs found 26.5 MB/frame of
buffer-object (18.3–18.5 MB, ~70–77 copies) and taken-buffer (8.2 MB, ~10 copies) uploads on the copy
queue, every submission waiting on the copy fence (`Host::behind_copies`, `host.rs:9609-9632`): the
copy-queue wait is 1.536 ms steady (2.617–2.824 ms at the room exit), the largest remaining steady gap.

Nothing was launched: no game run, no Wine, no Windows test binary. `TODO.md`, the work register, the
tracker and `performance.jsonl` are untouched; nothing merged or pushed; no game data in any file here
or in the diff; `crates/larp-shader` and `shader_cache.rs` are untouched. `systemctl --user list-units
'leotux*' --state=active --no-legend` was waited out until empty before each cargo command (the
orchestrator's reference arms `ref-default-1`, `ref-fed-off-1`, `ref-ahead-off-1` ran during the
session; both cargo checks ran with no unit active).

## 1. Investigation: the fed heap's in-place path, and whether it covers these copies

**How `LARP_FED_GPU_UPLOAD` works (`crates/larp-gpu/src/heapfeed/direct.rs`, `heapfeed.rs`).** The
fed graphics heap's card buffer is made in a CPU-mapped `D3D12_HEAP_TYPE_GPU_UPLOAD` heap
(`Shadow::fed_copy`, `host.rs:20111 fed_buffer_in_gpu_upload_heap`; gated by the switch and
`D3D12_OPTIONS16::GPUUploadHeapSupported`). The heap is cut into 64 KiB stripes with two submission
marks each: `COPY` (the submission whose cut took the newest queued copy into the stripe, or `PENDING`
while it waits for a cut) and `DIRECT` (the first submission that can see the stripe's newest write in
place, i.e. the one after the newest cut when the write was decided). `may_write(copy, direct,
finished, cut)` allows a write in place only when `copy <= finished` (the queued copy has run) and not
`direct > finished && direct <= cut` (its first viewer has not finished). Every `Host::submit` calls
`heapfeed::cut(number)` **after** its last take of the fed copies (`host.rs:12769`, and `execute_own`
at `:12258`): under the feed's lock it raises `CUT` to `number`, opens a new epoch, and waits for the
bytes of every write in place decided before it (`EPOCH`/`WRITING`/`wait_written`); `CutExecuted`
calls `heapfeed::executed(number)` after the lists are handed to the card, closing the post-cut
window (`CUT > EXECUTED` refuses in-place writes, because a write stamped `CUT+1` would land ahead of
the cut submission's GPU reads). Writes are serialized in decision order by a `WRITE_ORDER` mutex,
and the bytes land with an `SFENCE` (x86-64) before the epoch is released; a queue announcement
(`Feed::queue`) marks its stripes `PENDING`, and `drain_for_send` calls `direct::sent(.., number)` on
the take. This is proven in the tree (`fed-upload-1`: 90.78 % of ranges in place; `dense-default-1`:
90.29 %).

**Can the same mechanism cover buffer objects and taken buffers?** Yes, with one adaptation: these
are many copies, not one heap, and every upload rewrites the **whole copy** (`owned_upload` reads
`shadow.len` bytes into the copy). So the unit of marking is the copy itself, not a 64 KiB stripe:
each `Shadow` carries `in_place: crate::inplace::Copy` (a CPU mapping and `COPY`/`DIRECT` atomic
marks, `PENDING` first). The ordering lock is the existing `OWNED_SENDS` mutex that already serializes
`owned_upload`, `owned_sends` and the first-send path (`first_sends`), so the cut is taken under it
in `shadow::cut(number)` and the marks advance under it in `owned_upload`/`owned_sends`. The same
rules hold: a queued copy pins the copy to the submission whose cut took it until that submission has
finished; an in-place write pins the first submission that can see it; a write while the copy is
pending, while its first viewer is in flight, or in the post-cut window is queued exactly as today.
The first upload of a new copy starts `PENDING` and is queued (conservative; no change to the first
use path), and readback objects' copies (`crate::copyback`) stay on the old path.

**Coherency, stated plainly.** The copy's card buffer is GPU-readable memory in a `GPU_UPLOAD` heap
the CPU maps. A write in place is made on the title thread, then (a) `cut` for the next submission
waits until the bytes have landed and the `SFENCE` has drained the write-combining buffers before its
lists are handed to the card, and (b) the `DIRECT` mark is `cut + 1`, so no second write may land in
that copy while the submission that first sees it is cut and unfinished (it is queued instead). A
write whose decision follows submission `n`'s cut (post-cut window, `CUT > EXECUTED`) is refused in
place and queued, because its bytes would otherwise become visible to `n`'s lists as they are handed
over. The queued path is unchanged: staging cut, `CopyBufferRegion` on the copy queue ahead of the
submission, `Host::behind_copies` wait. As with the fed heap none of this is visible to the title's
barriers: these copies are in `COMMON` state, buffers only, and the layer's own copy path already
wrote them through the copy queue; a shader write to a buffer object leaves its class (`Shadow::
gpu_writes`) and a taken buffer's CPU writes are the title's ring rule (`host.rs:9027-9032`).

**What was built (the full path for both classes).** `crates/larp-gpu/src/inplace.rs` holds the
per-copy marks, the pure `decide`/`may_write` logic, the cut/epoch/write-order state and the counters;
`Shadow::uploaded_copy` (buffer objects) and `Shadow::owned_copy` (taken buffers, not readback
objects, not windows/other GPU-owned copies) make the copy via the new
`Host::inplace_object_buffer` (a `D3D12_HEAP_TYPE_GPU_UPLOAD` heap of the copy's size + a placed UAV
buffer mapped whole, the same creation path as the fed heap) when `LARP_INPLACE_OBJECTS` is on and
the device reports `GPUUploadHeapSupported`; otherwise the old allocation is used and the copy stays
unmapped. The copy is written in place in `shadow::owned_upload`/`write_in_place` (reading title
memory with `read_title`, `bufobj::sent`/`OWNED_UPLOADS` counted as before) or queued through
`owned_upload_held` (which marks `PENDING` and counts the queued reason). `shadow::cut` and
`shadow::executed` are wired beside `heapfeed::cut`/`heapfeed::executed` at `host.rs:12258/12769` and
`CutExecuted::fire` (both `Host::submit` paths and `execute_own`, which advances `STARTED` and must be
a cut for the same reason as the fed path). A `LARP_INPLACE_OBJECTS` start line reports the switch
and capability; a per-frame line beside the copy queue's prints in-place counts/bytes per class and
queued reasons, when anything was counted (nothing with the switch off).

**What remains / limits.** (i) First uploads are still queued by design; only later writes go in
place (the marks start `PENDING`). (ii) A mapped copy takes a `GPU_UPLOAD` heap of its own instead of
a range in a shared slab (`LARP_COPY_SLAB`) — creation cost and heap count are not measured here.
(iii) Readback objects and window copies stay on the old path. (iv) The copy's `behind_copies` wait
still exists for whatever is queued (pieces, fed heap, first uploads, fallbacks), so the remaining
copy-queue wait after this lane is the pieces/fed tail (room-exit dig lever 2's other half, not this
lane). (v) There is no `LARP_FEED_CHECK`-style read oracle for these copies; a coherency/correctness
run is owed (the marks are the same proof as the fed path, not a separate check).

## 2. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `cf63c55c` | `test(larp-gpu): pin the in-place decision for buffer objects and taken buffers` | 2 files (`crates/larp-gpu/src/shadow.rs`, `crates/larp-gpu/src/host.rs`), **69 insertions(+)** |
| `3c885d9d` | `feat(larp-gpu): write buffer objects' and taken buffers' copies in mapped GPU_UPLOAD memory` | 7 files: `crates/larp-gpu/src/inplace.rs` (new, 359), `host.rs` (+95), `shadow.rs` (+213/−25), `lib.rs` (+3), `perf_flags.rs` (+13), `pipeline/manifest.rs` (+10/−1), `docs/environment-variables.md` (+1); **694 insertions(+), 26 deletions(-)** |
| `1087afc5` | `docs(knowledge-base): the record for lane s30-inplace-objects` | 1 file, **174 insertions(+)** |
| this file's commit | `docs(knowledge-base): correct the record's commit counts` | 1 file, this record |

## 3. The RED

The test-only commit `cf63c55c` adds `shadow::inplace_tests` (the pure `decide` truth table and the
`Copy` mark transitions) and `host::inplace_objects_line_tests` before `crate::inplace` or
`inplace_objects_line` exists. `larp-gpu` is a Windows-target crate and has no Linux host build, so
the predicted RED at `cf63c55c` is the `--tests` compile failing with E0433 (could not find `inplace`
in `crate`, from the import `use crate::inplace::{Copy, Decision, Queued, decide};` in `shadow.rs`)
and E0425 (cannot find function `inplace_objects_line` in `host.rs`); the lane does not run Windows
test binaries. At `3c885d9d` both cargo check arms compile the tests (shape checked by cargo check;
the assertions are owed to the Wine gate, below). The decision table pins: unmapped → `Queued(Unmapped)`,
`PENDING`/unlanded copy → `Queued(CopyPending)`, a cut first viewer unfinished →
`Queued(InFlight)`, post-cut → `Queued(PostCut)`, otherwise `InPlace`; and that `sent` pins the copy
to the submission, `wrote` to `cut + 1`, `queued` back to `PENDING`.

## 4. Gates

Environment exactly as the common brief (`x86_64-pc-windows-msvc`, `clang-cl-xwin`, `llvm-lib`,
`lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`, `rustup run
1.98.1-x86_64-unknown-linux-gnu`), from the worktree root with no `leotux*` unit active:

| gate | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | `Finished \`dev\` profile [unoptimized + debuginfo] target(s) in 4m 12s`, `EXIT:0`; `grep -ic warning` on the captured log: 0 |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | `Finished \`dev\` profile [unoptimized + debuginfo] target(s) in 31.38s`, `EXIT:0`; `grep -ic warning` on the captured log: 0 |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 scripts `OK` (8, 4, 4, 7, 3, 2, 2, 3, 2, 2, 14 tests) |
| `python3 -I scripts/check_no_game_data.py` | `exit=0` (no output) |

## 5. What could not be verified (owed to the orchestrator)

- **Windows test binary:** `cargo test -p larp-gpu` under the Wine gate, including
  `shadow::inplace_tests::a_mapped_copy_is_written_in_place_only_when_its_marks_allow`,
  `shadow::inplace_tests::a_copys_marks_move_with_its_cut_and_its_queue`,
  `host::inplace_objects_line_tests::the_inplace_objects_line_reports_the_switch_and_the_capability`,
  and `inplace::tests::a_pending_copy_keeps_the_copy_queued` /
  `a_submission_in_flight_that_sees_the_copy_keeps_it_queued`. No Windows test binary was run here.
- **A run with `LARP_INPLACE_OBJECTS=1`** owes: the start line `LARP_INPLACE_OBJECTS is on:
  GPUUploadHeapSupported=true … written in place …` (or the `GPUUploadHeapSupported=false` fallback
  line, and no `LARP_INPLACE_OBJECTS:` warnings); the per-frame line `the buffer objects and taken
  buffers written in place (LARP_INPLACE_OBJECTS=1) …` showing both classes in place and the queued
  counts small; the copy queue line's `of buffer objects` and `of taken buffers` classes falling
  toward zero and the `behind a wait for the copy queue` time falling; **picture clean, no device
  removal**; same-route draws/pass mix as the control. The marks are the fed path's discipline, but
  there is no `LARP_FEED_CHECK`-style oracle for these copies, so a coherency/correctness run is owed
  (a run with the switch on and one off on the same route, and a byte/shadow comparison path if one
  is built).
- **Predicted effect (unmeasured here):** copy queue 27–30 MB/frame → ~4–5 MB (pieces + fed tail),
  exposed copy-queue wait ~2.6–2.8 ms at entry → ~0.2–1.0 and ~1.5 steady → ≤0.84 (the dig's numbers);
  `preparing` and `snb` fall with those copies no longer sent. The readback objects, first uploads and
  fallbacks keep their copies on the queue.

## 6. What the fresh-context verifier should check

- The mark rules against `heapfeed/direct.rs`: `Copy::sent` pinned to the submission whose cut took
  the send in `owned_sends` (under `OWNED_SENDS`); `wrote(cut)` sets `direct = cut + 1`; `queued()`
  sets `PENDING` in `owned_upload_held` for every queued upload of a mapped copy; `decide` refuses
  in place when unmapped, copy pending, first viewer in flight (`direct > finished && direct <= cut`),
  or post-cut (`CUT != EXECUTED`). Check the cut is taken under `OWNED_SENDS` after the take
  (`shadow::cut` at `host.rs:12769`, `:12258`) and `executed` fires on every path past it
  (`CutExecuted::fire`), and that both are gated on `in_place::in_use()` so the switch off leaves
  master's behaviour and lines.
- `owned_upload`: decision, `write_order` and `writing(1)` are taken under `OWNED_SENDS`; the lock is
  dropped before the bytes are read/written; `written(epoch, 1)` releases the epoch and drops
  `WRITE_ORDER`; `read_title` writes the mapped memory (never read back; diagnostics hashes beside).
  No lock order inversion (never `OWNED_SENDS` while `WRITE_ORDER` is held).
- `Shadow::owned_copy`/`uploaded_copy`: mapped only when `perf_flags::inplace_objects()` and
  `inplace_object_buffer` succeeds; readback objects and window/other owned copies unmapped;
  `_inplace_heap` kept with the copy and dropped after `buffer`; fallbacks construct exactly master's
  buffers/slabs; the copy's name/counters unchanged.
- The new switch: `perf_flags::inplace_objects`, `RUNTIME_ONLY`, `CODE_READS` (sorted) and the two
  manifest test lists; the `docs/environment-variables.md` row (no bare `--flag` tokens); the docs
  gates above.
- One honest caveat to inspect: `owned_upload` reads title memory after releasing `OWNED_SENDS`
  (serialized by `WRITE_ORDER`), as the fed heap writes after dropping its feed lock; the decision
  order and the bytes' landing order match. The post-cut window and the cut wait are the same proof
  as `heapfeed::direct`; there is no new coherency oracle.
