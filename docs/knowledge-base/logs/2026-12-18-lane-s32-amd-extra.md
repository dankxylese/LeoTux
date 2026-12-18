# Lane s32-amd-extra — upstream larp-amd 4.7/4.7.4 extras (fed s32, wave 2)

Branch `lane/s32-amd-extra`, worktree `worktrees/s32-amd-extra`, cut from master
`069740d7`. Brief: `s32-amd-extra-brief.md` (outside the repo); progress log
`run-dirs/fleet/s31/s32-amd-extra-findings.md`.

Nothing was launched: no game, no Wine, no Windows test binary, no play.sh /
linux/run.sh. No game data, no keys. `docs/knowledge-base/TODO.md`, the work
register and the tracker are untouched; nothing merged or pushed.
`crates/larp-shader/src/**` was edited by hand only (no rustfmt run).

Upstream: larp-amd `refs/remotes/mirror/main` `b6f89491` (4.7.4) and
`5414ec2` (4.7), plus `patches/larp-amd-1412.diff`. larp-amd at `b6f89491` has
already deleted the seven ray-walking replacement shaders, so the 1412 patch's
HLSL hunks were applied with `patch --fuzz=2` against this tree's sources
(every hunk applied; offsets 2-3 lines because this tree's sources carry the
`view_heap_layout.hlsli` include that larp-amd 4.7.4's did not).

## 1. Commits (one per pick)

| SHA | Subject | Pick |
|---|---|---|
| `86d954e9` | cherry-pick(gpu): opt-in LARP_RQ_GUARDS ray-query guards for two replacements (larp-amd PR 1412, closed unmerged) | 1 |
| `72116139` | cherry-pick(shader): LARP_MESH_EXACT=report — mesh programs' own counts, declared maxima beside them, report only (upstream larp-amd 5414ec2) | 2 |
| `9ec0419c` | cherry-pick(gpu): LARP_ALIAS_DIRECT direct CopyResource for compatible alias copies (upstream larp-amd 5414ec2, 4.7 texture.rs) | 3 |
| `6405f05b` | feat(gpu/heaps): LARP_ZEROED_HEAPS and LARP_CARD_SPLIT heap kinds (upstream larp-amd 5414ec2) | 4 |
| `d5e2f80b` | cherry-pick(gpu): LARP_SEND_AS_PREPARED report mode — plan and price submission cuts, behaviour unchanged (upstream larp-amd 5414ec2) | 5 |
| `87b930b9` | cherry-pick(gpu): opt-in LARP_RETIRED_RAY_WALKS leaves out the seven ray-walking replacements (upstream larp-amd b6f89491) | 6 |
| `a40beefc` | fix(gpu/pipeline): a draw pipeline that stores memory is lasting (upstream larp-amd 4.7.4 PR 1126 finding) | 7 |
| `adcc5a1d` | cherry-pick(shader): wave32-host rules for two ray-traced shadow programs (upstream larp-amd b6f89491, issue 1148) | 8 |
| `e011f72f` | fix(gpu): drop an unused test import in the alias-direct tests (pick 3) | fix |

Picks 1–8 were worked in the brief's order; `e011f72f` is a warning fix from
the gate (the `larp-gpu --tests` arm caught an unused test import).

## 2. Per pick

### Pick 1 — larp-amd PR #1412 (`patches/larp-amd-1412.diff`), hand port

- Source: the PR diff (closed unmerged; no commit hash). Every hunk taken:
  - `shaders/replace/ray_guard.hlsli` (new, verbatim): `RQ_RAY_GUARD` is
    `(ok)` unless `LARP_RQ_GUARDS` is defined; with it a ray is traced only
    when origin, direction and t min are finite, the direction is not zero or
    all-subnormal, t min >= 0 and t max >= t min.
  - Both replacements (`3592426e3e9142d8`, `b58eb3ca6ee46427`): the include
    and the 9 guard wraps each, via `patch --fuzz=2`; LF kept.
  - `apps/larp/build.rs`: `compile()` takes `define`; a source including
    `ray_guard.hlsli` is compiled again with `-DLARP_RQ_GUARDS=1` under
    `target/shader-replace/rq-guards/`, **mirroring this tree's variant
    folders** (`heap-2097152`, `nvidia-od`, `nvidia-od/heap-2097152` —
    upstream's build.rs has no such variants); stale guarded files of a
    source without the include are removed.
  - `crates/larp-gpu/src/shader_replace.rs`: `rq_guards()`,
    `rq_guards_value()`, `rq_guards_variant()`, selection in `read()` and its
    warn/info lines, `attach_variants()` takes a guarded file's wide/`-Od`
    variants from the same variant folder, `folder_identity()` hashes the
    rq-guards folders, `identity()` the flag; the patch's two unit tests.
  - `docs/environment-variables.md` row, `shaders/replace/README.md` section.
- Deviation from the brief (deliberate): the switch is in
  `pipeline::manifest` **DESCRIPTION_INPUTS** (+ CODE_READS), not
  RUNTIME_ONLY. This tree's warm-manifest identity carries the replacements
  (`shader_replace::identity`) and a replacement's bytes are a blob name's
  `code` part (as `LARP_SHADOW_PS_PROBE`); a runtime-only classification
  would let a warm manifest pass over a stale blob after the variant
  switches. Not in the shader cache key (that key never holds a replacement),
  as the patch notes.
- Verified: the Windows build script compiled both guarded variants in both
  variant folders (`target/shader-replace/rq-guards/` and
  `rq-guards/heap-2097152/`, one `.dxil` each) during `cargo check`.

### Pick 2 — LARP_MESH_EXACT, report mode only (upstream larp-amd 5414ec2)

- Taken from `emit/meshexact.rs` (upstream): the mode parsing (adapted:
  unset/`0`/`off` off; `report` on; `1`/`on`/`live`/`verify` are upstream's
  exact/verify modes and stay off, named by `mesh_exact_setting`), upstream's
  `plan()` and `reached()` verbatim (single `s_sendmsg` 9 request, `m0`
  through copies/`s_or_b32` with one side `s_lshl_b32` by 12, both counts
  outside the request block and not its phis, request not in the entry,
  exports behind the request's dominator, every lane reaches it, not in a
  loop), `summary()`.
- `lower.rs`: the plan is computed for a mesh program in report mode only
  (no emitted code changes — `mesh_prologue` still writes the declared
  maxima); `Lowered` carries `mesh_class`/`mesh_max`/`mesh_plan`;
  `lower()` reports once per lowered program (`MESH-COUNTS <hash>:
  class=... declared=VxP ...` on standard error — this crate has no tracing
  and logs to stderr, as `emit::sites::note` does).
- `emit/mod.rs`: `mod meshexact`, re-exports `MeshExact`, `mesh_exact`,
  `mesh_exact_setting`, `mesh_exact_summary`. `lib.rs`: `sources()` gains
  `emit/meshexact.rs`; `SWITCHES` gains `LARP_MESH_EXACT`. `manifest.rs`:
  DESCRIPTION_INPUTS + CODE_READS. Docs row.
- NOT taken (documented in the commit): `meshcounts.rs`, the exact live
  lowering (`setMeshOutputCounts` at D's exit, the primitive/vertex culls),
  verify's second lowering/`Shape` comparison, and the shader report buffer
  (`mesh_report_cell`, `MESH_REPORT_*` cells, host buffer and printout).
  `report` here is translation-time: it prints the declared maxima and the
  plan class, not the runtime own counts; those need the host binding of a
  report UAV for mesh pipelines, which is the exact mode's host wiring.
  The switch default is off here (upstream: on) and only `report` is live.
- Test taken: the switch parse test (adapted to report-only parsing).

### Pick 3 — LARP_ALIAS_DIRECT (upstream larp-amd 5414ec2, 4.7 texture.rs)

- Taken: `alias_direct_enabled()` (`LARP_ALIAS_DIRECT` default on;
  `0`/`off`/`false` disables), the direct/staged hit counters,
  `dxgi_typeless_family` (all 19 families, verbatim), `direct_copy_compatible`,
  `enum AliasPlan { Direct, Through }`; `THROUGH` maps to `Arc<AliasPlan>`;
  the plan is chosen on first use; the Direct branch counts, records the
  copy, calls `list.CopyResource(to, from)`, `alias_refreshed` and returns.
- Adapted: our `alias()` keeps its LeoTux delta (`host_copy`/`host_side`/
  `alias_write_epoch`/`alias_refreshed`, the `copystat` diagnostics block
  on the staged path).
- Tests added (pure; run under the Wine gate): the typeless-family table
  (same format, same family incl. sRGB/typeless/BC7/`D32_FLOAT`<->`R32_FLOAT`,
  two families, `DXGI_FORMAT_UNKNOWN`) and the shape rules (width, height,
  mips, layers, samples, dimension).
- `LARP_ALIAS_DIRECT` in manifest RUNTIME_ONLY + CODE_READS; docs row.

### Pick 4 — LARP_ZEROED_HEAPS / LARP_CARD_SPLIT (upstream larp-amd 5414ec2, heaps.rs)

- Taken: `Kind::Zeroed` (GPU upload heap; `span_of` maps a buffer over the
  whole heap; `zeroed_buffer` clears the piece through the mapping;
  `ZEROED_MOST` = 512 KiB; `zeroed_on` checks `GPUUploadHeapSupported` and
  `LARP_ZEROED_HEAPS != 0`), `Kind::Brief` (`Kind::heaps()`; `LARP_CARD_SPLIT
  = 0` maps it to `Kind::Card`), `heap_size()` (`LARP_ZEROED_HEAP_MB`, 4 to
  64, default 16 MiB), `Heap { span, size }`, `take`/`take_mapped`, `place_in`
  factored from `buffer()` (so `crate::clears::placed` counts both),
  `KIND_OF` for a released heap's place/size.
- Callers: `Host::uav_buffer` tries `zeroed_buffer` first (host.rs); rt.rs's
  `buffer`/`brief_buffer`/`buffer_in` use `Kind::Brief` for scratch (both
  sites), decoded inputs and instance arrays — upstream's three
  `brief_buffer` sites; structures and kept indices stay `Kind::Card`.
- Adapted: heap creation keeps this tree's `residency::set_heap` (Critical
  for Card/Brief, Elevated for Zeroed as CPU-visible VRAM, Low otherwise);
  `zeroed_buffer` drops upstream's `residency::of(pool)` guard (this tree's
  `residency` sets priority per heap/resource, not per pool); upstream's
  spare-heap lifetime (`LARP_HEAP_SPARE_SECS`, `second`) is not in this
  tree's heaps.rs and was not added. `clears.rs`'s "128 MiB" comment updated.
- Switches in manifest RUNTIME_ONLY + CODE_READS; three docs rows.
- Tests (Wine gate): `card_split`/`zeroed_heaps` switch parsing, `Kind`
  indices/`KINDS`.
- Note from the brief: `LARP_WINE_NO_SPARSE` makes ray tracing whole here, so
  `Kind::Brief`'s gain may be smaller than upstream's.

### Pick 5 — LARP_SEND_AS_PREPARED report mode (upstream larp-amd 5414ec2, host/sendprep.rs)

- Taken from upstream `crates/larp-gpu/src/host/sendprep.rs`: the planning
  walk (`Summary` of a title list's host lists — weights, reads by kind,
  writes, title-memory writes, `Run`; `Prefix`; `rest_reason` and its seven
  cut-off reasons; `plan_with`/`cut_bounds_with`; `quick_weight`), the
  counters and the 5 s line; `LARP_SEND_AS_PREPARED_PARTS` (2-3) and
  `_MIN_WEIGHT`; report mode's `execute` (plan, detach the lists, send them
  as **one group** through `execute_late_group` with no lock carried —
  behaviour unchanged), `begin`/`prepared`/`sent` hooks; upstream's three
  unit tests verbatim.
