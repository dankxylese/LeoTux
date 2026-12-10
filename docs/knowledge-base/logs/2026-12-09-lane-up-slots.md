# Lane up-slots — 2026-12-09 — fork `88c323f` + `5c926aa`: slots that showed a released texture are made null

Branch `lane/up-slots`, worktree `worktrees/up-slots`, from `master` `1b2ce497`. Both commits
cherry-picked with `-x`, so each trailer names its source commit.

| commit | what |
|---|---|
| `f8996895` | `88c323f`: `Resource::drop` notes the released host copy; a thread of its own makes null the title slots that still show one. 3 files, +95/−0. Applied textually with no conflict, but not compile-clean until the Stripe fix below. |
| `be85cfb8` | `5c926aa`: the line's count split into made / not counted made, with the walk extracted and three tests. 2 files, +177/−30. |

## What the port changes

- **The pin.** A host slot keeps (`kept`) the resource it shows until the title writes the slot again
  (`HostHeap::keep`), on purpose: a shader that computes its own slot index reads the stale slot, and a
  freed resource read there is a GPU page fault.
- **The reset.** At a frame reset (a respawn; an upscaler change in the F10 panel) the title releases
  the frame's render targets and makes the new ones in *other* slots. The old slots are never written
  again, so they pin the old targets for the rest of the run — the fork measured about 100 targets,
  0.4 to 0.9 GB at 4K, and, near the card's budget, the driver evicting hot resources until a restart.
