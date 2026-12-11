# Lane cherrypicks-2 — the three dstorage fixes left on the Upstream watch row

Branch `lane/cherrypicks-2`, worktree `worktrees/cherrypicks-2`, from master `5b3148f8`.
Policy: cherry-picks, never a base move ([`../2026-12-08-upstream-take.md`](../2026-12-08-upstream-take.md);
the "Upstream watch" row of [`../run-performance-tracker.md`](../run-performance-tracker.md)). Upstream
`larpcity/larp` at `origin/main` `94d17b1`; the three commits are the rest of that row, all in
`crates/larp-hle/src/modules/dstorage.rs`, the file that carries our instruments.

Nothing was launched. No Windows test binary was run under Wine. No game data is in any commit.

## Commits

| commit | upstream | PR | what |
|---|---|---|---|
| `2983973f` | `9344c6e` | #5914 | `cherry-pick(hle/dstorage)`: a file read's range is checked before its size is allocated |
| `edb0b57a` | `45a1509` | #5461 | `cherry-pick(hle/dstorage)`: `IDStorageFile` references are retained across queued reads |
| `2bb885d7` | `4c51d53` | #4371 | `cherry-pick(hle/dstorage)`: a panicking request fails instead of taking its worker |

`git diff 5b3148f8..HEAD --stat`: two files, 467 insertions, 48 deletions — `dstorage.rs` (+465/−47),
`dstorage/submit_bench.rs` (+1/−1, the fixture's `Command::Read`). All three needed hand porting: our file
has diverged (`git apply` refuses every hunk), so each was read out of upstream with `git show <hash>` and
written onto ours by hand.

**Order.** Upstream's own order is `45a1509` (Dec 10), `9344c6e` and `4c51d53` (Dec 11), and `4c51d53`
builds on `45a1509` (`job.request.release_file()`). The two independent ones went first in the brief's
order (`9344c6e`, then `45a1509`), then `4c51d53` — the dependency is satisfied and each commit stands
alone.

## 1 — `2983973f`, the range before the allocation (port of `9344c6e`)

**What the upstream diff does.** A file read whose `[offset, offset + source_size)` runs past the file's
end built `vec![0; source_size]` and only then discovered the short read. `source_size` is a `u32` the
title sets, so a bad or crafted value spent 4 GiB of scratch on a read that was going to fail, once per
in-flight request. Both file readers now go through one helper that asks the file's length first.

**Taken, hunk for hunk.** `read_file_bytes`: `source_size == 0` short-circuits to an empty buffer, the
range is `offset.checked_add(u64::from(source_size))` against `metadata().len()`, and anything past the
end (or an addition that overflows) is `END_OF_FILE` before a byte is allocated; the read itself is
`read_into`, unchanged. Both callers swap to it: the plain copy in `execute` (behind our
`stats::timed(Phase::Write)` destination write) and `read_source`, the compressed request's source. The
memory-source arms are untouched. The upstream test came with it.

**Our delta, untouched.** `stats::timed` around `Phase::Write`/`Phase::Read`, the comments on the plain
path (the kernel's write, the guard, why a file read is read beside and copied in), the store, staging,
the scheduler, and the inflater switch.

**The one adaptation.** Upstream reads the length through the reader its `File` state holds
(`state.reader()`); our `File` is one `std::fs::File` plus the store's id, so the helper asks
`state.file.metadata()`. Same question, same answer, one file object.

**A cost to know about.** `metadata()` is one more `GetFileInformationByHandle` per file read, and it
happens in `read_file_bytes` — outside `read_into`, so outside the `read` phase's charge. The phases'
line therefore no longer includes it (see Risks).

## 2 — `edb0b57a`, the file reference across a queued read (port of `45a1509`)

**What the upstream diff does.** A queued read held only the raw pointer to its `IDStorageFile`, so a
title that released the file right after `EnqueueRequest` — legal: the queue, not the file, holds the
request — could free the object the worker later read from. The queue's own reference is what the console
guarantees, and we were relying on the title keeping the file open.

**Taken, hunk for hunk.** `Command::Read` and `Lane::reads` and `Job.request` carry a `QueuedRequest`
instead of a `Request`. It takes a reference in `new` through `Request::file_source`, which accepts only
a request with no option bits outside `ZLIB|BCPACK` (so memory sources, page sources and the request
kinds that fail before they dereference `source` ride none) and a non-null source; it gives the reference
back in `release_file`, in `Drop`, and — since `Drop` runs wherever the value dies — on the three paths
that drop an unrun request: `close_lane`'s drained commands, `close_lane`'s drained submitted reads, and
`queue`'s drop onto a closed queue. `Deref<Target = Request>` keeps every reader (`staging_bytes`,
`address_destination`, `file_id`, `finish`) reading the request as before.

Three places are about *when*, and all three are upstream's: the worker calls `release_file` after the
phases are taken and before `Lanes::finish` publishes the status entry (a title that polls the entry
cannot see the read complete while our handle is still open); `close_lane` drops its drained requests
after releasing the scheduler lock (so the file's `Release` never runs under it); and `queue`'s
closed-queue path drops the command it was handed.

**Our delta, untouched.** `stats::timed` phases, the store (`file_id` still asks the file's id, now with
a comment saying the reference is what keeps the object alive), the four-class scheduler, hoL bypass,
`LARP_DSTORAGE_PRIORITY`, staging accounting. Our `File` and `Instance<File>` handling is upstream's in
shape — `add_ref_instance`/`release` on the instance's `refs` — so the port needed no bridge.

**The one hunk that did not apply.** Upstream's `read_from` hunk changes the deref target and the SAFETY
comment; ours reads `state.file` where upstream reads `state.reader()`. Only the comment moved
(`QueuedRequest` holds the reference now, the title need not). Behaviour identical.

**Tests.** Both of upstream's, adapted to our fixtures; see the table.

## 3 — `2bb885d7`, a panicking request fails, the worker lives (port of `4c51d53`)

**What the upstream diff does.** `work` ran `execute` and the mip landing unguarded. A panic there killed
the worker with its job still in `running` and its staging still charged: `finish` never ran, the status
entry stayed `E_PENDING`, and `close_lane` waited on `running` forever. Each job now runs under
`catch_unwind` in `run_job`, a panic fails that request, and `finish` runs on every path.

**Taken, hunk for hunk.** `E_FAIL` and `WORKER_PANICKED` (which aliases `E_FAIL`, not `E_INVALIDARG`: a
panic is our fault, not a malformed request); `run_job`, which owns stats-started, the early staging
release for a buffer destination, the landing, the phases, the file release and `finish`, and returns the
lock it leaves held; `execute_guarded` and `landed_guarded` (`AssertUnwindSafe`, an `error!` with the
job's lane, seq and request fields plus `panic_text`, then `WORKER_PANICKED`); `panic_text`. A landing
that panics fails an otherwise successful request. The staging invariant is upstream's: the early
`release_staging` zeroes `job.staging` (so `finish` subtracts nothing) or `finish` subtracts it — never
both. Three tests came with it.

**Our delta, kept.** `run_job` takes our `Lanes::finish(job, result, phases)` shape and so keeps
`stats::finished` (before the pool's lock, as before) and hands the `Split` over with the result — a
panicked request still reports its phases, as `Served::Failed`. The landing's
`stats::timed(Phase::Land, ..)`, which upstream does not have, stays around the call inside the guard, so
a landing that panics is still a landing in the phases' line. The rest of our worker loop (the CPU
handle, the priority call, the start line) is untouched; the loop body is now one `run_job` call.

**Adaptation to the fixtures.** Upstream's test `Scheduler` has a `workers_started` field ours does not;
the fixture here is three fields. Nothing else in the tests changed.

**What the tests cannot show.** A panic in a *worker thread* needs the pool to be running under a Lanes
job (a real title run, or a launch); these tests call `run_job` on the test thread with `catch_unwind` in
place, which is the logic under test but not the thread topology. No test asserts that a panicked request
leaves the pool's other workers alive.

## Tests

| test | file | what it asserts |
|---|---|---|
| `a_past_eof_file_read_fails_without_allocating_source_size` | `dstorage.rs` `queue_tests` | upstream's: a 5-byte file asked for `offset 2, source_size u32::MAX` is `END_OF_FILE` through both `read_file_bytes` and `read_source`, and `offset 1, source_size 4` still reads `b"ello"` — the check rejects the range, not the read. |
| `file_read_completes_after_title_releases_file_handle` | `dstorage.rs` `queue_tests` | upstream's: a read enqueued on a file whose only other reference is dropped before `Submit` still completes `S_OK` with the right 32 bytes, and the file deletes immediately afterwards — our `open_file` shares `FILE_SHARE_READ` only, so a successful delete proves the worker released the last reference and closed the handle **before** publishing the status entry. |
| `closing_queue_and_closed_enqueue_release_file_reference` | `dstorage.rs` `queue_tests` | upstream's: four drop paths, each read off the file's refcount — `close` on an unsubmitted read (2→1), `close` on a submitted unstarted read (2→1, staged held so no worker can take it), enqueue onto an already-closed queue (stays 1), and memory-source / page-destination / bit-23 requests (stay 1). |
| `a_panicking_execute_fails_the_request_and_frees_its_lane` | `dstorage.rs` `queue_tests` | upstream's, through `run_job` with a panicking `execute`: staging back to 0, `running` empty (what `close_lane` waits on), the status entry written, and its result `WORKER_PANICKED`. |
| `a_panicking_landing_fails_the_request_and_frees_its_lane` | `dstorage.rs` `queue_tests` | upstream's: an `execute` that succeeds and a `landed` that panics still fails the request and frees the lane — the landing is inside the guard, not beside it. |
| `a_job_that_runs_and_lands_reports_success` | `dstorage.rs` `queue_tests` | upstream's control: neither guard turns a good job into a failed one — `S_OK`, staging 0, nothing running. |

The two file-refcount tests need the Windows target (they open a real file through `open_file`, and the
first one leans on `FILE_SHARE_READ`); the panic tests need `Lanes`, `Job` and a hand-built `Scheduler`.
All six were **compiled** with `--tests` and `--tests --features diagnostics`, and none was **run**: this
lane does not run a Windows test binary. What that leaves unverified is stated under Risks.

## Gates measured

The AGENTS.md xwin environment, from the worktree root, `CARGO_BUILD_JOBS=4 nice -n 10`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu cargo check --locked -p larp-hle
--target x86_64-pc-windows-msvc`, on the committed tree:

| shape | result | time |
|---|---|---|
| (default) | exit 0, 0 warnings | 0.03 s (already checked by the run below) |
| `--features diagnostics` | exit 0, 0 warnings | 0.03 s (ditto) |
| `--tests` | exit 0, 0 warnings | 48.3 s — the cold one, 60 crates |
| `--tests --features diagnostics` | exit 0, 0 warnings | 3.6 s |

The tree's first check of the day was the cold one (the worktree had no `target/`), so the four shapes
are all of `larp-hle` and its dependencies built from scratch. No `cargo build`, no release build, no
`make test`, no test binary run.

`python3 -I scripts/check_no_game_data.py` — exit 0. The `tests/test_docs_*.py` suite — see the record's
tail; the doc changes here are this file alone.

## What could not be ported

**Nothing was stopped.** Every hunk of all three commits landed. The only hunk that had to change shape
rather than move verbatim is `45a1509`'s `read_from` hunk, which targets a `state.reader()` we do not
have; the port keeps the behaviour and moves the comment. The `9344c6e` helper asks
`state.file.metadata()` for the same reason.

## Risks

- **The `metadata()` call is now outside the `read` phase.** `read_file_bytes` asks the file's length
  before `read_into` starts the phase's clock, so a plain file read's `read` microseconds no longer
  include one `GetFileInformationByHandle`. Small (a cached stat), but it means a per-read `read` figure
  compared across this commit is not exactly the same quantity.
- **A worked-around contract, not a proven one.** The reference is held from `EnqueueRequest` to the
  moment the worker has finished with the file. If a title releases a file and *deletes* or renames it
  before the read completes, our handle keeps it alive and the delete now fails where before it might
  have crashed the worker — a different failure, in the title's hands, for a case that has not been seen.
- **`close_lane` now drops requests after the lock.** That is the point (a file's `Release` can run
  arbitrary code — our own `drop` of the `std::fs::File`), but it also means a lane's last requests are
  freed without the lock held by `close_lane`, so anything that assumed the lock there would be wrong.
  Nothing does today.
- **`catch_unwind` needs unwinding.** No profile in `Cargo.toml` sets `panic = "abort"`; if one is added
  (a plausible size win), every guard here becomes a no-op and a panicking request kills its worker
  again, silently. `dev`, `release`, `diag` and `tracy` all unwind today.
- **The panic tests do not run.** They are the only thing that would catch a `run_job` that stops calling
  `finish` on some path, and they have never executed. The first run to carry them is the first
  execution; nothing in this lane observed the behaviour.
- **The EOF check reads a length the title can change.** A file that grows or shrinks between the
  `metadata()` and the read is caught by `read_from`'s short-read `END_OF_FILE` as before — the guard is
  an early refusal, not the only one.
- **A panic unwinds through a `stats::timed` span, so one phase figure after it is wrong.**
  `split::boundary` restores the open phase at the end of `timed`, and a panic skips that restore: the
  phase that was open when the panic happened keeps the clock until the next `timed` call closes it, so
  that one sample is inflated (the panic itself plus the gap to the next call). Bounded — one stretch,
  self-healing at the next boundary — and visible beside the `dstorage: request panicked` ERROR line, but
  a reader comparing a window's `by phase` figures across a panic is comparing one bad sample. Making
  `timed` unwind-safe is a `stats.rs` change this lane did not make.

## Next drive's reading

Four lines, in this order, on the first release run that carries these commits:

1. **`dstorage requests, last N s: … failed N`.** This is where the two failure fixes show. Before, a
   refusal past EOF read as a failed request with the size already spent; now it is `END_OF_FILE` with
   nothing allocated, and a worker panic reads as `E_FAIL` with one `dstorage: request panicked; failing
   it and keeping the worker` ERROR line naming the lane, seq and the request. If `failed` rises with no
   such line, the refusal is the range check, not a panic — the `warn!` in `fail` carries the offset,
   sizes, tag and name.
2. **`dstorage phases (LARP_STORE_STATS), … us a read; by phase … read N, N (N) …`.** The `read` figure
   is the one this lane nudged: it no longer carries the range check's stat. Compare it against the
   pre-commit floor (1,373 µs a read on the inflate arm, 2,077 on the libdeflate one,
   `2026-12-12-ab-inflate.md`) knowing the quantity moved slightly.
3. **`dstorage streaming (LARP_STORE_STATS), … queue N waiting, N running`.** A worker that died used to
   leave a lane pinned with `running` non-zero and `close_lane` waiting; if that ever happened, this line
   and the queue depth would show one queue frozen while others drain. Worth a glance for that shape now,
   because the fix makes it a failed request instead.
4. **`dstorage pool start (once a run): staging …; N workers …`.** Unchanged by this lane, and the line
   that confirms the pool came up at all — the panic fix changes who survives a bad request, not how many
   workers there are.