- Wiring: `Host::submit` takes `submitted: Option<MutexGuard<[u64; 2]>>`,
  calls `sendprep::begin()` on entry, `prepared()` after `run_deferred`,
  `sent(&sent, runs.len())` before returning the flight; `execute_late` is
  split into `execute_late` + `execute_late_group` (returns the guard);
  `queue.rs::submit_cut` asks `sendprep::execute` before the late send;
  `list.rs::has_setup_sync` (the `List::syncs` counter).
- Adapted: no `effective_frame_threads` in this tree (uses
  `available_parallelism` for the CPU-count defaults); `blocked()` not
  ported (it only counts for the live split); the live-split code paths
  (per-group sends with the lock, `order_violations`,
  `sent_with_unsent_dependency`) are not taken; `LARP_SEND_AS_PREPARED`
  defaults **off** here (upstream: live), accepts only `report`, and warns
  and stays off for any other value.
- Switches in manifest RUNTIME_ONLY + CODE_READS; docs row.

### Pick 6 — retire the seven ray-walking replacements, opt-in (upstream larp-amd b6f89491)

- `LARP_RETIRED_RAY_WALKS=1` (only that value; off by default, so the seven
  are loaded as before — not a default change): `shader_replace::read` skips
  the seven `RETIRED_RAY_WALKS` names' `.dxil`, `.views` and `.interface`
  files (the declaration silently, as upstream; each `.dxil` logged), and
  their translations' own host ray queries run (`emit::sites`).
