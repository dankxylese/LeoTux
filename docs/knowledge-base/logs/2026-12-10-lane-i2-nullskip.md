# Lane I2 — the null-skip family: three shapes, the loop breaker, the counters, wired

Worktree `worktrees/i2-nullskip`, branch `lane/i2-nullskip`, base `master` `87733976` (rebased from
`032f0e15` after the first review; `87733976` is the docs-test allowlist for `--tests`). Item I2 of
`docs/knowledge-base/TODO.md` (not edited here): the five fail-closed null guards and the per-site
loop breaker with their counters, decision logic ported, not addresses. Three of the five came over;
the other two cannot, and the reason is below rather than in a comment.

| commit | what |
|---|---|
| `c1423980` | `test(larp-core)`: the failing tests alone — 20 in `nullskip::tests`, no production code. Predicted and measured RED: `error[E0432]: unresolved imports` of the nine names, one error, the lib test target not building. |
| `c5e2c5f2` | `feat(larp-core)`: the module, `crates/larp-core/src/nullskip.rs` — three guards as instruction shapes, the site table and loop breaker, the counters, the switches, the report line. 20 passed, 0 failed on the host. |
| `6519a6bd` | `feat(larp-loader)`: the wiring — `crates/larp-loader/src/crash.rs` (the skip inside the existing vectored handler, `title_image`, the install line, the exit counters) and `crates/larp-loader/src/windows.rs` (one call where every title image is mapped), plus the two doc rows. |
| `1d5b6a7c` | `style(larp-core)`: rustfmt on the new module only. No behaviour moved. |
| `5d09f860` | `docs`: the lane log. |
| `9fef9517` | `test(larp-core)`: twenty more — the vtable walk-back's negatives, the wild arm's two corroborations, all five store forms and a truncated immediate, the address bounds and `NULL_LIMIT`. |
| `201ac446` | `test(larp-core)`: the image table's production unregister shape (RED as committed: `E0599 no method image_unmapped`). |
| `84cd7bf6` | `feat(larp-core)`: base published before length, `image_unmapped`, `report_at`, one site count. |
| `8be31596` | `test(larp-core)`: the 64 KiB boundary as a literal, so a moved `NULL_LIMIT` fails it; the round's tests as rustfmt writes them. |
| `3efa12b1` | `feat(larp-loader)`: `LoadedImage::unload` unregisters the image; the counters print on the crash paths; decline WARNs rate-limited; skip line allocation-free. |
| `5367421a` | `docs`: the second-round record, and the two pages that name the counters and switch words. |
| `8b728e94` | `test(larp-core)`: the second verdict's four belts, the slot reuse a DLL really does, and the counters line — seven tests, no production code. RED as committed: 11 `E0432`/`E0599` for names that did not exist yet. |
| `65f7dc85` | `feat(larp-core)`: `unmap`'s length before its base under a CAS claim, `register`'s acquiring publish, `inside` and `contains`'s base re-read, `answers_in`, `CountsLine`. |
| `6146f6ac` | `feat(larp-loader)`: `answers_in` before the `Rip` read; both counter lines print the `Display` as an argument. |
| `b070e84b` | `docs`: the second verdict's record, and the two pages on which counter line a run shows when. |
| `425af1f2` | `test(larp-core)`: the skip-in-image assertion's reachability, the outside-image test's three `decide` calls inside the image, and the counters-line test's name. RED as committed: `E0425 cannot find function assert_skip_in_image`. |
| `f2760774` | `feat(larp-core)`: `decide` checks every skip against the image table (debug builds), and `unmap`'s doc carries the condition its claim rests on. |
| this log's commit | `docs`: the delta verdict's record. |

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

