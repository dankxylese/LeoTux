# Lane s30-ahead-fold — fold the layer's ahead lists into the submission's ExecuteCommandLists (T30 lever 2)

Branch `lane/s30-ahead-fold`, worktree `worktrees/s30-ahead-fold`, cut at master `3ebd9509`.
Task: the gap-defaults dig (`../run-dirs/fleet/2026-12-17-gap-defaults-dig.md` §(d) lever 2) — the
layer's own "sent ahead" lists (`object_send`, `mips_send`, `texture_drain`'s uploads, the readback
lists of `small_send`/`small_and_heap_send`) each go to the graphics queue as their own
`ExecuteCommandLists` call and each is its own submission in `cardzones` `between` accounting. Fold
the ones already ordered ahead of the submission's lists into the submission's own first
`ExecuteCommandLists` group as its `lists[0..k]`, removing the folded lists' own calls and submit
boundaries.

Nothing was launched: no game run, no Wine, no Windows test binary. `TODO.md`, the work register,
the tracker and `performance.jsonl` are untouched; nothing merged or pushed; no game data in any
file here or in the diff. `systemctl --user list-units 'leotux*' --state=active --no-legend` was
empty before every cargo command below. `crates/larp-shader` and `shader_cache.rs` are untouched.
No new switch: per the brief's preference the change is behind none (no manifest/environment row).

## 1. What changed

- **Fold scope (`host.rs`, `AheadFold` / `AHEAD_FOLD`):** a thread-local scope holds the closed ahead
  lists, in the order recorded, plus deferred send work to run once the submission's
  `ExecuteCommandLists` has been queued. Started for a `Host::submit` that is `late` and on the
  graphics queue (the default `LARP_SUBMIT_AHEAD` path), and for `Host::execute_own` (the present's
  copy's `object_send`). The synchronous path (`late == false`, `LARP_GPU_TIMING`) and every compute
  queue submission keep the old immediate per-list sends.
- **Producers:** `Host::send_ahead` closes each small ahead list and, when folding, keeps it instead
  of calling `cardcalls::execute`; otherwise executes on the graphics queue as before. `object_send`,
  `mips_send`, `texture_drain` and both readback-list sites use it, mark their list with
  `cardzones::layer_folded` instead of `layer(..., true, ...)` when folded, and skip their own
  `card_sent` (the submission's / present copy's single `card_sent` covers the call).
  `keep_small` still holds each list and its lease until the submission number finishes (`FINISHED`).
- **First group, not "one call":** at the late send the folded lists are taken and prepended to
  `lists` by `aheadfold::prepend` (pure `std`), shifting `ends` (and `firsts`) by the folded count.
  `send_groups` still splits the submission's own lists at every `ends` entry from
  `list.ends_at_write()` (bottom-of-pipe writes), so a submission can still issue several
  `ExecuteCommandLists` calls (in `execute_own` a single `send_lists` call takes the present list
  after them). The folded lists ride in the first group; the calls they used to make disappear.
- **Descriptor writes stay before the call (verification fix, `43cacf25`):**
  `texture_drain`'s `descriptor::mirror_now` and `mips_send`'s `slots_showing_batch` +
  `descriptor::remake` run during prepare **before** `send_groups`, as master did, because the same
  submission's title lists can bind exactly the slots being made and `Create*View` must not race the
  GPU's reads of the descriptor heap. `Hosted::set_sent`, `handle_sent` and `Hosted::drained` also
  stay before the call: `handle_sent` must publish the new handle entry before `descriptor::remake`
  asks `texevents::hold` about it, and all three only feed the host's slot/hold logic (whose
  decisions are consumed before this call or by later submissions). **Only `crate::mips::sent` is
  deferred when folded** (`aheadfold::after_the_call(folded, Publish::MipsSent)`):
  `mips::level_image` gates `Host::read_now` on the mips record's `l.sent` (`l.unsent` stays `Some`
  until then, so a level read serves from the upload bytes), and `Host::read_now` queues a copy list
  directly on the graphics queue without the submission lock. Keeping that one flag late closes the
  overtake race without touching descriptors. The policy is the pure `aheadfold::after_the_call` +
  `Publish` (`Descriptor` / `MipsSent`), pinned by two tests
  (`descriptor_writes_stay_before_the_submission_call`,
  `only_the_mips_send_flag_waits_for_the_call_when_folded`), with a `debug_assert!` at the
  `mips_send` descriptor block.
