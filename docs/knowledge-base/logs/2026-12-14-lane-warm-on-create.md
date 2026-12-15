# Lane warm-on-create — a warmed-and-released creation inside a load window is made there (register row 3)

Branch `lane/warm-on-create`, worktree `worktrees/warm-on-create`, from master `b526e2fe`. The item is
**row 3 of the register**, *warm on create for area loads*: queue a warmed-and-released pipeline when the
title creates it inside a load window. Its statement, price and risk are
[`work-register-2026-12-13.md`](../work-register-2026-12-13.md) row 3, [`TODO.md`](../TODO.md) item 3, and
`$PROJECT/run-dirs/fleet/2026-12-12-hospital-spike-dig.md` §4a (outside this repository).

Nothing was launched: no game run, no Wine, no Windows test binary. `AGENTS.md`, `TODO.md`, the work
register and the tracker are untouched; nothing merged or pushed, and nothing rewritten outside this lane's
own unpushed commits (one commit message corrected in place, §2); no game data in any file here or in the
diff. No cargo ran while a `leotux*` unit was active —
`systemctl --user list-units 'leotux*' --state=active` said `0 loaded units listed` before every check
below. One file of production code changed (`crates/larp-gpu/src/pipeline/make.rs`); `crates/larp-shader`
and `shader_cache.rs` are untouched.

**What this branch is, without the claim it does not earn.** A warmed-and-released creation of the title's,
inside the **world's** load window, is now made and kept there by default instead of being left to its
first draw — a default-on, for the creations whose blobs are already on disk, of the mechanism
`LARP_KEEP_WORLD_LOAD=1` already had, with a counter that says how many makes it produced. It does **not**
move row 3's yield: master's **CK-R3C** (`11ab0335`) puts that at an **interior's** load second — **49,401
takes without a create** — and the window predicate this branch uses is shut by then (§3).

**Master moved while this lane ran.** The branch is from `b526e2fe`; master is now `11ab0335` (*row 4
answered — the entry is not the texture sends, and row 3 does not buy it*), which added two register rows
this record reads and did not write: **CK-R4** (at the entry second: preparing 0.3 ms, copies 0.0 ms, the
maker's longest take 1,116.3 ms inside a 5,170.2 ms frame — the entry frame is mostly the title's own
submission) and **CK-R3C** (`interior-load-1`: 50,360 takes at the load second, 959 made, 49,401 without a
create). §3, §9 and §10 are written against them.

## 0. What was wrong, in one paragraph

A graphics pipeline made with nothing asking for it is released as soon as it is made, so what it leaves is
its compiled blob on disk; on a later start a *creation* of that pipeline is left to its first draw
(`queue_skips_warmed`: `warmed && !marked`), and that draw makes it again from the blob. In the interior
that draw is the frame's stop: the dig measured **690 ms** for one driver create and **45.3 ms** in another
case, with ~1 s more inside the maker that the log could not attribute (dig §2, §4a). During the *world's*
load the same creation is instead queued and made — and, with `LARP_KEEP_WORLD_LOAD=1`, kept — which is the
mechanism the tracker's pair measured (`entry-keep-off-1` 532.0 ms against `entry-keep-on-1` 145.6 ms).
That treatment was behind a switch. Row 3 is to make the warmed half of it the default inside a load window.

**One finding the row's wording does not carry.** "Queue it" alone does nothing for these pipelines.
`queue` → `start` → `Pending::make` computes `warming = needs_blob_only(keep_resident)`, true for a
graphics pipeline with nothing asked for; `super::blobs::unless_on_disk(warming, ..)` then *passes the
creation over* because its blob **is** on disk, and `release_if_unasked` sets `warmed` again. A warmed
pipeline queued at its creation is passed over and released, and its first draw still makes it. The make
becomes real only where the creation is *kept* — `keep_resident` true — which is what `Pending::world` does
for the switch today. So the change queues **and marks**, and the mark is one line in `load_marks`.

## 1. What the two reviews found, and what this round changed

A fresh-context review of the branch's first form gave **hold**: one defect and four concerns. A second,
independent review of the repaired branch found **no defect in the code** and asked for one more commit
and three record corrections. All of it is repaired here. This section is the index; the sections after it
are the evidence.

### 1.1 The first review

| the finding | the repair, and where |
|---|---|
| **the counter counted marks, not makes** — `WARMED_AT_LOAD` rose for a mark whose making was passed over, for one the commit guard dropped when it was re-read at the make, and for one `LARP_SKIP_PIPELINES` never queued; and the proposed cross-check could not fail, because `SKIPPED_WARMED` is only taken where the creation was **not** marked | counted in `Pending::make` now, through `made_at_load` (a host pipeline came out, the load keeps it, it was warmed and released before): `WARMED_AT_LOAD` and `made_at_load` (§5). `WORLD_LOAD_KEPT` and `loaded_with_blob` print beside it on the render-phases line, so a run tells a **mark** from a **make** (§5, §10). The `skipped_warmed` cross-check is withdrawn rather than repaired — it was wrong (§10) |
| **the hot-path cost claim was false** — `crate::host::now_ms()` was an argument to `in_world_load`, so every graphics creation read the clock whenever `!hold && !phases_done && ended != 0`, `PHASES_HOOKED` false and past the 600 s limit included | `marks_at_creation` takes the window probe and the admission as **closures**, asked last; a creation that is neither warmed nor switched reads one atomic and stops (§4.2). A test proves the cold creation reaches neither probe, and the mutation that removes the cheap guard is killed by it (§6) |
| **the inertness claim was about a shut window, and the window is not always shut** — a title left at its menu for up to ten minutes never sets `PHASES_DONE`, so the window is **open**, and every warmed creation in it is now made and kept where before it was made-for-blob and released; the mark is latched, so such a pipeline is never released again | stated plainly in §4.3 as the widening this branch actually is: bounded (256, the commit guard), unmeasured, and not "no change" |
| **the tests pinned a proxy** — five mutations survived the suite, among them `note_hold_ended` re-gated on the switch, the one line that makes the feature fire at all | three tests added in `2f8a1d37` that ask the decision and the counter's rule where they are taken, plus the hold's end; 14 mutations, 14 killed (§6) — the table is in this record, not only in a scratch directory |
| **the record's footprint and its claims** — "5 executable lines", the cost and inertness paragraphs, and no statement that CK-R3C's 49,401 are out of reach | §7 counts the branch's production lines, once and only there, plus the tests; §4.2, §4.3, §8 and §10 are rewritten against the code; §3 and §10 say the 49,401 are after `PHASES_DONE` and **not** moved |

### 1.2 The second review

It verified the mark as the making's cause end to end — `created` stores it before `queue`, `queue_skips_warmed`
is false only when marked, `start` really pushes (`release_if_unasked` leaves `queue_state = NOT_QUEUED`),
`keep_resident`'s `world` term kills `needs_blob_only`, `unless_on_disk(false, …)` cannot pass it over,
`LOADED++` — and that the switch-on path reproduces base exactly. It cleared the hot path: a cold creation
reads `p.computes()`, one relaxed atomic and one `OnceLock`, and stops, in any run.

