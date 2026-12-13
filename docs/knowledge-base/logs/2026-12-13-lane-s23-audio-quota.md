# Lane s23-audio-quota — the working set is raised for the heap, once, before the first lock

Branch `lane/s23-audio-quota`, worktree `worktrees/s23-audio-quota`, cut from master `3138e4eb`.
Brief: the `LARP_AUDIO_LOCK=1` arm of 2026-12-13 is **void**, not negative — `audio heap kept in the
working set (LARP_AUDIO_LOCK) mb=2` then `VirtualLock of an audio heap block was refused
size=420720544` — 2 MB of a ~403 MB APU heap was made resident, so the paging hypothesis was never
tested. The brief: raise the process's minimum working set before locking, bounded and logged,
fail-open; test the decision first, as a pure function.

A verifier round returned **pass with notes**, nine findings, three of them code (an untested
decision function that nothing ran, a fail-open regression for a block bigger than the declared heap,
and a maximum narrowed to the floor). All nine are answered below and in the commits; the two that
changed behaviour have their own test commit with the RED measured.

Nothing was built, nothing was launched, no game data was touched, and no Windows test binary was
run. `docs/knowledge-base/TODO.md`, the work register and the tracker are untouched; nothing merged,
pushed or rewritten.

## The defect, in the numbers the arm measured

| the arm's log, in order | what it means |
|---|---|
| `working set` … nothing | the arm recorded no working-set bound at all: the quota calls' returns were discarded |
| `audio heap kept in the working set (LARP_AUDIO_LOCK) mb=2` | a 2 MB block was locked |
| `VirtualLock of an audio heap block was refused size=420720544` | the 401 MB block was not; 2 MB of ~403 MB resident |
| `late` 4/window, ring's blocks at a late take 23 of 23 | the mixer's own absence, not a dry decoder ring — and with the heap paged, unread |

**What the old code already did, and why that matters.** `lock_audio_pages` read the process's quota
(`GetProcessWorkingSetSize`) and grew it by `max(2 × block, 64 MiB)` before **every** `VirtualLock`,
so the 401 MB block was preceded by a `SetProcessWorkingSetSize` of roughly +802 MB above the
reported minimum (≈866 MB if its own 64 MiB floor is counted). The call's return was discarded, and
`VirtualLock` refused anyway. So "nobody raised the quota" was never true of this arm, and the honest
expectation for this lane is not that the refusal is gone — it is that the arm now says **what it
asked for and what the process reports**, which is the fact that was missing.

## The change

**One raise, before the first lock, sized by the heap.** `lock_audio_pages` takes the heap's own bytes
— `ApuCreateHeap`'s cached + non-cached sizes, 0 for a heap its first block made, so the first block's
own size stands in — and on the first block that wants a lock, once per process (`OnceLock`):

1. `GetProcessWorkingSetSizeEx(GetCurrentProcess(), &min, &max, &flags)` — the bounds and flags, or a
   refusal;
2. `SetProcessWorkingSetSizeEx(GetCurrentProcess(), ask.min, ask.max, QUOTA_LIMITS_HARDWS_MIN_ENABLE)`
   — `QUOTA_LIMITS_HARDWS_MIN_ENABLE` is 1, a **hard** minimum, where the old call set a soft one;
3. `GetProcessWorkingSetSizeEx` again — what the process reports **after** the call, which is what the
   line calls "the process reports".

`ask.min` = the reported minimum + the heap's bytes + `WORKING_SET_HEADROOM` (**64 MiB**), clamped to
`WORKING_SET_CEILING` (**2 GiB**); `ask.max` = the larger of the reported maximum and `ask.min`, plus
the same want of slack. No bound the process already holds is lowered; a reported minimum at or past
the ceiling means nothing is asked. The 1 GiB lock cap is unchanged, the switch is still off by
default, and nothing here can fail a run.

**The decision that runs is the decision the tests pin.** `raise_working_set` calls `quota_plan` —
twice, and deliberately: once with the acceptance unknown, for the bounds to ask for, and once with
what `SetProcessWorkingSetSizeEx` returned, for how the quota stands. It returns that `(Quota,
Option<WorkingSetAsk>)`, cached by `quota_for_heap` for every block after the first, and
`lock_audio_pages` branches on it: `Quota::PerBlock` grows the quota before the lock, as it always
did; `Quota::HeapSized` locks against the quota as it stands. (The first version of this change tested
`quota_plan` and then did not call it, which is what the verifier caught; the lib-only build now uses
it too, so the `dead_code` warnings that caught it are gone.)

