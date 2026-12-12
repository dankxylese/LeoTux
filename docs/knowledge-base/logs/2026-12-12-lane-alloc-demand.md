# Lane alloc-demand (2026-12-12): the 230 lists are the title's own, and a closed list cannot be merged

Lane `lane/alloc-demand`, worktree `worktrees/alloc-demand`, from master `2f7cdcb7`. The question the
lane was given: serve the same draws, barriers and writes in materially fewer host command lists, and if
that cannot be done, say so with evidence rather than build something speculative.

**Verdict: the demand cannot be materially reduced by merging, and no merge mechanism is real.** A frame's
~230 opens are ~96 % the title's own command lists, one host list each; a closed D3D12 command list cannot
be concatenated with another, and the layer cannot know at recording time which of the title's lists a later
`ExecuteCommandLists` will group — so fewer host lists would mean recording several title lists into one,
which needs the grouping *before* the recording (§4, §5).

The one real lever on this lane's own metric is **not a merge**: 38.2 of 226.5 opens a frame (16.9 %) are
for title lists that record nothing, and those opens can be taken away by opening a host list at its first
record instead of at the title's `Reset`. That is a real mechanism with a real yield (~0.47 ms a frame and
~17 % fewer chances at the 1.2 s reset) whose cost is a compiler-enforced refactor of 115 sites across 13
modules — **deferred, not refused** (§6(a), §8). The second mechanism that was real (an untouched list's
lease given back early) is provable and immaterial (§6(b)).

What this lane built is the instrument that makes the split a measurement instead of arithmetic (§7),
because the split is what decides the next lane and no release line could show it.

---

## 1. The commits

