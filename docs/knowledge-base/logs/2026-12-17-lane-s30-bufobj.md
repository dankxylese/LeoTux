# Lane s30-bufobj — the buffer objects open-uses loop: its own stage row, dedupe before the class check

Branch `lane/s30-bufobj`, worktree `worktrees/s30-bufobj`, cut at master `3ebd9509`.
Task: `run-dirs/fleet/2026-12-17-gap-defaults-dig.md` §(c) and §(d) lever 3 — the
gap-defaults dig bills `texture_send / other` 0.47–0.58 ms of the 4.77 ms prepare to the
per-list buffer-object loop at `host.rs:12492-12512` (it runs after `to(TextureSend)` at
`:12480` and before `to(CardBefore)` at `:12553`). The lever: instrument the loop as its
own named `Place` first, then dedupe it per submission before the class check if the
answers are pure within one submission.

Nothing was launched: no game run, no Wine, no Windows test binary. `TODO.md`, the work
register, the tracker and `performance.jsonl` are untouched; nothing merged or pushed; no
game data in any file here or in the diff. `systemctl --user list-units 'leotux*'
--state=active --no-legend` was empty before every cargo command below.
`crates/larp-shader` and `shader_cache.rs` are untouched (no shader-cache key moves).

## 1. What changed

### The instrument (commit `6ce69d82`, test first in `93bc7e65`)

- **`Place::BufObjUses`**, a top-level stage, row `submit: bufobj uses`: declared after
  `TextureLinger` and before `SmallSend` (the order it runs in), in `Place::ALL`,
  `Place::name` and `of`, with **no parent** (`part_of` falls through to `None`) and no
  glue list — it is not texture work and nothing charges it to `texture_send`, so the
  send's row becomes its own work and `texture_send / other` its glue (the row the dig
  expected to clean up).
- **`host.rs`**: `crate::submitzones::to(crate::submitzones::Place::BufObjUses)` right
  before the `sent_objects` set (line 12493), closed by the existing
  `to(Place::SmallSend)`. The loop (each list's `take_open_uses()`, each open use's
  `in_class()` and `object_written()`) and the diagnostics-only
  `crate::bufobj::check::sweep()` after it sit inside the new stage. No behaviour change.
- The table test `the_buffer_objects_loop_is_a_stage_of_its_own_and_not_the_sends` pins:
  the name, `part_of() == None`, `parts(..).is_empty()`, not in `SEND_PARTS`,
  `whole_root(..) == None`, and the stage line's arithmetic (with `texture_send` 0.35
  and its six parts 0.23, the send's `/ other` is 0.12 and the loop's 0.50 is a row
  beside it, the total 0.85 counting it once).

### The dedupe (commit `92eee901`)

- The per-submission set (`seen_objects`, the old `sent_objects`) now records **every**
  open-use object of the submission **before** the class check: `in_class()` runs once
  per object per submission, not once per open use, and still gates `lock_event`,
  `object_written` and `sent_at_submission` on the first visit only.
