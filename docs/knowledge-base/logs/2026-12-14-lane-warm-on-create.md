# Lane warm-on-create — a warmed-and-released creation inside a load window is made there (register row 3)

Branch `lane/warm-on-create`, worktree `worktrees/warm-on-create`, from master `b526e2fe`. The item is
**row 3 of the register**, *warm on create for area loads*: queue a warmed-and-released pipeline when the
title creates it inside a load window. Its statement of the change, its price and its risk are
[`work-register-2026-12-13.md`](../work-register-2026-12-13.md) row 3,
[`TODO.md`](../TODO.md) item 3, and `$PROJECT/run-dirs/fleet/2026-12-12-hospital-spike-dig.md` §4a (outside
this repository).

Nothing was launched: no game run, no Wine, no Windows test binary. `AGENTS.md`, `TODO.md`, the work
register and the tracker are untouched; nothing merged, pushed or rewritten; no game data in any file
here or in the diff. No cargo ran while a `leotux*` unit was active —
`systemctl --user list-units 'leotux*' --state=active` said `0 loaded units listed` before every check
below. One file of production code changed
(`crates/larp-gpu/src/pipeline/make.rs`); `crates/larp-shader` and `shader_cache.rs` are untouched.

**Master moved while this lane ran, and it matters here.** The branch is from `b526e2fe`; master is now
`11ab0335` (*row 4 answered — the entry is not the texture sends, and row 3 does not buy it*), which added
two register rows this record reads and did not write: **CK-R4** (at the entry second, preparing 0.3 ms and
copies 0.0 ms, while the maker's longest take is 1,116.3 ms against a 5,170.2 ms frame — the entry frame is
mostly the title's own submission) and **CK-R3C** (`interior-load-1`: the *interior's* load second carried
**50,360 takes, 959 made, 49,401 without a create**). Together they say where row 3's yield actually is: the
49,401 first-use takes at an **interior's** load, not the entry frame. §3 and §10 are written against that,
and it is the one thing this change does not reach — the window predicate the brief names closes before the
interior's load happens.

## 0. What was wrong, in one paragraph

A graphics pipeline made with nothing asking for it is released as soon as it is made, so what it leaves
is its compiled blob on disk; on a later start a *creation* of that pipeline is left to its first draw
(`queue_skips_warmed`: `warmed && !world`), and that draw makes it again from the blob. In the interior
that draw is the frame's stop: the dig measured **690 ms** for one driver create and **45.3 ms** in
another case, with ~1 s more inside the maker that the log could not attribute (dig §2, §4a). During the
*world's* load the same creation is instead queued and made — and, with `LARP_KEEP_WORLD_LOAD=1`, kept —
which is the mechanism that shortened the entry interval from **532.0 ms** to **145.6 ms** in the
tracker's confirmation pair (`entry-keep-off-1` / `entry-keep-on-1`). That treatment was behind a switch
and confined to the world's load. Row 3 is to make the *warmed* half of it the default inside a load
window.

**One finding the row's wording does not carry, and which shapes the change.** "Queue it" alone does
nothing for these pipelines. `queue` → `start` → `Pending::make` computes
`warming = needs_blob_only(keep_resident)`, and for a graphics pipeline with nothing asked for that is
`true`; `super::blobs::unless_on_disk(warming, ..)` then *passes the creation over* because its blob **is**
on disk, and `release_if_unasked` sets `warmed` again (`make.rs` `Pending::make`, `warm_or_make`,
`unless_on_disk`). A warmed pipeline queued at its creation is therefore passed over and released, and its
first draw still makes it. The make only becomes real when the creation is *kept* — `keep_resident` true —
which is what `Pending::world` does for the switch today. So the change queues **and marks**: the mark is
what makes `queue_skips_warmed` answer "queue", and what makes the queue's worker actually create the
pipeline inside the load. Both are one line in `load_marks`.

## 1. Commits

