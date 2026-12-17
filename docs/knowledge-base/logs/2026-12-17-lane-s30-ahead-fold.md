# Lane s30-ahead-fold — fold the layer's ahead lists into the submission's ExecuteCommandLists (T30 lever 2)

Branch `lane/s30-ahead-fold`, worktree `worktrees/s30-ahead-fold`, cut at master `3ebd9509`.
Task: the gap-defaults dig (`../run-dirs/fleet/2026-12-17-gap-defaults-dig.md` §(d) lever 2) — the
layer's own "sent ahead" lists (`object_send`, `mips_send`, `texture_drain`'s uploads, the readback
lists of `small_send`/`small_and_heap_send`) each go to the graphics queue as their own
`ExecuteCommandLists` call and each is its own submission in `cardzones` `between` accounting. Fold
the ones already ordered ahead of the submission's lists into the submission's one call as its
`lists[0..k]`, removing their separate submit boundaries.

Nothing was launched: no game run, no Wine, no Windows test binary. `TODO.md`, the work register,
the tracker and `performance.jsonl` are untouched; nothing merged or pushed; no game data in any
file here or in the diff. `systemctl --user list-units 'leotux*' --state=active --no-legend` was
empty before every cargo command below. `crates/larp-shader` and `shader_cache.rs` are untouched.
No new switch: per the brief's preference the change is behind none (no manifest/environment row).

## 1. What changed