- **Send fence for compute safety:** when a late graphics submission folded at least one list,
  `sends_signal` is not called before the lists (its signal would be queued ahead of the folded
  sends); instead the submission's own final fence (after its call) is stored as `sends_at` once
  `send_groups` returns, and `sends_made` is cleared. Every compute submission from there on waits
  behind that fence (`Host::compute_lists`). With nothing folded, the old separate `sends_signal`
  stays. The decision is the pure `aheadfold::sends_signal_after_lists`, pinned by tests.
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
- **Verification notes recorded explicitly:**
  1. **`sends_at` is a superset.** `compute_lists`/`compute_lists_no_flights` now wait on the whole
     graphics submission's final fence (folded sends + its own lists) when a folded submission made
     graphics sends. There is no queue signal inside one `ExecuteCommandLists`, so the earliest fence
     behind folded sends is that final fence; narrowing it would need a separate call (or a group
     end at the folded count, which is a separate `ExecuteCommandLists` and defeats the lever). The
     superset is a compute-queue pipelining cost, and in principle a deadlock hazard if a graphics
     submission's lists waited on a compute fence a later-submitted compute submission will signal
     while that compute submission waits on `sends_at`. Mitigation in this layer's wait discipline:
     title queue `Wait`s are held in the queue layer until their value is reached (`Held::Wait`,
     `release_held` breaks while `value(fence) < value`), and `Host::order` waits only on values
     already signalled ("a value signalled already"), so a graphics submission's sent lists do not
     stand behind a future compute signal; any future path that issues such a host wait could close
     the cycle. Dense evidence cannot show the cost: `dense-default-1` reports
     `compute queue 0.00 ms in 0 kinds` in every window (the title submitted nothing to its compute
     queues there). A compute-using A/B is owed.
  2. **Not "one ExecuteCommandLists call":** `send_groups` still splits at every `ends` entry from
     `list.ends_at_write()`; folded lists ride only in the first group, so calls fall by the folded
     lists' own calls (`20.6 -> ~16` expected), not to one per submission.
  3. **Telemetry:** the first revision had moved `Place::MipsSlots` to run after
     `send_groups`/`Place::After`, leaving the prepare accounting; the verification fix runs
     `slots_showing_batch`/`descriptor::remake` and `Place::MipsSlots` in prepare again (under
     `TextureMips`/`TextureSend`), so their time is back in the prepare. The only deferred closure now
     is `crate::mips::sent`, which runs after `Place::After` when folded.
  4. **Fragility:** deferred closures live in the thread-local `AheadFoldState::after` as
     `Box<dyn FnOnce()>`; if `AheadFold` is dropped without `take()` (only an early panic/unwind on
     the normal path) the lists and closures are dropped silently — the one deferred action
     (`mips::sent`) is then missed and the upload memory is kept / `level_image` serves from upload
     bytes. Recorded in the `AheadFold` doc as well.

