# Lane s30-mipsend-smooth — the mip send split instrument and the `LARP_MIP_SEND_MAX` cap (T30-35)

Branch `lane/s30-mipsend-smooth`, worktree `worktrees/s30-mipsend-smooth`, cut at master
`fc90f848`. Task: `run-dirs/fleet/2026-12-18-room-exit-dig.md` — lever 1 of the room-exit
plan: the world-entry mip burst has `mips::take` draining every landed op and
`Host::mips_send` creating 123 host textures lazily and recording 566
`CopyTextureRegion` copies in one submission (`texture_send / mips / send` 6.71 ms peak,
11.9 µs a copy), and the dig's §(f) says the split of that 6.71 ms into
`hosted.texture` creation, the copy loop and the list close/send is not printed. This
lane adds that split first, then route (b) of lever 1 — cap whole changes per
submission behind a new switch — default off until measured.

Nothing was launched: no game run, no Wine, no Windows test binary. `TODO.md`, the work
register, the tracker and `performance.jsonl` are untouched; nothing merged or pushed;
no game data in any file here or in the diff; no title or publisher name in any changed
file. `crates/larp-shader` and `shader_cache.rs` are untouched (no shader-cache key
moves). `systemctl --user list-units 'leotux*' --state=active --no-legend` was empty
before every cargo command below (the nights' reference runs were waited out).

## 1. What changed

### The split of `mips / send` (commit `70943d62`, test first in `dedad0b5`)

Two new parts of `MipsSend` in `submitzones.rs`, in the style of
`small_send / copies`' gather and note:

- `Place::MipsMake`, row `submit: texture_send / mips / send / make` — around
  `hosted.texture(Maker::Drain)` inside `find` (`host.rs:9943`), the lazy host texture
  creation of `crate::texevents::Hosted::texture` (`texevents.rs:574-611`:
  `placed_host_texture`, `GetResourceAllocationInfo`, the `texsend::texture_made`
  counters, the `MADE`/`ALIVE` counters).
- `Place::MipsCopies`, row `submit: texture_send / mips / send / copies` — the
  `CopyTextureRegion` loop of the `Op::Upload` and `Op::Copy` arms after their texture
  is found (`host.rs:9975-10017`): the transitions and `CopyTextureRegion` calls per
  upload and card copy.

Both are in `Place::ALL` after `MipsSend` and before `MipsSlots`, settled by
`Place::part_of` to `Some(Place::MipsSend)`, named in `Place::name` and `of`, and in
the new `MIPS_SEND_PARTS: [Place; 2]` returned by `parts(MipsSend)`. The chain is
`MipsMake`/`MipsCopies` → `MipsSend` → `TextureMips` → `TextureSend`, so each row is
its own figure, is charged to `mips` and `texture_send` too, and `mips / send / other`
is the send's glue: the list opened, closed and sent (`send_ahead`), the buffers
retired, the `texsend` bookkeeping and the final resting-state barriers. The guards are
siblings, not nested: `find` runs its `MipsMake` guard before any `MipsCopies` guard is
opened (the creates are outside the copy guard), so the make time is not inside
`copies` and both chain straight to `MipsSend`. `Op::Shows`'s `find` is also `make`
and has no copies guard.

The test changes (`dedad0b5`):

- `the_mips_send_split_names_make_and_copies_and_the_send_glue` — the two names, both
  `part_of == Some(MipsSend)`, both `whole_root == Some(TextureSend)`, and the stage
  line's arithmetic (send 3.00, make 1.00, copies 1.50, send `/ other` 0.50, `mips`'
  `/ other` 0.50, the send's `/ other` 0.50, total 4.00 once).
- `a_part_of_a_part_is_named_with_its_whole_path` — the two rows, `MIPS_SEND_PARTS.len()
  == 2`, both children of `MipsSend` and carrying `TextureSend`'s whole.
- `every_part_of_a_stage_is_in_that_stages_glue_list` — `parts(MipsSend).len() == 2` and
  `MIPS_SEND_PARTS` are its entries.
- `stage_text_counts_a_stray_part_of_a_part_on_its_own` (updated in `70943d62`) — a
  stray `MipsSend` now names its own `/ other` glue (its parts at 0.00) and not its
  absent parent's.
- `host.rs` `submitting_line_tests::submitting_line_names_the_part_of_mips_send` — the
  stall line names `'submit: texture_send / mips / send / make'` with the send's whole
  and `MipsCopies`' name.

### The smoothing cap: `LARP_MIP_SEND_MAX` (commit `bf9cfe8f`, test first in `1072cfc8`)

Chosen route: **(b) cap whole changes per drain**, not route (a) (create the host
texture on the dstorage worker at `complete`/`exchange`). The switch is
**`LARP_MIP_SEND_MAX=<n>`**: at most `n` whole changes sent in one submission's mip
drain, the rest left in `OPS` in order for the next drain. Default **off** (unset,
empty, `0`, or anything that is not a positive decimal integer) takes every queued op,
exactly as before. A positive `n` is read once, at the first drain, and logs one INFO
line (`mip handles: at most this many whole changes sent a submission
(LARP_MIP_SEND_MAX); the rest wait for the next`).

Why `LARP_MIP_SEND_MAX` over `LARP_MIP_SEND_HOLD`, and why whole changes:

- The unit the dig's granularity names is the change (one texture per change; 123
  textures / 566 copies at the peak, so about 4.6 copies a change). `n` reads directly
  against `texsend`'s `textures/frame`: cap 30 is the dig's suggested quarter of the
  peak (140 copies).