- The seven names are upstream's RETIRED entries (hash `.compute`), matched
  by whole name (`retired_ray_walk`).
- Cache-key effect: shader cache unchanged (it never holds a replacement);
  warm manifest identity changes with the switch (`shader_replace::identity`
  hashes the flag; manifest DESCRIPTION_INPUTS + CODE_READS).
- Test that the table still maps when retired:
  `larp-shader emit::sites::tests::the_retired_ray_walking_programs_are_all_in_the_table`
  (all seven hashes in `TABLE`, each with sites) plus the switch/whole-name
  tests. `sites.rs` got a `#[cfg(test)]` module only, which still changes
  the translator's source digest (cache re-key, run cost only) — noted in
  the commit.

### Pick 7 — memory-writing draw pipelines are lasting (upstream 4.7.4 PR 1126 finding)

- `Shader::stores_memory()` (pipeline.rs) + `stores_memory_flags()`;
  `Pending::lasting` (make.rs) also holds when any shader's known
  translation is `replaced` or `stores`/`stores_by_address`/`stores_images`.
  No translation yet: false (behaviour unchanged there). Default on, no
  switch (upstream has none either); `LARP_INDIRECT_WAIT` deliberately not
  added.
- NOT taken: upstream's `writes_nothing`/`indirect_draw_under_budget`
  (`LARP_EXP_INDIRECT_DRAW_BUDGET`), an indirect-draw wait gate this tree
  does not have.
