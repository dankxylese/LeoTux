# Lane s35-prepsend — the `prep_send` long-frame stage: the dig, and its split on the detail line

Branch `lane/s35-prepsend`, worktree `worktrees/s35-prepsend`, base master
`604aed13`. Brief: `run-dirs/fleet/s35/s35-prepsend-brief.md`; progress log
`run-dirs/fleet/s35/s35-prepsend-findings.md`.

Nothing was launched: no game, no Wine, no Windows test binary, no `play.sh` /
`linux/run.sh`. Only `cargo check` (the `-p larp` gate both arms + the bare lib
arm, `-p larp-gpu --tests` both arms), a host `rustc --test` probe of the pure
module (outside the tree), the docs tests, the run-harness test and
`check_no_game_data.py` ran. Nothing merged, pushed or rewritten; no game data;
`crates/larp-shader/src/**/*.rs` and `shader_cache.rs` untouched.

## 1. The measurement, and what the dig found

`prep_send_ms` (`submission detail for long frame`, `host/hitch_detail.rs`
`Sample.phases[3]`) is `ready - refresh` per submission, accumulated over the
submissions between two presents. In `Host::submit`'s `late` path `refresh` is
`refreshed` (just after the optional `card_results_low()` settle, before
`pieces_send`) and `ready` is `prepared` (after `sends_signal`). So it covers,
in order: `pieces_send` (copy batching off), `texture_send` (mips trim /
handles' copies and barriers / slots; texevents take / drain / due / flips /
linger), the buffer objects' open-uses loop (+ the diagnostics sweep),
`small_and_heap_send` (or `small_send` + `heapfeed::send`), `heapfeed::cut` /
`shadow::cut`, `signal_copies`, `sparse::send`, `declared_writes` +
`card_before` + its check list, `fold_defers_signal` + `sends_signal` +
`note_copy_value`.

The stages are already named in `submitzones.rs` (`Place::TextureSend`,
`BufObjUses`, `SmallSend` + its parts, `SmallTiles`, `SmallSignal`,
`CardBefore`, …) and printed in a release build as the 5 s row
`the submitting thread's stages of a submission (LARP_CARD_TIMES), per frame
over N frames …` — but only with `LARP_CARD_TIMES=1`, and only as a 5 s mean.
**None of the three logs has that switch on** (`grep "the submitting thread's
stages"` = 0 in `s33-hitch`, `s34-default-1`, `s34-combined-1`), and vodka
PR #1530's detail line carries `prep_send` as one number.

The dig over the logs (read-only, ANSI stripped):

- `s33-hitch` (`LARP_LOG_HITCH_DETAIL=1 LARP_HITCH_MS=30`, 7,002 pairs): all
  7,002 lines have `dt_ms >= 30` (threshold below the 28–35 ms driving frame),
  so they are not only the >= 60 ms frames. All: `prep_send` median 2.56 ms,
  p90 7.41, max 99.72. The 62 frames >= 60 ms: median 16.70, p90 47.9, max
  99.72 (`prep_refresh` 1.56, `prep_setup` 0.04, `async_submit` 0.14, lock /
  sync / relay 0.0). On the worst frames `prep_ms` = `prep_send` to 0.1 ms (dt
  101.1 / prep 99.7; dt 52.3 / prep 48.59; dt 50.0 / prep 38.54) — the long
  frame is this thread sending.
- **Two shapes.** Burst at world load: 22:46:35–47, frames at ~60 fps with
  draws 12–28, `making=0`, ~2 submissions a frame, yet `prep_send` 32–48 ms —
  one submission's send is 30–48 ms. The s34 runs show the same class right
  at the world load end (s34-default-1 15:47:17.8 prep 61.1 / draws 24;
  15:47:26.9 prep 95.0 / draws 28; 15:47:31.8 prep 81.5 / draws 14;
  s34-combined-1 16:18:19–33 prep 56–109 / draws 20–46). Steady town
  (high draws, ~8 submissions and ~207 lists a frame): `prep_send` median
  3.5–4.9 with spikes 20–53 ms; s34 runs 5.5k–10.5k draws, prep 20–52 ms.
- What moves with it (66 five-second windows, correlation of the window's max
  `prep_send`): **mip textures made ahead per frame r = 0.73** (median r 0.35;
  22:46:35–47 had 12k–16.7k made ahead a window, 2.5k–3.3k a frame, and the
  mip store grew 30 -> 1,106 -> 4,690); mip store drops a frame r = 0.43
  (85/frame at 22:51:39 where p90 19.1, max 53.8, the store at its 2,048 MiB
  ceiling). Heapfeed in-place ranges/MB and the in-place buffer-object MBs a
  frame are negatively correlated with the median (-0.5..-0.6, those frames
  are the slow ones). The window median tracks frame rate (r = 0.67 with
  frames a window): the steady part is ~0.5 ms a submission x submissions.
- s34 with the 3,072 MiB ceiling still reaches 3,071 MiB and drops up to
  48/frame, and shows both classes (30 and 29 hitch lines, prep up to 95 / 109
  ms): it is not the 2,048 MiB ceiling alone.

