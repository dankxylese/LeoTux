# lane measure-sparse — the two measurement arms: dstorage handles, tile maps behind copies

2026-12-09, static plus two runs. Base: master `e1c53fe6`; binary `8fdd3860…` (release, this
branch). One cherry-pick on the branch: `5785794b` = fork `be97eb5`, clean. The other candidate,
`447b9cb`, was measured before any run and did not earn a lane.

## `447b9cb` (dstorage: a file handle per worker) — inert under Wine, not merged

The change opens a second, third … handle per reader only when the volume says it does not pay for
seeks: `no_readers: seeks != Some(false)` (`dstorage.rs`), where `seeks` is what
`IOCTL_STORAGE_QUERY_PROPERTY` / `StorageDeviceSeekPenaltyProperty` answers for the opened file.
Upstream's test fakes that answer, so it cannot see the host.

Measured with a probe outside the game (`/home/manse/.hermes/cache/scratch/seekprobe/seek.exe`):
`CreateFileA` on the archive's path plus the same ioctl, under the same Wine. On a file in
`run-dirs/leotux-645cc19/`, on a directory, and on `C:\windows\win.ini` the ioctl fails with
`GetLastError=50` (**ERROR_NOT_SUPPORTED**). Wine does not answer the question, so `seeks` is
`None`, `no_readers` stays true, and the pre-existing single-handle path is what runs. The commit
is a no-op here; it stays unmerged, and the review page records it as inert rather than as a take.

The debug line that would carry the answer (`dstorage: file opened … seek_penalty=?`) is at debug
level, and a release build caps the filter at info — so the probe was the cheaper and conclusive
route; no diagnostics build was needed.

## `be97eb5` (tile maps behind the copies already sent) — merged

Reachability first: the default stack runs `LARP_WINE_NO_SPARSE` (no reserved buffers), so tile
maps never happen and the commit would be inert. With `LARP_WINE_NO_SPARSE=0` the layer does take
the sparse path on this box — RADV accepts reserved buffers:

```
tiled resources on the host device: ray tracing's structure memory and positions' pool are
reserved buffers, mapped
```

Two runs, same build, same guided-mission scene, differing only in `LARP_TILES_AFTER_COPIES`:

| run | samples | sample median | fps | p90 | worst | draws (first → last) | faults |
|---|---|---|---|---|---|---|---|
| `sparse-on-tiles-default` | 43 | 29.9 ms | 33.5 | 34.9 | 253 ms | 1,493 → 11,391 | none |
| `sparse-on-tiles-off` | 51 | 29.3 ms | 34.1 | 31.5 | 324 ms | 1,090 → 8,481 | none |

Both clean (`title: ending (suspended)`, exit 0), VRAM ~12.4 GB, no device removal, no picture
corruption seen with the wait off. The medians agree within 2 %, p90 within 10 % — the wait costs
nothing measurable at this scene. What the pair cannot show is the hazard itself: a mapping racing
in-flight copies fails as intermittent corruption, not as a counter, and the tile path logs
nothing per map. Merged as a correctness guard for the sparse configuration, with that limit
written down; the default stack does not exercise it.

The draw counts are the title's own and follow the mission's guided movement — they are not a
control, and neither build can move them by drawing more or fewer times.

## What this lane leaves open

- Whether sparse-on has a cost of its own against the same scene with sparse off. The pair above is
  sparse-on on both sides; the anchor (27.8 ms at ~5,100 draws) is a different scene and cannot be
  subtracted.
- The `Refusal::NoCopy` / tile-map counters do not exist, so the sparse path's health is judged by
  the eye and by the absence of faults.
