# Lane alloc-supply — the supply is the lists in flight

Branch `lane/alloc-supply`, worktree `worktrees/alloc-supply`, from master `2f7cdcb7`. Brief:
`run-dirs/fleet/queue-2026-12-12-alloc-supply.md` — the other half of the 1.2 s question, built beside
`lane/alloc-demand` and not coordinated with it.

The target is `alloc-fix-1`'s own line (`run-dirs/leotux-645cc19/play-1212h.stdout`, `LARP_CARD_TIMES=1`):

```
230.1 opens a frame, 0.53 onto one whose lists had all landed, 11.9 onto one taken for the open
(11.83 of those past the caps, every one of the thread's recording), 218.0 onto one whose lists may
still be on the card (expected 0)
```

218 of 230 opens a frame handed a list's `Reset` a pool whose command stream may still have been on
the card. The lane's job: make that zero in the steady state by sizing the supply to the measured
demand, and keep the ceiling fail-closed, counted and named where it is genuinely spent.

Nothing was built, nothing was run, no game was launched, and no cargo was invoked. `TODO.md`, the
work register and `run-performance-tracker.md` are untouched; nothing merged, pushed or rewritten.

## Commits

| commit | what |
|---|---|
| `d910e289` | `test(gpu/allocators)`: the ceiling's arithmetic, the kept-stock-first order, `Home::has` |
| `e9961ad8` | `feat(gpu/allocators)`: the ceiling is the lists in flight, and an open is served from the kept stock |
| `c3650a9d` | `fix(gpu/allocators)`: the ceiling on the busiest second the run measured, not a sampled one (256/768 → 300/900) |
| this file's commits | `docs(knowledge-base)`: the record (it cannot name itself), and the three-frame detail it first left unsaid |

## Measured RED

Predicted in the test commit, before either production commit; at `d910e289` the test module does not
compile against the tree, and that is the failing state it names:

```
error[E0432]: unresolved imports `super::FRAMES_IN_FLIGHT`, `super::LISTS_A_FRAME`
error[E0599]: no variant or associated item named `Kept` found for enum `Choice`
error[E0061]: this function takes 2 arguments but 3 arguments were supplied   // choose(stock, set, room)
error[E0608]: cannot index into a value of type `u64`                          // MOST_ALIVE[DIRECT]
error[E0599]: no method named `has` found for struct `Home` in the current scope
```

**Not measured**: this lane may not run cargo (AGENTS.md, and a game unit may be live). The errors
above are the compiler's predicted ones, not an observed `cargo check`; the orchestrator's gate is
where they become observed. What *was* checked here: the file parses (`rustfmt --check`, which is a
parser, not a build — it reports formatting diffs only, and master's version of the file has the same
kind of diffs), and every figure below is read from the run's own log rather than quoted.

## What an open does now, in one paragraph

An open takes, in order: (1) one of the thread's own allocators that has landed — the *kept stock* in
its `Home`, which is one relaxed atomic load (`Home::has`, `:193`) and no read of the thread's set at
all, because an allocator is in a home exactly when every list of it has landed and it was reset
there; (2) else a member of the thread's set whose lists have all landed, reset on the spot; (3) else
one more allocator — a home one or a new one — while the per-kind ceiling leaves room
(`MOST_ALIVE`, `:161`); (4) else the member with the fewest lists out (`Where::Shared`, counted,
named and timed); (5) else, when every member of the set is recording, one made whatever the ceiling
says (`Where::Forced`, counted apart). The order is `choose` (`:728`), the carrying out is `settle`
(`:833`), the last resort is `share` (`:895`) and `force` (`:927`).

## The arithmetic

### The ceiling

