# Upstream at the tip: the 30 commits after our base, and larp-amd's unjudged work

2026-12-08, static review (nothing built, nothing launched). Our base is larpcity/larp
`645cc19`; upstream `origin/main` is `4cca837` (2026-12-08 20:07Z), 30 commits ahead. The fork
`iceboerg00/larp-amd` is at `6b5c936` (its *amd-4.6.1* merge, 2026-12-08 10:21Z) with 213 of its
own non-merge commits, 16 of which were never judged. The full working reports are
`upstream-checks/report-larp-4cca837.md`, `report-larp-amd-4.6.1.md` and
`report-rebase-risk.md` beside the earlier two.

The box: RX 7800 XT (RDNA 2, 64-lane waves), RADV/Mesa, Arch, GE-Proton 11-14 via umu-launcher
with vkd3d-proton, 4K, ray tracing on, frame generation off. larp is a CPU-side D3D12
implementation, so what reaches us is its own object lifecycles and arithmetic; what is keyed on
NVIDIA, on Windows, or on a driver its authors ship does not.

## 1. Upstream larp: 4 take, 5 measure, 21 ignore

TAKE — import as their own lanes; three are correctness, one is a one-line guard:

| commit | what it fixes | where | why it matters here |
|---|---|---|---|
| `6e1c82a` | a held queue wait/signal, or a late signal, kept only a raw fence address; it now holds a `FenceRef` (add_ref on construction, release on drop) | `fence.rs:87`, `queue.rs:969` | the set's only use-after-free; pure larp COM lifecycle, identical under vkd3d |
| `c5afd02` | a `Sampler`/`ConsoleSampler` record landing in a heap of views becomes the null view instead of `CreateSampler` | `descriptor/host.rs:3463` | the path that faulted in the AMD driver's compiler; our vendor, our descriptor model |
| `e94d3ce` | packed index-buffer sizing read only the first 4096 block records, under-sizing the host copy the decode pass then read past | `bvh.rs:55-77` | RT is on; silent geometry corruption. Log `blocks` once so we learn whether the title exceeds 4096 |
| `9adc437` | `offset + bytes` on the input-element running offset saturates | `pipeline/host.rs:353` | one line, bit-identical in range; same family as our own A3 view-range guard |

MEASURE — plausible, but each needs its own arm before it earns a lane:

| commit | what it changes | the arm that decides it |
|---|---|---|
| `447b9cb` | dstorage reads borrow a `ReOpenFile`d handle per worker instead of serialising on one | our launcher defaults to 10 workers, so the win is real *if* Wine answers the seek-penalty query; one run must show `seek_penalty=Some(false)` in the debug line, else it is inert |
| `e33e369` | descriptor stage-table sweep walks a quarter of the table per call and moved before the submit lock, retirements batched | descriptor-heavy frame: p99 before/after, descriptor-fault watch, long-session memory (slots retire up to 4 sweeps later) |
| `9b3d8db` | `v_rcp_f32` corrected to the nearest reciprocal when a quantiser reads it | emitted DXIL changes for ~1/90 reciprocals: count the changed pipelines, diff SSR/water reflections; expected a no-op on RADV |
| `58a733c` | holds the world LOD scale at the value `lod_scale` asks for, keyed on the image's blake3 | set `lod_scale` and look for the "object detail distance put back" line; a build whose blake3 is not in the table gets one warn and no hold. Also the only real rebase collision (below) |
| `43620b3` | a flight-claimed trigger or IJKL key no longer falls back to the mouse's LMB/RMB or the right stick | one flight on the mnk profile with `flight_fire = Mouse1`; mnk-only, and our hunks sit ~350 lines away |

