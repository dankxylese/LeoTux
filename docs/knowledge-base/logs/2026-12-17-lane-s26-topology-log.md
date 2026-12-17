# Lane s26-topology-log — the mixed-domain test fixed, and the raw PSO topology line for a run

Branch `lane/s26-topology-log`, worktree `worktrees/s26-topology-log`, cut at master `7faf51ac`.
Brief: register row S26 (`docs/knowledge-base/work-register-2026-12-13.md`) as sharpened by the
read-only dig `run-dirs/fleet/2026-12-17-topology-constants-dig.md`: `host.rs`'s
`RECTANGLES = 19` / `QUADS = 32` are the console **PSO topology-type** values (pipeline-state
subobject 14), while `draw.rs`'s `17` / `19` are the console **IA list-topology** values; the two
enums collide on `19`, which is why the gate test in `cardzones.rs` mixed domains. Fix that test and
add one release-readable observation that answers, in a run, what raw subobject-14 value the title
writes for rectangle pipelines (IA 17) and quad pipelines (IA 19), and whether the rectangle
geometry-stage branch (`host.rs:978`, the blob named `graphics rectangles`) is taken.

Nothing was launched: no game run, no Wine, no Windows test binary. The work register, `TODO.md`,
the run tracker and `performance.jsonl` were not edited; nothing was merged, pushed or rewritten.
No game data in any commit; no forbidden names in code, comments, commits or this record.
`crates/larp-shader/src/**/*.rs` and `shader_cache.rs` are untouched.

## 0. What the verdict lets us change and what it leaves open

- `GraphicsState.topology` is filled from subobject kind `14` (`host.rs:234-237`), the PSO
  topology **type** (`D3D12_PRIMITIVE_TOPOLOGY_TYPE`), not the IA list topology. Its console values
  are `host`'s own pair: `RECTANGLES = 19` and `QUADS = 32`.
- `draw.rs`'s `RECTANGLES = 17` / `QUADS = 19` are the IA list topologies passed to
  `IASetPrimitiveTopology`; using them to construct a `GraphicsState` in a test compares across
  enums. The test was adjusted to the PSO domain, and `host.rs`'s constants became `pub(crate)` so
  the test uses them rather than literals or `draw::RECTANGLES`.
- Open during this lane and settled only by a run: the raw value the title writes for a quad
  pipeline is expected `32` (console `QUAD` PSO type) or `3` (ordinary triangle PSO type, if the
  title uses that), **never `19`** for a quad-list draw's PSO, and `17` must never appear in this
  field. The rectangle pipeline is expected `19`, and only it should take the geometry-stage branch.

## 1. Commits

Counts read from `git show --stat` at the commits themselves:

| sha | subject | files and counts |
|---|---|---|
| `4741c5f6` | `test(larp-gpu): the rectangle pipeline test uses the PSO topology-type domain (register S26)` | `crates/larp-gpu/src/cardzones.rs` — 1 file changed, 13 insertions(+), 11 deletions(-) |
| `3d8f4d91` | `fix(larp-gpu): name the console PSO topology types as host constants (register S26)` | `crates/larp-gpu/src/pipeline/host.rs` — 1 file changed, 13 insertions(+), 18 deletions(-) |
| `f2df7031` | `test(larp-gpu): pin the raw topology-type observation line and its dedup (register S26)` | `crates/larp-gpu/src/pipeline/host/tests.rs` — 1 file changed, 40 insertions(+), 1 deletion(-) |
| `fee78666` | `feat(larp-gpu): log each distinct raw PSO topology-type value once (register S26)` | `crates/larp-gpu/src/pipeline/host.rs` — 1 file changed, 54 insertions(+), 7 deletions(-) |
| this file's commit | `docs(knowledge-base): the record for lane s26-topology-log` | `docs/knowledge-base/logs/2026-12-17-lane-s26-topology-log.md` — 1 file, new |

## 2. Test first — the two REDs, measured

