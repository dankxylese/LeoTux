# Checkpoint B, C and D — and the afternoon s13 took (2026-12-14, evening)

The morning's page is [`2026-12-14-checkpoint-a-and-the-s13-divide.md`](2026-12-14-checkpoint-a-and-the-s13-divide.md):
A's run, the visual regression the owner found while driving it, and the five build-and-look arms that put it
on s13. This page is what happened next — two repairs that did not work, the revert that did, and the three
checkpoint arms that were waiting on it. The full evidence chain, with the owner's own descriptions quoted
verbatim, is the fleet note `2026-12-14-clothes-shadow-and-car-reflection.md` in the session's run-dirs.

## The two repairs, and why each failed

Both were built test-first, gated, and given to the owner on the same save. Both left the smear exactly as
it was — so both were **refuted by the pixel**, not by argument.

1. **Route the data reads through the CBV** (lane `s13-fix`, merged `e1ebf0ae`, `6b311092`). s13 sentinel-
   routed `s_buffer_load` through `cbufferLoadLegacy` but left the raw, narrow and typed reads guarded on
   `buffer_slot`, so a slot the table calls a constant buffer view matched neither arm and read 0 — silently.
   The fix added the complement guard at those three sites. **It reads an unmade CBV**: a probe build
   (`probe/heap-cbv`, throwaway) showed 51 slots noted as constant buffer views, **51 of them unmade**, and
   the draw mirror making 47k CBVs on other slots — a slot whose index exists only on the card is never
   named by a draw. "Correct in shape and dead in practice."
2. **Make the CBVs the slots need** (lane `cbv-make`, merged `8c42b47b`). The heap pass kept `View::Constant`
   slots in a set of their own and made each CBV once per record through `make`'s constant arm. Gated
   `larp-gpu` 772 / 0 / 35. **Same smear.** A fresh-context review found no defect in the making — bytes,
   watch range, placement rule and the failed-making state all clean — but named what the counters cannot
   prove: `cbv`/`cbv_made` are three views of one code path (near-tautological), a deferred making has no
   counter of its own, and constant records that arrive by descriptor **memcpy** never reach `note_buffer`
   at all.

## The revert (`9df63837`), and what it costs

`master` now carries the batch **with s13's routing, and both repairs, reverted in one commit** (6 files,
−1,635 lines). Resolutions: s6's 120 translator test lines kept, s13's 446 dropped, `dxil_records`'
four-argument form and `dxil_pool` kept as test infrastructure for the tests s6 left behind, the s13 lane's
own documentation restored.

- Gate after: host `larp-shader` 56 / 0 / 4, Wine `larp-gpu` **771 / 0 / 35**, `larp-hle` 408 / 0 / 8.
- The owner then drove it on the same save: **clean** — the clothes' shadow overlay, the car and puddle
  reflections, with buildings' sun shadows and base texturing unchanged as the control.
- Everything attempted stays reachable: `lane/s13-fix`, `lane/cbv-make`, `probe/heap-cbv`,
  `bisect/no-s6`, `bisect/no-s6-no-s13`, `revert/s13`, and every earlier lane branch.
- **s13's fault class is open again** — a texture or null slot read as a constant buffer, which faults on
  RDNA hardware. It has never been seen to bite on this title, and it is a known issue now rather than a
  silent one.

The honest state of the question: **we do not know why pre-s13 works.** Five arms say s13's absence is
clean and s13's presence is not, and two plausible repairs inside s13's own explanation both failed. The
next dig starts from "what does the pre-s13 raw read actually read, and from where", not from another patch
of the same shape.

## B — the entry pair, and it is positive

`entry-keep-on-1` against `entry-keep-off-1`, one binary (`9df63837`, `c27984df…`), the same save, the same
short route, back to back.

| | keep ON | keep OFF |
|---|---|---|
| entry window (worst) | **145.6 ms** | **532.0 ms** |
| longest frame inside it | 3,498.3 ms | 5,170.2 ms |
| worst single frame, run | **173.9 ms** | **432.3 ms** |
| samples · median · p90 | 49 · 34.0 · 43.4 | 34 · 38.8 · 47.1 |
| over 60 ms | 0 | 0 |
| RSS peak (sampler) | 7.65 GB | 7.57 GB |
| translated before entry | 90.2 s | 62.7 s |

The switch cuts the entry about 3.6× and the run's worst frame about 2.5× for about 66 MB of peak RSS
(0.9 %) — and the arm that won had translated *more* (90.2 s against 62.7 s), which is the opposite of the
manifest-warmth confound that made row 2's earlier reading unconfirmed.

Two caveats, stated so nobody leans on them: the routes were not identical (49 samples against 34, 6,493
draws against 7,459), so the medians are a scene comparison and only the entry and worst-frame figures are
the switch's; and `manifest_skipped=0` on both arms means the warm manifest skipped nothing in either, so
"warmth matched" is unproven rather than proven. A scripted route is what would make this strict.

## C — the audio arm, void, and now for a final reason

`audio-quota-1` asked for a working set of 553 MB minimum and 1,074 MB maximum; **Wine reports 32 MB**, and
`VirtualLock` refused the heap's 420,720,544-byte block (retried) — exactly the refusal that voided
`audio-lock-1`, and this time with the raised quota in the binary (S23, `a5235f1e`). The layer-side lever
cannot work on this Wine: the quota never moves.

What the run still read, and is worth keeping: `late` 5 of 513 takes (~1 %), the ring **23 of 23** at a late
take, the longest gap between takes 25.7–35.4 ms against `audio-lock-1`'s 100.2 ms. **The crackle closes as
the title's mixer under CPU pressure**, pending a Wine or Proton change that lets the quota move.

## D — both visual arms answered

s17's merge was answered before the revert: `LARP_BARRIER_MERGE=0` still showed the smear, so s17 is out.
s6's four RDNA 2 translator fixes — the only lane whose *shading* was never looked at after the batch —
were driven at a known spot for five minutes and read **clean**: reflections, clothes' shadows, buildings'
sun shadows. Nothing in the batch's translator work is visible as a defect.

## Instruments found lacking, which is this session's other output

- **s17's dedup counter prints on no line at all**, so its `GLOBAL_ENTRIES`-per-call accept line cannot be
  read from a log; a visual arm is its only read. A register row is owed.
- **`LARP_ALIAS_SHARE=1` in `~/.config/larp/linux.env`** masks s7's threshold decision in every run: no run
  today read s7's arm as the register describes it, and the batch's readings all carry that override.
- **The heap line is `debug`, and `LARP_LOG` is capped at `info` in release builds**, so the CBV counters
  were only ever read through a throwaway build that promoted the line. If a counter matters, its line
  should print at info once per run.
- **The CBV counters are event counts, not state**: `cbv`/`cbv_made`/`cbv_unmade` cannot say whether 51
  slots *hold* descriptors. A gauge — the set's length and how many of those are non-null — is what a
  reader needs, and the review recommended it in writing.

## Next

1. The pre-s13 read: what does a raw read through a constant buffer slot actually read, and from where? That
   question is the whole of the remaining s13 work, and it needs a descriptor dump, not another arm.
2. A strict entry pair on a scripted route, if the switch is to become a default.
3. The register's queued work that this session did not touch: the entry split, warm-on-create, the heapfeed
   dig, S26/S27 and the S11/S19/S15 picks.