- Test (Wine gate): the 16-combination table of `stores_memory_flags`, and
  an untranslated graphics pipeline not lasting because of stores.

### Pick 8 — wave32-host rules (upstream larp-amd b6f89491, issue 1148)

- Taken (trivial table rows, as the brief allows): `by_hash/whole.rs` gains
  `(0x2620_6188_6907_2a85, Rule::WaveWide)` and
  `(0xeb9a_057a_81d1_8c42, Rule::WaveWide)`; `by_hash/idle_lds_reads.rs`
  gains `0xeb9a057a81d18c42` — upstream's two rows and its comment. They
  apply only where `host_uses_wave32()` is true (false on this box's 64-lane
  host under vkd3d-proton), so today they change no translation; only the
  per-program rules digest for the two hashes. `crate::sources` unchanged
  (table data is not in the translator's identity).
- NOT taken: the same upstream commit's `rayquery.rs` `clamp_tmin` (a ray's
  t min at or below zero taken as +0, upstream PR 468) — not a wave32 rule;
  it changes every translation and belongs to its own pick.

## 3. Gates and results

Toolchain and env exactly as the brief (cargo-xwin cache, `clang-cl-xwin`,
`lld-link`, `CARGO_BUILD_JOBS=1 nice -n 19`, `rustup run
1.98.1-x86_64-unknown-linux-gnu`), all in the worktree. `target/` was seeded
once from `worktrees/integ-s31-w1/target` (same base commit) so registry deps
were warm.