**Commit `4741c5f6` (adjusted cardzones test alone).** It exercises the PSO topology-type domain
with host's `RECTANGLES` and `QUADS` and keeps the safety check at literal `17`; predicted RED:
`RECTANGLES` is still private and `QUADS` does not exist yet.

```
$ cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests
error[E0432]: unresolved import `crate::pipeline::host::QUADS`
    --> crates/larp-gpu/src/cardzones.rs:1414:52
error[E0603]: constant `RECTANGLES` is private
    --> crates/larp-gpu/src/cardzones.rs:1414:59
error: could not compile `larp-gpu` (lib test) due to 2 previous errors
exit 101
```

**Commit `3d8f4d91` (host constants and `topology_type`).** Exposes `RECTANGLES = 19`,
`QUADS = 32`, refactors `topology_type(g)` onto `topology_type_of(raw)` (the same match over
`19 | 32 | 17`, with `17` kept as the safety net). Check green: `Finished dev profile` 52.93 s,
exit 0, no warnings.

**Commit `f2df7031` (observation-line tests alone).** Two host-free tests in
`pipeline/host/tests.rs`: one pins the exact line for `19` (branch taken), `32` (not taken), `17`
(not taken, the IA falsifier) and `2` (line mapping); one pins once-per-distinct-value ordering and
suppression. Predicted RED: the helpers do not exist.

```
$ cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests
error[E0432]: unresolved imports `super::first_topology_value`, `super::topology_observation`
 --> crates/larp-gpu/src/pipeline/host/tests.rs:6:49
error: could not compile `larp-gpu` (lib test) due to 1 previous error
exit 101
```

**Commit `fee78666` (the observation).** Green under both `larp-gpu` arms and both `larp` arms
(§5).

## 3. What changed, file by file

- `crates/larp-gpu/src/cardzones.rs`: `a_rectangle_pipeline_is_named_by_the_type_it_was_made_with`
  now imports `GraphicsState, QUADS, RECTANGLES, topology_type` from `pipeline::host`; sets
  `g.topology` to `RECTANGLES` (19) and asserts `type triangle` with the pass-name name, to `QUADS`
  (32) and asserts 3, then triangle/line, then literal `17` for the never-unmapped safety assertion.
  It no longer uses `draw::RECTANGLES` / `draw::QUADS`.