## 2. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `8eb29bf1` | `test(larp-gpu): pin the ahead-list fold's list order, places and send fence (T30 lever 2)` | 2 files, **93 insertions(+)** — `crates/larp-gpu/src/aheadfold.rs` +91 (stubbed `prepend`/`sends_signal_after_lists` + 5 tests), `crates/larp-gpu/src/lib.rs` +2 (`#[cfg(test)] mod aheadfold;`) |
| `7e35412b` | `feat(larp-gpu): fold the layer's ahead lists into the submission's ExecuteCommandLists (T30 lever 2)` | 4 files, **309 insertions(+), 82 deletions(-)** — `host.rs` 338 changed, `cardzones.rs` 38 changed, `aheadfold.rs` 14 changed, `lib.rs` 1 deletion (`mod aheadfold;` unconditional) |
| `b4c93f98` | `docs(knowledge-base): the record for lane s30-ahead-fold (T30 lever 2)` | 1 file, **179 insertions(+)** — first version of this record |
| `9c553536` | `test(larp-gpu): pin descriptor writes before the call and only mips::sent after it (T30 lever 2 verification)` | 1 file, **36 insertions(+), 1 deletion(-)** — `aheadfold.rs` `Publish` + stubbed `after_the_call` + 2 tests |
| `43cacf25` | `fix(larp-gpu): keep descriptor writes before the submission's call; defer only mips::sent (T30 lever 2 verification)` | 3 files, **105 insertions(+), 93 deletions(-)** — `host.rs` 170 changed (descriptor writes back before the call; only `mips::sent` deferred; comments corrected), `cardzones.rs` 22 changed (comment wording), `aheadfold.rs` 6 changed (`after_the_call` implemented, header wording) |
| this file's commit | `docs(knowledge-base): the record for lane s30-ahead-fold — the verification fix (T30 lever 2)` | 1 file, this record |

## 3. The REDs, measured

`crates/larp-gpu/src/aheadfold.rs` is pure `std` and compiles standalone with the host `rustc`
(like `copywait.rs`).

