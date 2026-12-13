# Lane s24-pass-name — one line that says what the heavy draw *is*

Branch `lane/s24-pass-name`, worktree `worktrees/s24-pass-name`, cut from master `264c7a77`. Brief: the
S24 row of the work register (`docs/knowledge-base/work-register-2026-12-13.md`) — a dense-scene run
measured one pixel program (`4a399c417a239bc8`) at 15.5 ms of a 43.6 ms frame, drawn 22–41 times, where
the reference run's heaviest pixel program is 0.48 ms; the card-times line names draws as `draws: vertex
<hash> + pixel <hash> <ms> (<stretches>, <longest>)` and nothing on disk says more. Every option for
making that pass cheaper is blind without knowing what it is.

Nothing was launched, no Windows test binary was run, and no game data was read or written. One crate
(`larp-core`) is host-testable and its tests *were* run here; `larp-gpu` is the Windows target only, so
its own tests were compiled (`cargo check --tests`, four arms) and not executed — §4 says which and §7
says what that leaves unproven.

## 0. The switch

`LARP_PASS_NAME`, read once, off by default:

| value | meaning |
|---|---|
| unset, `0`, `off`, `false`, `no`, empty | off: nothing is taken, no line exists |
| `1`, `on`, `true`, `yes` | on |
| anything else | on, with the tree's usual warning (`larp_core::switch`'s reading) |

It turns `LARP_CARD_TIMES`' sums on by itself: the line's milliseconds are read from those sums, so the
switch has to. That is the only effect it has on the existing output — the card-times line is then
printed as always, unchanged in format, and one line follows it. Off, a draw pays **one** atomic load (an
`OnceLock`'s acquire) at each of the four draw sites — the two draws, the indirect execution and the
mesh dispatch; the counts it records are what `mark_draw` reads, so the switch is not asked a second
time there — and nothing else is taken and no line is printed.

## 1. The line, exactly

Once an interval, immediately after the card-times line's draws summary and before `framewaits`' report:

```
the pass of the heaviest draws (LARP_PASS_NAME), per frame over 38 frames, as ms a frame with what each
draws and into what: <pair>; <pair>; …
```

with the heaviest eight pairs, heaviest first. A pair, field by field (the shape a run prints, the hashes
and the key being the real 16- and 32-hex ones):

```
draws: vertex <vh> + pixel <ph> 15.523 ms a frame, 22.0 draws a frame, 1568644 indices a frame in 22.0
indexed draws (71302 a draw); topology triangle list; targets 1: 0 R8G8B8A8_UNORM blend off mask 0xf;
depth D32_FLOAT; type triangle; samples 1; key <32 hex>
```

and the string the test asserts, byte for byte, so that nothing about the format is left to prose:

```
draws: vertex 1f0c + pixel 4a39 15.523 ms a frame, 22.0 draws a frame, 1568644 indices a frame in 22.0
indexed draws (71302 a draw); topology triangle list; targets 1: 0 R8G8B8A8_UNORM blend off mask 0xf;
depth D32_FLOAT; type triangle; samples 1; key 9c3d2f1e
```

Field by field, in the order it prints:

| field | what it is |
|---|---|
| `draws: vertex <vh> + pixel <ph>` | the pair: the program hashes the card-times line already uses. Compute's dispatches are **not** in this line — a compute pipeline records no formats and no counts, so no compute pair is ever printed |
| `<ms> ms a frame` | the card's time in that pair's draw stretches, over the interval's frames. The pairs are split by pipeline *state* as well as by programs — the key is the name **and** the pipeline's formats — while the card-times line's own by-program summary and its `draws:` rows key on the name alone, so one program pair made with several states is one row there and several here. The split is wanted: a pass is a program with a state, and the state is the half that was missing |
| `<n> draws a frame` | how many times a frame the pair was drawn (one mark per pipeline change, plus every draw while the same pipeline ran on) |
| `<n> indices a frame in <m> indexed draws (<k> a draw)` | the indices drawn a frame, how many of them were indexed draws, and the average a draw |
| `<n> vertices a frame in <m> draws (<k> a draw)` | the same for draws that were not indexed |
| `counts not knowable for <n> indirect draws a frame (the arguments are on the card, up to <r> records each)` | an `ExecuteIndirect` draw: the counts are in arguments on the card and are **not** read here — printed as such, never as a zero (`r` absent: "as many records as its arguments' counter there says") |
| `<n> groups a frame in <m> mesh dispatches (<k> a dispatch)` | a `DispatchMesh`: there are no vertices to count, so the line says the groups it asked for |
| `<n> instances a frame` | only when the instances are not the draws themselves |
| `topology <name>`, `(and others)` | the title's `D3D12_PRIMITIVE_TOPOLOGY`: `triangle list`, `triangle strip`, `point list`, … and the console's own `rectangles`, `quads`, `quad strip`, `line loop`, `triangle fan` |
| `targets <k>: <i> <FORMAT> <blend> mask <m>, …` | **every** render target, in the pipeline's order, each with its `DXGI_FORMAT`, its blend (`blend off`, or `blend on src <s> dst <d> op <op> alpha-op <op>`) and its write mask. `the pipeline's formats were not recorded` stands in this place for a pipeline that has none — a guard, not a state a run can show: every graphics pipeline records its formats when the switch is on, and the only pipeline without them (compute's) never records counts, so it never reaches this line |
| `depth <FORMAT>` / `depth none` | the depth (and stencil) format |
| `type <point\|line\|triangle\|patch>` | the topology type the host pipeline was *made with*, which is the only honest answer: the console's rectangles and quads are made as triangles, so a rectangle pipeline prints `type triangle` and never `type 17` |
| `samples <n>` | the sample count |
| `key <32 hex>` | the pipeline's key: the name its created state is filed under (`pipeline/blobs::name` over the root signature, every stage's DXIL and the state description) — the same key its blob on disk has |