IGNORE, in groups: **NVIDIA / 32-lane shaped** `d052297` (lane pairs fire only under
`host_uses_wave32()`, `emit/mod.rs:581`), `70807aa` (sampler blobs behind `on_wine() \|\| !nvidia`,
`samplers.rs:95`), `072fb47` (one NVIDIA shadow hash + offline translate). **Windows or
multi-process** `1cfbb4d` (rename over an open destination; Wine's succeeds), `95974ea` (`.asi`
mod loader), `4a9ded8` (UNC media paths), `2a9b9f0` (cache dirs with `..`; ours are canonical).
**Opt-in, diagnostics, docs, tests** `355755b` (reverb bypass), `4d6b1c2` (`LARP_STACKS`), `a832093`
(placed-view fill lines), `fdb35be`/`3e6c00c` (CPU scratch), `3443405` (folder log), `7e48417`/
`d4ebcd8` (test flakes), `06c7b85`/`2d910ba`/`37fa8a2`/`782b23e` (docs), and `c99392f` (a
frame-generation size warning whose call site never runs with FG off).

**Delta exposure:** 25 of the 30 never touch a file we own. Five do — `mouse.rs` (×2),
`vehicle.rs`, `emit/lower.rs`, `hle/settings.rs`, `dlssfg.rs` — and four of those are hunk-disjoint
by hundreds of lines. Nothing in the set touches `shaders/replace/`, `locales/`, `play.sh`,
`linux/`, `scripts/`, `tests/` or `docs/knowledge-base/`.

## 2. larp-amd: what is actually ours to take

Of the fork's 213 own commits, 16 sit above the last judgement. Only `42f2cf5` and the merge are
strictly newer than the tree that report read; the rest were present but never itemised. Two are
already in our base (`c7d9aa1` descriptor slot retirement, `126c170` save-blob retention — both
larpcity PRs 725/726). Ten patch code we do not have (the fork's own MNK layer, Anti-Lag 2, XeSS
frame generation, the FSR-FG proxy) or are docs.

- **TAKE `b53f699`** — the placement budget's read-then-`fetch_add` becomes `fetch_update`
  (`cardmem.rs:248-252` in our tree), so two concurrent placements cannot both pass the 80 %
  test. Three lines, own concurrency test, card-independent, and it is larpcity PR 727, so the
  next base bump carries it anyway.
- **MEASURE `be97eb5`** — the graphics queue now goes behind the copies already sent before it
  maps or unmaps tiles of a geometry piece (`tiles_behind_copies`, opt-out
  `LARP_TILES_AFTER_COPIES=0`). Our tree has only the other direction (`host.rs:10389-10392`);
  `sparse.rs:542/545` maps/unmaps with nothing behind the copies. Whether vkd3d-proton exposes
  the hazard is unverified: one streaming A/B, frame rate at the reference spot unchanged.
- **MEASURE, conditional, `fdfe2bd`** — an SEH `__try` around host `Create*PipelineState`
  (`LARP_COMPILER_GUARD`, on by default on AMD). It guards *amdxc64*, which nothing loads under
  Wine, and a guard that silently skips pipelines on RADV is a missing draw, not a recovery. Take
  only if a build-side crash ever shows a faulting create; if taken, default it off here. Its
  `pipeline/blobs.rs` + `build.rs` + `d3d12ma/seh_guard.c` half applies clean.
- **Review question only, `3db0348`** — multi-subresource layout in `copy_into_block`. The code it
  patches does not exist in our newer `list.rs:1632-1677`, so it cannot apply; the open question
  is whether our class-based bracket picks mip N / slice N's layout for a readback.

**A1 under Wine — answered, and we are not exposed by default.** The fork's `434ceb0` turns
`LARP_NO_LIVE_QUADS` off under Wine because the lists produced coloured spots on lights under
Proton/RADV (our A1 imported that list). In our tree the gate is a host bit, not an env var:
`host.rs:3164-3169` sets `windows_amd = !on_wine() && vendor == 0x1002`, and `emit/mod.rs:497-509`
takes the list only when that bit is set. So an unset variable takes nothing here, which is why
the live-quad exercise run was clean. Two residual paths reach the list anyway: the
translation-error fallback to a form without live quads (`emit/mod.rs:667-671`), and an explicit
`LARP_NO_LIVE_QUADS=1` / named program opt-in. Do not import `434ceb0` — it would duplicate the
state through the environment and change the shader-cache key's honesty; the one check worth
making is that a run log carries no live-quads start line on this box.