So the dig names the shape (one submission's send burst at load; steady
per-submission cost plus spikes in town that track mip-handle traffic and mip
store drops) and points at `texture_send / mips` as the prime suspect, but it
cannot attribute the seconds: the split does not exist in a release log. Per
the brief step 4 the lane delivers that split in the release-visible detail
line (the `LARP_CARD_TIMES` stage row already names the same stages, so nothing
was added there; the next run should set both switches anyway).

## 2. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `1e3a934e` | `test(gpu/diag): pin the send's named parts for the hitch detail line` | 2 files, **190 insertions(+)** — `crates/larp-gpu/src/lib.rs` +3 (`mod sendparts`), `crates/larp-gpu/src/sendparts.rs` +187 (module, stubs, 3 tests) |
| `6755c9ce` | `feat(gpu/diag): split prep_send into named parts on the hitch detail line` | 4 files, **139 insertions(+), 18 deletions(-)** — `host.rs` +46/-1, `host/hitch_detail.rs` +69/-4, `sendparts.rs` +23/-12, `docs/environment-variables.md` +1/-1 |
| `aad12d20` | `docs(knowledge-base): lane s35-prepsend record — the record commit's own counts` | 1 file, **1 insertion(+), 1 deletion(-)** — this record |
| `a6fcb2ff` | `docs(knowledge-base): lane s35-prepsend record — prep_send dig and the detail line's send split` | 1 file, **216 insertions(+)** — this record |

## 3. The RED, and the test correction

`larp-gpu`'s tests are Windows binaries and a lane may not run them;
`sendparts.rs` is std-only and was exercised with the host toolchain
(`~/.hermes/cache/scratch/s35-prepsend/`, `rustup run 1.98.1-x86_64-unknown-linux-gnu
rustc --edition 2024 --test crates/larp-gpu/src/sendparts.rs`):

- at `1e3a934e` (stubs): **0 passed; 3 failed** — `Send::field()` answered `"?"`
  for `send_pieces_ms`, the clock charged nothing, `other()` returned the whole
  send. Predicted and measured.
- at `6755c9ce` (head): **3 passed, 0 failed, 0 ignored**.

The test-first commit's clock test said 4 ms marked for marks at 2, 3 and 5 ms
(`other(10 ms)` = 6 ms); the marks are 2 + 1 + 2 = 5 ms, so the glue is 5 ms.
Corrected in `6755c9ce`; the RED at the stub (3 failed) does not depend on it.

The Windows test binary's tests, compiled into the crate's test target and owed
to the Wine gate: `larp_gpu::sendparts::tests::*` (3) and
`larp_gpu::host::hitch_detail::tests::the_sends_parts_and_glue_add_up_to_the_send`
(new; the existing `separate_lock_and_queue_and_exclude_each_async_wait_once`
now passes `[0; SEND_PARTS]`).

## 4. What changed