All at HEAD `e011f72f`:

- `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests`:
  exit 0, 0 errors, 0 warnings.
- `… --tests --features diagnostics`: exit 0, 0 errors, 0 warnings.
- `… -p larp` (bare lib): exit 0, 0 errors, 0 warnings.
- `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests`:
  exit 0, 0 errors, 0 warnings (the first run of this arm reported one
  unused test import in `texture.rs`, fixed in `e011f72f`).
- `… -p larp-gpu --tests --features diagnostics`: exit 0, 0 errors, 0
  warnings.
- The Windows build script compiled the two `rq-guards` variants in both
  variant folders during the first check (present under
  `target/shader-replace/rq-guards/`).
- Host `cargo test --locked -p larp-shader --lib`: **143 passed, 0 failed, 4
  ignored**, no warnings (base record 141 passed / 4 ignored; +2: the
  `meshexact` parse test and the `sites` retired-programs table test).
- `for t in tests/test_docs_*.py`: all exit 0; `python3 -I
  scripts/check_no_game_data.py`: exit 0.

Not run (owed to the orchestrator):

- The Wine test binary for `larp-gpu` (the new tests: `texture.rs
  alias_direct_tests`, `heaps.rs` switch/kind tests, `pipeline/make.rs`
  `a_draw_that_stores_memory_is_lasting`, `pipeline.rs` flags test, and
  `host/sendprep.rs`'s three unit tests — all compiled by `cargo check
  --tests` both arms, executed only under Wine).
- A/B arms: `LARP_RQ_GUARDS=1` on `3592426e3e9142d8` / `b58eb3ca6ee46427`;
  `LARP_RETIRED_RAY_WALKS=1` (the seven replacements off); `LARP_ALIAS_DIRECT`
  (default on vs `0`); `LARP_ZEROED_HEAPS` / `LARP_CARD_SPLIT` (default on vs
  `0`); `LARP_MESH_EXACT=report` (look for `MESH-COUNTS` lines and the
  class tally); `LARP_SEND_AS_PREPARED=report` (look for the 5 s `send as
  prepared` line).

## 4. Open questions and notes for the orchestrator

- The first launch after this lane re-keys the shader cache once (picks 2 and
  6 change `crates/larp-shader/src` sources: new `emit/meshexact.rs`,
  `lower.rs`, `mod.rs`, `lib.rs`, `sites.rs`; pick 8 changes only table data,
  which is not in `sources()`). Run cost only.
- `LARP_RQ_GUARDS` and `LARP_RETIRED_RAY_WALKS` both re-key the warm manifest
  identity by design (they choose replacement code). `LARP_MESH_EXACT` is in
  `larp_shader::SWITCHES` (shader cache key) and DESCRIPTION_INPUTS.
- `LARP_RQ_GUARDS=1` and `LARP_RETIRED_RAY_WALKS=1` both name the two
  `rq-guards` programs; with both on, the guarded files are left out as
  retired (the retirement check runs first).
- The build script writes `rq-guards/` variants mirroring all four variant
  folders; packaging a build must carry the whole `target/shader-replace/`
  tree including `rq-guards/` (the README section says the build makes them;
  the packaging note for the variant folder is unchanged).
- `LARP_MESH_EXACT` is report-only here and off by default (upstream's
  default is the exact form); only `report` is accepted, `1`/`on`/`live`/
  `verify` log and stay off. The exact lowering and its report buffer are
  the next step and were not attempted.
- `LARP_SEND_AS_PREPARED` is report-only here and off by default (upstream:
  live); the live split with the lock carried across groups is a later lane.
- Pick 4's `zeroed_buffer` drops upstream's `residency::of(pool)` guard:
  this tree's `residency` has no per-pool priority table. If a pool-priority
  table is added later, the guard can be restored.
