# The remaining queued items: drift, retirement, nine lanes, three runs (2026-12-17)

The session that closed the 2026-12-13 register's open rows apart from the parked ones and s13, and
that resolved every piece of drift the 2026-12-17 /resume named. Master at the close: `6104703c` (the
S26 merge; code and docs in one tree, binary `95b25816…`). Register:
[`work-register-2026-12-17.md`](../work-register-2026-12-17.md).

## Drift resolved (`107f1a2d`, and the S22 row before the lanes)

- TODO's master hash, item 3 (warm-on-create done, merged `9c482dde`, `warmload-1`) and the register's
  row 3/row 4 statuses corrected; the tracker gained the `warmload-base-1`/`warmload-1` rows from the
  store; a dated note records the dropped diagnostic arms (the bisect/probe/experiment arms and the
  older unrecorded ones stay out of the store and off the page by the owner's decision).
- Register S22 corrected to done, negative on its gate (`transfer-queue-1`, copies unchanged).
- `LARP_ALIAS_SHARE=1` removed from `~/.config/larp/linux.env` (I-ALIAS closed); `instr-read-1` read
  the decision line: `host memory sharing on (budget 14,052 MB, threshold 16,384, wine true)`.
- All 23 worktrees retired (21 GB freed), including `s13-restore`; every branch kept as its record.

## Lanes merged (each fresh-context verified; two sent back for a fix round first)

| lane | what | verdict |
|---|---|---|
| s27-menu-hold | menu hold bounded at 180 s, once-per-hold line, `MenuHold`/`MenuHoldTick` | PASS WITH NOTES |
| s28-manifest-guard | `CODE_READS` (229 names) through `unclassified()`; 134 RUNTIME_ONLY + 10 DESCRIPTION_INPUTS; RED was 144 names (record corrected) | PASS WITH NOTES |
| i-s17-dedup | `barriers::merged` always compiled, printed under `LARP_CARD_TIMES` | PASS WITH NOTES |
| i-heapline | `LARP_HEAP_LINE=1` INFO line + `buffer_slot_gauge`; CBV gauge half open | PASS WITH NOTES |
| s25-refused-write | diagnostics-only `LARP_REFUSED_WRITE_REPORT` counter emitted in the guard-would-refuse branch; original access unchanged | PASS WITH NOTES |
| s14-coherent-views | `LARP_COHERENT_VIEWS` (default on) `props0 0x4000` + `written_too`, upstream 5414ec2 | PASS WITH NOTES |
| s19-submit-ahead | `LARP_SUBMIT_AHEAD` hand port (LarpCity #5706 via vodka c0014e1), off by default | PASS after docs-gate fix |
| s15-fed-upload | `LARP_FED_GPU_UPLOAD` + `GPUUploadHeapSupported` probe, 64 KiB stripe marks, off by default | PASS after two ordering fixes (`execute_own` cut, sync EXECUTED after the loop) |
| s11-stage-sweep | already merged (`a23193bf` + `6f311510`); record only | docs-only |
| s26-topology-log | mixed-domain cardzones test fixed; raw subobject-14 value logged once per distinct value | PASS WITH NOTES |

Merge follow-ups by the orchestrator: the host.rs conflict between i-heapline and s25 (refused-write
count became a field of `heapline::Figures`), manifest classification of the new switches
(`34240761`, `fae5a84c`, `7faf51ac`), the s28 sentinel self-check names, verifier corrections
(`6a7f36b2`).

## Gates and build

- Merged tree (before S26): `larp-gpu` 821 / 0 / 35, `larp-hle` 413 / 0 / 8, host `larp-shader` 65 / 0 / 4.
- With S26 merged: `larp-gpu` **823** / 0 / 35 (`running 858 tests`), `larp-hle` **413** / 0 / 8, both
  check arms 0 warnings, release binary `95b25816…` at `6104703c`.
- Gate logs: `../run-dirs/review-gates/2026-12-17/` (`larp-gpu.log`, `larp-hle.log`,
  `larp-gpu-topology.log`, `larp-hle-topology.log`).

## Runs (owner-driven; each recorded)

| run | commit | samples | median | what it read |
|---|---|---|---|---|
| `instr-read-1` | `7faf51ac` | 42 | 37.05 ms | `GPUUploadHeapSupported=true`; alias share on; I-S17 line (1,725.7 kept / 985.9 dropped); heap gauge 59,163 of 1,245,184; `heapfeed` 1,961.7 copies, 127 blocks, 28 % within 4 KB; safecopy split 18,500 in place, 58.86 MB, 8.404 ms, views 0, guards 0; `LARP_UNDECLARED` no finding; worst frame 1,394.5 ms (the post-S14 re-translate entry) |
| `fed-upload-1` | `7faf51ac` | 37 | 37.5 ms | S15 arm: 8,910 ranges a frame (29.86 MB), 90.78 % in place; copies 0.2 ms against 0.3; worst 182.2 ms |
| `submit-ahead-1` | `7faf51ac` | 37 | 40.5 ms | S19 arm: 8.0 submissions (206.9 lists) a frame, 0.85 ms taking lists + 10.15 ms waiting at present on the title's threads, 16.31 ms on `larp-submit-ahead`; worst 575.1 ms |

The picture was not read by the orchestrator on any of them (the owner drove); S14's picture check is
a row for the owner's eye. An earlier launch attempt of `instr-read-1` before the owner's green light
was stopped at startup (13:45:19, never reached the world, not recorded; artefacts left in the run dir).

## Pending

- `topology-1` ran on master `6104703c`, binary `95b25816…`, launcher defaults + `LARP_PASS_NAME=1`:
  34 in-world samples, median 41.2 ms, worst 237.5 ms, zero over 60; the new line read raw 3 (branch
  not taken) and raw 19 (rectangle geometry stage branch taken); raw 17 never appeared, raw 32 not
  seen in the route; zero rectangle fallback warnings. Recorded.
- C-1 (`SMALL_MAX` raise in `heapfeed`) queued; G-1 (the diagnostics refused-write count in a run)
  queued low; G-2 owner's eye on S14's picture.
- No lane branch is unmerged; no worktree exists; no unit is active.
