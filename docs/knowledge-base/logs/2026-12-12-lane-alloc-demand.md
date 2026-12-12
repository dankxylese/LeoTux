# Lane alloc-demand (2026-12-12): the 230 lists are the title's own, and a closed list cannot be merged

Lane `lane/alloc-demand`, worktree `worktrees/alloc-demand`, from master `2f7cdcb7`. The question the
lane was given: serve the same draws, barriers and writes in materially fewer host command lists, and if
that cannot be done, say so with evidence rather than build something speculative.

**Verdict: it cannot be done in this tree, and the reason is a rule of the API, not a gap in the layer.**
A frame's ~230 opens are ~95 % the title's own command lists, one host list each; a closed D3D12 command
list cannot be concatenated with another, and the layer cannot know at recording time which of the
title's lists a later `ExecuteCommandLists` will group — so the only way to fewer host lists is to record
several title lists into one, which needs the grouping *before* the recording. The two mechanisms that
were real were priced and are not material (§6). The one thing this lane did build is the instrument that
makes the split a measurement instead of arithmetic (§7), because the split is what decides the next
lane and no release line could show it.

---

## 1. The commits

| commit | what |
|---|---|
| `b7ec93b9` | **test(gpu/submit)**: the three RED tests for the split, alone. Does not compile. |
| `75a02bbc` | **feat(gpu/submit)**: `Opened` + the counters + `split()` + the line; every place that opens a list now says which kind it is. |
| `05ce646e` + its follow-up | **docs(knowledge-base)**: this record (the follow-up corrects the split's arithmetic and the logged lines it quotes; this tree does not rewrite a commit). |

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
| `crate::host`'s `make_list(open)` → `allocators::create` | a host **list made open** (the layer's own: `crate::rt`, a capture, a probe, the present's copy) | 0.0 |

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
           234.5 onto one whose lists may still be on the card; 81 alive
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
| the title's own lists, recording work | **~180** (79 %) | opens − everything below and the row after |
| the title's own lists, recording nothing | 38.1 (17 %) | allocators' `host lists skipped as untouched` |
| copy-queue lists | 8.0–8.4 (3.5 %) | the copy queue's own line |
| a part of a cut list | ~1 | copystat's parts; `cut`'s and `end_at_write`'s counters |
| prelude, list behind, ours ahead, made | 0.0 / ≤1 / ~0 / 0.0 | the fills' line, the code's gating, `small_send`'s `readback 0.00 ms` |

So: **the title's own command lists are 96 % of the opens a frame** (79 % of them recording work and 17 %
recording nothing), and **95 % of the opens that record work** are the title's (179.3 of 188.3). The
figures the lane started from (230) is one second of one run: the same build reads 177.6, 232.0 and 247.9
opens a frame in three consecutive seconds of the same area. The demand moves with what is on screen; it
is not a constant to halve.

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
recorded **at submission**, into a list that is already closed for recording, which is why a host list is
kept open from its reset to its submission. A recording buffer would have to re-target all of it, and
`HostList::list` is a crate-visible field recorded directly from five modules — 92 occurrences of `.list.`
in the tree, most of them recording — so there is no single place a lazy open could be made.

## 6. The two mechanisms that were real, and why neither is material

**(a) Do not open a list that records nothing.** 38.1 of 226.5 opens a frame (`16.8 %`) are for title
lists that record no draw, dispatch, copy, clear, texture state, barrier or bottom-of-pipe write: the
layer opens the list at the title's `Reset`, the title records nothing, and the submission skips it
(`skippable_after_steps`). Those opens are pure demand, and each one is a command buffer taken from a pool
whose command stream the card may still be reading.

*Why it is not done here:* D3D12 requires `Reset` before the first command, so the open has to happen at
the first record, and the record path has no choke point — `HostList.list` is recorded directly from five
modules, 92 places name it. One missed site records into a closed list. That is not a change this lane can
prove equivalent without a compiler and a run, and "a merge that cannot be proven equivalent must not
happen". The instrument in §7 is what a later lane needs to size it in one run.

**(b) Give an untouched list's lease back at the submission that skips it.** Provable (a list with nothing
recorded puts nothing on the card, so its allocator holds nothing of it) and cheap — but **not material**:
the pools hold ~10 lists out each in the run above, so returning 38 leases spread over 81 allocators moves
none of them to `leases == 0`, which is the figure `choose` needs to prefer a landed pool. The sharing
rate — 234.5 of 247.9 — would not move, and the stall this lane is about is the sharing rate.

## 7. The instrument, and the reading that proves or voids the split

With `LARP_CARD_TIMES`, the allocators' line now carries the split, and it sums to the line's own opens by
construction (the counter is bumped in `open_with` beside `COUNTS[LISTS]`; `split()` says so when they
disagree):

```
… (expected 0); of the opens: a title list 237.4, a part of a cut one 1.0, a prelude 0.0, the list behind
a submission 1.0, a list of ours sent ahead 0.0, a copy queue list 8.4, a list made 0.0; 81 alive, …
```

**What a run must read**, in an in-world second of the same class as `play-1212h`'s: `of the opens: a title
list` is ~95 % of the opens, the copy queue's 8.0–8.4, a part ~1, a prelude 0, and nothing made. **The
falsifier: if a title list is not the bulk, the split above is wrong** and the next lane starts from the
new figure, not from this record.

**What the split cannot tell apart, and where that lives instead:** a title list that records nothing is
still opened at its `Reset` (`Opened::Title`), because at that moment nobody knows. Its count stays the
diagnostics build's `host lists skipped as untouched` (38.1 in `stutter-s3-diag`); the split's title figure
is *touched + untouched*.

## 8. The experiment that would change the verdict

Instrument `Reset`, `Close` and `ExecuteCommandLists` and count, per `ExecuteCommandLists` call: how many
of its lists were recorded by one thread, consecutively, with no other list's reset between them, and in
that order. If nearly every call is such a run — the title records a batch and submits it — a per-thread
recording buffer becomes sound for that majority, with the exceptions (early submissions, interleaved
threads) taking a host list of their own and staying as they are today.

Its cost, honestly: the recording buffer is a re-target of the deferred steps (§5), a fallback path for
every list that does not fit the pattern, and a new cut rule for the waits inside it. It is a design of its
own, not a lane's afternoon, and it should not start before the count says the majority exists.

## 9. What could not be verified

1. **That the crate compiles.** This lane may not run cargo. The changed files were read line by line;
   the places I would look first if `cargo check` fails are the two `create`/`open` signatures (three
   params now) and `crate::allocators::Opened` reached from `list.rs` and `passrec.rs`.
2. **That the three tests pass.** They are pure — `split()` over synthetic counts — and their expected
   text was read against the format string by hand, but they have never been run.
3. **The split's own figures in a release run.** The numbers in §7's example are the diag run's and the
   release run's added up; the instrument has not produced a line yet.
4. **Whether the title's untouched lists can be counted at `Reset`** (mechanism (a)): nothing in the tree
   says what the title will record, and a probe would have to be inside the record path itself.
5. **The one figure this lane still infers:** the number of the title's lists per `ExecuteCommandLists`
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
