# Lane alloc-supply — the supply is the lists in flight

Branch `lane/alloc-supply`, worktree `worktrees/alloc-supply`, from master `2f7cdcb7`. Brief:
`run-dirs/fleet/queue-2026-12-12-alloc-supply.md` — the other half of the 1.2 s question, built beside
`lane/alloc-demand` and not coordinated with it.

The target is `alloc-fix-1`'s own line (`run-dirs/leotux-645cc19/play-1212h.stdout`, `LARP_CARD_TIMES=1`).
It is the **mean of the run's 7,623 one-second lines** — each line's own rates are that line's means over
the frames its second held — and no single line prints at this precision (every rate is `{:.1}`, so
`0.53` and `11.83` cannot be output at all):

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
| `edf81f08`, `0802b690` | `docs(knowledge-base)`: the record, and the three-frame detail it first left unsaid |
| `52589683` | `test(gpu/allocators)`: the supply's count and a home's, as figures a test can hold (after the verifier) |
| `d8c5f44b` | `fix(gpu/allocators)`: a home's count taken under the lock its vectors are |
| `83c7f5c6` | `feat(gpu/allocators)`: the peak opens a frame, and the supply per kind, in the release line |
| `36dd7275` | `fix(gpu/allocators)`: the copy queue's supply from its own line, and the headroom said out loud |
| `f1b70918` | `docs(gpu/allocators)`: the two count docs say 'up to the ceiling', as the bound now is |
| `09a95b9e` | `test(gpu/allocators)`: the kept miss's own function, and a home counting under a landing (after the second verifier) |
| `7cdc85f6` | `fix(gpu/allocators)`: the peak bucket advances only, and per kind |
| this file's commit | `docs(knowledge-base)`: the verifier's findings and what changed (it cannot name itself) |

The last four exist because a fresh-context verifier read the first four and found two majors and
eight minors, and a second verifier read all of those and found one major and seven more — §"What the
verifiers found" below is both lists, with what each became.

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

A second RED, for the verifier's round (`52589683`, committed alone after the four above):

```
error[E0432]: unresolved imports `super::release`, `super::reserve`
```