## 3. Rebase plan: one step, one conflict

- **Rebase the delta onto `4cca837` as one import**, not 30 cherry-picks. A machine three-way merge
  of the whole delta produces exactly **one** code conflict: `crates/larp-hle/src/settings.rs`,
  where `58a733c` (lod_scale) inserts right after `pub fn hooked`, the same seam as our F7
  settings block. Keep both, ours first — no name or call-graph overlap.
- **Re-read six auto-merged files by eye** (`host.rs`, `mouse.rs`, `vehicle.rs`, `emit/lower.rs`,
  `dlssfg.rs`, `descriptor/host.rs`). The nearest miss is `c99392f`'s `host.rs` insert ending three
  lines above our `struct Meter` hunk; and `c5afd02`'s null view and our own `buffer_null` reasons
  describe the same mechanism from two sides.
- **Docs last within the rebase**: our README/AGENTS/.gitignore text survives with upstream's new
  lines folded in; `docs/knowledge-base/`, `scripts/` and `tests/` are ours alone.
- **Then the fork**, in this order: `b53f699` (clean) → `be97eb5` (clean) → `d9a350d` (clean) →
  `fdfe2bd`'s blobs/build/SEH half (clean) → `3db0348`'s `host.rs` half (clean) → `f3db608`'s
  `hle/settings.rs` slice and replacement shader (clean). Resolve the fork's drift conflicts
  (`descriptor/host.rs`, `dlssfg.rs`, `list.rs`, `larp-game/settings.rs`, `apps/larp/src/hooks.rs`)
  by taking theirs and re-adding upstream's newer context — all nine reproduce identically on a
  pristine `645cc19` control, so none is ours.
- **Drop `434ceb0`.** **Defer `42f2cf5`, `bc065f6`, `4dad2cf`, `cf78829`** — they need fork-only
  modules (`mnk.rs`, `antilag.rs`, `xefg.rs`) that neither tree has: real ports, not cherries.

Cost in files: the delta is 80 files / 4,098 insertions; the 30 commits enter 13 of our files
across 15 commits, and one of those files needs a hand resolution. One duplicate to discard, three
fork ports to decide, five fork drift resolutions to accept-and-read, six of ours to re-read once.

## 4. What this review could not settle

- Whether Wine answers the seek-penalty query (`447b9cb`) — one run with debug logging decides it.
- Whether RADV's quotient is ever 1 ULP off where `9b3d8db` corrects (`lower.rs:5046`); the
  evidence is NVIDIA's.
- Whether the title exceeds 4096 block records in a packed index buffer (`e94d3ce`).
- Whether our image's blake3 matches the `lod_scale` table (`58a733c`) and whether we set it.
- Whether vkd3d-proton serialises `UpdateTileMappings` internally (`be97eb5`), and how it maps our
  `TILED_RESOURCES_TIER_2` request onto RADV.
- Whether an SEH `__try` built by our clang-cl wrapper catches a fault inside RADV and leaves the
  device usable (`fdfe2bd`).
- Which control profile our runs use (mnk vs pad), which decides whether `43620b3` and `4cca837`
  are reachable at all.

## 5. Proposed next steps

1. **The rebase** — larpcity `4cca837` as one import, delta re-applied, the `settings.rs` seam
   resolved by hand, the six files re-read, then a build and the four TAKEs as separate lanes
   (test-first each: fence lifetime, sampler-in-views, block-record sizing, saturating offset).
2. **`b53f699`** — three lines and a test, either on the new base or now.
3. **Two measurement runs**: `447b9cb` (does the seek-penalty answer?) and `be97eb5`
   (`LARP_TILES_AFTER_COPIES=0` A/B at the reference spot).
4. **`e33e369`** only after a descriptor-heavy baseline exists — it moves descriptor retirement
   under load and wants p99 plus a long-session memory check.
