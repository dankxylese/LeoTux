# Lane s23-audio-quota — the working set is raised for the heap, once, before the first lock

Branch `lane/s23-audio-quota`, worktree `worktrees/s23-audio-quota`, cut from master `3138e4eb`.
Brief: the `LARP_AUDIO_LOCK=1` arm of 2026-12-13 is **void**, not negative — `audio heap kept in the
working set (LARP_AUDIO_LOCK) mb=2` then `VirtualLock of an audio heap block was refused
size=420720544` — 2 MB of a ~403 MB APU heap was made resident, so the paging hypothesis was never
tested. The brief: raise the process's minimum working set before locking, bounded and logged,
fail-open; test the decision first, as a pure function.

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
reported minimum. The call's return was discarded, and `VirtualLock` refused anyway. So "nobody raised
the quota" was never true of this arm, and the honest expectation for this lane is not that the
refusal is gone — it is that the arm now says **what it asked for and what the process reports**,
which is the fact that was missing.

## The change

**One raise, before the first lock, sized by the heap.** `lock_audio_pages` now takes the heap's own
bytes — `ApuCreateHeap`'s cached + non-cached sizes, 0 for a heap its first block made, so the block's
own size stands in — and on the first block that wants a lock, once per process (`OnceLock`):

1. `GetProcessWorkingSetSizeEx(GetCurrentProcess(), &min, &max, &flags)` — the bounds and flags, or a
   refusal;
2. `SetProcessWorkingSetSizeEx(GetCurrentProcess(), ask.min, ask.max, QUOTA_LIMITS_HARDWS_MIN_ENABLE)`
   — `QUOTA_LIMITS_HARDWS_MIN_ENABLE` is 1, a **hard** minimum, where the old call set a soft one;
3. `GetProcessWorkingSetSizeEx` again — what the process reports **after** the call, which is what the
   line calls "the process reports".

`ask.min` = the reported minimum + the heap's bytes + `WORKING_SET_HEADROOM` (**64 MiB**), clamped to
`WORKING_SET_CEILING` (**2 GiB**); `ask.max` = the larger of the reported maximum and `ask.min`. No
bound the process already holds is lowered; a reported minimum at or past the ceiling means nothing is
asked. The 1 GiB lock cap is unchanged, the switch is still off by default, and nothing here can fail
a run.

**Why the maximum is not lowered, and not invented.** The maximum is the process's own unless the new
minimum passes it, in which case it is the minimum (a pair with max < min is invalid): `min == max` is
the classic "hold this much resident, trim the rest" shape, and with `HARDWS_MIN_ENABLE` the pages
inside the minimum are the ones that cannot be trimmed — so the heap stays and whatever is above the
minimum is what a pressured system goes for, which it would have gone for anyway. Raising the maximum
above what the process reported would be a second policy this switch has no business setting, and
today's per-block code's `max = min + need` had nothing behind it either.

**The ceilings, stated.** The headroom is 64 MiB; the ask never exceeds the heap's own bytes plus that
headroom above the reported minimum, and never exceeds 2 GiB in total. 2 GiB is chosen so a full 1 GiB
lock + the headroom + the process's own resident set fit under it; the test
`the_working_set_ask_stops_at_its_ceiling` pins it above `AUDIO_LOCK_CAP + WORKING_SET_HEADROOM` and
under 4 GiB, and the headroom at 256 MiB or less.

**Fail-open, exactly as before.** The bounds are read first; if that read fails nothing is written (a
minimum that cannot be seen is not one to lower) and the per-block path runs unchanged. If the set is
refused, the per-block path runs unchanged too — `GetProcessWorkingSetSize` +
`SetProcessWorkingSetSize` by 2 × the block, at least 64 MiB, now clamped by the same 2 GiB — and the
lock's own refusal stays the warning it was. When the raise **takes**, the per-block growth is
skipped: the quota is already the heap's size, and adding 64 MiB a block would only walk it to the
ceiling. The decision is the pure `quota_plan`, which returns `Quota::HeapSized` or `Quota::PerBlock`
from the bounds, the heap's bytes and whether the call was accepted.

