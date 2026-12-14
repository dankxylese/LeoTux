# Lane cbv-make — the heap pass makes the constant buffer views its slots need

Branch `lane/cbv-make`, worktree `worktrees/cbv-make`, from master `6b311092` (the s13-fix merge). The
batch's visual regression was s13 (`356f2cec`)'s, bisected by the orchestrator before the s13-fix lane, and
that lane's repair — the constant buffer arm at every site that reads a heap-picked descriptor's data — is
`docs/knowledge-base/logs/2026-12-14-lane-s13-fix.md`. Its fix is correct in shape and was dead in practice:
the arm reads a slot through `cbufferLoadLegacy`, and the host made nothing for a slot the heap pass did not
walk. That lane's §7 says so and names this lane's job: *give the pass those slots*.

Nothing was launched: no game run, no Wine, no Windows test binary. `AGENTS.md`,
`docs/knowledge-base/TODO.md`, the work register and the tracker are untouched; nothing merged, pushed or
rewritten; no game data, no shader dump, no disassembly in any file or in this record. No cargo ran while
a `leotux*` unit was active — `systemctl --user list-units 'leotux*' --state=active` said `0 loaded units
listed` immediately before every build, and every check was started from that answer.

## 0. What was wrong, in one paragraph

`HostHeap::note_buffer` (`crates/larp-gpu/src/descriptor/host.rs`) publishes a slot's kind in three ways:
a buffer view's **element stride**, the sentinel `SLOT_STRIDE_CBV` for a `View::Constant`, and `0` for
everything else; and it kept **two** sets, `buffers` (slots the heap pass `draw.rs`'s `heap_buffers`
walks) and — implicitly — nothing for the rest. A constant buffer view's slot went into neither: it has no
element stride (`view_stride` is `None` for it), so it never entered `buffers`. The pass therefore walked
the buffer views and only those. No draw's tables name a slot a shader picks from the heap by a computed
index, and the write path *defers* a buffer view's slot rather than making it (`make_from`'s `later`,
which `View::is_buffer` makes true for a constant view too) — so such a slot held a **null constant
buffer view** for the run, and `cbufferLoadLegacy` through it returned 0 at every site the s13-fix arms
read. The heap pass is the only thing that looks at these slots, and it was not looking at them.

## 1. Commits

| sha | what | state |
|---|---|---|
| `5af5aa5d` | `test(larp-gpu)`: four pure decisions of the pass — `names_constant_slot` (a slot written with a `View::Constant` is named to the pass), `makes_again` (the making, once per record), and `counts_unmade_cbv` with the terms a deferral needs; and the s13-fix counter test on the new signature. No production code. | **RED**: `cargo check --tests` exit 101, 24 errors (§2) |
| `3c6021fa` | `fix(larp-gpu)`: `HostHeap::constants` + `is_constant`, `constant_slots`, the bookkeeping in `note_buffer` and `buffer_slot_freed`, `makes_again` in `make_from`, `heap_copy_watched`, `Picks::copy_is_another` and the pass's walk, `CBV_MADE`, the counting rule, the pass's line. | **GREEN**: both check arms exit 0, 3/3 predicates evaluated (§5, §6) |
| `e9969795` | `fix(larp-gpu)`: the counting rule's second form — the deferral leaves a null kind of its own (`NULL_KIND_CBV_DEFERRED`), because with the failed kind resident the making that then failed was **not** counted (found while reading what the number would say in a run, not by a test: §3.3). | **GREEN** |
| `ae436bdc` and the `docs(knowledge-base)` commits after it | this record, and the corrections to it. | — |

## 2. The RED, measured, and why it is a compile-level RED

`larp-gpu` cannot be built for the host, measured, not assumed:

```
$ cargo check --locked -p larp-gpu --lib            # x86_64-unknown-linux-gnu, default target
error[E0425]: cannot find function `submit` in crate `windows_threading`
   --> .../windows-future-0.3.2/src/async_spawn.rs:264:28
error: could not compile `windows-future` (lib) due to 16 previous errors
```