- `crates/larp-gpu/src/pipeline/host.rs`:
  - `RECTANGLES: i32 = 19` and `QUADS: i32 = 32` are `pub(crate)` with a comment naming the PSO
    subobject-14 domain and `draw`'s colliding IA pair.
  - `topology_type(g)` delegates to `topology_type_of(raw)`; the match is `RECTANGLES | QUADS |
    IA_RECTANGLES => TRIANGLE`, `_ => raw`, keeping `17` (the IA rectangle-list value) mapped as a
    safety net.
  - `topology_observation(raw)` formats the one info line; `first_topology_value(seen, raw)` is the
    dedup predicate; `observe_topology(raw)` locks a process-wide `Mutex<Vec<i32>>` and logs the
    line only for a new raw value.
  - `HostPipeline::new` calls `observe_topology(g.topology.0)` in the graphics path, immediately
    before the geometry-stage branch `if g.topology.0 == RECTANGLES` (the existing "rectangle
    geometry stage: not made, the draws fall back" warning is unchanged).
- `crates/larp-gpu/src/pipeline/host/tests.rs`: the two tests described in §2.

**Line to grep in a run (unconditional at info):**

```
pipeline topology: raw subobject-14 value 19 -> host topology type 3 (triangle), rectangle geometry stage branch taken
```

The format for any raw value is `pipeline topology: raw subobject-14 value {raw} -> host topology
type {mapped} ({name}), rectangle geometry stage branch {taken|not taken}`.

**Why unconditional at info, not behind `LARP_PASS_NAME`:** the distinct raw PSO topology-type
values are a handful (expected `{0,1,2,3,4}`, plus `19` and `32`), so the line fires a small fixed
number of times per process regardless of pipeline count; it mirrors `refuse()` in the same file
(once per reason, unconditional warn) and means a run settles S26 without adding a switch or
coupling it to `LARP_PASS_NAME`'s per-interval pass summaries. `LARP_PASS_NAME` prints the mapped
type name from draw state and never the raw subobject number (dig §5), so it cannot answer this
question. The line is called once per graphics pipeline creation but deduplicated by raw value
before logging; the `Mutex<Vec<i32>>` is process-lifetime, so a single line appears per distinct
value even across many pipelines and threads.

## 4. What the run must show

Grep `pipeline topology: raw subobject-14` (or `pipeline topology:`).

- **Confirms the dig:** `raw subobject-14 value 19 -> ... rectangle geometry stage branch taken`
  for rectangle pipelines (`LARP_PASS_NAME` draw-side `topology rectangles`, blob name
  `graphics rectangles`), and for quads (`LARP_PASS_NAME` draw-side `topology quads`) a distinct
  raw value of `32` -> `host topology type 3 (triangle), ... not taken`, or raw `3` -> host `3`,
  not taken, if the title uses the ordinary triangle PSO type. `17` never appears in this field.
  Without `LARP_PASS_NAME`, the pairing is still corroborated by the absence of the four rectangle
  fallback warnings: "rectangle geometry stage: not made, the draws fall back", "rectangles:
  indexed ones not drawn", "rectangles: indirect ones without vertex inputs drawn as their first
  triangle", "rectangle pipeline: drawn with another topology"; and by the `graphics rectangles`
  blob name if blob logging is on.
- **Falsifies the dig:** any `pipeline topology: raw subobject-14 value 17` line in this field
  means the PSO field carries the IA rectangle-list value, so `host.rs:978`'s `== 19` branch would
  not serve rectangle pipelines (and the rectangle fallback warnings should then fire); a quad
  pipeline showing raw `19` with IA `19` means the geometry stage is attached to quad pipelines
  and the verdict flips; a rectangle pipeline showing raw `32` or `3` with no `19` would mean the
  console rectangle PSO type is not `19`.
- **Leaves `QUADS = 32` open only if** distinct values show no `32` at all (only `3` for quad-list
  draws): then the console quad PSO type is not exercised by this title and the `32` arm is dead
  but harmless.

## 5. Gates, as measured

Run from the worktree root with the brief's environment (`CC_x86_64_pc_windows_msvc` etc.,
`CARGO_BUILD_JOBS=1`, `nice -n 19`, `rustup run 1.98.1-x86_64-unknown-linux-gnu`); the
`systemctl --user list-units 'leotux*' --state=active --no-legend` check was empty before every
cargo command.

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0, `Finished dev profile [unoptimized + debuginfo] target(s) in 7.46s`, 0 warnings |
| the same with `--features diagnostics` | exit 0, `Finished dev profile ... in 40.33s`, 0 warnings |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, `Finished dev profile ... in 1m 55s`, 0 warnings |
| the same with `--features diagnostics` | exit 0, `Finished dev profile ... in 23.23s`, 0 warnings |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all exit 0 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `git diff --check` | exit 0 |

## 6. What could not be verified

- **No run and no Wine gate**: the two new unit tests compile in the Windows test target but were
  not executed (a lane may not run a Windows test binary or Wine); the Wine gate owns their run,
  and this lane's `cargo check -p larp-gpu --tests` RED/GREEN is compile-level only.
- **The info line was not observed in a live run**: its emission (once per distinct raw value, in
  the graphics path before the branch) is compiled, not exercised; a run with the title's
  rectangle and quad draws is owed by the orchestrator.
- **Pairing is per value, not per pipeline**: the line reports each distinct raw subobject-14 value
  and whether 19 takes the branch, not a pipeline name; a run pairs rectangle draws with the
  `graphics rectangles` blob / fallback-warning absence and `LARP_PASS_NAME`'s `topology
  rectangles` / `topology quads` lines.
- **`32` vs `3` for quad PSOs** remains the open numeric item this line is meant to settle.
