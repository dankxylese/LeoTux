# Lane s4-fence-init — a CPU fence wait does not bring the device up

Branch `lane/s4-fence-init`, worktree `worktrees/s4-fence-init`, cut from master `3138e4eb`. Brief: port
upstream `88394f66` (#6123), *avoid initializing the D3D12 device during early CPU fence waits* — two
functional lines on the startup/first-frame path: `settle_now` reads the host through
`host_if_initialized()` instead of `host()`.

Nothing was launched, no Windows test binary was run, no game data was read or written. `larp-gpu` is the
Windows target only, so its tests were **compiled** (`cargo check --tests`) and the behaviour was measured
**off-target at the decision** (§2). `AGENTS.md`, `TODO.md`, the work register and the run tracker are
untouched; nothing merged, pushed or rewritten; the main checkout was not touched.

## 1. The change

`crates/larp-gpu/src/host.rs`, `settle_now`: `host()` is `HOST.get_or_init(create)` — asking for it
creates the device. A fence wait that arrives before anything has asked for the host therefore *started*
device creation, and then waited on it, in order to settle a line that with no host holds nothing.
`host_if_initialized()` answers `None` without touching the cell, so the guard fails closed: no host, no
flights, nothing to settle, and the wait returns without the device and without the submission lock.

Every settled flight is one the host made, so nothing that had work in the air changes: the settle path
`late()` → cell → lock → `Host::settle` is the same after the cell answers `Some`.

The file's other `let Some(host) = host() else` guards are `relay_worker` (the lander thread, which must
bring the device up) and `note_texture` (`LARP_NOTE_BUFFERS`' line on a texture being made, which reads the
device for the resource's allocation size); neither is on a fence-wait path — a fence wait reaches neither
function — and upstream changes neither, so this lane does not either.

Fidelity: every added and removed line was checked against upstream's post-image and pre-image (`88394f66`
in the read-only clone, 31 removed lines): 70 added lines, of which **68 are upstream's verbatim** and the
2 others are one comment inside the test saying what the assertion does not read (§2). Nothing else
differs. The port is a byte-for-byte subset of upstream's diff for these hunks, including the
`alone_in_process` extraction of `meter_tests`' run-alone machinery (`LARP_METER_TEST_ALONE` goes; the
marker is `TEST_ALONE_OF`).

## 2. The test and the measured RED

**Test: `initialized_host_tests::early_fence_wait_does_not_create_a_host`** (binary path
`host::initialized_host_tests::early_fence_wait_does_not_create_a_host`).

It runs in a process of its own (`alone_in_process`, `TEST_ALONE_OF`, `LARP_GPU_TIMING=0` so that `late()`
is true), and asserts three things in order: `late()` is true; the host cell is empty; and after
`settle_for_fence()` it is **still** empty, with the message *a CPU fence wait initialized D3D12*.

Why the cell is a device-creation probe and not a proxy: `HOST` is written only by `host()`'s
`get_or_init` (and `create()` is called from nowhere else). The only other reader of the cell,
`host_cell()`, is handed to `queue::drop_pix_with_cell` and neither sets nor clears it. And `host()` fills
the cell on failure too —
`Err` becomes `Some(None)` — so `HOST.get().is_none()` is false whether creation succeeded or failed: the
test cannot pass on a device-less machine by making no device. That is the shape upstream shipped, and it
is the stronger of the two assertions available without a counter seam in production.