| sha | what | state |
|---|---|---|
| `5cb1d905` | `test(larp-gpu)`: `created`'s mark condition extracted as `load_marks(warmed, keep_world_load, in_load_window)` (behaviour-identical: the window's answer only under the switch; `warmed` not read yet), `in_load_window()` doing the reads `created` did, and `a_load_window_marks_a_warmed_creation_without_its_switch` — the prediction that a warmed creation in a window is **not** marked today | **RED**: the test fails on its first assertion; both check arms exit 0, so the RED is an assertion and not a build error (§2) |
| `6e7ad512` | `fix(larp-gpu)`: `load_marks` = `in_load_window && (keep_world_load || warmed)`; `note_hold_ended` keeps the clock in every run; `WARMED_AT_LOAD`, its counting rule in `created`; `warmed_at_load` on the render-phases INFO line; the docs on the field, the predicate, the queue, the cap and the module header; `queue_skips_warmed`'s second parameter named `marked` and its test renamed to match | **GREEN**: the probe's 3 tests pass, 7 of 7 mutations killed (§2, §6) |
| `104fd04a` | `docs`: this record's first form, and the two rows of `docs/environment-variables.md` that said a warmed-and-released creation is always left to its first draw | — |
| `c747a6a9` | `docs`: the record as it stands — §3, §10 and §11 rewritten against master's CK-R4 and CK-R3C (the entry frame is not this change's target; the 49,401 first-use takes at an interior's load second are outside its window) | — |
| a final `docs(knowledge-base)` commit | the shas in this table, which a commit cannot name while it is being written | — |

The executable part of `6e7ad512` is five lines — the predicate's body (1), `note_hold_ended`'s store
(1, replacing a two-line gate), the counter's `if !keep_world_load() { … fetch_add }` (3) — plus the two
`warmed_at_load` fields on the line that already reports the pipeline decisions. The other 68 added lines
are doc comments, which this tree's standard asks for around a decision like this one.

## 2. The RED, measured

`larp-gpu` has no host build (measured by lane cbv-make: `windows-future` fails on a Linux target), so
the crate's test binary is a Windows one a lane may not run. The tests are therefore exercised the way
lanes s20 and cbv-make do it: `/home/manse/.hermes/cache/scratch/warm-on-create/probe.py` copies
`WORLD_LOAD_WINDOW_MS`, `in_world_load`, `load_marks`, `queue_skips_warmed` and the three test functions
out of `make.rs` **by line range** (never retyped) and runs them with `rustc --test` on the host.

At the RED commit (`5cb1d905`), with the test as committed:

```
$ python3 probe.py worktrees/warm-on-create/crates/larp-gpu/src/pipeline/make.rs
=== as committed: FAILED ===
running 3 tests
test a_load_window_marks_a_warmed_creation_without_its_switch ... FAILED
test a_warmed_pipeline_is_queued_again_only_for_the_world_load ... ok
test world_load_window_needs_the_detour_and_closes ... ok

thread 'a_load_window_marks_a_warmed_creation_without_its_switch' panicked at probe-as-committed.rs:42:9:
assertion failed: load_marks(true, false, true)
test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
```

`load_marks(true, false, true)` — a warmed creation, inside a load window, `LARP_KEEP_WORLD_LOAD` off —
is **false** at the RED commit: left to its first draw, which is the row's defect. The two pins beside it
(`world_load_window_needs_the_detour_and_closes`, `a_warmed_pipeline_is_queued_again_only_…`) pass before
and after, so the RED is the new decision and not a broken neighbour.

At that commit the crate's own gate was run as well, so that the failure is known to be an assertion:

| gate, at `5cb1d905` | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | **exit 0**, 0 warnings, cold in 2 m 11 s |

At `6e7ad512` the same probe reads:

