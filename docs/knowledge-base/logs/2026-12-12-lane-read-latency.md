# Lane read-latency — the pool's read path: one read a request, and the page-cache advice it cannot make

Branch `lane/read-latency`, worktree `worktrees/read-latency`, from master `b8e558b6`. Brief: the
streaming family's read path — coalescing of contiguous requests, and a page-cache hint on the store file.
Read in full before writing anything: `run-dirs/fleet/2026-12-12-stream-freeze-dig.md` (the complementary
read-only dig), and the run's own lines in `run-dirs/leotux-645cc19/home/fourlanes-2.play.log`.

**Nothing was built, nothing was launched, no Wine binary was run, nothing under `run-dirs/` was executed.**
A game run is live and cargo is the orchestrator's. This lane is read, edit and `git` only; every test below
is written and **unexecuted**, and the record says so where it matters.

## Commits

| commit | what |
|---|---|
| `a8d1d29c` | `test(dstorage)`: the coalescing decision, its two caps and the group — unexecuted (RED) |
| `1450fc8c` | `perf(dstorage)`: one read for a queue's contiguous requests, behind `LARP_DSTORAGE_COALESCE` |
| this file's commit | `docs(knowledge-base)`: the record |
| its follow-up | the gate table's `tests/test_*.py` row names the one pre-existing failure it ran into, and the pending count is the 11 tests actually written |
| its line-number follow-up | the record's two code citations are the tree's after the change |
| `24daab5e` (on master `d8148d6c`) | `fix(dstorage)`: the merged group's worker takes the pool's lock once a read — **the gate's 30-minute hang, and it was the code** — with the test's deadline and a line-test unit fix; see §8 |

## 1. Does the pool coalesce? No.

`read_from` (`dstorage.rs:2532`, and the `fill_from` its body became) is the whole of the read path's file access: for one request it seeks and
reads `request.source_size` bytes at `request.offset`, looping only to finish a **short** read. Nothing looks
at the request behind it in the lane: `Lanes::start` pops the front of one lane and hands it to a worker, and
`run_job` runs it alone. So the answer to the brief's first question is **each request becomes its own pread**
— 2,089,390 of them in fourlanes-2, mean 33.8 KB, `read` 80.1 % of phase wall.

That matters only where the pool is **inside** `pread`. The dig isolates exactly one such window
(16:28:06–10: queue 563, 10/10 workers, **5.8 of 10 inside `pread`**, 186 MB in 2.9 s = 64 MB/s aggregate).
The 1–2 MB/s-a-worker figures the brief quotes are `MB ÷ window ÷ 10` (`stats.rs:595`, `read_rate`) over windows the
pool spent **stopped** — 5 % worker CPU, 0.28 workers in `pread` — so they are arithmetic over a stop, not a
read rate, and the 113,083 µs "read" is a window **mean** (15,379,258 µs ÷ 136 reads). The lane's target is
therefore the device-bound sub-family only; the 2–4 s stops are memory (5.65 GB swapped, 4.38 M major faults)
and one SATA SSD, and they have their own lane.

## 2. What the coalescing is, and its bounds

`LARP_DSTORAGE_COALESCE` (off by default, read once where the pool is made) turns a start into a `Group`:
the head, plus the requests behind it in the **same lane** whose sources are **contiguous in the same file**
(`joins`), each still its own request, its own destination and its own status entry. Two bounds, both the
head's:

- `LARP_DSTORAGE_COALESCE_KB` (default `256`, clamped `64..8192`) — the most bytes one read may cover.
- `LARP_DSTORAGE_COALESCE_WAIT_US` (default `2000`) — how long the head may **already** have waited in its
  queue. Past it the head takes no neighbour, so a small read that must not wait is not made to. Nothing ever
  waits *for* a neighbour to arrive: a group is only what is already submitted and queued when the head
  starts, which is why the cap on waiting is the whole of what a merge can add to a read's wait.

`run_job` reads the span once, before any member runs (`read_span`), and each member executes out of those
bytes (`Prefetched`), so a group is one pread and no per-member allocation. Fail-closed at every edge:

- **A BCPack request is never merged.** The decoded-result store may serve it with no read at all, and the
  store cannot answer "is this one in me" without doing the read — so a span read for its bytes would be
  traffic nobody asked for. Plain and zlib reads are what a cold burst is made of, and they are the merge's.
- A request whose range the span does not hold reads the file itself (`Prefetched::slice` is a range check,
  not a promise).
- A span past the file's end, or a read that fails or comes short, makes `read_span` return `None` and the
  group reads one request at a time — each failing (or not) exactly as it would have without the merge. No
  request is ever served bytes it did not ask for.

