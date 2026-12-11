# A/B — mimalloc against the system heap (2026-12-12)

Both legs the same binary source (master `5b3148f8`), same switches, same route driven back to back, the
game on the Misiats SSD and swap on `sdd`. The only difference is the app's allocator: `ab-mimalloc-on`
built with the `mimalloc` feature (verified by content — 6 `mimalloc` strings in the binary), `ab-mimalloc-off`
built `--no-default-features` (0 strings). Neither arm is visible in the log, so the binaries were
checked each time they were copied into place.

## Results

| | mimalloc | system heap |
|---|---|---|
| in-world samples | 10 | 10 |
| min fps | 10.6 | **14.3** |
| p10 | 15.2 | **17.7** |
| median | 21.4 | **24.6** |
| max | **33.7** | 30.7 |
| reads/s | 1,701 | 1,725 |
| µs a read | **2,282** | 2,464 |
| lowest available memory | 18.5 GB | 18.0 GB |
| peak swap | 17.7 GB | 17.5 GB |
| peak process RSS | 3.1 GB | 3.3 GB |

**The system heap reads better at every percentile below the maximum**, on the same route and in the
same session, and uses no more memory. mimalloc's per-read advantage (2,282 against 2,464 µs, 7 %) did not
translate into frames — the same pattern as libdeflate an hour earlier, which is itself informative: the
read path's wall time is not what the frame is waiting on.

## Memory

mimalloc's known risk in a swapping workload — freed pages held until its purge delay — did not show:
RSS peaked at 3.1 GB against 3.3 GB for the system heap, and the swap high-water mark was the same (17.7
against 17.5 GB). The 17 GB of swap in both legs is the title's working set, not the allocator's.

## Decision

**`default = []` on the `larp` crate: the system heap is the default and mimalloc stays behind
`--features mimalloc`.** The dependency, the feature and the build recipes stay in the tree and in the
lane record, so an arm is one flag away. This follows the same rule as libdeflate: the default is the arm
that measured better on this box, and both alternatives remain buildable.

## What this does not settle

Two drives are not a controlled experiment — the routes were hand-driven and each leg is 10 in-world
samples. But the direction is consistent across every percentile except the maximum, the memory figures
are equal, and the same shape appeared in the libdeflate pair, which makes "the floor is not the read
path's CPU" the reading that survives both.
