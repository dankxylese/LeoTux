# Lane s14-coherent-views — globally coherent UAV heap handles across `s_barrier`

Branch `lane/s14-coherent-views`, worktree `worktrees/s14-coherent-views`, cut from master `107f1a2d`.
Port of `larp-amd` `5414ec2`'s `coherent_views` (upstream credits `blueoutpost/CNF-Larp-linux-amd`);
register row **S14**.

Nothing was launched: no game run, no Wine, no Windows test binary. Host unit tests of the pure
`larp-shader` crate were run (no device, no Wine), and `cargo check --tests` for the Windows target of
`-p larp` in both arms. No game data, no shader dump, no title name in any file or this record.
`AGENTS.md`, `TODO.md`, the work register and the tracker are untouched; nothing merged, pushed or
rewritten. `systemctl --user list-units 'leotux*' --state=active --no-legend` printed nothing before
every cargo command.

## 0. What was ported and why

On the console a thread group runs on one CU, whose vector cache its waves share. On an AMD RDNA
host the group runs on a WGP, two CUs with separate caches, so a read after a group barrier can see
stale bytes the other CU wrote — the report's mouth tearing in the replacement shader the scout
names. The port marks a compute program's UAV **heap** handles globally coherent when it writes UAVs,
runs `s_barrier` and reads views:

| where | what |
|---|---|
| `crates/larp-shader/src/emit/shader.rs` | `Shader::coherent_views: bool`; in `heap_handle`, after the ordered-views OR at the same `props0` site (`shader.rs:740` before this lane), `props0 \| 0x4000` when `coherent_views` and bit `0x1000` (UAV) is set (`bit 14: globally coherent`). |
| `crates/larp-shader/src/emit/lower.rs` (`Lower::new`) | `s.coherent_views = true` when the stage is `HwStage::Cs`, `fixed.writes_uavs`, any `s_barrier`, any `Fields::Image`/`Fields::Buffer` instruction whose name contains `load`, and the gate is on. The same predicate as upstream (which also required its local `writes_uavs`, here already `Fixed::writes_uavs`). |
| `crates/larp-shader/src/emit/lower.rs` (`Lower::written_too`) | After a typed UAV load (`bufferLoad.i32` / `bufferLoad.f32`), a `bufferStore.i32`/`.f32` to index `u32::MAX` with a full mask, past every view, writing 0: makes the handle count as written as well as read. `dxil-spirv` declares a heap UAV handle only read as `NonWritable`, letting Mesa cache/reorder its loads across a group barrier; the store prevents that. |
| `crates/larp-shader/src/emit/mod.rs` | `coherent_views_enabled()` (OnceLock) and `parse_coherent_views`: default on; only the literal `0` (trimmed) disables, as upstream's `!std::env::var("LARP_COHERENT_VIEWS").is_ok_and(\|v\| v.trim() == "0")`. Upstream gates it, so the gate was ported. |
| `crates/larp-shader/src/lib.rs` | `LARP_COHERENT_VIEWS` added to `SWITCHES` (shader cache key). |
| `docs/environment-variables.md` | One row for `LARP_COHERENT_VIEWS`. |
| `crates/larp-shader/src/emit/coherent_views_tests.rs` | Host unit tests: annotation bit, controls, switch parse, written-too store. |

Not touched: root UAVs (`root_uav_handle` annotates directly, not through `heap_handle`) keep their
annotation, as upstream leaves them; SRV/sampler/CBV handles are unchanged because the OR requires
bit `0x1000`.

### Does the coherence mark add anything beyond the base's UAV-fenced barrier?

Our base already lowers `s_barrier` to `dx.op.barrier` with mode `1 | 2 | 8` when the program writes
UAVs (`lower.rs`, the `s_barrier` arm: group wait, shared-memory and UAV fence). That is a **fence**:
it orders accesses at the barrier point inside the memory model. It does not change what
`dxil-spirv` infers about the resource: a heap UAV handle that the module only reads is declared
`NonWritable`, and Mesa/RADV may then keep/reorder its loads across the barrier and miss what another
CU's waves wrote. The `0x4000` annotation is the DXIL **globally coherent** property on the handle,
which `dxil-spirv` consumes when emitting the handle's access qualifiers in SPIR-V; the
`written_too` store makes sure the handle is not classified read-only on top of that. So the two are
not the same mechanism and are not redundant in intent — a fence alone does not mark the load as
observing other CUs' writes.