A fullscreen pass reads as `triangle list`, 3 indices or 6 a draw, one draw, `depth none` or `depth
D32_FLOAT` with depth test off, one target, `blend off`, `samples 1`. Geometry reads as tens of thousands
of indices a draw; alpha-tested geometry as a depth format plus `blend off` and a write mask; a
transparent effect as `blend on`; MSAA as `samples 4`.

## 2. Where the counts come from

The counts are taken where the draw is recorded and carried into the zone attribution, not guessed later:

- `crates/larp-gpu/src/draw.rs` — `State::draw` (a rectangle the CPU expands is six vertices for every
  three the title gave), `State::draw_indexed`, `State::execute_indirect` (`records` from the
  execution's count, or none when the count comes from the arguments' counter) and `State::dispatch_mesh`
  (groups) put the draw's topology and counts in a thread-local just before `prepare`, and clear it just
  after. A draw that never reached a mark drops them.
- `crates/larp-gpu/src/cardzones.rs` — `mark_draw` takes that thread-local with the pipeline's formats
  `pass` when the mark is made. A draw of the *same pipeline* running on takes no mark (its work is in
  the open mark's stretch), so its counts are added to that mark's tally by `still`: otherwise a run of
  41 draws of one pipeline would be counted once. At landing, each draw mark's stretch and its tally go
  to `PAIRS`, a map keyed by the pair's two `&'static str` addresses — a pipeline's name and its format
  text are made once each and kept for the run, so no key is allocated per draw.
- `crates/larp-gpu/src/pipeline/host.rs` — the pipeline's formats are made once, at creation, from the
  same `GraphicsState` the host pipeline is built from (targets and blend per target, depth format,
  sample count, and the topology type the PSO is actually made with, which `topology_type` now decides
  for both), under the key the blob is filed as. No string is made at all when the switch is off.
- `crates/larp-core/src/passname.rs` — the text: `Drawn`/`Shape`, `Pass` (the counts of one pair),
  `Formats`, `Target`/`Blend`, the names for the formats, the topologies and the blend operations,
  `pair_text`/`heaviest`, and **`Ledger`** — the marks' bookkeeping, which is where the decision and the
  state it rests on live, so they are tested on the host and not re-implemented by a test.

**The bookkeeping is the whole of the correctness, and it is one type.** `Ledger<M>` owns the key a
list's marks end on, the marks themselves (`cardzones`' own `Mark`: the phase, the name), and the tallies.
`cardzones` drives it with two calls: `arrive(key, formats, drawn)` answers `Take` / `Again` / `Full` /
`Nothing` — adding a repeated draw's counts to the open tally itself — and `open(key, mark, formats,
drawn)` opens the mark and writes the key. The invariant is structural: **a key is only ever written by
`open`** (with a mark) **or to 0 by `arrive`** (when it takes none), so a key cannot outlive its mark and
put one pipeline's counts in another's line — the defect round one found in the wiring is now
unrepresentable, and the three tests below drive the real code rather than a copy of it. The formats guard
(same allocation, or no counts) lives in `arrive` too.

Cost when on: one lock of the list's marks a mark or a repeated draw (the ledger is behind it), ~25 ns,
said here because 12k draws a frame is 12k of them; at landing each draw mark is one hash lookup under
the queue's `PAIRS` lock, outside the recording thread's path. Cost when off: see §0.

## 3. What the line does and does not say

It says, for the heaviest draws of the interval: the programs, the card time, how many draws and how much
geometry a frame, the topology, every target's format with its blend and write mask, the depth format,
the sample count, and the pipeline's key. That is enough to say fullscreen or geometry, opaque or
blended, MSAA or not, and to name the pipeline object uniquely for a replacement-shader attempt.

It does not say:

- **anything about compute.** Dispatches record neither formats nor counts, so no compute pair is in
  this line at all; the card-times line's own sums carry compute work, and its by-program summary is
  where a compute program is read.
- **the viewport or the scissor.** They are the draw's, not the pipeline's (two draws of one pipeline can
  differ), and the per-draw operation listing that carries them is compiled only with the `diagnostics`
  feature. A fullscreen pass is recognised here by its counts and its colour-only target instead.
- **the count of an indirect draw.** `ExecuteIndirect`'s arguments are on the card; the layer does not
  read them back, and the line says so rather than printing a zero.
- **which target is which resource.** Formats, not handles: a handle would tie the log to one process.
- **a name for the program.** `LARP_SHADER_NAMES` still supplies those, through the same name the
  card-times line uses; the pair prints whatever that gives.
- **a mesh dispatch's vertices.** It has none to know: the line says the groups it asked for.

## 4. The RED and the gates

Measured, in this order, on this branch:

| commit | command | result |
|---|---|---|
| `bcead40d` (tests only) | `cargo test -p larp-core --lib` | **RED**: `error[E0432]: unresolved imports super::Blend, super::Drawn, super::Formats, super::Pair, super::Pass, super::Shape, super::Target, super::blend_op_name, super::format_name, super::heaviest, super::pair_text, super::pipeline_text, super::topology_name, super::topology_type_name` — exit 101 |
| `89909b7b` (the text) | `cargo test -p larp-core --lib` | **GREEN**: 86 passed; 0 failed (79 before the lane, + 7) |
| `fa7bb059` (the wiring) | `cargo test -p larp-core --lib` | **GREEN**: 87 passed; 0 failed — the lane's own tests are 8 of them (7 in `89909b7b`, `Pass::merge`'s here; 79 before the lane) |
| `fa7bb059` | `cargo check -p larp-gpu --target x86_64-pc-windows-msvc` | exit 0, 0 warnings |
| `fa7bb059` | the same with `--tests` | exit 0, 0 warnings |
| `fa7bb059` | the same with `--features diagnostics` | exit 0, 0 warnings |
| `fa7bb059` | the same with `--tests --features diagnostics` | exit 0, 0 warnings |
| the verifier's fixes (round one) | `cargo test -p larp-core --lib` | **RED** first, measured at `406d9c18`: 8 errors — `error[E0432]: unresolved imports super::Place, super::place`, `error[E0599]: no variant named Mesh found for enum Shape` **×3**, `error[E0609]: no field mesh_dispatches on type Pass` **×2** and `error[E0609]: no field groups on type Pass` **×2** — exit 101; then **GREEN**: 92 passed; 0 failed |
| the verifier's fixes (round one) | `cargo check -p larp-gpu --target x86_64-pc-windows-msvc`, all four arms | exit 0, 0 warnings, each |
| the verifier's fixes (round two) | `cargo test -p larp-core --lib` | **RED** first: `error[E0432]: unresolved import super::Ledger` — exit 101; then **GREEN**: 94 passed; 0 failed (79 + 15) |
| the verifier's fixes (round two) | the same four `larp-gpu` arms | exit 0, 0 warnings, each |

All cargo runs were `--locked`, under the xwin environment the tree's gate recipe names, one job at a
time (`CARGO_BUILD_JOBS=1`, `nice -n 19`); the first check rebuilt the dependencies behind `larp-gpu`
(minutes, not seconds), the rest are incremental. The four `larp-gpu` arms were re-run after the last
edit with nothing else compiling.

The formatting, the aggregation and the marks' bookkeeping are covered by tests that were **executed**,
because they live in `larp-core` (host-testable): 15 of them, 8 from the lane's own commits and 7 from
the two verifier rounds. The `larp-gpu` side is covered by four tests that were **compiled and not run
here** (`crates/larp-gpu/src/cardzones.rs`'s `passname_tests`): they bind `larp-core`'s format, topology
and blend-operation tables to the windows constants and to `draw.rs`'s console topologies, and bind the
topology type a PSO is made with (`type triangle` for rectangles and quads, never `type 17`), so a table
or a remap that drifts fails in the orchestrator's Wine gate. What is left **review-only** is one call
site per hook — that `open_mark` calls `arrive` and then `open`, that the four draw sites call `drawn`
and `drawn_end`, and that the report reads `PAIRS` — because each needs a device and a submitted list; the
rule those calls carry is now the ledger's, and it is tested.

### The mutations, run

Round one's round (`place`'s `Place::Full => 0` changed to `Place::Full => key`, the key kept): **2
failed, 11 passed** — `a_full_list_takes_no_mark_and_leaves_no_key` `left: (Full, 51)` / `right: (Full,
0)`, and `the_recording_of_a_list_takes_again_and_full_in_turn` `left: Nothing` / `right: Full`. Round
two moved that decision and its state into `Ledger`, where the wiring that could break it no longer
exists in `cardzones`. Three mutations of the ledger now, each measured:

| mutation | result |
|---|---|
| `Ledger::open` no longer writes the key (the equivalent of dropping the old `cardzones.rs:450` store) | **3 failed, 12 passed**: `the_recording_of_a_list_takes_again_and_full_in_turn` `left: (1, 0)` / `right: (1, 17)`; `the_key_names_a_mark_that_exists_or_nothing` `left: 0` / `right: 17`; `a_tally_of_another_pipelines_formats_takes_no_counts` `left: Take` / `right: Nothing` (the key is 0, so the same pipeline arrives as a new one) |
| `arrive` writes the key on the take path too (`if place != Place::Take` dropped — the old defect's shape) | **1 failed, 14 passed**: `the_key_names_a_mark_that_exists_or_nothing` `left: 17` / `right: 0` |
| the formats guard in `arrive` dropped (`tally.formats.as_ptr() == formats.as_ptr()`) | **2 failed, 13 passed**: `a_tally_of_another_pipelines_formats_takes_no_counts` `left: Again` / `right: Nothing`; and the sequence test's `tallies()[1].pass.draws` `left: 3` / `right: 1` (the last mark's tally is its own draw's) |

Each restored: 94 passed, 0 failed.

## 5. What a run must read

One run in the dense spot, `LARP_PASS_NAME` set (the sums come on with it), uncapped, the launcher's
defaults otherwise. Read the new line for the pair whose pixel program is `4a399c417a239bc8`:

| what the line shows | what it means |
|---|---|
| `3` or `6` indices a draw, one draw, `triangle list` | a fullscreen triangle (or two): a post-process reading the frame as a texture |
| tens of thousands of indices a draw, `triangle list`, `depth D32_FLOAT`, `blend off` | the world's geometry — a replacement shader is a different question than for a fullscreen pass |
| `rectangles` or `quads` as the topology | the title's sprite/UI path, not geometry |
| one target `R16G16B16A16_FLOAT`/`R11G11B10_FLOAT` and `depth none` | an off-screen colour pass (bloom, exposure, upscaler input) |
| `depth D32_FLOAT` present with `blend off` and a write mask of `0xf` | opaque geometry with depth; with `0x0` or a partial mask, a depth-prepass or a shadow-like pass |
| two targets, the second `blend on` | deferred-style output (colour plus normal/motion) |
| `samples 4` | MSAA resolve-related: the pass is not a cheap one to replace blind |
| the `key <32 hex>` | the pipeline object; match it against the pipeline blobs on disk, and against `LARP_SHADER_NAMES`, to name it once |

What falsifies the instrument rather than the reading: `draws` at 0 for a pair whose ms is at 15 (the
marks and the tallies disagree), a pair whose totals equal one draw's while the card-times line shows 41
stretches (the same pipeline's counts stopped joining its tally), or `counts not knowable` on a pair that
is not indirect.

## 6. Commits

| commit | what |
|---|---|
| `bcead40d` | `test(core/passname)`: the line's text from its numbers — 7 tests, no implementation (the measured RED above) |
| `89909b7b` | `feat(core/passname)`: `Drawn`/`Shape`, `Pass`, `Formats`/`Target`/`Blend`, the format/topology/blend-op tables, `pair_text`, `heaviest` |
| `fa7bb059` | `feat(gpu)`: the switch, the counts at the draw sites, the mark's tally and the open-mark path, the pipeline's formats at creation, the report line, `Pass::merge` and its test, three cross-check tests, and the switch in the README's instrument list |
| `abae4b54` | `docs(knowledge-base)`: the lane record |
| round one's fixes, `test` then `feat` (`406d9c18`, `c994df32`) | `place` and its key, the mesh shape |
| round one's fix (`faf66b58`) | the key cleared on a full list, the formats guard, `NOT_RECORDED`, mesh at the dispatch, the topology type, the indexed `PAIRS` |
| round two's fixes (`test` then `feat`, then `docs`) | the ledger: marks, key and tallies moved into `larp-core`, `cardzones` driving it; the one atomic load a draw pays; the record's and the environment reference's corrections |

Nothing was merged, pushed or rewritten; the main checkout, `AGENTS.md`, `TODO.md`, the work register and
the run tracker are untouched.

## 7. What could not be verified

- **That the line prints what a run would show.** The text is asserted exactly, but of a pipeline the
  test builds by hand; no device made a pipeline here, and nothing printed a real line.
- **That the tally follows the marks on a real list.** The open-mark path is reasoned from `State::draw`
  → `prepare` → `bind` → `mark_draw` being one call on one thread between the draw's counts being set and
  cleared, and the bookkeeping under it — the key, the tallies, the full-list corner, the formats guard —
  is `Ledger`'s and is tested; a device test is still what would prove the loop end to end, and there is
  none.
- **The cost when on.** One lock of the list's marks a draw is an estimate (~25 ns), not a measurement;
  a run's frame time beside a run without the switch is.
- **The `larp-gpu` tests themselves.** Compiled, not executed — a subagent may not run a Windows test
  binary. `passname_tests` (4) are new and have never been read green by a runner, and neither has the
  `topology_type` test that holds finding 3 fixed.
- **The unknown-format fallback in a real pass.** `format <n>` for a format the table does not name is
  asserted in `larp-core`, but which formats the title's passes actually use is a run's answer.
- **That a mesh dispatch's pair reaches the line.** `Shape::Mesh` is tested in `larp-core` and called in
  `dispatch_mesh`, but no test drives a mesh dispatch through a list; the first run that draws one is
  where the clause is read.