| commit | what |
|---|---|
| `b7ec93b9` | **test(gpu/submit)**: the three RED tests for the split, alone. Does not compile. (A fourth — the rounding clause — came with the verifier's findings.) |
| `75a02bbc` | **feat(gpu/submit)**: `Opened` + the counters + `split()` + the line; every place that opens a list now says which kind it is. |
| `05ce646e` + its follow-up | **docs(knowledge-base)**: this record (the follow-up corrects the split's arithmetic and the logged lines it quotes; this tree does not rewrite a commit). |
| the verifier's commit | **feat(gpu/submit)** + **docs(knowledge-base)**: the fresh-context verifier's findings — the lazy open's real reason, the rounding clause and its test, the kind tripwire, and the corrections below (§11). |
| the delta verifier's commit | **feat(gpu/submit)** + **docs(knowledge-base)**: the blocking defect in that tripwire (`Made` is legal on `LEASE_LIST`), the `SIDES`/`LABELS` shape, and the five minors — §11's round 2. |

The test commit's message lost two backticked identifiers to shell quoting; the predicted failure, in
full, was:

```
error[E0432]: unresolved import `super::split`
error[E0432]: unresolved import `super::Opened`
error[E0425]: cannot find value `OPENED` in this scope
```

(`OPENED` is imported by the change commit, not the test commit: the test names it so that a kind added
to `Opened` later cannot be counted and never read.)

## 2. What opens a host list: seven places, and the first is the title's

An "open" in the allocators' line is one call to `crate::allocators::open` — an allocator claimed and the
list `Reset` onto it (`crates/larp-gpu/src/allocators.rs`, `open`; counted once, at `COUNTS[LISTS]`).
Seven places make one, and they are the whole of the demand:

| where | what it is | lists a frame |
|---|---|---|
| `crate::list`'s `reset` (`list.rs`, the title's `Reset`) → `HostList::reset` → `open_side(LEASE_LIST)` | **the title's own command list**, one host list each | the bulk |
| `crate::list`'s `cut` / `end_at_write` → `fresh_list` → `HostList::open` | a **part** of a title list cut at a wait for a memory value, or behind a bottom-of-pipe write a queue may wait for | ~1 |
| `crate::host`'s `prelude` → `open_side(LEASE_PRELUDE)` | the **fills a submission does on the card**, ahead of a list's draws | 0.0 |
| `crate::host`'s `record_behind` → `open_side(LEASE_BEHIND)` | the **list behind a submission**: copies back into the textures and readback objects the title reads | ≤ 1 a submission |
| `crate::host`'s `small_list` | a **list of ours sent ahead**: readback objects' bytes up, a title list's waits recorded again | ~0 |
| `crate::host`'s `copy_list` | a **copy-queue list**, one a send | 8.0–8.4 |
| `crate::host`'s `make_list(open)` → `allocators::create`, and `HostList::reset` → `open_side(LEASE_LIST)` (the present's copy and the pass recorder, every present and batch) | a host **list made open** (the layer's own: the present's copy, the pass recorder's list, `crate::rt`, a capture, a probe, a title list's creation, and a part of a cut list with no idle one to take) | ~1 a frame in world (the present's copy); a burst at a load screen |

Two things follow. First, the layer does **not** multiply the title's lists: the title's `ExecuteCommandLists`
grouping is not a factor at all, because the host lists are cut at record time and sent as one
`ExecuteCommandLists` per submission (`host.rs`'s `submit` → `send_groups` → `cardcalls::execute`: 23.2
calls for 247.9 lists in the run below). Second, the only place a title list becomes more than one host
list is `cut`/`end_at_write`, and it is ~1 a frame.

## 3. The split, per frame, in the runs' own figures

`play-1212h` (release, `LARP_CARD_TIMES`, 2026-12-12T04:38:29.161, frame 251369, in world):

```
cardcalls: allocators::open 247.9 calls 1.46 ms, list.Reset (inside an open) 247.9 calls 0.99 ms,
           list.Close 247.9 calls 1.56 ms, ExecuteCommandLists 23.2 calls 0.38 ms
allocators: 247.9 opens, 1.4 onto one whose lists had all landed, 12.0 onto one taken for the open,
           234.5 onto one whose lists may still be on the card; 81 alive; the longest open onto one
           whose lists may still be on the card 0.4 ms, on the direct allocator 0xfedb56c0 with 6 of
           its lists out
host:      the copy queue per frame: … 8.4 lists, 8.4 fence signals
```

`stutter-s3-diag` (diagnostics, 2026-12-11T00:55:50.715974 — the day before, the same shape):

```
allocators a frame: 12.0 recorded into, 226.5 lists opened on them (18.8 an allocator), 12.0 reset;
                    34 alive, 15 of them reset and free; host lists not sent as they held nothing 1.0;
                    host lists skipped as untouched (no work or barriers) 38.2
copy queue: … 8.0 lists
copystat:  0 host lists made; 1 parts of held submissions ran alone that the next part could have run with
```

(The lines' timestamps and module prefixes are dropped and one clause shortened to `…`; no figure is
changed.)

So, per frame:

| class | a frame | from |
|---|---|---|
| the title's own lists, recording work | **~179** (79 %) | opens − everything below and the row after |
| the title's own lists, recording nothing | 38.2 (17 %) | allocators' `host lists skipped as untouched` |
| copy-queue lists | 8.0–8.4 (3.5–3.7 %) | the copy queue's own line |
| a part of a cut list | ~1 | copystat's parts; `cut`'s and `end_at_write`'s counters |
| the present's copy (a list made open) | ~1 | `present`'s `copy.reset(Opened::Made)`, once a present |
| prelude, list behind, ours ahead | 0.0 / ≤1 / ~0 | the fills' line, the code's gating, `small_send`'s `readback 0.00 ms` |

So: **the title's own command lists are 95–96 % of the opens a frame** (~79 % of them recording work and 17 %
recording nothing), and **95 % of the opens that record work** are the title's (179.3 of 188.3 in the
diagnostics second). The figure the lane started from (230) is one second of one run: the same build reads
177.6, 232.0 and 247.9 opens a frame in three consecutive seconds of the same area. The demand moves with
what is on screen; it is not a constant to halve.

