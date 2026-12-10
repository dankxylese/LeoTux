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

`gta6-*` running units: none, checked before the build and after.

- `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc` — clean.
- `cargo check --locked -p larp-gpu --all-targets --target x86_64-pc-windows-msvc` — clean, 14.67 s
  (compiles the carried test).
- `cargo test --locked -p larp-core` (host) — 30 passed, 0 failed; doc-tests 0 passed.
- `tests/test_docs_*.py` (nine), `tests/test_check_no_game_data.py`, `scripts/check_no_game_data.py`,
  `scripts/tests/test_larp_run.py` — all pass.

## Next gate

Fresh-context verification of the two commits and this log; then integration. Pre-existing, not this
lane's: `rustfmt --check` on `cardmem.rs` still reports the lines it already reported (98, 117, 147,
160) — formatting is not a gate in this tree and upstream's code is left as written.
