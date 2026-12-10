# Lane I2 — the null-skip family: three shapes, the loop breaker, the counters, wired

Worktree `worktrees/i2-nullskip`, branch `lane/i2-nullskip`, base `master` `032f0e15`. Item I2 of
`docs/knowledge-base/TODO.md` (not edited here): the five fail-closed null guards and the per-site
loop breaker with their counters, decision logic ported, not addresses. Three of the five came over;
the other two cannot, and the reason is below rather than in a comment.

| commit | what |
|---|---|
| `0d60bec3` | `test(larp-core)`: the failing tests alone — 20 in `nullskip::tests`, no production code. Predicted and measured RED: `error[E0432]: unresolved imports` of the nine names, one error, the lib test target not building. |
| `78fd8962` | `feat(larp-core)`: the module, `crates/larp-core/src/nullskip.rs` — three guards as instruction shapes, the site table and loop breaker, the counters, the switches, the report line. 20 passed, 0 failed on the host. |
| `29cb00b7` | `feat(larp-loader)`: the wiring — `crates/larp-loader/src/crash.rs` (the skip inside the existing vectored handler, `title_image`, the install line, the exit counters) and `crates/larp-loader/src/windows.rs` (one call where every title image is mapped), plus the two doc rows. |
| `9f7c68fd` | `style(larp-core)`: rustfmt on the new module only. No behaviour moved. |

## Stage 1 — does this tree have a hook? (the dig, and its verdict)

**It does, and nothing new was installed to get it.** `crates/larp-loader/src/crash.rs` already
registers a process-wide vectored handler (`report_crashes()`, `AddVectoredExceptionHandler(0, …)`,
last in the chain, plus `SetUnhandledExceptionFilter`) that already returns
`EXCEPTION_CONTINUE_EXECUTION` for two shapes of its own (`console_insn::emulate` for the console's
illegal instructions, `emulate_amd_only` for `clzero`/`monitorx`/`mwaitx`). The skip therefore went
into the access-violation branch of that same handler, in the old tree's position: after the
instruction emulations, before the first-chance report. No process-wide handler was added.

Three other vectored handlers run *earlier* and stayed untouched: `larp-gpu/src/watch.rs` (a write
to a page the layer made read-only), `larp-gpu/src/safecopy.rs` (a fault inside its `rep movsb`) and
`larp-gpu/src/wcdemand.rs`. That ordering is one of the two things that keep a skip off a page we
own; the other is the guard's own 64 KiB bound, below which nothing of ours is ever mapped.

**What the old family protects that the model does not.** Nothing: the guards answer a fault in the
title's own code (an object or a table read before it is built), and no coherence model makes a
title pointer non-null. What the model change retired is the guard *economy* — protections, journals,
~6,000 lines — not these five. What it does change is the hook's constraints, and they were kept: no
allocation, no lock, no environment read, fixed tables only, because the faulting thread may hold
the title's, the heap's or our own lock.

## The decision table, per guard (checked / skipped / counted / what stops a false positive)