- `crates/larp-gpu/src/sendparts.rs` (new, pure, std only): `Send` — the eight
  named parts in the order the send runs and the line prints them (`Pieces`,
  `Texture`, `BufObj`, `Small`, `Cuts`, `Signal`, `Tiles`, `Card`; `Signal` is
  marked twice, `signal_copies` before the tile mappings and `sends_signal`
  after `card_before`), `SEND_PARTS`, `Clock` (`begin(at)`, `mark`, `mark_at`,
  `parts` — each mark charges its part the nanoseconds since the last one) and
  `other(send_ns, parts)` (the send less its parts, saturating at none).
  `Send::ALL` and `Send::field()` (the line's field words) are `#[cfg(test)]`.
- `crates/larp-gpu/src/host.rs`: at `refreshed` the send's clock begins on that
  same `Instant` (so the parts and `prep_send` share one base, and `None` — the
  switch off — reads no clock at all); a `clock.mark(...)` after each boundary
  (`pieces_send`, `texture_send`, the bufobj loop + sweep, the small send block,
  the two cuts, `signal_copies`, `sparse::send`, `declared_writes` +
  `card_before` + check, then `Signal` again after `sends_signal` /
  `note_copy_value`); `t.preparation(...)` gets `clock.parts()` (zero when the
  detail is off). The detail WARN prints, right after `prep_send_ms`:
  `send_pieces_ms send_texture_ms send_bufobj_ms send_small_ms send_cuts_ms
  send_signal_ms send_tiles_ms send_card_ms send_other_ms`, in the `Send::ALL`
  order. Cost: nine `Instant::now()` a submission only while the detail switch
  is on; nothing with it off.
- `crates/larp-gpu/src/host/hitch_detail.rs`: `Totals`/`Sample` carry the send's
  parts and `send_other_ms`; `preparation` takes the parts (ns), adds them, and
  charges `send_other = other(ready - refresh, &parts)`, so the parts + the glue
  are `phases[3]` in nanoseconds by construction. Module docs updated; new test
  `the_sends_parts_and_glue_add_up_to_the_send` (parts, glue, the sum, the
  take-zeroes, an unmarked send is all glue).
- `crates/larp-gpu/src/lib.rs`: `mod sendparts;`.
- `docs/environment-variables.md`: the `LARP_LOG_HITCH_DETAIL` row names the
  nine new fields, says they add up to `prep_send_ms`, that they mirror the
  `LARP_CARD_TIMES` stage row (`crates/larp-gpu/src/submitzones.rs`) at one
  present interval, and points at `crates/larp-gpu/src/sendparts.rs`.
- No switch added, no manifest list changed (the fields ride the existing
  `LARP_LOG_HITCH_DETAIL` WARN; `scripts/larp_run.py` excuses that pair by its
  prefix and still passes its 66 tests).

## 5. Gates (at `6755c9ce`, in the worktree)

Env as the common brief (`CC_x86_64_pc_windows_msvc`/`CXX` =
`scripts/clang-cl-xwin`, `AR_x86_64_pc_windows_msvc=llvm-lib`,
`CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`, cargo-xwin `LIB`,
`CARGO_BUILD_JOBS=1 nice -n 19`, `rustup run 1.98.1-x86_64-unknown-linux-gnu`,
`--locked`), no `leotux*` unit active before each cargo command:

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0, 0 warnings (`Finished dev profile … in 2m 18s`, after the `ALL` → `#[cfg(test)]` fix: `in 11.46s`) |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests --features diagnostics` | exit 0, 0 warnings (`Finished … in 54.59s`) |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, 0 warnings; `Finished dev profile [unoptimized + debuginfo] target(s) in 2m 13s` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | exit 0, 0 warnings; `Finished dev profile [unoptimized + debuginfo] target(s) in 29.67s` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc` (bare lib) | exit 0, 0 warnings; `Finished … in 1.61s` |
| host `rustc --edition 2024 --test crates/larp-gpu/src/sendparts.rs` | at `1e3a934e`: `test result: FAILED. 0 passed; 3 failed`; at `6755c9ce`: `test result: ok. 3 passed; 0 failed; 0 ignored` |
| `python3 scripts/tests/test_larp_run.py` | `Ran 66 tests … OK` |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 `OK` |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |

Host tests of pure crates touched: none (only `larp-gpu`, which is not a
host-testable crate).

Not run (owed to the orchestrator): the Wine gate —
`larp_gpu::sendparts::tests::*` (3) and
`larp_gpu::host::hitch_detail::tests::the_sends_parts_and_glue_add_up_to_the_send`
plus the existing `hitch_detail` test — and a run with the new fields. The run
to read: `LARP_LOG_HITCH_DETAIL=1 LARP_HITCH_MS=60` (the s33 note's threshold
for the ~33 ms nominal frame; 30 floods the log with every driving frame) and
`LARP_CARD_TIMES=1` for the 5 s stage row beside it, on the driven scripted
route. On each long frame `send_pieces_ms + send_texture_ms + send_bufobj_ms +
send_small_ms + send_cuts_ms + send_signal_ms + send_tiles_ms + send_card_ms +
send_other_ms` should equal `prep_send_ms` (rounded to 0.01 ms).

## 6. What the verifier should check

1. The marks are the boundaries of the span they claim: `refreshed` (line
   `let refreshed = detail.map(|_| (Instant::now(), settled));`) is the clock's
   `begin`, `prepared` is after `sends_signal` / `note_copy_value`; each `mark`
   sits after the block it closes and inside the span (the diff in `host.rs`).
2. Nothing in the span falls outside every part except the glue: between
   `Small` and `Cuts` nothing else runs; `Signal` is marked twice on purpose
   (documented in `sendparts.rs` and the record); the check list's `push` is
   inside `Card`.
3. The arithmetic: parts + `send_other_ms` = `phases[3]` in ns
   (`hitch_detail::Totals::preparation` uses `sendparts::other`), and `take()`
   zeroes the parts like the phases.
4. Zero cost with the switch off: `send` is `None`, no `Instant::now()` is
   taken at the marks, `preparation` gets `[0; SEND_PARTS]`.
5. The field names on the line match `Send::field()`'s table in `sendparts.rs`
   and the docs row, and the order matches `Send::ALL` (`let [pieces, texture,
   bufobj, small, cuts, signal, tiles, card] = sample.send;`).
6. `send_other_ms` is printed but not in `Send::ALL` (it is the glue, not a
   mark) — check the doc row says so.

## 7. Open questions

- Attribution is still open until the next run: the dig's association is
  strongest with mip-handle traffic (`made ahead for mip handles`, r = 0.73 with
  the window's max `prep_send`) and mip store drops (r = 0.43), but the
  texevents drain, the small-send copies and `card_before` were not separated by
  any log. `send_texture_ms` against `send_small_ms` / `send_card_ms` on the
  next run's long frames settles it; if `send_texture_ms` dominates, the
  follow-up is `texture_send / mips` (the `MipsSend`/`MipsMake`/`MipsCopies`
  parts) at the load burst and `mips` trim drops in town.
- The s34 logs' `larp_gpu::queue` WARNs at 15:47:30 ("a wait for a memory value
  was not met at a present") are beside the load burst but were not this lane's
  subject; the next run's detail line will say whether `prep_send` there is
  the same burst or something else.
- The test-first commit's clock-test arithmetic slip (section 3) is corrected in
  the production commit; history was not rewritten.