Counting: `Store` keeps requests in, reads issued and merged bytes per window, printed as a clause on the
streaming line beside the per-read figures — `; coalesced 1,030 requests into 902 reads (1.14 a read), 8 MB
in merged reads` — and the start line names the arm and both caps: `; coalesce on: up to 256 KiB a read, a
head waited over 2000 us reads alone (LARP_DSTORAGE_COALESCE)`. Both need `LARP_STORE_STATS=1`; an arm whose
counters cannot be read is void. Also changed: **workers busy is counted by start, not by read** (`Store::ended`,
`Lanes::in_flight`), because one worker can now run several reads and the line must not say the pool is
busier than it has workers.

Cost with the switch off: one `Merge` field test per start, one `Option<Instant>` per queued request that is
`None` (no clock read), and nothing else — the read path is the one it always was (`read_from` unchanged in
behaviour, `fill_from` is its body).

## 3. The page-cache half: not reachable from the title's side

`posix_fadvise(POSIX_FADV_WILLNEED)` on the store file is **not deliverable in this crate**, and this is the
evidence, not an opinion:

1. The layer is a Windows PE: `rust-toolchain.toml:2` pins `x86_64-pc-windows-msvc`, and `linux/build.sh:128`
   builds `--target x86_64-pc-windows-msvc`. There is no `libc` in any `Cargo.toml` and no `extern "C"` POSIX
   symbol anywhere in `crates/`; the only host reach is Win32 through `windows-sys`/`GetProcAddress`
   (`crates/larp-hle/src/host.rs:101-139`), which resolves *Windows* exports by name from System32.
2. The crate does not even compile for a Unix target — `crates/larp-hle/src/modules/dstorage/store.rs:34`
   imports `std::os::windows::fs` unconditionally — so a `#[cfg(unix)]` fadvise arm would be code no build
   here produces: dead on the only host it runs on, and untestable.
3. Wine exposes no fd-advice entry point to PE code. Checked on this box's Proton (`GE-Proton11-17`):
   `x86_64-windows/ntdll.dll` has no `posix_fadvise` string and exports `wine_get_version`,
   `__wine_get_unix_env` (no file-advice call); `x86_64-unix/ntdll.so` has **no** `posix_fadvise` in its
   dynamic symbols at all, while it does import `pread@GLIBC_2.2.5`.

So the honest placement is the **Linux side of the harness**, and it is cheap there — the same evidence says
how: the pool's reads are `pread` on a real fd inside ntdll.so, so an `LD_PRELOAD` shim that interposes
`pread` can watch the offsets and advise the window ahead. Design, for whichever lane can build it:

- state: per fd, the window `[base, base+len)` and when it was last grown;
- a **burst**: `N` preads on one fd inside `T` µs (or one pread outside the current window) starts a window —
  `len` = 1 MiB, say, from the read's end, one `posix_fadvise(fd, base, len, POSIX_FADV_WILLNEED)` a window;
- counters to stderr (its own file beside `play.log`): preads seen, windows advised, bytes advised;
- it is advice only: nothing is read into memory by the shim.

**Why this lane did not write it:** it cannot be built or verified here (no build while the run is live), it
is not `crates/larp-hle/src/modules/dstorage*` (the brief's read path), and unbuilt C in a tree this strict is
a liability. What the lane does say is that the diagnosis was real and that a larger **sequential** pread is
the only page-cache lever the PE side has: the kernel's adaptive readahead follows a big sequential read, and
half 1 of this lane is what makes the pool's reads sequential. If the shim is built, its falsifier is the
one below — `read` µs a read in cold windows, against the 110–142 µs floor the quiet-disk runs measured
(`logs/2026-12-11-run-stutter-sda.md`).

## 4. Gate — what was run here, and what was not

Run from the worktree:

| command | result |
|---|---|
| `rustfmt` (1.98.1, edition 2024) `--check` over `dstorage.rs` and `dstorage/stats.rs`, at a scratch copy | **both parse** — no `error:` line; only formatting diffs, and the files were not rustfmt-clean before this change either (the tree is hand-formatted, `max_width` 100 notwithstanding) |
| a negative control: a deliberately broken file through the same command | fails with `error: this file contains an unclosed delimiter`, so the check above is a real parse |
| every line this diff adds, measured | none over 121 characters (the file had 5 before) |
| `python3 -I scripts/check_no_game_data.py` | exit 0 |
| `tests/test_*.py` (the doc and no-game-data invariants) | all pass except `test_docs_cli_flags.py`, which was red on master at the time from another lane's record (a tool flag in its prose, since fixed) — **pre-existing**, not this lane's and not this change's |

Not run, and this is the whole of the Rust gate: **no `cargo check`, no `cargo test`, no Wine, no run.** The
tests are written and unexecuted: `merge_tests` (the switch and both caps' grammar; contiguity, the same
file, an empty source; the byte cap to the byte; the wait cap either side; a span serving only the range it
holds; `mergeable`'s store and memory-source exclusions) and `queue_tests` (a span the file does not hold is
no span; a lane of contiguous reads is read **once**, each request served its own bytes in queue order, with
the window's counters read off the line; the caps holding where the group is formed), plus `line_tests` (the
streaming line's clause and its absence, the ratio never dividing by zero; the start line's coalescing clause).
The RED's predicted failure is in `a8d1d29c`'s message: a tree that does not compile, naming the missing
`merge_limits`, `joins`, `takes_neighbours`, `Source`, `Merge`, `MERGE_*`, `Prefetched`, `read_span`, `Group`,
`Lanes::merge`, `Waiting::since`, `stats::MergeCount`, plus the two changed signatures.

The shapes most likely to need a fix at the gate: the `for<'a>` on the `Execute` fn-pointer alias, the
`impl<'a> Prefetched<'a>::slice` lifetime, the `then_some` decision block inside `Lanes::start`'s loop (a
`&mut` pop after a `&` front), and `Store::ended`'s move out of `finished` (three test call sites were rewritten
to match).

