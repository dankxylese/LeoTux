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

## 0. Status (2026-12-09)

All six imports are merged at master `5cc903ae` - `6e1c82a`, `c5afd02`, `e94d3ce`, `9adc437`,
`b53f699` and the test-only `7e48417` - each through its own lane, checked with `cargo check -p larp`
and the `larp-gpu` lib suite under the vkd3d-proton prefix (**433 passed, 0 failed, 31 ignored**),
and independently verified (six verifiers, all PASS WITH NOTES; the notes' corrections are folded
into the lane logs and this page in the same commit).

The two measurement candidates were settled the same day. **`447b9cb` (dstorage, a handle per
worker) is inert here and was not merged**: a probe under Wine fails the seek-penalty ioctl with
`GetLastError=50` (ERROR_NOT_SUPPORTED), so the layer keeps its single handle. **`be97eb5` was
taken** (master `190df544`) after a sparse pair that read 29.9 vs 29.3 ms median with no faults
and no corruption; sparse-on itself works on RADV, which the default stack never exercises.

Two more imports landed at master `5bd26f95`, both verified: **`9b3d8db`** (the reciprocal that
feeds a quantiser is shifted to the rounded value, so SSR stops resolving in 4x4 squares) and
**`43620b3`** (a flight-claimed trigger or IJKL key no longer fires the mouse/stick fallback; it is
inert on our default preset, which claims neither). Gates: a `cargo check` that includes the test targets, clean,
`larp-shader` host **52 passed / 0 failed / 4 ignored**, `larp-hle` under Wine **315 passed /
0 failed / 8 ignored** (with `DISPLAY` set; without it the window test fails, which is the
environment, not the lane). The first game run after this merge re-translates every shader once -
`lower.rs` is hashed into the shader-cache identity - while pipeline blobs, keyed by their
translated code, only recompile where the DXIL changed; the tell is `shader_cache_misses` up with
`loaded_with_blob` and `created_without_blob` at their usual figures.

Three more imports landed the same night, each through its own lane and gate. **Even pacing**
(`b2d5415`, ported by hand - the fork's version paces to the *asked* interval and would be inert
at our ~28 ms frames): `LARP_EVEN_PACING=1`, off by default; `larp-gpu` read **443 passed / 0
failed / 31 ignored**. Its one open question is whether the title ever issues a *blocking* origin
wait - the switch is gated on one, and the module doc says the origin is polled; one run with
`LARP_CARD_TIMES=1` answers it. **gfx10 decode** (`4385d73`: operandless VOP1 lengths, the VOP3
CMPX destination) and **descriptor slots** (`88c323f`+`5c926aa`: a slot showing a texture the title
released at a frame reset becomes the null view instead of pinning it) - gates: `larp-shader` 52
lib + 2 decode (host), `larp-gpu` **446 passed / 0 failed / 31 ignored** on the merged tree. The
slot lane needed three adaptations, two of which are stronger than the fork (`Stripes::at`; retire
instead of an own-thread drop) and one cost the note now records: the walk scans every view heap
every 2 s under the heap-list read lock, so a hitch at that cadence is this walk, not the layer's
frame path.

