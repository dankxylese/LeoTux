# Lane scout-larp — nine picks from `larpcity/larp` `65c6dc55..7a30928f`

Branch `scout/larp`, worktree `worktrees/scout-larp`, cut from `9c482dde` (the sixteen-lane batch of
2026-12-13 with s13 reverted). Master has since moved one commit, to `55dfa201` — a documentation commit
that appends two lines to `docs/knowledge-base/performance.jsonl`, so no source differs between the base
and master and the gate below stands for both. The brief: scout the base upstream since the last commit we
read, port what earns a port, and leave the report outside the repository at
`$PROJECT/upstream-checks/2026-12-15-scout-larp.md` (the triage of all 94 commits is there, one row each).

Nothing was launched: no game run, no Wine, no Windows test binary — those are the orchestrator's. No file
under `crates/larp-shader/src/` and not `shader_cache.rs` is touched, so nothing here re-keys the shader
cache. No game data in any file or in the diff. `AGENTS.md`, `docs/knowledge-base/TODO.md`, the work
register and the run tracker are untouched; nothing merged, nothing pushed. No cargo ran while a `leotux*`
unit was active — `systemctl --user list-units 'leotux*' --state=active` said `0 loaded units listed`
before every check below.

## 0. What the range held, in one paragraph

94 commits, no merges, from `65c6dc55` (2026-12-13) to `7a30928f` (2026-12-15). The bulk is not for this
tree: the upstream arms with no code here (upscaler, Safe Mode, `inputrules`, `cullfirst`,
`sessionwatch`, `work_queue`, `hwinfo`), the Intel/NVIDIA vendor arms, and the input-layer features. What
is left is a correctness harvest: D3D12 spec guards, a fed-heap write path that was not told, an alias
copy that could go stale, a Win32 contract answered wrongly, sampler descriptors reaching the driver
unsanitized, an RT build that could write past the range the title gave it, a descriptor lock-order
inversion, and a Wine section-mapping race. This tree does carry the warm manifest, the i18n catalogues,
the settings block, the F10 menu, the overlay and the capture path — the first round of this lane said it
did not, and §2 is that correction.

## 1. The nine commits

| commit | upstream | files | what it fixes |
|---|---|---|---|
| `7f2e56c0` | `f9b22d54`, #6533 | `crates/larp-gpu/src/list.rs` | four D3D12-invalid inputs from the title now fail closed: a copy onto the same resource, `ClearDepthStencilView` with flags 0, an `ExecuteIndirect` record outside its buffer or with a bad stride, a `ResolveQueryData` range that does not fit or is unaligned |
| `03f26e82` | `8e7b1501`, #6653 | `crates/larp-gpu/src/watch.rs`, `crates/larp-gpu/src/heapfeed.rs` | a runtime write (`kernel_write_begins`/`kernel_wrote`) or an in-memory title copy (`writing`'s guard drop) into the fed heap's range now reaches the card's copy of that heap |
| `7cae7adf` | `98b6413d`, #6697 | `crates/larp-gpu/src/host.rs`, `crates/larp-gpu/src/texture.rs` | an alias view refreshes on the source's write generation, so a source written then read by an SRV before the alias copy no longer leaves stale texels |
| `b9fb4f5e` | `1a5c5002`, #6542 | `crates/larp-hle/src/modules/placement.rs` | `SetThreadAffinityMask` answers the thread's live mask, passes `mask == 0` through, and translates a console mask in `Mode::Title` |
| `0b7b4421` | `300595df`, #6531 | `crates/larp-gpu/src/sampler.rs`, `crates/larp-gpu/src/descriptor/host.rs` | console sampler words are sanitised before `CreateSampler` (`NaN`/infinite LOD, bias, border colour, address and comparison enums), and the device's `D3D12_OPTIONS19` point-mip answer picks the anisotropic filter |
| `56031038` | `485281ae`, #6482 | `crates/larp-gpu/src/pipeline/manifest.rs` | `LARP_SHADER_SAVE` leaves the warm manifest's identity: a shader dump request is not a reason to describe every pipeline again |
| `0f2f4ec5` | `29028088`, #6640 | `crates/larp-gpu/src/pipeline/manifest.rs` | `LARP_DESCRIPTOR_STRIPES`, `LARP_COPY_MEMO` and `LARP_OPT_SKIP_UNTOUCHED_LISTS` leave the identity: an A/B flip of a host-runtime knob keeps the manifest |
| `51dc591b` | `729379e1`, #6794 | `crates/larp-gpu/src/pipeline.rs`, `crates/larp-gpu/src/pipeline/manifest.rs`, `crates/larp-hle/src/settings/extra.rs` | the settings menu's start options leave the identity, so changing the panel, the display mode or a haptics row no longer describes every drawn pipeline again; a menu test makes every start variable classified |
| `28ddca03` | `56a02957`, #6539 | `locales/zh-CN.json`, `locales/zh-TW.json` | the Chinese catalogues describe DittoSR, MVFG and the render scale instead of the pre-DittoSR text |