**→ §8 supersedes this section.** The gate ran on the integrated tree, my test hung it for the full 30
minutes, and the cause was the production path (a self-deadlock), not a compile shape.

## 5. What a run reads to confirm each half

**Coalescing** — one arm, `LARP_STORE_STATS=1 LARP_DSTORAGE_COALESCE=1` (paired with the end-of-session
`LARP_DSTORAGE_SEEK_PENALTY=none`, which removes the one handle ten workers currently share and is the other
half of the device-bound path):

1. the start line: `… seek penalty …; coalesce on: up to 256 KiB a read, a head waited over 2000 us reads
   alone (LARP_DSTORAGE_COALESCE)` — the arm took, with the caps in force;
2. the streaming line's clause, in the **device-bound** windows (q ≥ 500, 10/10 workers, workers in `pread`
   reported by the dig's sampler): `coalesced N requests into M reads (R a read), X MB in merged reads` with
   **R > 1.0**. `R ≈ 1.00` there is a **negative and a real finding**: it would say the title's requests do
   not sit contiguously in one lane's queue, and the merge has no target;
3. the phases line's `read` µs a read and its share of `us in all` (80.1 % run-wide today, 19.9 ms a read at
   17:07:09) falling while `source read` MB/s holds — fewer, larger preads;
4. `VmSwap`/`majflt`/`sda` `ms reading` from the dig's 1 Hz sampler, per stop, so a change in the stops is not
   credited to the read shape when the wall was memory.

What would void the arm: the counters printing with the switch off; a group's requests served bytes that are
not theirs (the fallbacks above are what prevent it, and are tested); `running` reading higher than the pool's
worker count.

**The page-cache half** — no run can confirm it from this tree, because the call is not in it. If the harness
shim is built, the same phases line is its instrument: `read` µs a read in cold windows toward the
110–142 µs floor, and `read`'s 80.1 % share of phase wall dropping, with `source read` MB/s rising at equal
queue depth. A flat `read` µs with the shim's window counters moving is the negative: the misses are the
title's own pages (swap), not the store file's.

## 6. Risks, said plainly

- **A warm store and a cold merge.** A BCPack request is excluded from merging precisely because a store hit
  needs no read; a *plain or zlib* request has no store, so a merged span is always bytes something asked for.
  The one waste left is a span read for a member that then fails on its own decode — bounded by the byte cap.
- **The wait cap is the only bound on a small read's cost**, and it is measured from the submit that queued
  the request. A lane whose head has been waiting under 2 ms merges up to the byte cap on top of its own read;
  at 64 MB/s that is ~4 ms of extra device time for a 256 KiB merge, which is why the cap defaults to 2 ms and
  not to "no cap".
- **One worker now runs several requests**, so a group's members finish together-ish: status entries behind a
  group wait for its last member. That is the same rule as before (a status waits for every read before it on
  its queue), and a group is at most `cap / mean read` ≈ 7 requests at the default caps.
- **The counters are gated on `LARP_STORE_STATS`.** An arm run without it is void, not negative — the start
  line will still say coalescing is on, and nothing will say what it bought.
- **Nothing here explains the 2–4 s stops** and the record does not claim to: they are memory (5.65 GB
  swapped) and one SATA SSD, with the pool stopped.

## 7. Pending

- ~~The `cargo check` pair and the Wine gate's `larp-hle` tests.~~ **Done — see §8:** `larp-hle` 399 passed /
  0 failed / 8 ignored in 4.29 s on the integrated tree, after the hang's fix. The `--features diagnostics`
  compile is still the orchestrator's.
- One coalescing run at the same spot with the dig's 1 Hz sampler, read as §5 says. If `R ≈ 1.00` in the
  device-bound window the switch is a negative and belongs in the register as one.
