# Lane instrument-followups — the round-2 verifier's I, J, K, and four cosmetic slips

Branch `lane/instrument-followups`, worktree `worktrees/instrument-followups`, from master
`5b3148f8`. Brief: `run-dirs/fleet/queue-2026-12-11-instrument-followups.md` — the three
substantive findings the round-2 fresh-context verifier left on the merged instrument fixes
(`run-dirs/fleet/2026-12-11-verifier-findings.md`, sections I, J, K), and the four cosmetic
corrections it listed below them.

Nothing here changes what a run does. Two of the three findings are test work; the third moves a
pair of `u64`s into two types; the seam J needed is one module's worth of privacy. No switch, no
allocation on a read path, no clock read added.

Nothing was launched. No Windows test binary was run from this lane (the orchestrator's). No game
data is in any commit or in this record (`python3 -I scripts/check_no_game_data.py` clean).
`docs/knowledge-base/TODO.md`, the work register and the tracker are untouched; nothing merged,
pushed or rewritten.

## Commits

| commit | what |
|---|---|
| `1c17dbb2` | `feat(gpu/instruments)`: J — the per-second list is private to its module, and the seam is pinned |
| `3a709324` | `feat(gpu/mipstore)`: K — `Kept` and `Bytes`, so `Level`'s swap cannot compile |
| `55da5a5e` | `test(hle/dstorage)`: I — the first tick's line, and the title's request as its source |
| `ddc3654d` | `fix(hle/dstorage)`: the staging-change assertion, corrected to the words that line prints |
| `02561d7e` | `docs(knowledge-base)`: the four cosmetic slips, and the rows-versus-totals claim |
| this file's commit | `docs(knowledge-base)`: the record (it cannot name itself) |

Each finding's test is in its finding's commit: the production change and the test that fails
without it are one commit, because two of the three production changes **are** the test's seam
(a type, a private module) and splitting them would ship a commit that does not compile.

## Measured evidence, and what is not measured

Three measurements were possible from this box and were taken; a fourth was not.

1. **J's revert does not compile.** With the per-second block restored to
   `for report in ON_SECOND.lock().unwrap_or_else(…).clone() { report(); }`,
   `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` → **exit 101, 1
   error, no test compiled or run**: `E0425 cannot find value ON_SECOND in this scope` at
   `host.rs:15316`, with rustc suggesting the nearby `on_second` function. That is the guard: the
   hang's shape is now un-writable, not merely untested.
2. **K's swap does not compile.** `Level { kept: Bytes(4610), bytes: Kept(474 << 20), … }` in the
   test → **exit 101, 2 errors**: `E0308 expected Kept, found Bytes` and `E0308 expected Bytes,
   found Kept`, both at `mipstore.rs:255`. Before the change the same swap compiled and printed
   "474 kept at the frame (4610 MiB of a 512 MiB ceiling)".
3. **I's tests against master's production code do not compile.** The new
   `mod start_line_tests` appended to `5b3148f8`'s `dstorage.rs`/`stats.rs` →
   `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests` → **exit 101, 8
   errors, no test ran**: `E0425` `set_staging_for_test` ×3 and `START_PRINTED` ×1, `E0603`
   `Clean` ×2 and `set_on_for_test` ×1, `E0624` `take` ×1.
4. **No test body was executed.** `larp-gpu` and `larp-hle` are Windows-target crates, so every
   RED here is a compile RED and every GREEN is the orchestrator's Wine gate's to measure. Saying
   otherwise would be the exact failure this lane exists to repair.

## I — the start line's wiring, pinned

`the_start_line_names_the_staging_its_source_and_the_workers` tested the formatter; deleting
`store_report`'s call to `stats::start_line_for`, or never assigning `Lanes::staging_from` in
`set_staging_buffer_size`, left every test green.

- **`start_line_tests::the_first_tick_prints_the_pools_start_line_out_of_the_store`** drives
  `store_report` and reads the line back off a thread-local `tracing` capture. It must be the pool's
  own description — the staging in force and where it came from, read from `Lanes` under the lock,
  the workers started and whether the arm set them, the priority applied — and there must be
  exactly one start line in the tick. With the call deleted the tick logs nothing.
- **`start_line_tests::a_titles_request_sets_the_source_the_start_line_names`** calls
  `set_staging_buffer_size` with no environment override and asserts the pool holds the title's
  size with `StagingFrom::Title`, and that the line says
  `staging 96.0 MiB from the title's request`. Then it sets the environment's override to 128 MiB,
  calls `set_staging_buffer_size(32 MiB)` again, and asserts the switch's size wins, the source is
  `LARP_DSTORAGE_STAGING_MB`, and the line is printed a second time naming it — H's fix, pinned
  through the same tick. That second line is `staging_line`, not `start_line`:
  `dstorage staging changed after the pool started: 128.0 MiB from LARP_DSTORAGE_STAGING_MB`. The
  assertion first looked for `staging 128.0 MiB from …`, which that sentence does not contain;
  `ddc3654d` corrects it. It was found by reading the two tests against the two formatters before
  the gate, not by running them — no test body runs from this box.

Two test-only seams, both the house pattern (`store_stats`' `ON_TEST`, `mipstore`'s, `texsend`'s):

- `STAGING_TEST`, `-1` the environment's / `0` none / else the bytes, consulted by
  `staging_override()` before its latched `OnceLock`. The switch is read once and latched, so a
  test cannot set it in the environment after another test has read it; the override is what lets
  the test name the arm it proves (`set_staging_for_test`, `None` restores the environment's).
- `START_PRINTED` moved from `store_report`'s own static to the module's, so a test can put the tick
  back to its first call. Same atomic, same two relaxed loads on the fast path.

`stats`' `set_on_for_test` and `Clean` became `pub(super)` for the new module's slate, which takes
the stats module's switch slate **and** a serial guard of its own (`START_PRINTED`, the pool's
staging description, the test override) and restores all of it on drop, panics included. The
switch is forced **off**: the start line is not the switch's, and forcing the store's line off is
what makes the tick's output one predictable line (`Store::line` prints nothing for a window with
no interval behind it, so the phases and the store line are silent either way).

**Not pinned, and this is the honest limit:** whether the tests pass under Wine, i.e. whether the
capture sees the tick's `tracing::info!` on a Windows test binary. They are the same
`with_default` shape `gameinput`'s, `safecopy`'s and `host.rs`'s own tests use, so the mechanism is
proven in this tree; these two are not.

## J — the per-second list, and the seam that makes the revert un-writable

`ON_SECOND` sat beside the frame line, one screen from the loop that runs it, so reverting the loop
to the `for` head's temporary form — the guard alive over every body, and `larp-hle`'s
`store_report` registering itself from inside its own tick — restored the hang with every test
green.

- The list now lives in `mod second_reports` (`host.rs:2420-2444`), private, with `add` and `each`.
  `on_second` forwards to `add`; the frame line's per-second block calls `second_reports::each()`
  (`host.rs:15316`), which is `each_report(&LIST)`. The list's name is not in scope at the call
  site, so the old shape is `E0425` there (measurement 1 above) rather than a silent regression.
- **`second_report_tests::the_frame_lines_reports_run_through_the_seam_with_the_list_unlocked`**
  registers a report through `on_second`, runs the seam, and the report `try_lock`s the real list
  while it runs: it must run, and it must find the lock released. `try_lock`, not `lock`, so a
  held guard fails the test instead of hanging the suite — the lesson from A.
  `no_report_runs_with_its_lists_lock_held` keeps its test-local list and now takes the module's
  serial guard, since the two share the module's statics.

**What no test can pin:** that the per-second block calls the seam at all. That needs a `Meter`, a
frame line and a device; deleting the call would compile and every test would pass. The seam's own
behaviour is pinned, the wrong shape is uncompilable, and the comment at the call says which. It is
the one part of J that rests on the comment, and it is said here rather than implied.

## K — `Level`'s two figures are two types

`kept` and `bytes` were both `u64`, so `Level { kept: bytes, bytes: kept, .. }` compiled; the
struct's doc claimed the order could not be got wrong.

`crates/larp-gpu/src/mipstore.rs:59-85`: `Kept(u64)` (a count) and `Bytes(u64)` (a byte figure) are
distinct types, `Level` takes one of each, and `line` unwraps them into `Figures` where it says.
`limit` stays `Option<u64>` — bytes, and `None` before a trim computed one, which is not a ceiling
of zero — so a bytes/limit swap does not compile either. `Level`'s doc now says what the type does
instead of what the field names hoped for. `mips::store_line` builds the two with their types
(`Kept(len)`, `Bytes(kept_bytes)`).

**`mipstore::tests::kept_and_bytes_are_two_types_so_the_swap_cannot_compile`** pins the property
the compiler's refusal rests on: the two `TypeId`s differ. A `#[test]` cannot write a swap and ask
the compiler to reject it; this fails the moment both figures go back into one type, and the
refusal itself is measurement 2. The two existing `Level` builders in the module's tests were
updated to the typed constructors.

## The cosmetic corrections (`02561d7e`)

- **small-send's table** (`2026-12-11-lane-small-send-parts.md`): the seven work sites' `host.rs`
  lines, as of this HEAD — take `8201`/`8362`, copies `8231`/`8374`, retire `8271`/`8392`, readback
  `8307`/`8406`, heap `11650`, tiles `8224`/`11665`, signal `11658` — with a line under the table
  saying why they moved (16 by the merge, 33 by this lane's seam). "eight work sites" becomes
  twelve `part()` calls over seven places, in the commit table and in the mutant note.
- **instrument-fixes' A entry**: `fn each_report` is `host.rs:2460` and the per-second block's call
  is `host.rs:15316` (the record had `2420` and `15226` — 7 and 55 short at `827ade58`, not 16;
  measured against that commit and this one).
- **instrument-fixes' "ten new tests"**: ten is right, and the breakdown was mis-summed by the
  verifier — nine in `larp-gpu` (5 `cardcalls`, 1 `mipstore`, 2 `mips`, 1 `host.rs`) and one in
  `larp-hle`'s `stats`. Measured by counting the `#[test]` lines the lane's two test commits added:
  `3c754ed7` 9, `d5e2f39d` 1. The sentence now states the split and the count, so the arithmetic
  that went wrong is written out.
- **`cardcalls`' module doc** (`cardcalls.rs:30`), and the same sentence in `text`'s doc
  (`:228`): the rows add up to the totals **plus** the reset row the totals leave out. The
  instrument-fixes record's B paragraph said it the wrong way round too and is corrected with them.

## Gate — exact commands and results

From the worktree root, the AGENTS.md `xwin` environment, `CARGO_BUILD_JOBS=4 nice -n 10`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`, at `02561d7e`:

| command (`--target x86_64-pc-windows-msvc`, `--locked`) | result |
|---|---|
| `cargo check -p larp-gpu` | exit 0, 0 warnings, 13 s |
| `cargo check -p larp-gpu --tests` | exit 0, 0 warnings, 14 s |
| `cargo check -p larp-gpu --features diagnostics` | exit 0, 0 warnings, 15 s |
| `cargo check -p larp-gpu --tests --features diagnostics` | exit 0, 0 warnings, 16 s |
| `cargo check -p larp-hle` | exit 0, 0 warnings, 6 s |
| `cargo check -p larp-hle --tests` | exit 0, 0 warnings, 4 s |
| `cargo check -p larp-hle --features diagnostics` | exit 0, 0 warnings, 17 s |
| `cargo check -p larp-hle --tests --features diagnostics` | exit 0, 0 warnings, 4 s |

The target directory was already warm: this session's first `--tests` check of both crates, at
`55da5a5e` (before the two `host.rs` comment edits and the cosmetic commit), took 53 s and was
clean too. `ddc3654d` changes one string literal inside a `#[cfg(test)]` module, so only the
`--tests` shapes can see it; both were re-run after it — `larp-hle --tests` exit 0, 0 warnings,
8 s; `larp-hle --tests --features diagnostics` exit 0, 0 warnings, 2 s.

Docs and backstops, from the worktree: the nine `tests/test_docs_*.py` and
`tests/test_check_no_game_data.py` all pass; `python3 -I scripts/check_no_game_data.py` exit 0. No
`cargo build`, no release build, no game unit running.

## What this lane could not verify

- **The four new tests' GREEN under Wine** (after `ddc3654d`'s correction to the one assertion) —
  two in `larp-gpu`:
  `second_report_tests::the_frame_lines_reports_run_through_the_seam_with_the_list_unlocked`,
  `mipstore::tests::kept_and_bytes_are_two_types_so_the_swap_cannot_compile`; two in `larp-hle`:
  `start_line_tests::the_first_tick_prints_the_pools_start_line_out_of_the_store`,
  `start_line_tests::a_titles_request_sets_the_source_the_start_line_names`. The absolute suite
  counts are the orchestrator's to read.
- **That the start line's capture works on the target's `tracing`.** Same shape as three existing
  test modules in this tree; not run here.
- **No behaviour was measured.** No fps, no frame time, nothing about the stalls. Nothing in this
  lane should be felt by a run: the seam is one call a second and the types are compile-time.

## For the orchestrator's Wine gate

1. `cargo test -p larp-gpu --lib` and `cargo test -p larp-hle --lib`: the four tests above, GREEN,
   and the pre-existing suite unchanged.
2. A run with `LARP_STORE_STATS=1 LARP_DSTORAGE_STAGING_MB=128`: one `dstorage pool start` line
   naming the switch; and, if the title calls `SetStagingBufferSize` later, a
   `dstorage staging changed after the pool started` line naming the request — the two arms I's
   tests pin.

## Risks, said plainly

- **The two start-line tests read globals** (`START_PRINTED`, the pool's staging description, the
  staging override, the stats switch). Their slate serialises them against each other and against
  the stats module's own switch tests; the crate's dstorage queue tests share the same scheduler
  and never read or write `staging`/`staging_from`, so the exposure is a pool constructed while the
  override is set — which changes only a value no other test reads, and the slate restores it.
- **They need the pool to start.** `scheduler()` returns `None` only when not one worker thread
  could be spawned; then `pool_description()` fails with `expect("the pool the tick reads")` rather
  than skipping, which is intended.
- **`STAGING_TEST` is `#[cfg(test)]` but lives in a production function's path.** One relaxed load
  per `staging_override()` call in a test build, none in a release build.
- **J's seam costs one function call a second** and takes the list's lock once, as before. It is off
  every read path.
- **The per-second block's call is not testable** — see J. If a future change deletes it, the
  reports stop printing and no test fails; the reverse (the hang) cannot come back unnoticed
  because it cannot compile.
- **`Kept`/`Bytes` are still `pub(crate)` tuple structs**, so a caller inside the crate can write
  `Kept(bytes)` deliberately. The finding was an accident of two `u64`s in two positions; that
  accident is now a visible choice at the call site.

## Pending

- The Wine gate above, and the run that reads the start line and the staging-changed line.
- A release log that shows either staging arm is the run's, which is the only thing the switch's
  application ever needed — the line exists since G, this lane only proved it is wired.