- **Fold scope (`host.rs`, `AheadFold` / `AHEAD_FOLD`):** a thread-local scope holds the closed ahead
  lists, in the order recorded, plus post-send host work to run once the submission's one
  `ExecuteCommandLists` call has been queued. Started for a `Host::submit` that is `late` and on the
  graphics queue (the default `LARP_SUBMIT_AHEAD` path), and for `Host::execute_own` (the present's
  copy's `object_send`). The synchronous path (`late == false`, `LARP_GPU_TIMING`) and every compute
  queue submission keep the old immediate per-list sends.
- **Producers:** `Host::send_ahead` closes each small ahead list and, when folding, keeps it instead
  of calling `cardcalls::execute`; otherwise executes on the graphics queue as before. `object_send`,
  `mips_send`, `texture_drain` and both readback-list sites use it, mark their list with
  `cardzones::layer_folded` instead of `layer(..., true, ...)` when folded, and skip their own
  `card_sent` (the submission's / present copy's single `card_sent` covers the one call).
  `keep_small` still holds each list and its lease until the submission number finishes (`FINISHED`).
- **One call (`host.rs` `Host::submit`):** at the late send the folded lists are taken and prepended
  to `lists` by `aheadfold::prepend` (pure `std`), shifting `ends` (and `firsts`) by the folded
  count; `send_groups` then sends the one call with its group signals and final fence. In
  `execute_own` the folded `object_send` list is prepended to the present copy's list in the same
  `send_lists` call.
- **Send fence for compute safety:** when a late graphics submission folded at least one list,
  `sends_signal` is not called before the lists (its signal would be queued ahead of the folded
  sends); instead the submission's own final fence (after its one call) is stored as `sends_at` once
  `send_groups` returns, and `sends_made` is cleared. Every compute submission from there on waits
  behind that fence (`Host::compute_lists`). With nothing folded, the old separate `sends_signal`
  stays. The decision is the pure `aheadfold::sends_signal_after_lists`, pinned by tests.
- **Deferred host publishes (`host.rs`):** for folded `mips_send` and `texture_drain`, state that
  told other threads the copies were on the queue is run after the submission's call instead of
  before it: `mips_send` defers `Hosted::drained`, `Hosted::set_sent`, `texevents::handle_sent`,
  `mips::sent`, `slots_showing_batch` / `mips::remade` / `texsend::shown` / `descriptor::remake`;
  `texture_drain` defers `Hosted::set_sent` and `descriptor::mirror_now` (the mirrors still run when
  there were no uploads). Reason: `Host::read_now` (called from the title's thread through
  `mips::level_image`) executes a copy list on the graphics queue without the submission lock; a
  state that says "the copy is sent" before the folded list is enqueued would let that copy overtake
  it. Non-folded calls run the same work immediately, as before.
- **Card zones (`cardzones.rs`):** `Layer` gains `folded`; `layer_folded` marks a layer with
  `ahead == false`, `folded == true`, `at = Some(0)`. `layer_close` therefore takes no
  `Sending::now` for it, and `layers_landed` lands it with the flight's own `sent_at`; `layers_sent`
  sorts `(at, rank)` with rank: own-ahead 0, folded 1, other 2 (own-ahead still first, folded before
  the submission's title lists, then copyback/compare). `between` now counts the gaps inside the
  folded list + title lists as `lists of one submission` and loses the per-list submission boundary.
- **Not folded, and why:** `card_before`'s card-copy lists take `QUEUE_ORDER` at `host.rs:10356`
  and hold it until their list is on the queue (`:10540`), the serialisation with the relay's fetch;
  folding would release the lock before the call. Left immediate. `sync_list` and the preludes /
  copyback / compare layers already ride in the submission's `lists` (`layer(..., false, ...)`);
  they are unchanged. `run_own` (frame generation) is unchanged.
- **Ordering effects (declare to the verifier):** folded lists now execute after `card_before`'s own
  lists, sparse tile mappings and the `behind_copies` / `graphics_lists` waits issued during the
  prepare, and after `card_before`'s own `behind_copies` wait. Those waits were already on the queue
  before the submission's title lists; applying them to the folded lists is stricter, and the layer
  classes are disjoint (texture uploads/copies vs card-memory buffer copies vs tile mappings). Their
  GPU work may lose overlap with the copy queue that the early separate sends had; the A/B below is
  the read.

## 2. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `8eb29bf1` | `test(larp-gpu): pin the ahead-list fold's list order, places and send fence (T30 lever 2)` | 2 files, **93 insertions(+)** — `crates/larp-gpu/src/aheadfold.rs` +91 (stubbed `prepend`/`sends_signal_after_lists` + 5 tests), `crates/larp-gpu/src/lib.rs` +2 (`#[cfg(test)] mod aheadfold;`) |
| `7e35412b` | `feat(larp-gpu): fold the layer's ahead lists into the submission's ExecuteCommandLists (T30 lever 2)` | 4 files, **309 insertions(+), 82 deletions(-)** — `host.rs` 338 changed, `cardzones.rs` 38 changed, `aheadfold.rs` 14 changed, `lib.rs` 1 deletion (`mod aheadfold;` unconditional) |
| this file's commit | `docs(knowledge-base): the record for lane s30-ahead-fold` | 1 file, this record |

## 3. The RED, measured

`crates/larp-gpu/src/aheadfold.rs` is pure `std` and compiles standalone with the host `rustc`
(like `copywait.rs`). At `8eb29bf1` (`prepend` stub dropping the ahead lists and not shifting;
`sends_signal_after_lists` stub `false`):

```
$ rustc --edition 2021 --test crates/larp-gpu/src/aheadfold.rs -o probe_red
$ ./probe_red --test-threads=1
test tests::a_late_graphics_submission_with_folded_lists_puts_the_send_fence_after_them ... FAILED
test tests::ahead_lists_go_first_in_order_and_every_place_shifts_by_them ... FAILED
test tests::an_end_that_was_the_last_list_is_still_the_last_list ... FAILED
test tests::nothing_folded_leaves_lists_and_places_alone ... ok
test tests::without_folded_lists_or_on_the_compute_queue_the_separate_signal_stays ... ok
test result: FAILED. 2 passed; 3 failed; 0 ignored; 0 measured; 0 filtered out
```

At `7e35412b` (functions implemented) the same probe:

```
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

Not killed/mutation-tested in scratch this lane; the two functions are small and pinned by cases for
order, shift of both places (including an end at the old last-list boundary), empty fold, and the
predicate's four states.

## 4. Gates

Environment exactly as the common brief (`x86_64-pc-windows-msvc`, `clang-cl-xwin`, `llvm-lib`,
`lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root with no `leotux*` unit
active:

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0, `Finished dev profile ... in 2m 22s` (cold), 0 warnings |
| same with `--features diagnostics` | exit 0, `Finished ... in 46.29s` (cold), 0 warnings |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, `Finished dev profile ... in 2m 20s`, 0 warnings |
| same with `--features diagnostics` | exit 0, `Finished ... in 32.08s`, 0 warnings |
| host `rustc --test` probe of `crates/larp-gpu/src/aheadfold.rs` | 5 passed, 0 failed (above) |
| host `cargo test` of pure crates | none run — no pure crate was touched; `larp-gpu` is not host-buildable |
| docs: `for t in tests/test_*.py; do python3 -I "$t"; done` | 11 files, all OK: `test_check_no_game_data` 8, `test_docs_cli_flags` 4, `test_docs_design_rows` 4, `test_docs_links` 7, `test_docs_list_items` 3, `test_docs_pr_template` 2, `test_docs_repeated_lines` 2, `test_docs_repo_paths` 3, `test_docs_table_ids` 2, `test_docs_table_rows` 2, `test_run_log` 14 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| manifest classification check | none — no new switch (no `manifest.rs`/`docs/environment-variables.md` change) |

**Not verified here (owed to the Wine gate):** all of `larp-gpu`'s Windows unit tests under Wine
(including the `aheadfold` tests compiled into that binary); no D3D12/Windows code path was run, so
the wiring in `host.rs`/`cardzones.rs` is compile-checked only. No game run was possible here, so
the dense A/B below is **owed**.

## 5. What the fresh-context verifier should check

1. **`sends_signal` deferral:** a compute-queue title (this dense scene has `compute queue 0.00 ms
   in 0 kinds`, so its A/B cannot see it) must not race a folded `object_send`/`mips_send`/
   `texture_drain`/readback write through a compute submission. The late graphics submission skips
   the pre-list `sends_signal` iff folded count > 0 and stores the one call's final fence in
   `sends_at`; every compute submission's `compute_lists` raises `sends_at` with `WHY_SEND`. Check
   that no other reader of `sends_at`/`sends_made` assumes the old pre-submission value, and that a
   folded graphic submission with `sends_made` cleared cannot leave a stale true for the next one.
2. **Deferred host publishes:** `mips_send` and `texture_drain` now publish `set_sent`/`drained`/
   `handle_sent`/`mips::sent`/slot remake/`mirror_now` after `send_groups` instead of during
   prepare. Check `Host::read_now`'s lock-free direct graphics-queue execute cannot observe them
   early, and that `texevents::due()`/`lingered()` in the same `texture_send` seeing the previous
   submission's state (one submission later reveal) cannot leak a released texture or lose a hold.
   `mirrors` are still mirrored when `drained.uploads` was empty (moved out of the branch).
3. **List order and `ends`:** folded lists are prepended before every title/prelude/sync/copyback
   list; `ends` (group fences for bottom-of-pipe writes) are shifted by the folded count; `groups_of`
   still indexes the `marks` ordinal, not the list index. Check `card_before` lists (still
   immediate, now before the folded lists) and the sparse/behind-copies waits are disjoint from the
   folded classes; check `card_before`'s `QUEUE_ORDER` lock reasoning (why it was not folded).
4. **Card zones:** `layer_folded` sets `ahead=false`, `folded=true`, `at=Some(0)`; `layer_close`
   takes no `Sending::now`; `layers_landed` uses `flight.sent_at`; `layers_sent` rank keeps
   own-ahead before folded before the rest. Confirm `between` now attributes the folded list's span
   and the title lists to one submission number (gaps between them as `lists of one submission`),
   and that the folded list's `behind` bits are the submission's (consumed by `sending()`).
5. **Lease/list lifetime:** folded lists are still in `SMALL_LISTS` via `keep_small(number)` and
   only reused after `FINISHED >= number`; `send_groups` holds the cast `Option<ID3D12CommandList>`
   in the submission's `lists` for the flight's duration.

## 6. The dense A/B that would accept it (owed to the orchestrator)

Same route, two arms back to back, identical launcher defaults / conditions / dense window, same
binary sha per arm, base (`3ebd9509`) vs this lane's head (`7e35412b`); no switch to export. Read the
same window's lines:

- **expected:** `cardcalls ExecuteCommandLists` 20.6 → ~16 calls/frame; `cardzones` "a submission
  sent and not begun" stretches 13.1 → ~8–9; "no wait put on the queue" 0.797 → ~0.2 ms; "between
  lists" ≤ 4.5 ms; `allocators` "a list of ours sent ahead" may stay (the lists still open
  `Opened::Ahead`; that is a counter of opens, not of calls); frame median −0.5 ms.
- **correctness gate before any frame read:** no device removal/crash, no `LARP_FEED_CHECK=1`
  difference, no torn/stale texture in the dense spot, draws/pass mix match the control. If the GPU
  work rows move (the folded uploads now after the copy wait) or the frame does not fall while
  `ExecuteCommandLists` calls and the no-wait snb fall, suspect the loss of overlap with the copy
  queue and report the `behind a wait for the copy queue` split.
- **falsify:** folded lists lengthen the one `ExecuteCommandLists` on the worker visibly in
  `execute and signal` (0.23 ms) or the per-list cost of remaining boundaries rises (driver charges
  per-list, not per-submit); or a compute-using scene only (not this dense run) shows the compute
  queue serialising behind the whole graphics submission via `sends_at` — that is the safety cost of
  no longer having a narrower send fence, not a correctness failure.