- The `LD_PRELOAD` fadvise shim, in whichever lane can build on the Linux side — the evidence, the design and
  its falsifier are in §3 and §5, and nothing of it is in this tree.

## 8. The gate: the merged read hung, and the mechanism was the pool's own lock

The integrated gate printed this test's name and never finished; the suite sat for its full 30-minute timeout
and was killed (`modules::dstorage::queue_tests::a_lane_of_contiguous_reads_is_read_once`, every earlier test
green). It was **the code**, and this is the mechanism.

`run_one` returns the pool's `MutexGuard` — the lock `finish` leaves held, which `work` takes its next start
under. `run_job` ran the head through `run_one` and then looped over the group's members **still holding that
guard**:

```rust
let mut lanes = run_one(scheduler, head, …);            // the mutex is held from here
for member in behind {
    lanes = run_one(scheduler, member, …);              // run_one locks it again — deadlock
}
```

`std::sync::Mutex` is not reentrant, so the worker blocked on itself on the way to its second member. That is
**deterministic**, not interleaving-dependent: any group of two or more, i.e. the first time a merge ever
happened — on Windows as much as under Wine, and it would have hung a real run's pool on its first merged pair
rather than merely a test. The lane's fail-closed claim was wrong in the worst direction: a read that cannot
finish once a merge is made, needing no bad input at all.

Evidence, and the process was the test's own:

| run | tree | result |
|---|---|---|
| the gate | integrated master | name printed, no result, killed at 30 min |
| reproduction | the same binary, single test, `timeout 240` | still running at 25 s; both of the process's threads in `futex_wait`, state `S` — blocked, not spinning, not in a read |
| mutation: the guard held (`let _ = &lanes;` in place of `drop(lanes)`) | my worktree | **fails in 20.04 s** on the deadline below: `no merged read came back in 20 s: a group of contiguous requests started and never finished, so the read of it is blocked — the pool's lock taken twice by one worker, or a file read that never returns` |
| the fix: `drop(lanes)` before each member | my worktree | **ok, 0.05 s** |

### The fix

`run_job` drops the guard before each member's read (`drop(lanes)`), and the next `run_one` takes the lock
again; the last member's `finish` returns it, which is all `work` needs. No read runs under a lock another
read will take — the shape the single-read path always had, since `work` already drops before `run_job`.

### The bound, so a hang can never cost the suite again

The test's read now runs on its own thread and the test waits with `recv_timeout(20 s)`, panicking with a
message that names what never arrived and the two mechanisms that produce it (the lock taken twice, a read
that never returns). On the failure path the thread is deliberately **not** joined: it is blocked, and joining
it would wait on the very thing the deadline exists to stop waiting for. That is the same lesson as the
allocators lane's spin (a bounded loop instead of "until empty") and the same shape as `xasync`'s tests
(`recv_timeout` on a channel), which is why it is this form and not a bare `join`.

### The gate, measured (this box, no game run active)

```
WINEPREFIX=…/victory-proton/pfx WINEDLLOVERRIDES='d3d12,d3d12core=n' WINEDEBUG=-all \
VKD3D_CONFIG=ignore_shared_fence DISPLAY=:0 XAUTHORITY=/run/user/1000/xauth_RrhzuD \
wine target/x86_64-pc-windows-msvc/debug/deps/larp_hle-547fd98e03f74937.exe --test-threads=1
```

- the single test: `1 passed; 0 failed; 0 ignored; 406 filtered out; finished in 0.05s`;
- the whole `larp-hle` suite: **399 passed, 0 failed, 8 ignored** in 4.29 s, exit 0 — exe `larp_hle-547fd98e03f74937.exe`,
  `sha256 bfb62bf3507fd392f35e3c1fdcb5e7b1178e1912adb4b846056b96af5d2bcb98`, rebuilt from the fix;
- **re-measured on the tip after rebasing onto master `88cb2bb3`** (master had advanced with `lane/maker-gap`, a
  `larp-gpu` fixture and a record): the single test `ok` in 0.04 s, the whole suite **399 passed, 0 failed,
  8 ignored** in 4.12 s, exit 0, exe `sha256 6c491687b663b57c1171d5835a5c3ce2d7d657c5e9d5f86d16458d50b282e8d9`.
  Both runs are quoted because both are true of different trees; the second is the one a merge of this branch
  produces;
- one more red the gate had not reached, fixed here: `the_store_line_names_what_coalescing_paid_beside_the_per_read_figures`
  asserted `54 MB at 1 MB/s per worker` for 54 MB over 1.0 s on 10 workers — 5 MB/s is the right figure and
  the formatter was right; the fixture's unit was wrong (the "switch off" trap from the gate skill, in the
  opposite direction: the fixture, not the counter).

What this does **not** say: nothing about whether the merge is worth its bytes — that is still §5's run, and
the counters are still the instrument. It says the merge can now complete at all.