| the finding | the repair, and where |
|---|---|
| **`world_load_marked` unreadable on the default arm** — `WORLD_LOAD_KEPT` and `WARMED_AT_LOAD` are incremented under the same `if`, so with the switch off they are equal by construction; the count that separates marks from makes is `WORLD_LOAD_MARKED`, which printed only on the switch-gated line | `world_load_marked` on both arms of the render-phases line, beside the other two (`make.rs:2059`, `:2072`): §5, §10 |
| **§10's confirming check was tautological** (`world_load_kept ≥ warmed_at_load`, true by construction) | replaced by the two that can fail — `skipped_warmed` down by ≈M against base (base prints that field), and the window's own Δ`loaded_with_blob` / Δ`created_without_blob` between the hold-end line and the render-phases line in the same run (base prints no blob counter on that line), with Δ`C` ≈ M as the refutation (§10). §1.1's withdrawal of the `skipped_warmed` cross-check was an **over-correction**: a marked creation never reaches `SKIPPED_WARMED`, so the fall is a real signal, and it is restored |
| **§1/§5's "a run tells a mark from a make" was unsupported** | true now, and only now, because `world_load_marked` prints (§5) |
| **§4.3's menu case was not sized** | ≈**44 MB** for ≤256 kept (the branch's own figure: 17 GB of blobs over 102,687 of them, ≈170 KB each), and the case is **unobservable on this branch** — the render-phases line prints only from `wait_until_all_made`, which a menu-only start never reaches (§4.3) |
| **two counter-doc over-claims**: a make the guard passed over is not excluded for good (both latches stay set, a later make can count it); and "a blob read + a driver create, never a translation" says nothing about a blob read that misses or is refused, which is a full compile | the counter's doc now says the printed number is a **lower bound**; §8's workers row adds the compile and names `created_without_blob` as what would show it (§5, §8) |
| **`in_load_window` read the clock before testing `hooked`** — a warmed post-hold creation in a build with no detour paid an `Instant::elapsed` | `hooked` is tested first (`make.rs`'s `in_load_window`); the same read base's switch-on path already took, not new, and §4.2 says so |
| **the load-bearing store was untested** — dropping `p.world.store(true, …)` left the whole suite green | the store is `mark_at_creation` now, over the two atomics a creation carries, and `the_mark_is_stored_on_the_creation_it_was_taken_for` fails if it is deleted or made unconditional (§6) |

### 1.3 The third review

It found the code clean — the mark is the making's cause, the extraction is faithful, no cold creation
reaches the clock, and the widening is ≤256 pipelines ≈44 MB — and found two things to close: one defect
in the record's **readability**, and a list of record corrections it had itself checked. All of it is
repaired in this round.

| the finding | the repair, and where |
|---|---|
| **the refutation cannot be read** — §10 offers "`created_without_blob` up by ≈N with `loaded_with_blob` flat" as what would prove the marks paid compiles instead of blob reads, but `created_without_blob` was printed **only** on the hold-end line, which runs after `note_hold_ended(); HOLD.store(false)` — the instant the window *opens*, before any of the window's makes — and nothing printed those counters at the window's close, so the two arms of the reading came from two lines a whole load apart. **The repair first written here — both fields on one line, compared against base — does not fix that:** base's render-phases line carries neither field, so the comparison has no base arm. | `created_without_blob` on **both** arms of the render-phases line, beside `loaded_with_blob` (`make.rs:2062`, `:2075`), — the window's **closing** sample — and the refutation is the **Δ between that line and the hold-end line**, whose own `loaded_with_blob` / `created_without_blob` (`:2180`, `:2182`) are the window's **opening** sample: both arms in one run, and nothing compared with base for them (§5, §10). Base keeps its use for `skipped_warmed`, which *is* on its own render-phases line |
| **§10's pointer to the hold-end line was backwards** — it said that line "prints *before* the hold ends, and therefore before the window opens" | the opposite of the code, and now said that way: `note_hold_ended()` then `HOLD.store(false)` then the line (§10) |
| **§5's `M − N` was unqualified** — "the number of marks that produced no make" is true only with the switch **off**; with `LARP_KEEP_WORLD_LOAD=1`, `M` also counts the switch's cold marks, which `N` (`made_at_load`'s `warmed` term) can never include | the qualifier is in §5, and §10 — which was already scoped to the switch unset — is named as the case it holds in |
| **§4.3 said a menu-only run's hold "does not [end normally]"** | it does: `progress` ends the hold once the queue has been empty for `HOLD_EMPTY` (3 s), and the `pipelines: every queued one is made, the title gets its input` line prints. The conclusion stands for the real reason — that line prints at the window's **opening**, before any of the window's makes, and the render-phases line never runs on a menu-only start (§4.3) |
| **count drift** — §6 lists seven tests where §11 said six; §9 expects 776 where §11 said 775 | seven and 776, in both places (§9, §11) |
| **`WORLD_LOAD_MARKED` is incremented before the cap test, so it counts admission *requests*** | said where `M` is defined, with what that does to its reading at saturation (§5) — `M` is load-bearing now and this is the one way it can mislead |
| **§4.2's table was silent about two reads a warmed creation always pays** — past 600 s the clock **is** read once per warmed creation until `PHASES_DONE` (the only way to know the window shut), and a warmed creation pays four relaxed loads whenever the window is shut | both said in §4.2 |
| **the counter's site and `created`'s three call-site substitutions are invisible to the suite** | stated plainly in §6.2, with the four mutations named: no host seam test can reach `Pending::make`'s count site or `created`'s arguments without a device |

## 2. Commits

| sha | what | state |
|---|---|---|
| `5cb1d905` | `test(larp-gpu)`: `created`'s mark condition extracted as `load_marks(warmed, keep_world_load, in_load_window)`, `in_load_window()` doing the reads `created` did, and `a_load_window_marks_a_warmed_creation_without_its_switch` | **RED** — the predicate's answer then; the crate's arms exit 0 (§2.1) |
| `6e7ad512` | `fix(larp-gpu)`: `load_marks` = `in_load_window && (keep_world_load || warmed)`; `note_hold_ended` keeps the clock in every run; `WARMED_AT_LOAD` — **counted at the mark in this form, which is the defect of §1**; `warmed_at_load` on the render-phases line; the docs | **GREEN** for its own tests |
| `104fd04a`, `c747a6a9`, `c9abc43b` | this record's earlier forms, the two `docs/environment-variables.md` rows this branch makes untrue, and the sha table | — |
| `2f8a1d37` | `test(larp-gpu)`: the three tests of §6.1 that ask the **decision** (`marks_at_creation`), the **counter's rule** (`made_at_load`) and the **hold's end** | **RED** — the two seams do not exist: 11 build errors at them (§2.2) |
| `0f08c167` | `fix(larp-gpu)`: `WARMED_AT_LOAD` moved to `Pending::make` through `made_at_load`; `marks_at_creation` with the two probes as closures, and `created` rewired onto it; `world_load_kept` and `loaded_with_blob` on the render-phases line; the docs on the counter, the seam and the window | **GREEN** — 14 of 14 mutations killed (§6) |
| `fdc68d69` | `test(larp-gpu)`: `the_mark_is_stored_on_the_creation_it_was_taken_for` — the store the second review found unpinned | **RED** — `mark_at_creation` does not exist: 4 build errors, all at the seam (§2.3) |
| `6ce2f824` | `fix(larp-gpu)`: `world_load_marked` on both arms of the render-phases line; the store extracted as `mark_at_creation`; `in_load_window` tests `hooked` before the clock; the counter's doc says **lower bound** | **GREEN** — 16 of 16 mutations killed, the store's two among them (§6.2) |
| `f722959c` | `docs(knowledge-base)`: the record for the second review's round — §1.2, §2.2-§2.3, §6.2's sixteen | — |
| `3c075101` | `fix(larp-gpu)`: `created_without_blob` beside `loaded_with_blob` on both arms of the render-phases line — the window's **closing** sample (§1.3, §10). The commit is `5d7ffb67` **reworded** this round, its tree unchanged: the message said that line "already reads four" (it read six counters) and that the comparison was one line against the base run's (base has no such line — §10) | **GREEN** — `cargo check --tests` both arms, 0 warnings, at the commit (§9) |
| `521428d5` | `docs(knowledge-base)`: the record for the third review's round — §1.3, the seven corrections it carries, and the refutation said to be readable off one line | — |
| `0f490b1a` | `docs(knowledge-base)`: the fourth review's round — §10's refutation rewritten as the window's **own Δ** (hold-end line = opening, render-phases line = close), since base prints no blob counter on that line; §1.3's row 1 corrected to say so; §7's single size figure; `5d7ffb67` reworded in place as `3c075101` | — |
| this file's commit (`a73fba36`) | `docs(knowledge-base)`: §1.2's row no longer prescribes the base arm base cannot supply (≈M, and the blob counters as the window's Δ); §5's unconditional-print note dated to `0f08c167`; §4.2's compute row given the `OnceLock` read and one atomic it had elided; the "three lines" heading and two "only line" phrases narrowed — the `M − N` qualifier, the hold-end line's direction, the menu-only hold, the counts, `M`'s meaning, §4.2's two reads, §6.2's limits — and, in the same commit, §10's reading rewritten as the window's own Δ across two lines of one run, §1.3's row 1 corrected again, and §7's one size figure | — |

## 2.1 The first RED, measured

`larp-gpu` has no host build (measured by lane cbv-make: `windows-future` fails on a Linux target), so the
crate's test binary is a Windows one a lane may not run. The tests are exercised the way lanes s20 and
cbv-make do it: a probe copies the predicates and the test functions out of the file **by line range**
(never retyped) and runs them with `rustc --test` on the host.

At `5cb1d905`, with the test as committed:

```
$ python3 <scratch>/probe.py worktrees/warm-on-create/crates/larp-gpu/src/pipeline/make.rs
=== as committed: FAILED ===
running 3 tests
test a_load_window_marks_a_warmed_creation_without_its_switch ... FAILED
test a_warmed_pipeline_is_queued_again_only_for_the_world_load ... ok
test world_load_window_needs_the_detour_and_closes ... ok

thread 'a_load_window_marks_a_warmed_creation_without_its_switch' panicked at probe-as-committed.rs:42:9:
assertion failed: load_marks(true, false, true)
test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
```

and `cargo check … --tests` at that commit was **exit 0** (cold, 2 m 11 s), so the RED was an assertion and
not a build error.

## 2.2 The second RED, measured (this round)

The three tests of §6.1 name seams that do not exist yet (`marks_at_creation`, `made_at_load`), so the RED
is compile-level — every error at a seam the fix adds, which is the form lane cbv-make's record describes:

```
$ CARGO_BUILD_JOBS=2 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu cargo check --locked \
    -p larp-gpu --target x86_64-pc-windows-msvc --tests      # at 2f8a1d37
error[E0425]: cannot find function `marks_at_creation` in this scope        (7)
error[E0425]: cannot find function `made_at_load` in this scope             (4)
error: could not compile `larp-gpu` (lib test) due to 11 previous errors
EXIT:101
```

`the_hold_ends_the_window_in_every_run_not_only_with_the_switch` compiles at that commit and passes on it:
it pins a **regression** (a re-gated `note_hold_ended`), which was the review's fifth surviving mutation,
not a defect of this branch's first form.

## 2.3 The third RED, measured (the second review's commit)

The store the second review found untested had to become askable before it could be pinned, so its test also
names a seam that does not exist yet:

```
$ CARGO_BUILD_JOBS=2 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu cargo check --locked \
    -p larp-gpu --target x86_64-pc-windows-msvc --tests      # at fdc68d69
error[E0425]: cannot find function `mark_at_creation` in this scope        (4)
error: could not compile `larp-gpu` (lib test) due to 4 previous errors
EXIT:101
```

## 3. The window predicate: `in_world_load`, and how much less than "a load window" it is

The tree has exactly one load-window predicate and the change uses it: `in_world_load(hooked, hold,
phases_done, hold_ended_ms, now)` — the render-phase detour is placed, the menu's hold is over, the phases
are **not** built yet, and the hold ended less than `WORLD_LOAD_WINDOW_MS` (600 s) ago. `in_load_window()`
reads the four statics and passes them to it.

**It is narrower than "a load window", in one way that decides the branch's value.** `!phases_done` is
required, and `PHASES_DONE` is set exactly once, by `wait_until_all_made` when the title's render phases are
built — at the end of the world's load. After that the window is shut for the whole run:

- **Covered:** the world's load — its first second makes ~139 creations in one measured run, and this is the
  interval the tracker's keep-on/keep-off pair measured (145.6 ms against 532.0 ms).
- **Not covered:** the *interior's* loads, which is where row 3's yield is. CK-R3C counts **49,401 takes
  without a create** in `interior-load-1`'s load second, every one of them after `PHASES_DONE`. **This
  branch does not move them, and a run on it says nothing about them.** The tree has no predicate for that
  load: nothing marks "a load is under way" after the phases are built — an interior's load is visible only
  as the title's own `Sleep(1000)`/`Sleep(16)` loop and the dstorage queue's depth, which are readings, not
  signals. A second window (say, "the queue has N waiting and the title is between submissions") is a
  different change with its own false-positive risk, and the brief for this lane said to take the predicate
  the tree already has.

**One thing the window needed that it did not have.** `HOLD_ENDED_MS` was written only when
`LARP_KEEP_WORLD_LOAD=1` (`note_hold_ended`'s `if keep_world_load()`), so without the switch the window
could never open. `note_hold_ended` stores the clock in every run: one `Instant::elapsed()` at the hold's
end — and, §4.2, nothing per creation until a creation is warmed or the switch is on.

## 4. The change

### 4.1 The decision, in one seam

```rust
fn marks_at_creation(
    computes: bool,
    warmed: &AtomicBool,
    keep_world_load: bool,
    in_load_window: impl FnOnce() -> bool,
    admits: impl FnOnce() -> bool,
) -> bool {
    let warmed = warmed.load(Ordering::Relaxed);
    !computes
        && (warmed || keep_world_load)
        && load_marks(warmed, keep_world_load, in_load_window())
        && admits()
}

// created():
    let keep = keep_world_load();
    mark_at_creation(p.computes(), &p.warmed, &p.world, keep, in_load_window, || world_load_admits(&p));

// mark_at_creation — the only store `created` takes, and one a test can ask of
// two atomics (no device, no `Pending`):
fn mark_at_creation(
    computes: bool,
    warmed: &AtomicBool,
    world: &AtomicBool,
    keep_world_load: bool,
    in_load_window: impl FnOnce() -> bool,
    admits: impl FnOnce() -> bool,
) {
    if marks_at_creation(computes, warmed, keep_world_load, in_load_window, admits) {
        world.store(true, Ordering::Relaxed);
    }
}
```

`mark_at_creation` is the branch's load-bearing line — the store that turns a mark into a queue push and a
make and a keep. It is the only write of `Pending::world` from `created`, and it takes the atomics
themselves, so `the_mark_is_stored_on_the_creation_it_was_taken_for` can ask it of two `AtomicBool`s: a
deleted store, or one made unconditional, now fails a test instead of leaving the suite green (§6).

`queue_skips_warmed(warmed, marked)` is unchanged in body (`warmed && !marked`); its second parameter is
renamed `marked` because it is the mark and not the switch. `Pending::world` is the mark it reads, and
`Pending::make` keeps what it marks (`keep_resident`'s `world` term), which is what makes the queue's making
real (§0). No new switch, no new environment variable, no change to `manifest.rs`'s identity (and
`LARP_KEEP_WORLD_LOAD` was already a `RUNTIME_ONLY` name).

The seam takes the warmed flag **by reference to the atomic**, not as a decoded `bool`, so `created` cannot
pass a constant there without the signature saying so; and the two probes that cost are closures, so the
order they are asked in is code a test can see (§6).

### 4.2 Cost, as the code is (the review's second finding, corrected)

What a creation costs on `created`, the title's creation path:

| the creation | what it reads |
|---|---|
| a compute one | `p.computes()` and out of the mark path — but it still pays the `keep_world_load()` `OnceLock` read and one `warmed` atomic before `!computes` is tested; the clock and the commit sample are what it avoids |
| a graphics one that is neither warmed nor switched (the ordinary creation of a run with no load in it) | `p.computes()`, `p.warmed` (one atomic), `keep_world_load()` (a `OnceLock` read) and out — **no clock read, no commit sample**, in any run |
| a warmed or switched graphics one | the above, then `in_load_window()` — `hooked` first, then three atomic loads, then the clock **if** the detour is placed, the hold is over, the phases are not built and the hold's end is set — then `world_load_admits`, whose Windows commit sample is taken once per 64 marks |

Two things that row does not say, and that a reading of the cost has to:

- **past 600 s the clock *is* read once per warmed creation, until `PHASES_DONE`.** `in_load_window`'s
  guard is "`hooked && !hold && !phases_done && ended != 0`", which stays true after the limit has
  expired — the only way to learn that the window shut is to read the clock and compare. So a title left
  at its menu past ten minutes pays one `Instant::elapsed` per warmed creation for as long as it stays
  there, and the read stops when the render phases are built (or never starts, in a build with no detour).
  Outside §4.3's menu case this costs nothing: an ordinary run builds its render phases seconds after the
  hold.
- **a warmed creation pays four relaxed loads whenever the window is shut** — `PHASES_HOOKED`, `HOLD`,
  `PHASES_DONE`, `HOLD_ENDED_MS` — because they are read before the cheap answers can be combined into
  "shut". That is the price of the `hooked`-first order below, and it is four loads on a path that was
  already reading the two atomics and the `OnceLock`; it is not a lock and not a clock read.

The first form of this branch did not: `crate::host::now_ms()` was an argument to `in_world_load` and the
condition was `!p.computes() && load_marks(p.warmed…, keep_world_load(), in_load_window()) && …`, so every
graphics creation read the clock whenever the hold was over and the phases were not built — `PHASES_HOOKED`
false, and past the 600 s limit, included. The tree moved away from exactly that elsewhere (`host.rs`: "the
clock was 4% of the recording threads' samples").

The last of it is the second review's nit: `in_load_window` loads `PHASES_HOOKED` and tests it **before** the
clock, so a build in which the render-phase detour was never placed does not pay an `Instant::elapsed` for a
warmed post-hold creation. That read is the one base's own switch-on path also took (`created`'s
`in_world_load(...)` under `LARP_KEEP_WORLD_LOAD=1`), so it is not new — but it is a read this branch could
have kept paying on a path the switch would not have reached, and it no longer pays it. Like the store, this
one is pinned by reading, not by a test: no host test can observe a clock read.

### 4.3 A run with no load in it — what is unchanged, and what is not

**Unchanged, and why:**

1. **The decision.** `load_marks(warmed, keep, false)` is `false` for all four inputs (a test asserts it and
   two mutations die on it), so with the window shut `created` marks exactly what it marked before: the
   switch's own creations.
2. **The probes.** A creation that is neither warmed nor switched never reaches the clock or the commit
   sample (§4.2); a test pins that with closures that panic if asked.
3. **The clock store.** `note_hold_ended` runs once per run, where the hold ends.
4. **The identity.** No switch is added, so no environment variable enters or leaves the warm manifest's
   identity and no A/B arm of an existing one is invalidated by this branch.

**Not unchanged — the widening this branch actually is.** The window is "the hold is over, the phases are
not built, and the hold ended less than 600 s ago", not "the title is loading". A title left at its menu
without ever building its render phases keeps the window **open** for up to ten minutes, and inside it:

- **every warmed-and-released creation is now made and kept** (up to 256, the cap shared with the switch,
  and none below the 4 GiB commit floor) where before it was made for its blob and released. The making is a
  blob read plus a driver create (45.3 ms measured) instead of nothing; the keeping is memory — and the
  branch's own figures size it: 17 GB of blobs over 102,687 of them is **≈170 KB a pipeline**, so ≤256 kept
  is **≈44 MB** resident, worst case, on top of a run that already holds several GB;
- **the mark is latched** (`Pending::world` is never cleared), so such a pipeline is not released again in
  that run — its draws find it made.

That is bounded (§8) and **unobservable on this branch**: the render-phases line — it carries `world_load_marked`, `warmed_at_load` and `world_load_kept`, and it
is the only line that carries the blob counters at the window's *close* — is printed from
`wait_until_all_made`, which a title left at its menu never reaches — so a menu-only start
would show the cost in RSS and nowhere else, and the counters this branch added cannot size it. The
progress thread's own line does print on such a start (the hold ends normally: the queue drains, `progress`
runs `note_hold_ended(); HOLD.store(false)` and says `pipelines: every queued one is made, the title gets
its input`), and that is exactly the problem — it prints at the instant the window **opens**, before any of
the window's makes, so its `created_without_blob` is the count at the opening and says nothing about what
the window then did. Reading the menu case needs either a start that does reach the render phases (and then
it is the world's load's numbers, not the menu's) or an instrument this branch does not have: something
that prints these counters **after** the window has been open a while. It is a narrowing of what the branch
may claim, not of what it does: the same windows the switch already acted on, for the warmed subset, by
default.

## 5. The counters, what each counts and where

| counter | counted | where | printed |
|---|---|---|---|
| `WORLD_LOAD_MARKED` | every creation a load window **admitted** a mark for, both arms (the switch's cold creations and the warmed ones) — the `admit` term of `marks_at_creation`. **It counts admission *requests*, not marks taken:** the `fetch_add` sits *before* the cap's final test (`… fetch_add(1) < WORLD_LOAD_MAX`), and a creation already marked (`p.world` set) returns from `world_load_admits` without touching it, so a mark a later make drops is still in `M` | `world_load_admits`, once per creation that passed `world_load_may_mark` | `world_load_marked`, on both arms of the render-phases INFO line |
| `WARMED_AT_LOAD` | a creation **made and kept** by a load window that was warmed from a blob and released before — `made && kept && warmed` (`made_at_load`), with `kept` the mark **re-read at the make** under the commit guard | `Pending::make`, in the branch where the pipeline is kept — not in `created` | `warmed_at_load`, on the same line |
| `WORLD_LOAD_KEPT` | the kept total, **both arms** (the switch's cold creations and the warmed ones) | `Pending::make`, beside the line above | `world_load_kept`, on the same line (unconditional since `0f08c167`; it printed only under the switch) |
| `loaded_with_blob` (`blobs.rs`'s `LOADED`) | host pipelines loaded from a blob, process-wide, cumulative | `super::blobs`, at every blob load | `loaded_with_blob`, on the same line |
| `created_without_blob` (`blobs.rs`'s `MADE`) | host pipelines **compiled** since the start (no blob found, or the driver refused it), process-wide, cumulative | `super::blobs`, at every compile | `created_without_blob`, on the same line since this round — the window's **closing** sample; the hold-end line's copy of both blob counters is its **opening** sample, and the window's counts are the difference between the two (§10) |

**`M`'s one way to mislead.** `world_load_marked` is incremented in `world_load_admits` before the cap's
`< WORLD_LOAD_MAX` test, so it counts **requests**, and at saturation it reaches `WORLD_LOAD_MAX` (256) with
the 256th request admitted and every later one refused before the increment — 256 marks and `M = 256`, so
the two agree there. Two creations racing the last slot can take it past that, since the load, the pre-check
and the increment are not one atomic step. What it never is, is a count of *makes*: a request that passed
admission can still be passed over, skipped or dropped at the make, which is what the next paragraph's
subtraction measures.

**A mark and a make are now separable in a run, and the field that separates them is `world_load_marked`.**
With the switch off, `WORLD_LOAD_KEPT` and `WARMED_AT_LOAD` are incremented under the same `if` — every marked
creation is a warmed one, and every made-and-kept one is counted by both — so they are **equal by
construction**, and the second review was right that "`world_load_kept ≥ warmed_at_load`" proved nothing.

`world_load_marked − warmed_at_load` is the number of marks that produced no make — **only with the switch
off**, the case §10 is scoped to: passed over (its blob already on disk because `world` was false at the
make), left out (`LARP_SKIP_PIPELINES`, `left_out`), or dropped by the commit guard at that moment. With
`LARP_KEEP_WORLD_LOAD=1` the subtraction means nothing, and the difference is not a loss: `M` then counts the
switch's **cold** marks too, and `N` is `made_at_load`'s, whose `warmed` term a cold creation can never
satisfy — so `M − N` grows by every cold creation the switch marked, which is the switch working, not a mark
going unpaid. (Such a mark is not excluded for good even then: the mark and `warmed` are both latched, so a
later make of the same pipeline — a draw's, after the guard cleared — satisfies `made_at_load` and counts
then, after the line printed. The printed number is a **lower bound** on this path's makes, never a count of
marks that made nothing.)

```rust
/// Whether a [`Pending::make`] counts as one a load window made: a host
/// pipeline came out of it (`made`), the load keeps it (`kept`, which is
/// `Pending::world` with the commit guard applied *at the make*), and it was
/// warmed from a blob and released before (`warmed`).
fn made_at_load(made: bool, kept: bool, warmed: bool) -> bool {
    made && kept && warmed
}

// Pending::make, in the branch that keeps it:
            if made_at_load(made.is_some(), world, self.warmed.load(Ordering::Relaxed)) {
                WARMED_AT_LOAD.fetch_add(1, Ordering::Relaxed);
            }
```

## 6. The tests, and the mutations they kill

### 6.1 The tests

| test | what it pins |
|---|---|
| `a_load_window_marks_a_warmed_creation_without_its_switch` | the predicate's truth table: a warmed creation marked in the window without the switch, the switch still marking cold ones, nothing marked outside the window |
| `a_creation_is_marked_only_where_a_load_window_marks_it` | the **decision** `created` takes, with the warmed flag read from an `AtomicBool`: a compute creation never marked, a shut window marking nothing (all four combinations), a cold creation marked only with the switch, a refused admission not marked, and — with closures that panic if called — a creation that is neither warmed nor switched reaching **neither** the clock probe nor the commit sample |
| `a_make_counts_at_load_only_when_it_made_one_the_load_keeps` | the counter's rule at the place the count moved to: nothing made, made and let go, and not warmed are each not counted |
| `the_mark_is_stored_on_the_creation_it_was_taken_for` | the store itself, over the two atomics a creation carries: a cold creation is not marked, a refused admission is not marked, a compute creation is not marked, a warmed one inside a window **is** — so deleting `world.store(true, …)`, or taking it outside its `if`, fails a test |
| `the_hold_ends_the_window_in_every_run_not_only_with_the_switch` | the one line that makes the feature fire at all: the hold's end is stored with `LARP_KEEP_WORLD_LOAD` unset (`keep_world_load()` is false in a test, so a re-gated store leaves 0) |
| `a_warmed_pipeline_is_queued_again_only_when_a_load_marks_it` | `queue_skips_warmed`'s truth table (renamed from `…only_for_the_world_load`) |
| `world_load_window_needs_the_detour_and_closes` | the window's four conditions and its time limit (unchanged, re-run) |

### 6.2 The mutations, measured

Each applied alone to the **extraction** and run there — never to the repository — then extracted again
from the committed file. All seven tests of §6.1 run in the probe: `marks_at_creation` and
`mark_at_creation` read their warmed/world flags from real `AtomicBool`s and take both probes as closures,
and `note_hold_ended`'s one `crate::host::now_ms()` call is pointed at `now_ms` extracted from `host.rs` the
same way, so nothing in the seven needs a device or the crate's build.

```
$ python3 <scratch>/probe2.py worktrees/warm-on-create/crates/larp-gpu/src/pipeline/make.rs \
                             worktrees/warm-on-create/crates/larp-gpu/src/host.rs
--- as committed: ok ---
running 7 tests
test a_creation_is_marked_only_where_a_load_window_marks_it ... ok
test a_load_window_marks_a_warmed_creation_without_its_switch ... ok
test a_make_counts_at_load_only_when_it_made_one_the_load_keeps ... ok
test a_warmed_pipeline_is_queued_again_only_when_a_load_marks_it ... ok
test the_hold_ends_the_window_in_every_run_not_only_with_the_switch ... ok
test the_mark_is_stored_on_the_creation_it_was_taken_for ... ok
test world_load_window_needs_the_detour_and_closes ... ok
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

$ python3 <scratch>/probe2.py <make.rs> <host.rs>          # its mutation mode: one mutation at a time
FAILED  `load_marks`: the answer before row 3 (`keep_world_load && in_load_window`)
FAILED  `load_marks`: the switch's arm dropped (`in_load_window && warmed`)
FAILED  `load_marks`: the window not required (`keep_world_load || warmed`)
FAILED  `load_marks`: `||` written `&&`
FAILED  `load_marks`: every creation in the window marked (`in_load_window`)
FAILED  `in_world_load`: past the limit never closes (`<` → `<=`)
FAILED  `marks_at_creation`: the cheap guard gone, so a cold creation reaches the clock probe
FAILED  `marks_at_creation`: the compute arm dropped (`!computes` gone)
FAILED  `marks_at_creation`: the admission dropped (`&& admits()` gone)
FAILED  `marks_at_creation`: the warmed flag not read (`warmed.load(..)` → `false`)
FAILED  `mark_at_creation`: the store dropped (the mark taken and not stored)
FAILED  `mark_at_creation`: the store unconditional (every creation marked)
FAILED  `made_at_load`: nothing-made counted (`made &&` gone)
FAILED  `made_at_load`: the load's keep not asked (`kept &&` gone)
FAILED  `made_at_load`: everything counted (`true`)
FAILED  `note_hold_ended`: the store gated (as on the switch, false in a test)
16 of 16 killed
```

Every one of the first review's five surviving mutations is in that list — the warmed flag read as `false`,
the compute arm, the admission, the counter's `made` term, the hold's store gated — together with the
hot-path regression of §4.2, the predicate's own truth tables, and the second review's two: the mark's store
**deleted** (the branch's load-bearing line, which no test read before) and the store taken outside its `if`.

Its limits, said plainly: the probe tests the **text it extracts**. It does not compile `created` or
`Pending::make` themselves. **Since this round, the four mutations that live at those two call sites are
known to survive the whole suite, and no host seam test can close them:** `WARMED_AT_LOAD.fetch_add` moved
back from `Pending::make` into `created` (or into `mark_at_creation`), `in_load_window` replaced by `|| true`
at `created`'s call, `p.computes()` replaced by `false`, and `world_load_admits(&p)` replaced by `|| true`.
Reaching any of them means producing a host pipeline (a D3D12 device) or driving the crate's global queue and
worker threads from a unit test, which this suite does not do. So the counter's **site** is guarded by the
doc comment that says where it is counted and by a grep, not by a test — `WARMED_AT_LOAD` appears once, in
`Pending::make`'s kept branch, and `mark_at_creation` is `created`'s only write of `Pending::world` — and the
seam's signature is the only thing that makes a constant `computes` or a constant warmed flag visible at the
call site. The wiring's **behaviour** (that a mark leads to a make, and the count) is a run's reading, not
this probe's (§10).

## 7. Price, restated from §4a against this code

§4a's price: "**~5 lines, one counter, no new switch, no behaviour change for pipelines whose draws arrive
in the same second**". Against the branch as it stands:

- **Lines — the figure, stated here and only here.** `git diff b526e2fe -- crates/` is **279 insertions**:
  **61 non-comment production lines**, of which **11** end in a semicolon (the executable statements' upper
  bound, a line that opens a block counting as nothing); **71** lines of test code; and **147** of comment or
  blank (109 production, 38 in the tests' own docs), which is this tree's price for a decision, not this
  change's. Two of the 61 are this round's — `created_without_blob` on the two arms of the render-phases
  line, no test with them — so the branch stood at 59 before it, and 61 is the number. The rest of the 61 is
  multi-line signatures (`marks_at_creation`'s and `mark_at_creation`'s between them are fourteen lines of
  parameter list), argument lists on their own lines and braces. (The first form's record said "5", counting
  only `6e7ad512`'s statements and not the predicate and probes `5cb1d905` brought; the review was right.
  The two counts that replaced it then drifted apart — 49/~17 in §1.1 against 59/~22 here — and this round
  measured the tree rather than adding them up: 61, 11 of them semicolon-terminated.)
- **One counter:** `WARMED_AT_LOAD`, §5 — plus `WORLD_LOAD_KEPT` and `loaded_with_blob` printed beside it,
  which already existed.
- **No new switch:** none. `LARP_KEEP_WORLD_LOAD=1` keeps its meaning and extends (it marks the cold
  creations of the window too); without it, the warmed arm fires.
- **No behaviour change for a pipeline whose draw arrives in the same second:** the same pipeline object,
  made earlier and on a worker instead of on the draw thread; a draw that arrives while its make is in
  flight takes the wait path it would have taken for any queued pipeline. Nothing about what is *drawn*
  changes — the mark affects **when** a pipeline is made and **whether it is released**, never its
  description, its key or its blob.
- **What §4a did not price:** a marked pipeline is never released during the run, so up to 256 stay resident
  after the load where before they were released and made again at their draws. §4.3's menu-held case is
  that cost without a load to justify it. The switch's identical arm measured it as nothing measurable (136
  of 256 kept, RSS peak 7,250 MiB against 7,679); this path marks a subset (the warmed ones) and has not
  been run.
- **The one cost it removes is a wait, not work:** the creates still happen, once each, inside the window
  instead of at the first draw. Total worker work is the same; its position moves.

## 8. The risk, and what bounds it

§4a's risk: *"at entry the eight workers compete with the ten dstorage workers for CPU — the run reads
whether that moves the entry's frame times the wrong way."*

| bound | value, in this code |
|---|---|
| how many creations can be marked | `world_load_admits` → `world_load_may_mark`: at most **`WORLD_LOAD_MAX` = 256** per run, the cap **shared** with the switch's marks (`WORLD_LOAD_MARKED` counts both), and none while Windows commit headroom is below the drawn-pipeline floor (`DRAWN_COMMIT_LOW`, the same 4 GiB guard that pauses `LARP_KEEP_DRAWN_PIPELINES` and the quad variants); that guard's Windows commit sample is taken once per 64 marks |
| the window's length | `WORLD_LOAD_WINDOW_MS` = **600 s** after the hold, and `PHASES_DONE` closes it earlier — normally seconds after the hold (§4.3 is the case where it does not) |
| the workers | `worker_count()`: the steady count (logical processors, clamped 2–24, capped by RAM) after the hold, at **below normal priority** (`raise_in_hold` defaults to `below` after the hold), so they yield to the title's loading threads; each make is a **blob read + a driver create** (45.3 ms measured) and **never a translation** — but that is the blob-read arm: if the read misses or the driver refuses the blob, that make is a full **compile** (a driver create of about a second), and nothing in this branch's marking prevents it. the window's own Δ between the hold-end line and the render-phases line is what says which arm a run's makes took (§10) |
| the queue's own order | a draw's ask is queued `REQUESTED`, **ahead** of the batch, so a draw that does arrive does not wait behind the load's work |
| the pipeline-wait budget | `LARP_PIPELINE_WAIT_MS` is **not involved**: nothing waits for a marked pipeline; a draw that arrives meanwhile takes the path it would have taken anyway |
| `LARP_WORKER_STACK_MB` | bounds nothing here: the workers' **reserved** stack (64 MiB under Wine by default), address space, not memory, and not a cap on this path's work |
| the creation path's own cost | §4.2: one atomic for an ordinary creation; the clock only for a warmed or switched one, inside a window that can still be open |

## 9. Gates, as measured

Cross-compilation with AGENTS.md's environment, `CARGO_BUILD_JOBS=2 nice -n 19`, from the worktree.

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` (test commit `2f8a1d37`) | **exit 101**, 11 errors — all `cannot find function` at the two seams the fix adds (§2.2) |
| the same, at `fdc68d69` | **exit 101**, 4 errors — all `cannot find function mark_at_creation` (§2.3) |
| the same, at `6ce2f824` | **exit 0**, 0 warnings |
| the same `--features diagnostics` | **exit 0**, 0 warnings |
| `cargo check …` without `--tests`, `--features diagnostics` (the library arm lane s20 found a warning on) | **exit 0**, 0 warnings |
| **`3c075101`** (the code commit; `5d7ffb67` reworded, same tree): `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests`, plain | **exit 0**, 0 warnings — 5.81 s on the tree that commit carries, re-confirmed 0.06 s (cached) at the commit itself |
| the same, `--features diagnostics` | **exit 0**, 0 warnings — 7.04 s, re-confirmed 0.03 s (cached) at the commit |
| **this branch's head** (`a73fba36`: three docs commits on top of `3c075101`, no `.rs` changed since it, so the code is `3c075101`'s): the same plain arm | **exit 0**, 0 warnings — 4.80 s |
| the same `--features diagnostics` | **exit 0**, 0 warnings — 6.40 s |
| the probe on the committed text, seven tests (§6.2) | **7 passed, 0 failed** |
| the mutation run (§6.2) | **16 of 16 killed** |
| `git diff --check` | exit 0 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `python3 scripts/tests/test_larp_run.py` | 66 tests, OK |
| `./play.sh --self-test` | `self-test: ok` |
| `tests/test_*.py`, one by one (11 files) | 11 of 11 OK, `test_docs_links.py` and `test_docs_repo_paths.py` among them |

`cargo test -p larp-gpu` is not runnable off Windows, and a lane may not run the Windows binary: the
crate's own suite — §6.1's seven tests, five of them new and one renamed, on the 771 the gate counted
before this lane — is the orchestrator's gate. The expected total there is **776 passed** in `larp-gpu`.

## 10. What a run must read, and what it proves

One start on a **warm** pipeline cache, `LARP_KEEP_WORLD_LOAD` **unset**, the launcher's usual settings,
against base `b526e2fe` on the same cache and route. Two **INFO** lines, in the same log and the same run —
no debug build, no switch: the **hold-end** line, which prints at the window's *opening*, and the
**render-phases** line, which prints at its *close*, after `PHASES_DONE`.

```
pipelines: every queued one is made, the title gets its input                    # make.rs:2192, opening
  made=… resident_graphics=… loaded_with_blob=L0 skipped_with_blob=… created_without_blob=C0 …   # :2180, :2182
pipelines: the title's render phases are built, it was held until every queued pipeline was made
  queued_at_its_start=… skipped_warmed=S preloaded_on_creation=…                 # make.rs:2064, close
  warmed_at_load=N world_load_marked=M world_load_kept=K loaded_with_blob=L1 created_without_blob=C1 ms=…
```

**The refutation, and the two lines it takes to read it:**

- **The window's own Δ, both samples in one run.** `loaded_with_blob` and `created_without_blob` are
  process-wide counters, so the window's blob reads and compiles are their value at the render-phases line
  (`make.rs:2061`, `:2062`, its **close**) minus their value on the hold-end line (`:2180`, `:2182`, its **opening**).
- **What the Δ says.** Δ`L` ≈ `N` with Δ`C` ≈ 0: every make the window counted was a **blob load**, which is
  what §8's price assumes. Δ`C` ≈ `N` *instead*, with Δ`L` near 0, is the **refutation**: the marks paid full
  **compiles** (~1 s each against 45.3 ms), every cost in §8 is wrong by about twenty, and the change needs
  its own arm before it goes further.
- **What the Δ cannot say: it is arm-blind.** Both counters are process-wide, so they count every compile and
  every blob load in the interval, not the ones a mark caused — a cold creation made inside that window lands
  in Δ`C`, a preload's or a quad variant's blob load lands in Δ`L`. "Δ`C` ≈ 0 with Δ`L` ≈ `N`" is the strong
  reading (nothing compiled in that window at all); "Δ`C` ≈ `N`" is an **upper bound** on the marks' compiles,
  not an attribution of them, and nothing in this branch splits the window's makes by arm. `N` is itself a
  lower bound (§5): three numbers bound the window, and none of them names a single make.

Two conditions on the pair, said because they decide whether it can be read at all. The opening sample exists
only where the hold was taken and listed (`LISTED_QUEUED`, `make.rs:2168`) — a start that never took a hold
prints no hold-end line, and then the window's counts are **unreadable on this branch**: the alternative, a
pair of counters scoped to the window, is not in this code. And on the gave-up arm (`… with pipelines still
waiting, it went on without them`, `make.rs:2077`) the closing sample is taken with makes still in flight, so
its Δ is not final; only the `held until every queued pipeline was made` arm is a window whose close it is.

- **The marks, and whether they became makes.** `world_load_marked = M` is what the window admitted a mark
  for; `warmed_at_load = N` is what was then made and kept. `M > 0` says the path fired; `N ≈ M` says the
  marks became makes; `N ≪ M` says marks were paid for and lost (passed over, left out, or dropped by the
  commit guard) and the run names the size of the loss — with the switch off, which is this run.
  `world_load_kept` is *not* a cross-check — with the switch off it and `warmed_at_load` are incremented
  under the same `if` and are equal by construction, which is the second review's correction and why
  `world_load_marked` was added (§5).
- **`skipped_warmed` down by ≈`M` against the base run — the one arm of this reading that base prints.**
  Base `b526e2fe` and master `11ab0335` print `queued_at_its_start`, `skipped_warmed`,
  `preloaded_on_creation` and `ms` on their render-phases line and nothing else; the blob
  counters exist on base only on its hold-end line, which is a whole load earlier. So `skipped_warmed` is the
  only arm of this reading that has a base counterpart; the blob arms are read inside the run (the block above).
  `SKIPPED_WARMED` is taken only where `queue_skips_warmed` answered "skip" (`make.rs:1537-1539`), which a
  **marked** creation never does — the counter is taken at the queue decision, not at the make, so the fall is
  the number of creations the window marked, *not* the number it managed to make. Two things follow: it
  cross-checks the mark count (`base.skipped_warmed − run.skipped_warmed ≈ M`), and `N / M` is the fraction of
  marks that became makes. A rise in `world_load_marked` with `skipped_warmed` flat means the two numbers are
  not counting the same creations. (The first form's record withdrew this cross-check as unable to fail; that
  was an over-correction — it fails exactly when a mark and a skip are confused, and it is the pair that shows
  the *queue* end of the change, which no make counter can.)
- **Not fired:** `world_load_marked = 0` on a warm cache is **void**, not negative — the window never
  opened, the render-phase detour was not placed, or nothing was warmed (a first run has nothing warmed, by
  design).
- **Worse, not better:** `warmed_at_load` ≥ 100 with the entry's frame times up against the base and the
  entry's `dstorage: … source read N MB at M MB/s per worker` down (workers starved) is the regression §8
  describes; then the change goes behind a switch or back.
- **What no reading on this branch can show:** CK-R3C's 49,401 first-use takes falling. They are at an
  interior's load second, after `PHASES_DONE` (§3). This branch is the mechanism and a default-on of the
  world-load case; the interior's window is the next lane, with `interior-load-1` as its control. Nor can it
  show §4.3's menu-held cost: a menu-only start never reaches this line, so that case is unobservable here
  and would show only in RSS.

**Two corrections to earlier readings in this record, the second of them corrected twice.** The hold-end line
prints after `note_hold_ended(); HOLD.store(false)` — at the instant the window **opens**, before any of the
window's makes — and the first form's record had that backwards ("prints *before* the hold ends"). The round
before this one fixed the direction and then drew the wrong conclusion from it: it put `created_without_blob`
on the render-phases line (which it should) and said the refutation was then "one line against the base run's
one line", where base's render-phases line carries neither blob counter — so the comparison it offered had no
base arm, at the same time as it forbade the one line that does carry them. The pair is the repair: the
hold-end line's two fields are the window's opening sample, the render-phases line's are its closing one, both
from the run under test, and base is read for `skipped_warmed` alone.
And the first form's record said `skipped_warmed` was "not a cross-check for a mark" — the reasoning was
that a mark whose making is passed over still shows there. That is false twice over: `SKIPPED_WARMED` is
taken at the **queue** decision, where a marked creation takes the queued path and is never counted, and the
pass-over happens later, in the make, where nothing increments it. The cross-check is real and is the one
above; the withdrawal was an over-correction.

## 11. What could not be verified

- **The suite does not run here.** The crate has no host build and a Windows test binary is the
  orchestrator's. The probe runs all seven of §6.1's tests' text; the crate's own binary runs them at the
  gate (expected **776** in `larp-gpu`: 771 before this lane, five new, one renamed).
- **The two call sites are compiled, not run.** `created`'s arguments and `make`'s count site are pinned by
  the seams' signatures and by the build; their behaviour is the run's (§10). And of the four mutations that
  live at them — the counter's `fetch_add` moved back into `created`, `in_load_window` → `|| true`,
  `p.computes()` → `false`, `world_load_admits(&p)` → `|| true` — **none is killed by any test in this
  suite**: the counter's site is guarded by a doc comment and a grep, not by a test (§6.2).
- **No run.** Whether the marks become makes, what `warmed_at_load` reads on a warm cache, and what §4.3's
  cost is on a menu-held start are all unmeasured.
- **The interior's loads are outside the window** (§3), with CK-R3C's 49,401 on the other side of
  `PHASES_DONE`. This is the largest gap between the row's intent and this branch, and it is a property of
  the predicate the brief named, not of the code.
- **That a warmed pipeline's make takes the blob arm and not a compile** is read from the code path
  (`unless_on_disk`, `HostPipeline::new`'s blob arm), not from a run with an instrument inside the make —
  the dig's §2 says that path has no instrument between "popped" and "the driver's create". A blob the read
  misses or the driver refuses is a full compile inside the window, and only the run's `loaded_with_blob`
  against `created_without_blob` (§10) would say so.
- **The store is pinned by a test that ran here only as extracted text.** `the_mark_is_stored_on_the_creation_it_was_taken_for`
  is in the crate's suite and in the probe; the crate's own binary runs it at the gate. Likewise
  **`in_load_window`'s `hooked`-before-the-clock order is read, not tested**: no host test can observe a
  clock read, and the probe cannot hold the statics the function reads.
- **§4.3's menu-held cost is unobservable on this branch** (§10): the line that carries the counters is
  printed from `wait_until_all_made`, which a menu-only start never reaches. It is bounded (≈44 MB, §4.3) and
  unmeasured, and it is the case a run on this branch cannot speak to at all.
- **Which creations are warmed on a given start** depends on the blob cache; the counters say it per run.
- **The 256 cap's interaction with the switch** is compile-checked and reasoned, not run: both arms draw on
  the same `WORLD_LOAD_MARKED`, so a run with the switch that reaches the cap early leaves fewer marks for
  the warmed arm — the same 256 in total either way.

## 12. Shader cache keys: unchanged

No file under `crates/larp-shader/src` and not `shader_cache.rs` is in this diff (`git diff --stat
b526e2fe`: `crates/larp-gpu/src/pipeline/make.rs`, `docs/environment-variables.md` and this record), and no
description input is touched, so the translation cache's key is what it was and the first start after this
branch retranslates nothing. The pipeline blob's name is `hash(kind, root signature, translated code, state
text)`; a mark changes none of the four, so no blob is re-keyed and no warm manifest is invalidated.