- **Purity verified in the tree** (so the reorder is semantically safe):
  - `Object::in_class` is `left == 0` (`bufobj.rs:203`), and `left`'s only writer is
    `Object::leave` (`compare_exchange(0, why)`, one way — nothing puts an object back
    in the class: `bufobj.rs:216-219`).
  - Nothing the loop calls leaves the class: `bufobj::lock_event` is
    `events.fetch_add(1)` (`bufobj.rs:979-981`); `shadow::object_written` reads the
    `buffers()` map and queues an upload through `owned_upload` (`shadow.rs:3856-3872`,
    `4061-4162`), touching neither `object.left` nor the map's entries;
    `bufobj::sent_at_submission` adds counters; the diagnostics-only `barriers::submitted`,
    `bufobj::submitting` and `check::sweep` leave no object either. `take_open_uses` only
    `mem::take`s the list's `Vec` (`host.rs:14646-14648`). So an object's class answer is
    constant within the submission; a later use would read the same value the first visit
    already acted on (or skipped).
  - `object_written` is **not** repeatable — it queues the object's bytes in
    `OWNED_SENDS` — which is why the dedupe sits before both the class check and the
    upload, keeping the upload to once a submission however many lists used the object.
  - Review follow-up (`07ec563c`, test first in `5a9754fa`): the set is now
    `SeenObjects`, a `HashMap<*const Object, Arc<Object>>` that keeps a
    reference to every object it visited for as long as the submission's loop
    lives, so an out-of-class object freed between two lists cannot have its
    address taken by a new object the set would then skip (the raw-pointer
    ABA the old `sent_objects` had, on a smaller population). Behaviour is
    unchanged: first visit per object, class check and upload once as before;
    the held references drop with the set at the end of the stage. The host
    test `seen_objects_tests::the_seen_objects_set_visits_once_and_holds_the_objects_it_saw`
    pins the once-per-object visit and that the set holds the object until it
    drops (Windows binary, owed to the Wine gate; at `5a9754fa` the Windows
    tests check failed with E0432, `unresolved import super::SeenObjects`).