**A refused lock under `HeapSized` gets one growth and one retry.** This is the verifier's fail-open
finding, and it is a real hole: `ApuCreateHeap`'s sizes are *not* enforced (the module's own comment
says so), the declared heap can be 0, and a 401 MB block can arrive after the 2 MB block that sized
the raise — the case the void arm actually hit. So a `VirtualLock` refused against a heap-sized quota
calls `grow_quota_by` (twice the block, at least 64 MiB, the same `block_want` the per-block path
uses, clamped by the same ceiling), **once**, and retries the lock **once**; the retry cannot loop,
and the block is still only a block. The choice: the retry, not "skip the raise when `heap_bytes` is
0", because the shortfall is not only the undeclared heap — any block bigger than the declared size
has the same problem — and one growth plus one retry is what the base path did anyway, just later.

**Why the maximum keeps its slack.** `ask.max` = the reported maximum or the new minimum, whichever is
larger, **plus the want** — what the base per-block growth did (`max = max(max, min) + need`). The
verifier's finding 3 was right that `max = min` pinned the ceiling to the floor; with the slack, a
403 MB heap against a 20/60 MB process asks for min 487 MB, max 954 MB. The ceiling bounds the
minimum, which is the bound this switch is about; the maximum is left room above it to grow into, and
a set that takes does not turn the process into a 487 MB one.

**The ceilings, stated.** The headroom is 64 MiB; the ask's minimum never exceeds the heap's own bytes
plus that headroom above the reported minimum (or 2 GiB, whichever is smaller); the maximum is that
minimum plus the want and is not itself capped, deliberately. 2 GiB is chosen so a full 1 GiB lock +
the headroom + the process's own resident set fit under it; the test
`the_working_set_ask_stops_at_its_ceiling` pins it above `AUDIO_LOCK_CAP + WORKING_SET_HEADROOM` and
under 4 GiB, and the headroom at 256 MiB or less.

**Fail-open — and how the fallback differs from base.** The bounds are read first; if that read fails
nothing is written (a minimum that cannot be seen is not one to lower). If the set is refused,
`quota_plan` answers `PerBlock` and each block grows the quota itself. That fallback is **not** base
unchanged, and the verifier was right to say so: its ask is clamped by the 2 GiB ceiling (base's was
unbounded and could add 64 MiB a block for a whole run), its maximum now carries the same slack, and
at a reported minimum at or past the ceiling it does nothing at all where base would still have
called. The lock's own refusal stays a warning, never a failure, and when the raise takes, the
per-block growth is off — with the retry above as the one exception.

**The line a run reads**, one per process, before the first `VirtualLock`:

```
working set: asked for min 487 MB (max 954 MB), the process reports 487 MB (max 954 MB); the ask is the heap's 403 MB plus 64 MB of headroom, and the per-block quota growth is off while this holds (LARP_AUDIO_LOCK)
```

(403 MB heap, a process reporting a 20 MB minimum: min 20 + 403 + 64 = 487, max 487 + 467 = 954.) Its
other readings, verbatim from the code:

```
working set: asked for min 487 MB (max 954 MB), the call was refused (The parameter is incorrect. (os error 87)), the process reports 20 MB (max 954 MB); each block grows the quota itself, under the same ceiling (LARP_AUDIO_LOCK)
working set: the bounds could not be read (Invalid handle. (os error 6)), so none were asked for; each block grows the quota itself (LARP_AUDIO_LOCK)
working set: the process reports min 2048 MB (max 2048 MB), at or past the 2048 MB ceiling, so nothing was asked and each block's own growth is clamped by the same ceiling — both inert here (LARP_AUDIO_LOCK)
```

and the retry, only when a `HeapSized` lock was refused and the one growth was made:

```
VirtualLock of an audio heap block was refused, the working-set quota grew by the block and the retry took (LARP_AUDIO_LOCK)   [size=420720544 want_mb=802]
```

A retry that is refused too leaves the ordinary `VirtualLock of an audio heap block was refused`
warning, now with `retried=true`.

**Cost.** One `OnceLock` read per block after the first; three kernel calls once per process, before
the first lock, while the APU heap's mutex is held (as the previous quota calls were, and so is the
existing `audio heap kept …` line). A refused block costs one extra read, one set and one lock.

## Tests (pure; compiled by the gate, run only by the orchestrator's Wine gate)

| test | what it pins |
|---|---|
| `the_working_set_ask_grows_by_the_heap_and_its_headroom` | 20 MB min + 403 MB heap + 64 MiB headroom → 487 MB; the max is never below the min or the process's own max |
| `the_working_set_ask_stops_at_its_ceiling` | a 3 GiB heap and `usize::MAX` want both stop at 2 GiB; the per-block fallback is clamped by the same ceiling; the ceiling is above the 1 GiB cap + headroom and under 4 GiB; the headroom is 256 MiB or less |
| `the_working_set_ask_never_lowers_the_bounds` | a 700/900 MB process keeps its max and gains a want of slack above the new minimum; want 0, a min at the ceiling and a min past it all ask nothing |
| `the_per_block_growth_is_twice_the_block_or_64_mb` | 1 MB and 32 MB blocks ask 64 MiB, a 401 MB block 802 MB, `usize::MAX` saturates — the growth both the fallback and the retry use |
| `a_refused_or_unreadable_raise_leaves_the_per_block_growth_in_place` | unreadable bounds → no ask and `PerBlock`; a refused call → `PerBlock` with the ask still reported; at the ceiling → `(PerBlock, None)`; accepted → `HeapSized` |

