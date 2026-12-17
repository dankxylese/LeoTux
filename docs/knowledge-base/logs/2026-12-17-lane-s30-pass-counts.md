# Lane s30-pass-counts — the dense pass's indirect draws read back, and the program pair mapped to its shader files

Branch `lane/s30-pass-counts`, worktree `worktrees/s30-pass-counts`, cut at master `9e92e2fe`.
Brief: T30-2 of the 30 fps plan (`docs/knowledge-base/TODO.md`) — the dense scene's heavy pass
(pixel `4a399c417a239bc8`, 109 indirect draws a frame) prints counts as *not knowable*, so geometry
volume cannot be told from shader cost, and the program hash cannot be mapped by hand to the files
`LARP_SHADER_SAVE` writes.

Nothing was launched: no game run, no Wine, no Windows test binary. `docs/knowledge-base/TODO.md`,
the work registers, the run tracker and `performance.jsonl` were not edited; nothing was merged,
pushed or rewritten. No game data in any commit; no forbidden names in code, comments, commits or
this record. `crates/larp-shader/src/**/*.rs` and `shader_cache.rs` are untouched.

## 0. The real mapping (read from the code, not assumed)

- The program token in `LARP_PASS_NAME` is made by `cardzones::program(stage, hash)`
  (`crates/larp-gpu/src/cardzones.rs`) from `p.stages[].shader.stage` and `p.stages[].shader.hash`.
- `Shader::hash` is made in `pipeline.rs`'s `shader_hashed`: `full.to_hex()[..16]`, the first 16
  hex digits of the `blake3` of the title's shader container.
- `LARP_SHADER_SAVE` in `Shader::translated` (`crates/larp-gpu/src/pipeline.rs`) writes
  `format!("{}.{}", self.hash, self.stage)` with `.cdxil` and `.dxil` — so the program hash in the
  pass line **is** the `<hash>` of `<hash>.<stage>.cdxil/.dxil`, and the stage is the same
  `stage` string. The mapping is the identity; nothing is invented or hashed again.
- The pair map in `cardzones` (`PAIRS`) is keyed by two string-pointer addresses (`name` and
  `formats`, each made once and kept for the run), not by a hash of the shader hashes; a draw
  mark's ledger key is `p.pso.as_raw() as u64`. Neither is a combined hash of the two programs.
- With `LARP_SHADER_NAMES` set, `program()` prints `name [stage hash]` when the card sums are on
  (and `LARP_PASS_NAME` turns them on), so the hash is still in the token; the new mapping line
  resolves the stages from the pipeline itself either way.

## 1. Commits

Counts read from `git show --stat` at the commits themselves:

| sha | subject | files and counts |
|---|---|---|
| `a1e547ac` | `test(core/passname): pin the indirect-count reading, the shader-file mapping and its dedup (T30-2)` | `crates/larp-core/src/passname.rs` — 1 file changed, 201 insertions(+) |
| `3f2139b6` | `feat(core/passname): read indirect argument records and map program hashes to shader files (T30-2)` | `crates/larp-core/src/passname.rs` — 1 file changed, 228 insertions(+), 6 deletions(-) — also corrects two per-execution expectations in the tests committed first (counts were written as if totals, not per execution) |
| `e119b4da` | `feat(gpu): read back indirect draw counts and map program pairs to shader files (T30-2)` | `crates/larp-gpu/src/cardzones.rs` (+170/-2), `crates/larp-gpu/src/draw.rs` (+12), `crates/larp-gpu/src/pipeline/manifest.rs` (+2), `crates/larp-gpu/src/shadow.rs` (+26) — 4 files changed, 210 insertions(+), 2 deletions(-) |
| `044d0891` | `docs: document LARP_PASS_COUNTS and the pass program's shader files (T30-2)` | `README.md` (+3/-2), `docs/environment-variables.md` (+2/-1) — 2 files changed, 5 insertions(+), 3 deletions(-) |
| this file's commit | `docs(knowledge-base): the record for lane s30-pass-counts` | `docs/knowledge-base/logs/2026-12-17-lane-s30-pass-counts.md` — 1 file, new |

## 2. Test first — the RED, measured