**The scans that informed this round** are beside the older reports as
`upstream-checks/report-scan-fork-remainder.md`, `report-scan-upstream-issues.md` and
`report-scan-switches.md`. Their leads, in order of value: `LARP_ALIAS_SHARE=1` (a Wine alias-pool
threshold of 10 GiB means a 16 GiB card never shares; issue #4053 reports a 16 GB RADV box fixed by
it - a one-env-var A/B against our 16.96 GB plateau); issue #3003 (our stutter's published twin:
5 s-window p99 over 50 ms goes 16.7% to 41.9%, no fix); the streaming structural causes (#3692
serial CPU detiles, #3691 zlib re-inflate, both with open PRs); and the switch sweep's finding that
the releases page's AMD switch list has no source in either tree except the ones we now carry.

**The four queued runs, done (2026-12-09/10).** The pacing question is answered: `LARP_CARD_TIMES=1`
shows the origin is **polled** (1 poll a frame, ~0 ms) and the blocking wait is the flip's, so
`LARP_EVEN_PACING` cannot act on this title and its A/B is cancelled - the port stays as the record,
off by default. The alias-share A/B is a **real result**: with `LARP_ALIAS_SHARE=1`, nine hours of
play peaked at **14,632 MB of a ~15,000 budget (97.5%)**; without it, the 1h44m control climbed to
**16,800 MB of 16,368 (102.6%)**, and the earlier 78-minute play run did the same (16,960 of
16,368). Two default-stack sessions over budget, one sharing session under it for nine hours - the
recommendation - taken by the owner on 2026-12-10 - is `LARP_ALIAS_SHARE=1` in the local
`~/.config/larp/linux.env`, recorded as a launcher-default candidate. The slot walk's live arm fired twice on real releases
(`slots=20 textures=2`, `slots=30 textures=3`, `not_counted_made=0`).

**`3db0348` is closed as not our bug.** A read-only review settled it: our `copy_into_block` never
resolves a host layout at all (it brackets the copy with one `uses(.., COPY_SOURCE)` and leaves the
subresource to the title's own ranged barrier), the fork's `layout_of_now`/`resolve_subresource_layout`
shape does not exist upstream, and `Wait::CopyAfter` is only needed by the fork's bracket design -
our GPU-side `CopyAfter` sits in `copy_owned`. The conflicting hunk patches code we never had.

## 1. Upstream larp: 4 take, 5 measure, 21 ignore

TAKE — import as their own lanes; three are correctness, one is a one-line guard:

| commit | what it fixes | where | why it matters here |
|---|---|---|---|
| `6e1c82a` | a held queue wait/signal, or a late signal, kept only a raw fence address; it now holds a `FenceRef` (add_ref on construction, release on drop) | `fence.rs:87`, `queue.rs:969` | the set's only use-after-free; pure larp COM lifecycle, identical under vkd3d |
| `c5afd02` | a `Sampler`/`ConsoleSampler` record landing in a heap of views becomes the null view instead of `CreateSampler` | `descriptor/host.rs:3463` | the path that faulted in the AMD driver's compiler; our vendor, our descriptor model |
| `e94d3ce` | packed index-buffer sizing read only the first 4096 block records, under-sizing the host copy the decode pass then read past | `bvh.rs:55-77` | RT is on. The lane's read of the decode pass qualifies it: DECODE selects its record with `tri >> 21`, so only records 0-2047 were ever addressable and the under-copy could not be hit through our path. Take it as a guard; its observable effects are a larger copy (up to ~2 MiB per >4096-record geometry) and a possible counted `Refusal::NoCopy`. No log token exists for the block count — the commit does not print one |
| `9adc437` | `offset + bytes` on the input-element running offset saturates | `pipeline/host.rs:353` | one line, bit-identical in range; same family as our own A3 view-range guard |

MEASURE — plausible, but each needs its own arm before it earns a lane:

| commit | what it changes | the arm that decides it |
|---|---|---|
| `447b9cb` | dstorage reads borrow a `ReOpenFile`d handle per worker instead of serialising on one | **Measured 2026-12-09: inert here, no merge.** A probe under Wine (`CreateFile` + `IOCTL_STORAGE_QUERY_PROPERTY`, the same handle the layer queries) fails with `GetLastError=50` (ERROR_NOT_SUPPORTED) on a file, a directory and `C:\windows\win.ini`; `seek_penalty()` is `None`, `no_readers` stays true, and the single-handle path is what runs. Upstream's own test fakes the answer, so it cannot see this |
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
(placed-view fill lines), `fdb35be`/`3e6c00c` (CPU scratch), `3443405` (folder log), `d4ebcd8` (a dstorage mip-test flake), `06c7b85`/`2d910ba`/`37fa8a2`/`782b23e` (docs), and `c99392f` (a
frame-generation size warning whose call site never runs with FG off).

`7e48417` was reclassified from IGNORE to TAKE on 2026-12-08: its flake fired in our first full
gate (432 passed, 1 failed - exactly `seqlock_concurrent_land_and_upload_never_produce_false_different`),
and with it the merged suite read 433 passed, 0 failed, 31 ignored. It is test-only.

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

- **TAKE `b53f699`** — a ten-line hunk: the placement budget's read-then-`fetch_add` becomes `fetch_update`
  (`cardmem.rs:248-252` in our tree), so two concurrent placements cannot both pass the 80 %
  test. Three lines, own concurrency test, card-independent, and it is larpcity PR 727, so the
  next base bump carries it anyway.
- **TAKEN `be97eb5` (measured 2026-12-09, merged)** — the graphics queue now goes behind the
  copies already sent before it maps or unmaps tiles of a geometry piece
  (`tiles_behind_copies`, opt-out `LARP_TILES_AFTER_COPIES=0`). With
  `LARP_WINE_NO_SPARSE=0` the layer does take the sparse path on RADV (the startup line says the
  RT structure memory and positions' pool are reserved buffers, mapped), and the pair - same
  build, same guided-mission scene - read 29.9 vs 29.3 ms median (p90 34.9 vs 31.5), no faults,
  no corruption with the wait off. The wait costs nothing measurable; the hazard it prevents is
  not observable from a log, so it is a guard for the sparse configuration, not a proven fix.
  The default stack still runs `LARP_WINE_NO_SPARSE` and never reaches it.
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

## 3. Import plan: cherry-pick, never move the base

The owner's rule (2026-12-08): the base stays at `645cc19`; upstream and the fork are sources of
individual commits, taken one at a time. No rebase, no base import. Each candidate is tested the
same way — fetched into this repository, cherry-picked onto `master` in a throwaway worktree (staged, not committed) — and
only then is a lane opened for it (test-first where it is code, a verifier per change).

Tested this way on master, **11 of 14 apply clean**; three need hand work:

| source | commit | onto our master |
|---|---|---|
| larp | `6e1c82a` fence refs | **clean** — 3 files |
| larp | `c5afd02` sampler in a heap of views | **clean** — 1 file |
| larp | `e94d3ce` packed index-buffer sizing | **clean** — 1 file |
| larp | `9adc437` saturating element offset | **clean** — 2 files |
| larp | `447b9cb` dstorage handles per worker | **clean** — 2 files |
| larp | `e33e369` stage sweep outside the lock | **clean** — 3 files |
| larp | `9b3d8db` v_rcp rounded | **clean** — 2 files |
| larp | `43620b3` flight-claimed triggers | **clean** — 3 files |
| larp | `7e48417` seqlock test waits for an uncontested Equal | **taken 2026-12-08** — test-only, 1 file; the gate's only failure was its flake |
| larp | `9b3d8db` reciprocal rounding for a quantiser | **taken 2026-12-09** — 1 file; host 52/0/4 |
| larp | `43620b3` flight-claimed input isolation | **taken 2026-12-09** — 2 files; hle 315/0/8 |
| fork | `4385d73` gfx10 decode: operandless VOP1, VOP3 CMPX | **taken 2026-12-09** — 3 files; shader 52 lib + 2 decode (host) |
| fork | `88c323f`+`5c926aa` released-texture slots | **taken 2026-12-09** — 3 adaptations; gpu 446/0/31 |
| larp | `58a733c` lod_scale hold | **conflict** — `hle/settings.rs`, the add/add at `pub fn hooked` against our F7 block; keep both, ours first |
| fork | `b53f699` atomic placement budget | **clean** — 1 file |
| fork | `be97eb5` graphics-behind-copies before tile maps | **clean** — 3 files |
| fork | `d9a350d` button prompts see KB+M | **clean** — 2 files |
| fork | `fdfe2bd` SEH compiler guard | **conflict** — `pipeline/make.rs` (worker-switch rename against a newer file) and the env-vars doc; its `pipeline/blobs.rs` + `build.rs` + `d3d12ma/seh_guard.c` half is where the value is and can be taken alone |
| fork | `3db0348` multi-subresource layout | **conflict** — `list.rs:1643/1684`; the shape it patches does not exist in our newer `copy_into_block`, so this is a port, not a cherry-pick |

What that means in practice: the four upstream correctness fixes and `b53f699` are three-command
lanes (fetch, cherry-pick, test), not a merge campaign. `58a733c` is the only upstream item whose
hunk sits on ours; the fork's two hard ones are optional (one is partial by design, the other a
review question).

**Order.** Correctness first (`6e1c82a`, `c5afd02`, `e94d3ce`, `9adc437`, `b53f699`), each with its
test and verifier; then the two that are gated on a measurement (`447b9cb` one run for the
seek-penalty answer, `be97eb5` one A/B with `LARP_TILES_AFTER_COPIES=0`); then `e33e369` once a
descriptor-heavy baseline exists; `9b3d8db`/`43620b3` at leisure (no-op-expected shader change,
mnk-only input). `58a733c` only if we set `lod_scale` at all. Never the duplicate `434ceb0` (our
A1 gate says the same thing, differently and cache-honestly), and never the fork-only modules
(`42f2cf5`, `bc065f6`, `4dad2cf`, `cf78829`) as cherries.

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

1. **Correctness lanes, in order**: `6e1c82a`, `c5afd02`, `e94d3ce`, `9adc437`, `b53f699` — each
   cherry-picked onto `master`, test-first where a test can be written, a fresh verifier per
   change. `6e1c82a` is the only one with no run attached: the fix is correct whether or not the
   title releases fences early.
2. **Two measurement runs**: `447b9cb` (does Wine answer the seek-penalty query? one run, its own
   debug line) and `be97eb5` (`LARP_TILES_AFTER_COPIES=0` A/B at the reference spot).
3. **`e33e369`** only after a descriptor-heavy baseline exists — it moves descriptor retirement
   under load and wants p99 plus a long-session memory check.
4. **`9b3d8db` / `43620b3`** at leisure; **`58a733c`** only if we set `lod_scale`; **`fdfe2bd`'s
   blobs/build half** if a build-side crash ever appears.
