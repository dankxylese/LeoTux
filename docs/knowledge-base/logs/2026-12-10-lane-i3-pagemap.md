# Lane I3 — PAGEMAP_SCAN: not worth porting on this base; the bound, and the one run that prices the rest

Branch `lane/i3-pagemap`, worktree `worktrees/i3-pagemap`, base master `032f0e15`.
**Docs only: no production code, no test, no build of a test binary, no launch.** Full evidence and
the file:line accounting: `run-dirs/fleet/i3-pagemap-findings.md`.

**Verdict: do not port.** The premise I3 was queued on — `docs/knowledge-base/TODO.md:97`, "the layer's
`GetWriteWatch` path costs ~20 ms/GB under Wine" — does not survive measurement: that figure is the
average of one storm regime in the old tree (2,844 askings a frame, ~2.5 ms each, Wine's one memory-map
lock), not a per-byte rate. At the call counts this title runs at, the same call on the same title on this
box costs **15–30 µs**, and the part of larp's copy path that contains it is **≤ 0.2 ms a
frame** across the whole recorded population (9,410 in-world frame lines, 22 runs). The one term a
kernel scan could still win is a single number that a **diagnostics build already prints**, so it costs
one run and no code to settle. Porting first would spend the mechanism on an unpriced term.

## 1. What is measured (release builds, nothing added)

`copies X ms Y MB` on the frame line is `PREPARING[0]`/`PREPARING[1]` (`host.rs:14710-14713`), which take
the whole host-copy refresh step — `Batch::update` times `shadow.update(...)`
(`host.rs:13715-13725`) — and that is where `watch::writes` and its `GetWriteWatch`
(`watch.rs:434`, `478`) live, plus the flush's ask-ahead (`host.rs:13771-13772`).

Parsed every `.log`/`.stdout` under `run-dirs/leotux-645cc19`, `leotux-larp`, `upstream-tip-645cc19`,
`cnf-comparison` on the line format at `host.rs:15007`; in-world = `draws/frame > 100`:

| over 22 runs, 9,410 in-world frame lines | value |
|---|---|
| `copies` ms, median | 0.1 |
| `copies` ms, **maximum** | **0.2** (never exceeded, any run) |
| `copies` MB, median / max | 0.2–0.3 / 0.7 (`run1.log`) |
| frame ms, medians across the runs | 16.7 – 35.0 |
| the worst `preparing` windows (20.5 ms, 8.9–11.8 k draws) | still `copies 0.10 ms` |

So the measurable term is ≤ 0.7 % of a 28 ms frame, and the refresh path does not move when `preparing`
does.

**The caveat the decision hangs on:** in the normal in-world case the askings are *not* in that number.
When `ask_once` keeps — the journal covers the submission — the flush skips its ask-ahead
(`host.rs:13762`) and `writes()` answers from the journal (`watch.rs:443`, `456`); every
`GetWriteWatch` of the frame then sits in `ask_once` (`host.rs:11011`), inside `preparing` (median
6.0 ms, max 20.5 ms in the same population). `copies ≤ 0.2 ms` therefore bounds the *fallback* surface
exactly, and leaves exactly one number unpriced.

## 2. What calls it, counted

Two call sites, `watch.rs:381` (in `ask_kernel`) and `watch.rs:478` (in `writes`).
Reaching them: `ask_once` at `host.rs:11011` (+ `11026`, `11036` on the late/behind re-plan paths), the
flush's `ask_ahead` at `host.rs:13771`, and `writes` from `shadow.rs:2703`, `2918`, `3006`.
`shadow.rs:2644` (`asked`) reads the journal and never calls the kernel.
Not reached by construction: the fed heap and buffer objects (`shadow.rs:2794-2796`, `1851-1853`: owned
copies are only held, no refresh at all — this is why the path is cold), physical-page views (guarded,
spared at `watch.rs:471-474`), and reservations that turn out unwatched (`shadow.rs:2938`, `3024`).

## 3. The old tree's own numbers

Its diag builds printed `N watches X ms, Y MB checked` at INFO. 6,045 frame lines, 65 trace logs under
`run-dirs/leotux-*`:

| askings/frame | lines | µs per call (median) | ms/frame (median) |
|---|---|---|---|
| 1–2 | 3,562 | 15 | 0.03 |
| 3–10 | 654 | 473 | 2.68 |
| 11–100 | 93 | 1,328 | 29.4 |
| 101–1,000 | 1,700 | 130 | 59.9 |
| 1,001–5,000 | 36 | 1,288 | 3,779 |

