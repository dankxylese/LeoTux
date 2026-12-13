# Lane s20-warm-identity — the manifest's runtime-only list, curated against our launchers

Branch `lane/s20-warm-identity`, worktree `worktrees/s20-warm-identity`, from master `264c7a77`.
Register row **S20**: the warm pipeline manifest's identity is a hash over everything that can change
a blob's name, with an explicit `RUNTIME_ONLY` list of names that provably cannot — and our launcher
had grown switches the list never learned about, so every A/B arm of one of them silently invalidated
the manifest and forced a full re-describe of every pipeline on the next start.

Nothing was launched, no game was run, no game data was read or written, no Windows test binary was
executed. `docs/knowledge-base/TODO.md`, the work register and the performance tracker are untouched;
nothing merged, pushed or rewritten.

## The defect

`Parts::identity` (`crates/larp-gpu/src/pipeline/manifest.rs`) hashes, among the rest, every
`LARP_`/`VKD3D_` variable except the names in `RUNTIME_ONLY` (15 names) and two prefixes. That is the
right shape: **fail closed** — a switch nobody has classified stays in the identity. What was missing
was the classification, and the launcher outran it. Between the moment the list was written and today
`play.sh` gained `workers`, `priority`, `mips`, `coalesce` and `dedupe` as *settings*, and `run.sh`
gained the cgroup's memory facts; **fourteen of the seventeen** switches `play.sh` exports were not in the
list (`LARP_PRELOAD`, `LARP_PRELOAD_THREADS`'s prefix and `LARP_PIPELINE_WAIT_MS` were), and of
`run.sh`'s nineteen every one but the single description input (`LARP_SHADER_REPLACE`) was missing.

Measured today on the register's row (the fixture, not this lane's measurement): **62,335 pipelines
being made again**, the entry frame **506 ms → 4,594 ms** between two runs differing only in runtime
knobs. The worst of them is not an arm anyone chose: `LARP_MEMORY_USED_MB` is `memory.current` at
launch, so under a memory-capped scope the identity moved **every start** on its own.

## What was measured before the change (the RED)

The crate's own tests are a Windows-target binary, and a lane may not run one — so the RED was
measured by taking the tree's own text and running it natively:
`/home/manse/.hermes/cache/scratch/s20/extract.py` copies `RUNTIME_ONLY`, `RUNTIME_ONLY_PREFIXES`,
`affects_blobs` and `blob_env` out of the file **by line range** (not retyped), copies `play.sh` and
`linux/run.sh` byte for byte, and compiles a std-only harness around them. The one thing it cannot
share is blake3; it hashes the same length-prefixed byte stream with FNV-1a 64, which is enough to
separate "the stream differs" from "it does not".