**One allocator a list in flight.** A pool cannot be reset while anything recorded from it may still
be on the card — that is the `Lease`, given back by the landing and by nothing else — and a pool that
is not reset hands the next list's `Reset` an empty `recycled` set, which is the driver allocation
the 1,236 ms waited in (the previous lane's record, §0). So a pool serves one list and sits out the
frames that list is in flight. The supply a frame needs is *its lists × the frames in flight*.

Both figures are measured, and the measurement is in the run's own log rather than in the brief:

| figure | value | where |
|---|---|---|
| lists opened a frame, mean | **230.1** | `play-1212h`, 7,623 one-second windows |
| … median / 99th percentile / max | 230.6 / 286.0 / **297.9** | same |
| windows over 250 a frame | 1,390 | same |
| windows over 300 a frame | **0** | same |
| frames between an opening and its landing | **2–3** | brief and the 2026-12-12 record |

So `LISTS_A_FRAME` is 300 (`:134`) — the demand no second of a two-hour run exceeded, not the
average one — and `FRAMES_IN_FLIGHT` is 3 (`:139`), the far end of 2–3. `MOST_ALIVE` is therefore
**900 direct** and **112 copy** (`:161`), the copy queue's being a tenth: the title's copy lists are a
tenth of its direct ones (`crate::copyback`), and a copy list cannot use a direct allocator, so one
allowance shared by both kinds is a ceiling a full copy queue can spend — which is what the run shows
(81 alive over a shared cap of 64, and never able to grow again).

One detail of the "3" that a reviewer will ask about, and it is in the code rather than the brief: a
pool claimed in one frame is out of reach until its list has landed **and** a frame boundary has
cleared its `taken` (`claim_landed`, `:981`; `Taken::let_go`) — so it is back for the frame after the
one its list lands in, not the same frame. That is the three frames counted, and it is why the
ceiling is the frame's lists times three rather than times the two-to-three of the flight itself.

`const _: () = assert!(MOST_ALIVE[DIRECT] >= 298 × FRAMES_IN_FLIGHT)` (`:171`) is a compile-time
refusal to lower the ceiling under the measured demand: a run is too expensive to be the first reader
of an arithmetic error.

The ceiling is also *exact* now. `reserve_alive` (`:1185`) is a compare-and-swap that takes the count
before the allocator exists and gives it back if the driver refuses (`release_alive`, `:1213`), so
`alive` in the line is a bound. The old check was `alive() < 64` on a load, and the run read **81**
alive — seventeen allocators past a cap of 64 that no open could ever grow back under, because free
allocators counted against it and nothing could be grown to use them.

### The memory

An allocator is a vkd3d `ID3D12CommandAllocator`: a `VkCommandPool` plus the command buffers recorded
into it. vkd3d refills a pool's `recycled` set only at the allocator's `Reset`
(`command.c:2506-2546`), so a pool holds the buffers of the lists opened since its last reset.

* **The buffers do not rise.** In the run being replaced, 12 allocators took 230 opens a frame
  (≈19 opens a pool, ~14–20 buffers a pool, ~250–400 buffers live at any time in the twelve; up to
  ~1,400 counting the peak). At one list a pool, 690–900 pools hold ~1 buffer each: the same order of
  buffers, redistributed — and each one is now *reset* before it is reused rather than carried.
* **The pool objects do.** 900 `VkCommandPool`s instead of 74. That is the new cost and it is the one
  this layer cannot price: `crate::made::at(…, 0)` charges a pool nothing, so nothing in `cardmem`
  attributes it. An estimate, flagged as an estimate: RADV allocates command space per pool in
  chunks of tens of KiB; at 64 KiB a pool, 900 pools is **≈56 MiB**, against a mip store the same run
  held at 1,016 of 1,024 MiB and 144 MB/frame of fed-heap copies. The count is what the ceiling
  bounds; the bytes are for `cardmem` to confirm in the next run.
* **It is a bound, not a reservation.** Allocators are made as the working set reaches them — ~690 in
  an ordinary second, 900 only in a second as busy as the busiest the run measured — and then kept
  in the threads' homes. So the memory spent is the lists actually in flight, not the ceiling.

## Why the per-thread cap went

`MOST_HELD` was 8 direct / 4 copy per thread. A supply sized to the demand must not have a smaller
count beneath it, and the record says why in its own figures: in `play-1212g`, while the whole
process opened **9.0 lists a frame**, "a thread's set the most" read **8** — one thread reaches the
per-thread cap at nine opens a frame, i.e. one thread records nearly every list of a frame. Any
per-thread figure below the whole supply is therefore the share path again, at a different altitude.
It is deleted; `HW_SET` stays in the line as the figure that would say a thread is hoarding the
supply, and the ceiling is the only count left.

## The open path's cost

Steady state, an open is: `Home::has` (a relaxed load), `Home::pop` (the thread's own home mutex, a
`Vec::pop`), `claim_landed` (the allocator's own state mutex — no other thread has it while its
lists are landed), `keep` (a `Vec::push` and a `fetch_max`). No survey, no allocation, no scan.

That fast path is what makes a 900-allocator supply affordable: the set a thread holds can be a frame's
worth of allocators (230), and surveying it per open — one lock a member — is O(set) a call, i.e. ~26k
locks a frame. The survey (`:753`) now runs only in warm-up, on a shortage, and on the share path.

Two locks are taken a steady-state open, and the only contention possible on either is the home's: a
*landing* thread pushes into a home while the recording thread pops from it. Both critical sections
are a `Vec` push/pop; there is no nesting (the home lock is released before the allocator's state
lock is taken, and the state lock is released before a landing pushes), so no lock order exists to
invert. Nothing is allocated on the path, nothing sleeps, spins or parks, and no wait on the card is
introduced: the one wait is still the share path, and it is still counted, named and timed.

## The line, and how its wording changed

Neither line below is an observed run: they are the shape the next run's log will have, with the
figures this lane cannot supply left as `<…>` and the two ceiling constants written out because they
are compile-time.

`log` (the per-five-second `debug` line, every build):

```
… <N>+<M> alive of the ceiling's 900+112, <free> of them reset and free; …
```

`line` (the `LARP_CARD_TIMES` line):

```
… <opens> opens, <landed> onto one whose lists had all landed, <grown> onto one taken for the open
(<forced> of those past the ceiling, every one of the thread's recording), <shared> onto one whose
lists may still be on the card (expected 0); …; <N>+<M> alive of the ceiling's 900+112, the most
<most>; a thread's set the most <set>; the longest open onto one whose lists may still be on the
card <longest>; <all> of them so far
```

Three figures change shape and a reader of the previous lane's record must expect it:

* `past the caps` reads **`past the ceiling`** (one count now, not two).
* `N alive` reads **`N+M alive of the ceiling's A+B`**, per kind, because the ceiling is per kind — so
  the previous record's `N alive, the most N` is not the text of the next run.
* `{:.1} an allocator` in the older line will read **~1.0**: one allocator takes one list a frame now,
  so "recorded into" ≈ "lists opened", and `reset` rises toward the opens a frame (12 → ~230, the
  trade the previous lane priced).

## Gates

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | **not run — orchestrator's** |
| the same with `--features diagnostics` | **not run — orchestrator's** |
| the Wine test gate (`larp-gpu`) | **not run — orchestrator's** |
| `rustfmt --check` on the file (a parser, not a build) | parses; formatting diffs only, as at master |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `python3 -I tests/test_docs_repo_paths.py` | exit 0 (3 tests) |
| `python3 -I tests/test_docs_links.py` | exit 0 (7 tests) |
| the rest of `tests/test_*.py` (10 files) | all exit 0 |

The pure tests the brief asks for, and where each lives: the free-set ordering
(`a_kept_allocator_is_taken_before_anything_in_the_set`, plus `Home`'s LIFO order and `has` in
`home_keeps_allocators_affine_per_thread_and_tracks_free_count`); the ceiling's arithmetic per kind
(`the_supply_is_the_lists_in_flight`); the fallback when the ceiling is hit
(`at_the_cap_an_open_shares_the_allocator_with_the_fewest_lists_out`,
`an_allocator_a_list_is_recording_on_is_never_handed_to_another`); and that a pool is never reset
while a lease is out (`an_allocator_with_a_list_on_the_card_is_not_reset`). The ignored device test
(`a_list_open_while_another_is_out_takes_another_allocator_and_the_landed_one_comes_back`) still
holds under the new order: nothing has landed into a home in it, so its third open finds the member
whose lists landed in the set and resets it there.

## What a run reads

One release run, same save, `LARP_CARD_TIMES=1 LARP_STALL_S=1`, against `alloc-fix-1`'s row
(`play-1212h`):

1. **`218.0 onto one whose lists may still be on the card`** → **~0**, and "the longest open onto one
   whose lists may still be on the card" → **none**. This is the figure the lane exists to move.
2. **`made`** ≈ **900** in the first seconds (the working set being grown) and then **~0**: the brief's
   "`made` must not rise in the steady state". A `made` that keeps rising means the supply is being
   outgrown or a landing is not returning pools — the line's `let go` would then be short of `made`.
3. **`reset`** rises from ~12 to **~230 a frame** and **`alive`** from 81 to **~690–900**: both
   expected, both priced above.
4. **`cardcalls`: the longest `list.Reset (inside an open)`** — must fall from 1,236.3 ms under the
   10 ms bar, which is the previous lane's reading rule and still the outcome that matters. The
   allocator line's `0.0` is the mechanism; this is the stall.

**What would falsify the lane**: `may still be on the card` staying high while `alive` sits at the
ceiling. That says the demand is larger than measured — more lists a frame, or a landing later than
three frames — and the constant is wrong, not the policy. The record then says so and the next lane
re-derives `LISTS_A_FRAME`/`FRAMES_IN_FLIGHT` from the run's own line, which prints both figures it
would need. A second reading of the same shape: `past the ceiling` nonzero in the steady state with
`alive` at 900 means the *fourth* rule is being reached, i.e. no allocator of the thread's had landed
— which would point at the landing, not at the supply.

## Judgement calls

1. **The ceiling is sized on the busiest second, not the average.** 300 × 3 = 900 rather than
   230 × 3 = 690. Cost: the peak working set is kept (~210 more pools than the ordinary second
   needs), and the pools are made once and kept. Benefit: the 1,390 windows over 250 lists a frame do
   not share. The alternative — the mean with a margin — is written here because it is defensible
   (900 pools of memory is not free) and was rejected only because the share path is what costs
   seconds and the memory is what costs megabytes.
2. **The ceiling is per kind.** A shared allowance lets one kind's demand spend the other's, and the
   run shows it happening (81 alive over 64, all kinds together). The alternative — one total with a
   per-kind reservation — is more arithmetic for the same bound.
3. **`MOST_HELD` is deleted rather than raised.** Raising it to a per-thread share of 900 (say 450)
   would leave a cap a single recording thread can hit, which is the same defect at a different
   altitude; the evidence that one thread records nearly all of a frame is in `play-1212g`. The
   alternative — keep 8× the old figure (64/32) — would bind in exactly the busy windows this lane is
   for.
4. **The kept stock is read before the set.** It is the same case as "a member whose lists landed"
   (nothing of it on the card) at a lower price: one atomic load against one lock a member. The
   alternative — survey first, prefer the set's landed member — is correct but is O(set) a call with
   230 members.
5. **Growth is refused at the ceiling, and the refusal falls to the share path rather than to an
   error or an unbounded grow.** A list cannot be refused, so the chain is: grow → share (counted,
   named) → make one past the ceiling (counted apart, `Where::Forced`). Sharing a pool at the ceiling
   is not free — it is the 1.2 s configuration — but it is *legal* (the lease still forbids a reset
   under a live list) and it is now the rare, measured path rather than 95% of opens.
6. **The share path is also where a refusal from `claim` lands** (another thread took the member
   between the survey and the claim — it cannot for a member of this thread's set, but the code does
   not rely on that). It never retries in a loop: a list cannot wait.
7. **The line's wording changed** (`past the ceiling`, per-kind `alive of the ceiling's`). The previous
   record's quoted text is therefore not the text of the next run; the figures are the same figures.
8. **`LISTS_A_FRAME` reads the run's maximum, not its mean, and says so in the doc.** The first
   version of this lane used 256 (from a 40×-sampled read of the log, "busiest 243.7"); `c3650a9d`
   corrects it when the whole log is read. The record keeps both commits rather than rewriting the
   first, so the arithmetic can be audited against the sample it came from.

## What this lane could not verify

* **That the crate compiles**, and that the ten pure tests pass. No cargo here (lane rule). The file
  parses; the places I would look first if `cargo check` fails: the borrow of `taken.seen` in
  `open_with` across `settle` (`let set: &[Seen] = …` is dead before `settle` takes `&mut`), the
  `&mut *taken` derefs on `RefMut`, and `const _: () = assert!(…)` at `:171`.
* **The ignored device test's three assertions** under the new order (another allocator while one is
  out; the landed one taken back; its pool reset first). Reasoned through above; not run.
* **The peak memory.** 900 pool objects is the new cost and this layer cannot read a pool's bytes.
  The estimate (≈56 MiB at 64 KiB a pool) is labelled as one; `cardmem` in the next run is where it
  becomes a measurement.
* **That a list lands within three frames in the areas where the stall happens.** The 2–3 figure is
  the brief's and the previous record's; this lane did not re-derive it, and if it is four frames in
  an area entry the ceiling will be reached there and the share path will show (counted, named) —
  which is exactly the falsifier above.
* **That vkd3d actually recycles the buffer** of a one-list pool on the next list's `Reset`
  (`command.c:2519-2534` moves `pending`→`recycled` wholesale). Read, not traced.
* **Which call inside `list.Reset` took the 1,236 ms** — unchanged from the previous lane: a run with
  this supply in place distinguishes it by outcome, and the RADV/kernel side is not readable here.