- Every change queues exactly one `Op::Shows` at its exchange (`mips::complete` →
  `exchange`, and `hand_out_loaded`'s `ops.extend(upload); ops.push(Shows)`), and all
  of a change's `Op::Upload`/`Op::Copy` are queued before it. So the prefix ending at
  the Nth `Shows` is the first N whole changes: it never takes an exchange without the
  uploads and card copies ahead of it, never splits a change's order across the
  boundary, and never skips an earlier op.
- `mipcap.rs` is pure `std` and host-testable: `parse(Option<&str>)` (positive decimal
  trimmed, else `None`) and `prefix(len, max, ends_change)` (the index after the max-th
  `ends_change(i)`, or `len` when there are fewer; `max == 0` takes nothing).
- `mips::take` reads the switch (outside `OPS`' lock), takes `OPS`' lock, and either
  drains all or drains that prefix with `drain(..n)`; the remainder stays in `OPS` in
  order. `mips::queue` and `mips::exchange` (`handle_shows` + ops under the same lock)
  still run under `OPS`' lock, so the split is atomic with every exchange and with the
  registry's entry.

Why route (a) was not taken (research in this tree, for the record and the next lane):

- `Hosted::texture` is safe to call off the submit path in the code: it is a
  `OnceLock::get_or_init` (one maker; others wait), `placed_host_texture` →
  `host_texture` → `texheap::texture` uses D3D12MA behind its own locks (`texheap.rs`
  SAFETY comments: allocator made for any thread), the D3D12 device is free-threaded,
  and the same function is already called off the submit path by the layer's texture
  thread (`Maker::Thread`) and the slot path (`Maker::Slot`, `mips.rs:2205`, outside
  the handles' lock). No host lock or submission lock is taken by `Hosted::texture`
  itself. `cardmem::may_grow` reads a lock-protected look and `cardmem::add` is
  atomic; `texheap::allocator` is a `OnceLock`.
- But `mips::complete` runs on the dstorage worker **inside `with_mips`** (the handles'
  lock): `landed` takes it at `mips.rs:1118-1135` to queue the upload and call
  `advance` → `complete` → `exchange`, which then takes `OPS`' lock and calls
  `texevents::handle_shows`. Creating the host texture there would hold the handles'
  lock (which every title mip call — view writers, `reads_pending`, `sent`,
  `slots_showing_batch` — takes) across the device allocation and `GetResourceAllocationInfo`
  at ~54 µs a texture at the peak, serially on the worker; it would have to be
  restructured to create outside the lock before `exchange` (as `detile` already runs
  outside it), with the texture handed back under the lock, and `texsend`'s
  `MADE_ALL` delta (bracketed by `texture_send`, `host.rs:9730` and
  `texsend::submission`) would stop counting worker-created textures in the `texsend`
  line unless that accounting changed too. Route (b) is a smaller change, is
  host-testable, and directly bounds the per-submission cost the dig measured.

Ordering and lifetime invariants checked for route (b):

- **Reads poll / availability.** `reads_pending(handle)` is `changes.iter().any(|c|
  c.open > 0)` (`mips.rs:821-829`): a change's `open` counts storage reads that have
  not landed and been detiled; `landed` decrements it and calls `advance`/`complete`
  on the storage worker, before the storage queue writes the request's status entry
  the title polls (module doc lines 59-68). Deferring a change's `Op` in `OPS` does
  not delay `reads_pending` turning false, and does not delay its `handle_shows`
  registry exchange (also on the worker, under the `OPS` lock). What a deferred
  exchange leaves waiting is the drain's copies.
- **Slots / hold.** Until the drain that takes the `Shows` sends its copies,
  `Hosted::sent` stays 0 (`set_sent`, `texevents::handle_sent` and the slots remade
  only run for `shows` taken by this drain, `host.rs:10046-10103`). A texture whose
  copies no drain has sent waits behind the handle's entry (`texevents::handle_shows`
  `waiting`), and every slot made showing the handle is held on its old texture until
  `copied_before_any_reader` (`texevents::hold`, `Hosted::copied_before_any_reader`:
  `sent != 0 && finished() + 1 >= sent`). So a deferred change shows the old texture
  until the drain that sends it; no list reads an unfilled in-copy-state texture.
- **Loaded handles.** `hand_out_loaded` queues `Op::Upload` + `Op::Shows` together
  under `OPS`' lock (`mips.rs:2056-2086`), so a cap ending at `Shows` never separates
  their upload from their exchange, and `mips::sent`/`level_image`'s `unsent` state
  stays coherent until the drain that takes them.
- **Release before a deferred send.** `release` can free a handle's record and
  `handle_released` removes its registry entry while its `Shows` is still in `OPS`
  (widened by the cap, but the same window exists today between an exchange on the
  worker and the next drain). When the deferred `Shows` is later drained: `find` may
  create its host texture (then it is dropped with the op's `Arc`), `set_sent` is
  harmless, `handle_sent` finds no entry/waiter, and `mips::sent` finds no record and
  returns silently. No stale slot is remade because none shows the handle.
- **Uploads of incomplete changes.** An `Op::Upload` whose change has not completed
  sits in `OPS` ahead of later completed changes' `Shows`; any prefix that reaches a
  later `Shows` includes it. That upload is sent before its `Shows`, which is the
  order it would have had; taking it alone across a boundary is safe.
- **Backlog.** The cap is finite (`n` changes a submission); the burst is finite
  (~123 changes in a second) and drains at `n × submissions/s`, so the queue drains
  rather than growing without bound. A backlog is what the next run's `texsend`
  textures/frame and `mips / send / make`/`/ copies` rows will show.

Switch classification / docs:

- `pipeline/manifest.rs`: `LARP_MIP_SEND_MAX` added to `RUNTIME_ONLY` (storage and
  streaming section, beside `LARP_KEPT_MIPS_MB`) and to `CODE_READS` (sorted, between
  `LARP_MFG_UNLOCKER` and `LARP_MOUSE_CAMERA`), and to the
  `the_environment_leaves_out_runtime_knobs` test list.
- `docs/environment-variables.md`: one row after `LARP_KEPT_MIPS_MB` documenting the
  switch, its default off, the split rows, and the runtime-only classification. No
  bare command-line flag token in the row (the docs CLI-flag gate).

## 2. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `dedad0b5` | `test(larp-gpu): pin the mips send split rows, make and copies (T30-35)` | 2 files, **63 insertions(+)** — `host.rs` +22 (the stall-line test), `submitzones.rs` +41 (the table tests) |
| `70943d62` | `feat(larp-gpu): split mips / send into make and copies rows (T30-35)` | 2 files, **29 insertions(+), 2 deletions(-)** — `host.rs` +6/-1 (the two `part()` guards), `submitzones.rs` +23/-1 (variants, `ALL`/`part_of`/`name`/`of`, `MIPS_SEND_PARTS`, glue table, stray-part test update) |
| `1072cfc8` | `test(larp-gpu): pin the mip send cap's parse and whole-change prefix (T30-35)` | 2 files, **73 insertions(+)** — `lib.rs` +1 (`mod mipcap`), `mipcap.rs` +72 (stubs and 2 tests) |
| `bf9cfe8f` | `feat(larp-gpu): cap mip sends per submission behind LARP_MIP_SEND_MAX (T30-35)` | 4 files, **56 insertions(+), 7 deletions(-)** — `mipcap.rs` +18/-3 (implementations), `mips.rs` +34/-3 (`send_max`, `take` cap, `OnceLock`), `pipeline/manifest.rs` +3/-1 (`RUNTIME_ONLY`, `CODE_READS`, env test list), `docs/environment-variables.md` +1 (the row) |
| this file's commit | `docs(knowledge-base): the record for lane s30-mipsend-smooth (T30-35)` | 1 file, this record |

Note: `70943d62`'s commit message says `RED at deadd0b5`; the test-first commit is
`dedad0b5` (typo in the message, not rewritten — no history rewrites in a lane).

## 3. The RED

`larp-gpu`'s tests are Windows binaries and a lane may not run them; the pure halves
were exercised with the host toolchain in scratch (`~/.hermes/cache/scratch/s30-mipsend-probe/`),
outside the tree:

- **`submitzones.rs` host probe** (`rustc` edition 2024 test harness over the real file
  with `larp_tracy` off, `tracing::info!` stubbed, and the card-times switch, submitter
  id, clock and thread id stubbed — the same shape as the `s30-bufobj` probe). At
  `dedad0b5` (the test-first commit, variants not yet added) it does not compile with
  the predicted RED: **13 errors — `E0599` ×10 and `E0425` ×3** (`MipsMake`,
  `MipsCopies` not found in `Place`; `MIPS_SEND_PARTS` not found). At `70943d62` and at
  head: **37 passed, 0 failed, 0 ignored**.
- **`mipcap.rs` host probe** (same toolchain, `rustc` test harness on the file alone).
  At `1072cfc8` (stubs): **0 passed, 2 failed** — `parse(Some("30"))` returned `None`
  where `Some(30)` was asked, and `prefix(7, 1, ...)` returned `7` where `2` was asked.
  At `bf9cfe8f` and at head: **2 passed, 0 failed**.

The `host.rs` test `submitting_line_names_the_part_of_mips_send` and the `submitzones`
tests are compiled into `larp-gpu`'s Windows test binary, which a lane may not run;
running them (and the manifest guard tests) is owed to the Wine gate.

## 4. Gates

Environment exactly as the common brief (`x86_64-pc-windows-msvc`, `clang-cl-xwin`,
`llvm-lib`, `lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root, with no
`leotux*` unit active before each cargo command:

| gate | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0 at head `bf9cfe8f`: `Finished dev profile ... in 4m 10s` (cold); 0 warnings (`grep -c '^warning'` = 0) |
| same with `--features diagnostics` | exit 0 at head `bf9cfe8f`: `Finished dev profile ... in 30.43s`; 0 warnings (`grep -c '^warning'` = 0) |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0 at head `bf9cfe8f`: `Finished dev profile ... in 51.74s`; 0 warnings (`grep -c '^warning'` = 0) |
| same with `--features diagnostics` | exit 0 at head `bf9cfe8f`: `Finished dev profile ... in 30.13s`; 0 warnings (`grep -c '^warning'` = 0) |
| host `submitzones.rs` probe | 37 passed, 0 failed at `70943d62` and head (RED `dedad0b5`: 13 errors) |
| host `mipcap.rs` probe | 2 passed, 0 failed at `bf9cfe8f` and head (RED `1072cfc8`: 0 passed, 2 failed) |
| docs: `for t in tests/test_*.py; do python3 -I "$t"; done` | 11 files, all OK (`test_check_no_game_data` 8, `test_docs_cli_flags` 4, `test_docs_design_rows` 4, `test_docs_links` 7, `test_docs_list_items` 3, `test_docs_pr_template` 2, `test_docs_repeated_lines` 2, `test_docs_repo_paths` 3, `test_docs_table_ids` 2, `test_docs_table_rows` 2, `test_run_log` 14) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 at head |
| manifest classification check (python over `pipeline/manifest.rs`) | `CODE_READS` 240 names, sorted, repeat-free, contains `LARP_MIP_SEND_MAX` once; `RUNTIME_ONLY` 222 names, contains it once, no duplicates |

**Not verified here (owed to the Wine gate):** all of `larp-gpu`'s Windows unit
tests, including the new `the_mips_send_split_names_make_and_copies_and_the_send_glue`,
the updated `a_part_of_a_part_is_named_with_its_whole_path` /
`every_part_of_a_stage_is_in_that_stages_glue_list` /
`stage_text_counts_a_stray_part_of_a_part_on_its_own`, the new
`submitting_line_names_the_part_of_mips_send`, and the `mipcap` tests as compiled into
the crate; the manifest guard tests `every_switch_the_crates_read_is_classified`,
`the_code_side_list_names_the_known_reads` and `the_environment_leaves_out_runtime_knobs`;
no Windows test binary was run, and no game run was possible, so every timing below is
**owed**.

## 5. What the next run must show (owed to the orchestrator)

Same route and defaults as `dense-levers-2` with `LARP_CARD_TIMES=1 LARP_STALL_S=1`
(same `LARP_KEPT_MIPS_MB=2048`, `LARP_DSTORAGE_WORKERS=4`), plus `LARP_MIP_SEND_MAX=0`
(control) and an arm with a positive cap (suggest `30`, the dig's quarter of the peak;
`16`/`24` are finer):

- **The split first (switch off or on).** The 1 s `submitzones` row should now name
  `submit: texture_send / mips / send / make`, `... / send / copies` and `... / send /
  other` inside the stage line; `texsend`'s `textures/frame` and `copies/frame` stay
  the same quantity (the `MADE_ALL` delta and upload accounting are untouched). If
  `/ make` carries most of the 6.71 ms, the next lever is route (a) (texture creation
  on the dstorage worker); if `/ copies` does, the cap is the lever and the copies are
  linear in the op count; if `/ other` does, the list open/close/send (`send_ahead`)
  is the next place to look.
- **The cap arm (`LARP_MIP_SEND_MAX=30`).** Expect `texsend` textures/frame ≤ 30
  (and copies/frame ≈ 4.6 × that), `texture_send / mips / send` ≤ ~1.7 ms at the peak
  (linear at 11.9 µs a copy), `unsent` ≤ 2 ms and no ≥ 40 ms sample at the same route
  point, with the mip kept curve unchanged and the picture clean. The total burst work
  is conserved and deferred into the 100 %-busy interior; a backlog that does not
  drain (textures/frame stuck at the cap for many seconds, or kept store climbing
  faster than the control) is the falsify branch.
- **Correctness.** No stale/low-resolution mip left by a held-back change: a slot
  showing a handle must hold the old texture until the drain that sends the new one
  (the `texevents` waiting/`hold` path), `reads_pending` and the title's poll must not
  stall (the change still completes on the storage worker), and a release racing a
  deferred send must not leave a slot on a freed texture (the `handle_released` path
  above). Check `LARP_FEED_CHECK` if the run uses it, and the `mips` line
  (`kept`/`dropped`) against the control; the same card budget and route point must be
  compared.

## 6. For the verifier (fresh-context pass)

- **Split rows:** confirm `MipsMake` and `MipsCopies` are siblings under `MipsSend`
  (`part_of`, `MIPS_SEND_PARTS`, `parts(MipsSend)`), that `find`'s make guard is not
  nested inside a `MipsCopies` guard (creation is outside the copy arms' guards, so
  `send / other` does not absorb creation and the chain is monotone), that
  `Op::Shows`'s `find` is `make` only, and that the stage line's arithmetic in
  `the_mips_send_split_names_make_and_copies_and_the_send_glue` and the chain tests
  hold. The `MipsCopies` rows are per op (`Upload`/`Copy` after their `find`); `Shows`
  and the final resting barriers stay in `send`'s glue.
- **Cap correctness:** confirm the `OPS` lock is held across the prefix split and
  `drain(..n)` leaves the remainder in order; that `mipcap::prefix` stops at the Nth
  `Shows` (not after an `Upload` of a later change), `max == 0` takes nothing, `parse`
  leaves unset/empty/`0`/non-numeric off, and `send_max` is read once outside the lock;
  that `mips::exchange` still queues `handle_shows` and its ops under one `OPS` lock.
  Check the lifetime reasoning in §1 against the real code: `Hosted::sent`/
  `handle_sent`/slots only for taken shows, `texevents` waiting/`hold` covering an
  unsent exchange, `reads_pending` independent of the drain, loaded-handle
  `Upload+Shows` indivisible at a Shows boundary, and the release-before-send path
  being harmless. Any hole is the falsify branch for route (b) and points back to (a).
- **Switch/docs:** confirm `LARP_MIP_SEND_MAX` is in `RUNTIME_ONLY` and `CODE_READS`
  (sorted, no repeats) and the env-test list, and its `docs/environment-variables.md`
  row has no bare flag token; the `the_environment_leaves_out_runtime_knobs` list in
  `manifest.rs` was updated with it. `mipcap.rs` is pure `std`; its probe proves parse
  and prefix but not the `mips::take` wiring (no host `Host` without a D3D12 device),
  which is checked by reading the diff and the Wine gate's Windows tests.
- **Open items / owed:** the Windows test binaries and timings above; the commit
  message typo (`deadd0b5` for `dedad0b5`) left as-is per no-history-rewrite; the
  default stays off until a run measures the arm.
