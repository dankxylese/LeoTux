# Lane s7-alias-share — the alias pool's host copies share below 16 GiB under Wine

Branch `lane/s7-alias-share`, worktree `worktrees/s7-alias-share`, cut from master `c0940b50`.
Port of upstream `bd6d34c2` (#6148, "fix(gpu): share the alias pool below 16 GiB under Wine",
superseding #4196), hand-fitted: this tree's `crates/larp-gpu/src/cardmem.rs` has drifted from
upstream's parent in two ways that matter here — its `share_pool` never had upstream's
`is_uma_if_ready` arm (the function does not exist in this crate at all), and it has no
`pack_copies`.

Why this lane, at this card: ours reports 15.15 GB usable and a budget sits under its card's size,
so the 10 GiB line left the alias pool unshared here and a long run had to hand-set
`LARP_ALIAS_SHARE=1`. Under Wine the line becomes 16 GiB, so the rule fires by itself for the first
time on this box. Upstream prices the sharing at ~1.5-2.5 GiB of VRAM less at 1440p and above, and
at 4K (their #4053) it is the difference between fitting and overcommitting; our long runs sat at
13.15 of 15.15 GB.

Nothing was launched, no Windows test binary was run (a lane may not), no game data was read or
written, nothing merged or pushed, and `AGENTS.md`, `TODO.md`, the register and the tracker are
untouched — this record is the text the register's row gets instead.

## The change

| file | what |
|---|---|
| `crates/larp-gpu/src/cardmem.rs` | `SHARE_UNDER_WINE = 16 GiB` beside `SHARE_UNDER = 10 GiB`, and `share_under(wine)` choosing between them; the rule as a pure `share_decision(asked, budget, wine)` answering `ShareDecision { share, source }` with `ShareSource::{Override, Budget { budget, threshold }}`; `share_pool` calls it and logs the answer once at info; `Rule` and `share_by_budget` folded into it, their four tests retired and replaced |
| `docs/environment-variables.md` | the `LARP_ALIAS_SHARE` row's default is "under 10 GiB natively or under 16 GiB under Wine/Proton", and it names the log line a run reads its arm from |
| `docs/troubleshooting-and-crashes.md` | the fringe cause says the same; its heading names the cards the sharing covers |

`share_pool` itself is the same shape as before — the run's word in a `LazyLock`, the answer in a
`OnceLock` ("by the first figures there are, and then for the run"), `figures()` asked only where
the word did not decide — but the once-lock now holds the decision and its line:

```
alias pool: host memory sharing on (card budget 14448 MB, threshold 16384 MB, wine true); LARP_ALIAS_SHARE=1 or 0 sets it
alias pool: host memory sharing off (LARP_ALIAS_SHARE set)
```

The first form is the budget arm and names the threshold in force (so "which host" is readable from
the line, not inferred); the second is the override and names itself. An unset or blank
`LARP_ALIAS_SHARE` still means the automatic rule, and a value that is none of the eight words still
warns and falls back to it (`larp_core::switch::word_in`).

The line is written by the first call to `share_pool`, which is `poolheap::place`'s first alias-pool
resource — before the world's first frames, not at process start.

## Not ported, and why

Upstream's `share_decision` takes an `uma` argument and has a third source, `ShareSource::Uma`; its
`share_pool` asks `crate::host::is_uma_if_ready()` before the budget. This tree has no such function
(`grep -rn is_uma_if_ready crates/` finds nothing), and its `share_pool` never had the arm, so an APU
here is decided by its budget like any card — as it was before this change. Porting the arm would be
a host-side change of its own, not this one; if it lands later it slots in as the middle arm and the
log gains a third case. Likewise `pack_copies`/`copyheaps` (upstream's other reader of `SHARE_UNDER`)
does not exist here, so nothing else moves with the constant.

## The tests, and the measured RED

Four tests in `crates/larp-gpu/src/cardmem.rs`, `mod tests`, all over `share_decision`/`share_under`
— no device, no figures, no environment:

| test | what it pins |
|---|---|
| `alias_pool_shares_below_16_gib_under_wine_and_below_10_gib_natively` | `share_under(true)` is exactly 16 GiB and `share_under(false)` exactly 10 GiB (absolute asserts: a threshold drifted off the documented figure fails whatever the comparisons do); under Wine 10.3 GiB, 12 GiB, `16 GiB - 1`, 15.15 GB (this box's card) and 15.5 GiB share, while exactly 16 GiB and 24 GiB do not; natively 12 GiB and exactly 10 GiB do not, `10 GiB - 1` and 8 GiB do; no figures and no word is `None`, not a share |
| `alias_pool_override_wins_both_ways` | for both hosts and budgets `{None, 0, 8 GiB, 12 GiB, 24 GiB, u64::MAX}`, `Some(true)` shares and `Some(false)` does not — the word before the budget, in both directions |
| `alias_pool_decision_names_what_decided_it` | the source is `Override` for the word (with and without figures) and `Budget { budget, threshold }` with the host's own threshold (12 GiB → threshold 16 GiB under Wine, 10 GiB natively); `None` with neither |
| `alias_share_no_word_leaves_the_budget_to_decide` | unset, blank, `auto` and `maybe` parse to no word and leave the budget deciding in **both** directions (8 GiB shares, 24 GiB under Wine does not), and are `None` without figures |

The four claims the retired tests held are carried, one for one:
`sharing_by_budget_ends_at_ten_gib_and_is_strictly_under_it` → the first test (the 10 GiB boundary
and the absolute figure); `the_runs_word_decides_the_share_whatever_the_card` → the second;
`the_automatic_rule_follows_the_budget_and_says_no_without_figures` → the first and fourth (no
figures is `None`, and the caller's `else { return false }` is the "no"); `auto_is_no_word_and_leaves_the_rule_automatic`
→ the fourth, strengthened to both directions. Net test count in the crate is unchanged: four out,
four in, so the Wine gate's `larp-gpu` total stays at 639.

The RED is `ac551e7b`, the four tests alone — the seam they name does not exist yet, so the lib test
target does not build:

```
error[E0425]: cannot find function `share_decision` in this scope
   --> crates/larp-gpu/src/cardmem.rs:571:9
error[E0425]: cannot find function `share_under` in this scope
   --> crates/larp-gpu/src/cardmem.rs:581:20
error[E0433]: cannot find type `ShareSource` in this scope
   --> crates/larp-gpu/src/cardmem.rs:631:65
error: could not compile `larp-gpu` (lib test) due to 8 previous errors
```

(three of the eight shown; the rest are the same two names at the other four use sites)

`rc=101`, eight errors (four `E0425`, four `E0433`), from the plain `--tests` check below. As with
every Windows-target crate in this tree, that compile failure is the RED a lane can measure: the
assertions themselves have never run on this box.

## Gates

From the worktree root, the brief's xwin environment (`CC_x86_64_pc_windows_msvc` /
`CXX_x86_64_pc_windows_msvc` through `scripts/clang-cl-xwin`, `AR_…=llvm-lib`, lld-link, the three
`LIB` paths), `CARGO_BUILD_JOBS=1 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu`,
`--locked`, no `CARGO_TARGET_DIR`, and no `leotux*` unit or cargo process active before each run:

| gate | tree | result |
|---|---|---|
| `cargo check -p larp-gpu --target x86_64-pc-windows-msvc --tests` | `ac551e7b` (RED) | **rc=101**, 8 errors, lib test target only, 110 s (cold) |
| the same | `f7e90cc0` (the change) | **rc=0**, 0 warnings, 18.68 s |
| the same, no `--tests` | `f7e90cc0` | **rc=0**, 0 warnings, 12.75 s |
| the same, `--features diagnostics --tests` | `f7e90cc0` | **rc=0**, 0 warnings, 28.87 s |
| the same, `--features diagnostics` | `f7e90cc0` | **rc=0**, 0 warnings, 13.55 s |
| the Windows test binary, and any run of these four tests | — | **not run** (a lane may not; see below) |

The docs gates on the committed tree: `tests/test_check_no_game_data.py` `OK`, every
`tests/test_docs_*.py` `OK` (cli flags, design rows, links, list items, pr template, repeated lines,
repo paths, table ids, table rows), `tests/test_run_log.py` `OK`, and
`python3 -I scripts/check_no_game_data.py` rc=0.

`rustfmt --check` is not this file's gate: `rustfmt.toml` says `max_width = 100` and master's own
`cardmem.rs` is written to ~125 columns throughout, so rustfmt wants to rewrap lines this lane never
touched. The added lines follow the file's own width and style.

## Commits

Branch `lane/s7-alias-share` on base `c0940b50`:

| commit | what | `git show --stat` |
|---|---|---|
| `ac551e7b` | `test(gpu/cardmem)`: the four tests alone — the measured RED above | 1 file changed, 91 insertions(+) |
| `f7e90cc0` | `cherry-pick(gpu)`: `SHARE_UNDER_WINE`, `share_under`, `share_decision`/`ShareDecision`/`ShareSource`, `share_pool`'s call site and its one info line; `Rule`, `share_by_budget` and their four tests retired | 1 file changed, 70 insertions(+), 101 deletions(-) |
| `4c7389b8` | `docs(gpu)`: the `LARP_ALIAS_SHARE` row and the fringe cause name the Wine line | 2 files changed, 3 insertions(+), 3 deletions(-) |
| this commit | `docs(knowledge-base)`: this record | 1 file changed |

Provenance, as the brief fixes it:
`cherry-pick(gpu): share the alias pool below 16 GiB under Wine (upstream bd6d34c2, #6148)`.

## What a run must read

1. **The decision's line, once, at info** — `alias pool: host memory sharing on (card budget <n> MB,
   threshold 16384 MB, wine true); LARP_ALIAS_SHARE=1 or 0 sets it`. The arm is the whole point: `on`
   with `threshold 16384 MB` is this change; `off`, or `(LARP_ALIAS_SHARE set)`, is not — and a run
   with `LARP_ALIAS_SHARE=1` still exported would be masked by the override and must not be read as
   this change's arm. It should appear before the world's first frames (first alias-pool resource
   placed), not at process start.
2. **The VRAM peak: ~1.5-2 GiB below the pre-change run** at 1440p and above, same settings, same
   load path. The falsifier is a peak that does not move; a *rise* would be the pool holding more
   than the copies it replaced.
3. **No new residency stalls.** A lower peak with a higher GPU wait is not a win: read
   `LARP_STALL_S=1`'s stage/part waits and the frame's GPU wait against the pre-change run, and the
   budget line's target/use. Upstream's own account is that the sharing *removes* the overcommit;
   the thing to rule out here is the shared pool being moved off the card under pressure.
4. **The pool's own counts hold** — `poolheap`'s debug line (members laid out, placements, refusals)
   and the budget line's `kept textures dropped` / `past it` / `of their own` figures. Sharing
   changes where host copies live, not what is placed: a run whose placement counts move has
   changed something else too.
5. **No stretching artifacts** at water edges in Focus — the fringe cause (#5320, #4307) is what the
   docs' `LARP_ALIAS_SHARE=0` exists for, and those were seen on ≤10 GiB cards where sharing was
   already on. A 15 GiB card sharing is new ground here; `LARP_ALIAS_SHARE=0` is the A/B arm and
   must read `off (LARP_ALIAS_SHARE set)` and reproduce the pre-change peak.

## What this lane could not verify

- **That the four tests pass.** No Windows test binary may be run here. What is measured is that the
  test target does not build before the change (8 errors) and builds after it, with 0 warnings; the
  assertions have never executed. Their first run is the orchestrator's Wine gate.
- **That this card's DXGI local budget is under 16 GiB.** I have the owner's 15.15 GB figure, the
  general fact that a budget is under its card's size, and the tests' `15_150_000_000` and
  `15 GiB + 512 MiB` cases — but reading the budget needs a run, and a run is not mine. If the
  budget were reported at or above 16 GiB the rule would not fire and the line would say `off`, which
  is the first thing to read.
- **That the line lands where the record says.** `share_pool`'s first call site is
  `crates/larp-gpu/src/poolheap.rs` `place`, and nothing here executes that path.
- **That sharing on a 15 GiB card produces no new artifacts.** The fringe workaround exists because
  sharing can show them; extending the sharing to a card size it never covered is untested here.
- **The VRAM saving itself.** ~1.5-2.5 GiB at 1440p+ is upstream's measurement (#6148's message and
  its 4K case, #4053); nothing in this lane measures memory.
- **Fresh-context verification.** Not done from inside the lane; the diff, the RED and these gates
  are what the orchestrator's verifier reads.
