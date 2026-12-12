# Lane up-tail — two upstream commits past our scan: `LARP_ALIAS_SHARE` switch words, and the RADV compute-ring row

Imported onto `master` `dc2787de` in its own worktree (`worktrees/up-tail`, branch `lane/up-tail`).
Upstream `larpcity/larp main` fetched for this lane came down at `2344b09d`, past the two commits the
brief names and past our last scan (`4cca837`). Nothing launched, nothing run; no default, no launcher
file and no `linux.env` touched. Findings: `run-dirs/fleet/up-tail-findings.md`.

| commit | what |
|---|---|
| `3eef4cff` | cherry-pick (`-x`) of `e0697eb` — fix(gpu/cardmem): parse `LARP_ALIAS_SHARE` with switch words and document the alias-share workaround (#5320/#5653). `cardmem.rs` +40/−6, `docs/environment-variables.md` +1, `docs/troubleshooting-and-crashes.md` +4: same shape as upstream. |
| `71632f41` | cherry-pick (`-x`) of `14bd1de` — docs(troubleshooting): RADV compute-ring timeout workaround (#4402/#5657). One row in the Linux/Proton list, +1 (plus one clause, below). |

Both messages keep upstream's text and author, and carry a "Resolved for this tree" paragraph plus
the `(cherry picked from commit …)` line.

## Fidelity

- **`share_pool` was byte-identical to `e0697eb^`**, so the parser hunk — `parse_alias_share_override`
  over `larp_core::switch::word_in`, and the `LazyLock` that calls it with `var_os(..).as_deref()` —
  applied exactly as upstream wrote it. Our delta in that file is elsewhere: `last_figures` gone,
  `may_place` through `reserve_placement`, and `placement_budget_tests` at the end (lane E's and
  `lane/up-cardmem`'s work). **Adapted: nothing in the code.**
- The file's only conflict was its tail: upstream appends `mod tests`, we already end in
  `#[cfg(test)] mod placement_budget_tests`. Both modules kept; upstream's name, body and test are
  verbatim, which is why the commit's `+40/−6` is upstream's own.
- `larp_core::switch::word_in` exists at this head as `fn word_in<'a>(name: &str,
  value: Option<&OsStr>, words: &[&'a str]) -> Option<&'a str>` (`crates/larp-core/src/switch.rs:43`)
  — the call in the commit binds against it unchanged. No shim, no added test.

## The one test carried

`alias_share_override_accepts_switch_words_and_whitespace` (`cardmem.rs`, `mod tests`): six on words,
six off words, five values that must read as auto (`None`, `""`, `"   "`, `auto`, `maybe`). It is
compiled by `cargo check --all-targets -p larp-gpu` for the Windows target (clean, 14.67 s) and not
run there: a Windows test binary under Wine is the orchestrator's. **Run on the host instead**, the
way this tree runs pure items a lane cannot: the function, `word_in`'s body and the test body
verbatim in one `rustc` file (module path and a `tracing::warn` stub the only changes) — 17
assertions, all hold, 6 on / 6 off / 5 auto. The behaviour under it is host-tested in the crate:
`cargo test -p larp-core` 30 passed, `switch::tests::word_*` among them.

## What it means for this box

`~/.config/larp/linux.env` sets `LARP_ALIAS_SHARE=1` on purpose (VRAM under budget; `alias-share-on`
peaked 14,632 MB of ~15,000 over 9h18m). The old reader took only the exact strings `"1"` and `"0"`;
everything else — `true`, `on`, `yes`, `1 ` with a trailing space — was `None`, i.e. auto, and auto on
a 15 GiB card is **off**. A typo therefore disabled the share silently. Now those words read on, and an
unrecognised value warns and names the eight words it accepts. `=1` is unchanged, so the run recipe is
unchanged.

## Docs: what was taken, what was deliberately not

Both cherry-picks conflicted in `docs/troubleshooting-and-crashes.md`, because our copy is upstream's
plus our own rows and predates two later upstream commits that rewrote the same neighbourhood. Both
resolutions are narrow:

- **`+0x2473e88` ("crashes seconds after the first frame") not taken** — it is `4daa5d78`'s row, in
  `e0697eb`'s hunk context only, and not in this tree. It should arrive with `4daa5d78`.
- **the RDNA 4 `RADV_DEBUG=bvh4` line not taken** — `7d19f1fb`'s (#1761/#4369), in `14bd1de`'s hunk
  context only.
- **Fringe section adapted in two places.** Upstream names `launch.ps1` / `user.env`, neither of which
  exists here (`~/.config/larp/linux.env` does, `linux/common.sh:46`), so the workaround names that and
  `linux/run.sh`, like the `LARP_PIPELINE_BLOBS` row above it. And upstream's cause explains only the
  automatic under-10-GiB rule, with a "(≤10 GB Cards)" heading — wrong about *why* the share is on for
  a 7900 XTX with `=1`, and a heading that would wave that reader off. It now covers both, heading
  without the card-size parenthetical.
- **Compute-ring row adapted by one clause**: `linux/run.sh:190` sets
  `VKD3D_CONFIG=pipeline_library_app_cache` when the variable is unset, so the row's "combine with
  existing flags" is spelled out as `VKD3D_CONFIG=pipeline_library_app_cache,memory_allocator_skip_clear`.

Placement: fringe section last among the crash-offset `###`s, after `+0x247af2d`
(`docs/troubleshooting-and-crashes.md:93-95`); compute-ring row third in the Linux/Proton list, after
the RDNA 2 warm-cache and copy-queue rows (`:147`); the `LARP_ALIAS_SHARE` table row in "Mods, AMD
Workarounds, Performance & Diagnostics" (`docs/environment-variables.md:121`), listing exactly the
eight words `word_in` accepts. No duplicate row anywhere, no stale claim left behind.

## Not a default

`VKD3D_CONFIG=memory_allocator_skip_clear` is measured on an **RX 7800 XT** — our GPU class (this box
is a 7900 XTX, `1002:747e`, RDNA 3 on RADV) but not our measurement, and not our failure: our long
runs end on X11/Wine RandR (`BadRRCrtc` at 4h17m on `f3-long-run`), never on `ring comp_1.1.0 timeout`.
The row is an escape hatch beside `LARP_RADV_TRANSFER_QUEUE=1`, and nothing sets it.

## Gates

`the launcher's unit` running units: none, checked before the build and after.

- `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc` — clean.
- `cargo check --locked -p larp-gpu --all-targets --target x86_64-pc-windows-msvc` — clean, 14.67 s
  (compiles the carried test).
- `cargo test --locked -p larp-core` (host) — 30 passed, 0 failed; doc-tests 0 passed.
- `tests/test_docs_*.py` (nine), `tests/test_check_no_game_data.py`, `scripts/check_no_game_data.py`,
  `scripts/tests/test_larp_run.py` — all pass.

## What the verifier found, and the three fix commits

Fresh-context verification returned PASS on code, test and port fidelity, with two findings: one
substantive docs error (the compute-ring clause contradicted its own guard) and one coverage gap
(`share_pool`'s threshold decision had no test). Both are closed on the branch — test commit, then
the small refactor it needed, then docs — and nothing else in the lane moved.

| commit | what it closed |
|---|---|
| `a5a7e16a` | `test(gpu/cardmem)` — the coverage gap: the threshold decision, as a pure predicate. |
| `9e5301ba` | `refactor(gpu/cardmem)` — the word/budget precedence as three cases, tested. |
| `4d3aa334` | `docs` — the compute-ring clause, and "budget" instead of "card" in the two alias-share rows. |

### The threshold had no test

`f.budget < SHARE_UNDER` sat inside a closure in `share_pool`, where no test can name it: a mutant
turning `<` into `<=`, `>` or `>=`, and one moving the threshold off the ten GiB
`docs/environment-variables.md` states, all survived the whole tree. `a5a7e16a` extracts
`fn share_by_budget(budget: u64) -> bool { budget < SHARE_UNDER }` — a pure one-line predicate
`share_pool` now calls — and adds
`sharing_by_budget_ends_at_ten_gib_and_is_strictly_under_it`: exactly `SHARE_UNDER` (no share: the
comparison is strict), `SHARE_UNDER - 1`, `SHARE_UNDER + 1`, `0`, `u64::MAX`, and the const pinned to
the absolute ten GiB. Kills `<` -> `<=` (the exactly case), `<` -> `>` and `<` -> `>=` (the 0 and
`u64::MAX` cases), and 10 -> 9 GiB / 10 -> 11 GiB. The absolute assertion is the one that carries the
const: an in-term boundary written with `SHARE_UNDER` moves with the constant and kills nothing
there.

### The word/budget precedence, as three cases

`9e5301ba` adds `Rule` — `Word(true)`, `Word(false)`, `Budget` — with `Rule::of(Option<bool>)`
giving the rule from the parsed word (`None`: unset, blank, or an unrecognised word) and
`Rule::decide(Option<u64>)` answering it with the figures' budget. `share_pool` keeps its
`LazyLock<Option<bool>>` env read, its `OnceLock<bool>` budget memo and every answer it gave before:
the word returns before `figures()` is asked, the budget memoises in the same OnceLock on the first
figures there are, and no figures still means "no" without freezing the lock. Three tests:

- `the_runs_word_decides_the_share_whatever_the_card`: `1` on a `u64::MAX` budget shares, `0` on `0`
  does not. Kills `of` sending `Some(_)` to `Budget`, and a `decide` that reads the budget first.
- `the_automatic_rule_follows_the_budget_and_says_no_without_figures`: no word and no figures is no.
  Kills `is_some_and` -> `map_or(true, ..)` and `of(None)` -> `Word(false)`.
- `auto_is_no_word_and_leaves_the_rule_automatic`: `auto`, blank and `maybe` are no word and compose
  to `Budget` (which warns, `word_in`). Kills a reader that takes an unknown value as `Some(_)`.

Measured on the host, the way this tree probes pure items a lane cannot run: the four tests with
`word_in` verbatim in one `rustc` file, green as written, and ten mutations — the five above plus
`of` dropping the word, `of(None)` as a word, `decide` reading the budget first, a missing budget
read as a share, an unknown word read as on — each red in the test its comment names.

### What the Wine gate will add

`cargo test -p larp-gpu --lib --target x86_64-pc-windows-msvc` gains four names over master:

- `cardmem::tests::sharing_by_budget_ends_at_ten_gib_and_is_strictly_under_it`
- `cardmem::tests::the_runs_word_decides_the_share_whatever_the_card`
- `cardmem::tests::the_automatic_rule_follows_the_budget_and_says_no_without_figures`
- `cardmem::tests::auto_is_no_word_and_leaves_the_rule_automatic`

With the one test the cherry-pick carried
(`cardmem::tests::alias_share_override_accepts_switch_words_and_whitespace`) the crate total is
expected at **master + 5** — one carried and four new. Count the totals against the same master run,
not against another lane's number, and read `passed` beside `ignored`.

### Docs: the clause that contradicted the guard

- **Compute-ring row (`docs/troubleshooting-and-crashes.md:147`).** The added clause gave
  `VKD3D_CONFIG=pipeline_library_app_cache,memory_allocator_skip_clear` as what the run ends up with,
  with no condition — but `linux/run.sh:187-191` supplies `pipeline_library_app_cache` only while
  `VKD3D_CONFIG` is unset *and* `LARP_PIPELINE_BLOBS` is not `0`/`off`, and the RDNA 2 row two lines
  above recommends exactly `LARP_PIPELINE_BLOBS=0`. A reader taking both documented workarounds was
  told to re-add the flag that guard exists to drop. The export is now the instruction (append it,
  comma-separated, to a `VKD3D_CONFIG` you already have) and both outcomes are named with the guard:
  the `pipeline_library_app_cache` pair with nothing else set, and `memory_allocator_skip_clear`
  alone beside `LARP_PIPELINE_BLOBS=0`, where `linux/run.sh` leaves the variable alone.
- **Fringe row (`:94`) and the table row (`docs/environment-variables.md:121`).** The automatic rule
  reads the budget — the lower of the system's DXGI local budget and `--card-budget`, not the card's
  size — so a large card run with a lowered `--card-budget` shares too; both rows now say budget and
  name the two sources. The table's default cell said "auto", which is none of the eight words: unset
  or blank is the automatic rule, and an unrecognised word warns in `play.log` and falls back to it.

### What stays review-only

`share_pool`'s own wiring — the env read, both statics, the `Rule::of(*ASKED)` call site — has no
test, and mutations of its witness lines survive the tree by construction: a renamed
`"LARP_ALIAS_SHARE"` literal (that line is the environment read itself, so the rename changes which
variable every run reads, not merely a warning), inverting `Rule::Word(share)`'s sign, gating the word
on `figures().is_some()`, and asking `figures()` before the word. They survive only because no test
calls the dispatch — pinning any of them means mutating the process environment and reading a fresh
`LazyLock` in a new process, which no test in this crate does. Each is a one-line, review-visible
argument to the parser; the rule it feeds is tested at every boundary above. Treat the wiring as
review-only, not as covered.

Gates for the three commits (`the launcher's unit` running units: none):

- `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc` — clean, 5.18 s.
- `cargo check --locked -p larp-gpu --all-targets --target x86_64-pc-windows-msvc` — clean, 7.05 s
  (compiles the four tests).
- the same with `--features diagnostics` — clean, 12.87 s; with `--all-targets` too, 14.12 s.
- `tests/test_docs_*.py` (nine), `tests/test_check_no_game_data.py`, `scripts/check_no_game_data.py`
  and `scripts/tests/test_larp_run.py` — all pass.
- No Windows test binary run: the four names above are the orchestrator's gate.

## Next gate

Integration of the five commits (two cherry-picks, three fixes), then the merged master's serial
`larp-gpu` total against master + 5. Pre-existing, not this lane's: `rustfmt --check` on
`cardmem.rs` still reports the lines it already reported (98, 117, 147, 160) — formatting is not a
gate in this tree and upstream's code is left as written.
