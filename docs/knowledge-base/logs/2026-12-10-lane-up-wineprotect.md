# Lane U — upstream `14f5212c`: under Wine `protect` guards a run's views only, so a stack is never made read-only

Imported onto `master` `032f0e15` in its own worktree. Branch `lane/up-wineprotect`, worktree
`worktrees/up-wineprotect`. Upstream `larpcity/main` `14f5212c` ("fix(gpu/watch): under Wine, leave
memory that is no view writable when a run is guarded (#5414)") applied with `git cherry-pick -x`,
one file, `+208/-1`, no conflicts and no adaptation:

| commit | what |
|---|---|
| `afb23318` | this lane's test alone, first: `a_guarded_run_into_other_memory_leaves_that_memory_writable_under_wine` — the dispatcher, not `protect_views`, is what it pins (Wine only; returns early elsewhere). |
| `2ac5d811` | the cherry-pick of `14f5212c`: `crates/larp-gpu/src/watch.rs`, `+208/-1` — `Piece`/`piece_of`/`block_runs`/`pieces`/`protect_views`, `protect` split into a `on_wine()` dispatcher plus `protect_run` (the old body, unchanged), three tests. |

**Fidelity, measured.** This tree's `watch.rs` was byte-identical to upstream `14f5212c^` except two
uses of `crate::record_stats::watch()` (this tree has no `record_stats`), which this commit does not
touch. After the cherry-pick, our file differs from upstream's post-commit file in exactly those two
deletions plus this lane's test: **every hunk and every test arrived, nothing dropped, nothing
adapted.** `git show 14f5212c` and `git show 2ac5d811` are the same +208/−1 over the same parent region.

## What the change does

- **`guard` asks about a range's first pages, not its tail, and not at all when the first block is
  already known** (`watch.rs:803`): `if !in_views && !g.protected.contains(&first) && !g.absent.contains(&first)`
  skips the `is_view` question. So `guard` can hand `protect` a block range whose tail is committed
  memory that is no view.
- **The old `protect` made every block of the range read-only** where `VirtualProtect` succeeded —
  and it succeeds on committed private memory: a thread's stack, a heap the title gave back. A
  read-only stack ends the process at that thread's next `push`. `protect` is now that function
  under the name `protect_run` (`watch.rs:1066`), body byte-identical to before, reached only off Wine.
- **Under Wine `protect` asks the system what each region is** (`pieces`, `watch.rs:999`;
  `block_runs`, `:978`; `piece_of`, `:962`) and guards only the runs that are a view or a hole
  (`protect_views`, `:1031`). Committed memory that is no view keeps its protection and is in no
  set of the guards'; a `tracing::warn!` names it the first four times.
- **A 64 KiB block two regions share is the kind that sorts later** in `Piece` (`Hole < View < Other`),
  so a block with any page of other memory in it is not touched at all. Blocks no region names are
  holes, so `protect_run` still tries them and still notes the uncommitted ones absent.
- **A failed `VirtualQuery` counts the rest of the range as other memory** (left alone). That
  degrades to "reported written on every asking" rather than "missed": a block never enters
  `g.clean`, so `missing_runs` (`guard_view_locked`, `:826`) puts it in `written` each time and the
  caller copies. Costs copies, not correctness.

## Where our stack takes it

- **The Wine branch, and it is live.** `crate::host::on_wine()` (`host.rs:14168`) is
  `ntdll`'s `wine_get_version`, true under Proton, so on this box `protect` → `protect_views`. The
  guard path is entered from `writes` (`watch.rs:434`) when `GetWriteWatch` fails on the range —
  i.e. for a view or a range across reservations — at `:498`, and `LARP_GUARD_HOT` defaults to 20 ms
  under Wine (`:585`), so the guards are on by default here, not behind a switch. This is not a diet
  import: the crash class it closes is reachable on our exact stack.
- **Not inert.** Title memory the guards handle is `MEM_MAPPED`: `is_view` (`:917`) requires it
  before `guard` proceeds, and `xmem` makes those views with `CreateFileMappingW` + `MapViewOfFile3`
  (`crates/larp-hle/src/modules/xmem.rs:1029`, `:1507`), which Wine reports as `MEM_MAPPED`
  (`VMA` from a section). Private allocations and stacks are `MEM_PRIVATE` → `Piece::Other`. So
  `piece_of` distinguishes exactly the two classes it must.
- **The non-Wine path is unchanged**: `protect_run` is the old `protect` body, compared
  character-for-character against `14f5212c^`'s `protect` — identical apart from the four characters
  of the name. The only cost off Wine is one `OnceLock` read in the dispatcher.
- **No other module makes a title range read-only.** `VirtualProtect` outside `watch.rs` in this
  tree is IAT/haptic patching in `larp-hle` and `larp-loader` (`haptics.rs:512`, `windows.rs:377`,
  `callhook.rs:107`, …), byte slots, not guarded ranges. `set_block` (`watch.rs:1170`) is aliases and
  give-back only. So nothing routes around `protect`: the one entry is
  `writes → guard → guard_view_locked → protect`.

## Tests

**Shipped by the import** (`2ac5d811`), three, all in `watch::tests`:

- `only_committed_memory_that_is_no_view_is_other_memory` — the classification table: commit+mapped
  is `View`, commit+private is `Other` (a stack, a heap), reserve (either type) and free are `Hole`.
- `a_block_with_a_page_of_other_memory_in_it_is_other_memory` — `block_runs`: runs of one kind in
  order; a block with a page of other memory in it is `Other`; a hole beside a view in one block
  leaves the block `View` for `protect_run` to try; regions cut to the run; an empty run is empty.
- `a_run_from_a_view_into_other_memory_guards_the_view_alone` — **against real memory**: a file
  mapping view with a `VirtualAlloc`'d private allocation immediately behind it, at a found address
  (reserve both, give back, take again, up to 64 tries). `pieces` says `View` then `Other`;
  `protect_views` notes exactly the four view blocks, `g.clean == g.protected`, `absent` empty, the
  view `PAGE_READONLY`, the allocation still `PAGE_READWRITE` **and still taking a write**. The
  commit message records the mutation: with `protect_run` in `protect_views`' place this fails with
  all eight blocks read-only.

**Added by this lane** (`afb23318`), one:

- `a_guarded_run_into_other_memory_leaves_that_memory_writable_under_wine` — the same layout, but
  through **`protect`**, the dispatcher `guard` reaches: `protect(&mut g, first, first + 8)` with a
  local `empty_guards()`. It pins what upstream's third test cannot — that under Wine our
  `host::on_wine()` selects `protect_views`, and that `protect` itself does not touch the
  allocation — and it is Wine-conditional (`if !crate::host::on_wine() { return; }`), because off
  Wine `protect` is `protect_run` by design. No global `GUARDS` state is touched, so it cannot race
  its neighbours in the same binary.

**Predicted RED, stated exactly** (this lane ran no test binary; the orchestrator measures it on
`afb23318`, before the cherry-pick):

```
thread 'watch::tests::a_guarded_run_into_other_memory_leaves_that_memory_writable_under_wine' panicked at
crates/larp-gpu/src/watch.rs:
assertion `left == right` failed
  left: [N, N+1, N+2, N+3, N+4, N+5, N+6, N+7]
 right: [N, N+1, N+2, N+3]
```

i.e. `protect_run` made all eight blocks of the run read-only — the view's four and the private
allocation's four. Had the set assertion been reached first-and-only it would stop there; the later
`assert_eq!(protection(base + half), PAGE_READWRITE)` would fail with `PAGE_READONLY` for the same
reason, and `((base + half) as *mut u8).write_volatile(1)` would fault if the two assertions were
removed. Green after `2ac5d811`: `4 passed` over the two commits' four tests (`0 filtered out`).

## Gate — run, not predicted

`cargo check --locked -p larp-gpu --target x86_64-pc-windows-msvc`, four ways, from the worktree
root with the brief's `CC_/CXX_/AR_/LINKER/LIB` exports and `CARGO_BUILD_JOBS=2 nice -n 19`:

| invocation | result |
|---|---|
| `cargo check -p larp-gpu` | `Finished` in 12.84 s, no warnings |
| `cargo check -p larp-gpu --tests` | `Finished` in 8.77 s, no warnings |
| `cargo check -p larp-gpu --features diagnostics` | `Finished` in 15.09 s, no warnings |
| `cargo check -p larp-gpu --tests --features diagnostics` | `Finished` in 16.66 s, no warnings |

No `Cargo.toml` change, no new dependency, `--locked` throughout, no cargo while a `gta6-*` unit was
running (`systemctl --user list-units 'gta6-*' --state=running --no-legend` printed nothing before
each run). `rustfmt` was not used as a gate: this file is not rustfmt-clean upstream either (732
diff lines for `--check` on upstream's own post-commit file), so the added lines follow the file's
hand-wrapping like `14f5212c`'s do.

**Pre-existing failure, named, not mine:** `python3 -I tests/test_docs_cli_flags.py` fails on this
lane's base `032f0e15` — `docs/knowledge-base/logs/2026-12-10-imports-and-runs.md:92 --tests`. Master
moved to `87733976` ("`--tests` joins the foreign flags") after the worktree was cut, which is the
fix; merging picks it up. Every other docs gate and `scripts/check_no_game_data.py` pass on this tree.

**The orchestrator's test gate** (a Windows binary runs only under Wine, and only they run it):

```sh
cd /home/manse/A.Projects/GTA6-Emulation/LeoTux/worktrees/up-wineprotect
… # the brief's exports, plus the vkd3d-proton prefix/runners used by the lane gates
CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER=wine CARGO_BUILD_JOBS=2 nice -n 19 \
rustup run 1.98.1-x86_64-unknown-linux-gnu cargo test --locked -p larp-gpu --lib \
    --target x86_64-pc-windows-msvc -- --test-threads=1 watch::tests::
```

Pass shape: master's serial total **+4 passed** (`only_committed_memory_…`,
`a_block_with_a_page_of_other_memory_…`, `a_run_from_a_view_into_other_memory_guards_the_view_alone`,
`a_guarded_run_into_other_memory_leaves_that_memory_writable_under_wine`), the same failure names as
master, 0 failed. The first three are pure-memory tests plus one real mapping; the fourth is real
memory and skipped-as-pass only on native Windows.

## What it does not fix, and what it can cost

- **Already-guarded blocks are untouched.** A block this layer made read-only and that the title
  later gave back without the runtime's remap notification (`title_memory_remapped`) stays read-only;
  only *unguarded* ranges are questioned. The fix closes the reachable class (a range guarded again
  over an address that has become a stack), not every "read-only over reused memory" shape. This is
  the change's boundary, and it is the reason the commit is scoped to `protect`.
- **A mixed block is never guarded.** A 64 KiB block shared between a view and private memory is
  `Other` and left writable. Reporting is unaffected — it never enters `g.clean`, so each asking
  reports it written and the caller copies — but the fault-based detection in that block is gone.
  Cost: a copy per asking, not a stale read.
- **The private tail of a guarded range is reported written every asking** (it is in no set), so a
  range that keeps crossing into other memory copies its tail repeatedly. Conservative and bounded
  by the range, and much cheaper than a dead thread.
- **One extra system call per guard, on the Wine path.** `pieces` issues a `VirtualQuery` per region
  before the `VirtualProtect`: about double the calls in the `guards: protect blocks` zone, counted
  as `query` in the `vmcalls` diagnostics line and inside `copystat::C::GuardUs`. Under Wine every
  such call takes the process's one memory-map lock (`vmcalls.rs` module doc), so this is the number
  to read in a diagnostics run: `query` should rise by roughly the `protect` count and `GuardUs`
  with it. If a frame's `guards` share grows materially, that is this import's cost, not a
  regression the guards' logic hides.
- **Allocation under `GUARDS`.** `block_runs` allocates one byte per block of the run, under the
  guards' lock. `guard_view_locked` already allocates there (`written`, `missing_runs`), and
  `protect_run`'s fallback already calls `VirtualQuery` there (`uncommitted_end`), so no new lock
  order and no new allocation class.
- **Docs: none.** No switch, no environment variable, no CLI flag — the behaviour follows
  `on_wine()` and the existing `LARP_GUARD_HOT` default. Nothing user-visible changed, so no row was
  added anywhere, and no documentation file is touched by either commit.

## Unverified

- No test binary was run here (hard rule: a Windows test binary under Wine is the orchestrator's),
  so the four tests are compiled, not executed, and the RED above is predicted from reading, not
  measured.
- Whether a run of ours has actually hit the crash this closes is **not** established: no log in
  `docs/knowledge-base/` or `run-dirs/` names a read-only stack or a `guards: protect` fault. The
  claim made here is that the path is live and unguarded by any switch, not that we have observed
  the death.
- The cost figures are reasoning from the call sites, not a measurement.
