# Lane s36-l3-scriptprobe — read-only `script_call` tick prototype (LARP_SCRIPT_PROBE)

Branch `lane/s36-l3-scriptprobe`, worktree `worktrees/s36-l3-scriptprobe`, base
master `f16274e6` (s36 L1+L2 merged). Brief: `run-dirs/fleet/s36/s36-l3-scriptprobe-brief.md`;
common brief `run-dirs/fleet/s36/2026-12-22-lane-brief-common-s36.md`; findings
`run-dirs/fleet/s36/s36-l3-scriptprobe-findings.md`. Reference read-only at
`../pengvin/crates/pengvin-runtime/src/script_hook.rs`.

Nothing was launched: no title, no Wine, no Windows test binary, no `play.sh` / `linux/run.sh`.
No game data, no keys, no title or publisher names. `cargo check` (Windows target) and host
`cargo test -p larp-game` only; no build, merge, push or history rewrite. `crates/larp-shader`
untouched; `TODO.md`, the register, the tracker and `performance.jsonl` untouched.

## 1. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `1cafba53` | `test(game,larp): the script probe's gate, handler scan, Context feeder and switch` | 4 files, **286 insertions(+)** — `crates/larp-game/src/script_probe.rs` (new, tests only), `crates/larp-game/src/lib.rs` (+`pub mod script_probe;`), `apps/larp/src/script_probe.rs` (new, tests only), `apps/larp/src/main.rs` (+`mod script_probe;`) |
| `ac1e5bef` | `feat(game): script probe's pure pieces — tick gate, find_handlers port, Context feeder` | 2 files, **312 insertions(+), 6 deletions(-)** — `crates/larp-game/src/script_probe.rs` (`Skip`, `Gate`, `decide`, `selected`, `Context`, `Cells`, `call`, `f`, `unpack`, `pdata_functions`, `find_handlers`, `handler_shape`, `verify_handlers`), `crates/larp-game/src/hooks.rs` (`NATIVE_PLAYER_PED_ID`, `NATIVE_GET_ENTITY_COORDS`, `NATIVE_GET_VEHICLE_PED_IS_USING`, used by `SCRIPT_HOOK_NATIVES`) |
| `01a2654a` | `feat(larp): read-only script_call probe — LARP_SCRIPT_PROBE detour, TLS block accessor, three getter calls` | 6 files, **484 insertions(+), 27 deletions(-)** — `apps/larp/src/script_probe.rs` (install gate, `find_handlers` re-scan and expected-RVA check, detour, tick gate, three getter calls, logging, counters), `apps/larp/src/hooks.rs` (`title_tls_block` now wraps the loader's), `apps/larp/src/run.rs` (install before title code runs, report at exit), `crates/larp-loader/src/tls.rs` (`pub fn title_tls_block`), `crates/larp-loader/src/lib.rs` (export), `crates/larp-loader/src/tls_watch.rs` (`title_block` reuses the loader's) |
| `21687bd8` | `chore(manifest,docs): classify LARP_SCRIPT_PROBE runtime-only and document it` | 2 files, **6 insertions(+)** — `crates/larp-gpu/src/pipeline/manifest.rs` (`RUNTIME_ONLY` with a comment, and `CODE_READS`, the latter removed by `e36fe79b`), `docs/environment-variables.md` (one row) |
| `3a69059c` | `test(scripts): the script probe's lines are not host lines` | 1 file, **11 insertions(+)** — `scripts/tests/test_larp_run.py` (`malformed_lines` stays 0 for `larp::script_probe` INFO lines) |
| `89a0bc89` | `test(game,larp): pin the script_call hook's six-argument signature and forwarding` | 2 files, **59 insertions(+)** — `crates/larp-game/src/script_probe.rs` (two tests), `apps/larp/src/script_probe.rs` (compile-time signature pin) — verifier 1, test first |
| `0c063d90` | `fix(larp,game): script_call hook takes and forwards its sixth argument ([rsp+30h], u32)` | 2 files, **41 insertions(+), 6 deletions(-)** — `crates/larp-game/src/script_probe.rs` (`ScriptCall` type, `forward`, the six-argument doc with the disassembly offsets), `apps/larp/src/script_probe.rs` (hook's sixth `e: u32`, calls `forward`) |
| `e36fe79b` | `chore(manifest,docs): LARP_SCRIPT_PROBE only in RUNTIME_ONLY (apps-read); docs row states the 6 arguments and TLS write` | 2 files, **1 insertion(+), 2 deletions(-)** — `crates/larp-gpu/src/pipeline/manifest.rs` (drop from `CODE_READS`), `docs/environment-variables.md` |

The lane-record commit's own stat is not listed here (a commit cannot cite its own stat), and
neither is this record-fix commit's: `89a0bc89`..`e36fe79b` above are the verifier-1 fixes, and
this text corrects the record under a later commit whose own stat a commit cannot cite.

## 2. Measured RED (tests first)

- Host `cargo test --locked -p larp-game --lib --no-run` at `1cafba53`: predicted unresolved
  `crate::script_probe` items (`E0425`/`E0432`/`E0433`); measured **54 errors**
  (`E0422`, `E0425`, `E0432`, `E0433`), `could not compile larp-game (lib test)`, exit **101**.
- Windows `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` at
  `1cafba53`: predicted unresolved `super::probe_asked_from`; measured
  `error[E0432]: unresolved import super::probe_asked_from` at `apps/larp/src/script_probe.rs:7:9`,
  `could not compile larp (bin "larp" test)`, exit **101**.
- After `ac1e5bef` / `01a2654a`: both arms exit 0 (section 3).
- Verifier-1 fix, at `89a0bc89` (tests only): predicted unresolved `forward` / `ScriptCall`;
  measured host `cargo test --locked -p larp-game --lib --no-run`:
  `error[E0425]: cannot find function forward in this scope`, exit **101**; Windows
  `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`:
  `error[E0425]: cannot find type ScriptCall in module larp_game::script_probe` at
  `apps/larp/src/script_probe.rs:478:41`, exit **101**. After `0c063d90`: both exit 0.

## 3. Gates (in the worktree, final tree)

Environment per the common brief: `PATH` with `$HOME/.cargo/bin`, `CC`/`CXX`
`scripts/clang-cl-xwin`, `AR=llvm-lib`, linker `lld-link`, `LIB` from
`~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`, `nice -n 19`, `rustup run
1.98.1-x86_64-unknown-linux-gnu`, `--locked`.
`systemctl --user list-units 'leotux*' --state=active --no-legend` was empty before every cargo
command.

- `cargo check --locked -p larp-game --target x86_64-pc-windows-msvc --tests`: **exit 0**,
  0 errors, 0 warnings (`Finished dev profile`).
- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`: **exit 0**,
  0 errors, 0 warnings.
- The same `-p larp` arm with `--features diagnostics` appended: **exit 0**,
  0 errors, 0 warnings.
- Host `cargo test --locked -p larp-game --lib` (pure crate, no Wine/Windows): **76 passed,
  0 failed**, 20 of them the `script_probe::tests` (gate cases: first call, same frame twice,
  nested on this thread and on the TLS thread, null thread, no TLS, VM not ready, no instance,
  no script; `selected` switch-off; three ids in the table; `Context` size/align/offsets; `Cells`
  alignment and zero-filled tail; `call` with `extern "win64"` fake handlers for `retc = 2` and
  `retc = 0` (null `ret`); `unpack`; `find_handlers` unique/missing shape/repeated id/outside
  `.pdata`; `pdata_functions`; `verify_handlers`; `forward` passing all six arguments to an
  `extern "system"` six-argument probe; a six-argument `extern "win64"` probe reading its last
  two arguments).
- Docs and no-game-data checks (`python3 -I`): 11 of 11 `tests/test_*.py` files pass
  (check_no_game_data 8, cli_flags 4, design_rows 4, links 7, list_items 3, pr_template 2,
  repeated_lines 2, repo_paths 3, table_ids 2, table_rows 2, run_log 14);
  `python3 -I scripts/check_no_game_data.py` exit **0**;
  `python3 -I scripts/tests/test_larp_run.py` **67 tests OK** (the new
  `test_parse_ignores_the_script_probe_lines` included).

Owed to the orchestrator / Wine gate (not run here; they are claims until then):

- `apps/larp` unit tests `the_script_probe_switch_is_off_by_default` and
  `the_hook_has_the_title_script_call_signature` (the binary needs Windows; a Windows test binary
  may not be run in this lane). The second is a compile-time assignment to
  `larp_game::script_probe::ScriptCall`, so the Windows `-p larp --tests` cargo check here already
  enforces the hook's six-parameter shape; the equivalent switch-off decision (`selected`) and its
  table-presence check are host-tested in `larp-game`.
- `larp-gpu` manifest guard tests (`every_switch_our_launchers_export_is_classified`,
  `every_switch_the_crates_read_is_classified`, `the_code_side_list_names_the_known_reads`,
  `two_configs_differing_only_by_a_launcher_knob_share_the_identity`): `larp-gpu` does not compile
  on the Linux host (`windows-future` fails, `E0425`), so only the `-p larp` cargo-check arms
  compiled the manifest here.
- The installed detour itself: the `LARP_SCRIPT_PROBE=1` run (first-tick line, 60-frame tick
  lines, counts line) is the orchestrator's.

## 4. What changed

- `crates/larp-game/src/script_probe.rs` (new): the pure pieces. `decide(&Gate) -> Result<(), Skip>`
  is the `script_call`-site tick gate: null thread, TLS block present, `TLS_VM_READY` non-zero,
  not nested (no `script_call` under way on the thread or on the TLS current thread), instance
  non-null, script id non-zero, frame not the last ticked. `selected(asked, hook)` is the install
  decision: `None` when the switch is off (no scan, no detour). `ScriptCall` is the title
  `script_call`'s six-argument `extern "system"` signature and `forward` calls the moved
  prologue with all six arguments (section 4's correction). `Context`/`Cells`/`call` copy the
  reference's `{args, ret, argc, retc}` layout (24 bytes, 8-byte aligned) and 16-cell 16-byte
  aligned storage, `ret` null when `retc == 0`. `find_handlers`/`handler_shape`/`pdata_functions`
  are the reference's algorithm ported as is (same error texts);
  `verify_handlers` checks each `Ok(rva)` equals the expected RVA.
- `crates/larp-game/src/hooks.rs`: the three getter ids as public constants, used by
  `SCRIPT_HOOK_NATIVES`.
- `crates/larp-loader/src/tls.rs`: `pub fn title_tls_block() -> Option<usize>` (`gs:[0x58]` then
  `[array + 8 * index]`, null-checked); exported from `lib.rs`; `tls_watch.rs::title_block` and
  `apps/larp/src/hooks.rs::title_tls_block` now call it (no third copy).
- `apps/larp/src/script_probe.rs` (new): `install(blake3, base, info)` checks
  `LARP_SCRIPT_PROBE` (`larp_core::switch::asked_in`; unset/off/unknown stays off), takes the
  build's `script_hook`, then `place` reads `.text` and `.pdata` from the mapped image, runs
  `pdata_functions` + `find_handlers` for the three ids, `verify_handlers` against the table
  (a mismatch logs `warn!` and installs nothing), stores the `Probe` (offsets, `THIS_SCRIPT`
  address, the three handler addresses) and places `larp_loader::detour(base + script_call.rva,
  entry, rip_relative, hook, &ORIGINAL)`.
- The hook (`extern "system"`, six arguments: `rcx` thread, `rdx`, `r8d`, `r9`, `[rsp+28h]`
  destination, `[rsp+30h]` 32-bit capacity) counts every call, runs `tick` inside `catch_unwind`
  (a panic logs once and still runs the original), then calls `larp_game::script_probe::forward`
  to run the moved prologue with all six arguments unchanged.
- `tick` reads `FRAME_NUMBER` and `PLAYER_PED` (raw), the TLS block (`larp_loader::title_tls_block`),
  `was = *(block + tls_script_thread)`, `vm_ready`, `THREAD_CALLS` on `thread` and on `was`,
  `instance`, `instance_id`, gates with `decide`, guards re-entry (`TICKING`), sets the TLS
  current thread/id as the reference's `ScriptContext` does, calls `THIS_SCRIPT` (must find the
  script, id non-zero), claims the frame with a `compare_exchange` on `LAST_TICK_FRAME`, then
  calls only `PLAYER_PED_ID` (no args, 2 result cells) -> `GET_ENTITY_COORDS(ped, true)`
  (`[ped0, ped1, 1]`, 2 cells) -> `GET_VEHICLE_PED_IS_USING(ped, 0)` (`[ped0, ped1, 0]`, 2 cells)
  and restores the TLS on return. No native that writes game state.
- Logging at `info!` on the `larp::script_probe` target, message prefixed `script probe:`:
  `first tick` (frame, `player_ped`, `thread_calls`, `instance_id`, `script_id`, `tls_block`),
  `tick` at most once per 60 frames (frame, raw ped `lo:hi`, coords `(x, y, z)` two decimals,
  raw vehicle `lo:hi`; `none` when the ped is null), and `counts` (calls seen, ticks, nested /
  same-frame / null-thread / no-TLS / VM-not-ready / no-instance / no-script skips) at 600 ticks
  and at exit (`run.rs` calls `report()`).
- `crates/larp-gpu/src/pipeline/manifest.rs`: `"LARP_SCRIPT_PROBE"` in `RUNTIME_ONLY` only (with
  a comment); it is read in `apps/larp` (not `crates/*/src`), so it is not in `CODE_READS`
  (`e36fe79b` removed the line `21687bd8` had added; `LARP_HOST_NAME`, `LARP_NO_MODS` and
  `LARP_VIEW_LIMIT` are the same case). `docs/environment-variables.md`: one row.

### Correction (verifier 1): `script_call` takes six arguments

The first version of this record said the detour hook forwarded "five arguments ...
`[rsp+28h]`" and called that "every argument". That was wrong: the retail `script_call`
(`title+0x3de_1f10`) takes **six** arguments — four in registers and **two on the stack**.

Measured from the read-only retail executable (`.text` file offset = RVA - 0xC00) and its
`.pdata` entry `0x3de1f10..0x3de20ce` (the whole body lies in this range):

- Prologue: 7 pushes (`r15, r14, r12, rsi, rdi, rbp, rbx` = 0x38 bytes) then `sub rsp, 30h`,
  so the body's `rsp` is `entry_rsp - 0x68`.
- 5th argument: `0x3de1fc5  mov 0x90(%rsp), %rdi` = `[entry_rsp+0x28]`, a pointer held in `rdi`
  and used as the `memcpy` destination at `0x3de208a` (`mov %rdi, %rcx`).
- 6th argument: `0x3de2071  mov 0x98(%rsp), %edx` = `[entry_rsp+0x30]`, a 32-bit count used at
  `0x3de2078..0x3de2094` to size the output copy (`r8 = edx*8`, `cmovbe` against the bytes the
  interpreter wrote, `call 0x5f40560` = `memcpy(dest = arg5, src, len)`).
- No third stack argument: the next incoming slot would be `[entry_rsp+0x38]` = `0xa0(%rsp)`;
  the body never reads it (the only other `%rsp` access is the frame-local store
  `0x3de20ae  movl $0xffffffff, 0x20(%rsp)`, inside its own frame).

The hook forwards all six (`rcx`, `rdx`, `r8d`, `r9`, `[rsp+28h]`, `[rsp+30h]`) through
`larp_game::script_probe::forward`, whose signature is the `ScriptCall` type
(`unsafe extern "system" fn(usize, usize, u32, usize, usize, u32) -> usize`). The apps test
`the_hook_has_the_title_script_call_signature` pins the hook to that type at compile time, and
the host tests `forward_passes_all_six_script_call_arguments` and
`a_win64_six_argument_callee_reads_the_last_two_from_the_stack` cover the forward path and the
two stack arguments.

## 5. Script-lock finding (for L4)

The reference's `tick()` does **not** take the script lock around ordinary route native calls:
`Lock_Enter`/`Lock_Leave` (`0x4b40`/`0x4d9_dab0`, `SCRIPT_LOCK 0xaad_44e0`) are used only by
`ScriptLockMark::take()`/`restore()` (1) around `mods::tick` / `notify_script_observers` in
`tick()`, to restore depth the mods' work left held, and (2) inside `call_title_guarded`, the
fault-recovery wrapper for title-function calls. `route::call` -> `Natives::call` invokes the
handler directly. Its guard is that the tick runs only at the outermost script entry on the
script thread (our gate: `THREAD_CALLS == 0` at this site) and one tick per frame. L4 should
keep that discipline rather than inventing a lock acquisition; if a native can be called while a
script lock is held by the title, the reference does so too. One title function the probe does
call, `THIS_SCRIPT`, takes the lock itself: `0x4f61f4a` calls `0x4b40` (`Lock_Enter`) and its
release path calls `0x4d9_dab0` at `0x4f61ffc`; the lock counts its owner's re-entries, so the
call is safe on the script thread (the reference calls the same `THIS_SCRIPT` from its tick
path).

## 6. Gate note on `THREAD_CALLS` (the brief's parenthetical)

Disassembly of `script_call` (`0x3de_1f10`) shows `incl 0x60(%rsi)` at `+0xd2`, after the
displaced 14-byte prologue our hook replaces, and `decl 0x60(%rsi)` at `+0x190`. At the
`script_call` entry hook an outermost call therefore reads `THREAD_CALLS == 0`. The reference's
`THREAD_CALLS == 1` form belongs to its `script_interpret` hook site (where `script_call` has
already incremented). The port uses the reference's own `script_call`-site branch:
`!running(thread) && !running(was)` (its `Nested` skip), which is the same "outermost, not
recursive" condition for this site. `THIS_SCRIPT` reads `TLS_SCRIPT_THREAD`; it is called after
the TLS current thread/id are written, as the reference does on its tick path.

## 7. Notes for the fresh-context verifier

- Check the gate order and the claim that the `script_call` entry reads `THREAD_CALLS == 0`
  (section 6) against the reference and the disassembly.
- Check the `Context` feeder: `argc` = number of u64 cells, a ped is two cells, `PLAYER_PED_ID`
  takes no args with 2 result cells, `GET_ENTITY_COORDS(ped, true)` = `[ped0, ped1, 1]`,
  `GET_VEHICLE_PED_IS_USING(ped, 0)` = `[ped0, ped1, 0]`, `ret` null when `retc == 0`.
- Check the six-argument detour hook signature and `forward` against `script_call`'s prologue
  and body: `rsi`/`r14`/`rbp`/`rbx`, `[rsp+0x28]` and `[rsp+0x30]` (section 4's correction).
- Check the TLS restore (`ScriptContext`) and the `TICKING` re-entry guard.
- Check nothing writes game state: only the three getter handlers are called, plus `THIS_SCRIPT`;
  the only title memory written is the TLS current thread/id, restored on every path.
- Confirm `larp_run.py` parses only `larp_gpu::host:` lines, so the `script probe:` lines
  (`larp::script_probe`) leave `malformed_lines` 0 without an `EXCUSED` entry.

## 8. Open questions

- Whether the first tick lands with `TLS_VM_READY` set and `THREAD_CALLS == 0` on the script
  thread in the real run (the first-tick line is the evidence), and whether `THIS_SCRIPT`
  returns non-zero at that point once the TLS is written.
- Whether the three getters are safe at `script_call` entry (the reference calls them from its
  `script_interpret`/route path; the arguments match its route) and what the raw ped handle /
  coordinates look like on this image (the orchestrator's `LARP_SCRIPT_PROBE=1` run).
- `CODE_READS` (resolved): its doc comment says `crates/*/src` reads; `LARP_SCRIPT_PROBE` is read
  only in `apps/larp/src/script_probe.rs`, like `LARP_HOST_NAME`, `LARP_NO_MODS` and
  `LARP_VIEW_LIMIT`, which are not in it. It stays in `RUNTIME_ONLY` (the identity's guard for
  env names the process carries) and was removed from `CODE_READS` by `e36fe79b`.
- `report()` logs at exit only when the title's `run` returns normally (not on a crash/abort);
  the 600-tick `counts` line covers long runs.