Each is one commit so it can be dropped alone. Each message carries the upstream sha, the PR number, what
the tree had instead, and the run reading that would judge it.

**Where a pick had to be cut down.** Pick 1's `execute_indirect` hunk: this tree reports a `bool` through
`with_state`, upstream a draw `Prepare`, so only the guarded address/counter computation was taken. Pick 2
loses upstream's `#[ignore]`d adapter test and the `host::alone_in_process` visibility change it needs —
the test builds its fed heap with `Shadow::test_fed`, which does not exist here. Pick 3 was re-shaped onto
this tree's `Named` (no `none` field) and `HostList::stated` (upstream's barrier-side writer). Pick 4 loses
`Mode::Ccd`: upstream has that mode, this tree's `Mode` is `Fast | Title | Free`. Pick 5 is upstream's file
almost whole and one call-site line here, because our `descriptor::host::make` takes the same
`View::ConsoleSampler` arm. Pick 8 is extended: the menu here carries six start rows upstream's commit does
not name (`LARP_CONTROLS`, `LARP_PROMPTS`, `LARP_MOUSE_SENS`, `LARP_MOUSE_INVERT_Y`,
`LARP_WHEEL_SCROLL_INVERT`, `LARP_VEHICLE_AUTO_CENTER`), and they are classified with the rest or the test
it carries fails on the first of them.

## 2. The review round, and what it corrected

A fresh-context reviewer read the first four picks and the report. The four ports were calls clean; the
triage's *reasons* were not. Five absence claims were false against this tree, and the verdicts that rested
on them are re-decided in the report:

- **The warm manifest exists** (`crates/larp-gpu/src/pipeline/manifest.rs`, 1,128 lines, live through
  `crates/larp-gpu/src/pipeline/make.rs` and `crates/larp-gpu/src/pipeline/blobs.rs`). That falsified the
  reasons for `485281ae`, `29028088`, `729379e1`, `79b713e0`, `05f696b0` and half of `cf59e510`. Three of
  them earn a port on merit (picks 6-8); `05f696b0` stays out because Safe Mode is absent, which is the
  real reason; `79b713e0` stays "port later" because its world-load cap has RAM tiers this tree does not
  have (our `LARP_KEEP_WORLD_LOAD` is a boolean); `cf59e510` stays "port later" because its
  `LARP_COPY_ENHANCED_BARRIER` switch does not exist here and barrier policy is what s5/s17 measure.
- **The i18n catalogue and the settings block exist** (`crates/larp-core/src/i18n.rs` with `zh-CN`/`zh-TW`,
  `crates/larp-game/src/settings.rs`). `56a02957` earns a port (pick 9): all eleven keys per file held
  exactly upstream's stale text and the features it describes are here. `52e4d429` is re-decided on merit
  as "port later": it applies, but it is a feature (a new composite draw-distance setting) with 306 menu
  lines and a dozen catalogues, not a correctness pick.
- **The overlay and the menu exist** (`crates/larp-gpu/src/overlay.rs`, `crates/larp-hle/src/settings.rs`
  and `crates/larp-hle/src/settings/`). `30b6bc21` is re-decided as "port later": the Cyrillic gap is real
  here (`overlay.rs` draws non-ASCII only through its zh-TW path and `settings/look.rs` still takes a
  `chinese: bool`), but the fix rewrites the menu's typography in 438 lines. `ce26fc00`, `89d6e584` and
  `ed3d0ee6` are "port later" too: they apply and are per-frame/startup perf claims with no measurement
  here, and `89d6e584`'s hunks sit on top of `30b6bc21`.
- **`300595df` was deferred for nothing.** 422 of its 436 lines are `crates/larp-gpu/src/sampler.rs`; its
  one `descriptor/host.rs` line is in `descriptor::host::make`, a function the in-flight lane never edits.
  It is pick 5.
- **`3e8f1ecf`** is a workflow judgement, not an absence: `LARP_CAPTURE` is implemented here
  (`crates/larp-gpu/src/capture.rs`), and this tree does not use full-size captures as evidence.

Also corrected in the report: the placement pick carries **four** tests, not three, and
`current_thread_mask_reports_live_non_zero_affinity_and_rejects_null` (`crates/larp-hle/src/modules/placement.rs`)
asks the live host thread through `GetThreadGroupAffinity`, so the Wine surface is larger than the first
draft said; the in-flight lane holds **five** files, not two — `crates/larp-gpu/src/descriptor/host.rs`,
`crates/larp-gpu/src/host.rs`, `crates/larp-shader/src/emit/lower.rs`,
`crates/larp-shader/src/emit/mod.rs` and `crates/larp-shader/src/emit/shader.rs` — and `host.rs` is shared
with pick 3 with no hunk overlap; `7ad8040b` also lands in `crates/larp-gpu/src/draw.rs` and
`crates/larp-gpu/src/slotfree.rs`.

