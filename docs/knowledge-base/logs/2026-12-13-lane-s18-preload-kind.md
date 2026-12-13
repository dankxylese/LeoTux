# Lane s18-preload-kind — the preload policy keyed on a creation's kind

Branch `lane/s18-preload-kind`, worktree `worktrees/s18-preload-kind`, cut from master `b806bc5e`.
Hand port of vodka `3db3d95` (*preload blocking dispatches and prior draws before opening cutscenes*),
its `preload_on_creation` half only. Register row S18: an input to row 3, not row 3 itself.

Why: row 3's hole is `queue_skips_warmed(warmed, world)` — a pipeline warmed from its blob and released
is left to its first draw, and the dig's 690 ms driver create is that path. The fork's cheaper shape is
to key the warm on the pipeline's *kind* instead of on a load window: compute dispatches are synchronous,
so a compute pipeline left to its first dispatch is paid inside the title's own frame, while a load-window
policy queues graphics too and costs the entry. This lane builds the classification and the decision only;
the world-load window is untouched.

Nothing was launched, no Windows test binary was run (a lane may not), no `cargo` ran while a `leotux*`
unit was active (none existed on the box), and no game data was read or written. Nothing merged or
pushed; the main checkout, `AGENTS.md`, `TODO.md`, the register and the tracker are untouched — this
record is the text the register's row gets instead.

## 1. The change, in two commits

| commit | what |
|---|---|
| `ccf961a3` | the four tests, alone: the classification, the decision, the switch's words, and the kind not being read when the switch is off. No implementation — this is the RED (§3a) |
| `4a3c8af4` | `Kind` (`Compute` / `GraphicsDrawn` / `GraphicsOther`) and `kind_of(computes, drawn)`; `creation_kind(p)`; `preload_on_creation(on, kind)`; `parse_preload_on_creation` + `preload_on_creation_enabled`; the wiring in `queue`; `SKIPPED_WARMED` and `PRELOADED_ON_CREATION` counted and printed; the switch in `docs/environment-variables.md` |

`crates/larp-gpu/src/pipeline/make.rs`, all of it. `queue` is the one place in this tree that decides
"queue this creation now, or leave it to its first use" (`queue_skips_warmed`), so that is where the
policy is read:

```rust
if queue_skips_warmed(p.warmed.load(..), p.world.load(..)) {
    if !preload_on_creation(preload_on_creation_enabled(), || creation_kind(p)) {
        SKIPPED_WARMED.fetch_add(1, ..);
        return;
    }
    PRELOADED_ON_CREATION.fetch_add(1, ..);
}
```