`crash::report_crashes` reads the three switches once — actually on the first `title_image`
registration, which happens while the title is mapped and before `report_crashes` runs — prints
`null skips armed: <families|none>`, and registers the normal-exit counter line with the CRT. The
handler calls `skip_null_fault` for an access violation: it copies at most 16 bytes before and 15
after `Rip`, cut at the page (`Rip`'s page is mapped — the CPU fetched from it), builds a
`Fault`/`State`/`Code`, asks the module, and on a skip writes the sixteen registers and `Rip` back
into the `CONTEXT`, prints the skip line at INFO on the `larp::nullskip` target (fields through
`format_args`, no intermediate String), and returns `EXCEPTION_CONTINUE_EXECUTION`. A decline is a
WARN naming the family and the site, at most once a site a minute (a fixed lock-free table; a
declining site is the breaker's case), and the fault is reported exactly as before. The counters
print at exit, and once on the crash paths (`report_unhandled` and the FATAL first-chance report),
because `atexit` never runs after an unhandled exception. `windows::load` registers an image;
`LoadedImage::unload` calls `crash::title_image_unmapped`, so the failed-DLL path in `run.rs` drops
the spans of every image it unmaps. The module itself holds no global: the loader owns one
`OnceLock<NullSkip>`; the tests own theirs.

**All three switches are off by default**, against the old tree's on: this base has taken no null
fault in the runs recorded (the last in-world run was 4h17m and clean), and a skip that is wrong
hides a real fault. A run arms what it wants to bisect; nothing answers a fault until it does.

## Tests — 49, host, measured

`cargo test -p larp-core --lib` → **79 passed, 0 failed** (all 49 `nullskip` tests; the lib's other
30 pass too). The original twenty were not weakened; twenty-one were added in the second round,
seven in the third, and one in the delta (the assertion's reachability).

The original twenty (assertions unchanged; one image-table test now calls the production unregister
shape, below): vtable skip, unprovable-load decline, outside image, register not null; chain word
form, sentinel base, wild base at the all-ones fault, a write through the same bytes, a read above
64 KiB; small write 88, address 0 refused, outside image, base not the fault; eight skips then the
breaker, the window restored, the 65th site declined; the counters and exact report string, the
exact skip line, one switch off, the unmapped image.

Added (21):

- vtable walk-back: `a_vtable_call_whose_load_fills_a_different_register_is_declined`,
  `a_vtable_call_with_a_store_between_the_load_and_the_call_is_declined`,
  `a_vtable_call_with_a_memory_operand_move_between_is_declined`.
- wild arm: `a_chain_load_through_a_canonical_base_that_faults_at_the_sentinel_is_refused`,
  `a_chain_load_through_a_non_canonical_base_not_at_the_sentinel_is_refused`.
- store forms: `a_register_store_is_skipped_whole` (89), `a_byte_immediate_store_is_skipped_whole`
  (C6), `a_dword_immediate_store_is_skipped_whole` (C7), `a_word_sized_immediate_store_is_skipped_whole`
  (66 C7), `a_vex_store_is_skipped_whole` (C5 / 0F 11), `a_store_whose_immediate_is_truncated_is_refused`.
- bounds: `the_null_limit_is_64_kib`, `a_vtable_fault_at_the_limit_is_refused`,
  `a_chain_fault_one_byte_below_the_limit_is_skipped`,
  `a_chain_load_through_a_base_just_above_the_limit_is_refused`,
  `a_chain_load_through_a_negative_base_that_wraps_to_the_fault_is_refused`,
  `a_small_write_one_byte_below_the_limit_is_skipped`, `a_small_write_at_the_limit_is_refused`,
  `a_vtable_fault_that_is_not_the_calls_slot_is_refused`,
  `a_vtable_site_stops_being_skipped_after_its_allowance`.
- image table: `unmapping_frees_the_slot_for_the_next_image` (forty failed loads, each
  register/unmap pair, then a fresh registration still lands; renamed in the third round to
  `a_table_of_thirty_two_slots_serves_forty_failed_loads`, which is what its forty distinct bases
  prove). The existing `a_title_image_is_skipped_in_only_while_it_is_mapped` now calls
  `image_unmapped` — the production shape — with its assertion unchanged.

### Mutations measured, one at a time, each restored from git

Command: `cargo test -p larp-core --lib nullskip -- --test-threads=1` with the mutation applied to
`nullskip.rs`. Every mutation compiled; none was a build failure.

| mutation | killed by |
|---|---|
| `load_into` returns `Some(0)` for any three bytes | all three vtable walk-back tests |
| `vtable_load` drops `register_setup` | the store-between and memory-operand-move tests |
| `wild = !canonical(base)` (no sentinel check) | `…non_canonical_base_not_at_the_sentinel_is_refused` |
| `wild = fault.address == SENTINEL` (no canonicality) | `…canonical_base_that_faults_at_the_sentinel_is_refused` |
| immediate-width table swapped (`sized` → 4, plain → 2) | dword store, word store, truncated immediate |
| the immediate's bytes no longer required | `a_store_whose_immediate_is_truncated_is_refused` |
| `NULL_LIMIT = 0x10_0000` | `the_null_limit_is_64_kib`, `a_small_write_at_the_limit_is_refused` |
| vtable slot condition dropped | `a_vtable_fault_that_is_not_the_calls_slot_is_refused` |
| chain base condition dropped (sum only) | `…negative_base_that_wraps_to_the_fault_is_refused` |
| `image_unmapped` does nothing | `a_title_image_is_skipped_in_only_while_it_is_mapped`, `a_table_of_thirty_two_slots_serves_forty_failed_loads` |
| `unmap`'s length clear dropped (M4, third round) | `a_freed_slot_keeps_no_length_so_the_next_image_is_never_read_with_the_old_end` |
| `register`'s same-base length update dropped (M3) | `registering_a_live_base_again_updates_its_length_in_place` |
| `vtable`'s read-direction check dropped (M1) | `a_vtable_call_whose_access_is_a_write_is_refused` |
| `inside`'s `base != 0` dropped (M2) | `a_free_slot_covers_no_address_whatever_its_length_says` |
| `answers_in` always true (M6) | `a_fault_outside_every_image_is_no_guards_fault_whatever_its_shape` |
| the chain guard's containment dropped (M7) | the three outside-image tests |
| `counts_line_at` printing `(at exit)` for any moment (M8) | `the_counters_line_is_the_report_text_and_names_the_moment` |
| `assert_skip_in_image` made vacuous (M10) | `a_skip_at_a_rip_outside_every_image_fails_the_assertion` |
| the winning registration's length store dropped (M9) | 29 tests — nothing is contained once no span has an extent — among them `a_freed_slot_takes_the_same_base_again_with_the_new_length` |
| **`unmap` restored to the old store order** (M5: base, then length) | **nothing — 48 passed, measured.** The finding itself, and review-only: see S2 below. |

**Wiring test: the module's production shape only.** `skip_null_fault`, `regs_of`, `apply_state`,
`title_image` / `title_image_unmapped` are compiled (`cargo check -p larp-loader --target
x86_64-pc-windows-msvc`, clean) and not exercised: a handler test would have to raise a real access
violation inside a registered image on a Windows target. The `unload` -> `title_image_unmapped`
call and the handler's `now`/WARN path are review-only; the module's `image_unmapped` and the crash
counter line are the seams the host suite can reach, and they are covered. (Measured in the third
round: deleting either the unregister call or the containment gate compiles and leaves every test
green — see C3 below.)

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

Measured here: `79 passed; 0 failed; 0 ignored` for `cargo test -p larp-core --lib` (49 of them
`nullskip`), `cargo check --locked -p larp-loader`, `-p larp-gpu` and `-p larp` all clean for
`x86_64-pc-windows-msvc` (and `-p larp-loader --tests` clean, so the loader's test target still
builds; no Windows test binary was run). The docs-test failure the first round excused is gone:
master `87733976` put `--tests` on the allowlist, and the `tests/test_docs_*.py` loop is green on this
rebase.

## The run arm — what a launch must show, and what it would prove

One normal launch with **all three switches on**, the reference settings, and the same workload as
the last clean run. Arms, in order of what they would settle:

1. **Nothing fires.** `null skips armed: null vtable call, null chain load, small write` at the start,
   no `skipped:` line, and `null skips (at exit): vtable 0, chain 0, small write 0, sites 0` at the
   end. That is the expected result on this base, and it is the claim the family's absence rests on:
   the guards are in the fault path, armed, and the title never takes the race. A run that dies in a
   crash instead shows `null skips (at crash report): …`; it never reaches the exit line, because
   `atexit` does not run after an unhandled exception. (A run that takes a fatal first-chance
   exception and survives it shows both lines; the exit line is the count for that run — see C1
   below.)
2. **Something fires, once or a few times, and the run continues.** Each skip is a shape the old tree
   answered; the run's own counters and the eye on the picture are the evidence that the answer was
   benign. Worth recording: the site, the family, the count, and whether the frame after it stalled.
3. **Something fires repeatedly at one site and then stops being skipped.** `… not skipped: too many
   at this site` (once a minute, not once a fault) and the crash as it always was — the loop breaker
   working, not a regression.
4. **A `Declined` line with no skip.** The vtable guard's walk back found the call's shape but no
   load it knows; that is the one thing the old tree said it would widen next, and it is why the
   line exists.

Pass shape for the arm: a counter line is present in every run — `null skips (at exit): …` when the
run ends normally, `null skips (at crash report): …` when it dies — the start line names the three
families, and no run's frame line moves against the baseline by more than the run-to-run spread —
the guards run only on a fault, so they must be invisible when nothing faults.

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
  which is the safe direction. The image table's 32 slots *are* freed on unload (below), so failed
  loads cannot spend them.
- **`scan` and `probe` are missing, and the symptom they answered now declines by design.** The old
  tree's `scan` guard existed because the chain guard at that site needs about 24 skips in a window
  and this family's per-site allowance is 8; even had a shape matched, that site would decline after
  eight. So a run that takes the old run86/run81 shape does not limp on with a ported `scan`: it
  skips eight times, then shows `… not skipped: too many at this site` and crashes as it always did.
  That is a design outcome of the allowance, not only of the missing recogniser.

## Second-round review — the findings and what changed

A fresh verifier read the five commits. Verdict: no behavioural defect in the shipped code, the
fail-closed surfaces hold; the tests did not pin the guard's core, two wiring/doc claims were wrong.
Dispositions:

1. **Vtable fail-closed core unpinned.** `load_into` returning `Some(0)` for any load, and
   `register_setup` deleted, both survived the twenty. Added a load into a different register, a
   store between, and a memory-operand move between; all three decline. Mutations 1–2 above.
2. **Wild arm unpinned.** Both half-mutations survived. Added the canonical-base-at-sentinel and
   the non-canonical-base-elsewhere negatives (mutations 3–4), and recorded in the module doc that
   Windows reporting `0xFF..F` for a non-canonical access is inherited, not proven; inert is safe.
3. **Store forms.** Added one positive each for 89, C6, C7, 66-C7 and VEX `0F 11`, plus a truncated
   immediate negative. The immediate-width swap and the removed presence check now die (5–6).
4. **`NULL_LIMIT` and the bounds.** Pinned the constant and the 64 KiB edges (`0xffff` skips,
   `0x1_0000` refuses), the base at the limit, a negative base that wraps to the fault, the vtable
   slot condition and the vtable site allowance (7–9).
5. **Nothing unregistered an image.** `LoadedImage::unload` now calls
   `crash::title_image_unmapped` → `NullSkip::image_unmapped` → `Images::unmap`, so the failed-DLL
   path in `run.rs` (which unmaps up to N images) drops every span; the table reuses the slot. The
   module test drives `image_unmapped` (the production shape) and proves forty load/unload cycles
   do not fill the 32 slots. That the `unload` call site itself is wired is review-only, as the
   handler is.
6. **`atexit` does not run after an unhandled exception.** Confirmed: the filter returns
   `EXCEPTION_CONTINUE_SEARCH`, so the run ends in WER/`TerminateProcess`. The counters now print
   once on the crash paths (`report_unhandled`, and the FATAL first-chance report) as
   `null skips (at crash report): …`, and the docs say which line a crash shows. A run-gate caveat
   remains: a crash shows the crash-report line, not the exit line.
7. **Cosmetics.** The switch comment now says the first read is at `title_image`, not install;
   the unknown switch word reading as on is documented for this family (module doc, env table,
   troubleshooting); the skip line formats fields instead of allocating a String; declined WARNs are
   limited to once a site a minute; `NULL_LIMIT` is pinned by a test; `register` publishes base
   before length; `Sites::taken` and `Counts::sites` no longer count the same fact twice.
8. **The old `scan` symptom.** Recorded under Risk: the site needs about 24 skips and the allowance
   is 8, so that shape declines after eight by design; the run does not distinguish the two reasons
   in the log beyond the `SiteLimit` WARN.

## Second verdict — S1, S2, C1–C4

A second verifier read the branch after the second round. Verdict: **RETURN TO LANE** — two
substantive findings and four cosmetics, with all ten of the first round's mutation kills reproduced
and no guard mechanic wrong. Findings are cited by the verdict's numbers. The pass's commits are
`8b728e94` (tests only), `65f7dc85` (the module) and `6146f6ac` (the wiring); this log's commit is the
docs.

### S1 — the `Rip` read came before the module was consulted

The finding: `skip_null_fault` copied 32 bytes at `Rip` for **every** access violation before asking
whether any guard could answer, so with all three switches off (the default) the handler still
dereferenced the faulting `Rip`'s page. A fault whose `Rip` is outside every registered title image —
where a skip is impossible by construction — paid that read for nothing, and if the page is not
data-readable (execute-only, or an image a concurrent unload unmapped between the fault and dispatch)
the read raised a second access violation inside the vectored handler and replaced the report of the
real one.

The fix: `NullSkip::answers_in(rip)` — containment as a predicate — is asked before the copy, and the
handler returns before reading when it says no. That early return is *equivalent* to asking the
module, because every guard tests containment as one of its shape conditions: a `Rip` outside the
table is `Outcome::Ignored` for every fault of every shape, so the check can only replace a read the
module would then have ignored.

- **Pinned at the module seam:** `a_fault_outside_every_image_is_no_guards_fault_whatever_its_shape`
  (all three families' exact skip shapes at an unregistered base: `Ignored`, every counter zero;
  `answers_in` false there, true inside the image, and false at the span's exclusive end) and
  `a_free_slot_covers_no_address_whatever_its_length_says` for the predicate itself.
- **Review-only, measured:** the *position* of the check in `skip_null_fault`. Deleting the three-line
  block leaves `cargo check --locked -p larp-loader --target x86_64-pc-windows-msvc` clean (not even a
  warning: `answers_in` is `pub` in another crate) and the host suite at 79 passed. No host test can
  reach the handler — it would have to raise a real access violation inside a registered image, which
  is a Windows test binary this lane does not run. What makes the check sufficient is not the test but
  the module's own shape: containment is a precondition of all three guards, and the test above is
  what keeps that precondition true.

### S2 — same-base slot reuse, and the window between `unmap`'s two stores

The finding: `unmapping_frees_the_slot_…` used forty **distinct** bases, while FreeLibrary-then-
LoadLibrary reuses **one**; and `unmap` stored `base = 0` then `len = 0` with no re-check, so a
`register` that won the freed slot in that window ended at `(base = C, len = 0)` — a live image,
silently un-skippable, no counter and no WARN.

The fix: `unmap` clears the **length first**, while the span is still that image's, then clears the
base with a `compare_exchange` that re-reads it, `AcqRel`, so the length store cannot be moved after
it. A reader that catches the gap sees a base with no extent and declines (the safe direction), and no
store of `unmap`'s is left to land after a later registration's — which holds because one image has
one unloader (`LoadedImage::unload` takes the image by value, and the system does not map one base
twice), not because the two stores are guarded against each other: an unload racing a load of the
same base from two threads would let either order win. `register`'s slot CAS now acquires,
so its length store cannot be hoisted before the base it publishes — the ordering its own comment has
claimed since the first round, now actual. `contains` also re-reads the base after the length, so a
slot that changed hands between the two loads cannot name one image's start with another's end.

- **Pinned:** `a_freed_slot_takes_the_same_base_again_with_the_new_length` — one base, a skip inside
  it, `unmap`, the same base again at `0x8000`: the span is live again, the old longer end is refused,
  and the second skip is counted. `a_freed_slot_keeps_no_length_so_the_next_image_is_never_read_with_the_old_end`
  reads the slot's own `(base, len)` rather than `contains`. `registering_a_live_base_again_updates_its_length_in_place`
  is the register-side shape, including "one base is one slot". The forty-distinct-base test is
  renamed `a_table_of_thirty_two_slots_serves_forty_failed_loads`, which is what it proves.
- **Survives, and is stated as review-only:** restoring the old store order (`base`, then `len`)
  passes all 49 tests — measured (M5 in the table above). The window is two adjacent atomic stores
  wide and the module has no hook between them, so a test of it would be a flake, not a pin; what is
  pinned instead is the pair of states the order leaves (a freed slot with no length; a reloaded base
  with the new length in the same slot), and the claim above is that no store of `unmap`'s follows the
  slot's change of hands. `contains`'s base re-read is review-only for the same reason.

### C1 — the counter line is once per crash path, not once per run

Corrected the two pages rather than deduping the paths. The flag already makes it one line per crash
report, and both call sites earn their place: the first-chance one is the only print for a process
that dies after its report without the filter running, and sharing the flag with `atexit` would either
lose that print or suppress the exit line a run-gate reads. What a run shows, now on the flag and in
both pages: `(at exit)` once for a normal run; `(at crash report)` once and no exit line for a run
that dies in a reported crash (`atexit` does not run after an unhandled exception); **both** for a run
that takes a fatal first-chance exception its own handler then survives — and the exit line is that
run's count. `docs/environment-variables.md` (the `LARP_SKIP_NULL_VTABLE` row) and
`docs/troubleshooting-and-crashes.md`.

### C2 — the allocation and the lock in the crash path

`null_skips_at_crash` built a `String` through `report_at`. The line itself is now `CountsLine`, a
`Display` (`NullSkip::counts_line_at`), and both counter lines name it as a tracing argument — the
same shape as the skip line — so the crash path adds no `String` before the subscriber formats it.
`report`/`report_at` remain the owned-`String` form for a test or an exit path, built from the same
`Display`, so the text has one home. The module doc now says which is which instead of claiming "no
allocation" for the whole module, and says plainly that the subscriber still takes its lock, as it
does for the skip line: the lock is the cost of the line, not something this shape removes.
**No test observes the no-allocation property**, and none can from here: it is a property of the two
call sites (`crates/larp-loader/src/crash.rs`), and the only place a `String` would be visible is the
subscriber's. `the_counters_line_is_the_report_text_and_names_the_moment` pins the `Display`/`String`
agreement and the named moment, and its comment says so; the call sites are review-only, like the
rest of the wiring.

### C3 — the unregister call site is review-only, and the subject says only that the call is there

Measured, not asserted: deleting `crates/larp-loader/src/windows.rs:521`
(`crate::crash::title_image_unmapped(self.base())`) leaves `cargo check --locked -p larp-loader
--tests --target x86_64-pc-windows-msvc` finishing with one dead-code warning — `function
title_image_unmapped is never used`, `crates/larp-loader/src/crash.rs:187` — and the host suite at 79
passed. Nothing in the suite observes the call. `3efa12b1`'s subject, "unregister an image on
unload", is therefore a statement that the call sits in the unload path, not that it is exercised: the
module's `image_unmapped` is what the tests drive, and the line between them is reviewed by eye. The
same measurement holds for S1's gate, above.

### C4 — the four fail-closed belts, one mutation each

| belt | test | mutation that dies |
|---|---|---|
| the vtable guard's read direction | `a_vtable_call_whose_access_is_a_write_is_refused` | `vtable`'s `fault.access != Access::Read` dropped |
| `contains`'s `base != 0` | `a_free_slot_covers_no_address_whatever_its_length_says` | `inside`'s `base != 0` dropped |
| `register`'s same-base length update | `registering_a_live_base_again_updates_its_length_in_place` | the same-base `span.len.store(len)` dropped |
| `unmap`'s length clear | `a_freed_slot_keeps_no_length_…` | `unmap`'s `span.len.store(0)` dropped |

Each is a one-line edit to `crates/larp-core/src/nullskip.rs`, applied exactly once (the driver asserts
one occurrence), restored from a copy, and measured with `cargo test -p larp-core --lib nullskip --
--test-threads=1`: each read `47 passed; 1 failed`, naming exactly the test in its row (M1–M4 above).

### Delta verdict — the invariant, and three sentences that claimed more than they checked

The second verifier's delta pass: **ACCEPT**, with all eight of its mutations and the four belts dying,
and M5 (the old `unmap` order) honestly surviving because single-threaded both orders end at `(0, 0)`.
Two items before merge, both closed here.

**The invariant.** `decide` now runs `choose` (the guards, unchanged) and then `assert_skip_in_image`:
an `Outcome::Skipped` whose `Rip` is outside every registered image panics on a debug build, so a guard
added later without its containment test fails the whole suite at the invariant instead of resting on
the convention that each guard calls `contains`. `#[cfg(debug_assertions)]` only — a release run pays
nothing on the fault path — and the panic names the `Rip` and the outcome.

- **Reachable, measured:** `a_skip_at_a_rip_outside_every_image_fails_the_assertion`
  (`#[cfg(debug_assertions)]`, `#[should_panic(expected = "outside every title image")]`) pairs a real
  skip's `Answer` with a `Fault` at `Rip = IMAGE + IMAGE_LEN`, which is exactly what a guard without
  its containment test produces, and the assertion fires (`nullskip.rs:422`).
- **Not vacuous:** with the assertion made `true || …` (M10) that test is the one failure — `48 passed;
  1 failed`. With the **chain guard's** containment dropped (M7), three tests now panic at the
  assertion — `a skip at 0x… outside every title image the loader mapped` — instead of failing
  something unrelated: the guard-class regression is named by the invariant.
- The other direction is every other skip in the file; a condition that fired inside an image fails all
  49.

**The three overstatements.**

1. `the_counters_line_is_the_report_text_and_formats_without_building_a_string` is
   `…_and_names_the_moment`, with a comment saying what it pins (the `Display`/`String` agreement and
   the moment) and what it does not: **no test observes the no-allocation property**, which lives in
   the two call sites and would only be visible at the subscriber. C2 above says the same.
2. `a_fault_outside_every_image_is_no_guards_fault_whatever_its_shape` closed by saying the same three
   shapes "inside the image are answered" while asserting only `answers_in`. It now drives all three
   `decide` calls inside the image and skips each, so the sentence and the assertions agree — which is
   also what the assertion above rests on.
3. `unmap`'s doc said "no store of ours is left to land after a later registration's" as if the stores
   were guarded. It now carries the condition: one image has one unloader (`LoadedImage::unload` takes
   the image by value, and the system does not map one base twice), so no `unmap` runs while a
   `register` publishes that slot; an unload racing a load of the same base from two threads would let
   either order win, and the module does not promise which. S2 above carries the same condition.

## Unverified

- No Windows target test, no Wine, no launch: the orchestrator's. No Windows test binary was run.
- Two interleavings are review-only, measured as such: `unmap`'s store order (M5 passes all 49 tests)
  and `contains`'s base re-read. Neither has a hook in or between its two loads, so a host test of
  either would be a flake; the states they leave are pinned instead (S2 above).
- Two call sites are review-only, measured by deletion: the `LoadedImage::unload` unregister and the
  handler's `answers_in` gate. Both deletions compile and leave the suite green (S1 and C3 above), so
  what covers them is the module's own shape plus a reading of the handler, not a test.
- The `Title image` registration is called from `windows::load` only, and the unregister from
  `LoadedImage::unload`; a title DLL mapped by any other path would be outside the guards' reach and
  its faults would report as before (fail-closed, and no such path exists in this tree today).
- Whether this title even takes a null fault on this base is unknown; the arm is what would say.