- **Finding, for the next dig** (in the commit message too): in this tree
  `Object::in_class()` in that filter is the object's own atomic `left` load
  (`bufobj.rs:203`), **not** the `finals` `RwLock` the dig attributed to it
  (`finals.rs:318-320, 360-370` is the finals table's own `in_class`, a different class,
  called from `mips.rs:2261`). The `RwLock` read per object is inside
  `shadow::object_written`'s `shadow::buffers()` (`shadow.rs:3572-3580`), which already
  ran once per unique in-class object through the old `sent_objects`. So this dedupe
  removes only the per-duplicate-use atomic load inside the filter; the row's remaining
  time is `take_open_uses` (a `deferred` `Mutex` take and the `Vec`'s `Arc` drops per
  list) and the per-object `object_written` (`buffers()` range scan + `owned_upload`,
  which copies the object's bytes). The dig's "confirm" (`submit: bufobj uses` ≤ 0.15 ms)
  and its "falsify" (the split puts the 0.50 in `take_open_uses`) are both still open to
  the run; this lane claims only that the instrument splits the 0.50 out of
  `texture_send / other`.

## 2. Commits

Counts read from `git show --stat` at the commits themselves.

| sha | subject | files and counts |
|---|---|---|
| `93bc7e65` | `test(larp-gpu): pin the buffer objects loop's own stage row, not texture_send's` | 1 file, **32 insertions(+)** — `submitzones.rs` +32 (the table test only) |
| `6ce69d82` | `feat(larp-gpu): the buffer objects open-uses loop is its own submit stage` | 2 files, **13 insertions(+), 1 deletion(-)** — `host.rs` +3/-1 (`to(Place::BufObjUses)` and its comment), `submitzones.rs` +10 (the variant, `ALL`, `name`, `of`) |
| `92eee901` | `perf(larp-gpu): dedupe the buffer objects loop before the class check` | 1 file, **13 insertions(+), 3 deletions(-)** — `host.rs` (the set before the class check, the loop body, the comment) |
| `6f1aaefb` | `docs(knowledge-base): the record for lane s30-bufobj` | 1 file, **179 insertions(+)** — this record |
| `5a9754fa` | `test(larp-gpu): the seen-objects set holds the objects it visited` | 1 file, **30 insertions(+)** — `host.rs` (the `seen_objects_tests` module only) |
| `07ec563c` | `fix(larp-gpu): the seen-objects set holds each object it visited` | 1 file, **26 insertions(+), 2 deletions(-)** — `host.rs` (`SeenObjects`, the loop's call, the comment) |
| this file's commit | `docs(knowledge-base): fix the record's probe quote and pin the docs gate` | 1 file, this record |

## 3. The RED

`larp-gpu`'s tests are Windows binaries and a lane may not run them. To execute the
table tests for real on the host, `crates/larp-gpu/src/submitzones.rs` verbatim is
compiled by the host `rustc --edition 2024 --test` against small stubs (scratch, outside
the tree, `~/.hermes/cache/scratch/s30-bufobj/`): a `larp_tracy` stub (`connected()`
false, `Zone::off/at/text`, `location!`/`zone!`), a `tracing::info!` stub, and
`crate::cardzones::times() -> false`, `crate::host::{now_us, submitting_tid,
set_submitting_tid}`, `crate::stall::thread_id`, `crate::frame::current`. The module's
own tests run unmodified (`34 passed; 0 failed` at master `3ebd9509`).

At `93bc7e65` (the test-first commit, variants not yet added) the probe does not
compile — the predicted RED (the probe is `main.rs` with the two stub crates given to
`rustc` as externs, edition 2024, test harness; the full command line is in the scratch
dir, not quoted here — see §4 for why):

```
error[E0599]: no variant or associated item named `BufObjUses` found for enum `submitzones::Place`
   --> submitzones.rs:1342:27 ... (x6: lines 1342, 1343, 1344, 1345, 1346, 1358)
error: aborting due to 6 previous errors
```

At `6ce69d82` and at head:

```
test result: ok. 35 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.07s
```

The Windows test binary (the real `submitzones` tests plus the manifest guard tests) is
owed to the Wine gate.

## 4. Gates

Environment exactly as the common brief (`x86_64-pc-windows-msvc`, `clang-cl-xwin`,
`llvm-lib`, `lld-link`, `LIB` from `~/.cache/cargo-xwin/xwin`, `CARGO_BUILD_JOBS=1`,
`rustup run 1.98.1-x86_64-unknown-linux-gnu`), from the worktree root, no `leotux*` unit
active:

| gate | result |
|---|---|
| `cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc --tests` | exit 0 at head `07ec563c`: `Finished dev profile ... in 22.33s`; 0 warnings |
| same with `--features diagnostics` | exit 0 at head: `Finished ... in 31.46s`; 0 warnings |
| `cargo check --locked -p larp --target x86_64-pc-windows-msvc --tests` | exit 0 at head: `Finished dev profile ... in 23.52s`; 0 warnings (`grep -c '^warning'` = 0) |
| same with `--features diagnostics` | exit 0 at head: `Finished ... in 23.47s`; 0 warnings (`grep -c '^warning'` = 0) |
| host `rustc --edition 2024 --test` probe of `crates/larp-gpu/src/submitzones.rs` | 34 passed at base; RED (E0599 x6) at `93bc7e65`; **35 passed, 0 failed** at `6ce69d82` and head |
| docs: `for t in tests/test_*.py; do python3 -I "$t"; done` | **at `6f1aaefb`: FAILED** — `test_docs_cli_flags.py::test_docs_name_existing_flags`, `('docs/knowledge-base/logs/2026-12-17-lane-s30-bufobj.md:105', 'extern option')`: the record quoted the probe command with its literal `rustc` option; that test reads `git ls-files`, and the earlier green run had been taken before the record was tracked, so it never saw the line. The quote is paraphrased in §3; re-run on the tracked tree at this commit's parent (`07ec563c` with the edited record): **11 files, all OK** |
| `python3 -I scripts/check_no_game_data.py` | exit 0 at head |

**Not verified here (owed to the Wine gate):** all of `larp-gpu`'s Windows unit tests,
including the new `submitzones::tests::the_buffer_objects_loop_is_a_stage_of_its_own_and_not_the_sends`
and the existing table consistency tests; the `cargo check` arms prove the tree
compiles on the Windows target but no test binary was run. No game run was possible, so
every timing below is **owed**.

## 5. What the next dense run must show (owed to the orchestrator)

Same route and defaults as `dense-default-1` with `LARP_CARD_TIMES=1 LARP_STALL_S=1`:

- a new `submit: bufobj uses` row in the stage line of the 1 s `submitzones` rows, and
  `texture_send / other` at ≤ 0.05 ms (it was 0.47–0.58 ms, and `texture_send` itself
  0.74 ms with real texture work 0.19);
- the sum of `texture_send` and `submit: bufobj uses` equals the old `texture_send`
  figure (~0.74 ms), i.e. nothing was lost from the accounting and the prepare total
  did not move from the instrument alone;
- the dig's expectation: `submit: bufobj uses` ≤ 0.15 ms and `preparing` −0.35 ms. If
  the row reads ~0.40–0.50 ms instead, the dedupe bought little (as §1's finding says it
  may: the per-use call removed is an atomic load, and the time is in `take_open_uses`
  and the per-object `object_written`), which is the dig's falsify branch — then the
  lever is the list's deferred storage / the per-object `buffers()` read, not this
  dedupe;
- correctness: `LARP_FEED_CHECK=1` (if used) clean and the buffer-object counters
  (`bufobj` line: objects that left the class, uploads, sent-at-submission) unchanged in
  shape from `dense-default-1` — the upload set per submission must be identical.

## 6. For the verifier

- `Place::BufObjUses` left `part_of` to `None` deliberately (a top-level stage, not a
  `SEND_PARTS` member), so `texture_send`'s row no longer contains the loop and
  `texture_send / other` is the send's glue alone. If the intended shape was a part of
  `TextureSend` (row `submit: texture_send / bufobj uses` charged up the chain), say so:
  it is a five-line table move, but the dig asked for the loop "out from under
  TextureSend" and expected the row named `submit: bufobj uses`.
- The `to(Place::BufObjUses)` call is inside the `Host::submit` submission-lock scope,
  between `to(TextureSend)` and `to(SmallSend)`; it has no host test (no `Host` without a
  D3D12 device), so the wiring is checked by reading the diff.
- Commit `92eee901` reorders the dedupe before `in_class()`, and `07ec563c` makes the
  set hold each object it saw (`SeenObjects`, a `HashMap<*const Object, Arc<Object>>`):
  confirm the purity argument (§1) holds and that holding the object's `Arc` until the
  end of the stage (still inside the same submission) is acceptable.
- Run the Windows `larp-gpu` tests at the Wine gate: 35 submitzones tests expected (34 +
  the new one), the manifest guard tests, and the new `seen_objects_tests` (1 test).

## 7. The verifier's verdict and this follow-up

Fresh-context verifier on the first head (`6f1aaefb`): **FAIL**, one substantive item
and one suggestion; everything else clean.

- **Substantive (fixed in this commit):** the docs gate was red at `6f1aaefb` while §4
  claimed it green. The record quoted the `rustc` probe command with a literal option
  that no source file names; `tests/test_docs_cli_flags.py` requires every flag in
  tracked Markdown to appear in a tracked source file, and it reads `git ls-files`, so
  the green run recorded before the record was committed had not seen the file. §3 now
  paraphrases the probe, §4 states the failure and the re-run, and the docs tests were
  re-run against the tracked tree before this commit (all 11 OK).
- **Suggestion (done, `07ec563c` with its test first in `5a9754fa`):** the dedupe set
  held raw pointers without owning the `Arc`s, so an out-of-class object freed
  mid-submission and a new object reusing its address could be skipped (ABA; the old
  `sent_objects` had the same exposure on a smaller population). `SeenObjects` now keeps
  the object per address (`HashMap<*const Object, Arc<Object>>`) until the stage ends; a
  host test pins the once-per-object visit and the holding (Windows binary, owed to the
  Wine gate).
- **Confirmed by the verifier:** the dig contradiction (`Object::in_class` is the
  `bufobj.rs:203` atomic `left == 0`; the `RwLock` is in `object_written`'s
  `shadow::buffers()`; the digest's attribution to `finals.rs` is wrong), no `leave` path
  inside the loop, the host probe sequence 34 → E0599 ×6 → 35 passed, the table tests,
  the commit table counts and the record's other claims.