```
=== as committed: ok ===
running 3 tests
test a_load_window_marks_a_warmed_creation_without_its_switch ... ok
test a_warmed_pipeline_is_queued_again_only_when_a_load_marks_it ... ok
test world_load_window_needs_the_detour_and_closes ... ok
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

## 3. The window predicate: `in_world_load`, and how much less than "a load window" it is

The tree has exactly one load-window predicate, and the change uses it: `in_world_load(hooked, hold,
phases_done, hold_ended_ms, now)` — the render-phase detour is placed, the menu's hold is over, the
phases are **not** built yet, and the hold ended less than `WORLD_LOAD_WINDOW_MS` (600 s) ago. That is the
predicate `created` already used to mark the world's load, and `keep_world_load` is the switch that made
it mark every creation; the new `in_load_window()` reads the four statics and passes them to it, reading
the clock only while the window can be open (three atomic loads until the hold ends, and after the
render phases are built, for the rest of the run).

**It is narrower than "a load window", in one way that matters.** `!phases_done` is required, and
`PHASES_DONE` is set exactly once, by `wait_until_all_made` when the title's render phases are built —
i.e. at the end of the world's load. After that the window is shut for the whole run. So:

- **Covered:** the world's load — the window's first second makes ~139 creations in one measured run, and
  this is the interval the tracker's keep-on/keep-off pair measured (145.6 ms against 532.0 ms).
- **Not covered:** the *interior's* later loads, which is the event the dig's 1.0 s first-use waits came
  from (frame 69,079) and the one row 3's own note names as "the case that pays for this today". Master's
  CK-R3C puts a number on it: `interior-load-1`'s load second carried **49,401 takes without a create**.
  The tree has no predicate for that load: nothing marks "a load is under way" after `PHASES_DONE` — an
  interior's load is visible only as the title's own `Sleep(1000)`/`Sleep(16)` loop and the dstorage
  queue's depth, which are readings, not signals. **So the 49,401 are outside this change's reach**, and a
  run on this branch says nothing about them.

That is deliberate here rather than papered over: a *new* window (say, "the dstorage queue has N waiting
and the title is between submissions") is a different change with its own false-positive risk, and the
brief for this lane says to take the predicate the tree already has. The consequence for a run is in §8:
`warmed_at_load` counts the world's load only, so the reading that confirms this change is the **world
entry**, not an interior entry — the interior still needs a window before row 3's own example can be
judged on it.

**One thing the window needed that it did not have.** `HOLD_ENDED_MS` was written only when
`LARP_KEEP_WORLD_LOAD=1` (`note_hold_ended`'s `if keep_world_load()`), so without the switch the window
could never open. The fix stores the clock in every run: one `Instant` read at the hold's end, not one per
creation.

## 4. The change

`crates/larp-gpu/src/pipeline/make.rs`:

```rust
fn load_marks(warmed: bool, keep_world_load: bool, in_load_window: bool) -> bool {
    in_load_window && (keep_world_load || warmed)
}

fn note_hold_ended() {
    HOLD_ENDED_MS.store(crate::host::now_ms().max(1), Ordering::Relaxed);
}

// created(), the mark:
    if !p.computes()
        && load_marks(p.warmed.load(Ordering::Relaxed), keep_world_load(), in_load_window())
        && world_load_admits(&p)
    {
        if !keep_world_load() {
            WARMED_AT_LOAD.fetch_add(1, Ordering::Relaxed);
        }
        p.world.store(true, Ordering::Relaxed);
    }
```

`queue_skips_warmed(warmed, marked)` is unchanged in body (`warmed && !marked`); its second parameter is
renamed `marked` because after this change it is the mark and not the switch. `Pending::world` is the mark
it reads, and `Pending::make` keeps what it marks (`keep_resident`'s `world` term), which is what makes
the queue's making real (§0). No new switch, no new environment variable, no change to
`manifest.rs`'s identity (and `LARP_KEEP_WORLD_LOAD` was already a `RUNTIME_ONLY` name).

### A run with no load in it is the run it was

How that is known, in the order it can be checked:

1. **The decision.** `load_marks(warmed, keep_world_load, false)` is `false` for all four inputs — the
   test's last block asserts exactly that, and two of the seven mutations (§6) are the ways to break it.
   With the window shut, `created`'s condition reduces to `keep_world_load() && world_load_admits(&p)`,
   which is what it was before the change.
2. **The reads.** `in_load_window()` returns on three atomic loads while the menu's hold is on, and again
   after `PHASES_DONE`; the clock (`now_ms`, one `Instant::elapsed`) is read only inside the window. So a
   run with no load pays three atomic loads per creation after the hold ends and nothing else.
3. **The clock store.** `note_hold_ended` runs once per run, where the hold ends.
4. **The print.** `warmed_at_load` is one atomic load on a line that is already printed at INFO.
5. **The identity.** No switch is added, so no environment variable enters or leaves the warm manifest's
   identity and no A/B arm of an existing one is invalidated by this branch.
6. **The one case that looks like "no load" and is not:** a load window on a cache with no blobs yet — a
   first run. Nothing is `warmed`, so nothing is marked, and the counter reads 0: the same run it would
   have been, which is what makes a first run's entry the wrong arm to judge this change on.

## 5. The counter

```rust
/// Creations a load window marked to be made and kept at once because they
/// were warmed from a blob and released before ([`load_marks`]'s `warmed` arm,
/// row 3 of the register). Counts the window's own marks and not
/// `LARP_KEEP_WORLD_LOAD=1`'s ([`WORLD_LOAD_MARKED`]), only those
/// [`world_load_admits`] admitted, and only graphics ones — a compute
/// creation is never marked. Its size is the number of pipelines this path
/// made during the load; it does not say how long any of them took or whether
/// a draw found them made.
static WARMED_AT_LOAD: AtomicU64 = AtomicU64::new(0);
```

It is printed at **INFO**, on the line that already reports the pipeline decisions — both arms of it, the
clean one and the "still waiting" one:

```
pipelines: the title's render phases are built, it was held until every queued pipeline was made
  queued_at_its_start=… skipped_warmed=… preloaded_on_creation=… warmed_at_load=… ms=…