`the_working_set_ask_stops_at_its_ceiling` and `the_per_block_growth_is_twice_the_block_or_64_mb` are
the hinge: the ceiling, the headroom and the block's growth are the three numbers a run pays for.

## Commits

| commit | what |
|---|---|
| `6b1f0809` | `test(audio)`: the four pure tests alone, with the RED below measured before the implementation existed |
| `ecaebdc2` | `feat(audio)`: the one-time raise, the line, the fail-open fallback, the `LARP_AUDIO_LOCK` row in `docs/environment-variables.md`, two over-long test lines wrapped |
| `513351e2` | `docs(knowledge-base)`: the record (it cannot name itself) |
| `45b50ac3` | `docs(knowledge-base)`: the record's two omissions — the maximum, and what has no test |
| `1cee43a2` | `test(audio)`: the per-block growth's size and the maximum's slack, alone, with the second RED below |
| `f13f664c` | `fix(audio)`: the decision through `quota_plan` and `Quota` in the lock path, the one growth and one retry, the maximum's slack, the four log variants, the `LARP_AUDIO_LOCK` row |
| this record's commit | `docs(knowledge-base)`: the verifier's round folded in (it cannot name itself) |
| the last one | `style(hle/audio)`: the fallback's own test docstring and comment say what the fallback is now — clamped and slacker, not "exactly as before" — and the gate table is the final run's |

## The measured RED

`6b1f0809` alone, `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests`:

```
error[E0425]: cannot find value `WORKING_SET_HEADROOM` in this scope      (×5)
error[E0425]: cannot find value `WORKING_SET_CEILING` in this scope       (×11)
error[E0425]: cannot find function `heap_want` in this scope              (×2)
error[E0425]: cannot find function `working_set_ask` in this scope        (×5)
error[E0425]: cannot find function `quota_plan` in this scope             (×4)
error[E0433]: failed to resolve: use of undeclared type `Quota`           (×4)
error: could not compile `larp-hle` (lib test) due to 36 previous errors
```

`1cee43a2` alone, the same gate:

```
error[E0425]: cannot find function `block_want` in this scope             (×4)
error: could not compile `larp-hle` (lib test) due to 4 previous errors
```

Both measured, not predicted. Neither commit could pass: every unresolved name is one the next commit
adds. (The first test commit's message opens "Five tests are written first and alone"; the count is
four. The constant-bound assertions it lists as a fifth bullet live inside
`the_working_set_ask_stops_at_its_ceiling`, and the message is left as written rather than rewritten.)
The slack assertion added in `1cee43a2` is a runtime one, and no test binary runs in this lane: its RED
is the same compile error that hides it, and the orchestrator's Wine gate is the first thing that can
evaluate it.

## Gates — what ran, and what did not

All four arms, after the fix, from the worktree root with the brief's environment:

| gate | result |
|---|---|
| `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc` (**lib**) | **exit 0**, **0 warnings** (`Finished dev profile … in 0.85s`, warm, `Checking larp-hle` in the log) |
| the same with `--tests` | **exit 0**, **0 warnings** (`in 1.16s`) |
| the same with `--features diagnostics` (**lib**) | **exit 0**, **0 warnings** (`in 0.81s`) |
| the same with `--tests --features diagnostics` | **exit 0**, **0 warnings** (`in 1.12s`) |
| a deliberate bad line in the file, through the `--tests` gate | `error[E0308]: expected u8, found &str` — the gate does compile this file; reverted |
| `objdump -p` on both Proton wine builds' kernel32 (`files/lib/wine/x86_64-windows/kernel32.dll`) | `GetProcessWorkingSetSizeEx` and `SetProcessWorkingSetSizeEx` are exported by both (proton-cachyos 11.0-20260429 and 11.0-20260703) — the import cannot fail at load |
| `python3 -I tests/test_docs_repo_paths.py` | 3 tests, OK |
| `python3 -I tests/test_docs_links.py` | 7 tests, OK |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `./play.sh --self-test` | **not run** — the launcher is untouched by this lane |
| the Wine test gate (`larp-hle` unit tests) | **not run** (orchestrator's) |
| a run | **not run** — no launch, no game, nothing under run-dirs/ |

The lib arm is what caught the untested `quota_plan`: measured here by putting `ecaebdc2`'s file
back, the lib arm compiles (`exit 0`) with **two** warnings — `enum Quota is never used` and
`function quota_plan is never used`, `larp-hle (lib) generated 2 warnings` — and at this lane's HEAD
the same arm has none. That is why both arms are reported: the `--tests` arm alone would have said
"0 warnings" of a function nothing ran.

`rustfmt --check` reports the tree's pre-existing formatting diffs in this file (it was never
rustfmt-clean); the hunks this lane added were wrapped to the tree's 100 columns.

