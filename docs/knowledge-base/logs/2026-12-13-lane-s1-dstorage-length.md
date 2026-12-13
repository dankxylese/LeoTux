# Lane s1-dstorage-length — a file's length asked once, not before every read

Branch `lane/s1-dstorage-length`, worktree `worktrees/s1-dstorage-length`, cut from master `264c7a77`.
Four commits and this record (the port, the record, and the verifier's two rounds on the
wording). Port of upstream `3771517c` (#6267) onto our
`crates/larp-hle/src/modules/dstorage.rs`, which differs from upstream's parent: the range check is
ours, at our own call site.

Nothing was launched, no Windows test binary was run (a lane may not; the orchestrator gates), nothing
merged, pushed or rewritten, and `AGENTS.md`, `TODO.md`, the work register and the tracker are
untouched.

## What was wrong

`read_file_bytes` checks a request's range against the file's length before it allocates the size the
title asked for, so a request past the end fails with `END_OF_FILE` instead of allocating 4 GiB on the
way to failing. That check is ours, imported as `2983973f` (upstream `9344c6e`, #5914), and it asks the
length **before every read**:

```rust
let file_len = state.file.metadata().map_err(|error| from_win32(&error))?.len();
```

Under Wine `metadata()` is a wineserver round trip, and the storage workers queue on it. Upstream
measured the zone `dstorage: read the source` going from **0.051 ms to 1.756 ms a read** with ten
workers (Tracy, RX 9060 XT, GE-Proton, same drive route), with streamed high-res textures arriving
seconds late, and fixed it in `3771517c` (#6267) — itself a port of the fix `@LloydNicholson` posted on
#5914 (his commit `9e14f336` on `c2f2cc12`).

## The change

The shape upstream used, ported rather than the patch applied (our file's `File` is not theirs):

| | ours before | after |
|---|---|---|
| the field | — | `len: OnceLock<u64>` on `File`, made empty by `File::new` |
| the ask | `state.file.metadata()?.len()` at the call site | `File::len()`: `self.len.get()` first, `metadata()?.len()` on a miss, `get_or_init` keeping the answer |
| the call site | `state.file.metadata().map_err(…)?.len()` | `state.len().map_err(…)` |
| the range check | `offset + source_size > file_len` → `END_OF_FILE` | **unchanged** |

Three notes on the shape, since our structure differs from upstream's:

1. **`OnceLock` is already imported** here (`use std::sync::{Condvar, Mutex, MutexGuard, OnceLock}`),
   where upstream spells it `std::sync::OnceLock` — the only difference from their `File::len` is that
   spelling.
2. **Upstream's test-side struct literals do not exist here.** Every test builds a `File` through
   `File::new` (it is the only constructor), so upstream's three `.. len: std::sync::OnceLock::new()`
   hunks in `queue_tests` are not needed: only `new` learns the field.
3. **The length is kept at the first read, not asked at open** — considered and rejected. `open_file`
   already reads the metadata once, in `store::FileId::of` (it keeps the size and time the decoded-result
   store tells files apart by), so seeding the `OnceLock` from it would give **zero** asks in the read
   path. Rejected because it couples the range check's length to the store's file identity, which is
   `Option` and is `None` when the metadata could not be read — the fallback would still be this very
   `OnceLock` — and because the saving would be one ask per *file*, not per *read*, which is the bug.
   Two `OnceLock`s or a `pub(crate)` accessor on `FileId` would both be more machinery for a per-file
   ask that only ever happens once.

The archives are the title's read-only files: their length cannot move while the handle is open, which
is what makes the kept answer sound rather than stale. A simultaneous first read may ask twice — two
workers reaching an unread file both miss, and the first answer is kept (harmless, and inherited from
upstream's shape).

## The test, and why it is a seam

`queue_tests::a_files_length_is_asked_at_the_first_read_and_kept` reads one five-byte file **four**
times — three ranges that fit and one past the end — and requires two things:

* the host was asked the length **once** across those four reads;
* the read past the end still fails with `END_OF_FILE` (the range check is kept, not dropped);
* after the fix it also asserts the kept value is `Some(&5)`: the length the reads compared against.

Upstream's own test is the third assertion alone (`state.len.get() == Some(&5)`), and it cannot be a RED:
it names a field that only exists after the fix, so on the old tree it does not compile. The ask count is
the part that can fail first, and it needs a seam: `#[cfg(test)] std::thread_local! LENGTH_ASKS`, bumped
in exactly one place — where the `metadata()` call is. A **thread-local**, not a static, because libtest
runs every test on its own thread and the module's other tests read files too: a process-global counter
would be the order-dependent shape this tree has paid for before.

The seam's position is what gives the assertion teeth, and it is why the test can kill two mutations
rather than one:

| mutation | what the test sees |
|---|---|
| the cache removed (`File::len` asks every time) | 4 asks, seam 4 → red |
| the call site reaching past the cache (`state.file.metadata()` again) | 0 asks through the seam → red, because the test asserts `== 1`, not `< 2` |

## The measured RED

The crate's own test was **not executed here** (below). What was measured is the control flow, on the
host, with the same shape — `read_file_bytes`'s prelude in three arms, four reads of a five-byte file,
the seam where it sits in each tree (the fixture is
`~/.hermes/cache/scratch/s1-dstorage-length/ask-count.rs`, outside the repository):

```
before: offset 0 fits true (len 5); ...; before: offset 3 fits false (len 5);
before: 4 reads, 4 real asks, seam counted 4, kept None -> the test's `== 1` is RED
after : offset 0 fits true (len 5); ...; after:  offset 3 fits false (len 5);
after : 4 reads, 1 real asks, seam counted 1, kept Some(5) -> the test's `== 1` is GREEN
bypass: offset 0 fits true (len 5); ...; bypass: offset 3 fits false (len 5);
bypass: 4 reads, 4 real asks, seam counted 0, kept None -> the test's `== 1` is RED
```

So the assertion committed RED (`4e0402fd`) reads **4** on that tree against its expected **1**, and the
bypass arm shows the `== 1` form is not passed by a call site that never goes through the cache. The
executed RED is the orchestrator's: `cargo test -p larp-hle --target x86_64-pc-windows-msvc --lib --
--exact modules::dstorage::queue_tests::a_files_length_is_asked_at_the_first_read_and_kept`, at
`4e0402fd` (expected: one `FAILED` line reading "asked its length 4 times"), and the same filter at
`6522c401` for the GREEN.

## Gates

From the worktree root, with the xwin environment of the brief (`CC_x86_64_pc_windows_msvc` /
`CXX_x86_64_pc_windows_msvc` through `scripts/clang-cl-xwin`, `AR_…=llvm-lib`, the lld-link linker, the
three `LIB` paths, `CARGO_BUILD_JOBS=1 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`), no
`CARGO_TARGET_DIR` and no `leotux*` unit active:

| gate | result |
|---|---|
| `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests` (at `4e0402fd`, the RED commit) | **rc=0**, 0 warnings, 0 errors, 109 s cold |
| the same, at `6522c401` (the fix) | **rc=0**, 0 warnings, 0 errors, 2 s |
| `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc` (no `--tests`, no features) | **rc=0**, 0 warnings, 0 errors, 3 s |
| the same with `--features diagnostics` | **rc=0**, 0 warnings, 0 errors, 21 s |
| the same with `--tests --features diagnostics` | **rc=0**, 0 warnings, 0 errors, 4 s |
| the gate's own probe: one type error in the new test (assert `"one"` against a `u32`) | **rc=101**, `error[E0308]: mismatched types` then `error: could not compile `larp-hle` (lib test)` — the `--tests` check does type-check this test module, so the four greens above are about this code and not a stale cache |
| Windows test binary (RED or GREEN) | **not run** (lane rule: the orchestrator runs those) |

One warning was found and fixed inside the RED commit before it was committed: a `///` doc comment on a
`thread_local!` invocation (`warning: unused doc comment`, `rustfmt does not generate documentation for
macro invocations`) — it is a `//` comment now, and the four gates above read 0 warnings.

`rustfmt --check` is **not** this file's gate: it wants to rewrap 73 pre-existing lines over the 100-column
width (and the whole of `destinations.rs` / `stats.rs` / `store.rs` under it), so the tree is not
rustfmt-clean at its own `rustfmt.toml`. The two added lines over the width are 110 and 102 characters,
against lines already in the file (125 at `dstorage.rs:711`).

The docs gates on the committed tree (after this record): `tests/test_docs_*.py` — 4, 4, 7, 3, 2, 2, 3,
2, 2 tests, all `OK` (cli flags, design rows, links, list items, pr template, repeated lines, repo paths,
table ids, table rows), `tests/test_check_no_game_data.py` 8 tests `OK`, `python3 -I
scripts/check_no_game_data.py` rc=0, `python3 scripts/tests/test_larp_run.py` 66 tests `OK`.

## Commits

`git show --stat` counts, branch `lane/s1-dstorage-length` on base `264c7a77`:

| commit | what | `git show --stat` |
|---|---|---|
| `4e0402fd` | `test(dstorage)`: the seam (`LENGTH_ASKS`, `count_length_ask`, `length_asks`) and the test that requires one ask across four reads, with `END_OF_FILE` still proved | 1 file changed, 50 insertions(+) |
| `6522c401` | `cherry-pick(hle/dstorage)`: `File::len` with `len: OnceLock<u64>`, the call site asks it, the doc comment names the kept length; the seam moves into `len()`; the test gains the kept-value assertion | 1 file changed, 32 insertions(+), 5 deletions(-) |
| `c2142520` | `docs(knowledge-base)`: this record | 1 file changed, 199 insertions(+) |
| this commit | the verifier's three notes: the doc on `File::len` (a simultaneous first read may ask twice, and it names the one place allowed to ask a file's length), the guarantee above reworded to what the seam counts, and these totals | 2 files changed |

The code alone is `1 file changed, 89 insertions(+), 3 deletions(-)` against `264c7a77`, all of it
`crates/larp-hle/src/modules/dstorage.rs`; with this record the lane is `2 files changed, 295
insertions(+), 3 deletions(-)`.

## What a run would read to accept it

The acceptance the register names is the read path's own figure, `dstorage: read the source`, against
the **110–142 µs a read** quiet floor (`docs/knowledge-base/logs/2026-12-11-run-stutter-sda.md`, quiet
seconds on `sda`) and the **2,649 µs a read** of the `read` phase in the stutter phases run
(`docs/knowledge-base/logs/2026-12-11-run-stutter-phases.md`; 4.36 ms timed a read in all, the device's
own latency for the same 33 KiB read 66 µs).

Read it in this order, because the ask is not in the phase the register quotes:

1. **Tracy, zone `dstorage: read the source`** — where this ask was charged, and where upstream's
   0.051 → 1.756 ms was measured. With the fix it should cost one `metadata()` per file over the whole
   run, so the zone's per-read figure should fall to the read itself. This is the only figure that can
   show the fix directly.
2. **Tracy, zone `dstorage: request`** — the request's wall, of which the source read is a part. The
   microseconds the ask cost sat here, outside every timed phase, so a request's wall falling by more
   than the phases' own figures moved is the second reading.
3. **The phases line (`LARP_STORE_STATS`), `read N us a read`** — against 2,649 µs in the stutter phases.
   Note for the reader: **the printed phase line cannot show this fix.** `Phase::Read` wraps
   `read_from` only (`stats::timed(Phase::Read, …)` inside `read_into`), and the ask sits above it in
   `read_file_bytes`, inside the `dstorage: read the source` zone and outside every phase — so the six
   phases' sum does not include it. A run whose phases line is unchanged and whose `dstorage: read the
   source` figure dropped is the expected shape, not a failure of the fix.
4. **The requests line** — reads a second and µs a read (1,224 a second and 4.36 ms in the stutter
   phases, 977 a second at quiet seconds in the `sda` run). More reads a second at equal CPU is the
   end-to-end statement, and it is the one that matters for textures arriving late.

If `dstorage: read the source` does not fall toward the 110–142 µs floor, the register's own falsifier
applies: the metadata regression was not (or not all of) the read path's cost, and the read-size row
stays parked.

## What this lane could not verify

* **That the crate's new test passes or fails.** No Windows test binary may be run here (nor any build,
  nor `wine`), so the RED is measured on a host fixture of the control flow and the assertion's numbers
  are a prediction for the crate's own test until the orchestrator runs it. `cargo check --tests` proves
  the test compiles and its names resolve — with the gate's own probe above showing it type-checks this
  module — and nothing more.
* **That the ask really is a wineserver round trip on this box, or what it costs here.** The cost is
  upstream's measurement (0.051 → 1.756 ms a read with ten workers); this lane removes the call and does
  not measure the removal. That is a run's job, above.
* **That no path takes the length some other way.** `state.file.metadata()` was the module's only
  `metadata()` call in the read path (the other is `store::FileId::of`, once at open), so there is no
  second per-read ask to find. A future caller could add one, and only a grep for `metadata()` in this
  module — or review of the doc on `File::len`, which is the one place allowed to ask — would catch it;
  the seam counts asks of `File::len`, not asks of the host. What the test catches is a call site
  **replaced** by a bare ask (0 through the seam, asserted `== 1`) or a cache removed (4); a second ask
  **added** beside `File::len` leaves it green.
* **The per-worker handle path against the kept length.** Reads go through whichever handle the arm
  gives them (`File::reader`), while the length was asked on `state.file`. All handles are `ReOpenFile`s
  of the same file object and the files cannot change length while open, so the answer is the same
  object's; the test exercises the one-handle arm (`Handles::One`) only.
