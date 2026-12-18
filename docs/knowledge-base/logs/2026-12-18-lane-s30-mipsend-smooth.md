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

> **2026-12-18: the cap was removed after its first real run (`dense-mipcap-1`).**
> §8 below diagnoses the visible regressions that run produced, records the
> removal commits (`2aa62ff5`, `ead58fe7`) that delete `LARP_MIP_SEND_MAX`,
> `mipcap.rs` and `miphold.rs` (and their manifest/docs rows), and keeps the
> `/ make` and `/ copies` split rows and the unsent-entry waits in `texevents`.
> §§1–7 are the lane's earlier history; wherever they describe
> `LARP_MIP_SEND_MAX` as a shipped or A/B-able switch, §8 supersedes them.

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
- `mipcap.rs` is pure `std` and host-testable: `parse(Option<&str>)` (positive
  decimal ASCII digits only, trimmed, a leading `+` rejected, else `None`),
  `prefix(len, max, ends_change)` (the index after the max-th `ends_change(i)`,
  or `len` when there are fewer; `max == 0` takes nothing), and
  `take_len(len, max, loaded, ends_change)` (all `len` when the queue holds a
  loaded handle's change, else `prefix`; the verifier's loaded-handle fix).
- `mips::take` reads the switch (outside `OPS`' lock), takes `OPS`' lock, and
  takes all, or `take_len`'s prefix with `drain(..n)`; the remainder stays in
  `OPS` in order. A loaded change (`Op::Shows { loaded: true, .. }`, set by
  `hand_out_loaded`) makes `take_len` take the whole queue, so the cap never
  holds back a loaded `Upload`+`Shows` (its texture is handed out by
  `object_asked` before any drain). `mips::queue` and `mips::exchange`
  (`handle_shows` + ops under the same lock) still run under `OPS`' lock, so
  the split is atomic with every exchange and with the registry's entry.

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
- **Slots / hold.** Until the drain that takes a change's `Shows` sends its copies,
  `Hosted::sent` is 0 (`set_sent` only runs for shows this drain takes,
  `host.rs:10051-10057`). `texevents::handle_shows` puts a texture with `sent == 0`
  into the handle's `waiting` list **whether or not the handle has an earlier entry**
  (`miphold::exchange_waits`: `sent == 0`), so a first change never becomes the
  handle's entry at exchange. Makings find the creation-null record
  (`Miss::Creation`) for a first change, or the old entry for a later one, and
  `hold` keeps slots on the old/none texture until `copied_before_any_reader`
  (`texevents::hold`, `Hosted::copied_before_any_reader`: `sent != 0 &&
  finished() + 1 >= sent`). An entry exists only after `texevents::handle_sent`
  ran from a drain that took the `Op::Shows` and had set `sent` for that
  submission, whose copy is ahead of every list sent after the write —
  including a slot showing another texture (`SHOWED_OTHER`), made at once only
  from such an entry. `handle_sent` inserts the first entry when the handle has
  none (before the fix it required one); `texevents::release` removes `waiting`
  entries in the released range too, letting go of their `Hosted` holds
  (`remove_entry` calls `hosted.leave()`).
- **Loaded handles.** `hand_out_loaded` queues `Op::Upload` + `Op::Shows`
  (`loaded: true`) together under `OPS`' lock (`mips.rs:2056-2086`); `object_asked`
  hands out the loaded texture in `for_loaded`'s rest state with no
  `sent`/`ready` check (`mips.rs:2221-2224`), relying on the next submission's
  `mips_send` folding its upload ahead of the lists that name it. `mipcap::take_len`
  therefore takes the whole queue when any loaded change waits in it, so the cap
  never defers a loaded `Upload`+`Shows` and that pre-cap guarantee holds. A
  submission with a loaded change in its queue is not bounded by the cap (loaded
  placements are the world-load path, not the streaming burst); `mips::sent` and
  `level_image`'s `unsent` state stay coherent too.
- **Release before a deferred send.** `texevents::release` drops entries in the
  released range and now also `waiting` entries there (their `Hosted` hold
  released), so a first change whose handle is released before its drain leaves
  no waiter behind. If its deferred `Op::Shows` is later drained: `find` may
  create its host texture (then it is dropped with the op's `Arc`), `set_sent` is
  harmless, `handle_sent` finds no waiter, and `mips::sent` finds no record and
  returns silently. No stale slot is remade because none shows the handle.
- **Uploads of incomplete changes.** An `Op::Upload` whose change has not completed
  sits in `OPS` ahead of later completed changes' `Shows`; any prefix that reaches a
  later `Shows` includes it. That upload is sent before its `Shows`, which is the
  order it would have had; taking it alone across a boundary is safe.
- **Backlog.** The cap bounds one drain at `n` changes, but the queue drains only
  when capacity `n × submissions/s` exceeds arrival. The entry burst is finite
  (~123 changes in a second; cap 30 with ~9 submissions/s drains it), but interior
  streaming has run 0.4–14.4 textures/frame at 9.5 submissions/frame
  (`dense-levers-2`), so `n = 1` is below the arrival at those averages (capacity
  ~9.5 < 14.4) and can accumulate and hold upload buffers in `OPS` (`Op::Upload`
  holds its buffer until sent), growing memory and deferring changes further;
  `n = 2` (~19 > 14.4) stays above it. Pick `n` with headroom and watch
  `texsend` textures/frame and the `/ make`/`/ copies` rows.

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
| `bf9cfe8f` | `feat(larp-gpu)`: cap mip sends per submission behind LARP_MIP_SEND_MAX (T30-35) | 4 files, **56 insertions(+), 7 deletions(-)** — `mipcap.rs` +18/-3 (implementations), `mips.rs` +34/-3 (`send_max`, `take` cap, `OnceLock`), `pipeline/manifest.rs` +3/-1 (`RUNTIME_ONLY`, `CODE_READS`, env test list), `docs/environment-variables.md` +1 (the row) |
| `e5a4191d` | `docs(knowledge-base)`: the record for lane s30-mipsend-smooth (T30-35) | 1 file, **297 insertions(+)** — this record's first version |
| `84c9e7a6` | `test(larp-gpu)`: pin the unsent-entry wait and the loaded-change force-drain (T30-35) | 3 files, **59 insertions(+)** — `lib.rs` +1 (`mod miphold`), `mipcap.rs` +20 (`take_len` stub, `+5` assertion, loaded test), `miphold.rs` +38 (module and test) |
| `f23b04e6` | `fix(larp-gpu)`: hold unsent handle entries back, force-drain loaded changes (T30-35) | 7 files, **75 insertions(+), 46 deletions(-)** — `host.rs` +1/-1 (`Shows { .. }`), `mipcap.rs` +13/-7 (`parse` ASCII digits, `take_len`), `miphold.rs` +1/-2 (`exchange_waits`), `mips.rs` +12/-6 (`Op::Shows::loaded`, take force-drain), `submitzones.rs` +2/-2 (stray-part test doc), `texevents.rs` +45/-27 (wait with no entry, `handle_sent` inserts first entry, `release` drops waiters), `docs/environment-variables.md` +1/-1 (loaded force-drain, first-change wait, backlog note) |
| `this file's commit` (`512b2e69`) | `docs(knowledge-base)`: update the record for the verifier's finding (T30-35) | 1 file, **137 insertions(+), 42 deletions(-)** — this record |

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
  At `bf9cfe8f`: **2 passed, 0 failed**. At `84c9e7a6` (the verifier fix's test-first
  commit, `take_len` stub and `+5` assertion): **1 passed, 2 failed** — `parse` still
  needed the `+5` rejection and `take_len(7, 1, true, ...)` returned `2` where `7` was
  asked (the loaded-change force-drain). At `f23b04e6` and at head: **3 passed, 0
  failed**.
- **`miphold.rs` host probe** (same toolchain, file alone). At `84c9e7a6` (stub):
  **0 passed, 1 failed** (`exchange_waits(0)` returned `false` where `true` was asked).
  At `f23b04e6` and at head: **1 passed, 0 failed**.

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
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0 at first head `bf9cfe8f`: `Finished dev profile ... in 4m 10s` (cold); rerun at fix head `f23b04e6`: `in 4.44s`; 0 warnings (`grep -c '^warning'` = 0) |
| same with `--features diagnostics` | exit 0 at `bf9cfe8f`: `in 30.43s`; rerun at `f23b04e6`: `in 4.97s`; 0 warnings (`grep -c '^warning'` = 0) |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0 at `bf9cfe8f`: `in 51.74s`; rerun at `f23b04e6`: `in 5.88s`; 0 warnings (`grep -c '^warning'` = 0) |
| same with `--features diagnostics` | exit 0 at `bf9cfe8f`: `in 30.13s`; rerun at `f23b04e6`: `in 8.12s`; 0 warnings (`grep -c '^warning'` = 0) |
| host `submitzones.rs` probe | 37 passed, 0 failed at `70943d62` and head (RED `dedad0b5`: 13 errors) |
| host `mipcap.rs` probe | 3 passed, 0 failed at `f23b04e6` and head (RED `1072cfc8`: 0/2; RED `84c9e7a6`: 1/2) |
| host `miphold.rs` probe | 1 passed, 0 failed at `f23b04e6` and head (RED `84c9e7a6`: 0/1) |
| docs: `for t in tests/test_*.py; do python3 -I "$t"; done` | 11 files, all OK (`test_check_no_game_data` 8, `test_docs_cli_flags` 4, `test_docs_design_rows` 4, `test_docs_links` 7, `test_docs_list_items` 3, `test_docs_pr_template` 2, `test_docs_repeated_lines` 2, `test_docs_repo_paths` 3, `test_docs_table_ids` 2, `test_docs_table_rows` 2, `test_run_log` 14) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 at head |
| manifest classification check (python over `pipeline/manifest.rs`) | at the removal head `CODE_READS` 240 names (sorted, repeat-free) and `RUNTIME_ONLY` 222 (no duplicates), `LARP_MIP_SEND_MAX` absent from both (before the removal, at `e1a34d11`, the lists were 241 / 223 and contained it once) |

**Not verified here (owed to the Wine gate):** all of `larp-gpu`'s Windows unit
tests, including the new `the_mips_send_split_names_make_and_copies_and_the_send_glue`,
the updated `a_part_of_a_part_is_named_with_its_whole_path` /
`every_part_of_a_stage_is_in_that_stages_glue_list` /
`stage_text_counts_a_stray_part_of_a_part_on_its_own`, the new
`submitting_line_names_the_part_of_mips_send`, and the `mipcap`/`miphold` tests as
compiled into the crate; the manifest guard tests `every_switch_the_crates_read_is_classified`,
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
  `manifest.rs` was updated with it. `mipcap.rs` and `miphold.rs` are pure `std`; their
  probes prove parse, prefix, `take_len` and `exchange_waits` but not the `mips::take`
  wiring, the `handle_shows`/`handle_sent` registry flow or the loaded force-drain in
  `Op::Shows` (no host `Host` without a D3D12 device), which are checked by reading the
  diff and the Wine gate's Windows tests.
- **Open items / owed:** the Windows test binaries and timings above; the commit
  message typo (`deadd0b5` for `dedad0b5`) left as-is per no-history-rewrite; the
  default stays off until a run measures the arm.

## 7. Verifier finding and fix (commit `f23b04e6`, test first in `84c9e7a6`)

The fresh-context verifier returned FAIL on the first head (`e5a4191d`) with one
substantive finding: a held-back change could expose an unsent texture to the title
before its copies were queued. The "old texture stays until the drain" guarantee only
held when the handle already had a registry entry.

1. **First change of a handle.** `handle_shows` used
   `waits = sent == 0 && entries.contains_key(&handle)`, so a first change (or one whose
   entry had been removed) inserted its unsent texture as the entry at once. A slot made
   at once (`SHOWED_OTHER`, `hold`'s `keep` only covers `SHOWED_IN_PLACE | SHOWED_MOVED
   | SHOWED_NOTHING`) then named that unfilled, never-drained texture; its justification
   ("every list sent after the write is ordered after the copy") relied on the drain
   taking the `Shows` in the same submission, which the cap can defer. **Fix:**
   `handle_shows` waits whenever `sent == 0`, with or without an earlier entry
   (`miphold::exchange_waits`), and `handle_sent` inserts the first entry when the
   handle has none (it previously bailed out and released the entry's hold). A first
   change's makings now see `Miss::Creation` (the creation-null record) until the drain
   that takes its `Shows` makes it the entry. `texevents::release` also removes
   `waiting` entries in the released range, so a first change released before its drain
   leaves no waiter (its `Hosted` hold is let go there).
2. **Loaded handles.** `hand_out_loaded` set `record.shown` and queued `Upload`+`Shows`
   before any drain, and `object_asked` returns `AtHandle::Loaded(texture, hosted.rest())`
   with no `sent`/`ready` check; if the cap deferred that `Shows`, the title's lists
   read the unfilled texture in the legal shader-read state (`level_image` has a CPU
   `unsent` fallback, `object_asked` has none). **Fix:** `Op::Shows` carries `loaded`
   (true in `hand_out_loaded`, false in `exchange`); `mipcap::take_len` returns the whole
   queue when a loaded change waits in it, so the cap never holds back a loaded
   `Upload`+`Shows` and the pre-cap "next submission drains its upload ahead of the
   lists that name it" guarantee holds. A submission with a loaded change in its queue
   is not bounded by the cap (loaded placements are the world-load path).
3. **Record claims corrected** in §1 above (slots/hold, loaded handles, release, backlog)
   — the first version overstated the invariant for first-change handles and omitted
   that loaded hand-out is not gated on `sent`.

Notes addressed:

- **(a) `+5`.** `mipcap::parse` now requires ASCII digits only (after trimming), so a
  leading `+` is off as the docs row says; the test adds `+5` to the off cases.
- **(b) Backlog.** §1's backlog bullet and the docs row now state that the cap only
  drains the queue when `n × submissions/s` exceeds arrival; interior streaming has run
  0.4–14.4 textures/frame at 9.5 submissions/frame, so `n = 1` can accumulate and hold
  upload buffers in `OPS` (`n = 2` stays above it) — pick `n` with headroom.
- **(c) Stray-part test doc.** `stage_text_counts_a_stray_part_of_a_part_on_its_own`'s
  doc comment now says the stray part's own `/ other` glue is named (its parts at 0.00)
  and its absent parent's is not.

Re-verification: the two new pure probes are `miphold.rs` (1 test) and the extended
`mipcap.rs` (3 tests), both green at `f23b04e6`; the submitzones probe stays at 37
passed; both cargo arms and both diagnostics arms of `larp` and `larp-gpu` exited 0
with 0 warnings at `f23b04e6`; docs tests and `check_no_game_data` were re-run on the
tracked tree at this update. The re-verifier should check: `handle_shows` waits for
`sent == 0` unconditionally, `handle_sent` inserts a first entry and `release` clears
waiting-only addresses; `Op::Shows::loaded` is set only by `hand_out_loaded` and
`take_len` takes the whole queue (so `object_asked` cannot be exposed); the two
corrected §1 bullets; and the parse rejection of `+5`. Windows test binaries and
timings remain owed to the Wine gate, as above.

## 8. The first real run (`dense-mipcap-1`): the cap is visibly wrong and removed

### What the run read

`dense-mipcap-1` (attempt-1 kept, not recorded; binary `ed522057…` = master
`17c4edf2`, launcher defaults with `LARP_MIP_SEND_MAX=2 LARP_PASS_NAME=1
LARP_CARD_TIMES=1`) was stopped and voided at ~03:53 after the owner reported,
within minutes at the world entry/room-exit route and then the dense spot,
regressions absent with the switch off on the same binary/route
(`dense-inplace-1`, moments earlier, clean at 30–31 fps):

- all cars dirt everywhere;
- some roofs and flashing textures;
- every car headlight and front fender texture missing;
- the road rendered its texture in front of the owner while driving fast
  (the texture update lagging the geometry).

The cap engaged (`mip handles: at most this many whole changes sent a
submission (LARP_MIP_SEND_MAX); the rest wait for the next max_changes=2` at
log line 78). The split rows worked: the max stage line in that log (the
per-frame window over 26 frames, to frame 5082, log line 3431) reads
`submit: texture_send / mips / send 3.60 ms` = `/ make 0.99 ms` + `/ copies
2.11 ms` + `/ other 0.51 ms` (vs the 6.71 ms send peak in the room-exit dig
with the switch off). The mip store reached 2,044 of 2,048 MiB later in the
run (frame 10,422, log line 6,073, 03:53:19; it was 1,339 MiB in the
frame-5082 window). The make share is under a third of the send, the copies
nearly three fifths.

### Diagnosis: what the code does with a deferred `Op::Shows`

At the merged head the cap lived in `mips::take` (`mips.rs:550-588` there):
it drained only a prefix of `OPS` ending at the Nth `Op::Shows`, leaving the
rest in `OPS` for later submissions. Each change ends at exactly one
`Op::Shows` (`mips::exchange`, `mips.rs:1545-1551`: `handle_shows` and the
ops queued under `OPS`' lock). A deferred change has its uploads and copies
(`Op::Upload`/`Op::Copy`) in `OPS` too, so they are not in the submission's
card list: `Host::mips_send` takes only the drained `ops` (`host.rs:9950`,
`9998` loop, barriers `10052-10060`), and only `shows` it took get `set_sent`
and `handle_sent` (`host.rs:10073-10078`) and have their slots remade
(`host.rs:10125-10130`).

Meanwhile the change completed on the storage worker and the title's poll
sees its reads done (module doc, `mips.rs:66-68`; `reads_pending` is only
`changes.iter().any(|c| c.open > 0)`, `mips.rs:821-825`). What the title's
views resolve to while the `Shows` waits:

- **No prior entry (first change, or after an entry left).**
  `handle_shows` waits because `sent == 0` (`texevents.rs:2525-2544`), so no
  entry exists at the handle. `find` returns `Miss::Creation` with the
  creation-null record (`texevents.rs:1613`), and `make_event_found` makes
  the slot a null view (`descriptor/host.rs:3782-3798`, returning `None`; the
  null is counted as `CREATION` under diagnostics). `hold` sees
  `SHOWED_NOTHING`, its `exposure(&new)` is `Some` while `sent == 0`
  (`texevents.rs:1822-1824`, `662-664`), and `keep` holds the slot on nothing
  (`texevents.rs:2049-2050`, held insert `2086-2110`).
- **An earlier entry exists (later change, the usual streaming case).**
  `handle_shows` puts the new entry in `waiting` (`texevents.rs:2544`); the
  old entry stays in `entries`. `find` returns the old `Hosted`
  (`texevents.rs:1610-1611`) and clamps the view's level range to what the
  old texture holds (`from_level`, `texevents.rs:1616-1623`). `hold` judges
  the slot against the old entry: `SHOWED_IN_PLACE`/`SHOWED_MOVED` (or
  `SHOWED_NOTHING`) with `exposure` true is kept on the old texture until
  `copied_before_any_reader` (`texevents.rs:653-664`, `2049-2050`, held
  state `2086-2110`). The old texture's copies were ahead of earlier lists,
  but they are the **old content**; the new change's copies and barrier
  exist nowhere on the GPU until a later drain takes its ops.

So the cap does not merely add CPU time: it makes the title's already-visible
content wrong for the deferral window (tens of submissions at the world
entry, and potentially growing when arrival exceeds `n × submissions/s`).
The verifier's loaded-handle force-drain existed only for loaded hand-outs;
these artifacts are mip-handle streaming changes, where the cap deferred
every change.

### Symptom to path

1. **All cars have dirt everywhere.** Later changes on vehicle material
   handles are deferred: `handle_shows` waits (`texevents.rs:2529-2544`),
   `find` keeps returning the previous entry (`1610-1611`) with its levels
   clamped (`1616-1623`), and `hold` keeps the slot on that old texture
   (`2049-2050`, `2086-2110`) until a drain sends the change. The store was
   full (2,044/2,048 MiB), so the old entry is the previous/coarse content
   for the handle (the dirt/old level set) while the title's new draw state
   already names the new change; every car shows the held old texture.
2. **Some roofs and flashing textures.** A handle with several queued
   changes has several entries in `waiting` (`texevents.rs:2544`); each drain
   `handle_sent` promotes one entry (`2571-2597`) and `Host::mips_send` calls
   `set_sent`, `handle_sent` and remakes the slots (`host.rs:10073-10078`,
   `10125-10130`) while `hold` keeps the slot on the old texture until
   `copied_before_any_reader` (`texevents.rs:662-664`, `2049-2050`) and then
   releases it for the next change to hold again. The slot alternates
   between held-old and promoted-new content across drains/frames, and
   `find`/`from_level` shifts the mip range between the old and new entries
   (`1616-1623`), so roofs and other multi-change handles flash.
3. **Every car headlight and front fender texture missing.** Those are first
   changes (new handles whose `Shows` is deferred): `handle_shows` waits with
   no entry (`texevents.rs:2529-2544`), `find` returns `Miss::Creation`
   (`1613`), and `make_event_found` writes a null view (`descriptor/host.rs:
   3789-3798`) while `hold` holds a `SHOWED_NOTHING` slot on nothing
   (`texevents.rs:2049-2050`, `2086-2110`). Until the drain that takes the
   `Shows` inserts the entry in `handle_sent` (`texevents.rs:2586-2595`) and
   remakes the slot, the title samples no texture at those slots: the
   headlight and fender textures are missing.
4. **Road texture in front of the owner while driving fast (update lagging
   geometry).** A road texture's later change is deferred; its
   `CopyTextureRegion` copies and barriers are not recorded in any submission
   list until its `Op::Upload`/`/Copy`/`/Shows` are drained
   (`host.rs:9998-10060`), and while it waits the draw resolves the old
   entry and old levels (`texevents.rs:1610-1611`, `1616-1623`) held on the
   old texture (`2049-2050`). The title does not wait (`reads_pending` is
   false, `mips.rs:821-825`; completion precedes its poll, module doc
   `mips.rs:66-68`), so geometry and UVs advance with the new road chunks
   while the sampled texture is still the old one from the previous
   submission(s), several frames behind at driving speed.

### Decision: remove the cap, keep the instrumentation

There is no safe form of the whole-change cap at this layer: the title
treats a completed change as the texture its views name, and the drain's
copy/barrier is what makes it true on the card. Deferring the `Shows` plus
its copies across submissions means either a creation-null slot (missing
texture) or a held old texture (stale/wrong content, flashing, streaming
lag) for every deferred change.

Route (a) (create the host texture off the submission thread at completion)
does not have that defect, but the failed run's own split weighs it: `/ make`
is 0.99 ms of the 3.60 ms send window (under a third) while `/ copies` is
2.11 ms (nearly three fifths): moving creation alone off the submitting
thread would leave the copies and the whole deferral problem untouched, and
costs worker-side lock/accounting work (see §1's route (a) notes). Not worth
a switch here; the honest deliverable is the verified `/ make` and `/ copies`
split rows, and this run is the negative finding against deferring visible
changes.

Removed in `ead58fe7`: `mipcap.rs` and `miphold.rs` and their `lib.rs`
modules; `mips::send_max` and the capped `mips::take` (`mips::take` is again
`mem::take` of `OPS`, `mips.rs:548-551`); `Op::Shows::loaded` (no cap
force-drain needed); `LARP_MIP_SEND_MAX` from `pipeline/manifest.rs`
`RUNTIME_ONLY`, `CODE_READS` and `the_environment_leaves_out_runtime_knobs`;
its row from `docs/environment-variables.md`. Kept: the `/ make` and
`/ copies` split rows and their `submitzones`/`host` tests, and the
verifier's unsent-entry handling in `texevents` (`handle_shows` waits for
`sent == 0` with or without an entry, inline at `texevents.rs:2529`;
`handle_sent` inserts the first entry at `2586-2595`; `release` drops
waiting-only addresses at `2668-2670`), which is safe and was the default
path of the clean `dense-inplace-1` run.

### Commits added for the removal

| sha | subject | files and counts (from `git show --stat`) |
|---|---|---|
| `2aa62ff5` | `test(larp-gpu)`: pin the removed LARP_MIP_SEND_MAX off the switch lists (T30-35) | 1 file, **10 insertions(+)** — `pipeline/manifest.rs` (the `the_removed_mip_send_cap_is_not_classified` test) |
| `ead58fe7` | `fix(larp-gpu)`: remove the LARP_MIP_SEND_MAX cap, keep the mips/send split rows (T30-35) | 8 files, **16 insertions(+), 208 deletions(-)** — `host.rs` +1/-1 (`Op::Shows` pattern), `lib.rs` -2 (modules), `mipcap.rs` -113 (deleted), `miphold.rs` -37 (deleted), `mips.rs` +7/-44 (`take` restored, `Op::Shows` field), `pipeline/manifest.rs` +1/-3 (three list entries), `texevents.rs` +7/-7 (inline wait, comment), `docs/environment-variables.md` -1 (row) |
| `b0ed90be` | `docs(knowledge-base)`: the record for the removed cap and the negative run (T30-35) | 1 file, **191 insertions(+)** — this record |

Test-first RED: `the_removed_mip_send_cap_is_not_classified` asserts
`!RUNTIME_ONLY.contains("LARP_MIP_SEND_MAX")` and the same for `CODE_READS`;
at `2aa62ff5`'s parent both assertions fail because both lists carry the
name (confirmed by a text read of the lists: present true/true; at
`ead58fe7`: absent, `RUNTIME_ONLY` 222 names / `CODE_READS` 240 names sorted
and repeat-free). The test is in the Windows test binary, so its run is owed
to the Wine gate.

Gates at the removal head (`ead58fe7` + this record):

| gate | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0 at removal head `ead58fe7`: cold `Finished dev profile ... in 3m 16s`; 0 warnings (`grep -c '^warning'` = 0) |
| same with `--features diagnostics` | exit 0: `in 25.80s`; 0 warnings |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0: `in 51.14s`; 0 warnings |
| same with `--features diagnostics` | exit 0: `in 29.93s`; 0 warnings |
| host `submitzones.rs` probe | 37 passed, 0 failed at `ead58fe7` (the `mipcap`/`miphold` probes are gone with their modules) |
| docs: `for t in tests/test_*.py; do python3 -I "$t"; done` | 11 files, all OK (`test_check_no_game_data` 8, `test_docs_cli_flags` 4, `test_docs_design_rows` 4, `test_docs_links` 7, `test_docs_list_items` 3, `test_docs_pr_template` 2, `test_docs_repeated_lines` 2, `test_docs_repo_paths` 3, `test_docs_table_ids` 2, `test_docs_table_rows` 2, `test_run_log` 14) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| manifest classification check (python over `pipeline/manifest.rs`) | `RUNTIME_ONLY` 222 names, `CODE_READS` 240 names sorted and repeat-free; `LARP_MIP_SEND_MAX` absent from both; its `docs/environment-variables.md` row absent |

`systemctl --user list-units 'leotux*' --state=active --no-legend` was empty
before each cargo command. The nightly run `play-best-1` started at 04:08:48
while the first (cold, 3m 16s) check was still running after its 04:07:26
empty check; the other three arms ran in the empty window 04:17:30–04:19:35.

**Owed:** Windows test binaries (including the new manifest test, the split
tests and the verifier's pure tests were removed with their modules) and any
run validation of the default path; the switch is gone, so there is no arm.