```

so a run reads it in a release build, with no `LARP_CARD_TIMES` and no debug build (this tree has been
bitten twice by a counter that only a debug build showed). It counts **marks**, not creations: a creation
the commit guard or the 256 cap refused is not in it, and neither is any of the switch's own marks.

## 6. Mutations, measured

Each applied alone to the extracted probe and run there (never to the repository), then extracted again
from the committed file.

| mutation | result |
|---|---|
| `load_marks`: `in_load_window && (keep_world_load \|\| warmed)` → `keep_world_load && in_load_window` (the answer before row 3) | **KILLED** — `a_load_window_marks_a_warmed_creation_without_its_switch` |
| `load_marks`: → `in_load_window && warmed` (the switch's arm dropped) | **KILLED** — the same |
| `load_marks`: → `keep_world_load \|\| warmed` (the window not required) | **KILLED** — the same |
| `load_marks`: → `in_load_window && keep_world_load && warmed` (`\|\|` written `&&`) | **KILLED** — the same |
| `load_marks`: → `in_load_window` (every creation in the window marked) | **KILLED** — the same |
| `load_marks`: → `in_load_window && (keep_world_load \|\| !warmed)` | **KILLED** — the same |
| `in_world_load`: `< WORLD_LOAD_WINDOW_MS` → `<= WORLD_LOAD_WINDOW_MS` | **KILLED** — `world_load_window_needs_the_detour_and_closes` |

## 7. Price, restated from §4a against this code

§4a's price was "**~5 lines, one counter, no new switch, no behaviour change for pipelines whose draws
arrive in the same second**". Against the code as landed:

- **~5 lines:** five executable lines (§1). The rest of the diff is doc comments, which is this tree's
  price for a decision, not the change's.
- **One counter:** `WARMED_AT_LOAD`, §5.
- **No new switch:** none. `LARP_KEEP_WORLD_LOAD=1` keeps its meaning and extends (it marks the cold
  creations of the window too); a run without it gets the warmed arm.
- **No behaviour change for a pipeline whose draw arrives in the same second:** the same pipeline object,
  made earlier and on a worker instead of on the draw thread. A draw that arrives while its make is in
  flight takes the ordinary wait path it would have taken for any queued pipeline. Nothing about what is
  *drawn* changes: the mark affects **when** a pipeline is made and **whether it is released**, never its
  description, its key or its blob.
- **What §4a did not price, and this change does:** a marked pipeline is never released during the run
  (`Pending::make` keeps it, as the switch's own are kept). So up to 256 pipelines stay resident after the
  world's load where before they were released and made again at their draws. The size of that price is
  measured on the switch's identical arm: 136 of 256 kept, **RSS peak 7,250 MiB against 7,679** — no
  measurable cost — and this path marks a *subset* of what the switch marks (only the warmed ones).
- **The one cost it removes is a wait, not work:** the creates still happen, once each, inside the load
  instead of at the first draw. Total worker work is the same; its position moves.

## 8. The risk, and what bounds it

§4a's risk, in its words: *"at entry the eight workers compete with the ten dstorage workers for CPU —
the run reads whether that moves the entry's frame times the wrong way."* What bounds it in this code:

| bound | value, in this code |
|---|---|
| how many creations can be marked | `world_load_admits` → `world_load_may_mark`: at most **`WORLD_LOAD_MAX` = 256** per run, the cap **shared** with the switch's marks (`WORLD_LOAD_MARKED` counts both), and **none** while Windows commit headroom is below the drawn-pipeline floor (`DRAWN_COMMIT_LOW`, the same 4 GiB guard that pauses `LARP_KEEP_DRAWN_PIPELINES` and the quad variants); that guard's Windows commit sample is taken once per 64 marks, so at most four times for this path |
| the window's length | `WORLD_LOAD_WINDOW_MS` = **600 s** after the hold, and `PHASES_DONE` closes it earlier — normally within seconds of the hold |
| the workers | `worker_count()`: the steady count (logical processors, clamped 2–24, capped by RAM) after the hold, at **below normal priority** (`raise_in_hold` defaults to `below` after the hold), so they yield to the title's loading threads; each make is a **blob read + a driver create** (45.3 ms measured), never a translation |
| the queue's own order | a draw's ask is queued `REQUESTED`, **ahead** of the batch, so a draw that does arrive does not wait behind the load's work |
| the pipeline-wait budget | `LARP_PIPELINE_WAIT_MS` is **not involved**: nothing waits for a marked pipeline; it is made with nothing asking, and a draw that arrives meanwhile takes the path it would have taken anyway |
| `LARP_WORKER_STACK_MB` | bounds nothing here: it is the workers' **reserved** stack (64 MiB under Wine by default), address space, not memory, and not a cap on this path's work |
| the clock read the window needs | only while the window can be open: `in_load_window()` returns on three atomic loads while the hold is on or after `PHASES_DONE`; inside the window a creation costs one `Instant::elapsed()` |

**What a run shows if it made things worse.** The counter's size and the load's last second:

- `warmed_at_load` in the **hundreds** (≥100) with the entry's frame times *up* against the control arm.
  The clean pair is this commit against its parent (`b526e2fe`), same launcher settings, same route,
  `LARP_KEEP_WORLD_LOAD` unset in **both** — one binary pair, so manifest warmth is not the explanation
  (the caveat item 2 carries). Read the entry as the tracker does: the interval line covering the first
  in-world frame (`entry-keep-on-1`'s 145.6 ms / `entry-keep-off-1`'s 532.0 ms are the pair to compare
  against), plus the longest frame in it.
- `dstorage: … source read N MB at M MB/s per worker` **falling** at the entry (workers starved by the
  makes) is the mechanism of the regression, and `pipelines: a draw or dispatch waited for its pipeline in
  play` lines at the entry **rising** (the dig's count is 2 in the whole run) says the makes were not
  early enough after all.
- The counter at **0** with a warm cache and the world entry unchanged is a different answer, not a
  regression: the path did not fire, and §10 names the two ways that happens.

## 9. Gates, as measured

Cross-compilation with AGENTS.md's environment, `CARGO_BUILD_JOBS=2 nice -n 19`, from the worktree.

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` (RED commit `5cb1d905`) | **exit 0**, 0 warnings (cold, 2 m 11 s) — the RED is an assertion, not a build error |
| the same, at `6e7ad512` | **exit 0**, 0 warnings (5.96 s, `larp-gpu` re-checked) |
| the same `--features diagnostics` | **exit 0**, 0 warnings (7.59 s) |
| `cargo check …` without `--tests`, `--features diagnostics` (the library arm lane s20 found a warning on) | **exit 0**, 0 warnings (17.18 s, `larp-gpu` compiled) |
| the predicates and three tests, extracted and run on the host (`rustc --test`) | RED commit: **2 passed, 1 failed**; fixed: **3 passed, 0 failed** (§2) |
| the mutation run on that extraction (§6) | **7 of 7 killed** |
| `git diff --check` | exit 0 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `python3 scripts/tests/test_larp_run.py` | 66 tests, OK |
| `./play.sh --self-test` | `self-test: ok` |
| `tests/test_*.py`, one by one (11 files) | 11 of 11 OK, `test_docs_links.py` and `test_docs_repo_paths.py` among them (the record and the two doc rows were in the tree when they ran) |