## 3. The gates

| gate | command | result |
|---|---|---|
| check, default features | `cargo check --locked -p larp-gpu -p larp-hle -p larp --target x86_64-pc-windows-msvc --tests` | `Finished dev profile in 7.49s`, `EXIT=0`, `0` warnings |
| check, diagnostics | the same with `--features diagnostics` | `Finished dev profile in 10.16s`, `EXIT=0`, `0` warnings |
| no game data | `python3 -I scripts/check_no_game_data.py` | exit `0` |
| the docs and harness tests | `for t in tests/test_*.py; do python3 -I "$t"; done` | 11 files, all `OK` |

The check ran with `CARGO_BUILD_JOBS=2 nice -n 19` under the pinned toolchain
(`rustup run 1.98.1-x86_64-unknown-linux-gnu`) and the environment `AGENTS.md` gives (cargo-xwin's `LIB`,
`scripts/clang-cl-xwin` for `CC`/`CXX`, `llvm-lib`, `lld-link`). Both crates and the `larp` binary were
selected, so the app's own test targets compiled too. The logs are in
`run-dirs/review-gates/scout-larp/arm-default.log` and `arm-diagnostics.log`. Both arms were re-run at this
record's own head, where nothing recompiled: `EXIT=0`, `0` warnings, `0.06s` and `0.03s` — the figures in
the table are the runs that compiled the source.

### 3.1 What the two arms are worth

The diagnostics arm compiles the code the `diagnostics` feature gates, which is most of the crash-dump and
per-op paths. Both arms green means the nine picks compile in the shape the gate builds, not that they
behave: no test of theirs has run (§4).

## 4. What could not be verified

- **No test has executed.** The unit tests these picks carry (`spec_guard_tests` in `list.rs`,
  `alias_copy_state_tests` in `host.rs`, the four `SetThreadAffinityMask` tests, the eight sampler tests —
  one of which creates a D3D12 device and skips loudly without one — and pick 8's two) compile; they run at
  the Wine gate, which is the orchestrator's. New tests by crate: `larp-gpu` +16, `larp-hle` +5. Picks 6
  and 7 extend the manifest's existing identity test rather than adding one, and picks 2 and 9 carry none.
- **Pick 2 has no test at all here**, for the reason in §1: the change is one call and two doc lines,
  verified by reading the two call sites (`kernel_wrote`, and `writing`'s guard drop, both through
  `write_told`) and the callee (`heapfeed::layer_wrote`'s range test).
- **Pick 5's device test is the only one that needs a D3D12 device.** It prints a skip line and returns
  when the prefix has none, which is a pass; under the vkd3d-proton prefix it runs. The other seven are
  pure conversions.
- **No run was made.** Every "what a run would read" in the report is a prediction. None of the nine is a
  performance claim.
- **No fresh-context review of picks 5-9.** The first four have one; the five this round adds do not.

## 5. What was deliberately not taken

Three commits land in the files the in-flight s13 lane holds, and one of them is the best of the rest:

| commit | subject | file |
|---|---|---|
| `7ad8040b` | hold freed buffer-view host slots until they return to the title's pool | `crates/larp-gpu/src/descriptor/host.rs`, `crates/larp-gpu/src/descriptor.rs`, `crates/larp-gpu/src/draw.rs`, `crates/larp-gpu/src/slotfree.rs` |
| `3bc997b1` | a table word's raw-view shift from `t253`, not its packed bits | `crates/larp-shader/src/emit/lower.rs` |
| `61331723` | batch phi retries during lowering | `crates/larp-shader/src/emit/lower.rs` |

The first is the one to queue first once that lane lands. The other 85 commits' dispositions — 34 "port
later" with reasons, 12 read-only ideas, 36 "not for us" with why — are the report's table, not this
record's.

Three that are worth naming here because they are the next lane's candidates rather than mine:
`668486fa` (an RT build writing past the range the title gave it: a corruption class), `ccecf9de` (under
Wine, a view of a section being mapped can be read as zeros or lose a write — it needs a Wine detector this
tree lacks), and `3384f9f0` (a descriptor lock-order inversion that applies cleanly, which means this tree
has it).

**One structural finding, not a commit.** This tree's `pager.rs` and `texheap.rs` are older vintages than
upstream's, so four upstream pager/texheap fixes (`308ebaca`, `252bb4ff`, `5bbbfdb6`, `47207067`) read as
"port later" only because the code they patch is not here yet. If either file is brought forward, they
become one coherent pick. The same is now true of the manifest: `79b713e0`'s ten live exemptions would be
one small commit if a manifest pass is ever scheduled.

## 6. Where the next scout starts

`$PROJECT/NOTES.md`'s last-scouted table should move its `larp` row from `65c6dc55` to `7a30928f`
(2026-12-15); the next range is then **`7a30928f..origin/main`**. Both that table and the tracker's
*Upstream watch* row are outside this lane's write scope, so the report is the record until the
orchestrator updates them.