What is **not verified here**: whether `vkd3d-proton` carries the DXIL global-coherence annotation
(and the written-too store's effect on `NonWritable`) into SPIR-V coherent access semantics in this
build, and whether the mark changes runtime behaviour on our host. That needs Wine and the title or
a SPIR-V dump of a translated program, neither of which a lane may do; it is owed to the Wine gate.
Because the base barrier already exists, the marginal gain may be nil even if carried; the switch
`LARP_COHERENT_VIEWS=0` is the A/B arm.

## 1. Commits

Counts read from `git show --stat`:

| sha | what | files / lines | state |
|---|---|---|---|
| `8577f13c` | `test(shader)`: the annotation test (qualifying compute program with store, `s_barrier` and typed UAV load) and the two controls (no `s_barrier`; `s_barrier` but no view read). No production code. | 2 files, +183 | **RED**: 1 passed, 1 failed (§2) |
| `6ac04fed` | `cherry-pick(shader)`: `Shader::coherent_views`, the `0x4000` OR, the `Lower::new` predicate, `written_too` at both typed-load arms, `LARP_COHERENT_VIEWS` gate and `SWITCHES` entry. | 4 files, +71 / -3 | **GREEN** |
| `a1cbbc97` | `test(shader)`: `LARP_COHERENT_VIEWS` parse/`SWITCHES` test and the `written_too` store test (marked program has `bufferStore.f32` after its typed load; unmarked program does not). No production code. | 1 file, +35 | **GREEN** |
| `47625a77` | `docs`: the `LARP_COHERENT_VIEWS` row in `docs/environment-variables.md`. | 1 file, +1 | — |
| the commit that adds this record | `docs(knowledge-base)`: this lane record. | `git log` / `git show --stat` has it | — |

## 2. The measured RED

Test commit alone on `107f1a2d`, host target (`larp-shader` has no device dependency for these
tests; no Windows test binary was run):

```
$ export PATH="$HOME/.cargo/bin:$PATH"
$ CARGO_BUILD_JOBS=2 nice -n 19 cargo test --locked -p larp-shader --lib coherent_views
...
---- emit::coherent_views_tests::a_compute_program_reading_views_across_s_barrier_marks_its_uav_handles_globally_coherent stdout ----
thread '...' panicked at crates/larp-shader/src/emit/coherent_views_tests.rs:151:5:
a globally coherent UAV handle: ["threadIdInGroup.i32", ..., "createHandleFromHeap",
"handle 0x100b 0x0", "annotateHandle", "rawBufferStore.i32", ..., "barrier",
"rawBufferLoad.f32", ..., "createHandleFromHeap", "handle 0x100a 0x409",
"annotateHandle", "bufferLoad.f32", "binary.i32", "rawBufferStore.i32", ...]

test emit::coherent_views_tests::a_compute_program_without_barrier_or_without_a_view_read_marks_nothing_coherent ... ok
test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 60 filtered out
```

The predicted RED was exactly this: the qualifying program's only heap handles are `0x100b`
(raw UAV store) and `0x100a` (typed UAV load), neither with `0x4000`; the controls pass because
nothing is marked. `0x100b`/`0x100a` show bit `0x1000` (UAV) is present, so the OR site exists to
take `0x4000`.

GREEN after `6ac04fed`:

```
running 2 tests
... marks_its_uav_handles_globally_coherent ... ok
... marks_nothing_coherent ... ok
test result: ok. 2 passed; 0 failed
```

After `a1cbbc97`, the module's four tests pass and the full host lib suite:

```
$ CARGO_BUILD_JOBS=2 nice -n 19 cargo test --locked -p larp-shader --lib
test result: ok. 60 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out
```

(60 passed, 4 ignored; 64 total — the 56 pre-existing passing tests and the 4 pre-existing ignored
tests, plus the four new tests.) The measured GREEN ops for the marked program carry
`handle 0x500b 0x0` and `handle 0x500a 0x409`, and `bufferStore.f32` between the typed
`bufferLoad.f32` and the following store.

## 3. Gates run, with results

Environment per the common lane brief: rustup `1.98.1-x86_64-unknown-linux-gnu`, `cargo-xwin` `LIB`,
`scripts/clang-cl-xwin`, `lld-link`, `CARGO_BUILD_JOBS=1`, `nice -n 19`.

| command | result |
|---|---|
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, **0 warnings**, `Finished dev profile ... in 5m 30s` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests --features diagnostics` | exit 0, **0 warnings**, `Finished dev profile ... in 1m 04s` |
| `cargo test --locked -p larp-shader --lib` (host) | `test result: ok. 60 passed; 0 failed; 4 ignored; 0 measured; 0 filtered out` |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 files OK (totals: 8+4+4+7+3+2+2+3+2+2+11 tests) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |

## 4. Cache-key and operational notes

Changing `crates/larp-shader/src/emit/{lower,mod,shader}.rs` and `lib.rs` changes
`larp_shader::sources()`' digest (the cache's translator identity), and `LARP_COHERENT_VIEWS` is in
`SWITCHES`; **shader cache keys change, so the first launch does a full recompile**. That is
recorded here for the launcher/run expectations and is not a regression to investigate. A run can
disable the mark with `LARP_COHERENT_VIEWS=0` for the A/B; the switch value is part of the key, so
the two arms do not share entries.

## 5. What could not be verified / owed

- **Windows test binaries**: none built or run, per the lane rules. The `#[cfg(windows)]` GPU tests
  in `emit::buffer_tests` (and any DXIL validation that needs `dxil.dll`) are owed to the
  orchestrator's Wine gate; our new tests are host translation tests and validate the emitted
  annotation/props through the recorder, not a device.
- **`vkd3d-proton` carrying DXIL global coherence into SPIR-V**: unverified here, as the brief says
  it cannot be. The port emits the DXIL property and the written-too store; whether the host's
  compiler/driver honours them (and whether the base `s_barrier` UAV fence already sufficed) needs
  the Wine gate / a SPIR-V inspection.
- **No FPS or frame-time claim**: no game run was made; S14 is a correctness port and the switch is
  the A/B if the mark is measured.