The cost is calls × lock contention, not bytes: 168–172 MB scanned cost 0.03 ms at two askings a frame
and ~2.5 ms a call when a frame made thousands. And no recorded run ever had the old tree's native-call
bridge working — `rg 'native Linux system calls from the runtime'` over every log in `run-dirs` matches
nothing, matching its own probe doc (`kernel-watch-probe.md:71-79`) — so all of these are Wine's
`GetWriteWatch`, the thing a port would replace. Caveat on carrying the number across: those runs used
the old tree's own Proton build (recorded as "Proton - Experimental" builds under `run-dirs/victory-*`),
not today's GE-Proton11-14; the per-call price there is Wine's memory-map lock either way, but the
figure is evidence about the call, not a promise about today's Proton.

## 4. Why it is not a crate-local switch here

- `PAGEMAP_SCAN` is an ioctl on `/proc/self/pagemap` (`old-leotux-base:victory-7900xtx/crates/victory-gpu/src/pagemap.rs:98-108`),
  reached only through raw Linux syscalls: a `global_asm!` stub above 0x7001_0000_0000 (`wine.rs:29-70`)
  that is refused unless `WINE_HACK_NATIVE_SYSCALLS=1` (`wine.rs:98-140`, check at `109-110`). larp has
  no such bridge (`grep -rn 'linux_syscall\|NATIVE_SYSCALLS' crates apps` is empty).
- The harness's Proton does carry the widening (`strings
  GE-Proton11-14-x86_64/files/lib/wine/x86_64-unix/ntdll.so | grep -c WINE_HACK_NATIVE_SYSCALLS` → 1;
  i386 `ntdll.so` → 0), so it is reachable — at the price of a launch-environment change plus ~150 lines
  of trampoline and self-test, in the process the orchestrator measures.
- Semantics: `PM_SCAN_CHECK_WPASYNC` + `PAGE_IS_WRITTEN` are Proton's uffd write-watch state, not a
  hardware dirty bit (`kernel-watch-probe.md:19-27`; `old-leotux-base:docs/knowledge-base/closed-paths.md:31`
  closes the soft-dirty variant: exact, but its only reset is process-wide, 9.6 ms/GiB). So the port
  covers exactly the reservations larp already write-watches (`xmem.rs:411-413`) and must return "ask as
  before" everywhere else — which needs a watch-reservation registry published from `larp-hle` to
  `larp-gpu`, and there is none today.
- A missed page is silent corruption; the reservation check would have to be exact (the old code refuses
  any range not wholly inside one watched reservation, `pagemap.rs:37`).

## 5. What the orchestrator runs (no code, one run)

```sh
cargo build --profile diag -p larp --features diagnostics          # Cargo.toml:75-76
LARP_LOG=larp_gpu::vmcalls=debug,larp_gpu::watch=debug,larp_gpu=debug,info
```

Read in the in-world stretch:

- `memory-map calls per frame, submission: one asking: write watch N calls X ms (…)` — `vmcalls.rs:382-387`
  over `Phase::AskOnce` (`vmcalls.rs:81`). **This is the whole of the item's upside.**
- `write-watch askings spared as known views M` (`vmcalls.rs:376-378`).
- `write watch calls by the range asked …` (`watch::calls::report`) — span and rate per range.
- `copies per frame: … watches N, X ms, Y MB checked …` (`copystat.rs:1120-1145`) — the fallback surface.

Decision rule, fixed before the run:

- **X < 0.5 ms a frame** (≤ 2 % of 28 ms): close I3 on this base.
- **X ≥ 0.5 ms**: cap or split the asking's span first (`ask_once` asks the merged span; asking the
  actual ranges or capping the span per asking is ~20 lines, no Wine dependency, journal semantics
  unchanged — `2026-12-06-preparing-spike.md` §4.4, §6), then re-measure. Only if the *call count* is
  what costs — hundreds a frame, the old tree's regime — is `PAGEMAP_SCAN` the answer, and then it is a
  lane of its own with the trampoline, a registry and the fallback per range.

The switch and line a future port would carry (not implemented here, so nothing to arm):
`LARP_WATCH_SCAN=1`, off by default, a one-time capability probe at the first asking, and one INFO line
per 256 scans — `watch scan: 256 askings, 148,231 pages, 251 batches, 3.4 us/scan, 0 fallbacks, 5 ranges
not in one watch reservation`.

## 6. Gate

No tree change, so no behaviour to gate; `cargo check --locked -p larp-gpu --target
x86_64-pc-windows-msvc` run anyway on this worktree at `032f0e15`: **Finished, no warnings** (52.90 s,
`CARGO_BUILD_JOBS=2`, no `<game>` unit active). No test binary was run and nothing was launched.

## 7. Open

- The ask_once number itself (§5) — the only thing that can reopen the item.
- Whether the span, rather than the call, is the cost if it reopens — the diag line names it, and the
  cheaper fix is the span, not the mechanism.
- `TODO.md` I3 wording still carries "~20 ms/GB"; not edited here (the orchestrator owns that file).