## What this lane could not verify

* **Whether Wine honours any of it.** The calls are compiled, never run. What Wine does with
  `SetProcessWorkingSetSizeEx` + `QUOTA_LIMITS_HARDWS_MIN_ENABLE` — store the bounds, ignore them, or
  refuse — is exactly what the new line reports, and nothing here measured it. Note what the arm
  already showed: a plain `SetProcessWorkingSetSize` of ~+802 MB preceded the refused 401 MB lock.
* **Whether `VirtualLock`'s refusal is a working-set-quota check at all.** Under Wine it may be a
  per-process locked-page limit, a region check, or an unimplemented path returning a quota error.
* **The retry path itself.** One growth and one retry is compiled and reasoned, not observed: no Wine
  here, no run. Its two lines are the only witness a run will have that it happened.
* **That the hard minimum is honoured on this host.** A hard minimum is a WDDM concept; the guest's
  pages are host pages under Wine, and a host under memory pressure can still reclaim them. A
  successful call is not a proof of residence, only of the quota the guest asked for.
* **That the tests pass.** No Wine test gate here; the gate compiles them, the orchestrator runs them.
  The slack assertion and the four `block_want` assertions are runtime-only.
* **`raise_working_set`'s calls.** No test drives it, by construction: the numbers it passes are
  `working_set_ask`'s and `quota_plan`'s, which are tested; the calls around them are compiled only —
  so a wrong argument type would be caught by the gate and a wrong call would not be caught at all.
* **Whether the 2 GiB ceiling is the right size.** It is a judgement: 1 GiB of lock cap, 64 MiB of
  headroom and the process's own resident set. Nothing here measured at what minimum Windows or Wine
  starts refusing the *set*.

## What a run must read

`working set:` first — one line, before the first `VirtualLock`:

| reads | means | next |
|---|---|---|
| `asked for min 487 MB (max 954 MB), the process reports 487 MB (max 954 MB)` | the raise took and the process kept it | the lock lines after it decide the arm |
| `asked for min 487 MB …, the process reports 20 MB (max 954 MB)` | accepted and **not** stored — the call is a no-op here | the arm is void again, and the line says so |
| `asked for min 487 MB (max 954 MB), the call was refused (…)` | the set itself was refused | the per-block path (clamped) is base-with-a-ceiling; the arm is void, with the error on record |
| `the bounds could not be read (…)` | nothing was asked | as above |
| no line at all with `LARP_AUDIO_LOCK=1` | the switch did not take, or no block was ever locked | not this arm's reading |

Then the lock lines: `audio heap kept in the working set (LARP_AUDIO_LOCK) mb=401` is the heap
resident; the retry line says a refusal was grown past; `VirtualLock of an audio heap block was
refused` again is the arm void with the quota line above it as the new evidence.

**The comparison that keeps an "accepted but refused" reading honest.** This lane's ask is **+467 MB**
above the reported minimum (a 403 MB heap plus 64 MB of headroom); the void arm's per-block ask was
**+802 MB** (twice the 401 MB block), ≈866 MB with its own 64 MiB floor. So if a run shows the raise
accepted, `the process reports` a matching minimum, **and** the 401 MB lock refused anyway, that is
*consistent with* the quota not being the gate — but it is not proof, because the ask this lane makes
is the smaller one. Raise the ask (a bigger headroom, a ceiling with room) before concluding the quota
is innocent; what the line buys first is the number nobody had, and only then the verdict.

**If the heap is resident, what changes and what must not.** `late` (4 per window in `audio-lock-1`)
is the paging hypothesis' own figure: if paging was the cause it falls toward 0; if it does not move,
paging was not what the mixer waited on. The ring's fill at a late take was **23 of 23** — a full ring,
which is the mixer's own absence and not a dry decoder — so that figure **should not** move, and an arm
where it does move has changed something else. The falsifier is the pair: `late` unchanged **and** the
ring still full, with `working set:` showing the bounds were taken — that is the hypothesis dying with
its instrument armed, which is a result, not a void.

The crackle is read by ear against `launcher-defaults-2`'s 43.6 ms median, as the tracker's row for
`audio-lock-1` already frames it.