**The line a run reads**, one per process, before the first `VirtualLock`:

```
working set: asked for min 487 MB, the process reports 487 MB (max 487 MB); 0 MB of the audio heap locked so far
```

(403 MB heap, a process reporting a 20 MB minimum: 20 + 403 + 64 = 487.) Its other readings:

```
working set: asked for min 487 MB, the call was refused (The parameter is incorrect. (os error 87)), the process reports 64 MB; 0 MB of the audio heap locked so far, and each block grows the quota as before
working set: the bounds could not be read (Invalid handle. (os error 6)), so none were asked for; 0 MB of the audio heap locked so far, and each block grows the quota as before
working set: the process reports min 2048 MB, at or past the 2048 MB ceiling, so nothing was asked; 0 MB of the audio heap locked so far
```

**Cost.** One `OnceLock` read per block after the first; three kernel calls once per process, before
the first lock, while the APU heap's mutex is held (as the previous quota calls were, and so is the
existing `audio heap kept …` line).

## Tests (pure; compiled by the gate, run only by the orchestrator's Wine gate)

| test | what it pins |
|---|---|
| `the_working_set_ask_grows_by_the_heap_and_its_headroom` | 20 MB min + 403 MB heap + 64 MiB headroom → 487 MB; the max is never below the min or the process's own max |
| `the_working_set_ask_stops_at_its_ceiling` | a 3 GiB heap and `usize::MAX` want both stop at 2 GiB; the per-block fallback is clamped by the same ceiling; the ceiling is above the 1 GiB cap + headroom and under 4 GiB |
| `the_working_set_ask_never_lowers_the_bounds` | a 700/900 MB process keeps its max; want 0, a min at the ceiling and a min past it all ask nothing |
| `a_refused_or_unreadable_raise_leaves_the_per_block_growth_in_place` | unreadable bounds → no ask and `PerBlock`; a refused call → `PerBlock` with the ask still reported; at the ceiling → `(PerBlock, None)`; accepted → `HeapSized` |

`the_working_set_ask_stops_at_its_ceiling` is the hinge: the ceiling and the headroom are the only
numbers a run pays for, and both are pinned there.

## Commits

| commit | what |
|---|---|
| `6b1f0809` | `test(audio)`: the four pure tests alone, with the RED below measured before the implementation existed |
| `ecaebdc2` | `feat(audio)`: the one-time raise, the line, the fail-open fallback, the `LARP_AUDIO_LOCK` row in `docs/environment-variables.md`, two over-long test lines wrapped |
| `513351e2` | `docs(knowledge-base)`: the record (it cannot name itself) |
| this commit | `docs(knowledge-base)`: the record's two omissions — why the maximum stands where it is, and what has no test |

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

Thirty-six errors, every one of them a name the implementation commit adds — no test could pass before
it. Measured, not predicted. (The commit's message opens "Five tests are written first and alone";
the count is four. The constant-bound assertions it lists as a fifth bullet live inside
`the_working_set_ask_stops_at_its_ceiling`, and the message is left as written rather than rewritten.)

## Gates — what ran, and what did not

| gate | result |
|---|---|
| `cargo check --locked -p larp-hle --target x86_64-pc-windows-msvc --tests` | **exit 0**, no warnings (`Finished dev profile … in 2.88s`, warm) |
| the same with `--features diagnostics` | **exit 0**, no warnings (`in 20.15s`) |
| a deliberate bad line in the file, through the same gate | `error[E0308]: expected u8, found &str` — the gate does compile this file; reverted before the green run |
| `objdump -p` on both Proton wine builds' `files/lib/wine/x86_64-windows/kernel32.dll` | `GetProcessWorkingSetSizeEx` and `SetProcessWorkingSetSizeEx` are exported by both (proton-cachyos 11.0-20260429 and 11.0-20260703) — the import cannot fail at load |
| `python3 -I tests/test_docs_repo_paths.py` | 3 tests, OK |
| `python3 -I tests/test_docs_links.py` | 7 tests, OK |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `./play.sh --self-test` | **not run** — the launcher is untouched by this lane |
| the Wine test gate (`larp-hle` unit tests) | **not run** (orchestrator's) |
| a run | **not run** — no launch, no game, nothing under run-dirs/ |

`rustfmt --check` reports the tree's pre-existing formatting diffs in this file (it was never
rustfmt-clean); the two hunks this lane added were wrapped to the tree's 100 columns and re-checked.