**Hand-fit, not a patch.** The fork's `preload_on_creation(lazy, compute, tier)` is `!lazy || compute ||
tier == TIER_DRAWN`, called from a `created()` that also replays the title's two creation batches in lazy
mode. This tree has no lazy mode and no `preload_tier`, so:

| the fork | here | why |
|---|---|---|
| `lazy` (its `LARP_LAZY_PIPELINES`, which skips the list replay) | the `queue_skips_warmed` answer | our analogue of "leave the create to first use": a pipeline warmed from its blob and released. A lazy mode does not exist in this tree, so inventing one to hang the rule on would have been a second change |
| `compute: bool` | `Kind::Compute` via `kind_of` | the brief's classification, with the drawn arm the fork has (`tier == TIER_DRAWN`) built but not obeyed |
| `tier == TIER_DRAWN` → queue | **deliberately not obeyed**: `GraphicsDrawn` and `GraphicsOther` keep `queue_skips_warmed`'s answer | queueing graphics at creation is row 3's load-window policy; porting the drawn arm here would be row 3 in disguise, and row 3 is the one that must price the entry's CPU against the dstorage workers |
| `LARP_LAZY_PIPELINES` on/off | `LARP_PRELOAD_ON_CREATION` (`1`/`on`/`true`/`yes`) | the policy is its own arm here, off by default, so it can be held against itself on one route |
| no counters | `SKIPPED_WARMED`, `PRELOADED_ON_CREATION` | a switch with no reading is not an arm |

`kind_of` and `preload_on_creation` take their second input as a thunk, so a compute creation never reads
`drawn-pipelines.txt` (only draws are noted there, never a compute pipeline) and the off arm never calls
the classification at all — a normal run's hot path is two relaxed loads it already made.

## 2. The classification's three cases

| case | how it is known | the decision with the switch **on** | with it **off** |
|---|---|---|---|
| **compute** | `Pending::computes()` — its one stage is a `compute` shader | **queue** (make it now, keep it: `keep_resident`'s compute term) | `queue_skips_warmed`'s answer — today: it was already queued at creation |
| **graphics-drawn** | not compute, and its key is in `drawn-pipelines.txt` (`drawn_before`) | **leave** — `queue_skips_warmed`'s answer (row 3's to change) | same |
| **graphics-other** | not compute, and no earlier draw | **leave** — same | same |

The drawn arm exists to be *named*: it is what row 3 will switch on inside its window, and having it in
`Kind` keeps that edit to the decision instead of to the classification.

## 3. The tests, and the measured RED

Four tests in `make.rs`'s `tests` module, next to `a_warmed_pipeline_is_queued_again_only_for_the_world_load`:

- `a_creation_is_classified_compute_drawn_or_other`
- `only_a_compute_creation_is_queued_where_the_lazy_path_would_leave_it`
- `preload_on_creation_is_off_unless_asked`
- `the_kind_is_not_read_when_the_switch_is_off`

### 3a. The compile-level RED, at `ccf961a3`

`cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests`, exit **101**:

```
error: could not compile `larp-gpu` (lib test) due to 21 previous errors
      3 error[E0425]: cannot find function `kind_of` in this scope
      3 error[E0425]: cannot find function `parse_preload_on_creation` in this scope
      5 error[E0425]: cannot find function `preload_on_creation` in this scope
     10 error[E0433]: cannot find type `Kind` in this scope
```

### 3b. The behavioural reading, on a host harness of the same text

`larp-gpu` is the Windows target only, so its tests are **compiled** by the gate and cannot be run here.
The three pure functions and the four test bodies were copied verbatim into a host harness
(`rustc --edition 2021`) and run: `4 of 4 the kind-based preload's tests pass on the host text`.

Each mutation below was applied to the harness's copy and every test run on its own, so the failure is a
name and not a count:

| mutation | fails |
|---|---|
| none | nothing (4 of 4 pass) |
| `preload_on_creation` → `on` (every kind queued) | `only_a_compute_creation_is_queued_where_the_lazy_path_would_leave_it`, `the_kind_is_not_read_when_the_switch_is_off` |
| `preload_on_creation` → `false` (nothing queued) | the same two |
| `kind_of`'s drawn arm inverted | `a_creation_is_classified_compute_drawn_or_other` |
| the switch's parser → any value on | `preload_on_creation_is_off_unless_asked` |

What the harness cannot show: the wiring. `queue`'s call site is not in the harness text, so "the arm is
read where the decision is made" is read, not executed (§7).

