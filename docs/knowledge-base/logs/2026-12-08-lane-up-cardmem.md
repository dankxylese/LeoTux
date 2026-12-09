# Lane E — 2026-12-08 — upstream cardmem placement budget reserved atomically

Branch `lane/up-cardmem`, worktree `worktrees/up-cardmem`, from master `26065db5`.
Lane E of the LANES-UP batch: one upstream (fork `larp-amd`) commit, cherry-picked, with its
test read, its gap closed and the result logged. No cargo, no launch, no run in this lane.

## Commits

- `46038962` — `fix(gpu): reserve the local placement budget atomically (pull request 727)`,
  cherry-pick of `b53f699` with `-x` (origin recorded in the body). 1 file, +31 −5.
- `e9ca024e` — `test(gpu): fan threads at the last placement bytes and count what they take`,
  two tests added to the port's module. 1 file, +56.

## Change

`crates/larp-gpu/src/cardmem.rs`, `may_place` only:

- **Before:** `f.used + PLACED_SINCE.load(Relaxed) + bytes <= f.budget / 10 * 8`, then
  `fetch_add(bytes)` if it passed. Two copies made at the same time (world load: many copies
  between two looks) both read the same counter, both pass, and the budget is passed by one
  copy's worth — or by several.
- **After:** `reserve_placement(&PLACED_SINCE, f.used, f.budget / 10 * 8, bytes)` — one
  `fetch_update` that adds `bytes` inside the compare: a placement is admitted only if the sum
  fits the reservation, and the counter moves in the same step.
- The bound is unchanged (`budget / 10 * 8`, four fifths of the budget, the fifth left for the
  loads that follow). `checked_add`/`checked_sub` make the arithmetic fail closed rather than
  wrap: `used > limit` now refuses (before, a wrapped sum could pass), and `placed + bytes`
  overflowing refuses.

Coherence — every other reader of the counter:

- `PLACED_SINCE` has exactly one reader/writer, `may_place`; `look()` resets it
  (`cardmem.rs:174`) after it samples the system's figures. Nothing else in the crate reads it
  (`grep -rn PLACED_SINCE crates/` → 3 sites, all in `cardmem.rs`), so no reader can observe an
  inconsistent value: the counter is monotonically reserved between looks, and its meaning
  ("bytes `may_place` allowed since the last look") is unchanged.
- `may_place` has two callers, both in `shadow.rs` (`card_for`, `window_mapped_for`), both
  treating `false` as "keep the copy on the host". The port changes which of them is refused,
  not what a refusal means.
- `shadow.rs:311` still reserves its separate `CARD_BYTES[0]` with `fetch_add` + `fetch_sub` on
  failure. That is a different guard (`CARD_MOST`), it rolls back, and it is not the budget
  counter this commit touches — noted, not changed here.

The cherry-pick applied cleanly but git reported an *automatic merge* of the file: master had
moved `look()` on since the fork's parent (a `host_if_initialized` early return, master-only).
Verified that only that region and the new tests differ from the fork's post-commit file —
`git diff b53f699 -- crates/larp-gpu/src/cardmem.rs` shows `look()` and the test module and
nothing in `may_place`/`reserve_placement`. The production hunk was identical in both trees.

## Tests

In `cardmem.rs`, module `placement_budget_tests` (always compiled with the lib test target; no
`cfg(feature)`, needs no host, no device, no figures — the three tests drive `reserve_placement`
over a local `AtomicU64`, so a scratch Wine prefix is enough):

1. `cardmem::placement_budget_tests::only_one_racing_request_can_take_the_last_bytes` (the port's
   own test) — 8 threads, barrier, `used=16 limit=24 bytes=8`: one winner, counter 8; then
   `used > limit` refused, and `bytes = u64::MAX` refused without moving the counter.
2. `cardmem::placement_budget_tests::threads_racing_for_the_last_bytes_take_exactly_what_fits`
   (added) — 16 threads, 8 MiB each, `used=64 MiB limit=128 MiB`: the sum is exactly the 64 MiB
   of room, every thread reads the counter back at `used + placed <= limit`. Catches both
   defects the single-winner test cannot: the read-then-add (16 winners, 128 MiB) *and* a
   reservation that would admit one thread only (8 MiB, under-reserved).
3. `cardmem::placement_budget_tests::repeated_reservations_stop_at_the_room_there_was` (added) —
   four threads reserving 8 MiB until refused over a 100 MiB limit: 96 MiB taken, less than one
   whole request left, counter equal to the sum. The account is exact, not merely bounded.

Saneness on a 31 GB box: 16 threads and 8 in the port's test, none spawned with a stack of its
own beyond the default, and **no allocation at all** — the numbers are byte counts in an
`AtomicU64`, not reservations of memory. The bound (`128 MiB`, `100 MiB`) is chosen to divide
exactly so the assertion is deterministic, not to mirror this box's card.

## Gate command (the orchestrator's; not run here)

`larp-gpu` is a Windows-target crate: a host `cargo test` dies inside `windows-future` (a target
error, not a test failure), and the runner variable does not select a target — `--target` is
required. These three tests need no D3D12 device, so no vkd3d-proton prefix:

```sh
mkdir -p <project>/run-dirs/review-gates/lane-up-cardmem && \
cd <repo>/worktrees/up-cardmem && \
export PATH="$HOME/.cargo/bin:$PATH" && \
export WINEPREFIX="$HOME/.hermes/cache/scratch/wine-larp-gpu" WINEDEBUG=-all && \
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine CARGO_BUILD_JOBS=2 nice -n 19 \
  cargo test --locked -p larp-gpu --lib --target x86_64-pc-windows-msvc -- --test-threads=1 placement_budget_tests
```

Expected shape (prediction, not a measurement): `running 3 tests` … `test result: ok. 3 passed;
0 failed; 0 ignored`. A total is only meaningful against the same-base serial: this lane adds
three names to master's `larp-gpu` lib serial (the port's 1 + the 2 here), so
`git diff master..lane/up-cardmem -- '*.rs' | grep -c '^+.*#\[test\]'` reads 3 and the filtered
run must read `3 passed`, not 1.

## Unverified

- **Nothing in this lane was compiled or run** — no cargo, no Wine, no test (lane rule). Every
  count above is a prediction; the RED of the port against the old `may_place` (16 winners,
  128 MiB on test 2) is argued from the code, not observed.
- The gate has not been measured on this head, so the three names have no green yet.
- Whether the race is reachable under real play is unproven here. `may_place` is asked by
  `shadow.rs` per copy, on the world-load path where the module comment itself says "a load
  makes many copies between two looks"; the port's premise is that this happens on more than one
  thread. If it does not, the change is a correctness port with no measured witness — the
  observable would be the `placed` bytes in the account's line (`cardmem::line`) never passing
  four fifths of the budget.

## Risk

- **Low.** One predicate, same bound, same signature, no new state; failure mode of a refusal is
  a copy kept in host memory (slower), never a broken resource.
- **Residual window, pre-existing and not closed here:** `look()` samples `used`, then resets
  `PLACED_SINCE` to 0. A placement that lands between the two is counted in neither, so the
  budget can still be passed by every placement in flight in that window (and the same window can over-count when a thread holding an older sample reserves into the fresh counter). The port removes the
  *concurrent-reader* race, not the *sample-then-reset* one; closing that needs the reset to be
  exchanged against the sampled value, which is a different change and not in this lane.
- Rolling back is one commit (`git revert e9ca024e 46038962`) — no migration, no config, no state.