So there is no host test binary of this crate, and the Wine gate (the orchestrator's) is the first *run*
of any test here. The RED the box can measure is the test's own compilation against the tree as it was:

```
$ CARGO_BUILD_JOBS=2 nice -n 19 rustup run 1.98.1-x86_64-unknown-linux-gnu cargo check --locked \
    -p larp-gpu -p larp-shader --target x86_64-pc-windows-msvc --tests
error[E0061]: this function takes 2 arguments but 4 arguments were supplied   (12)
error[E0425]: cannot find function `makes_again` in this scope                (8)
error[E0425]: cannot find function `names_constant_slot` in this scope        (4)
error: could not compile `larp-gpu` (lib test) due to 24 previous errors
EXIT:101
```

Every error is at the seam the fix adds, and the prediction stated in the test commit is what the output
shows: the pass had **no** decision to make a constant buffer view's slot, so nothing named such a slot and
nothing made it. (The first `--tests` check in this worktree, cold, took under 90 s at 2 jobs; warm
re-checks 5–31 s.)

To get more than a compile-level RED out of a crate that cannot run on the host, the predicates and their
tests are **extracted verbatim from the committed file** by a script and run with `rustc --test` — no
cargo, no Windows target, no game:

```
$ python3 <scratch>/cbv_make_probe.py       # extracts from crates/larp-gpu/src/descriptor/host.rs
wrote <scratch>/cbv_make_probe.rs
(no diagnostics)
running 3 tests
test tests::a_constant_buffer_views_slot_is_made_again_only_where_it_was_not_made ... ok
test tests::a_constant_buffer_views_slot_is_named_to_the_heap_pass ... ok
test tests::a_deferred_making_is_not_a_constant_buffer_view_that_could_not_be_made ... ok
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

The extraction copies the `NULL_KIND_*` constants, the `View` enum, the predicates and the three test
functions as they are written in the file, with two stand-ins for arms these tests never reach
(`crate::resource`/`crate::object`, and `null_kind_buf_uav`). It is a probe, not a test binary: the
crate's own suite is the Wine gate's, and the same three tests are in it.

## 3. The mechanism

### 3.1 What makes each view, and when

| where | what |
|---|---|
| `descriptor/host.rs` `note_buffer` | a slot written with a `View::Constant` enters `HostHeap::constants` (a `BTreeSet`, with a lock-free `is_constant` bit shadow beside `is_buffer`), and is **named to the pass** (`changed`) at every write of one into it, once when it leaves the set, and when the title gives the slot back (`buffer_slot_freed`). `names_constant_slot` is that decision. No lock for a slot of neither set — which is the texture path's fast path, unchanged. |
| `descriptor/host.rs` `constant_slots` | the set the pass enumerates. Kept apart from `buffers` on purpose: a `buffers` slot gets a raw view of a whole buffer, and a constant buffer view must be made on its own bytes at its own address. |
| `draw.rs` `heap_buffers` | `slots.extend(host.constant_slots())` on a pass over every slot, and (a diagnostics build) all of them at every pass; each slot is mirrored exactly as a buffer view's is. |
| `descriptor/host.rs` `make_from` | for such a slot the making is `make`'s **constant arm** — a draw's own: `find_in_list(address, size)` for the host copy the view's bytes are in, `BufferLocation = shadow.gpu(address)`, `SizeInBytes = constant_bytes(size)` (the console's size, at most 64 KiB, rounded up to 256), shift `0`. `makes_again` decides whether it runs: only where the slot's descriptor was made from the record it still names and the slot reads a null constant buffer view of either kind (`null_cbv`). |

The bytes the shader reads are then the title's: the slot's host descriptor covers
`[address, address + constant_bytes(size))` of the host copy, and the translated code reads it at the
**console's** own offset (`console_off`, the shift is 0 for a constant view) — so `cbufferLoadLegacy` at
offset `k` reads the byte at `address + k` of the title's memory. `SizeInBytes` is rounded up to the 256
the console's and D3D12's own rule rounds to (`constant_bytes`, unchanged, the same function a draw's
constant path uses); the shader's reads are bounded by the offsets a program uses for that view.

**No sharing.** The pass makes one host descriptor per slot, at that slot's own CPU handle, so two slots
naming the same constant buffer get two descriptors with the same `BufferLocation` and the same bytes —
there is no dedup and no overlap rule to justify. Nothing in the change touches `buffers`, `is_buffer`,
`view_stride`, the sentinel, or `larp-shader`: a texture's, a buffer view's or a null descriptor's slot
is still published as it was and read by the path it was, so s13's fault class stays closed.

### 3.2 The bytes have to be the ones the descriptor reads

Two things make that true, and both are new:

- `heap_copy_watched` gives the pass the constant view's copy **as `make` found it** (`find_in_list`, by
  the whole range the view names), so the pass's existing span refresh (`Shadow::refresh`, `Who::HeapViews`)
  brings exactly those bytes up to date. Without it a constant slot's memory would only be refreshed if
  some other reader happened to.
- `Picks::copy_is_another` + `host.remake(index, handle, By::Draw)`: a descriptor is made on the copy its
  bytes were in at that making, and the pass refreshes the copy it finds now — if the bytes' host copy is
  another than the one the last pass kept, the slot is made again from the new copy, or the refreshed
  bytes are not the ones the descriptor reads.

### 3.3 The counter, and what the 51 used to mean

`counts_unmade_cbv` is now `wanted == NULL_KIND_CBV && was != NULL_KIND_CBV && names_bytes`, and
`NULL_KIND_CBV` is left by a making that was **attempted and failed** only: the write path's deferral
leaves `NULL_KIND_CBV_DEFERRED` (`deferred_kind`), a kind of its own.

That is not a cosmetic split. As `4e5e8bb9` merged it, a constant buffer view's slot was left null at the
title's write — the deferral — with the **failed** kind (`NULL_KIND_CBV`) recorded, and the count fired
there. So the number it printed was, for every constant buffer view written into a heap slot, one entry
whatever became of it afterwards: `cbv = 51` with `cbv_unmade = 51` says *51 slots were written with a
constant buffer view and left null at the write*, and cannot be told apart from 51 makings that failed.
Reading that branch is what the count was; the probe's finding that the 51 views were *unmade* was the
probe's own inspection of them, which this number could not have supplied. With the kind, `cbv_unmade`
counts only failures, and `cbv_made` (`CBV_MADE`) counts the makings that made one.

My own first form of this rule was still wrong, and `e9969795` is that finding: keeping the *failed* kind
at a deferral meant the making that followed could never be counted (`was == NULL_KIND_CBV`), so
`cbv_unmade` would have read 0 with every slot of the class unmade — the reading this lane exists to make
impossible. The deferral kind is what makes the number able to say it, and the test pins all three cases
(the deferred making itself, the failure after one, a retry of the failure).

## 4. Cost

- **Per slot, per pass, when nothing changed**: one `read_record` (three dword loads), two atomic loads
  (`made`, `null_kind`), the stripe lock `make_from` already takes for any mirrored slot, and the `made ==
  key` early return. No device call, no allocation.
- **Per slot, when its record changed** (the only time `note_buffer` names it): one
  `CreateConstantBufferView`, one reference taken on the shadow buffer and the old one retired
  (`keep`) — once per record, which is what `makes_again` is for. A slot made is not made again: 51 slots
  are not 51 makings a frame.
- **Per frame, steady state**: the set enumeration on a pass over *every* slot (the heap's first pass, and
  after more releases or changes than their logs keep): a `Vec` of the 51 indices. Named slots only.
  The bytes: the constant slots' ranges go into the pass's existing per-copy spans, so a copy already
  covered by buffer views is refreshed over the same (or a barely larger) range.
- **Where it allocates**: `constant_slots()`'s `Vec` per such pass; the set itself (`BTreeSet` insert per
  record change, 51 entries); the `is_constant` bitset (`count/64` dwords per heap, as `is_buffer`'s).
  Nothing per pass per slot.
- **The one unbounded-by-design part**: `copy_is_another` re-makes a slot whose bytes moved to another host
  copy, once per move. That is the correctness argument of §3.2, and it is instrumented: `cbv_made` on the
  frame line says how many makings actually happened, so a copy that churns would show there rather than
  in a silent stall. No run has been read, so its rate is unknown (§7).

## 5. Gates, as measured

All at `e9969795` (the head; the record commit touches no Rust). The cross-compilation environment is
AGENTS.md's (`rustup run 1.98.1-x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, the `CC`/`CXX`/`AR`/
`LIB` exports, `scripts/clang-cl-xwin`), `CARGO_BUILD_JOBS=2 nice -n 19`.

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu -p larp-shader --target x86_64-pc-windows-msvc --tests` | **exit 0**, 0 warnings |
| the same with `--features larp-gpu/diagnostics,larp-shader/diagnostics` | **exit 0**, 0 warnings |
| the predicates and their three tests, extracted and run on the host (`rustc --test`) | **3 passed, 0 failed** |
| the mutation run on that extraction (§6) | **11 of 11 killed** |
| `git diff --check` | exit 0 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `python3 scripts/tests/test_larp_run.py` | 66 tests, OK |
| `./play.sh --self-test` | `self-test: ok` |
| `tests/test_*.py`, one by one (11 files) | 10 of 11 ok; `tests/test_docs_links.py` **fails on a page this lane did not write** — `docs/knowledge-base/logs/2026-12-14-checkpoint-a-and-the-s13-divide.md` links `../run-dirs/fleet/2026-12-14-clothes-shadow-and-car-reflection.md`, which is outside this repository and absent from the worktree. Pre-existing: the file is unmodified from `6b311092`. |

`cargo test -p larp-shader` (the host suite) is unaffected: no `larp-shader` file is in this diff, so there
is nothing there to run differently (`git diff --stat 6b311092` names three files, all under
`crates/larp-gpu/src`).

The **Wine gate** is the orchestrator's: `larp-gpu`'s suite (including the three tests this lane adds and
the s13-fix counter test) has not been run here, and the device-side claims of §3.1 are compiled, not
exercised.

## 6. Mutations, measured

Each applied alone to the extracted probe and run there (never to the repository), then the extraction
restored; `rustc --test`, three tests, `--test-threads=1`.

| mutation | result |
|---|---|
| `names_constant_slot`: `constant \|\| resident` → `constant && resident` (only a slot already in the set is named) | **KILLED** — `a_constant_buffer_views_slot_is_named_to_the_heap_pass` |
| `names_constant_slot` → `constant` (a slot leaving the set is not named) | **KILLED** — the same |
| `deferred_kind`: a deferral leaves the *failed* kind (the 51-of-51 rule) | **KILLED** — `a_deferred_making_is_not_a_constant_buffer_view_that_could_not_be_made` |
| `null_cbv` → `matches!(kind, NULL_KIND_CBV)` (a deferred null is not a constant buffer view's) | **KILLED** — two tests |
| `makes_again`: `null_cbv(null_kind)` → `null_kind == NULL_KIND_CBV` (a deferred slot is not made) | **KILLED** — `…made_again_only_where_it_was_not_made` |
| `makes_again`: `null_cbv(null_kind)` → `!null_cbv(null_kind)` (a slot made is made again) | **KILLED** — the same |
| `makes_again`: drop `for_draw &&` (a making at the title's write makes too) | **KILLED** — the same |
| `makes_again`: `view.is_some_and(names_bytes)` → `view.is_some()` (a view of no bytes is made) | **KILLED** — the same |
| `counts_unmade_cbv`: `wanted == NULL_KIND_CBV` → `null_cbv(wanted)` (a deferred making counted) | **KILLED** — `a_deferred_making_is_not_…` |
| `counts_unmade_cbv`: drop `was != NULL_KIND_CBV` (a retry counted again) | **KILLED** — the same |
| `counts_unmade_cbv`: drop `names_bytes` (a view of no bytes counted) | **KILLED** — the same |

The pass's *walk* (`slots.extend(host.constant_slots())`), `heap_copy_watched` and `copy_is_another` are
not reachable from a pure test: the first two need a device, and the third has one pure test
(`a_constant_buffer_views_slot_follows_its_bytes_to_another_host_copy`, which is compiled here and run by
the gate). §7 says what that leaves unmeasured.

## 7. What could not be verified

- **No run.** Whether the clothes' shadow overlay and the car and puddle reflections are clean again is the
  orchestrator's arm to read (§8 says what the line must show).
- **No Wine gate.** `larp-gpu`'s suite — the three new tests, the s13-fix counter test and the new
  `copy_is_another` test — is compiled here, not run. The crate cannot build for the host (§2).
- **The device side is not exercised at all**: that `CreateConstantBufferView` succeeds for these slots,
  that the pass makes them on its first look, that a making that failed is retried with a copy by then, and
  that the copy-following re-make fires when a copy moves. The counters are what say it in a run.
- **The rate of the copy-following re-make** is unknown (no run), and it is the one part of the cost that
  depends on the title's behaviour (§4).
- **`deferred_kind`'s use at the null-write site** is compiled and its decision tested, but nothing here
  exercises the branch's effect on `skip_keep_none` (a second deferral over a null of the same kind).
- **The other heap of a two-heap draw**: `heap_buffers` walks the first non-sampler heap bound, as before;
  a constant buffer view in a second bound heap is not made by this pass. Unchanged from the buffer-view
  path's own limit, and not measured.

**Open question for the orchestrator, and the reading that settles it.** `make`'s constant arm can still
fail: the bytes are in no host copy, the view names no bytes, or `shadow.gpu(address)` is not on 256 bytes.
Each of those is counted once per slot's entry (`cbv_unmade`), and the slot reads 0 — that path stays, by
design, and its count is now a count of failures. If a run shows `cbv` ≈ 51 with `cbv_unmade` ≈ 51, the
house is *not* that the pass does not look at the slots (this lane) but that the making cannot be made: the
next lane's subject is the memory source (a copy that is not there, or an address off 256 bytes), and the
s13-fix fallback — publish a stride again and make a *buffer* view over the constant memory, the "this is a
constant buffer view" fact riding in a bit above `VIEW_STRIDE_BITS` — is the shape of that change.

## 8. The line a run must show

The meter's five-second frame report, at `debug`, beside `cbv` and `cbv_unmade`:

    … slots noted as holding a constant buffer view, so far: {cbv} (read with cbufferLoadLegacy through
    their slot at every site that reads a heap-picked descriptor's data, and made by this pass where the
    bytes are in a host copy: {cbv_made} made; slots whose constant buffer view could not be made, counted
    once per slot where it turns null of that kind — a making deferred to a draw or to this pass is not
    one, and a view of no bytes is not: {cbv_unmade}; a slot unmade reads 0)

What settles the 51:

- `cbv` > 0 — the class exists at all (51 in the probe's run of the fixed build);
- `cbv_made` ≥ 1 and, for the class being clean, **`cbv_made` ≈ `cbv`** — the pass made their views;
- **`cbv_unmade` 0** — no making of the class failed. `cbv_unmade` is no longer the same number as `cbv`
  by construction (§3.3): 51 with `cbv` 51 would now mean 51 *failed* makings.

## 9. Shader cache keys: unchanged

`crates/larp-gpu/src/shader_cache.rs`'s `build()` hashes `larp_shader::sources()` — the files under
`crates/larp-shader/src` — plus the package version and the switches a translation reads. This lane
touches none of them (`git diff --stat 6b311092`: three files under `crates/larp-gpu/src`), so the cache
key is what it was and the first run after this branch retranslates nothing. The emitted code is the
s13-fix's, unchanged; what changes is the descriptor the emitted code reads through.
