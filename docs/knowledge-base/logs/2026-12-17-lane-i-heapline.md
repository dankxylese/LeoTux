# Lane i-heapline — the heap's buffer-view line readable in release, with a gauge of slots holding one now

Branch `lane/i-heapline`, worktree `worktrees/i-heapline`, from master `107f1a2d`.

Nothing was launched: no game run, no Wine, no Windows test binary. `cargo check --tests` for the Windows
target was run in both arms; the `heapline` unit tests are compiled there and owed to the orchestrator's
Wine gate. No file outside the worktree was touched, and nothing was merged, pushed or rewritten.

## 0. The item, the line, and what is actually in master

The register row I-HEAPLINE names the heap line's level and the CBV counters:

> it is `debug` and `LARP_LOG` is capped at `info` in release builds, so the CBV counters were only
> readable through a throwaway build; and the counters are event counts, not a gauge of slots holding a
> descriptor.

What the tree at `107f1a2d` has:

- The line is the `tracing::debug!("heap buffer views picked by index per frame: ...")` in
  `crates/larp-gpu/src/host.rs` (`Meter`'s five-second report, at `16109` before this lane). It carries
  the per-frame pass figures `picked`, `picked_ms`, `picked_views`, `picked_copies` and three cumulative
  event counters: `PLACED_TEXTURE_SLOTS`, `OBJECT_TEXTURE_SLOTS`, `REFUSED_VIEWS` ("so far").
- **The CBV counters are not in master.** `CBV_SLOTS`, `CBV_UNMADE`, `WIDE_STRIDES` and the probe's
  `CBV_MADE` were on `lane/s13-cbv-slot` / `lane/s13-fix` / `lane/cbv-make` and the throwaway probe
  `41f48b0f`; s13 and its repairs were reverted at `9df63837` and master does not carry them (`git grep`
  finds none). The 2026-12-14 log's note (`cbv`/`cbv_made`/`cbv_unmade`) describes that branch, not
  the current tree.

So this lane fixes the level of the line master has and adds the gauge master can cheaply give, and
says below why the CBV gauge itself is not a master change.

## 1. What changed

| where | what |
|---|---|
| `crates/larp-gpu/src/heapline.rs` | The line's new home: `on()` (`LARP_HEAP_LINE=1`, read once; a startup INFO line names the switch when it is on), `enabled_of`, `Figures`, `text`, `line`. `line` prints at INFO when the switch is on, else at DEBUG only where the build enables DEBUG (`tracing::enabled!` keeps the release-off path from formatting the text). It is the five-second report, not a per-frame line. |
| `crates/larp-gpu/src/host.rs:16109` | The report builds `heapline::Figures` and calls `crate::heapline::line(...)`; the line's wording is otherwise unchanged. |
| `crates/larp-gpu/src/descriptor.rs:374` | `buffer_slot_gauge() -> (usize, usize)`: over the shader-visible view heaps made so far, sums `HostHeap::buffer_slot_count()` (the length of the `HostHeap::buffers` `BTreeSet`, i.e. title slots holding a buffer view **now**) and `HostHeap::title_slot_count()` (the heap's fitted title slots). |
| `crates/larp-gpu/src/descriptor/host.rs` | `HostHeap::buffer_slot_count` is no longer `#[cfg(feature = "diagnostics")]`; `HostHeap::title_slot_count` added. |
| `docs/environment-variables.md` | New `LARP_HEAP_LINE` row: `1` turns the line to INFO in a release build too; the row shows the line's shape and names the gauge. |

The line now reads (example figures):

```
heap buffer views picked by index per frame: 2.5 passes, 0.4 ms, 12 buffer views looked at, 1 host copies refreshed; title slots holding a buffer view now: 7 of 100; texture slots written so far: 4 placed, 1 of objects; buffer views left null as the host would refuse them, so far: 0
```

### The gauge half, and why CBV needs more than this lane

- The cheap gauge is real: `HostHeap::buffers` is a per-slot `BTreeSet<u32>` already maintained by
  `note_buffer` (insert on a buffer view, remove when the slot stops holding one). Its length is the
  current count of title slots holding a buffer view — a state, not an event — and the title count gives
  the population it is counted against. This is the gauge the line's own subject (heap-picked buffer
  views) was missing.
- A **CBV** gauge (how many slots *currently* hold a `View::Constant` descriptor, and how many of those
  are non-null) cannot be read from master: the CBV line and its counters were s13's and are reverted;
  master keeps no per-slot CBV state. Adding one would mean a per-slot set for constants in
  `note_buffer` (a hot path every descriptor write takes, with its own lock or a second set under the
  buffers lock) — a change to the descriptor bookkeeping that belongs with the s13 line, if s13 is ever
  revisited. `placed` / `objects` / `refused` likewise stay cumulative events because master does not
  record the previous kind of a slot that was overwritten, so a current count for those kinds needs the
  same per-slot state. That is more than this lane, and the record says so rather than inventing a
  counter that only looks like a gauge.

## 2. Commits

Counts from `git show --stat`, not remembered:

| sha | what | files / lines | state |
|---|---|---|---|
| `ad0bdae1` | `test(larp-gpu)`: the `heapline` module's three tests — the gauge clause (`held of title now`), a zero gauge, and `LARP_HEAP_LINE` taking only `1`; `mod heapline` declared in `lib.rs`. No production code. | 2 files, +57 (`heapline.rs` +55, `lib.rs` +2) | **RED** (measured below) |
| `000b99c3` | `fix(larp-gpu)`: the switch and formatter, the gauge accessors and `buffer_slot_gauge`, and the report calling them. | 4 files, +108 / −9 (`descriptor.rs` +20, `descriptor/host.rs` +5/−1, `heapline.rs` +71, `host.rs` +12/−8) | **GREEN** |
| `f41dc074` | `docs(environment-variables)`: the `LARP_HEAP_LINE` row. | 1 file, +1 | — |

The record's own commit is not named here; `git log` has it.

### The measured RED

`cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` on `ad0bdae1` alone:
**exit 101**, 6 errors — `error[E0425]: cannot find type Figures in this scope`,
`error[E0422]: cannot find struct, variant or union type Figures`, `cannot find function text` (twice),
`cannot find function enabled_of` (twice); 1 warning (the then-unused `use super::*`). The test target
does not build on the pre-fix tree, as predicted.

## 3. Gates, as measured

All cargo ran with the brief's cross-compile env, `CARGO_BUILD_JOBS=1`, `nice -n 19`, and with
`systemctl --user list-units 'leotux*' --state=active --no-legend` empty before each invocation.

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` (RED commit) | exit 101, 6 errors, 1 warning |
| the same on `000b99c3` | **exit 0**, `Finished in 43.77s`, no warnings |
| the same with `--features diagnostics` | **exit 0**, `Finished in 1m 10s`, no warnings |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | **exit 0**, `Finished in 3m 52s`, no warnings |
| the same with `--features diagnostics` | **exit 0**, `Finished in 47.70s`, no warnings |
| `git diff --check` | exit 0 |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all pass (run before the record commit) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |

## 4. What could not be verified

- **The three tests in `crates/larp-gpu/src/heapline.rs` were compiled, not run**: the `larp-gpu` suite is
  the Wine gate's. Their counts and pass are owed to the orchestrator.
- **No release run read the line.** `LARP_HEAP_LINE=1`'s INFO line and the gauge's live figures are
  verified by reading the code, the docs row and the compiled line text, not by a launch (none is allowed
  in this lane). The first reading should show the line once per five-second report when the switch is
  set, and no extra line in a default release run.
- The CBV gauge itself is unaddressed on master for the reason in §1; I-HEAPLINE's CBV half stays open
  until s13's slot state is back on the tree or a per-slot constant-kind set is added deliberately.
