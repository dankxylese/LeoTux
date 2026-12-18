# Lane s32-pacing — frame pacing (vodka 0e53bc9 + issue #4056, larp b5360b09, larp 8644240d)

Branch `lane/s32-pacing`, worktree `worktrees/s32-pacing`, cut at `integ/s31-wave1`
`c1cca64f`. Brief: `run-dirs/fleet/s31/s32-pacing-brief.md`. Files: `crates/larp-gpu/src/frame.rs`,
`crates/larp-gpu/src/pipeline/manifest.rs`, `docs/environment-variables.md`; pick 3 adds
`crates/larp-gpu/src/fence.rs` and `crates/larp-gpu/src/queue.rs` (the brief's "assess" pick).
No game launch, no Wine, no test binary run; no game data, no keys; `TODO.md`, the work register,
the tracker and `performance.jsonl` untouched; nothing merged or pushed; `host.rs` was not needed
(the framewait log is the `tracing::trace!` in `frame.rs`, there is no framewait log in `host.rs`).

## 1. Commits

| sha | subject |
|---|---|
| `5b98226a` | `cherry-pick(gpu/frame): plan waits to an absolute deadline and measure blocked time and overshoot (upstream 0e53bc9, #2918; issue #4056)` |
| `156d469a` | `cherry-pick(gpu/frame): opt-in spin tail for capped blocking frame waits, LARP_FRAME_SPIN_US (upstream b5360b09, #199)` |
| `1171c230` | `cherry-pick(gpu/fence): preserve satisfied fence waits across deferred signal batches (upstream 8644240d, #6859)` |

## 2. Picks — hunk and test accounting

All upstream commits were read in full before porting: vodka `0e53bc9` (7 files), larp
`b5360b09` (3 files), larp `8644240d` (2 files). Issue #4056 was read from the scout row
(`run-dirs/fleet/2026-12-18-scout-vodka.md` line 53): "ending a missed-tick wait on the passed
tick even when the title's timeout is shorter than the computed wait".

### 2.1 vodka 0e53bc9 frame.rs part + #4056 (`5b98226a`)

Taken, every hunk of the commit's `crates/larp-gpu/src/frame.rs` diff:
- `next_tick` -> `plan(elapsed, interval, first, previous, limit) -> Option<Plan { tick, poll, hr,
  target, planned }>`, checked arithmetic (`checked_add`/`checked_mul`/`try_from`, `None` on
  overflow, the caller falls back to `TIMEOUT`, planned 0).
- `wait_until(deadline, now, sleep) -> (blocked, late)` to an absolute deadline, measuring
  actual blocked time and the wake's lateness past the deadline (coarse overshoot included).
- `wait()` reads `(start, elapsed, interval, first, previous)` under the clock's lock, plans,
  calls `framewaits::call` on the plan's `poll`, blocks only when `planned > 0`, updates
  `last(kind)` on S_OK, and blocks through `wait_until(start + target, ...)`.
- `issues_token(kind, hr, flags)` replaces the inline token condition.
- The framewait trace gains `planned_us` / `blocked_us` / `late_us` (was `wait_us`).
- **#4056**: the missed-tick clamp is now `next > after` alone — the `limit >= wait` guard is
  dropped, so a tick that passed since the last wait for this kind ends the wait at once on
  `next - 1` whatever the title's time-out. At a 30 cap a poll with a 16 ms time-out on a tick
  that already passed no longer sleeps its whole time-out (the scout's extra ~33 ms). The
  blocking-wait case is unchanged (for a blocking wait `limit >= interval >= remaining` always
  held); only polls change.
- `LARP_EVEN_PACING` kept working: the origin's blocking wait still takes the even schedule
  (`even::interval` / `even::wait` via `next_begin`), its planned wait and answer replace the
  grid's, and the schedule's `slept` accounting adds the **planned** wait as before (the
  measured overshoot reaches only `framewaits::slept` and the diagnostics PaceUs). With a
  missed tick the tick consumed is now `next - 1` (the passed tick) instead of a future tick,
  which is the plan's value; the even schedule itself does not read ticks.

Not taken, and why:
- the `#[cfg(test)] replay` path (`unpaced()`, `diagnostic_wait`, `LARP_REPLAY_UNPACED`) — this
  tree has no `replay` feature; `plan` has no `replay` parameter and the replay rows of the
  upstream test are dropped.
- `sleep_spin_split` / `SPIN_MARGIN` from the commit's pre-image — this tree never had
  `sleep_then_spin`; in pick 1 `wait_until` sleeps the whole remaining wait (spins only if the
  sleep wakes early). The opt-in spin margin is pick 2.
- The rest of 0e53bc9 (dlss/dlssfg/xefg/xess/reflex/framewarp, `mip_limits`, `FrameClock`,
  `configure_fps`/`apply_live_fps`, `cardmem::pressure_tick`, `note_hitch_us`) is not in this
  tree or not part of the frame.rs pick.
- Behaviour note: a zero planned wait (a missed tick, a zero-time-out poll, an overflow
  fallback) no longer calls `std::thread::sleep(Duration::ZERO)` (the Windows `Sleep(0)`
  yield); upstream 0e53bc9 skips the sleep when `planned.is_zero()`. Upstream larp's #199
  commit message mentions keeping that yield, but its own `Wait::run` is a different shape.

Tests taken (adapted to our APIs) — all in `frame.rs`'s `mod tests`:
- `deadlines_survive_preemption_and_coarse_overshoot` (upstream name kept). The fake clock is
  the exact-sleep form (preempted `delay` past the planned start; `sleep(d)` advances the clock
  by exactly `d`), because the upstream clock advances 1 us per `now()` read and relied on
  vodka's spin tail landing exactly on the deadline. The overshoot case asserts (10 ms, 2 ms)
  with no margin in pick 1 and (8.5 ms, 0.5 ms) with the 1500 us margin after pick 2.
- `polls_catch_up_and_tokens` (upstream `polls_catch_up_replay_and_tokens`, replay rows
  dropped; the poll-on-a-passed-tick expectation is (1, S_OK) per #4056 instead of upstream's
  (2, TIMEOUT)).
- `caps_stay_on_the_original_phase` (kept verbatim).
- `a_missed_tick_ends_at_once_even_with_a_shorter_timeout` — new, for #4056: at a 30 cap
  (33.333 ms) a 16 ms poll 1 ms past tick 1 answers S_OK on tick 1 with nothing planned; 5 ms
  in the same poll times out after its 16 ms.
- The 10 existing `even`/`next_begin` tests are untouched.

**Brief note**: the brief says `LARP_FRAME_SPIN_US` "default 1500 us". That is the PR's first
commit; the merged upstream commit (second commit of the PR) keeps spinning **opt-in**
(default 0, only with a positive switch value) because "a configured cap can be far above the
actual frame rate". The port follows the upstream commit: default 0.

### 2.2 larp b5360b09 (#199) (`156d469a`)

Hand port (upstream `frame.rs` is the capped/asked shape with `Pacing`/`Wait`; ours is the
plan shape from pick 1 and has no host-side cap — `set_cap`/`CAP`/`ASKED_NS` are absent, the
title's `SetFrameInterval` is the only rate — so the "nonzero cap is active" gate is the
interval this tree always has; the "blocking wait that reaches its tick" gate carries the
policy):
- `MAX_SPIN_US = 10_000`, `parse_spin_margin`, `spin_margin` (`OnceLock`, reads
  `LARP_FRAME_SPIN_US`, warns once on invalid text, logs once when on). The upstream
  `larp_core::switch::unquoted` helper does not exist in this tree's `larp-core`, and
  `larp-core` is outside the lane's files, so `unquoted()` is a local copy of the same
  three-line trim/strip-quotes/trim rule.
- `sleep_spin_split(wait, margin) -> (coarse, tail)` (with a margin as a parameter instead of
  the hard-coded `SPIN_MARGIN`), `spin_for(hr, poll, planned, margin)` (the upstream
  `Pacing::split_wait` policy: a margin only for a blocking wait that reaches its tick, S_OK).
- `wait_until(deadline, margin, now, sleep)` sleeps the coarse part and spins to the deadline.
- `wait()` passes `spin_for(hr, poll, planned, spin_margin())` for the wait's margin.
- `framewaits::slept` and `C::PaceUs` report the **measured blocked** time (coarse + spin);
  upstream larp's `Wait::slept_us` reports the coarse sleep only ("account only for coarse
  sleep"), a difference kept because this tree's pick 1 already measures blocked time for the
  framewait log.
- `manifest.rs`: `LARP_FRAME_SPIN_US` in `RUNTIME_ONLY` (host-runtime block) and in
  `CODE_READS` (the guard test `every_switch_the_crates_read_is_classified` reads it from the
  crate source); new test `frame_spin_switch_preserves_the_warm_manifest` (upstream's, on our
  `parts()`/`env_of` helpers); the existing `two_configs_differing_only_by_a_launcher_knob_
  share_the_identity` sweep also covers it.
- `docs/environment-variables.md`: one row after `LARP_EVEN_PACING`.

Tests taken (adapted): `frame_spin_us_parses_default_zero_clamped_and_invalid` (plus a quoted
`"1500"` row), `sleep_spin_split_keeps_zero_overhead_and_puts_the_tail_at_the_end` (vodka's
1500 us table with the margin as a parameter), `only_a_reaching_blocking_wait_with_a_margin_
gets_a_spin_tail` (upstream's uncapped/high-cap/disabled and poll/time-out matrix); the
overshoot case of `wait_until` now also asserts the 1500 us margin.

Not taken: the upstream cap plumbing itself (`Pacing { interval, margin }` cached with
`CAP`/`ASKED_NS`, `paced(asked, cap, margin)`, `current_pacing`, `restart`, `set_cap`'s
margin update); there is no host-side cap in this tree. `Wait::slept_us`'s coarse-only count
(see above).

### 2.3 larp 8644240d (#6859) (`1171c230`)

Assessed and **hand ported in full** (both files; it touches submission code outside
`frame.rs`, and the queue half is what makes the fence half act on queue waits).

- `fence.rs`: `FenceWait` (retains the fence through `FenceRef`, registers a
  `Completion::Threshold(Arc<OnceLock<()>>)` under the fence's `waiters` lock, `met()` = value
  >= target or the threshold was set, `Drop` removes its own registration when not reached),
  `Completion::Event` for non-null events, `wait_null_event_with(this, target, settle)` as a
  free function registering before `settle`, `set()` -> `publish_locked()` (shared by `set`
  and the sleeping-waiter test) settling both completion kinds; a rewind after a signal (10,
  then 5) no longer hides the reached threshold.
- `queue.rs`: `Held::Wait(FenceWait)`, `drain_held_with` stops on `!wait.met()`,
  `held_report` prints `wait.fence.addr()` / `wait.target`, `wait_now` registers under the
  queue's held lock before anything drains (`behind_work = !held.is_empty()` keeps line order
  when the value is already high enough), and the `release_held` comment drops the rewind
  sentence it no longer needs.
- Not taken: upstream's `WakeByAddressAll`/`WaitOnAddress` helpers and the `wake_address` call
  in `set` (this tree has no address-wait helpers); upstream's queue test harness refactor
  (`TEST_LOCK`, `with_idle_host_line`, `drain_held_with(None, ...)`, `releasing` guards differ
  here); upstream's `hold_pix_end`/`drain_pix`/`make_queue` shared helpers — ported as local
  closures like the other tests in this file. `release_held` keeps our two-argument form and
  the `submitahead::drain(Drain::Fence)` settle line.

Tests taken: `null_event_remembers_a_threshold_reached_before_rewind`,
`sleeping_null_event_remembers_a_threshold_reached_before_rewind`,
`cancelling_a_wait_keeps_its_peer_and_direct_writes_still_count`, the 10-then-1 rewind
assertion in `non_null_event_registration_and_signal_behavior_unchanged` (fence.rs);
`queued_wait_remembers_a_threshold_reached_before_rewind` and `wait_behind_blocked_work_does_
not_latch_a_pre_registration_signal` (queue.rs, on our local helpers); the existing
`null_event_does_not_lose_signal_between_initial_check_and_wait` calls the new free function.

## 3. Gates

Environment exactly as the brief (`x86_64-pc-windows-msvc`, `scripts/clang-cl-xwin`,
`llvm-lib`, `lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1 nice -n 19
rustup run 1.98.1-x86_64-unknown-linux-gnu`, from the worktree root). Each arm redirected to a
file, rc read directly, `^error`/`^warning` counted.

| commit | arm | result |
|---|---|---|
| `5b98226a` | `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | **RC 0**, `Finished dev profile ... in 3m 11s`, 0 errors, 0 warnings |
| `5b98226a` | same `--tests --features diagnostics` | **RC 0**, `... in 45.42s`, 0 errors, 0 warnings |
| `5b98226a` | bare (no `--tests`) | **RC 0**, `... in 1.77s`, 0 errors, 0 warnings |
| `156d469a` | `--tests` | **RC 0**, 15.47s, 0 errors, 0 warnings |
| `156d469a` | `--tests --features diagnostics` | **RC 0**, 8.19s, 0 errors, 0 warnings |
| `156d469a` | bare | **RC 0**, 0.80s, 0 errors, 0 warnings |
| `1171c230` | `--tests` | **RC 0**, 8.22s, 0 errors, 0 warnings |
| `1171c230` | `--tests --features diagnostics` | **RC 0**, 8.67s, 0 errors, 0 warnings |
| `1171c230` | bare | **RC 0**, 0.54s, 0 errors, 0 warnings |

Host-side: `larp-gpu` is Windows-only, so the new `frame.rs` tests were also compiled and run
in a scratch `rustc --test` harness carrying the pure functions (`plan`, `issues_token`,
`wait_until`, `sleep_spin_split`, `spin_for`, `parse_spin_margin`, `unquoted`) with `HRESULT`
stubbed: 4/4 passed after pick 1, 7/7 after pick 2 (the harness is not part of the tree). The
crate's own test binaries were not run — **dedicated Windows unit tests owed to the Wine
gate**:
- frame: `plan`/`wait_until` tests (pick 1), the spin split/policy/parse tests (pick 2) —
  against no host device.
- manifest: `frame_spin_switch_preserves_the_warm_manifest`, plus the existing sweep/classify
  guard tests.
- fence: the three new tests and the updated null-event/non-null tests.
- queue: the two new queue-threshold tests (they create fences/queues and drain held work; no
  host device).

Docs and repo checks run from the worktree root (after the lane record was written):
- `for t in tests/test_docs_*.py; do python3 -I "$t"; done` — all 9 scripts rc 0
  (`test_docs_cli_flags`, `test_docs_design_rows`, `test_docs_links`, `test_docs_list_items`,
  `test_docs_pr_template`, `test_docs_repeated_lines`, `test_docs_repo_paths`,
  `test_docs_table_ids`, `test_docs_table_rows`).
- `python3 -I scripts/check_no_game_data.py` — rc 0, no output.

## 4. Platform tests owed to the orchestrator

- Capped route A/B for 0e53bc9 + #4056 + b5360b09: `LARP_FRAME_RATE=30`, frame generation
  on/off, default vs `LARP_EVEN_PACING=1`, and `LARP_FRAME_SPIN_US=0` vs `=1500` (spin costs
  CPU and is in-memory only): read the framewait trace (`planned_us`/`blocked_us`/`late_us`)
  and p99/judder; verify no regression uncapped. No `late_us` before this lane, so the
  comparison against an earlier binary can only be p99/judder.
- `LARP_FRAME_SPIN_US` in `LARP_FRAME_SPIN_US=bad` (one warning, plain sleep) and quoted
  `"1500"`.
- Wine unit test totals for `larp-gpu` after the fence/queue change (new tests above).

## 5. Open questions / notes

- The brief's "default 1500 us" for `LARP_FRAME_SPIN_US` is the PR's first commit; the merged
  upstream commit makes it opt-in (default 0). The port follows the merged commit; say so if
  the launcher should export `1500` as a default arm instead (a `play.sh`/`run.sh` change
  outside this lane).
- `LARP_EVEN_PACING` still cannot act on this title (the origin is polled, recorded
  2026-12-09); the plan and the #4056 fix do change the poll's answer (S_OK instead of TIMEOUT
  on a tick that already passed), which is the intended fix but is worth watching in the first
  capped run.
- Pick 3's fence/queue change is compile-checked and host-harness-free (Windows unit tests
  only); it changes no timing and is a correctness fix for signal rewind under deferred
  batches (an art asset load publishes several signals before the helper drains).