(The docs commit's message says "79 % of the opens that record work"; the right reading of the same two
figures is 79 % of *all* opens and 95 % of those that record work — the record above is the authority, and
the message is left as committed rather than rewritten.)

Two more figures the merge has to be judged against:

* **a list costs 12.2 µs of the submitting thread** (open 1.46 + close 1.56 ms a frame over 247.9 lists;
  the reset's 0.99 ms is inside the open's).
* **a call costs 16 µs** (0.38 ms over 23.2 calls). The calls are *already* merged — 10.7 lists in each,
  16.2 in each of the direct queue's — so vkd3d's `ExecuteCommandLists` cost per list is not where the
  demand's price is. It is in the per-list open and close.

## 4. Why a merge is not available

D3D12 has no operation that concatenates two recorded command lists. A command list is a closed recording;
`ExecuteCommandLists` runs it, and nothing can copy its commands into another list. A bundle is not an
answer either: bundles are recorded through a separate interface, cannot nest, and cannot carry most of
what these lists carry (barriers, and the layer's own copies).

So fewer host lists means **recording several title lists into one host list**, and that needs the
grouping before the recording:

* the title resets and records its lists on its own threads, in its own order, and tells the layer the
  grouping only later, at `ExecuteCommandLists`;
* a host list recorded for two title lists runs both whenever *either* is submitted — the layer would have
  to guess, and a wrong guess runs commands the title did not submit yet;
* the two lists may be recorded on two threads, and a host list records on one at a time.

What a merged list would have to keep, and why each is not free:

| book | what it does today | what a merge would have to do |
|---|---|---|
| **barriers and resource states** | `layouts_submitted` per list, in submission order; `cut`/`end_at_write` end a host list so a waiter goes behind what was recorded **before** the write and nothing after it | the cut points are exactly what a merge removes: a waiter would go behind commands the console ran *after* the value was stored |
| **fence and landing** | `keep_small` / `keep_copy` record the submission number **per list**; `recycle` resets each host list when that submission landed (`host.rs`) | one list for several title lists is one entry for the union: the late list's commands keep the early list's memory alive, and the lease is held for the union |
| **the allocator lease** | a lease is given back by the landing of *that list's* flight, and `leases == 0` is what lets a pool be reset and reused | a merged list holds one allocator for the longest of its lists — the demand's cost moved into the supply, which is the other lane's problem |
| **the submission's own fence** | one `Signal` behind the submission; `send_groups` adds a signal behind each list that ends at a bottom-of-pipe write a queue waits for | merging removes those marks, and a value wait would go behind the whole flight instead of the write |
| **vkd3d's `ExecuteCommandLists`** | 23.2 calls a frame, 16 µs each | already merged; merging harder saves 0.38 ms a frame at most |

**The obstacle is the first row.** A merged list cannot preserve the cut points, and the cut points are
where the title's cross-queue ordering lives: `queue.rs`'s own header records what happened when lists
were held whole (2.4–2.9 s from the last submission to the present, every frame).

## 5. What would have to be true for a merge to be sound

`ExecuteCommandLists` groups the title's lists, and the layer sees the grouping only at that call. A merge
would be sound if the title always recorded a run of its lists on one thread, in the order it later
submitted them, with nothing submitted in between — then a *recording buffer* per thread could append them
into one host list and close it at the submission. That is measurable, and it is the experiment that would
change the verdict (§8).

It is also a different layer: the layer's deferred steps (`run_deferred`, the fills, the copies) are
**replayed at submission**, before the list it belongs to is closed and sent — onto lists the layer makes
then (a prelude, a list behind, a copy-queue run, a card-copy pair) or on the CPU into a mapping, never into
the title's own closed host list. A recording buffer would have to re-target all of that, and
`HostList.list` is a crate-visible field reached from 115 `.list.` matches in 13 modules — 103 of them on
`HostList.list`, 86 of those calls that record and 14 casts and reads (`tests.rs` excluded; 119 `.list.`
matches in `larp-gpu`, 123 across the crates, casts and reads included).

## 6. The two mechanisms that were real, and what each is worth

**(a) Do not open a list that records nothing — real, material, and deferred for audit risk.** 38.2 of
226.5 opens a frame (`16.9 %`) are for title lists that record no draw, dispatch, copy, clear, texture
state, barrier or bottom-of-pipe write: the layer opens the list at the title's `Reset`, the title records
nothing, and the submission skips it (`skippable_after_steps`). Each of those opens is a command buffer
taken from a pool whose command stream the card may still be reading, and it is demand the layer chose.

*What it is worth:* at 12.2 µs a list, `0.47 ms` of the submitting thread a frame; and — the figure that
matters for the stall — **17 % fewer opens**, i.e. 17 % fewer resets that can land on a pool the card is
still reading, and so 17 % fewer chances at the 1.2 s one.

*The proof is the compiler's, not an audit's.* `HostList.list` is a single field (`host.rs:3469`); making it
private turns every place that names it into a compile error, so no site can be missed. The reason it is not
done here is the other half of that field: an accessor that opens on **any** access would also open on
**inspect-only** uses — the casts to `list7`/`list4`, the `as_raw` a name is made from (`list.rs`'s
`host_parts`, `rt.rs`), every read for a diagnostic — so the accessor has to be split into `record(…)` and
`inspect(…)` and the classification of 115 sites in 13 modules has to be got right before the
field can go private. That is breadth and audit risk with a good failure mode (a compile error), not an
impossibility; it is deferred, and it is the first follow-up in §8. The split built in §7 is how its size is
read in a run before and after: the difference in `of the opens: a title list`.

**(b) Give an untouched list's lease back at the submission that skips it.** Provable (a list with nothing
recorded puts nothing on the card, so its allocator holds nothing of it) and cheap — but **not material**.
The 38.2 untouched opens are `stutter-s3-diag`'s, in a second whose 226.5 opens were spread over the 12
allocators that recorded it (18.8 opens each): returning those leases is ~3.2 a pool, and a pool is only
offered as "landed" at `leases == 0`. The per-pool `out` count a reader needs is the one the line already
prints for its longest share — `the longest open onto one whose lists may still be on the card 0.4 ms, on
the direct allocator 0xfedb56c0 with 6 of its lists out` (§3), which is that allocator's instant and not the
frame's; `~19 out a pool` is this record's **inference** from 226.5 opens over 12 allocators, and it is the
number to check in a run rather than to trust — a run whose `onto one whose lists had all landed` stays at
~1 while `made` stays 0 after this mechanism would settle it. On the figures there are, the sharing rate
(234.5 of 247.9) would not move, and the sharing rate is what the stall is.