The last three arms were re-run after `touch`ing `make.rs`, so the bytes compiled are the committed
bytes and not a fingerprint cargo had kept from an earlier edit.

`cargo test -p larp-gpu` is not runnable off Windows, and a lane may not run the Windows binary: the
crate's own suite — the new test, the renamed one and the 771 the gate counted before this lane — is the
orchestrator's gate, and the expected total there is **772 passed** in `larp-gpu` (one new test; one
renamed).

## 10. What a run must read

One start on a warm pipeline cache, `LARP_KEEP_WORLD_LOAD` **unset** (the default this change alters), the
launcher's usual settings:

1. `pipelines: the title's render phases are built, it was held until every queued pipeline was made …`
   with **`warmed_at_load=N`** on it. Expected size: the warmed-and-released creations the title made
   inside the world's load — bounded by **256** by `world_load_admits`, and in scale by the world's load's
   own count (139 creations in its first second in one measured run), of which a warm cache makes most of
   them warmed. Tens to a couple of hundred is the expected reading; **0** means the path did not fire
   (the 4th point below).
2. `skipped_warmed` on the same line **falls** by about `warmed_at_load`: the same creations, counted on
   the other side of the decision. If `warmed_at_load` rises and `skipped_warmed` does not fall, the
   count is not counting what it says.