Before (`a4707d49`'s parent, `264c7a77`):

```
RUNTIME_ONLY: 15 entries, 2 prefixes
play.sh exports (17), run.sh exports (19) — 29 names, 7 in both scripts, 28 of them not description inputs
launcher exports neither runtime-only nor asserted an input (25):
  LARP_CACHE_DIR  LARP_DATA_DIR  LARP_DLSS_PATH  LARP_DSTORAGE_CACHE_GB
  LARP_DSTORAGE_COALESCE  LARP_DSTORAGE_DEVICE  LARP_DSTORAGE_PRIORITY
  LARP_DSTORAGE_STAGING_MB  LARP_DSTORAGE_WORKERS  LARP_FRAME_GENERATION
  LARP_FRAME_GENERATOR  LARP_FRAME_RATE  LARP_KEPT_MIPS_MB  LARP_LINUX_GPU
  LARP_LINUX_LOG  LARP_MEMORY_CGROUP_DIR  LARP_MEMORY_LIMIT_MB
  LARP_MEMORY_USED_MB  LARP_PERF_OVERLAY  LARP_REFLEX  LARP_RESOLUTION
  LARP_RUN_NAME  LARP_TEX_DEDUPE  LARP_UPSCALER  LARP_UPSCALER_SCALE
25 of those 28 switch the manifest invalidates  [the harness counts the 28 non-input names]
```

After (`64978286`, and the library arms at `830c7b3e`): `56 entries, 3 prefixes`, **0** unclassified,
**0 of the 28** switch the manifest, and each description input still changes it:

```
launcher exports neither runtime-only nor asserted an input (0):
the net catches an input nobody classified: ["LARP_SHADER_OPT"]
  0 of the 28 switch the manifest invalidates
  LARP_SHADER_OPT / LARP_SHADER_REPLACE / LARP_PIPELINE_BLOBS /
  LARP_NVIDIA_SHADOW_REPLACE: env part differs from the base's, affects_blobs=true
```

**Which of the committed tests fails today, and which passes vacuously.** `every_switch_our_launchers_export_is_classified`
fails on its `left.is_empty()` assertion, naming those 25; `two_configs_differing_only_by_a_launcher_knob_share_the_identity`
fails on the first unlisted knob (`LARP_CACHE_DIR`) with `reaches the identity`; neither compiles into a
red for any other reason — both were type-checked against the *old* list (`cargo check --tests`, exit 0)
so the failure is an assertion, not a build error. `runtime_knobs_never_name_a_description_input`
**passed** on the old list, and passes vacuously in the sense that matters here: it only ever checked
what the list already held, and nothing told it the launcher's exports had to be there. That is exactly
why the new tests read the launcher instead of the list.

## The change

**`RUNTIME_ONLY` is 56 names in seven groups**, each group carrying the reason it can be here, and its
type is now a slice so the next entry is one line. The predicate moved into a production
`runtime_only(&str)`, which `affects_blobs` calls — so the test and the code cannot disagree about
what "listed" means. A third prefix, `LARP_LINUX_`, covers the launcher's host-side configuration
(`LARP_LINUX_GPU`, `LARP_LINUX_LOG`, `LARP_LINUX_CACHE`, `LARP_LINUX_DATA`, `LARP_LINUX_DLSS_DIR`,
`LARP_LINUX_CONFIG`), which `linux/run.sh` reads before the layer starts and which the layer never
reads at all.

**`DESCRIPTION_INPUTS`** is the other side of the ledger: the launcher's export that *does* change a
description, with the reason. It holds one name today, and a name there is checked against
`affects_blobs`, so it cannot be used to paper over a name the identity drops. It is read in a run too:
`identity_now` asserts once per load (a `debug_assert!`, so a debug build of a real run) that no name
asserted an input is one the identity leaves out — which is also what keeps the const used in every
profile. Before that it was read only from the tests, and every build that was not a test build
carried `warning: constant DESCRIPTION_INPUTS is never used`.

**The load line** now carries the identity's first 16 hex digits as an `identity` field, beside
`entries`, on the "loaded" INFO line and on the "no entries" debug line. Before this, two starts could
be compared only by entry count and frame time; the identity was not readable from a run at all, which
made the acceptance criterion below unverifiable from a log.

### The final list, with the reason each name cannot change a description input

A blob's name is `hash(kind, root signature, translated code, state text)` (`pipeline::blobs::name`).
A name can be listed only if none of those four can follow from it.

**The pipeline cache's own behaviour** — what is waited for, held resident and kept.

| name | why it cannot name a description input |
|---|---|
| `LARP_PRELOAD` | makes the listed pipelines and exits before input; the same descriptions |
| `LARP_PRELOAD_THREADS` (prefix) | how many workers compile; a count is not a description |
| `LARP_KEEP_GRAPHICS_PIPELINES` | keeps made pipelines in RAM; retention, not content |
| `LARP_KEEP_DRAWN_PIPELINES` | keeps the ones draws asked for; retention |
| `LARP_KEEP_WORLD_LOAD` | keeps the ones the world's load made; retention |
| `LARP_QUAD_PREWARM` | makes the quad-mask variant early; *when*, not *what* |
| `LARP_QUAD_VARIANT_WAIT` | whether a draw waits for its variant; scheduling |
| `LARP_PIPELINE_WAIT_MS` | how long a draw waits before it is dropped; scheduling |
| `LARP_PIPELINE_HOLD_PRIORITY` | the workers' priority during the menu hold; scheduling |
| `LARP_PIPELINE_BLOBS_MEMORY_MB` | cap on blobs kept in RAM when there is no folder; retention |
| `LARP_WORKER_STACK_MB` | the workers' stack size; a thread attribute |

**Logging and instrumentation** — a printed line or a counter is not a description.

| name | why |
|---|---|
| `LARP_LOG`; the `LARP_LOG_` prefix | the run's log filter; the prefix is a namespace guard — no `LARP_LOG_` name is read today (`LARP_LOG_FILE` was in this row's first draft and is read nowhere: the run's log file is `LARP_LINUX_LOG`, set by `linux/run.sh`) |
| `LARP_CARD_TIMES` | the per-second card-time split lines |
| `LARP_TRACY_FINE`, `LARP_TRACY_WAIT` | Tracy zones' granularity and waits |
| `LARP_STORE_STATS` | the streaming, phases and CPU lines |
| `LARP_READ_COST` | charges the copies the frame line already counts, by key |
| `LARP_UNDECLARED` | the undeclared-write sweep over card copies |
| `LARP_FEED_CHECK` | the fed heap's read oracle; it compares, it changes nothing |
| `LARP_STALL_S`, `LARP_STALL_STACKS` | the stall watcher's threshold and what it dumps |
| `LARP_SAFECOPY_SPLIT` | the read-path split INFO line |

**Storage and streaming** — how bytes are read and kept.

| name | why |
|---|---|
| `LARP_DSTORAGE_WORKERS` | the decompression pool's thread count |
| `LARP_DSTORAGE_PRIORITY` | the pool's thread priority (`SetThreadPriority`) |
| `LARP_DSTORAGE_STAGING_MB` | the staging buffer's size |
| `LARP_DSTORAGE_CACHE_GB` | the decoded store's cap across runs |
| `LARP_DSTORAGE_DEVICE` | the host's `ssd`/`hdd`/`unknown` answer for the media |
| `LARP_DSTORAGE_SEEK_PENALTY` | which read-handle arm the pool takes |
| `LARP_DSTORAGE_COALESCE` | merge contiguous requests into one read |
| `LARP_DSTORAGE_COALESCE_KB` | the most bytes one merged read may cover |
| `LARP_DSTORAGE_COALESCE_WAIT_US` | how long a head may have already waited before reading alone |
| `LARP_KEPT_MIPS_MB` | the unused-mip cache's ceiling |
| `LARP_TEX_DEDUPE` | drops copies a later upload of the same texture supersedes |
| `LARP_INFLATE` | which inflater the zlib streams go through |

**The memory gates** — when a copy is made, from figures the launcher reads on the host.

| name | why |
|---|---|
| `LARP_MEMORY_LIMIT_MB` | the scope's `memory.max`, in MiB or `max` |
| `LARP_MEMORY_USED_MB` | `memory.current` at the launch — **it moves every run**, which is the worst case of this defect |
| `LARP_MEMORY_CGROUP_DIR` | the scope's directory, so the used figure is re-read live |
| `LARP_HOST_RAM_FLOOR_MB` | the free-RAM floor under which no new card-side copy is made |

**Presentation** — the launcher's A/B arms, and the reason this lane exists.

| name | why |
|---|---|
| `LARP_FRAME_RATE` | the frame interval the title aims for; no description field holds an interval |
| `LARP_FRAME_GENERATION` | how many frames are generated between the title's |
| `LARP_FRAME_GENERATOR` | which generator makes them (the host's own passes) |
| `LARP_UPSCALER` | what answers the title's upscaler (the host's own passes) |
| `LARP_UPSCALER_SCALE` | the render size while upscaling; viewport and scissor are dynamic state, not description fields |
| `LARP_RESOLUTION` | the output size; the formats in a description are the title's own |
| `LARP_PERF_OVERLAY` | the panel |
| `LARP_REFLEX` | Reflex's per-frame markers and the pre-tick sleep |

**Audio and haptics**

| name | why |
|---|---|
| `LARP_AUDIO_LOCK` | locks the APU heap's pages in the working set |
| `LARP_AUDIO_DEADLINE` | one INFO line a second on the XMA takes |
| `LARP_DS_HAPTICS` | routes the haptics submix to the pad's actuators |
| `LARP_HAPTICS_GAIN_DB` | gain on that stream |
| `LARP_HAPTICS_LOG`, `LARP_PAD_EFFECTS_LOG` | log lines |

**Paths and run names the launcher owns**

| name | why |
|---|---|
| `LARP_CACHE_DIR` | the cache root; the blobs' own folder is already the identity's first part (`Parts::dir`) |
| `LARP_DATA_DIR` | where saves and settings live; no description input is read from it |
| `LARP_DLSS_PATH` | where NGX looks for its models; a name holds no model path |
| `LARP_RUN_NAME` | what this run's log is called, read by `linux/run.sh` and never by the layer |

Prefixes: `LARP_PRELOAD_`, `LARP_LOG_`, `LARP_LINUX_`.

### What was excluded, and why

Named because a switch that changes a description input must be: **`LARP_SHADER_OPT`,
`LARP_SHADER_LOOP_LIMIT`, `LARP_AMD_SPLIT_JOINS`, `LARP_NO_LIVE_QUADS`, `LARP_MESH_EDGE_FLAGS`,
`LARP_LOOP_REPORT`** (the translator's switches, `larp_shader::SWITCHES`), **`LARP_SHADER_REPLACE`**
(a replacement's bytes are a name's `code` part — the one launcher export that is an input),
**`LARP_NVIDIA_SHADOW_REPLACE`** (it picks the `-O3` or the `-Od` replacement), and
**`LARP_PIPELINE_BLOBS`** (whether blobs are kept at all). All of them stay in the identity, and
`a_config_differing_only_by_a_description_input_gets_another_identity` proves each one still gets
another identity and cannot read the other config's file.

Also left in the identity, deliberately, because they can change a *format* or the *runtime a
description is made on*: `LARP_HDR` (a 10-bit target the title then asks for), `LARP_PIX` and
`LARP_AGILITY` (both change which runtime describes), `LARP_D3D12_DEBUG`, `LARP_D3D12_DRED`,
`LARP_NAME_OBJECTS`, `LARP_BYTE_VIEWS`, `LARP_WINE_NO_SPARSE`, `LARP_ALIAS_SHARE`,
`LARP_CARD_BUFFERS_PLACED`. And the swap-chain switches this lane did not prove innocent —
`LARP_DISPLAY_MODE`, `LARP_NO_TEARING`, `LARP_STRETCH`, `LARP_EVEN_PACING` — stay too; none of them
is exported by our launchers, so none of them costs an A/B arm.

`LARP_DIRECT`, named in the brief, **exists nowhere in this tree** (`git grep` over `crates/`,
`apps/`, `linux/`, `scripts/`: no hit) — there is nothing to classify. The two bounds the brief
pairs with the merge, `LARP_DSTORAGE_COALESCE_KB` and `LARP_DSTORAGE_COALESCE_WAIT_US`, do exist
(`crates/larp-hle/src/modules/dstorage.rs`) and are listed.

**One unavoidable cost.** The identity's byte stream changes for an unchanged configuration (a listed
name no longer enters it), so the first start on this build describes everything once and rewrites the
manifest. That is the same one-time re-describe a new build always costs, and it does not come back.

## The tests

| test | what it pins |
|---|---|
| `runtime_knobs_never_name_a_description_input` (extended) | no listed name and no prefix sits over a description input; every listed name is upper case (a lower-case entry matches no variable at all, since `affects_blobs` upper-cases the key) and every prefix ends at a `_` |
| `every_switch_our_launchers_export_is_classified` (new) | every `NAME=` word of `play.sh`'s `compose()` **and every `export LARP_…` in the whole of `play.sh`**, and every `export LARP_…` of `linux/run.sh`, is runtime-only or in `DESCRIPTION_INPUTS`; the scans are anchored (≥12 names each, four and three names asserted present), `unclassified(["LARP_SHADER_OPT"])` must come back unsolved, and every write to `ENVV` must lie inside `compose()` — so a name exported by another function or by a stray `export` fails here instead of hiding; a `DESCRIPTION_INPUTS` entry with no reason, or one the identity drops, fails |
| `two_configs_differing_only_by_a_launcher_knob_share_the_identity` (new) | for every launcher export and every listed name, the environment's part of the identity is byte-identical, the identity is equal, and the manifest written by the base config decodes under the knob's — entries intact |
| `a_config_differing_only_by_a_description_input_gets_another_identity` (new) | the converse: each of the nine inputs gets another identity and cannot read the base config's file |
| `the_environment_leaves_out_runtime_knobs` (extended) | `blob_env` drops the launcher's names and keeps `LARP_SHADER_REPLACE` and `VKD3D_CONFIG` |
| `changing_tracy_settings_reuses_the_warm_manifest` (kept) | the historical regression this list was first written for |

## Commits

| commit | what |
|---|---|
| `a4707d49` | `test(larp-gpu)`: the three new tests, the two extensions and the scans they read, alone — the RED above |
| `64978286` | `feat(larp-gpu)`: the 56-name list in seven groups, the `LARP_LINUX_` prefix, `DESCRIPTION_INPUTS`, `runtime_only()`, the identity's word on the load line |
| `73782681` | `docs`: the `LARP_WARM_MANIFEST` row names the list's home, its groups and the `identity` field |
| `5774541e` | `test(larp-gpu)`: the `play.sh` scan reads the whole script and every `ENVV` write must be in `compose()` |
| `830c7b3e` | `fix(larp-gpu)`: `DESCRIPTION_INPUTS` read by a `debug_assert!` in `identity_now`, so no build carries it unused |
| this file's commit | `docs(knowledge-base)`: the record (it cannot name itself) |

## Gates — what ran

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` (test commit, old list) | **exit 0** — the tests type-check against the old list, so the RED is an assertion, not a build error |
| the same, at `64978286` | **exit 0**, 0 warnings |
| the same with `--features diagnostics` | **exit 0**, 0 warnings |
| **the library arm — `cargo check`, no `--tests` — at `c79dcf81`** | **exit 0 and one warning** (`constant DESCRIPTION_INPUTS is never used`, `manifest.rs:153`); the same at `--release`. This lane gated only `--tests` and wrote "0 warnings", which was true of that arm and of no real build; the verifier found it, and it is the one defect this round repairs |
| all five arms at `830c7b3e`: library, `--tests`, library with `--features diagnostics`, `--tests` with `--features diagnostics`, and `--release` | **exit 0, 0 warnings each**; the warning returns if the `debug_assert!` is removed (measured, both the debug and the release library arm) |
| the crate's own tests under Wine | **not run** (lane rule: a subagent does not execute a Windows test binary) |
| the extracted-logic harness, before / after | 25 of the 28 non-input names → 0, 15 → 56 entries (output above) |
| `tests/test_docs_*.py` (nine files), `tests/test_check_no_game_data.py`, `scripts/check_no_game_data.py` | all OK, run after the docs edit and again after the record was written |
| `bash -n play.sh`, `bash -n linux/run.sh` | exit 0 (unchanged by this lane; the tests read them, `include_str!` tracks them) |
| a cold `cargo check` of the target | 1 m 34 s on this box (the brief's 20–40 min is the worst case; the tree had no target dir and this was the first build) |

## What a run must read to accept it

Two starts of the **same binary** whose configuration differs only in a listed knob, the manifest on
(`LARP_PIPELINE_BLOBS` not `0`, a pipeline cache folder present):

1. the first start writes the manifest; the second start's line reads
   `pipeline warm manifest: loaded, entries = N, identity = <16 hex>`. **Both the `identity` word and
   `entries` must be the same on the two starts** — same word, same count. A different word is this
   lane's regression: something in the A/B arm still reaches the identity.
2. the second start's entry frame is the warm frame, not the describe frame (the row's own figures:
   506 ms warm against 4,594 ms when the manifest was invalidated), and the pipeline count for the run
   is the warm one — **not** 62,335 pipelines made.
3. with `LARP_WARM_MANIFEST=verify`, a run whose entries name other blobs warns
   `an entry names another blob than the pipeline's` — so a knob mis-classified here is *said*, not
   silently served from a stale blob. `verify` is the falsifier for the whole list.

The knob to A/B first is `LARP_KEPT_MIPS_MB` (or `--set mips=`): `play.sh` exports it, it is the one
the launcher's default already sets to a non-default value, and it was the arm the row was found on.

## What this lane could not verify

* **That the tests pass.** No Windows test binary may be run from here, so all four are type-checked
  only. Their logic was exercised through the extracted harness (real list, real `affects_blobs`,
  real `blob_env`) and that is what the RED/GREEN numbers above are; the assertions themselves — the
  scans' anchors, `unclassified`, the manifest round trip — run for the first time at the
  orchestrator's gate. The scans were proved to find the same 17 and 19 names the harness found, but
  by the harness's copy of the same rule, not by the compiler.
* **That the launcher scans have no third blind spot.** They cover the two ways these scripts export a
  switch — a `NAME=value` in `play.sh`'s `ENVV` (with every `ENVV` write asserted to be inside
  `compose()`) and an `export LARP_…` anywhere in either script. A later `env LARP_X=1 "$CMD"` written
  inline into a command, or a variable inherited from `play.conf` without being exported, would not be
  seen; neither form exists in the tree today.
* **That `include_str!` of `play.sh` and `linux/run.sh` is acceptable to every build of this crate.**
  It compiles here (all five check arms, `--release` among them); a `cargo package` of `larp-gpu` alone
  would not carry the scripts, which this workspace never does and no other crate depends on.
* **That the presentation group cannot reach a description.** The argument is from the code: a name
  hashes the kind, the root signature, the translated code and `describe()`'s text, and `describe()`
  holds blend, sample mask, rasterizer, depth, strip cut, topology, input elements, the title's render
  target formats, depth format and sample count — no size, no interval, no upscaler. What it cannot
  exclude is the *title* reacting to a size it is told (a different shader variant at another render
  size); nothing in the layer does that, and `verify` names it if it ever happens.
* **That a knob change keeps the manifest on a real pair of runs.** That is the acceptance above and
  it needs two starts this lane may not take. The fixture is the register row's own pair (506 ms
  against 4,594 ms, 62,335 pipelines), and the falsifier is the `identity` word on the two load lines.