| guard | fault | address | `Rip` | shape | state | answer | counter |
|---|---|---|---|---|---|---|---|
| vtable | read | `< 0x1_0000` | title image | `call`/`jmp [base+disp]`, no index, not RIP-relative, `disp` in `0..=0x78` a multiple of 8, **and** a `mov reg,[reg2]` into that base within 16 bytes before, with only register moves between | base exactly 0, fault exactly `disp` | `rax = 0`, `Rip` past the call | `vtable` |
| chain | read | `< 0x1_0000` or the all-ones sentinel | title image | `mov`/`movzx`/`movsx` of 8/2/1 bytes, one base, no index, not RIP-relative, forward `disp` | base 0 or sentinel (or non-canonical with the CPU's all-ones fault address), fault exactly `base+disp` | destination 0, `Rip` past the load | `chain` |
| small write | write | `< 0x1_0000`, **never exactly 0** | title image | `88`/`89`, `C6`/`C7 /0` (+ immediate), `66`, VEX `0F 11` store, one base, no index | base `< 0x1_0000`, fault exactly `base+disp` | `Rip` past the store | `small write` |

Shared: 64 fixed sites keyed by `Rip`, eight skips a site a 60 s window, allowance restored after a
quiet window, **a full table refuses** (a site that cannot be counted is not skipped). Per-family
switch. One line per skip, one counter line at exit.

**Not ported, by name: `scan` and `probe`.** Both were written against the whole body of one function
of one build (a 13/5/5/17-byte head, read, edge and epilogue; a 0x25-byte whole function), with that
build's absolute addresses in their comments. Porting them is porting bytes and addresses, which this
lane may not do; their decisions are also not shape-generic (a whole-function byte compare is not a
recogniser). A re-derivation would need: the fault this base actually takes, the loop's head/edge/exit
read from the bytes at the site rather than assumed, and the argument that the null path never enters
the loop body — all of which is the old comments' reasoning applied to a new site. Until then the loop
breaker is what stands between a repeating site and an infinite skip: eight skips, then the crash.

## Three fail-closed rules this base needed that the old tree did not have

1. **A write to exactly address 0 is never skipped.** On this base that is the title's deliberate
   watchdog kill (`crash::writes_zero`, `+0x23cf683`), and the old guard's shape (`base == 0`,
   `disp == 0`, address `0 < NULL_LIMIT`) would have swallowed it, turning a quit into a silent
   continue and blinding `LARP_STACKS_AT_KILL`. Test: `a_write_to_address_zero_is_the_titles_own_kill_and_is_refused`.
2. **Every guard requires `Rip` inside a title image** the loader registered, including the vtable
   guard, which the old tree did not check. A fault in our code, the C runtime's or the driver's must
   never be hidden as the title's. Registration is one call in `windows::load`, which maps the
   executable and every title DLL.
3. **A wild base is wild only when the CPU corroborates it.** The old expression,
   `(base << 16) >> 16 != base`, tests that the top 16 bits are zero — not, as its own comment says,
   that they are the sign extension of bit 47 — so it leaves the negative half of the address space
   out. `nullskip::canonical` implements the documented rule, and the wild arm still needs the
   all-ones address the CPU reports for a non-canonical access before it answers.

## Wiring, in one paragraph

`crash::report_crashes` reads the three switches once, prints `null skips armed: <families|none>`,
and registers the exit line with the CRT. The handler calls `skip_null_fault` for an access
violation: it copies at most 16 bytes before and 15 after `Rip`, cut at the page (`Rip`'s page is
mapped — the CPU fetched from it), builds a `Fault`/`State`/`Code`, asks the module, and on a skip
writes the sixteen registers and `Rip` back into the `CONTEXT`, prints `Answer::line` at INFO on the
`larp::nullskip` target, and returns `EXCEPTION_CONTINUE_EXECUTION`. A decline is a WARN naming the
family and the site, and the fault is reported exactly as before. The module itself holds no global:
the loader owns one `OnceLock<NullSkip>`; the tests own theirs.

**All three switches are off by default**, against the old tree's on: this base has taken no null
fault in the runs recorded (the last in-world run was 4h17m and clean), and a skip that is wrong
hides a real fault. A run arms what it wants to bisect; nothing answers a fault until it does.

## Tests — 20, host, measured

`cargo test -p larp-core nullskip` → **20 passed, 0 failed** (this lane ran it; the orchestrator
re-measures). They are the decision, not the wiring:

- vtable: the skip (`rax = 0`, `Rip` past the call), a call whose load the walk back cannot prove
  (declined, and counted as nothing), a call outside a title image, a register that is not null.
- chain: the word-form load with the destination zeroed, the all-ones sentinel base, a non-canonical
  base whose fault the CPU reports as all-ones, a write through the same bytes (not this guard), a
  read above 64 KiB.
- small write: a header-word base skipped, address 0 refused, outside a title image refused, a base
  that is not the fault's address refused.
- the breaker: eight skips then a decline, the allowance back one second after the window, and a
  65th site declined with the table full.
- counters and lines: the four counters and the exact report string; the exact skip line; one
  switch off leaving its family unanswered and the others as they were; an unmapped title image
  stops being skipped in.

**Wiring test: none, and that is the gap.** `skip_null_fault`, `regs_of`, `apply_state` and the
`title_image` call are compiled (`cargo check -p larp-loader --target x86_64-pc-windows-msvc`,
clean) but not exercised: a test of the handler would have to raise a real access violation inside a
registered image on a Windows target. What a run tests instead is the arm below.