3. **What this run is, and what it is not.** It is a **mechanism** check, not a yield check: CK-R4 (master
   `11ab0335`) says the entry frame is not the sends and not mostly the creates — 0.3 ms preparing, 0.0 ms
   copies, a 1,116.3 ms longest take inside a 5,170.2 ms frame, the rest the title's own submission — so the
   world entry is not the interval this change can move. The yield row 3 buys is CK-R3C's **49,401 takes
   without a create at an interior's load second**, and §3 says the window this branch uses is shut by then.
   The mechanism check that *is* available: at the world entry, `warmed_at_load` > 0 and the creations it
   counts come out `made` (not `skipped_warmed`), i.e. the mark made the making real, and the entry is no
   worse than the parent's on the same route.
4. **Falsifiers**: `warmed_at_load=0` on a warm cache (the window never opened, the detour was not placed,
   or nothing was warmed) is a **void** reading, not a negative one; `warmed_at_load` ≥ 100 with the world
   entry *worse* and the dstorage per-worker rate down at the entry is the regression §8 describes
   (workers starved), and the change goes behind a switch or back.
5. **What a run cannot say at all on this branch**: whether the interior's 49,401 first-use takes fall.
   That needs the window extended past `PHASES_DONE` — a new predicate, its own lane, and `interior-load-1`
   as its control (CK-R3C names it "the before").

## 11. What could not be verified

- **The suite does not run here.** The crate has no host build, and a Windows test binary is the
  orchestrator's. The probe runs the extracted predicates and the three test functions; the crate's own
  binary still has to run them at the Wine gate (expected 772 in `larp-gpu`).
- **No run.** Whether the marks shorten the world entry, and what `warmed_at_load` actually reads on a
  warm cache, are the orchestrator's arm (§10). The size of the count is bounded here, not measured.
- **The interior's loads are outside the window** (§3). Row 3's own example — the hospital entry's 1.0 s
  first-use waits — is *not* addressed by this change as landed, and master's CK-R3C gives it a number:
  **49,401 takes without a create** at `interior-load-1`'s load second, all of them after the window this
  branch uses has closed. Reaching them needs a load-window signal the tree does not have. This is the
  largest gap between the row's intent and this branch, and it is a property of the predicate the brief
  named, not of the code.
- **That the makes really are passed over today** is read from the code path
  (`needs_blob_only`/`unless_on_disk`/`release_if_unasked`), not from a run with an instrument inside it:
  the dig's §2 says the inside of a make has no instrument between "popped" and "the driver's create".
  The conclusion that "queue alone is a no-op" rests on that reading.
- **Which creations are warmed on a given start** depends on the blob cache (a first run has no blobs, so
  nothing is warmed and the path is silent by design). The counter is what says it per run.
- **The 256 cap's interaction with the switch** is compile-checked and reasoned, not run: with
  `LARP_KEEP_WORLD_LOAD=1` both arms draw on the same `WORLD_LOAD_MARKED`, so a run with the switch that
  reaches the cap early leaves fewer marks for the warmed arm — the same 256 in total either way.

## 12. Shader cache keys: unchanged

No file under `crates/larp-shader/src` and not `shader_cache.rs` is in this diff
(`git diff --stat b526e2fe`: `crates/larp-gpu/src/pipeline/make.rs`, this record and the two rows of
`docs/environment-variables.md`), and no description input is touched, so the translation cache's key is
what it was and the first start after this branch retranslates nothing. The pipeline blob's name is
`hash(kind, root signature, translated code, state text)`; a mark changes none of the four, so no blob is
re-keyed and no warm manifest is invalidated by this change.