## 4. The gates

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` at `ccf961a3` | **RED**, 21 errors (§3a) |
| the same at `4a3c8af4` | **GREEN**, exit 0, `Finished dev profile [unoptimized + debuginfo] target(s) in 20.06s`, **0 warnings** |

Both runs under the brief's environment (`CARGO_BUILD_JOBS=1 nice -n 19`, rustup `1.98.1`, cargo-xwin's
`LIB`), the first one after the tests' commit alone.

## 5. What fires today, and what does not

**Compute is already made at its creation in this tree, by three separate means**, so the switch's ON arm
is expected to be log-identical on a real run:

1. `Pending::make`'s `keep_resident = compute || …`, so `release_if_unasked` refuses for a compute pipeline
   and `warmed` is never set: `queue_skips_warmed(warmed, world)` cannot be true for one. The decision's
   compute arm is therefore *unreachable* today and `preloaded_on_creation` is expected to read **0**.
2. `Queue::pop` drains `compute_queued` ahead of the graphics lanes, so a queued compute pipeline is not
   behind the graphics batch at the entry.
3. A dispatch is `lasting`, so it waits (`wait_lasting`, up to `LASTING_FRAME` per frame) rather than
   dropping: the cost of a compute create lands on the frame, never as a missing effect.

So this lane's contribution is the *classification* and the decision as a named, tested seam — and the
answer to the question row 3 would otherwise have had to ask: **our tree has no compute arm to fix**, and
row 3's load-window policy should be keyed on graphics only, with `Kind::GraphicsDrawn` as its subject.
The counters are what makes that statement falsifiable per run rather than by reading (§6).

The alternative reading of the brief — release a compute PSO once made, as the fork's lazy mode does — was
not taken: `Pending::lasting` exists because a released compute pipeline is made again at its dispatch, at
the very 690 ms this lane is about.

## 6. What a run must read

One route, two runs, switch off then on (`LARP_PRELOAD_ON_CREATION=1`), same build otherwise.

| reading | where | what it says |
|---|---|---|
| `pipelines (LARP_PRELOAD_ON_CREATION): …` | a one-line INFO at the first look at the switch | the arm is on at all — without it, an identical pair was not an A/B |
| `skipped_warmed` / `preloaded_on_creation` | the `pipelines: the title's render phases are built …` line, now carrying both | the hole's size on this route and how much of the arm fired. Expect `preloaded_on_creation = 0` (§5); `skipped_warmed` is the number row 3 must move |
| `compute = true` on `pipeline: a draw or dispatch waited for its pipeline in play` | INFO, first 16 and each power of two, per wait | first-use waits **by kind** — the reading the policy exists for. With the switch on these must not rise; a rise means a compute create moved onto a title thread |
| `pipeline: a draw or dispatch whose loss would last waited for it past the frame's budget` (with `kept`/`ms`) | DEBUG, first only | the lasting-wait path a compute dispatch takes; `ms` is what the switch would have saved |
| `kept_compute` against `created_compute`; `released_unasked` | DEBUG `host pipelines: all made` line | confirms §5's premise on the route: no compute PSO released. `kept_compute < created_compute` would mean a compute pipeline *can* reach `warmed`, and the arm then has something to fire on |
| the entry frame's split — `preparing`, `copies`, GPU, copy-back | the frame line | the interval row 3 is priced against; this lane must not move it, and an on/off pair that leaves `preparing`'s median and `copies` flat is the arm's own no-cost claim |
| `waiting` / `being made` | the frame line's clause and the hold's progress | CPU contention: the arm queues nothing extra today, so a rise here would mean the decision fired where this record says it cannot |

**Falsifiers.** `preloaded_on_creation > 0` on a switch-on run contradicts §5 and means a compute pipeline
reached `warmed` by a path this lane did not find; `skipped_warmed` at 0 on the interior route would mean
the dig's case is not `queue_skips_warmed` after all, and row 3's premise needs re-reading before it is
built.

## 7. What could not be verified

- **No run.** Nothing was launched (hard rule), so §5's "expected to be log-identical" is a reading of the
  code — `keep_resident`'s compute term, `Queue::pop`'s compute lane, `Pending::lasting` — and not a
  measurement. The two counters of §6 are how a run turns it into one.
- **The wiring is read, not executed.** The four tests are pure-function tests; `queue`'s call site has no
  test, because a `Pending` carrying a real compute shader would be *made* by `queue` inside the test
  (`start` → `Pending::make` → the driver), which a test binary on this box must not do. A future arm that
  wants that seam executed needs a maker stand-in, not a straight call.
- **The Windows test binary was not run** (hard rule), so the four tests have passed on a copy of their
  text on the host (§3b), never in the crate's own test binary.
- **The noise band is unknown.** With the arm expected inert, an on/off pair cannot be told apart from run
  noise by the entry frame alone; that is why §6 leads with the counters and the per-wait `compute=` split
  rather than with a frame time.

## 8. Commits

| sha | subject |
|---|---|
| `ccf961a3` | `test(gpu/pipelines): the kind-based preload's cases, and the switch's words` |
| `4a3c8af4` | `feat(gpu/pipelines): a creation's kind, and the compute arm queued at it` |
| this page | `docs(knowledge-base)`: the lane record |

Both code commits carry `adapted from vodka 3db3d95` in the body. Base `b806bc5e`; nothing merged,
nothing pushed, the work register and the tracker untouched. The host harness and its mutation runner
(`s18_harness.rs`, `s18_runner.rs`) live outside the tree, in the session's scratch directory, and are not
committed.