## Gate (the orchestrator's)

```sh
cd /home/manse/A.Projects/GTA6-Emulation/LeoTux/worktrees/i2-nullskip
export PATH="$HOME/.cargo/bin:$PATH"
export CC_x86_64_pc_windows_msvc="$PWD/scripts/clang-cl-xwin"
export CXX_x86_64_pc_windows_msvc="$PWD/scripts/clang-cl-xwin"
export AR_x86_64_pc_windows_msvc=llvm-lib
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link
X="$HOME/.cache/cargo-xwin/xwin"
export LIB="$X/crt/lib/x86_64;$X/sdk/lib/ucrt/x86_64;$X/sdk/lib/um/x86_64"
CARGO_BUILD_JOBS=2 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu \
  cargo check --locked -p larp-loader --target x86_64-pc-windows-msvc
CARGO_BUILD_JOBS=2 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu \
  cargo check --locked -p larp --target x86_64-pc-windows-msvc
```

The host test suite the lane's tests actually run in:

```sh
cargo test -p larp-core nullskip
```

Measured here: `20 passed; 0 failed; 0 ignored` (the lib's other 30 filtered out), and both checks
above clean. One docs check fails on this base and is not this lane's:
`tests/test_docs_cli_flags.py::test_docs_name_existing_flags` names `--tests` at
`docs/knowledge-base/logs/2026-12-10-imports-and-runs.md:92`, a file this branch does not touch.

## The run arm — what a launch must show, and what it would prove

One normal launch with **all three switches on**, the reference settings, and the same workload as
the last clean run. Arms, in order of what they would settle:

1. **Nothing fires.** `null skips armed: null vtable call, null chain load, small write` at the start,
   no `skipped:` line, and `null skips (at exit): vtable 0, chain 0, small write 0, sites 0` at the
   end. That is the expected result on this base, and it is the claim the family's absence rests on:
   the guards are in the fault path, armed, and the title never takes the race.
2. **Something fires, once or a few times, and the run continues.** Each skip is a shape the old tree
   answered; the run's own counters and the eye on the picture are the evidence that the answer was
   benign. Worth recording: the site, the family, the count, and whether the frame after it stalled.
3. **Something fires repeatedly at one site and then stops being skipped.** `… not skipped: too many
   at this site` and the crash as it always was — the loop breaker working, not a regression.
4. **A `Declined` line with no skip.** The vtable guard's walk back found the call's shape but no
   load it knows; that is the one thing the old tree said it would widen next, and it is why the
   line exists.

Pass shape for the arm: the exit line is present in every run (it prints zeros), the start line names
the three families, and no run's frame line moves against the baseline by more than the run-to-run
spread — the guards run only on a fault, so they must be invisible when nothing faults.

## Risk, stated

- **An unexercised handler is the risk.** The module is tested; the wiring is compiled and not run.
  If it is wrong, it is wrong on a fault — which is when the process was going to die anyway — but a
  wrong `CONTEXT` write could turn a clean crash into a corrupt continue. The fail-closed shape of
  the module is what limits that: it answers only the exact shapes above, and its default is off.
- **`Rip`'s page is read without a probe**, on the argument that the CPU fetched the instruction
  from it. The old tree used `ReadProcessMemory` for the same bytes; this tree's `console_insn`
  already reads at `Rip` the same way. The window is cut at the page, so nothing reads across.
- **The site table is 64 entries and is never emptied.** A long session that faults in more than 64
  distinct places stops being answered; the counters say so (`sites 64`) and the guard refuses,
  which is the safe direction.
- **`scan` and `probe` are missing**, and a run that takes either shape will still crash. That is the
  old tree's run86/run81 symptoms, neither seen here.

## Unverified

- No Windows target test, no Wine, no launch: the orchestrator's.
- The `Title image` registration is called from `windows::load` only; a title DLL mapped by any
  other path would be outside the guards' reach and its faults would report as before (fail-closed,
  and no such path exists in this tree today).
- Whether this title even takes a null fault on this base is unknown; the arm is what would say.