- **The walk.** `Resource::drop`'s `made` branch now calls `crate::descriptor::released(&host.texture)`
  (and its colour twin's) before `host::retire` — `resource.rs:2683` — which pushes a COM reference
  into `descriptor::RELEASED` (`descriptor.rs:314`). Holding the reference is what keeps the address
  from being reused by a new resource before the walk that looks for it. A thread of its own
  (`larp-released-slots`) takes the list every 2 s and, for every registered shader heap, calls
  `HostHeap::unmake_released` (`descriptor/host.rs:1227`): each title slot that still shows one of the
  released copies is made null under the stripe lock every making holds, as `unmake_shown` already does
  for the registry's textures. A slot the title writes again is made again. The line
  `descriptors: host slots that showed textures the title released made null` (INFO, at most 8 per run,
  only when at least 16 slots went) carries `slots=`, `not_counted_made=`, `textures=`.
- **What was already here, and what was not.** `unmake_shown` (registry textures, at a linger's end),
  `keeps`/`view_slot_returning` (a slot given back to the pool) and `keep`'s pinning all predate this
  lane. Nothing walked the slots for a resource freed while its slot stayed neither written nor freed —
  that gap is this port.

## Adaptations (fork → this tree)

1. **`MADE_STRIPES` → `Stripes::at`.** The fork takes `self.made_locks[index & (MADE_STRIPES - 1)]`;
   this tree's slot locks are a per-heap mapping chosen once (`descriptor/host/stripes.rs`,
   `LARP_DESCRIPTOR_STRIPES`). The cherry-pick applied textually and would not have compiled; commit
   `f8996895` carries `self.stripes.at(index as u32)`.
2. **`drop(gone)` → `crate::host::retire`.** The fork drops the noted copies on its own thread; here
   every host copy a submission may still read is retired, so each one goes the same way. Same
   refcount argument (the slot's own reference was retired by the unmaking), but the tree's rule
   rather than the fork's comment.
3. **The walk is a free function.** `released_slots(slots, shows, unmake) -> [u32; 2]`
   (`descriptor/host.rs:4298`) holds the selection and the counting; the heap supplies one predicate
   (`HostHeap::shows_released`, `:1252`, used both by the walk and by the re-check under the lock) and
   one per-slot closure. This is what makes the reset's case askable without a device, the same shape
   `give_back` already has at the bottom of the file.
4. Nothing else was renamed or reshaped: `unmake`'s early return on a make key of `0`, `keep`,
   `null_view`, `cpu`, `SHADER_HEAPS` and the `Heap::host` cast are the fork's names here too.

## Is the second commit needed for the first?

- **For slot state: no.** The first commit's `n += 1` counts every slot the walk made null, the
  fallback branch included, so the line's `slots` is not under-reported by the first commit on its own.
  The second commit changes no slot's state.
- **For the line: yes**, and in exactly the sense the second commit's message claims. `unmake`
  (`descriptor/host.rs:1287`) returns early when the slot's `made` key is `0` — a slot the layer did not
  count made — and leaves `kept` as it was; the walk then writes the null and clears the slot itself.
  Without the split, such a slot is reported as one `unmake` made, and nothing in the log says whether
  that second path is taken at all.
- **Correction to the brief's premise, recorded rather than glossed:** the count that would
  under-report is `unmake`'s own return (it answers nothing when it returns early); the first commit
  does not use it — it counts the slot. So the second commit is a count split, not a behaviour fix, and
  the honest statement is "needed for the line to mean one thing", not "needed for the nulls".

## How far the `not counted made` branch is reachable — read, not measured

Every place a title slot's make key is stored as `0`: a write of a buffer view or of a view whose copy
waits (`descriptor/host.rs:1947`, `later` → key `0` *and* `keep(None)`, so nothing is pinned), a record
that names no view (`:1846`, `:1983`, cleared again through `make_null`). The one place a slot can hold
a resource while its key reads `0` is `skip_keep_none` (`:2003`): with the view-mirror fast path on and
the slot already holding the wanted null kind, `keep` is skipped. So in this tree the fallback is a
guard first and a live path second — one extra `shows` re-read per candidate, in exchange for the
promise ("a slot that showed a released texture stops pinning it") holding whatever the key says. Not
proven live; `not_counted_made` in the INFO line is the witness that would settle it in a run.

## Tests — three, all added in `be85cfb8`, none needing a device

| name |
|---|
| `descriptor::host::tests::a_slot_that_showed_a_released_texture_at_a_reset_is_made_null_and_stops_pinning` |
| `descriptor::host::tests::a_second_walk_over_the_same_released_textures_makes_nothing_null` |
| `descriptor::host::tests::a_reset_s_slots_are_all_made_null_and_no_other_slot_is` |

Neither upstream commit ships a test, so the brief's "if none covers it" applied. What they assert:
the walk finds exactly the slots that show one of the released copies (and does not walk slots past
the title's count); the `[made, not counted made]` split is `[2, 1]` for one released texture shown by
two title slots, one of them with a `0` key; the fallback's null clears the pin so a slot that showed it
holds nothing afterwards, while another texture's slot is untouched; a second walk over the same
released copies makes nothing null; and the fork's measured shape — 7,500 slots, 1,200 released
textures — makes 1,500 slots null, once each, and no other slot.

**Their limit, stated plainly.** They drive `released_slots` through a `shows` predicate and a modelled
`unmake`; they do not reach the call site (`Resource::drop` → `descriptor::released` → the thread →
`unmake_released`), nor that the descriptor written is what `null_view` makes. Reverting the call in
`Drop for Resource`, or dropping `keep(index, None)` after `null_view`, leaves them green — the wiring
is review-only, and the run's INFO line is its witness. The device test that would cover it needs a
real heap and a real released texture and is not in this lane.

## Gate — for the orchestrator

Focused (the three new names; no device, so any initialised prefix will do):

```sh
cd <repo>/worktrees/up-slots && export PATH="$HOME/.cargo/bin:$PATH" && \
WINEPREFIX=/home/manse/.hermes/cache/scratch/up-slots-pfx WINEDEBUG=-all \
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine CARGO_BUILD_JOBS=2 nice -n 19 \
cargo test --locked -p larp-gpu --lib --target x86_64-pc-windows-msvc -- --test-threads=1 --exact \
  descriptor::host::tests::a_slot_that_showed_a_released_texture_at_a_reset_is_made_null_and_stops_pinning \
  descriptor::host::tests::a_second_walk_over_the_same_released_textures_makes_nothing_null \
  descriptor::host::tests::a_reset_s_slots_are_all_made_null_and_no_other_slot_is
```

Expected `running 3 tests` … `3 passed; 0 failed`; a `0 filtered out` beside a pass is a gate failure,
not a pass by absence.

Whole library, serial (the shared `target/` keeps this to a couple of minutes):

```sh
cd <repo>/worktrees/up-slots && export PATH="$HOME/.cargo/bin:$PATH" && \
WINEPREFIX=/home/manse/A.Projects/GTA6-Emulation/victory-proton/pfx \
WINEDLLOVERRIDES='d3d12,d3d12core=n' WINEDEBUG=-all \
MESA_VK_DEVICE_SELECT=1002:747e DRI_PRIME=1 VKD3D_CONFIG=ignore_shared_fence \
MESA_SHADER_CACHE_DIR=/home/manse/A.Projects/GTA6-Emulation/mesa-cache \
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine CARGO_BUILD_JOBS=2 nice -n 19 \
cargo test --locked -p larp-gpu --lib --target x86_64-pc-windows-msvc -- --test-threads=1
```

Expected: **this master's** serial total + 3, the same failure names, device tests still `#[ignore]`d.
The 433 passed / 0 failed / 31 ignored shape the gates skill records is for `190df544`; master has
moved since, so read master's own log instead of pinning 436 here.

Non-cargo checks for this tree: `python3 -I scripts/check_no_game_data.py` (passes) and the
`tests/test_docs_*.py` loop (passes for this note). One of that loop is already red on `master` and
left alone here: `tests/test_docs_cli_flags.py` reports the three long options of master's
`systemd-inhibit` line in `docs/knowledge-base/logs/2026-12-09-note-paused-display-death.md:28` as
flags no source file mentions — master's page, unchanged by this lane.

## Measurement arm — unverified (nothing was compiled, launched or run in this lane)

Three lines, read before and after a respawn and before and after an F10 Quality → Native change:

- **VRAM, as the system counts it.**
  `video memory as the system counts it, {when}: the card's own: budget … MB, in use … MB, …` — DEBUG.
  Printed right before and right after the upscaler's FidelityFX context is made (`fsr.rs:298`, i.e.
  exactly at the F10 change) and with the minute memory line (`copystat.rs:692`).
  *Before:* the reset's targets stay in use for the rest of the session (the fork's eviction story).
  *After:* in use falls by roughly the reset's target set within a couple of seconds of the reset, and
  does not climb again at the next one.
- **The shadow's view-slot figure.** `shadow::memory_line`, once a minute:
  `memory: … placed textures kept N; …` and
  `windows of title memory outside buffers … {} of them {} MB shown by a view slot, {} let go so far {} MB`.
  The figure to watch is *shown by a view slot*: before, it carries the old frame's targets across the
  reset; after, it comes back to the live set within a tick. `placed textures kept` counts placed
  textures that have a host copy — it should barely move either way, and is there as the control.
- **The new witness.** `descriptors: host slots that showed textures the title released made null`
  with `slots=`, `not_counted_made=`, `textures=` — the direct evidence that the walk fired, at most 8
  times per run. On a 4K reset expect `textures` around 1,200 and `slots` in the hundreds to low
  thousands; `not_counted_made` is the open number from the section above.

Under Wine the fork's driver behaviour does not exist: the win here is plain VRAM not being retained,
so read the "in use" and "shown by a view slot" figures, not fps.

## Risk

- **Descriptor writes from a second thread.** Order taken: `SHADER_HEAPS` read lock → the slot's stripe
  lock → the kept lock, the same order a making takes; no path takes `SHADER_HEAPS`'s write lock under a
  stripe lock (`Heap::drop` and heap creation only). D3D12 descriptor writes are free-threaded and this
  layer already writes them from several recording threads; `retire` from this thread is the same
  SUBMIT_WINDOW path a making takes from under the same locks. Read, not run.
- **A null 2 s wide.** Where `unmake_shown` acted at a linger's end, this walk acts at its own tick: a
  slot it nulls that the title still intends to read through a list is a slot that reads null until the
  next write. The population is not only the reset's render targets — a streamed texture the title drops
  while a slot still shows it goes the same way — and the fork saw neither in its measurement. A run
  whose image regresses right after a respawn, or a texture that reads black for a frame or two, should
  suspect this first; the way to narrow it is `textures=` in the INFO line against the frame it landed on.
- **Up to 2 s of extra retention.** `RELEASED` holds COM references until the next tick, so a released
  host copy lives up to two seconds longer than it otherwise would — bounded by the reset's own set,
  and it is what keeps the addresses stable under the walk.
- **`skip_keep_none`'s key-0 slots** are now the ones the fallback covers; if a later change starts
  keeping resources with a `0` key along a hotter path, the walk still clears them, but `not_counted_made`
  will climb and that is the signal to look, not a failure.

## Files

`crates/larp-gpu/src/descriptor.rs` (+60), `crates/larp-gpu/src/descriptor/host.rs` (+176),
`crates/larp-gpu/src/resource.rs` (+6) against `master` — no lines removed — and this note.

## The verifier's round (2026-12-09)

Verdict PASS WITH NOTES. It confirmed the three adaptations are right, and two are stronger than
the fork: `Stripes::at` is not cosmetic (the fork's `index & (MADE_STRIPES-1)` would compile to a
lane no making thread takes, i.e. no locking), and `host::retire` repairs a hazard the fork's
`drop(gone)` carries (the idle gate is global, so a foreign thread's retire defers while a
submission is in flight). ABA is closed by the COM reference taken in `released`; the lock order is
`SHADER_HEAPS.read -> stripe -> kept` with the new `read -> SUBMIT_WINDOW` edge checked at every
site that drops retired objects outside the window, so no cycle exists.

Three things it added that the note had not said:

- **The tick's cost.** It walks `0..min(count, kept.len())` of *every* registered view heap while
  holding the heap-list read lock, and the batch is not reset-only - ordinary streaming releases
  keep it non-empty, so this is effectively every 2 s in steady play. On a large heap (mode 2's
  2^20 slots) that is up to ~1M mutex round-trips per tick during which heap creation and drop
  wait. That would present as a hitch, not a fault: read a hitch at 2 s cadence as this walk
  before suspecting anything else.
- **A dead walk thread is a leak, not a no-op.** `let _ = ...spawn` discards a spawn failure and
  nothing contains a panic in the loop; either leaves the batch drained never again, so every
  released host copy is retained for the run - the exact retention this lane exists to stop. The
  witness is the INFO line going quiet.
- **`not_counted_made` should read 0.** The only paths that keep a resource with a make key of 0
  store buffers (never a member of the released set) or decline to clear a previous copy, so 0 is
  the expected answer, not an open question.

Also inherited, not ours: the fallback nulls the view and clears `kept` but does not store
`null_kind`, where `unmake`'s own None branch does - the fork has the same shape. And the tests
drive the helper with modelled closures, so reverting the wiring is review-only, as the note
already says.

## The live arm (2026-12-10)

Short run on the merged master: the walk fired twice on real events and the line reads as predicted.

```
12:09:48 descriptors: host slots that showed textures the title released made null slots=20 not_counted_made=0 textures=2
12:10:58 descriptors: ... slots=30 not_counted_made=0 textures=3
```

50 slots nulled across two release events of 2 and 3 textures, `not_counted_made=0` as the
verifier predicted, no faults, 77 in-world samples (median 31.3 ms / 32 fps). Note on the menu: the
F10 layer menu has no quality/native row - the quality-affecting entry there is `graphics_preset`
(`performance` and `restore`), and "native/quality" is the launcher's `scale`, which does nothing
with `upscaler=off`. The note said "F10 Quality->Native" before; that was wrong.