Commit `a1e547ac` added eight host-free tests (corrected 2026-12-17 by the verifier's count) in `crates/larp-core/src/passname.rs`
(`indirect_tests`): D3D12 record parsing at the stride (padded stride included), draw/mesh counts,
short reads and unknown kinds, totals/executions/unreadable arithmetic, the exact pair text
(instances omitted when one a record), the draw+mesh+unread multi-frame text, the exact shader-files
mapping line, and the once-per-pair predicate. No implementation came with it:

```
$ cargo test --locked -p larp-core --lib
error[E0432]: unresolved imports `super::INDIRECT_DRAW`, `super::INDIRECT_INDEXED_DRAW`,
  `super::INDIRECT_MESH_DISPATCH`, `super::IndirectCounts`, `super::IndirectTotals`,
  `super::first_sighting`, `super::indirect_counts`, `super::indirect_pair_text`,
  `super::shader_files_line`
  --> crates/larp-core/src/passname.rs:998:9
error: could not compile `larp-core` (lib test) due to 1 previous error
exit 101
```

Commit `3f2139b6` implemented the module and turned those two expectations to per-execution
counts; `cargo test --locked -p larp-core --lib` then reported **104 passed; 0 failed** (96 before
the lane plus 8). Re-run at the final code head: **104 passed; 0 failed**, exit 0.

### The mutations, run (each restored; 104 passed again)

| mutation in `crates/larp-core/src/passname.rs` | result |
|---|---|
| parsing ignores the stride (`let stride = 20u64`) | **2 failed, 102 passed** — `a_short_read_or_a_stride_too_small_counts_no_records`, `indexed_indirect_records_are_read_at_their_stride` |
| indexed record's instance count read from word 0 instead of word 1 | **1 failed, 103 passed** — `indexed_indirect_records_are_read_at_their_stride` |
| `IndirectTotals::add` adds `named` without multiplying by `executions` | **3 failed, 101 passed** — `totals_add_executions_and_keep_what_could_not_be_read` and both text tests |
| `first_sighting` always returns true | **1 failed, 103 passed** — `a_program_pair_is_said_once` |
| `shader_files_line` swaps `.cdxil` and `.dxil` | **1 failed, 103 passed** — `the_shader_files_line_maps_each_program_to_the_files_larp_shader_save_writes` |
| `indirect_pair_text` prints `instances` on one a record | **1 failed, 103 passed** — `an_indirect_pair_is_its_executions_records_and_what_they_ask_for` |

## 3. What changed, file by file

- **`crates/larp-core/src/passname.rs`**: the pure half, so its tests run on the Linux host.
  `INDIRECT_DRAW`/`INDIRECT_INDEXED_DRAW`/`INDIRECT_MESH_DISPATCH` (0, 1, 10);
  `IndirectCounts`/`IndirectTotals`; `indirect_counts(kind, stride, records, bytes)` reading D3D12's
  layouts at the record stride (draw 16 bytes `{vertex count, instance count, ..}`, indexed draw 20
  bytes `{index count, instance count, ..}`, mesh 12 bytes `{first group count, ..}`; only records
  that fit in the bytes read; unknown kind or too-small stride counts none);
  `indirect_pair_text(name, totals, frames)`; `shader_files_line(pair, stages)`; `first_sighting`.
  The figures are per record (an index/vertex count and an instance count, not multiplied), matching
  the pass line's direct-draw wording.
- **`crates/larp-gpu/src/cardzones.rs`**:
  - `pass_counts()` reads `LARP_PASS_COUNTS` once (switch words, default off); `pass_names()` turns
    it on too, and through it `times()`, so one switch gives the pass line, its pairs and the
    read-back line.
  - `indirect_draw(...)` is called at each indirect draw execution: it deduplicates by
    `(pair, kind, stride, max, arguments copy + offset, count copy + offset)` in a mutex-guarded map
    and increments an execution count. It reads nothing and waits for nothing; it holds the host
    copies (Arcs) until the report.
  - `indirect_report(frames)` takes the map at the report, reads the count word where the title gave
    a count buffer (`min(max, counter)`), reads the arguments range from the host copy (at most
    `INDIRECT_READ_MOST` = 1 MiB an entry), parses it with the core function, and logs the line per
    program pair, most executions first (then by name; not by ms). Records/executions whose host copy has no CPU-readable side are
    counted in `not read` (never as zero records).
  - `pipeline()` logs, once per distinct pair string (dedup in `note_shader_files`), the
    `larp_core::passname::shader_files_line` when `pass_names()` is on.
- **`crates/larp-gpu/src/draw.rs`** (`State::execute_indirect`): for `DRAW | INDEXED | MESH`, when
  `pass_counts()` is on, notes the execution at the point where the arguments are known (the same
  `args`, offset `at`, and `counter` the host `ExecuteIndirect` uses; `parts`/clamp is only for
  `DISPATCH`, so `at` is the offset in the arguments buffer for these three kinds).
- **`crates/larp-gpu/src/shadow.rs`**: `Shadow::cpu_bytes(offset, out)` copies a range from the
  copy's CPU-visible side for diagnostics, refusing memory the GPU owns, the fed heap, a window
  mapped in the card's memory (write-combined) and out-of-range asks; it holds `before` (the CPU
  side's lock) so a landing's card merge cannot be read half-way.
- **`crates/larp-gpu/src/pipeline/manifest.rs`**: `LARP_PASS_COUNTS` added to `RUNTIME_ONLY` and
  `CODE_READS` (runtime-only: it prints, it does not describe a pipeline; an A/B arm keeps the warm
  manifest).
- **`docs/environment-variables.md`**, **`README.md`**: the new switch's row (values, default off,
  exact line, read method, cost and limits), the mapping line added to the `LARP_PASS_NAME` row's
  description, and the instrument lists.

