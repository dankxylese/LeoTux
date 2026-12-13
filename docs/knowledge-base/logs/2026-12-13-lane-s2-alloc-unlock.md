# Lane s2-alloc-unlock — GPU memory goes after the locks that guard it

Branch `lane/s2-alloc-unlock`, worktree `worktrees/s2-alloc-unlock`, cut from master `3138e4eb`. Brief:
port upstream `134918fa` (#6276, *let GPU memory go after the locks that guard it, not under them*),
test first — `Slabs::place` hands a heap it let go back to its caller, which drops it after the
unlock, and `mips::read_into` makes (and zeroes) its buffer before it takes `MIPS`.

Why here: the allocator's **supply** is closed — `may still be on the card` read 0.0 in 1,956 windows of
the run this lane follows — so what is left on that path is serialization. A heap's last reference
dropped under `SLABS` waits in the driver while every other placement waits on the lock, and the read
path zeroes megabytes under `MIPS` on the world-entry path (547 ms in the best run).

Nothing was launched, no Windows test binary was run, no cargo ran while a `leotux*` unit was active,
and no game data was read or written. `larp-gpu` is the Windows target only: its tests were **compiled**
here and not executed, so the two this lane adds are claims until the orchestrator's Wine gate reads
them. What they can be shown to do on a host build is §2b, and it is a mirror of the module's text
rather than the crate's own binary.

## 1. The change, in two halves

**`crates/larp-gpu/src/ownedslab.rs`.** `Slabs::place` used to let the heap go itself, `self.now =
None`, and that drop happened where `SLABS` was held: it can be the heap's last reference, and its
release then waits in the driver while every other placement waits on the lock. It now answers a
`Placing<H>` — `placed`, the placement as before, and `gone`, the heap placed in before if it was let
go — and the only code that sees both sides of the guard drops `gone`, after the unlock. Since the
verifier's round that code is one function, `place_locked`, which every caller goes through and
`place(size)` is that call on `SLABS` (`f77f29d3`, §2d):

```rust
fn place_locked<H: Clone>(slabs: &Mutex<Slabs<H>>, size: u64, make: impl FnOnce() -> Option<H>)
    -> Option<(H, u64, Placed)>
{
    let p = slabs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .place(size, make);
    // After the lock: the heap let go may be released here.
    drop(p.gone);
    p.placed
}
```

The guard is a temporary of that `let`, so it is released at the statement's end, before `drop(p.gone)`.
The kept count goes only once the placement is certain: the fit of a fresh heap is now asked before
`counts.kept` takes the heap's share, so a refused fit no longer takes a share and gives it straight
back. The heap let go's `Book` still goes in `place` — an atomic, no driver. Nothing else moves: the
same heaps, the same offsets, the same counts.

**`crates/larp-gpu/src/mips.rs`.** `read_into` zeroed its buffer inside `with_mips`, so a read of
megabytes held `MIPS` for the memset while every other thread that wanted the handles waited. The buffer
is made before the lock now, and the closure takes it (`move`). Every way through the closure kept the
buffer anyway — a change refused, a handle unknown: the bytes are dropped when they land — so no path
changes shape, only when its memory is made.

## 2. The test, and the RED

`412825f4`, tests only, in `ownedslab.rs`'s `tests` module (extended by `605d3870`, §2d):

- **`the_heap_let_go_is_released_after_the_lock`** — the invariant, through a Drop side effect. A
  stand-in heap (`Stand`) holds the allocator's lock **weakly** and, let go, asks it: `try_lock` on a
  lock this thread holds answers `WouldBlock`, so a release made under the lock is counted apart from
  one made after it (`Probe::under` / `Probe::outside`). The placement goes through `place_locked` —
  the production function (`f77f29d3`, §2d) — with the test's own allocator. Sixteen copies of
  `LARGEST` fill a heap; the seventeenth is placed in a second and the first is let go — asserted to be
  released **once, outside** the lock, and that nothing else is released under it as the copies that
  keep it are dropped. Then the other way a heap is let go: `kept` raised past the bound, the second
  heap filled, and a placement the bound refuses — its heap is handed back outside the lock too, which
  is the path an unasserted drop could have hidden in.
- **`the_heap_let_go_is_handed_back`** (upstream's own test, hand-fitted) — the heap comes back to the
  caller also when no new heap may be made (nothing alive, the bound reached), and a placement refused
  that way keeps no placement.

### 2a. The measured REDs

```
$ cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests     # at 412825f4
error[E0609]: no field `gone` on type `Option<(ownedslab::tests::Stand, u64, ownedslab::Placed)>`
   --> crates/larp-gpu/src/ownedslab.rs:316:16
error[E0609]: no field `placed` on type `Option<(ownedslab::tests::Stand, u64, ownedslab::Placed)>`
...
error[E0609]: no field `gone` on type `Option<(u32, u64, ownedslab::Placed)>`            (×3)
error[E0609]: no field `placed` on type `Option<(u32, u64, ownedslab::Placed)>`          (×4)
error: could not compile `larp-gpu` (lib test) due to 9 previous errors
exit 101
```

Nine, all in the lane's two tests: `Slabs::place` hands nothing back yet. The count worked out before the
run was seven; the two extra are the hand-back test's `first.placed` and `alive.push(...placed)` paths,
which that count forgot.

```
$ the same command                                                        # at 605d3870, §2d
error[E0425]: cannot find function `place_locked` in this scope
   --> crates/larp-gpu/src/ownedslab.rs:354:26     (and 361:22, 376:26, 381:23)
error: could not compile `larp-gpu` (lib test) due to 4 previous errors
exit 101
```

### 2b. The behavioural RED, on a host build of the same text

A compile error says the field does not exist, not that the heap was released under the lock. The
question is answered here, because `larp-gpu`'s tests only build for the Windows target and a subagent
may not run a Windows test binary:

- `core` — the module's own text from `/// The bytes of a heap.` to the last line before `static
  SLABS`, verbatim, from three places: master `3138e4eb` (the old `Slabs::place`), upstream's `134918fa`
  (the new one), and this lane's `ownedslab.rs` as `f77f29d3` leaves it (with `place_locked`). The
  Windows-only statics (`SLABS`, `make`) are replaced by a stand-in heap and a static allocator; nothing
  else is touched.
- the tests are the committed `tests` module, verbatim.

| build | result |
|---|---|
| old `Slabs::place`, the old four lines copied into the harness | **panicked** — `the heap let go is released once, outside the lock  [under 1, outside 0]`, `left: (1, 0)` / `right: (0, 1)`, exit 101 |
| `134918fa`'s `Slabs::place`, the four lines copied | `PASS: under 0 outside 18`, exit 0 |
| the lane as `f77f29d3` — the tests against the production `place_locked` | **9 passed; 0 failed** in 0.20 s |

The first two rows are the round-one harness, superseded by §2d: what they exercised was a copy. The
third is the committed text read green, which the Windows gate cannot do here.

Both mutations, on the lane's own text (`f77f29d3`):

| mutation | result |
|---|---|
| the lock held across the release **inside `place_locked`** — `let mut held = slabs.lock()…; let mut p = held.place(…); drop(p.gone.take())` | **8 passed, 1 failed**: `the heap let go for a new one is released once, outside the lock`, `left: (1, 0)` / `right: (0, 1)` |
| the retire moved below the bound check, with `self.now = None` on the refused path — so a refused placement drops its heap under the lock | **7 passed, 2 failed**: the refused assertion `left: (1, 1)` / `right: (0, 2)`, and `the_heap_let_go_is_handed_back` `left: None` / `right: Some(2)` |
| neither — the lane as it stands | 9 passed |

Restored after each: 9 passed. The second is the coverage the verifier asked for: before it, the
refused path's drop was unasserted, so hiding it there redded nothing.

A first attempt at the first mutation dropped `p.gone` while the guard was still a temporary of the same
`let` — i.e. after the unlock — and passed. Worth recording: it is the shape of the fix too, and it says
the guard's lifetime is doing half the work.

### 2c. Why `mips` has no test

The ordering is the whole change and has no observable effect other than contention, so pinning it
needs a probe on the lock, which needs `read_into` to run, which needs a mip handle — and a handle is
made with a host texture (`Hosted::for_handle`), so it needs a device. An unknown handle would drive it
through the premise path and a `premise`-wrong warning in the gate log, which is a false alarm no
reader of a gate log should have to triage. The change is compiled and review-only; §6 says so.

**A revert reds nothing.** The change is a move of one statement's scope, with no test and no counter
behind it: undoing it — zeroing back inside `with_mips` — leaves every gate green, every test passing and
every line of output unchanged. Nothing in this tree will say if a later merge drops it. This page is the
only record that it was made, and §4's `preparing` reading is the only thing that would show it working.

### 2d. The verifier's round: the test drove a copy

Round one's verdict was pass with notes, and the first was this: the probe called `place_under_the_lock`,
a hand copy of the four lines that make a placement, so an edit that held the guard across the drop
*inside* `place(size)` redded nothing — the copy was what was under test.

Closed in two commits. `605d3870` (tests) points the probe at `place_locked` and adds the refused path:
`kept` raised past the bound, the current heap filled, one more placement, the probe read again. Then
`f77f29d3` factors the four lines out of `place(size)` into `place_locked<H: Clone>(slabs: &Mutex<Slabs<H>>,
size: u64, make: impl FnOnce() -> Option<H>) -> Option<(H, u64, Placed)>` — the lock, the placement, the
unlock, the heap let go dropped only then — and `place(size)` is that call on `SLABS`. No behaviour
changes: same lock, same order, same drop after the unlock. The face of the production path the probe
drives is now one function's, and §2b's two mutations are the evidence that it is: the first holds the
guard across the release inside it, the second hides the hand-back on the refused path.

## 3. The gates

All from the worktree root, one job at a time (`CARGO_BUILD_JOBS=1 nice -n 19`), under the xwin
environment of the brief; every cargo run `--locked`.

| at | command | result |
|---|---|---|
| `412825f4` (tests only) | `cargo check … -p larp-gpu --tests` | **RED**: 9 × `E0609`, `could not compile larp-gpu (lib test)`, exit 101 |
| `7f3d92f1` (ownedslab) | `cargo check … -p larp-gpu --tests` | **GREEN**: 3.08s, exit 0, 0 warnings |
| `7f3d92f1` | `cargo check … -p larp-gpu` / with `--features diagnostics` | **GREEN**: 2.35s and 3.28s, exit 0, 0 warnings |
| `7f3d92f1` | `cargo check … --tests --features diagnostics` | **GREEN**: 4.11s, exit 0, 0 warnings |
| `6c374f28` (mips) | the same four arms | **GREEN**: 2.51s, 3.11s, 3.30s, 3.89s — each exit 0, 0 warnings |
| `605d3870` (tests, §2d) | `cargo check … -p larp-gpu --tests` | **RED**: 4 × `E0425`: cannot find function `place_locked`, exit 101 |
| `f77f29d3` (§2d) | the four arms, in order `""`, `--tests`, `--features diagnostics`, `--tests --features diagnostics` | **GREEN**: 2.59s, 3.16s, 3.62s, 4.33s — each exit 0, 0 warnings |
| HEAD (the record's commit) | `--tests`, and `--tests --features diagnostics` | **GREEN**: exit 0 — no code differs from `f77f29d3` |
| `7f3d92f1`, `6c374f28`, `f77f29d3` | `rustfmt --check crates/larp-gpu/src/ownedslab.rs` | clean at each |
| `6c374f28` | `rustfmt --check crates/larp-gpu/src/mips.rs` | **not clean — and not asked to be**: the file carries hundreds of pre-existing formatting diffs at master (single-line struct literals, `let … else { return }`), so nothing was reformatted there; this lane's 4-line diff follows the file's own style |
| HEAD | `python3 -I scripts/check_no_game_data.py` | exit 0 |
| HEAD | `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 exit 0 |

The lane's first check built the dependency graph behind `larp-gpu` (a killed run had already built it,
so the RED cost minutes rather than the 20–40 a cold tree takes); every check after a fix is incremental
and the eight arms above were re-run per commit at the end, with nothing else compiling.

## 4. What a run must read

One release run, same save, `LARP_CARD_TIMES=1 LARP_STALL_S=1`, against the run the register holds as
this lane's baseline. This change moves a wait, it removes no work, so the readings are "the same, and
not worse":

| what | where | what it must show |
|---|---|---|
| `preparing` — the frame line's `N ms preparing` (`SUBMISSION_US[0]` a frame) | the frame line | median holds at **4.6 ms**. A *rise* is the reading that matters: the retired heap's release, or a read's memset, moved into the prepare window instead of out of it |
| the opens that waited | the allocator line (`allocators.rs`): `<n> of the window's opens onto one over <bar> ms`, and `the longest open onto one whose lists may still be on the card` | **no growth**. `SLABS` is not this pool, so a rise here is not this lane's wait moving — it is the placement path getting slower for another reason and the lane's claim does not hold |
| the card's slow calls | `cardcalls`: the slow ones and the longest | unchanged. If a host call grows while `preparing` holds, the release went somewhere the frame line does not price |
| the worst frame | the frame line's `interval longest`, and the worst-frame page | **unchanged**. A lane that only reorders waits cannot lower it; if it rises, the release or the memset is on a path it was not on |
| the reads | the mip handles line (per frame): reads into transient buffers, and MB | unchanged — the buffer is the same buffer, made earlier |
| the store | the mip store line (`LARP_CARD_TIMES`) | unchanged; a read's buffer held across the lock is not kept memory |

**Falsifiers.** `preparing` rising with `cardcalls` flat means the wait became a memcpy in the window
(the zeroing is now outside `MIPS` but still on the prepare thread, which is what upstream chose: the
memset is per read, the lock is shared). The allocator line's opens that waited rising while the supply
reads 0.0 in every window means the serialization was not this lock, and the next lane is in
`crate::hostmem` rather than here. Either way it is recorded as a negative, not retried.

## 5. Commits

| commit | what |
|---|---|
| `412825f4` | `test(gpu/ownedslab)`: the retired heap is released after the lock (Drop probe), and handed back also when no new heap may be made — the measured RED of §2a |
| `7f3d92f1` | `cherry-pick(gpu)`: `Placing`, `Slabs::place` handing the heap back, `place(size)` dropping it after the unlock, the kept share taken only once the placement is certain (`ownedslab.rs`) |
| `6c374f28` | `cherry-pick(gpu/mips)`: `read_into` makes its buffer before the `MIPS` lock (`mips.rs`) |
| `605d3870` | `test(gpu/ownedslab)`: the probe drives `place_locked` and both ways a heap is let go — the verifier's round, §2d (RED: `E0425`) |
| `f77f29d3` | `cherry-pick(gpu)`: `place_locked`, the placement path's guard in one function; `place(size)` is that call on `SLABS` (§2d) |
| this page | `docs(knowledge-base)`: the lane record, with the round after the verifier's notes |

Nothing was merged, pushed or rewritten; the main checkout, `AGENTS.md`, `TODO.md`, the work register
and the tracker are untouched. The lane's own first two fix commits were re-pointed once, before this
page, to rewrap one comment sentence in the module note of `ownedslab.rs` — no code changed in that
rewrite — so the shas above are the final ones.

## 6. What could not be verified

- **The two `larp-gpu` tests, in the crate.** Compiled, not executed: a subagent may not run a Windows
  test binary. They read green on a host build of the same text, and their two mutations fail it (§2b) —
  but that harness is the module's text compiled on the host, not the crate's test binary, and it is not
  the gate.
- **That the release now happens after the unlock in the running layer.** The shape is four lines and
  the guard is a temporary of the `let`, so it is read rather than measured; a device run's `cardcalls`
  longest and `preparing` are what would show it.
- **The mips half at all.** No test (§2c), no timing instrument: whether `MIPS` was ever the wait a
  thread sat on is the run's question, and this lane's only claim is that the memset is no longer inside
  it.
- **That the heap's release is what the lock was waiting for.** The supply lane's `may still be on the
  card` 0.0 says the placement path is not losing heaps; nothing here measures how long a last
  reference's release takes in the driver, and the run reads it only through `preparing` and the slow
  calls.
- **A cold-start comparison.** The dependency graph was already warm when this lane's first check ran
  (a killed run had built it), so the 12.66 s and the 4.71 s say nothing about a cold check.
