# Lane up-fence — 2026-12-08 — upstream `6e1c82a`: held waits and signals keep a `FenceRef`

Branch `lane/up-fence`, worktree `worktrees/up-fence`, taken from `master` `26065db5`.
Import is upstream larpcity/larp `6e1c82a` ("fix(gpu/queue): held queue waits and signals retain a
reference to their fence (#3033)"), cherry-picked with `-x`, so the trailer names the source commit.

| commit | what |
|---|---|
| `ee12e9f5` | the cherry-pick itself, 3 files, +222/−31, unmodified |

No second commit: the change arrives with a test in both modules it touches (see *Tests*), so the
"add a focused test" step had nothing to add — the reasoning is written out below rather than
skipped.

## What the import changes

- `fence.rs:87` — `FenceRef(usize)`: `retain(This)` takes one COM reference (`object::add_ref`),
  `Drop` gives it back through the module's own `release` (`object::release_boxed::<Fence>`);
  `as_this()` and `addr()` for the users.
- `queue.rs:101,111` — `Held::Wait(FenceRef, u64)` and `Held::Signal(FenceRef, u64)` replace the raw
  fence addresses. Retained at the two construction sites only: `signal` (`:964`, behind what the
  queue holds) and `wait` (`:1003`, when the queue has to stand). The drain keeps reading
  `fence.as_this()` (`:403`, `:508`) and the report prints `fence.addr()` (`:611-634`); a drained
  `Held::Signal` hands the handle to `crate::host::late_signal` (`:969`), which now takes a `This`.
- `host.rs:5804` — `Late::Signal(FenceRef, u64)` for a signal deferred behind flights in the air.
  `Line::new()` (`:5841`) replaces the inline static initialiser, `Line::push_signal` (`:5857`) is the
  one retaining path and answers `false` on an idle line (nothing enqueued, nothing retained),
  `settle_late_signal` (`:5866`) sets through the handle, `late_signal` (`:6878`) takes a `This` and
  goes through `push_signal`, and the settle loop (`:9964`) settles through `settle_late_signal`.

Net effect: a fence the title releases early stays alive while a queue or the line still names it.
Before this, the drain and the settle read a freed object (the review doc's "the set's only
use-after-free").

## Coherence in this tree — read, not compiled

- **Every construction site passes a `FenceRef`.** The three are `queue.rs:964`, `queue.rs:1003`,
  `host.rs:5861` (via `push_signal`); nothing else builds `Held::Wait`, `Held::Signal` or
  `Late::Signal` — `git grep -n 'Held::\|Late::'` outside `queue.rs`/`host.rs` finds no runtime use
  (the name `Held` is used by unrelated types elsewhere - `larp-hle/src/mapmouse.rs`, `apps/larp/src/heap_events.rs`, `constcheck.rs`, `finals.rs`, `rt.rs`, `texevents.rs` - but nothing outside `queue.rs`/`host.rs` builds the gpu variants). Every pattern match over the two
  enums was converted (`queue.rs:403,418,507,611,620,631,641,644`; `host.rs:6961,6998,9964`).
- **`fence.rs` and `queue.rs` are byte-identical to upstream's post-commit file** —
  `git diff 6e1c82a -- crates/larp-gpu/src/fence.rs crates/larp-gpu/src/queue.rs` is empty. So the
  long lines upstream wrote (`queue.rs:620`, `:633`) are upstream's, not ours to reformat; the tree
  has no `cargo fmt --check` gate (`.github/workflows/larp.yml`), and 600+ lines in these files
  already exceed `rustfmt.toml`'s `max_width = 100`.
- **`host.rs` took a 3-way merge** ("automatic merge") and the merged file is exactly upstream's
  post-commit version in every region the commit touches: the only differences against `6e1c82a` are
  our own hunks at `:3154` (`windows_amd`/`LARP_NO_LIVE_QUADS` start lines) and `:14548+` (`Meter`'s
  `worst`/`Window`). No hunk of the import is missing, duplicated or context-shifted.
- **Adaptation: none was needed.** The commit's premise holds here unchanged: `Held`/`Late` are
  private to `larp-gpu`, `FENCE_IIDS`/`create`/`set`/`value` and `object::add_ref` are as upstream
  has them, and our divergence in `host.rs` sits in `create()` and the frame-rate `Meter` — neither
  touches the line or the queues.

## Tests — both from the commit, both new

| name |
|---|
| `queue::tests::queued_wait_and_signal_retain_fence_until_drained_or_queue_released` (`queue.rs:1851`) |
| `host::late_signal_tests::late_signal_retains_fence_until_settled_or_dropped` (`host.rs:6896`) |

Nothing else was added, and here is why that is the answer rather than an omission:

- Each module the lifetime change touches has a test, and each test's assertion is an `add_ref`
  delta the pre-change code cannot satisfy: `refs(gate) == 2` after `wait` (`Held::Wait(fence as
  usize, …)` left 1), `refs(signalled) == 2` after `signal`, `refs(f1) == 2` after `push_signal`. So
  the queue test is RED on the old shape by construction; the host test pins the new helpers and cannot compile against the old shape, so it guards the contract rather than demonstrating the regression (verifier, 2026-12-09).
- Both do the case the brief asks for — the title drops its own reference while the wait/signal is
  still queued (`release_com(gate)` -> 1, then `crate::fence::value(gate)` is read, a use-after-free
  before the fix) — and both cover the drop side: a drained `Held::Signal` releases (`refs == 1`), a
  released queue releases what it still holds, an unsettled `Late::Signal` releases (`line.clear()`
  -> `refs(f3) == 1`), and an idle line retains nothing at all.
- The one path with no test is a drained held signal that defers *again* into `LINE` (`host::late_signal`
  returning `true` while the queue's own reference is about to drop). Reaching it needs `late()` and a
  flight in the line, i.e. a real host — a device test, and the retention it would exercise is the
  same mechanism one level down, already covered by `push_signal`'s own test. Writing an always-green
  test for it would be worse than saying so here.

## Gate — for the orchestrator

Focused (the two new names, no device needed; `host.rs` is a crate-root module, so the path has no
`tests::` in the middle):

```sh
cd <repo>/worktrees/up-fence && \
export PATH="$HOME/.cargo/bin:$PATH" && \
WINEPREFIX=/home/manse/.hermes/cache/scratch/up-fence-pfx WINEDEBUG=-all \
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine CARGO_BUILD_JOBS=2 nice -n 19 \
cargo test --locked -p larp-gpu --lib --target x86_64-pc-windows-msvc -- \
  --test-threads=1 --exact \
  queue::tests::queued_wait_and_signal_retain_fence_until_drained_or_queue_released \
  host::late_signal_tests::late_signal_retains_fence_until_settled_or_dropped
```

Expected: `running 2 tests` … `2 passed; 0 failed`. Anything short of that shape (`0 filtered out`
beside a pass, or one name) is a gate failure, not a pass by absence — a path missing `host::` selects
zero tests and exits 0. An unused `WINEPREFIX` path initialises on first run; any initialised prefix
under `~/.hermes/cache/scratch/` does for these two, which make no device.

Whole library, serial (the shape to compare against `master`):

```sh
cd <repo>/worktrees/up-fence && \
export PATH="$HOME/.cargo/bin:$PATH" && \
WINEPREFIX=/home/manse/.hermes/cache/scratch/up-fence-pfx WINEDEBUG=-all \
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine CARGO_BUILD_JOBS=2 nice -n 19 \
cargo test --locked -p larp-gpu --lib --target x86_64-pc-windows-msvc -- --test-threads=1
```

Expected: `master`'s total + 2 (the two names above), the same failure names, device tests still
`#[ignore]`d. The lane cannot quote `master`'s total — it ran nothing.

The non-cargo check for this tree: `python3 -I scripts/check_no_game_data.py` (passes here, on the
committed tree including this note).

## What could not be verified here

- **Nothing was compiled or run** (lane rule: the orchestrator owns every build and every Windows/Wine
  test). The refcount figures the two tests assert are read off the code, not measured. If the
  focused run fails, the first thing to check is `object::add_ref`/`release_boxed` pairing on a fence
  made by `fence::create` — not the test's arithmetic.
- **The deadlock question the import newly raises.** A fence's last release can now happen under a
  lock it never was freed under before: inside a queue's `held` guard (`drain_held_with` drops the
  `FenceRef` of a met wait while it still holds that lock), under `RELEASING`/`WAITING` (`queue::release`
  drops the queue's `held` vector inside `release_boxed_held`'s `hold`), and during a settle. The
  free path takes only `PRIVATE`/`NAMED` (`object::release_boxed_held`), which no queue, line or
  fence-settle path takes while holding one of those, so no order inverts today — but this is an
  argument from reading, not a lock-order run. Named because it is the only new hazard shape the
  import introduces.
- **`framewaits` still keeps raw fence addresses** (`framewaits.rs:173,186`): `signalled(fence as
  usize, value)` files an address in a bounded pending list. Telemetry only — it compares addresses
  and dereferences nothing, so a freed fence cannot be read there, only mis-correlated. Upstream left
  it in the same commit set; left alone here, outside the fix's mechanism.

## Risk

- Behaviour change reachable only when the title releases a fence it has queued a wait/signal on
  before the wait is met. Correctness is the point; the cost is that such a fence's memory now stays
  resident until the queue drains or is released — bounded by what the queue holds, and the held
  queue is drained at every signal/submission of the host it stands behind.
- `queued_wait_and_signal_retain_fence_until_drained_or_queue_released` drains inside
  `releasing(Releaser::Fence)` and asserts the queue leaves `WAITING`; if a later change makes
  `drain_held_with` re-queue a met-then-refilled wait, this test moves. That is the test working.
- The upstream review doc (`docs/knowledge-base/2026-12-08-upstream-tip-review.md:99`) predicts
  "clean — 4 files" for this commit; it is 3 (`fence.rs`, `host.rs`, `queue.rs`, +222/−31). No
  conflict was expected and none appeared. Not edited here — that page is master's.