### Soundness and limits of the read-back

- No GPU copy, query or fence is issued and no thread waits: the layer already keeps a host copy of
  every title buffer (`Shadow`), refreshed from title memory at submission and merged with shader
  writes at landing. The report reads that copy at the report tick (the frame thread), taking the
  CPU side's lock.
- What is printed is the **latest contents** of each range's host copy at the report, not a history
  of every execution; a title that rewrites a range each frame is read as its last write. The line
  says `per frame over N frames` for the executions (counted) and divides what was read by the same
  frame count, as the pass line does; it is a diagnostic for geometry volume, not a benchmark.
- The read is bounded: `min(max, counter)` records, at most 1 MiB of arguments per distinct range an
  interval, and unreadable copies are named rather than reported as zeros.
- Arguments in a copy with no CPU-readable side — the fed graphics heap (`fed`), memory the GPU owns
  (`owned`/`pieces`/`uploaded`), or a window mapped in the card's memory (`mapped`) — show in the
  `not read` clause. If the dense pass's arguments turn out to be there, a GPU read-back (or a
  title-memory read for the fed heap) is the Wine-owed follow-up; the line then says so instead of
  inventing a count.

## 4. What a dense run must read

Run with (one switch is enough, the others kept for the pass line's own context):

```
LARP_PASS_COUNTS=1 LARP_PASS_NAME=1 LARP_CARD_TIMES=1 LARP_SHADER_SAVE=<folder>
```

Grep the log for:

1. `the pass program's shader files (LARP_PASS_NAME):` — once per program pair. For the dense pair
   it names the pixel and vertex stages with the **same** hashes the pass line shows, e.g.
   `pixel 4a399c417a239bc8 = 4a399c417a239bc8.pixel.cdxil and 4a399c417a239bc8.pixel.dxil` and
   `vertex 5d627391703fcb4c = 5d627391703fcb4c.vertex.cdxil and 5d627391703fcb4c.vertex.dxil`.
   With `LARP_SHADER_NAMES` set the pair side carries `name [stage hash]`; the files are still those
   `<hash>.<stage>` names. With `LARP_SHADER_SAVE=<folder>` set before launch (documented in
   `docs/environment-variables.md`), the dense pixel program's files are
   `<folder>\4a399c417a239bc8.pixel.cdxil` (the title's container) and
   `<folder>\4a399c417a239bc8.pixel.dxil` (the translated code, when translation produced it); the
   vertex stage is `5d627391703fcb4c.vertex.cdxil/.dxil`. Review that folder before sharing — it is
   diagnostic output and can be large.
2. `the indirect draws' argument records read back (LARP_PASS_COUNTS), per frame over` — the
   read-back line. Read the pair whose pixel program is `4a399c417a239bc8`:
   - `<e> indirect executions a frame` should be close to the pass line's
     `counts not knowable for <e> indirect draws a frame` (both count the layer's indirect
     `DRAW | INDEXED | MESH` executions; the pass line is the heaviest eight pairs, this line has
     every pair with indirect draws).
   - `<r> argument records a frame (of <n> named, up to <m> an execution)` says there are `r`
     records actually read; `n` is what the executions named (max, or the title's count clamped to
     it). `r < n` with no `not read` clause means the 1 MiB read cap cut an entry (named records
     past it); `not read` says the host copy had no CPU-readable side.
   - `<i> indices a frame in <k> indexed records (<a> a record)` and
     `<v> vertices a frame in <d> draw records` are the real geometry counts: large `i`/`v` per
     frame (tens of thousands and up) says the pass is the title's geometry volume; small counts
     (thousands or fewer), or `r` well below what the shader cost would suggest in triangles, says
     the 15.5 ms was shader/state cost, not geometry — the T30-2 question.
   - `instances` (when not one a record) and `groups` (mesh records) appear the same way as in the
     pass line.
3. **Falsifiers of the instrument** (not of the reading): a pair with indirect draws in the pass
   line that is absent from the read-back line; `executions a frame` far from the pass line's
   indirect draws for the same pair (a lost dedup key or a pair name mismatch); a line with
   `records read` > `named`, or counts that do not scale with `executions` (the mutations above
   cover the pure half; a real run is the end-to-end check); `not read` on a pair whose arguments
   are in a plain title buffer (would mean the host copy's placement predicate refused it).

## 5. Gates, as measured

From the worktree root with the brief's environment (`CC_x86_64_pc_windows_msvc`,
`CXX_x86_64_pc_windows_msvc`, `AR_x86_64_pc_windows_msvc`, `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER`,
`LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`, `nice -n 19`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`); the unit list was empty before each cargo command.
The four Windows-target arms were re-run after the final code commit `e119b4da`:

| gate | result |
|---|---|
| `cargo test --locked -p larp-core --lib` | exit 0, `104 passed; 0 failed; 0 ignored` (host test of the pure crate; the 7 lane tests are in it) |
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0, 0 warnings, `Finished dev profile ... in 5.42s` |
| the same with `--features diagnostics` | exit 0, 0 warnings, `Finished ... in 6.84s` |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0, 0 warnings, `Finished ... in 3.71s` |
| the same with `--features diagnostics` | exit 0, 0 warnings, `Finished ... in 3.96s` |
| `for t in tests/test_*.py; do python3 -I "$t"; done` | all 11 exit 0 |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `git diff --check` | exit 0 |

## 6. What could not be verified (Wine-owed)

- **The `larp-gpu` test binary was not run** (no Windows test binary may run here): the existing
  `cardzones` tests and any new coverage of the `larp-gpu` wiring are compiled-shape only. The pure
  parsing/formatting/mapping/dedup is executed on the host in `larp-core`.
- **The GPU-side loop end to end**: that a real indirect draw reaches `indirect_draw`, that
  `Shadow::cpu_bytes` reads the right bytes of a real host copy (and refuses one without a
  CPU-readable side), that the counter read clamps as D3D12 does, and that the report line prints
  the real pair — all need the Wine gate / a dense run. The review points for a fresh-context
  verifier: `draw.rs`'s `execute_indirect` hook uses `at`/`args`/`counter` of the unclamped path
  (`parts` is `DISPATCH`-only); `cardzones::indirect_draw`'s dedup; `indirect_report`'s
  `named`/`bytes_len` and `Shadow::cpu_bytes`'s placement refusals and `before`-lock choice;
  the manifest `RUNTIME_ONLY`/`CODE_READS` entries; and that `pass_counts()` turns `pass_names()`
  on before `times()` (all three read once).
- **The dense run's actual numbers**: the read-back line's values on the dense pass are the run's
  answer (T30-1/T30-9). If its arguments are in the fed heap or a GPU-owned copy, the line will say
  `not read`, and a GPU read-back is owed then.
- **The DXIL itself**: not dumped here (no transfer was run). A run with
  `LARP_SHADER_SAVE=<folder>` and the mapping line above gives the files by hand; `LARP_SHADER_SAVE`
  is documented in `docs/environment-variables.md` (`<hash>.<stage>.cdxil` and, when available,
  `.dxil`), and it does not change shader output or the warm-manifest identity.