## 7. The instrument, and the reading that proves or voids the split

With `LARP_CARD_TIMES`, the allocators' line now carries the split. Its counts are bumped in `open_with`
beside `COUNTS[LISTS]`, so the parts and the line's own opens are the same opens by construction; the text
says so when they are not. A window of 7 frames of the recorded shape (1,735 opens, 247.9 a frame):

```
… (expected 0); of the opens: a title list 236.4, a part of a cut one 1.0, a prelude 0.0, the list behind
a submission 1.0, a list of ours sent ahead 0.0, a copy queue list 8.4, a list made 1.0 (each rounded:
they add to 247.8); 81 alive, …
```

Two clauses, and they are different findings:

* **`(its parts make N of the M opens)`** — the raw counts disagree. The choice of an allocator and the kind
  of list are two separate swaps, so a line that falls between them sees one and not the other: **a few
  counts across a second boundary are expected**, and a figure much larger than a few is a path that opens a
  list without saying what it is.
* **`(each rounded: they add to X.Y)`** — the counts agree and the printed figures do not add up, because
  each was rounded on its own (247.8 against 247.9 above). The note prints what they add to; a reader should
  never have to discover this.

**What a run must read**, in an in-world second of the same class as `play-1212h`'s: `of the opens: a title
list` is ~95 % of the opens, the copy queue's 8.0–8.4, a part ~1, `a list made` ~1 (the present's copy, once
a present), a prelude 0. **The falsifier: if a title list is not the bulk, the split above is wrong** and the
next lane starts from the new figure, not from this record.

**What the split cannot tell apart, and where that lives instead:** a title list that records nothing is
still opened at its `Reset` (`Opened::Title`), because at that moment nobody knows. Its count stays the
diagnostics build's `host lists skipped as untouched` (38.2 in `stutter-s3-diag`); the split's title figure
is *touched + untouched*. `Opened::Part` likewise covers only the parts that took an idle host list: a part
that finds the pool empty (or runs with `LARP_OPT_LIST_REUSE=0`, which never refills it) is made open and
lands in `Opened::Made`, so `Made` is the layer's own lists *and* those parts — which is why `a list made`
reads ~1 rather than 0.

**The names and the figures are one list:** the line is printed from a `LABELS` array typed to `OPENED`, one
label per kind in `Opened`'s order, zipped with that kind's figure — so a kind cannot be printed under
another's name or beside another's figure. Raising `OPENED` without a label is a compile error, and a kind
added without raising it is a panic at its first open (the index is bounds-checked); a `const` assertion
holds the enum's last discriminant to `OPENED - 1`.

**The kind is pinned by the code, not by the reader:** `open_side` carries two `debug_assert!`s — that the
side is one of `SIDES` (the length of the leases array, `HostList::leases`), and that the side and the kind
agree: `LEASE_LIST` takes a title list, a part of one **or a list made open** (the present's copy is reset as
`Opened::Made` on every present, and so is the pass recorder's, so `Made` is legal there), `LEASE_PRELUDE` a
prelude, `LEASE_BEHIND` the list behind. A wrong kind trips the Wine gate's debug build rather than reading
plausibly in a release line.

## 8. What a later lane should do, in order

**1. The lazy open (§6(a)) — first, and the only one of these with a measured yield.** 16.9 % of a frame's
opens go to lists that record nothing. The work is: make `HostList.list` private; split the accessor into
`record(…)` (opens if needed) and `inspect(…)` (never opens); convert the 115 sites in 13 modules, letting
the compiler name every one; then delete the open from `HostList::reset` and open at the first record. The
gate is the compiler plus the Wine tests, and the run reads the change as `of the opens: a title list`
falling by ~38 while `copy queue list` and the rest hold. Nothing in this lane blocks it: the split's kinds
and the `debug_assert!` in `open_side` are what will keep it honest.

**2. The recording buffer — the experiment that would change the merge verdict.** Instrument `Reset`,
`Close` and `ExecuteCommandLists` and count, per `ExecuteCommandLists` call: how many of its lists were
recorded by one thread, consecutively, with no other list's reset between them, and in that order. If nearly
every call is such a run — the title records a batch and submits it — a per-thread recording buffer becomes
sound for that majority, with the exceptions (early submissions, interleaved threads) taking a host list of
their own and staying as they are today.

Its cost, honestly: the recording buffer is a re-target of the deferred steps (§5), a fallback path for
every list that does not fit the pattern, and a new cut rule for the waits inside it. It is a design of its
own, not a lane's afternoon, and it should not start before the count says the majority exists.

## 9. What could not be verified

1. **That the crate compiles.** This lane may not run cargo. The changed files were read line by line;
   the places I would look first if `cargo check` fails are the two `create`/`open` signatures (three
   params now) and `crate::allocators::Opened` reached from `list.rs` and `passrec.rs`.
2. **That the tests pass.** They are pure — `split()` over synthetic counts, four of them now (the split's
   text and figures, the count disagreement, the rounding clause, and every kind named) — and their expected
   text was read against the format string by hand, but they have never been run. The rounding one is the
   one I would look at first: it depends on the exact tenths `{:.1}` prints for `100/3`, `1/3` and `103/3`.
3. **That the `debug_assert!`s in `open_side` hold for every path.** They are written from the three sides'
   callers (a title's reset, a cut part and a list made open — the present's copy and the pass recorder's —
   on `LEASE_LIST`; a prelude; the list behind), and the first version of them was **wrong**: it refused
   `Opened::Made` on `LEASE_LIST` and would have aborted every debug run at the first present. No Wine test
   presents, so the gate would not have caught it; a dev launch would. They have not run.
4. **The split's own figures in a release run.** The numbers in §7's example are the diag run's and the
   release run's added up; the instrument has not produced a line yet.
5. **Whether the title's untouched lists can be counted at `Reset`** (mechanism (a)): nothing in the tree
   says what the title will record, and a probe would have to be inside the record path itself.
6. **The one figure this lane still infers:** the number of the title's lists per `ExecuteCommandLists`
   call (16.2 on the direct queue) is opens divided by calls, not a counted figure. The counts the title
   makes are `10.0 submissions` a frame in `stutter-s3-diag`; the rest of the arithmetic follows from the
   two.

## 10. Gates

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | not run — the orchestrator's |
| the same with `--features diagnostics` | not run — the orchestrator's |
| the Wine test gate (`larp-gpu`) | not run — the orchestrator's |
| `python3 -I tests/test_docs_repo_paths.py` | **OK** — 3 tests, run in the worktree with this record present |
| `python3 -I tests/test_docs_links.py` | **OK** — 7 tests |
| `python3 -I scripts/check_no_game_data.py` | **exit 0** (no output) |

No game data in this record: the figures quoted are the layer's own counters and the run names, nothing
the title produced.

## 11. The verifier's findings, and what changed

A fresh-context verifier read the diff and this record and returned **pass with notes**. The verdict on the
merge holds (each title list is reset, recorded and closed on a host list of its own; nothing defers title
recording; the 96 % attribution is right; no missed merge mechanism). One finding was a false claim in the
reasoning and is corrected above:

| finding | what changed |
|---|---|
| **MAJOR** — §6(a) refused the lazy open with "no choke point … one missed site records into a closed list", which is not true: `HostList.list` is one field, and privatising it makes every unconverted site a compile error. The real obstacle is the record-vs-inspect split (an accessor that opens on any access also opens on casts and `as_raw`), audited across 115 sites in 13 modules — breadth, not impossibility. It is also the only refused mechanism that moves this lane's metric. | §6(a) rewritten: the proof is the compiler's, the obstacle is the audit, the yield is stated (16.9 %, ~0.47 ms a frame, ~17 % fewer chances at the reset), and the work is the first follow-up in §8 — **deferred, not refused**. The "one missed site" sentence is gone. |
| **MINOR** — `fresh_list`'s `None` arm makes the list through `new_list()` → `create(…, Opened::Made)`, so with `LARP_OPT_LIST_REUSE=0` (or an empty pool) every part is `Made`, and the comment saying `Part` is the only place a title list becomes more than one host list was false. | `list.rs`'s comment now says the `None` arm lands in `Made`; §7 says `Part` covers only the parts that took an idle list, so `Made` above 0 in world is not only the layer's own lists. |
| **MINOR** — §6(b) mixed two runs (38.2 untouched from `stutter-s3-diag`, 81 alive from the release run) and used a per-allocator figure no quoted line contains. | §6(b) restated on one second: 12 allocators, 18.8 opens each, ~3.2 leases returned a pool; the "~19 out a pool" is marked **inferred**, the line's "with N of its lists out" is named as the figure that settles it, and an observation that would settle it is written down. |
| **MINOR** — the split's parts round independently and need not add up to the whole while the disagreement clause compares raw counts. | `split()` now prints `(each rounded: they add to X.Y)` when the printed tenths do not add up, with a test for it; §7 says which clause means what, and that a few counts across a second boundary are expected because the choice and the kind are two separate swaps. |
| **MINOR** — nothing pinned site→kind. | `open_side` carries a `debug_assert!` that the side and the kind agree (trips the Wine gate's debug build); the test's names are one `NAMES` const whose length is checked against `OPENED`. |
| **MINOR** — §5 said the deferred steps are recorded "into a list that is already closed for recording"; it is the opposite. | §5 rewritten: they are replayed at submission, before the list is closed and sent, onto lists the layer makes then (or on the CPU), never into the title's closed host list. |
| **MINOR** — the site counts flattered the argument (`92 occurrences, five modules`). | §2's `Made` row and §5/§6(a) now carry 115 recording sites in 13 modules — 99 of them calls that
record, the rest casts and reads (`tests.rs` excluded; 119 `.list.` matches in `larp-gpu`, 123 across the crates), and the `Made` row names a title list's creation and the pass recorder's list. |

Nothing in the diff was reverted; nothing new was implemented beyond the rounding clause, its test, the
`NAMES` const and the `debug_assert!`.

### Round 2 — the delta verifier

The delta verifier read that round and returned **return**: one blocking defect in exactly what round 2
added, and five minors. All are fixed in the commits that carry this section.

| finding | what changed |
|---|---|
| **BLOCKING** — the `debug_assert!` in `open_side` accepted only `Title`/`Part` on `LEASE_LIST`, but `Opened::Made` is legitimate there: every host list made open carries its lease at index 0, and the present's copy is reset as `Opened::Made` on **every present** (as is the pass recorder's). With `debug_assertions` on and no profile turning them off, a dev build would have aborted at the first present — and the Wine unit gate would not catch it, because no test presents. | `LEASE_LIST` now takes `Title`, `Part` **and `Made`**, with the reason in the code and in §7/§9. The rest of the kind list is unchanged. |
| **MINOR** — the third arm was `_ => matches!(opened, Behind)`, so a fourth side would have been asserted against `Behind` by accident. | The arm is named `LEASE_BEHIND` and `_ => false`; a `SIDES` const is the leases array's length (`HostList::leases: [Option<Lease>; SIDES]`) with `debug_assert!(side < SIDES)` in front of it, so a fourth side cannot be added to one and not the other. |
| **MINOR** — "111 recording sites in 13 modules" was not reproducible and was neither the total nor the recording subset. | 115 sites in 13 modules (`tests.rs` excluded), **99 of them recording calls**; 119 `.list.` matches in `larp-gpu`, 123 across the crates. Used in §6(a) and in §8's task size. |
| **MINOR** — `38.1` against the quoted line's `38.2`: only 38.2/226.5 = 16.9 % matches the line. | `38.2` and `16.9 %` throughout (and `~17 % fewer chances`, which is what 16.9 rounds to in that sentence). |
| **MINOR** — `NAMES` was a check, not the single list: the labels and the seven `figures[…]` arguments were still the `format!` literal, so a new kind could be paired with the wrong figure. | `LABELS: [&str; OPENED]` is now what the line prints from — labels and figures zipped in `Opened`'s order — so the pairing cannot be wrong; `OPENED` raised without a label is a compile error, and a `const` assertion holds the enum's last discriminant to `OPENED - 1`. The length check left `mod tests`; the test now asserts each label is printed *beside its own figure*. |
| **MINOR** — §6(b)'s "10 of its lists out" came from a line the record never quoted. | §3 now quotes the fragment (`… 0.4 ms, on the direct allocator 0xfedb56c0 with 6 of its lists out`), and §6(b) cites that fragment — noting it is that allocator's instant, not the frame's — with `~19 out a pool` marked as the inference it is. |

Round 2 also caught a figure the record had wrong for a different reason: the present's copy is a list made
open **once a present**, so `a list made` is ~1 a frame, not 0. §2's row, §3's table (a row of its own) and
§7's example and reading are corrected, and the illustrative line now uses a 7-frame window whose figures
really do print that way (1,735 opens, 247.9 a frame, 236.4 + 1.0 + 0.0 + 1.0 + 0.0 + 8.4 + 1.0 and the
rounding note they earn).