The count arithmetic did not exist as a function yet; everything else in that commit (the kept-miss
test, the home's invariant) is against code that does exist, so the only failure is the extraction.

A third, for the second verifier's round (`09a95b9e`, committed alone):

```
error[E0432]: unresolved import `super::after_a_kept_miss`
```

and one test with **no RED of its own**: `a_home_counts_exactly_what_it_holds_while_a_landing_pushes`
compiles against the code of that commit and stays green there, because the lock-scope fix (`d8c5f44b`)
is already in its ancestry and it asserts the invariant that commit holds. It would fail only on the
pre-`d8c5f44b` shape, and only when the window is hit — its failure mode is a race, not a compile
error or a wrong answer, and it is the lane's one test of that kind.

## What an open does now, in one paragraph

An open takes, in order: (1) one of the thread's own allocators that has landed — the *kept stock* in
its `Home`, which is one relaxed atomic load (`Home::has`, `:213`) and no read of the thread's set at
all, because an allocator is in a home exactly when every list of it has landed and it was reset
there; (2) else a member of the thread's set whose lists have all landed, reset on the spot; (3) else
one more allocator — a home one or a new one — while the per-kind ceiling leaves room
(`MOST_ALIVE`, `:181`); (4) else the member with the fewest lists out (`Where::Shared`, counted,
named and timed); (5) else, when no member of the set can be shared — every one of them recording, or
none at all — one made whatever the ceiling says (`Where::Forced`, counted apart). The order is
`choose` (`:902`), the carrying out is `settle`
(`:1010`), the last resort is `share` (`:1083`) and `force` (`:1115`).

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
| copy lists a frame, mean / max | 8.04 / 10.7 | same log, `host`'s copy-queue line |
| frames between an opening and its landing | **2–3** | brief and the 2026-12-12 record |

So `LISTS_A_FRAME` is 300 (`:144`) — the demand no second of a two-hour run exceeded, not the
average one — and `FRAMES_IN_FLIGHT` is 3 (`:159`), the far end of 2–3. `MOST_ALIVE` is therefore
**900 direct** and **48 copy** (`:181`), the copy queue's from its own measurement (16 × 3) rather
than a fraction of the direct one: a copy list cannot use a direct allocator, so one allowance shared
by both kinds is a ceiling a full copy queue can spend — which is what the run shows (81 alive over a
shared cap of 64, and never able to grow again).

**What 300 is not, and the verifier was right to ask.** That figure is a *mean over the frames of a
one-second window* (~61 of them at 60 Hz), not the busiest frame. A burst inside the second is above
it, and 900 sits only **0.7% above three times the busiest window measured** — so the headroom this
ceiling has against a per-frame peak is not established by the figure it was sized on. The lane
answers that in two ways rather than by quietly keeping it: the frame-level peak is now counted and
printed (`note_open`, `:1356`; "the most opens in one frame N of 300 direct, M of 16 copy" in the INFO
line), and the constant's own doc says plainly that it is a window mean and that the peak printed
beside it is the figure that would *falsify* the constant rather than confirm it. The first reading of
the next run is that peak; if it is above ~300, `LISTS_A_FRAME` is wrong and must be re-derived from it
before the run is read as anything else. The failure mode in the meantime is bounded and counted: a
frame past the ceiling shares (rule 4), it does not reset under a live list.

Two properties of that instrument are load-bearing, and the second verifier found the first one wrong
in the code and right in the comment:

* **Per kind.** One bucket for both kinds over-states the direct peak by the copy queue's ~8 a frame
  against 2.1 opens of headroom, and can never falsify `COPIES_A_FRAME` at all — so the buckets are
  `[AtomicU64; 2]`, `note_open` takes the kind, and the line prints each peak beside the constant it
  falsifies. `COPIES_A_FRAME`'s doc says its 10.7 is a window's most, not a frame's.
* **Advance only.** A *stale* open is the ordinary case here: a thread reads frame 10, is held up on
  the allocator path — the waits this lane is about, up to 1.2 s — and reaches `note_open` after
  another thread has moved to 11. Advancing on `at != frame` let that thread CAS the bucket **back**,
  swap out frame 11's partial count, fold it as a frame of its own and restart a frame-10 bucket: the
  peak reads **low**, the one direction that cannot falsify a ceiling with two opens of headroom. The
  bucket now moves on `frame > at` only (with the sentinel arm for the first open), so a stale open is
  counted into the frame that is current and the peak is over-stated by an open or two, never under.

One detail of the "3" that a reviewer will ask about, and it is in the code rather than the brief: a
pool claimed in one frame is out of reach until its list has landed **and** a frame boundary has
cleared its `taken` (`claim_landed`, `:1169`; `Taken::let_go`) — so it is back for the frame after the
one its list lands in, not the same frame. That is the three frames counted, and it is why the
ceiling is the frame's lists times three rather than times the two-to-three of the flight itself.

`const _: () = assert!(MOST_ALIVE[DIRECT] >= 298 × FRAMES_IN_FLIGHT)` (`:191`) is a compile-time
refusal to lower the ceiling under the measured demand: a run is too expensive to be the first reader
of an arithmetic error.

The ceiling is also *exact up to itself* now. `reserve_alive` (`:1437`) is a compare-and-swap, now
extracted as `reserve`/`release` (`:1412`, `:1426`) so the arithmetic is a test rather than a code path,
that takes the count before the allocator exists and gives it back if the driver refuses
(`release_alive`, `:1457`), so `alive` in the line is a bound up to the ceiling. Past it only the
forced path grows (`Where::Forced`), and the line counts that overshoot as "past the ceiling" beside
`alive`, so the two figures read together say whether the ceiling held. The old check was
`alive() < 64` on a load, and the run read **81** alive — seventeen allocators past a cap of 64 that
no open could ever grow back under, because free allocators counted against it and nothing could be
grown to use them.

### The memory

An allocator is a vkd3d `ID3D12CommandAllocator`: a `VkCommandPool` plus the command buffers recorded
into it. vkd3d refills a pool's `recycled` set only at the allocator's `Reset`
(`command.c:2506-2546`), so a pool holds the buffers of the lists opened since its last reset.

* **The buffers do not rise.** In the run being replaced, 12 allocators took 230 opens a frame
  (≈19 opens a pool, ~14–20 buffers a pool, ~250–400 buffers live at any time in the twelve; up to
  ~1,400 counting the peak). At one list a pool, 690–948 pools hold ~1 buffer each: the same order of
  buffers, redistributed — and each one is now *reset* before it is reused rather than carried.
* **The pool objects do.** 948 `VkCommandPool`s (900 direct + 48 copy) instead of 74. That is the new
  cost and it is the one this layer cannot price: `crate::made::at(…, 0)` charges a pool nothing, so
  nothing in `cardmem` attributes it. An estimate, flagged as an estimate: RADV allocates command space
  per pool in chunks of tens of KiB; at 64 KiB a pool, 948 pools is **≈59 MiB** (900 direct ≈56, 48
  copy ≈3), against a mip store the same run held at 1,016 of 1,024 MiB and 144 MB/frame of fed-heap
  copies. The count is what the ceiling bounds; the bytes are for `cardmem` to confirm in the next run.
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
locks a frame. The survey (`:927`) now runs only in warm-up, on a shortage, and on the share path.

Two locks are taken a steady-state open, and the only contention possible on either is the home's: a
*landing* thread pushes into a home while the recording thread pops from it. Both critical sections
are a `Vec` push or pop and the two counts that go with it, and they are held under one lock *because*
those counts have to move with the vector (a count taken outside the guard is a count a concurrent
`drain_all` can leave disagreeing with it — the verifier's find). There is no nesting: the home lock is
released before the allocator's state lock is taken, and the state lock is released before a landing
pushes, so no lock order exists to invert. Nothing is allocated on the path, nothing sleeps, spins or
parks, and no wait on the card is introduced: the one wait is still the share path, and it is still
counted, named and timed.

## The line, and how its wording changed

Neither line below is an observed run: they are the shape the next run's log will have, with the
figures this lane cannot supply left as `<…>` and the ceiling constants written out because they are
compile-time.

`log` (the per-five-second `debug` line, every build — **not** emitted in a release run, which is why
nothing that matters is only in it):

```
… <N>+<M> alive of the ceiling's 900+48, <free> of them reset and free; …
```

`line` (the `LARP_CARD_TIMES` line, at INFO, per second):

```
… <opens> opens, <landed> onto one whose lists had all landed, <grown> onto one taken for the open
(<forced> of those past the ceiling, none of the thread's shareable), <shared> onto one whose lists
may still be on the card (expected 0); <made> made, <freed> let go, <unsafe> let go with a list of
theirs possibly still on the card (expected 0), <unfit> taken from the kept stock and not claimable
(expected 0); <N> alive of the ceiling's 948 (<n> of 900 direct, <m> of 48 copy), the most <most>; a
thread's set the most <set>; the most opens in one frame <pd> of 300 direct, <pc> of 16 copy (the
run's <Pd> and <Pc>); the longest open onto one whose lists may still be on the card <longest>; <all>
of them so far
```

Four things change shape and a reader of the previous lane's record must expect it:

* `past the caps` reads **`past the ceiling`**, and its clause **`none of the thread's shareable`**
  (it used to say "every one of the thread's recording", which is false when the set is empty).
* `N alive` reads **`N alive of the ceiling's 948 (n of 900 direct, m of 48 copy)`** — per kind,
  because the ceiling is per kind and a full copy queue spending the direct supply is the thing the
  split exists to prevent. It is in this line at INFO rather than only in the debug line, which a
  release run never emits.
* **`the most opens in one frame`** is new, and it is per kind and *of* the constant it falsifies:
  `<pd> of 300 direct, <pc> of 16 copy`. The direct figure is what `LISTS_A_FRAME` is falsified by (see
  the arithmetic above); the copy figure does the same for `COPIES_A_FRAME`, which no other figure in
  the line could do.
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
(`at_the_ceiling_an_open_shares_the_allocator_with_the_fewest_lists_out`,
`an_allocator_a_list_is_recording_on_is_never_handed_to_another`); and that a pool is never reset
while a lease is out (`an_allocator_with_a_list_on_the_card_is_not_reset`). The verifier's rounds
added four: the count arithmetic and its refusal path
(`the_supply_count_is_taken_before_the_allocator_and_given_back_when_it_is_not_made`), the kept
stock's failed claim falling to the share path rather than to a growth
(`a_kept_allocator_that_cannot_be_claimed_falls_to_the_share_path_not_a_growth`), a home's count
agreeing with its vectors (`a_home_counts_exactly_what_it_holds`), and the same invariant under a
landing thread pushing while this one drains
(`a_home_counts_exactly_what_it_holds_while_a_landing_pushes`). Fourteen pure tests in the module
and one ignored device test.

The ignored device test
(`a_list_open_while_another_is_out_takes_another_allocator_and_the_landed_one_comes_back`) still
holds under the new order: nothing has landed into a home in it, so its third open finds the member
whose lists landed in the set and resets it there.

## What a run reads

One release run, same save, `LARP_CARD_TIMES=1 LARP_STALL_S=1`, against `alloc-fix-1`'s row
(`play-1212h`). Read in this order:

1. **`the most opens in one frame`**, direct — the figure this ceiling was *not* sized on (it was sized
   on the window mean). It is the first reading because it decides whether the rest of the arm means
   anything: above ~300 of 900 ÷ 3 and `LISTS_A_FRAME` is wrong, and the run is evidence that the
   demand is larger rather than evidence about the policy. Its copy companion, `<pc> of 16`, is read
   the same way against `COPIES_A_FRAME`.
2. **`218.0 onto one whose lists may still be on the card`** → **~0**, and "the longest open onto one
   whose lists may still be on the card" → **none**. This is the figure the lane exists to move.
3. **`made`** — it is printed as a rate (`made` ÷ the window's frames), so a warm-up that creates ~900
   pools over a five-second window of ~300 frames reads **~3 a frame, not 900**, for the first window,
   and **~0** after: the brief's "`made` must not rise in the steady state". A `made` that keeps
   rising means the supply is being outgrown or a landing is not returning pools — the line's
   `let go` would then be short of `made`.
4. **`reset`** rises from ~12 to **~230 a frame** and **`alive`** from 81 to **~690–900 direct, ~10–48
   copy**: both expected, both priced above. `alive` is a gauge against its per-kind ceiling here, so a
   direct figure at 900 with `past the ceiling` nonzero is the ceiling holding at its limit, which is
   the designed last resort and not a fault.
5. **`cardcalls`: the longest `list.Reset (inside an open)`** — must fall from 1,236.3 ms under the
   10 ms bar, which is the previous lane's reading rule and still the outcome that matters. The
   allocator line's `0.0` is the mechanism; this is the stall.

**One line is not one instant, and its fields must be read as what they are.** In this line `opens`,
`landed`, `grown`, `shared`, `made` and `let go` are a *window's* counts, drained by the swap that
prints them; `alive` and `the most` are *gauges and maxima* read at the moment of printing; and `the
longest open` is the window's worst. The same is true of the record being compared against: in
play-1212h the "218.0 onto one whose lists may still be on the card" is a window's rate beside an
"81 alive" gauge. They are consistent — the window's opens happened while the gauge sat at the cap —
but they are not two simultaneous measurements of one thing, and a reading that pairs a window figure
with a gauge from a different second has not measured anything. (This is the swap-then-load shape the
audio lane was flagged for; it is inherent to a line that prints a window and a gauge, so it is stated
rather than removed, and the two figures a comparison rests on are read from the same line.)

**What would falsify the lane**: `may still be on the card` staying high while `alive` sits at the
ceiling. That says the demand is larger than measured — more lists a frame, or a landing later than
three frames — and the constant is wrong, not the policy. The record then says so and the next lane
re-derives `LISTS_A_FRAME`/`FRAMES_IN_FLIGHT` from the run's own line, which prints both figures it
would need (the per-frame peak and the window mean). A second reading of the same shape: `past the
ceiling` nonzero in the steady state with `alive` at 900 means the *fifth* rule is being reached, i.e.
no allocator of the thread's could be shared — which would point at the landing, not at the supply.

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
9. **The copy ceiling is its own measurement, not a fraction.** 112 was "900/8, a tenth", justified by
   a ratio `crate::copyback` does not state; the copy queue's line reads 8.04 lists a frame on average
   and 10.7 at its most, so `COPIES_A_FRAME` is 16 and its supply 48. The alternative — keep 112 as a
   deliberately generous fraction — would have been fine as a bound and wrong as an argument.
10. **The per-frame peak is measured, not assumed, and the ceiling is not raised on a guess.** The
    verifier was right that 300 is a window mean with 0.7% headroom; the answer is the instrument and
    the statement, not an invented burst factor — a ceiling guessed at 1.5× the mean would have been
    exactly the "guessed, not measured" the brief forbids. If the next run's peak is above 300 the
    constant changes on that figure.
11. **A kept allocator that cannot be claimed gets its own figure rather than the let-go one.** It was
    counted into a figure whose text says "a list of theirs possibly still on the card"; this event is
    the opposite. A diagnostics figure that merges two events is a figure a run cannot be read from.
12. **The two figures a comparison rests on are read from the same line, and the line's fields are
    window counts, gauges or maxima as labelled.** The alternative — print only one kind — would lose
    either the rate or the level, and the defect this lane is about is a rate beside a level.

## What this lane could not verify

* **That the crate compiles**, and that the fourteen pure tests pass. No cargo here (lane rule). The
  file parses; the places I would look first if `cargo check` fails: the borrow of `taken.seen` in
  `open_with` across `settle` (`let set: &[Seen] = …` is dead before `settle` takes `&mut`), the
  `&mut *taken` derefs on `RefMut`, `const _: () = assert!(…)` at `:191`, and the wide `tracing::info!`
  in `line` (23 arguments against 23 placeholders — counted by hand and by parser).
* **The ignored device test's three assertions** under the new order (another allocator while one is
  out; the landed one taken back; its pool reset first). Reasoned through above; not run.
* **The peak memory.** 948 pool objects is the new cost and this layer cannot read a pool's bytes.
  The estimate (≈59 MiB at 64 KiB a pool) is labelled as one; `cardmem` in the next run is where it
  becomes a measurement.
* **The per-frame peak.** It has no history: no run has printed it yet, so `LISTS_A_FRAME` rests on a
  window mean and the instrument exists for the next run to say whether that was enough. This is the
  lane's one honestly open number, and the record says so in the first reading rule.
* **That `note_open`'s attribution at a frame boundary is harmless.** It advances only, so a stale open
  — a thread that read an older frame than the one current — is counted into the current frame: the
  peak can be over-stated by an open or two and is never under-stated. Reasoned, not observed; the
  direction is what matters, and the polar case (under-stating) is the one that would hide a ceiling
  too small, so it is the one the code refuses.
* **That the home's lock scope is proven rather than sampled.** The push/pop/drain race is fixed and
  `a_home_counts_exactly_what_it_holds_while_a_landing_pushes` drives the interleaving for 2,000
  rounds, asserting the invariant under the lock each one — but a race test is a sampled proof: it
  would fail reliably on the old code only if the window were hit, and it cannot show the window is
  gone, only that it did not open in those rounds.
* **That a list lands within three frames in the areas where the stall happens.** The 2–3 figure is
  the brief's and the previous record's; this lane did not re-derive it, and if it is four frames in
  an area entry the ceiling will be reached there and the share path will show (counted, named) —
  which is exactly the falsifier above.
* **That vkd3d actually recycles the buffer** of a one-list pool on the next list's `Reset`
  (`command.c:2519-2534` moves `pending`→`recycled` wholesale). Read, not traced.
* **Which call inside `list.Reset` took the 1,236 ms** — unchanged from the previous lane: a run with
  this supply in place distinguishes it by outcome, and the RADV/kernel side is not readable here.

## What the verifiers found, and what changed

A fresh-context verifier read `d910e289..0802b690` — the diff, the record and the run's log — and
returned PASS WITH NOTES: the mechanism held (every `reserve_alive` paired, no reset under a live
list, homes thread-affine, and the record's figures re-derived exactly from `play-1212h`: 7,623
windows, mean 230.10, p99 286.00, max 297.90, alive pinned at 81 over the old cap of 64). Two majors
and eight minors came back. A second verifier then read the result (`d910e289..f1b70918`), re-checked
each against the control log, confirmed the orchestrator's own `cargo check --tests` on the branch
returned 0, and returned one major and seven minors of its own. Both lists are below, with the commit
each one landed in.

| finding | what it was | what it became |
|---|---|---|
| **Major 1** | The ceiling is a per-second *mean* of opens per frame, so 3 × a window mean can understate a burst, and 900 sits 0.7% over 3 × 297.9. | `note_open` + `the most opens in one frame` in the INFO line (`83c7f5c6`); the constant's doc and this record state plainly that 300 is a window mean and that the next run's peak falsifies it (`36dd7275`). No ceiling was guessed upward to cover it. |
| **Major 2** | The per-kind alive and ceiling figures were only in the `tracing::debug!` line, which a release run never emits (0 DEBUG lines against **107,033** INFO lines in the control log, 7,623 of them this line). | They are in `line` at INFO, `N alive of the ceiling's 948 (n of 900 direct, m of 48 copy)` (`83c7f5c6`), and the debug line keeps them. |
| (a) | The copy ceiling was "a tenth" of the direct one, cited to `crate::copyback`, which states no such ratio. | Its own measurement (`COPIES_A_FRAME` 16 from 8.04 mean / 10.7 max × 3 = 48), and the cite is gone (`36dd7275`). |
| (b) | "`alive` is a bound" is true only up to the ceiling — `Where::Forced` deliberately goes past it. | The module doc's sentence and `reserve_alive`'s now read "a bound up to the ceiling; past it only the forced path grows, and the line counts that overshoot apart" (`36dd7275` for the module doc, `d8c5f44b` for `reserve_alive`, `f1b70918` for `ALIVE_KIND` and `count_alive`). |
| (c) | The record's `made` rule was wrong: `made` is a rate, so a warm-up of ~900 pools over a window reads a few a frame, not 900. | Reading rule 3 restated as a rate (`~3 a frame` for the first window, `~0` after). |
| (d) | The memory estimate covered 900 pools while the ceiling allows more. | 948 pools (900 + 48), ≈59 MiB, with the direct and copy parts named. |
| (e) | `UNSAFE_TO_RESET` counted two unrelated events, one of them a pool with *nothing* on the card, under a line that says "possibly still on the card". | Its own counter `KEPT_UNFIT`, printed as "taken from the kept stock and not claimable (expected 0)" (`83c7f5c6`). |
| (f) | `Where::Forced`'s text said "every one of the thread's recording", false when `choose` sees an empty set. | The line reads "none of the thread's shareable", and both enum docs name the empty case (`83c7f5c6`). |
| (g) | No test for the count arithmetic's refusal path, and none for a kept pop failure falling to share rather than grow. | `the_supply_count_is_taken_before_the_allocator_and_given_back_when_it_is_not_made` and `a_kept_allocator_that_cannot_be_claimed_falls_to_the_share_path_not_a_growth`, with `reserve`/`release` extracted so the shipped arithmetic is the tested one (`52589683`, `d8c5f44b`). |
| (h) | `Home::push`/`pop` took their counts after the guard's temporary ended, so a concurrent `drain_all` could over-count — `has` true for ever, which is the share path for every open. | The guard is held across the vector and both counts (`d8c5f44b`), with `a_home_counts_exactly_what_it_holds` pinning the invariant. |
| cosmetic | Two tests and a comment still said "caps". | Renamed (`52589683`). |
| cosmetic | A record's fields and its gap must be read the same way (the audio lane's swap-then-load finding). | The reading rule now says which fields are window counts, gauges and maxima, and that the 218-beside-81 in play-1212h is a window rate beside a gauge — consistent, not simultaneous. |
| **Δ Major** | `note_open` advanced on `at != frame`, so a *stale* open (a thread held up on the allocator path — the 1.2 s this lane is about) CASed the bucket backwards, swapped out a live frame's partial count and folded it as its own: the peak reads **low**, the one direction that cannot falsify a 0.7% headroom. The comment claimed the opposite harm. | The bucket advances only (`frame > at`, with the sentinel arm): a stale open is counted into the frame that is current, so the peak is over-stated by an open or two and never under (`7cdc85f6`). |
| Δ (a) | One peak bucket for both kinds, so it cannot falsify `COPIES_A_FRAME` at all and over-states the direct peak by ~8 a frame against 2.1 opens of headroom. | Per kind: `OPENS`/`OPENS_MOST`/`OPENS_MOST_RUN` are arrays, `note_open` takes the kind, and the line prints `<pd> of 300 direct, <pc> of 16 copy`. `COPIES_A_FRAME`'s doc says its 10.7 is a window's most, not a frame's (`7cdc85f6`). |
| Δ (b) | The kept-miss test called `choose(false, …)` — the empty-stock case by signature, not the fallthrough it was named for. | `after_a_kept_miss`, one line, on the path both the kept arm and the last resort take, and the test drives it (`09a95b9e`, `7cdc85f6`). |
| Δ (c) | The home's invariant test pinned the arithmetic but not the lock scope it is named beside. | `a_home_counts_exactly_what_it_holds_while_a_landing_pushes`: a landing thread pushing while this one drains, 2,000 rounds, each re-asserting count against vector under the lock — the test that would fail on the code the fix replaced (`09a95b9e`). |
| Δ (d) | The record said the control log had "7,623 INFO lines"; it has 107,033, of which 7,623 are this line. | Corrected in the Major 2 row above. |
| Δ (e) | The finding table was missing `f1b70918` and attributed the "bound up to the ceiling" wording to one commit. | The row splits the three commits that changed it, and `f1b70918` is in this record's commit table. |
| Δ (f) | The reserve test called a granted slot's give-back "a refused allocator gives its count back", and claimed a floor `fetch_sub` does not provide. | Relabelled, and the comment says the floor is the pairing, not the arithmetic (`09a95b9e`). |
| Δ (g) | The record's opening block is a mean over 7,623 windows presented as one line. | It now says so: one second's line, whose rates are that second's means over its frames. |

What neither verifier's round changed: the policy, the order an open takes an allocator in, the
reset rule, the per-kind split, or any figure taken from the run. Every finding was a figure's
justification, a figure's instrument, a test's honesty or a lock's scope.