What it does **not** read: only that the cell was untouched. An early `return` added above `settle_now`'s
guard would leave the cell untouched and the test green, so the test pins "a fence settle initializes no
host", not "the guard is `host_if_initialized()`" — the call site itself is review-only. That sentence is
also a comment beside the assertion (one line of this lane's own, upstream has none), so an editor reading
the test sees the limit where the assertion is.

**The crate's own test was compiled, not run** — a lane may not execute a Windows test binary, so its
RED/GREEN are the orchestrator's. The command and the expected RED text are in §6.

**The RED was measured off-target, at the decision.** A Python harness outside the tree takes `settle_now`
**out of the file by line range** at a given commit (never retyped), drops it beside stubs of the four
things it calls — `late()`, `host()`, `host_if_initialized()`, `submitzones::within` — and counts how many
times the host cell was initialised by one fence settle. `host()` is stubbed in the file's own shape,
`HOST.get_or_init(create)`, and `create()` always succeeds, so the model is a machine *with* a device: the
harsher model, since a failing `create()` fills the cell as well.

Before (`3138e4eb`, lines 7575-7586):

```
settle_now taken from 3138e4eb lines 7575-7586
host cell initialized: true
device creations by one fence settle: 1
the cell is 1 creation(s) after settle_now
```

After (`94bbd83f`, lines 7575-7588):

```
settle_now taken from 94bbd83f lines 7575-7588
host cell initialized: false
device creations by one fence settle: 0
the cell is 0 creation(s) after settle_now
```

That is the behavioural RED: one fence settle made a device, and now makes none. What it does **not** prove
is in §5.

**The gate really sees `#[cfg(test)]`.** A `cargo check` can prove nothing about test code, so the module
was probed: a deliberate `let _gate_probe: () = 1u8;` as the first line of the test body read

```
error[E0308]: mismatched types
error: could not compile `larp-gpu` (lib test) due to 1 previous error
EXIT=101
```

and the probe was removed before the commit. So the `--tests` arm compiles the module the test names live
in, and a green arm says the test's names and shapes are real.

## 3. Commits

| commit | what |
|---|---|
| `0a51c786` | `test(gpu/host)`: the test, plus `alone_in_process` (one run-alone helper for the whole binary; `meter_tests` moves onto it). No production change — the tree compiles, and by §2's measurement the behaviour it pins is what the old production does, not what the test asks for |
| `94bbd83f` | `fix(gpu/host)`: the two functional lines and their comment |
| this round's fixes | the verifier's two notes, both prose: the guard census in §1 named one of the file's two other `host()` guards (it has `note_texture` and `relay_worker`), and the test says in its own comment what its assertion does not read (§2). No production change |
| this record | `docs(knowledge-base)`: this file |

## 4. Gate

From the worktree root, with the xwin environment exported (`CC_x86_64_pc_windows_msvc` = `CXX…` =
`scripts/clang-cl-xwin`, `AR…=llvm-lib`, `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link`, the three
`$X/…` `LIB` paths, `PATH` with `~/.cargo/bin` first), `CARGO_BUILD_JOBS=1 nice -n 19`.

`rustup run 1.98.1-x86_64-unknown-linux-gnu cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests`

| tree | arm | log | result |
|---|---|---|---|
| `0a51c786` (test only) | `--tests` | test-commit | `Checking larp-gpu v0.1.0` … `Finished dev profile in 2.88s` — `EXIT=0` |
| working tree at this record, after the comment and the prose fixes | `--tests` | notes-tests | `Checking larp-gpu v0.1.0` … `Finished in 3.73s` — `EXIT=0` |
| same | plain library arm (no `--tests`) | notes-lib | `Checking larp-gpu v0.1.0` … `Finished in 3.24s` — `EXIT=0`, no warnings |
| same | `--tests --features diagnostics` | notes-tests-diag | `Checking larp-gpu v0.1.0` … `Finished in 4.43s` — `EXIT=0` |
| same | `--features diagnostics` (library) | notes-lib-diag | `Checking larp-gpu v0.1.0` … `Finished in 12.44s` — `EXIT=0` |
| `--tests`, deliberate `let _gate_probe: () = 1u8;` in the test body | wiring probe | cfgtest-probe | `error[E0308]` … `could not compile larp-gpu (lib test)` — `EXIT=101` |
| `--tests --features diagnostics`, same probe | wiring probe | diag-probe | `Checking larp-gpu` … `error[E0308]` … `could not compile larp-gpu (lib test)` — `EXIT=101` |

`diagnostics` is not a default feature, so the four arms are two feature sets × (`--tests`, library).

The two wiring probes are why the green arms are believed: a `cargo check` proves nothing about
`#[cfg(test)]`, so a deliberate type error was planted inside the new test in each feature set — both
answered `E0308` out of `lib test`, and both were removed before the commit. (`cargo`'s output was also
seen naming only the build-script unit on the worktree's cold run and once on the diagnostics arm; a `touch`
of the file and the probe made it print `Checking larp-gpu` both times. A check whose log does not name the
crate is not evidence of a green either way — the probe is.)

The plain arms matter here (a helper read only by tests warns in the library build): `alone_in_process` is
`#[cfg(test)]` in full, so the library builds are untouched by it.

## 5. What could not be verified

- **The crate's own test, run.** Compiled only — a lane may not run a Windows test binary. Nobody has read
  `1 passed` for `early_fence_wait_does_not_create_a_host`, and its `alone_in_process` re-spawn (a child
  process with the marker, `--exact`, `--test-threads=1`) has never executed here. §6 is the one-liner.
- **That the harness's model is the real call graph.** The extraction proves what `settle_now`'s own text
  decides, with stubs; it does not prove that a real device creation is what the old line paid for, nor
  what it cost. The crate's test is the gate for that, and the run (§6) is the field evidence.
- **The `meter_tests` move onto `alone_in_process`.** Test-only plumbing, byte-identical to upstream, but
  its suite cannot run here: whether `meter_tests`' 11 tests still pass on a device machine is a gate
  result, not a reading of the diff.
- **`--features diagnostics` arm** — `EXIT=0` on both its shapes (§4), and the arm's wiring proved by a
  deliberate type error in the same feature set.
- **Cost.** That the device is created later rather than never, and that the later creation does not land
  on a worse path, is a run's answer, not this lane's.

## 6. What a run must read

- **Time to first frame does not regress.** The same settings, the same scene, against the previous run:
  the run harness's frame mean and worst frame (`scripts/larp_run.py` over the run log) plus the entry's
  own first-frame figure in the log. Expected: unchanged. This lane removes work from the startup path, so
  a regression is not this line's — read it as noise or as another change.
- **No fence wait stampedes device creation at start.** `host device: D3D12 device made` (INFO, once per
  creation) must appear **exactly once** in a run, and it must no longer appear before the first
  submission — the first thing that needs the device is now the first thing that makes it, and the fence
  waits before it settle an empty line instead. Two or three of those lines is the defect this lane exists
  to prevent; zero is a device that never came up.
- A `host device: no D3D12 device` line (logged on a failed creation) must be no more frequent than before:
  it used to be reachable from the first fence wait, and now only from the first thing that needs the
  device.
- For the orchestrator, the crate's own test:

  ```
  CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine cargo test --locked -p larp-gpu --lib \
    --target x86_64-pc-windows-msvc -- --exact \
    host::initialized_host_tests::early_fence_wait_does_not_create_a_host --test-threads=1
  ```

  Green is `running 1 test` / `1 passed`. On the pre-fix tree (`3138e4eb` plus `0a51c786` alone) the same
  command must panic with `a CPU fence wait initialized D3D12`; that is the RED this lane could not run.