## What this lane could not verify

* **Whether Wine honours any of it.** The calls are compiled, never run. What Wine does with
  `SetProcessWorkingSetSizeEx` + `QUOTA_LIMITS_HARDWS_MIN_ENABLE` — store the bounds, ignore them, or
  refuse — is exactly what the new line reports, and nothing here measured it. Note what the arm
  already showed: a plain `SetProcessWorkingSetSize` of ~+802 MB preceded the refused 401 MB lock, so
  if Wine stored that soft bound it was not what `VirtualLock` was checking. The new instrumented line
  is what tells the three cases apart.
* **Whether `VirtualLock`'s refusal is a working-set-quota check at all.** Under Wine it may be a
  per-process locked-page limit, a region check, or an unimplemented path returning a quota error. A
  line reading `asked for min 487 MB, the process reports 487 MB` followed by the same refusal says the
  quota is not the gate; a line reading `reports 20 MB` says Wine accepted the call and did nothing.
  Both are findings, and both are readable from the two lines in order.
* **That the hard minimum is honoured on this host.** A hard minimum is a WDDM concept; the guest's
  pages are host pages under Wine, and a host under memory pressure can still reclaim them. So a
  successful call is not a proof of residence, only of the quota the guest asked for.
* **That the tests pass.** No Wine test gate here; the gate compiles them, the orchestrator runs them.
* **`raise_working_set` itself.** It is the three Windows calls and the two log lines; no test drives
  it, by construction. The numbers it passes are `working_set_ask`'s and `quota_plan`'s, which are
  tested; the calls around them are compiled only — so a wrong *argument type* would be caught by the
  gate and a wrong *call* would not be caught by anything here.
* **Whether the 2 GiB ceiling is the right size.** It is a judgement: 1 GiB of lock cap, 64 MiB of
  headroom and the process's own resident set. Nothing here measured at what minimum Windows or Wine
  starts refusing the *set*, which is the other number a bigger ceiling would have to respect.

## What a run must read

`working set:` first — one line, before the first `VirtualLock`:

| reads | means | next |
|---|---|---|
| `asked for min 487 MB, the process reports 487 MB` | the raise took and the process kept it | the lock lines after it decide the arm |
| `asked for min 487 MB, the process reports 20 MB` | accepted and **not** stored — the call is a no-op here | the arm is void again, and the record says why in one line |
| `asked for min 487 MB, the call was refused (…)` | the set itself was refused | the per-block path is today's; the arm is void, with the error on record |
| `the bounds could not be read (…)` | nothing was asked | as above |
| no line at all with `LARP_AUDIO_LOCK=1` | the switch did not take, or no block was ever locked | not this arm's reading |

Then the lock lines: `audio heap kept in the working set (LARP_AUDIO_LOCK) mb=401` is the heap
resident; `VirtualLock of an audio heap block was refused size=420720544` again is the arm void with
the quota line above it as the new evidence.

**If the heap is resident, what changes and what must not.** `late` (4 per window in `audio-lock-1`)
is the paging hypothesis' own figure: if paging was the cause it falls toward 0; if it does not move,
paging was not what the mixer waited on. The ring's fill at a late take was **23 of 23** — a full ring,
which is the mixer's own absence and not a dry decoder — so that figure **should not** move, and an arm
where it does move has changed something else. The falsifier is the pair: `late` unchanged **and** the
ring still full, with `working set:` showing the bounds were taken — that is the hypothesis dying with
its instrument armed, which is a result, not a void.

The crackle is read by ear against `launcher-defaults-2`'s 43.6 ms median, as the tracker's row for
`audio-lock-1` already frames it.
