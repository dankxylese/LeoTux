# Lane up-slotsbatch — 2026-12-10 — upstream `0605797f`: one registry call per drain, upload retirement deduped

Branch `lane/up-slotsbatch`, worktree `worktrees/up-slotsbatch`, from master `032f0e15` (master moved
to `87733976`, docs/test only, while the lane ran; the branch keeps the stated base). Upstream
`0605797f` "perf(gpu/mips): deduplicate upload buffer retirement and batch slots_showing (#5399)",
host.rs +85 / texevents.rs +60, cherry-picked with `-x`. Full walk-through and the measurement arm:
`run-dirs/fleet/up-slotsbatch-findings.md`.

| commit | what |
|---|---|
| `495a2993` | test-first: the drain's selection taken out of `slots_showing` into `collect_slots_showing<T>(addresses, &by_address)` and `slots_showing_batch`, and `Host::mips_send` calling it once for every handle it showed (one `remade` count for the drain). Behaviour-preserving — the extraction lists an address's slots per address named, so the makes and the `remade` total are the per-show loop's. Four tests pin the contract; three are RED. |
| `e2a02aaa` | `0605797f`. Conflicted exactly where `495a2993` had taken its names (`collect_slots_showing`'s body, the `shows` handle list) and resolved to upstream's text; the four ported functions are byte-identical to the commit's. Its host.rs +76 is `0605797f`'s +85 less the extraction that landed in `495a2993`. |
| `9a842dfd` | ours: a buffer one drain shows twice retires once, and the repeats' references are let go at the dedupe (strong counts 4 → 2 → 1), the kept clone being the first occurrence's. |

## What the batch changes, and what it does not

- **Registry calls.** One call site, `host.rs:8793`, once per drain that showed anything, before it
  once per `Op::Shows` — a `REGISTRY` mutex acquisition and a `Vec` each. Per frame that was Σ shows =
  the `textures exchanged` figure in the mips per-frame line.
- **Order.** The same makes in the same order, repeats removed. A slot lives under one address
  (`Registry::show` → `forget_slot`, `texevents.rs:738-757`, the only push into `by_address`), so the
  slot-level dedupe cannot fire today; the live repeat is a handle shown twice in one drain, whose
  repeat make (`make_from(again = true)`, `descriptor/host.rs:1674`) re-made the same view and re-kept
  the same texture — it retired nothing. Proven by
  `slots_showing_batch_tests::a_batch_of_distinct_handles_makes_the_slots_in_the_per_show_order` and
  `…::the_makes_keep_the_per_show_order_with_repeats_removed`.
- **Uploads.** Dedupe by COM pointer, one `retire_release` per unique buffer weighted by its bytes;
  the repeats' clones are dropped inside the dedupe. A buffer is still alive until the submission it
  was sent ahead of finished: the one retired reference is enough, and the arena's own reference was
  always dropped at the drain either way. This also moves upload buffers from `retire` to
  `retire_release` — the release-only reaper path (`host.rs:1561-1571`) built for exactly them.
- **Not touched.** The 2 s slot walk (`descriptor.rs:328`) does not take the registry mutex; it scans
  every heap's slots under the per-slot `kept`/`made` locks. The batch removes only the *duplicate*
  makes from that contention, so a 2 s-period stall cannot be explained — or fixed — here.

## Tests

Ported, both kept verbatim: `host::mips_retire_batch_tests::deduplicates_upload_buffers_and_counts_unique_bytes_once`
(dedupe order and bytes once per unique) and
`texevents::slots_showing_batch_tests::collects_distinct_slots_across_addresses_and_skips_duplicates`
(distinct slots across addresses, repeat address and shared slot each once, first-seen order).

Ours: `…::a_slot_two_handles_show_is_made_again_once` (the RED; baseline `[11,12,12,13,11,12]` →
`[11,12,13]`), `…::a_batch_of_distinct_handles_makes_the_slots_in_the_per_show_order`,
`…::the_makes_keep_the_per_show_order_with_repeats_removed`, and
`host::mips_retire_batch_tests::a_buffer_two_shows_use_is_retired_once_and_the_repeats_let_go_at_the_dedupe`.

Two honest limits. The RED values were measured in a host harness carrying the two pure functions
textually (with `FastSet` → `HashSet`), not by a Windows test run; and none of the tests reaches the
drain's own ordering (one `remade` per drain, the pass after `card_sent`, the linger's null at
`host.rs:8532`) — that needs a device and stays a review fact, cited by line.

## Gate

`cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc` clean at `9a842dfd`, and clean
again with `--features diagnostics`; `--all-targets` clean, so the test modules typecheck. Nothing was
run under Wine, no game launched.

Non-cargo: `python3 -I scripts/check_no_game_data.py` passes, and `tests/test_docs_*.py` passes except
`test_docs_cli_flags.py`, which reports `docs/knowledge-base/logs/2026-12-10-imports-and-runs.md:92
--tests` as a flag no source file mentions. That is **master's own** and already fixed on master's
tip (`87733976`, which adds `--tests` to `FOREIGN`); this lane is on the stated base `032f0e15` and
does not carry that commit.

## Observable, and the run that prices it

In a diagnostics build only: `mip handles per frame: … textures exchanged {X}, slots made again {Y}`
(`mips.rs:2709`) — `X` unchanged, **`Y` falls by the repeat makes** — and `view records per frame: …
{remade} slots made again whatever their record` (`descriptor.rs:1398`) with the same fall. Both are
DEBUG, so a release run cannot show them.

The run is the slot-walk arm in the `slots-respawn` shape: diagnostics build of this branch, walk on,
3k+ draws in world, a respawn or a `graphics_preset` change ≥40 s in, ≥2 min. Watch the walk's own
line `descriptors: host slots that showed textures the title released made null` (`slots=`,
`not_counted_made=`, `textures=`; INFO, ≤8 a run) as the **control** — unchanged is the pass — then
`slots made again` (fell or flat), then the frame-time samples across the tick (expected flat: the
walk's scan is not this port's).