At `8eb29bf1` (`prepend` stub dropping the ahead lists and not shifting;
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

At `9c553536` (`after_the_call` stub `false`):

```
$ rustc --edition 2021 --test crates/larp-gpu/src/aheadfold.rs -o probe_red2
$ ./probe_red2 --test-threads=1
test tests::descriptor_writes_stay_before_the_submission_call ... ok
test tests::only_the_mips_send_flag_waits_for_the_call_when_folded ... FAILED
test result: FAILED. 6 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
failed: only_the_mips_send_flag_waits_for_the_call_when_folded
```

At `43cacf25`:

```
$ rustc --edition 2021 --test crates/larp-gpu/src/aheadfold.rs -o probe_green2
$ ./probe_green2 --test-threads=1
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

No mutation run in scratch this round beyond the stub REDs (the two policy tests pin the four
states of `after_the_call`; the descriptor site carries a `debug_assert!`).

## 4. Gates

Environment exactly as the common brief (`x86_64-pc-windows-msvc`, `clang-cl-xwin`, `llvm-lib`,
`lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root with no `leotux*` unit
active, on the final tree (`43cacf25`):

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0, `Finished ... in 19.45s` after the fix (cold 2m 22s at `7e35412b`), 0 warnings |
| same with `--features diagnostics` | exit 0, `Finished ... in 43.50s` at the fix, 0 warnings |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, `Finished ... in 12.89s` after the fix (cold 2m 20s at `7e35412b`), 0 warnings |
| same with `--features diagnostics` | exit 0, `Finished ... in 16.79s` after the fix (cold 32.08s at `7e35412b`), 0 warnings |
| host `rustc --test` probe of `crates/larp-gpu/src/aheadfold.rs` | 7 passed, 0 failed (above) |
| host `cargo test` of pure crates | none run — no pure crate was touched; `larp-gpu` is not host-buildable |
| docs: `for t in tests/test_*.py; do python3 -I "$t"; done` | 11 files, all OK: `test_check_no_game_data` 8, `test_docs_cli_flags` 4, `test_docs_design_rows` 4, `test_docs_links` 7, `test_docs_list_items` 3, `test_docs_pr_template` 2, `test_docs_repeated_lines` 2, `test_docs_repo_paths` 3, `test_docs_table_ids` 2, `test_docs_table_rows` 2, `test_run_log` 14 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| manifest classification check | none — no new switch (no `manifest.rs`/`docs/environment-variables.md` change) |

**Not verified here (owed to the Wine gate):** all of `larp-gpu`'s Windows unit tests under Wine
(including the `aheadfold` tests compiled into that binary); no D3D12/Windows code path was run, so
the wiring in `host.rs`/`cardzones.rs` is compile-checked only. No game run was possible here, so
the dense A/B below is **owed**.

## 5. What the fresh-context verifier should check

1. **Descriptor writes before the call (the substantive finding):** `texture_drain`'s
   `descriptor::mirror_now` and `mips_send`'s `slots_showing_batch` + `descriptor::remake` are now
   unconditionally before `send_groups`, as master; `texevents::hold` sees `Hosted::set_sent` and
   `handle_sent` before the remake, so the hold decision is master's. Only `crate::mips::sent` is
   deferred when folded, gated by `after_the_call(folded, Publish::MipsSent)`; check that
   `mips::level_image` is the only consumer that needs it late (`l.unsent` keeps the upload path
   until then) and that no other descriptor/target write depends on `mips::sent`.
2. **`sends_at` superset and compute hazard (note 1):** the store is under `submitted` and the final
   fence is after the submission's call; check the deadlock scenario against the queue layer's
   `Held::Wait` discipline and `Host::order`'s already-signalled values. A compute-using arm is the
   only way to see the serialization cost; the dense run has 0 compute kinds.
3. **Not one call (note 2):** `send_groups` still splits at `ends`; folded lists ride the first
   group and `ends`/`firsts` are shifted by the folded count; `groups_of` indexes the marks ordinal,
   not the list index. The A/B should read `ExecuteCommandLists` calls falling by the folded lists'
   own calls (~4.1/frame), not to 8 calls/frame.
4. **Card zones and `between`:** `layer_folded` sets `ahead=false`, `folded=true`, `at=Some(0)`;
   `layer_close` takes no `Sending::now`; `layers_landed` uses `flight.sent_at`; `layers_sent` rank
   keeps own-ahead before folded before the rest; folded span + title lists share one submission
   number (gaps between them `lists of one submission`).
5. **Lease/list lifetime:** folded lists are still in `SMALL_LISTS` via `keep_small(number)` and
   only reused after `FINISHED >= number`; `send_groups` holds the cast `Option<ID3D12CommandList>`
   in the submission's `lists` for the flight's duration; `AheadFold` drop-without-take only loses
   the one deferred closure on an early panic (recorded).
6. **Ordering effects:** folded lists now after `card_before` lists, sparse tile mappings and the
   behind-copies/graphics-lists waits; classes disjoint, stricter, but the loss of overlap with the
   copy queue is an A/B question.

## 6. The dense A/B that would accept it (owed to the orchestrator)

Same route, two arms back to back, identical launcher defaults / conditions / dense window, same
binary sha per arm, base (`3ebd9509`) vs this lane's head; no switch to export. Read the same
window's lines:

- **expected:** `cardcalls ExecuteCommandLists` 20.6 → ~16 calls/frame; `cardzones` "a submission
  sent and not begun" stretches 13.1 → ~8–9; "no wait put on the queue" 0.797 → ~0.2 ms; "between
  lists" ≤ 4.5 ms; `allocators` "a list of ours sent ahead" may stay (the lists still open
  `Opened::Ahead`; that is a counter of opens, not of calls); frame median −0.5 ms.
- **correctness gate before any frame read:** no device removal/crash, no `LARP_FEED_CHECK=1`
  difference, no torn/stale texture in the dense spot (the descriptor-write race fixed here would
  show as a wrong/old descriptor in a slot the same submission's lists bind), draws/pass mix match
  the control. If the GPU work rows move (the folded uploads now after the copy wait) or the frame
  does not fall while `ExecuteCommandLists` calls and the no-wait snb fall, suspect the loss of
  overlap with the copy queue and report the `behind a wait for the copy queue` split.
- **falsify:** folded lists lengthen the one `ExecuteCommandLists` on the worker visibly in
  `execute and signal` (0.23 ms) or the per-list cost of remaining boundaries rises (driver charges
  per-list, not per-submit); or a compute-using scene (not this dense run) shows the compute queue
  serialising behind the whole graphics submission via `sends_at` — that is the safety cost of no
  longer having a narrower send fence, not a correctness failure.
