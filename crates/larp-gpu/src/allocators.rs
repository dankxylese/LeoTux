//! The host's command allocators, shared by the lists a thread records one
//! after another in a frame.
//!
//! D3D12's rules: an allocator backs any number of lists, but only one of
//! them may be recording at a time; it may be reset only once the card
//! runs no list recorded from it; a list may be reset onto any allocator of
//! its type once it is closed, its earlier submission still running or
//! not. Its memory grows with what is recorded and is reused, not given
//! back, at its reset.
//!
//! Under Wine, vkd3d-proton retains command buffers across resets. RADV
//! can keep each buffer's peak allocation in VRAM. Over a long session,
//! heavy lists eventually grow every allocator in the pool. Release an
//! idle allocator after [`RETIRE_AFTER_WINE`] resets to return that memory,
//! at most once per frame. Native Windows keeps allocators indefinitely.
//! `LARP_ALLOCATOR_RESETS` overrides either default, with zero disabling
//! retirement.
//!
//! So an allocator is taken by a thread for the frame (`crate::queue`'s
//! presents) it is taken in, and every list that thread opens in that frame
//! records from it while no other list is recording from it (a second list
//! the thread has open at the same time takes a second allocator). Each
//! list opened on it holds a [`Lease`] until its recording is done with:
//! the list is opened again (its submission has finished by then), given
//! back once its flight has landed, or dropped. When the frame has moved on
//! and every lease is back, the allocator is reset and returned to the
//! thread that created it (or dropped if that thread has ended, or if that
//! thread already keeps [`HOME_MOST`] reset allocators of its kind). Keeping
//! reset allocators affine to their thread prevents a thread that records
//! dozens of lists a frame from rotating its allocators into lighter
//! threads' pools and inflating every pool's command-buffer high-water
//! mark. The lists the card may still run hold their
//! leases, and only those: that is what keeps an allocator from being reset
//! under them, whichever thread recorded, submitted or landed them.
//!
//! The two rules have two guards and they are not the same one. A list that
//! is recording is what [`claim`] refuses: one recorder at a time. A list the
//! card may still run is what a [`Lease`] holds: it is given back by the
//! landing of that list's flight and by nothing else, and [`reset_if_safe`] —
//! the only call into an allocator's `Reset` in this crate — resets nothing
//! while one is out. The `recording` flag says nothing about the card and must
//! not be read as if it did (vkd3d-proton's own guard is the same one:
//! `d3d12_command_allocator_allocate_command_buffer`, `command.c:2231`).
//!
//! # Which allocator an open takes, and what the open costs
//!
//! An open wants a pool that holds the command buffers of the lists it has
//! already run. `ID3D12CommandAllocator::Reset` is the call that puts them
//! back (`d3d12_command_allocator_reset_command_pool`, `command.c:2506-2546`),
//! and the list's own `Reset` then takes one of them instead of asking the
//! driver for a `VkCommandBuffer`
//! (`d3d12_command_allocator_allocate_vk_command_buffer`, `command.c:2196-2219`).
//! That driver call is where a wait for the card lands: the 1,236 ms
//! `list.Reset` of the 2026-12-12 record (run `play-1212f`) was one open, made
//! on the thread that held the submission lock while the card was a second
//! behind — and every list the pool had recorded was still on it.
//!
//! # What the layer cannot see: whether a reset it asked for was made
//!
//! `vkd3d-proton`'s `d3d12_command_allocator_reset_command_pool`
//! (`command.c:2506-2547`) returns **`S_OK` without resetting** when a
//! submission that references the allocator is still outstanding in its own
//! bookkeeping (`command.c:2949-2963`) — its fence worker's callback, which is
//! a different moment from our own landing — and our `Reset` answers that
//! `S_OK` unchanged. So [`reset_if_safe`]'s check (an `Err`) sees no failure,
//! the reset is counted, and `dirty` goes false on a pool that is empty. There
//! is no readback: what vkd3d knows of it lives in its own private store
//! (`command.c:2890-2903`), not in anything an app can query.
//!
//! Two consequences, and they are the line's own wording. The reset figure is
//! **resets asked**, never resets proved. And a landed open is an open onto a
//! pool we *believed* clean: the only driver calls in its region are
//! `vkAllocateCommandBuffers` and `vkBeginCommandBuffer`
//! (`command.c:2196-2219`), which a pool that was actually reset does not pay,
//! so the longest landed open — [`line`]'s *the longest open onto a pool we
//! believed clean*, timed by [`note_clean`] — is the evidence a skipped reset
//! would show. The other detector is vkd3d's own `ERR` on that channel, which
//! prints nothing unless `VKD3D_DEBUG=err` is set ([`start`] says so at the
//! top of a run).
//!
//! So an open takes its allocator in this order ([`choose`]), and the line
//! says which it was:
//!
//! 1. One of the thread's own that has landed — its *kept stock*, the
//!    [`Home`] pool. Nothing recorded from it is on the card, so its pool was
//!    reset when it landed and a second reset here is not needed; asking is
//!    one atomic load and no member of the set is read, which is what makes
//!    the steady state's open two uncontended locks and no scan. A lease is
//!    given back by the landing and by nothing else, so a pool is in a home
//!    exactly when every list of it has landed.
//! 2. Else a member of the thread's set whose every list has landed: the same
//!    case, found in the set because a flight landed mid-frame and the pool
//!    has not been returned yet. Its pool is reset on the spot — a call that
//!    waits for nothing — so the list's own `Reset` takes a command buffer out
//!    of it and asks the driver for nothing.
//! 3. Else one more allocator, while the ceiling leaves room ([`MOST_ALIVE`]):
//!    a new one, or one this thread's home kept reset. Growing costs a
//!    `CreateCommandAllocator` and one pool's worth of command memory;
//!    sharing a pool with lists on the card can cost a wait for the card,
//!    which is the trade this module makes.
//! 4. Else — the ceiling reached — the allocator of the thread's with the
//!    fewest lists still out, which is the one most likely to have landed what
//!    it holds. This is the only open that can wait for the card, and it is
//!    counted and named for it ([`Where::Shared`], [`line`]), so a run proves
//!    it either did not happen or where it did.
//! 5. A set every member of which a list is recording on takes a new allocator
//!    whatever the ceiling says ([`Where::Forced`]): a list cannot wait for an
//!    allocator, and [`claim`] never hands one to two recorders.
//!
//! # The supply, and why the ceiling is that number
//!
//! **One allocator a list in flight.** A pool cannot be reset while anything
//! recorded from it may still be on the card (that is the [`Lease`]), and one
//! that is not reset hands the next list's `Reset` an empty set of command
//! buffers — the driver allocation the 1,236 ms waited in. So a pool serves
//! one list, sits out the 2–3 frames that list is in flight, and serves the
//! next only once it has landed: the supply a frame needs is the frame's
//! lists times the frames in flight. Both figures are measured, not chosen:
//! **588** lists opened in the busiest frame of the merged tree's first run —
//! the figure its own line printed, `the most opens in one frame 588 of 300
//! direct`, over 2,512 one-second windows and 81,523 frames that read a mean
//! of 226.1 opens a frame
//! (`run-dirs/leotux-645cc19/home/fourlanes-2.play.log`) — and a list's lease
//! comes back 2–3 frames after it was taken. [`MOST_ALIVE`] is 588 × 3 =
//! **1,764** for the direct kind and 16 × 3 = 48 for the copy queue's (its own
//! line reads 8.04 lists a frame on average, 10.7 at its most, and its
//! per-frame peak in the merged run 11 of 16), per kind because a copy list
//! cannot use a direct allocator: one allowance shared by both let a full
//! copy queue spend the direct lists' supply, and the 2026-12-12 run shows
//! exactly that — 81 alive over a cap of 64, after which no open could grow
//! again for the rest of the run and 218 opens a frame took the share path.
//!
//! **The 300 that preceded this was a window mean, and the merged run
//! falsified it.** A window's `opens a frame` is the mean of the 30–60 frames
//! inside it, so a frame above it is the ordinary case rather than a
//! contradiction — the previous derivation read 297.9 as the maximum and took
//! 300, which was 0.7% of headroom over a figure that never bounded a frame.
//! The merged run printed the bound, and the supply under it: 588 in one
//! frame, 152 of its 2,512 windows holding a frame over 300, `alive` at 1,007
//! of 900 direct (1,022 of 948 with the copy queue's) — 74 pools the forced
//! path had to make *past* the ceiling, because nothing of the thread's could
//! be shared — and the share path at 2 opens a frame in 2,149 of the windows.
//! A mean is the wrong figure for a supply for a reason the run states
//! itself: **0 of its 2,512 windows paired
//! a share with an `alive` below the ceiling** — a share is chosen only when
//! there is no room to grow ([`choose`]), so a ceiling under the demand is the
//! share path in every burst, and a ceiling over it is zero.
//!
//! The ceiling is a count, not bytes: the layer cannot read a pool's
//! command-stream memory (`crate::made::at(…, 0)` charges it nothing), and a
//! pool's memory is proportional to the lists recorded into it — so the pools
//! alive are what bounds the total, and the ceiling is stated with its
//! arithmetic. **In bytes, as the estimate it is:** at 64 KiB a pool — a RADV
//! command pool's order of magnitude, which this layer cannot read —
//! 1,812 pools (1,764 direct + 48 copy) is **≈113 MiB**, against a process the
//! merged run read at 8,979 MB and a mip store at 1,736 of its 2,048 MiB. And
//! it is a bound, not a reservation: the run that spent the old ceiling had
//! 1,022 pools alive, ≈64 MiB, because a pool is made only as the working set
//! reaches it. It is exact up to the ceiling: the count is taken before an
//! allocator is made ([`reserve_alive`]) and given back if the driver refuses
//! it, so the line's figure is a bound rather than an estimate — past the
//! ceiling only the forced path grows, and the line counts that overshoot as
//! its own figure. And it is not a promise: past it an open still takes an
//! allocator, on the counted share path (4) or past the ceiling entirely (5),
//! so an arm that reads it as one can see it was not.
//!
//! There is no per-thread count under the ceiling any more. A supply sized to
//! the demand must not have a second, smaller count beneath it: the record's
//! own line shows one thread recording nearly every list of a frame (its set
//! reached the old cap of eight at nine opens a frame, `play-1212g`), so any
//! per-thread figure below the whole supply is the share path again. A
//! thread's set the most is still in the line, as the figure that says
//! whether one thread is holding the supply.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

/// The kinds of allocator: for direct lists (both host queues run them,
/// `crate::queues::COMPUTE_TYPE`) and for the copy queue's.
pub(crate) const DIRECT: usize = 0;
pub(crate) const COPY: usize = 1;
const KINDS: [D3D12_COMMAND_LIST_TYPE; 2] = [D3D12_COMMAND_LIST_TYPE_DIRECT, D3D12_COMMAND_LIST_TYPE_COPY];

/// Which kind of host list an open is made for: what [`split`] counts, so that
/// a run says where a frame's lists come from — the title's own, the layer's
/// own, or one made — rather than having it inferred from the opens alone.
///
/// The order is the order the line names them, and every kind is a place in
/// the crate that opens a list (`crate::host`'s `small_list`, `copy_list`,
/// `open_side`, `make_list`; `crate::list`'s `fresh_list`).
#[derive(Clone, Copy, Debug)]
#[repr(usize)]
pub(crate) enum Opened {
    /// A title list, opened at the `Reset` the title makes on it: one host
    /// list for each of the title's own command lists, one to one.
    Title = 0,
    /// A part of a title list cut at a wait for a memory value, or behind a
    /// bottom-of-pipe write a queue may wait for (`crate::list`'s `cut`,
    /// `end_at_write`): a title list with waits is more than one host list.
    Part = 1,
    /// A title list's prelude: the fills its submission does on the card,
    /// recorded ahead of its draws (`crate::host`'s `prelude`).
    Prelude = 2,
    /// The list behind a submission: the copies back into the textures and the
    /// readback objects the title reads (`crate::copyback`).
    Behind = 3,
    /// A list of the layer's sent ahead of a submission: readback objects'
    /// bytes up, and a title list's waits for earlier work recorded again
    /// (`crate::host`'s `small_list`).
    Ahead = 4,
    /// A copy-queue list: the copies of one send (`crate::host`'s
    /// `copy_send`).
    Copy = 5,
    /// A host list made open: the layer's own lists (`crate::rt`, a capture, a
    /// probe), and a part of a cut list with none idle to take.
    Made = 6,
}

/// How many [`Opened`] kinds there are.
const OPENED: usize = 7;

/// Since the last line: the opens by the kind of host list that made them
/// ([`Opened`]), counted where [`open_with`] counts the open itself, so that
/// the parts and the line's own `opens` figure are the same opens.
static OPENED_BY: [AtomicU64; OPENED] = [const { AtomicU64::new(0) }; OPENED];

/// The lists the title opens **in one frame**: 588, the most any frame of the
/// merged tree's first run opened — the run printed it beside this constant,
/// `the most opens in one frame 588 of 300 direct`
/// (`run-dirs/leotux-645cc19/home/fourlanes-2.play.log`: 2,512 one-second
/// windows over 81,523 frames, 18,435,989 opens, a mean of 226.1 a frame). So
/// 588: the ceiling is the demand no frame of a measured run exceeded, not the
/// average one and **not a window's mean**.
///
/// **Why the 300 it replaced was wrong, since the way it was wrong is the
/// lesson.** 300 came from a window mean — the busiest of 7,623 one-second
/// windows read 297.9 opens a frame — and a window's rate is the mean of the
/// 30–60 frames inside it, so a frame above it was never a contradiction. The
/// next run printed the figure the doc predicted would falsify the constant,
/// and it fired: 588, roughly twice 300, with 152 of the run's 2,512 windows
/// holding a frame over 300. A frame's lists are what an allocator supply has
/// to cover, so the peak is the figure the arithmetic is built on; the mean is
/// printed and is not.
///
/// **What it is not**: a bound on a future run's frames. A frame over 588
/// reaches the ceiling and shares ([`Where::Shared`], counted, named and
/// timed) or, when nothing of the thread's can be shared, grows past it
/// ([`Where::Forced`], counted apart) — it does not reset a pool a list may be
/// live on, so the instrument for the next run is the same clause: `the most
/// opens in one frame N of 588 direct`, and an `N` above the constant is the
/// figure that re-derives it.
const LISTS_A_FRAME: usize = 588;

/// The copy queue's lists a frame: 16, and the merged run's own per-frame peak
/// read **11 of 16** (`the most opens in one frame … 11 of 16 copy`, and the
/// run's figure `the run's 588 and 11`), so the constant holds rather than
/// being re-derived — 11 × 3 = 33 of its 48 allocators. Its window figures are
/// below that peak as well (`host`'s "the copy queue per frame" reads a mean
/// of 8.04 and a most of 10.7 over the earlier run's 7,622 windows), so both
/// instruments put the copy queue an order of magnitude under the direct one.
/// It is not lowered to 11: a ceiling bounds the runs measured, and one scene's
/// copy demand is not all of them.
const COPIES_A_FRAME: usize = 16;

/// The frames between a list's opening and the landing of its flight, as the
/// 2026-12-12 record measures it (2–3; the lease is given back by the landing
/// and by nothing else, `crate::host`'s `FINISHED`). Three, the far end.
const FRAMES_IN_FLIGHT: usize = 3;

/// The allocators alive at once, per kind: **the supply**, one allocator a
/// list in flight — `LISTS_A_FRAME × FRAMES_IN_FLIGHT` = **1,764 direct**, and
/// for the copy queue `COPIES_A_FRAME × FRAMES_IN_FLIGHT` = 48.
///
/// Why the peak frame times the frames in flight, and not fewer: the pools a
/// frame needs are those of every list still in flight — its own, plus those of
/// the two frames before it — so it is a three-frame sum the supply has to
/// hold, and the instrument measures one frame. A sum of three frames, none of
/// which is above the peak, is at most the peak times three: 1,764 is the
/// tightest bound on the sum the measured figure implies, not a margin over it.
/// The run's own numbers say the bound is not slack: `alive` reached 1,022 of
/// 948 — what a mean-sized ceiling does in the bursts, since it is spent, the
/// forced path makes the pools sharing cannot ([`Where::Forced`], 74 here), and
/// the share path is the residual (2 opens a frame, in 2,149 of 2,512 windows)
/// — and a 503-open frame inside a window of 286 a frame implies a three-frame
/// sum near 1,075 if its neighbours were that window's mean.
///
/// The bound survives the per-thread affinity of [`Home`]: a thread can only
/// use the pools it created, so what matters is each thread's own three-frame
/// sum — and the sum of those, over the threads, is bounded by the peak frame's
/// opens times three, because in every frame the threads' opens add up to the
/// frame's own count. The run says the bound is not theoretical: the frame that
/// opened 588 was one thread's (its set reached 586), so one thread's own
/// three-frame sum — 1,758 — is within a handful of pools of the whole ceiling.
///
/// One a list, because a pool a list has closed on cannot be reset until that
/// list has landed (the [`Lease`] rule), and a pool not reset hands the next
/// list's `Reset` no command buffer to reuse — the driver allocation the
/// 1,236 ms of the 2026-12-12 record waited in. So a pool serves one list and
/// sits out the frames that list is in flight: a frame needs its own lists,
/// times the frames in flight, allocators.
///
/// Per kind, because a copy list cannot use a direct allocator: the
/// 2026-12-12 run read **81 alive over a shared cap of 64**, and from the
/// moment the cap was crossed no open of the run could grow again — 218 of
/// 230 opens a frame took the counted share path for the rest of it. Counted
/// apart, a full copy queue cannot spend the direct lists' supply.
///
/// A bound, not a reservation: allocators are made as the working set reaches
/// them (1,764 only if three consecutive frames each open their peak) and
/// then kept, so the memory spent is the lists actually in flight — 1,022
/// pools at this run's high-water, ≈64 MiB at the estimate the module doc
/// states.
///
/// **If a run still shares with `alive` at 1,764, the frames in flight are
/// four, not three** — a pool claimed in a frame whose list lands at the far
/// end of its flight is returned at the frame after that landing, which is one
/// more than [`FRAMES_IN_FLIGHT`] counts — and the constant is 588 × 4 = 2,352
/// on that reading. This run cannot say which: its ceiling was spent for all
/// but 77 of its windows, so its `alive` is the ceiling's own figure plus what
/// the forced path had to add, not a measurement of the demand. The next run's
/// line decides it, and the residue named above is the reading that does.
const MOST_ALIVE: [u64; 2] = [
    (LISTS_A_FRAME * FRAMES_IN_FLIGHT) as u64,
    (COPIES_A_FRAME * FRAMES_IN_FLIGHT) as u64,
];

// The ceiling under the measured demand is the share path in the steady
// state, and this is the build refusing to be that: the merged run's own line
// read a peak frame of 588 direct opens and 11 copy ones, and the arithmetic
// below is the floor. The literals are the point — they are the measurement,
// not the constant, so lowering either constant under what a run printed fails
// the build. It is checked at compile time because a run is too expensive to be
// the first reader of an arithmetic error.
const _: () = assert!(
    MOST_ALIVE[DIRECT] >= (588 * FRAMES_IN_FLIGHT) as u64,
    "the ceiling is under the measured demand: opens will share in the steady state"
);
const _: () = assert!(
    MOST_ALIVE[COPY] >= (11 * FRAMES_IN_FLIGHT) as u64,
    "the copy ceiling is under the measured demand: copy opens will share in the steady state"
);

/// The most reset allocators of one kind a thread's [`Home`] keeps for its
/// later lists: [`MOST_ALIVE`] of that kind, this tree's whole supply. The
/// demand it must not sit under is one thread's own three-frame sum —
/// `LISTS_A_FRAME` (588) opens a frame times `FRAMES_IN_FLIGHT` (3): the
/// 588-open frame was one thread's (its set reached 586, `MOST_ALIVE`'s doc),
/// so a cap under that would drop and make that thread's pools again every
/// frame, undoing the kept stock and the command buffers reset onto it. Above
/// the ceiling's own figure there is nothing to keep anyway; a pool given back
/// past the most is dropped ([`home_keeps`]), counted in [`DROPPED`].
const HOME_MOST: [usize; 2] = [MOST_ALIVE[DIRECT] as usize, MOST_ALIVE[COPY] as usize];

// The cap is not under the supply it exists to keep: the same compile-time
// refusal as the ceiling's own guard above.
const _: () = assert!(
    HOME_MOST[DIRECT] >= LISTS_A_FRAME * FRAMES_IN_FLIGHT,
    "the home cap is under the measured per-thread demand: steady-state allocators will be dropped every frame"
);
const _: () = assert!(
    HOME_MOST[COPY] >= COPIES_A_FRAME * FRAMES_IN_FLIGHT,
    "the copy home cap is under the copy demand"
);

/// Whether a [`Home`] already keeping `kept` reset allocators of `kind` keeps
/// one more: below [`HOME_MOST`] of that kind.
fn home_keeps(kept: usize, kind: usize) -> bool {
    kept < HOME_MOST[kind]
}

/// One thread's reset-and-free allocators, by kind (LIFO for hot reuse): the
/// thread's *kept stock*, and the supply an open is served from in the steady
/// state.
struct Home<T> {
    by_kind: Mutex<[Vec<T>; 2]>,
    /// How many each kind holds, so that an open can ask whether it has stock
    /// without taking the lock: one relaxed load on the open path.
    free: [AtomicUsize; 2],
}

impl<T> Home<T> {
    fn new() -> Self {
        Self { by_kind: Mutex::new([Vec::new(), Vec::new()]), free: [AtomicUsize::new(0), AtomicUsize::new(0)] }
    }

    /// Whether this home holds an allocator of `kind` — the first rule of an
    /// open's order, asked before the thread's set is read at all.
    fn has(&self, kind: usize) -> bool {
        self.free[kind].load(Relaxed) > 0
    }

    /// Keeps `item` for a later [`Home::pop`] if [`home_keeps`] lets it, else
    /// gives it back: the caller drops it once the pool is unlocked.
    fn keep(&self, kind: usize, item: T, free_count: &AtomicUsize) -> Option<T> {
        // The counts are taken under the same lock the vectors are: a `drain_all`
        // on another thread reads a vector's length and subtracts it from the
        // count, so a push whose count landed after that subtraction would make
        // the count disagree with the vector — under-counted, an allocator in
        // the stock that `has` will not offer; over-counted (an `usize` wrap),
        // `has` true for ever, which is the share path for every open.
        let mut by_kind = self.by_kind.lock().unwrap_or_else(|e| e.into_inner());
        if !home_keeps(by_kind[kind].len(), kind) {
            return Some(item);
        }
        by_kind[kind].push(item);
        self.free[kind].fetch_add(1, Relaxed);
        free_count.fetch_add(1, Relaxed);
        None
    }

    fn pop(&self, kind: usize, free_count: &AtomicUsize) -> Option<T> {
        let mut by_kind = self.by_kind.lock().unwrap_or_else(|e| e.into_inner());
        let item = by_kind[kind].pop();
        if item.is_some() {
            self.free[kind].fetch_sub(1, Relaxed);
            free_count.fetch_sub(1, Relaxed);
        }
        item
    }

    fn drain_all(&self, free_count: &AtomicUsize) -> Vec<T> {
        let mut by_kind = self.by_kind.lock().unwrap_or_else(|e| e.into_inner());
        let mut drained = Vec::with_capacity(by_kind[DIRECT].len() + by_kind[COPY].len());
        for kind in [DIRECT, COPY] {
            let q = &mut by_kind[kind];
            self.free[kind].fetch_sub(q.len(), Relaxed);
            free_count.fetch_sub(q.len(), Relaxed);
            drained.append(q);
        }
        drained
    }
}

/// Reset allocators currently held across all threads' [`Home`] pools.
static FREE_COUNT: AtomicUsize = AtomicUsize::new(0);

/// One allocator and what it is used for.
struct Pooled {
    allocator: ID3D12CommandAllocator,
    kind: usize,
    home: Weak<Home<Arc<Pooled>>>,
    /// Its resets since it was made ([`retire_after`]).
    resets: AtomicU32,
    state: Mutex<State>,
}

// SAFETY: D3D12 allocators may be used from any thread; every use of this
// one (a list opened on it, its reset) is claimed under `state` first, so
// two threads never use it at once.
unsafe impl Send for Pooled {}
// SAFETY: as above.
unsafe impl Sync for Pooled {}

#[derive(Default)]
struct State {
    /// Leases out: lists recorded from it since its reset whose recording
    /// is not done with. A lease is given back once its flight has landed,
    /// so `leases == 0` means nothing recorded from it is on the card.
    leases: u32,
    /// One of those lists is recording.
    recording: bool,
    /// In a thread's allocators for the frame ([`Taken`]): lists may still
    /// be opened on it.
    taken: bool,
    /// The last frame a list was opened on it, for the counts.
    frame: u64,
    /// A list was opened on it since its pool was last reset: the pool holds
    /// that list's command buffer, so the next open on it resets it first —
    /// which costs nothing while nothing of it is on the card, and is what
    /// spares the driver an allocation when it is.
    ///
    /// `false` means a reset was **asked for**, not that one was made: an
    /// allocator that answers `S_OK` without resetting (a submission of its
    /// still outstanding in vkd3d's bookkeeping) leaves an empty pool behind
    /// this flag ([`reset_if_safe`], the module doc's "what the layer cannot
    /// see").
    dirty: bool,
}

impl Drop for Pooled {
    fn drop(&mut self) {
        ALIVE_KIND[self.kind].fetch_sub(1, Relaxed);
        COUNTS[ALIVE].fetch_sub(1, Relaxed);
        COUNTS[FREED].fetch_add(1, Relaxed);
    }
}

/// What a list holds of the allocator it was opened on, until its recording
/// is done with: dropped, it gives the allocator back.
pub(crate) struct Lease {
    pooled: Arc<Pooled>,
    /// The list is recording (opened and not closed yet).
    recording: AtomicBool,
}

impl Lease {
    /// The list was closed: the allocator may take another list.
    pub(crate) fn closed(&self) {
        if self.recording.swap(false, Relaxed) {
            lock(&self.pooled).recording = false;
        }
    }

    /// The allocator this lease holds, as the log names one (`crate::cardcalls`
    /// names a reset's the same way): for the device test.
    #[cfg(test)]
    pub(crate) fn allocator_for_test(&self) -> usize {
        self.pooled.allocator.as_raw() as usize
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut state = lock(&self.pooled);
        if *self.recording.get_mut() {
            state.recording = false;
        }
        state.leases -= 1;
        if state.leases == 0 && !state.taken {
            drop(state);
            free(self.pooled.clone());
        }
    }
}

fn lock(pooled: &Pooled) -> std::sync::MutexGuard<'_, State> {
    pooled.state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether `state`'s allocator may be reset now: no list recorded from it is
/// recording, and none the card may still run. A [`Lease`] is given back by the
/// landing of its list's flight and by nothing else, so `leases == 0` is that
/// second half; it is the lease, not `recording`, that keeps a reset off a live
/// list (the module doc's second rule, as one predicate).
fn may_reset(state: &State) -> bool {
    !state.recording && state.leases == 0
}

/// Resets `pooled`'s pool if [`may_reset`] — the only call into a host
/// allocator's `Reset` in this crate, so the rule is one predicate with two
/// callers rather than four comments. Answers whether the reset was asked for,
/// which in this build is all that can be known.
///
/// Why an open wants this call made: it is what moves the command buffers of
/// the lists this allocator has run back into the pool
/// (`d3d12_command_allocator_reset_command_pool`, `command.c:2506-2547`), and
/// the list's own `Reset` then takes one of them instead of asking the driver
/// for a `VkCommandBuffer` (`command.c:2196-2219`) — the allocation the
/// 1,236 ms of the 2026-12-12 record waited in.
///
/// **What the answer cannot say.** The check below is for failure only.
/// `vkd3d-proton` returns `S_OK` **without resetting** when a submission that
/// references the allocator is still outstanding on its side
/// (`command.c:2949-2963`: an `internal_refcount` its fence worker has not
/// released yet, a moment later than our own landing), so a skipped reset and
/// one made are the same answer — `S_OK` — and `COUNTS[RESET]` counts both.
/// That is why the figure is printed as *resets asked*: the evidence that a
/// pool actually had a command buffer to give back is the landed open's own
/// timing in [`line`], not this count.
///
/// The caller holds `state`, so no claim slips in between the check and the
/// call. What that costs: a claim on the same allocator blocks for the reset's
/// length, and would fail anyway, since nothing of it is out and nothing is
/// recording while it is reset. It is cheap in the case that matters: nothing
/// recorded from it is on the card, so the driver has nothing to drain.
fn reset_if_safe(pooled: &Pooled, state: &mut State) -> bool {
    if !may_reset(state) {
        return false;
    }
    // SAFETY: every list recorded from it since its reset gave its lease
    // back: none is recording, and none the card may still run.
    if let Err(e) = unsafe { pooled.allocator.Reset() } {
        crate::host::fail(format_args!("a command allocator did not reset ({e})"));
    }
    COUNTS[RESET].fetch_add(1, Relaxed);
    state.dirty = false;
    true
}

/// About fifteen seconds for an allocator reset every frame at 40 FPS.
const RETIRE_AFTER_WINE: u32 = 600;

fn retirement_limit(asked: Option<&str>, wine: bool) -> u32 {
    asked.and_then(|s| s.trim().parse().ok()).unwrap_or(if wine { RETIRE_AFTER_WINE } else { 0 })
}

/// A zero limit disables retirement.
fn retire_after() -> u32 {
    static AFTER: OnceLock<u32> = OnceLock::new();
    *AFTER.get_or_init(|| {
        let asked = std::env::var("LARP_ALLOCATOR_RESETS").ok();
        let after = retirement_limit(asked.as_deref(), crate::host::on_wine());
        if after != 0 {
            tracing::info!(
                "command allocators: each is released after {after} resets, one a frame at most, so the host driver \
                 gives back the command buffers it keeps for it (LARP_ALLOCATOR_RESETS; 0 keeps them for good)"
            );
        }
        after
    })
}

/// The frame an allocator was last retired in: one a frame at most, so the
/// release of its command buffers is no hitch.
static RETIRED_AT: AtomicU64 = AtomicU64::new(u64::MAX);

fn claim_retirement(last: &AtomicU64, frame: u64) -> bool {
    // A delayed thread with an older frame must not reopen the current one.
    last.fetch_update(Relaxed, Relaxed, |prev| (prev == u64::MAX || prev < frame).then_some(frame)).is_ok()
}

/// Whether `pooled`, with no lease and no thread, is to be released now
/// rather than reset and kept.
fn retires(pooled: &Pooled) -> bool {
    let after = retire_after();
    if after == 0 {
        return false;
    }
    // Only free() can reach this allocator here. A due allocator that
    // misses this frame's slot stays due without growing the counter.
    let resets = pooled.resets.load(Relaxed);
    if resets < after {
        pooled.resets.store(resets + 1, Relaxed);
        return false;
    }
    claim_retirement(&RETIRED_AT, crate::queue::presented())
}

/// Resets an allocator no lease and no thread holds and returns it to its
/// owning thread's [`Home`] pool, or drops it if that thread has ended or its
/// pool keeps [`HOME_MOST`] of its kind already, or lets it go where it is
/// due ([`retires`]).
/// (Nothing else can reach it: no thread takes it, no list is on it.)
fn free(pooled: Arc<Pooled>) {
    let Some(home) = pooled.home.upgrade() else {
        return;
    };
    if retires(&pooled) {
        // Every list recorded from it has landed (no lease is out), which is
        // all D3D12 asks before an allocator's release. The last reference
        // goes with `pooled` here or with the lease that called.
        COUNTS[RETIRED].fetch_add(1, Relaxed);
        return;
    }
    {
        let mut state = lock(&pooled);
        if !reset_if_safe(&pooled, &mut state) {
            // Every lease of it is back, so nothing of it should be on the
            // card. A pool that fails this is dropped rather than reset under
            // a list that may be live, and the line counts it as a figure
            // that is expected to be 0.
            COUNTS[UNSAFE_TO_RESET].fetch_add(1, Relaxed);
            return;
        }
    }
    let kind = pooled.kind;
    if let Some(over) = home.keep(kind, pooled, &FREE_COUNT) {
        // Let go with the pool unlocked: the last reference to go (this one,
        // or the lease's being dropped) releases the allocator, a host call.
        COUNTS[DROPPED].fetch_add(1, Relaxed);
        drop(over);
    }
}

/// A thread's allocators for the frame, by kind, and its affine free pool.
struct Taken {
    frame: u64,
    by_kind: [Vec<Arc<Pooled>>; 2],
    home: Option<Arc<Home<Arc<Pooled>>>>,
    /// What the last open's set looked like to [`choose`], kept so that an
    /// open allocates nothing of its own once the thread has opened one list.
    seen: Vec<Seen>,
}

fn drain_preserving_capacity<T>(items: &mut Vec<T>, mut consume: impl FnMut(T)) {
    for item in items.drain(..) {
        consume(item);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

    use super::{
        CLEAN_BAR_US, COPY, COPIES_A_FRAME, Choice, DIRECT, FRAMES_IN_FLIGHT, HOME_MOST, Home, LABELS, LISTS_A_FRAME,
        MOST_ALIVE, NO_SET, OPENED, OPENS, OPENS_AT, OPENS_MOST, OPENS_MOST_RUN, Opened, RETIRE_AFTER_WINE, Seen,
        State, Wait, Where, advances, after_a_kept_miss, choose, claim_retirement, clean_figure,
        drain_preserving_capacity, home_keeps, may_reset, note_open, release, reserve, retirement_limit, split,
        wait_figure,
    };

    /// The demand the ceiling is sized on, as the run's own `allocators` line
    /// reads it: **the first run of the merged four-lane tree** (2026-12-12,
    /// `run-dirs/leotux-645cc19/home/fourlanes-2.play.log`) — 2,512 one-second
    /// windows over 81,523 frames and 18,435,989 opens, which is `mean`.
    ///
    /// Written here rather than only in the constant's doc because the figures
    /// are the derivation: a later lane that re-derives the constant reads them
    /// beside the arithmetic, and one that re-derives it from a mean breaks
    /// `the_ceiling_is_the_peak_frame_and_not_a_window_mean`.
    struct Demand {
        /// Opens a frame over the whole run: 18,435,989 / 81,523 frames.
        mean: f64,
        /// The one-second windows' own means (`opens a frame`): their median
        /// and their maximum, which is the figure 300 was derived from.
        window_median: f64,
        window_max: f64,
        /// `the most opens in one frame`, direct and copy — the run's peak.
        peak: usize,
        peak_copy: usize,
        /// The windows whose busiest frame opened more than 300 lists.
        windows_over_300: usize,
        windows: usize,
    }

    const MERGED_RUN: Demand = Demand {
        mean: 226.1,
        window_median: 245.0,
        window_max: 332.0,
        peak: 588,
        peak_copy: 11,
        windows_over_300: 152,
        windows: 2_512,
    };

    /// One allocator of a thread's set as [`choose`] sees it: `out` of its
    /// lists still on the card, and whether a list is recording on it.
    fn seen(recording: bool, out: u32) -> Seen {
        Seen { recording, out }
    }

    /// The names the split prints are `LABELS`'s, one per kind, each beside its
    /// own figure: the pairing is the one list, so a kind added to the enum
    /// cannot be printed under another's name. (The list's length is held to
    /// `OPENED` by its type; that is the check that a kind was named.)
    #[test]
    fn every_kind_of_open_is_named_with_its_own_figure() {
        // The title's list one, every other kind none: each label must appear
        // with the figure of the kind at its place.
        let mut by = [0; OPENED];
        by[Opened::Title as usize] = 1;
        let text = split(by, 1, 1.0);
        assert!(text.starts_with("of the opens: a title list 1.0,"), "{text}");
        for (i, label) in LABELS.iter().enumerate() {
            let figure = if i == Opened::Title as usize { "1.0" } else { "0.0" };
            let pair = format!("{label} {figure}");
            assert!(
                text.contains(pair.as_str()),
                "the split does not print {label} with its own figure: {text}"
            );
        }
        // …and in `Opened`'s order, which is the order a reader adds them up in.
        let places: Vec<usize> = LABELS.iter().filter_map(|label| text.find(*label)).collect();
        assert_eq!(places.len(), LABELS.len(), "{text}");
        assert!(places.windows(2).all(|two| two[0] < two[1]), "out of order: {text}");
    }

    /// The split of the opens by the kind of host list that made them, as the
    /// line prints it: each kind a figure a frame, in the order `Opened` names
    /// them, and the parts adding up to the opens the line's own figure gives.
    #[test]
    fn the_opens_are_split_by_the_kind_of_list_that_made_them() {
        // A second of the recorded shape (190.4 opens a frame): the title's own
        // lists 180.0, a part of a cut one 1.0, a prelude none, the list behind
        // a submission 1.0, nothing of ours sent ahead, the copy queue's 8.4,
        // none made. 60 frames of it: 11,424 opens, 10,800 of them the title's.
        let text = split([10_800, 60, 0, 60, 0, 504, 0], 11_424, 60.0);
        assert!(
            text.contains(
                "of the opens: a title list 180.0, a part of a cut one 1.0, a prelude 0.0, the list behind a \
                 submission 1.0, a list of ours sent ahead 0.0, a copy queue list 8.4, a list made 0.0"
            ),
            "{text}"
        );
        // They are the opens the line names and their tenths add up, so
        // nothing is said about them.
        assert!(!text.contains("its parts make"), "{text}");
        assert!(!text.contains("each rounded"), "{text}");
    }

    /// The split says so when its parts and the line's opens disagree: an open
    /// counted by one figure and not the other is a reader's whole made of
    /// pieces, and the line must not read as if it were.
    #[test]
    fn a_split_whose_parts_do_not_add_up_says_so() {
        let text = split([60, 0, 0, 0, 0, 0, 0], 120, 60.0);
        assert!(text.contains("a title list 1.0"), "{text}");
        assert!(text.contains("(its parts make 60 of the 120 opens)"), "{text}");
        // The counts are what are compared, so the rounding is not also said.
        assert!(!text.contains("each rounded"), "{text}");
    }

    /// Figures that each rounded need not add up to the whole's own rounding,
    /// even when the counts do: the line says what they add to, because that is
    /// what a reader does with them.
    #[test]
    fn figures_that_rounded_are_added_up_as_printed() {
        // 103 opens over 3 frames: 33.3, 0.3, 0.0, 0.3, 0.0, 0.3, 0.0 — 34.2
        // by the figures, and the whole 103/3 = 34.33 rounds to 34.3.
        let text = split([100, 1, 0, 1, 0, 1, 0], 103, 3.0);
        assert!(text.contains("a title list 33.3"), "{text}");
        assert!(text.contains("(each rounded: they add to 34.2)"), "{text}");
        assert!(!text.contains("its parts make"), "{text}");
    }

    #[test]
    fn the_supply_count_is_taken_before_the_allocator_and_given_back_when_it_is_not_made() {
        // `reserve`/`release` are `reserve_alive`'s arithmetic without a
        // device, which is the half that can be wrong on its own: the count is
        // taken **before** the allocator exists and given back when the driver
        // refuses to make it, so a refusal leaves the figure exactly where it
        // was. That is what makes the line's `alive` a bound up to the ceiling
        // rather than an estimate — the 2026-12-12 run read 81 alive over a cap
        // of 64.
        let count = AtomicU64::new(0);
        assert!(reserve(&count, 2), "an empty count has room");
        assert!(reserve(&count, 2), "the second of two");
        assert!(!reserve(&count, 2), "a third past a ceiling of two");
        assert_eq!(count.load(Relaxed), 2, "a refusal takes nothing");
        release(&count);
        assert_eq!(count.load(Relaxed), 1, "a slot given back is the count minus one");
        assert!(reserve(&count, 2), "and the room it gave back is room again");
        release(&count);
        release(&count);
        // There is no floor in `release` — it is a `fetch_sub` — so the figure
        // is only 0 because every path pairs a release with a reserve or with
        // a counted creation. The assertion is that the pairing in this
        // sequence balances, not that the arithmetic could not wrap.
        assert_eq!(count.load(Relaxed), 0, "a balanced sequence returns to nothing");
        assert!(!reserve(&count, 0), "a ceiling of nothing has no room");
        assert_eq!(count.load(Relaxed), 0, "and it took nothing to say so");
    }

    #[test]
    fn a_kept_allocator_that_cannot_be_claimed_falls_to_the_share_path_not_a_growth() {
        // `after_a_kept_miss` is the one function `settle`'s kept arm and the
        // share path both go through: the set's choice with no room asked. So
        // the next rule is the member with the fewest lists out, and past that
        // one made whatever the ceiling says — never a growth. An allocator
        // that failed the kept rule is not replaced with a new one: the ceiling
        // would be paying for a pool the layer already had.
        assert_eq!(
            after_a_kept_miss(&[seen(false, 6), seen(false, 2)]),
            Choice::Take { at: 1, landed: false }
        );
        assert_eq!(after_a_kept_miss(&[seen(true, 6)]), Choice::Grow { forced: true });
        assert_eq!(after_a_kept_miss(NO_SET), Choice::Grow { forced: true });
    }

    #[test]
    fn a_home_counts_exactly_what_it_holds() {
        // The figure `has` answers an open from and the vectors it stands for
        // cannot disagree, through pushes, pops and a drain. (`has` is read
        // without the lock, so the count is what keeps a landing from taking
        // the fast path to nothing — or from claiming stock that is not
        // there, which would be the share path for every open.)
        let free_count = AtomicUsize::new(0);
        let home = Arc::new(Home::new());
        let agree = |home: &Home<u8>, total: usize| {
            let by_kind = home.by_kind.lock().unwrap_or_else(|e| e.into_inner());
            for kind in [DIRECT, COPY] {
                assert_eq!(
                    home.free[kind].load(Relaxed),
                    by_kind[kind].len(),
                    "a home's count and its vector, kind {kind}"
                );
            }
            assert_eq!(
                total,
                by_kind[DIRECT].len() + by_kind[COPY].len(),
                "the shared free figure and the two vectors"
            );
        };

        agree(&home, 0);
        assert!(home.keep(DIRECT, 1, &free_count).is_none());
        assert!(home.keep(COPY, 2, &free_count).is_none());
        assert!(home.keep(DIRECT, 3, &free_count).is_none());
        assert_eq!(free_count.load(Relaxed), 3);
        agree(&home, 3);
        assert_eq!(home.pop(DIRECT, &free_count), Some(3));
        agree(&home, 2);
        assert_eq!(home.pop(COPY, &free_count), Some(2));
        assert_eq!(home.pop(COPY, &free_count), None);
        agree(&home, 1);
        let drained = home.drain_all(&free_count);
        assert_eq!(drained, [1]);
        agree(&home, 0);
        assert_eq!(free_count.load(Relaxed), 0);
    }

    /// The lock's scope, not only the arithmetic: a landing thread pushes
    /// allocators into a home while this one pops, and every round re-asserts
    /// the count against the vectors under the lock. With a count taken outside
    /// the guard (the shape the verifier found) a pop and an unpaired push
    /// interleave into a count that disagrees with the vector — `has` true over
    /// an empty home, i.e. the share path for every open, for the rest of the
    /// run. The window is sampled, not proven: 2,000 rounds, and the record says
    /// so rather than claiming a proof.
    #[test]
    fn a_home_counts_exactly_what_it_holds_while_a_landing_pushes() {
        let free_count = Arc::new(AtomicUsize::new(0));
        let home: Arc<Home<u64>> = Arc::new(Home::new());
        let stop = Arc::new(AtomicBool::new(false));
        let pusher = {
            let (home, free_count, stop) = (Arc::clone(&home), Arc::clone(&free_count), Arc::clone(&stop));
            std::thread::spawn(move || {
                let mut landed = 0u64;
                while !stop.load(Relaxed) {
                    let _ = home.keep(DIRECT, landed, &free_count);
                    landed += 1;
                    // Give the drain its turn: without this the pusher can hold
                    // the lock often enough that the loop below never finishes.
                    std::thread::yield_now();
                }
                landed
            })
        };
        for _ in 0..2_000 {
            let mut drained = Vec::new();
            // Bounded, not "until empty": the landing thread refills faster than
            // a slower mutex lets this drain (it did under Wine, where the
            // unbounded form never saw an empty vector and the suite hung). The
            // round's assertions do not depend on how much was taken.
            for kind in [DIRECT, COPY] {
                for _ in 0..512 {
                    match home.pop(kind, &free_count) {
                        Some(allocator) => drained.push(allocator),
                        None => break,
                    }
                }
            }
            drop(drained);
            {
                let by_kind = home.by_kind.lock().unwrap_or_else(|e| e.into_inner());
                for kind in [DIRECT, COPY] {
                    assert_eq!(
                        home.free[kind].load(Relaxed),
                        by_kind[kind].len(),
                        "a home's count and its vector under a landing, kind {kind}"
                    );
                }
                assert_eq!(
                    free_count.load(Relaxed),
                    by_kind[DIRECT].len() + by_kind[COPY].len(),
                    "the shared free figure and the two vectors under a landing"
                );
            }
        }
        stop.store(true, Relaxed);
        let landed = pusher.join().expect("the landing thread");
        assert!(landed > 0, "the landing thread pushed nothing, so nothing was tested");
        assert_eq!(
            free_count.load(Relaxed),
            home.by_kind.lock().unwrap_or_else(|e| e.into_inner())[DIRECT].len(),
            "the counts at rest after the landing thread stopped"
        );
    }

    /// Every path an open can take has a place of its own and a name of its
    /// own, in the order the policy tries them: `crate::cardcalls` counts its
    /// slow opens in a `Where::PLACES`-long table filled by `Where::place`, and
    /// names the path through `Where::said`, so a variant added without either
    /// is a figure printed under another path's name.
    #[test]
    fn every_path_of_an_open_has_a_place_and_a_name_of_its_own() {
        let all = [Where::Landed, Where::Grown, Where::Shared { out: 0 }, Where::Forced];
        assert_eq!(all.len(), Where::PLACES, "every path is a place in the table");
        let places: Vec<usize> = all.iter().map(|path| path.place()).collect();
        assert_eq!(places, [0, 1, 2, 3], "the places are the policy's order, one each");
        let names: Vec<&str> = all.iter().map(|path| path.said()).collect();
        assert!(names.iter().all(|name| !name.is_empty()), "a path with no name: {names:?}");
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "two paths share a name: {names:?}");
        // The names the lines print, one each, so a reader can tell the pool a
        // slow open came from.
        assert_eq!(Where::Landed.said(), "an allocator whose lists had all landed");
        assert_eq!(Where::Grown.said(), "an allocator taken for the open");
        assert_eq!(
            Where::Shared { out: 3 }.said(),
            "an allocator whose lists may still be on the card"
        );
        assert_eq!(Where::Forced.said(), "an allocator taken past the ceiling");
    }

    /// The figure this lane exists for: the longest open onto a pool we
    /// believed clean. Under the bar nothing is kept, so a landed open that
    /// costs what the policy promises prints `none` — a measurement, not a
    /// missing figure. Over it, the line names the milliseconds, the allocator
    /// and the frame, which is what a reader needs to place the open against
    /// the `cardcalls` slow call of the same second.
    #[test]
    fn a_clean_open_under_the_bar_is_no_figure_and_over_it_names_its_ms_allocator_and_frame() {
        assert_eq!(Wait::NONE.count, 0, "the static's starting state records nothing");
        assert_eq!(clean_figure(&Wait::NONE), "none", "no landed open over the bar is a measurement");
        // The dig's own shape: one landed open of 587.9 ms out of three over
        // the bar, on the allocator the six were made on.
        let over = Wait { count: 3, us: 587_900, at: 0x996b_330, out: 0, copy: false, frame: 75_392 };
        let said = clean_figure(&over);
        assert!(
            said.starts_with("587.9 ms, on the direct allocator 0x996b330, at frame 75392"),
            "the ms, the allocator and the frame: {said}"
        );
        assert!(
            said.contains(&format!("3 of the window's opens onto one over {} ms", CLEAN_BAR_US / 1000)),
            "and how many of the window's opens onto one were over the bar: {said}"
        );
        assert!(!said.contains("lists out"), "a landed pool has no list out to report: {said}");
    }

    /// The shared path's figure keeps what it named — the milliseconds, the
    /// allocator and how many of its lists were out — and gains the frame, so
    /// the one wait the policy leaves can be placed against the same second's
    /// other lines. `none` is still what a window with no share prints.
    #[test]
    fn the_shared_paths_figure_names_the_frame_as_well_as_its_lists_out() {
        assert_eq!(wait_figure(&Wait::NONE), "none");
        let one = Wait { count: 1, us: 12_400, at: 0x7f2c_0040_1230, out: 2, copy: true, frame: 26_408 };
        assert_eq!(
            wait_figure(&one),
            "12.4 ms, on the copy allocator 0x7f2c00401230 with 2 of its lists out, at frame 26408"
        );
    }

    #[test]
    fn a_kept_allocator_is_taken_before_anything_in_the_set() {
        // The first rule of the order, and the open path of the steady state:
        // an allocator in the thread's home has no lease out — a landing put
        // it there — and was reset when it landed, so it is the landed case
        // with the set unread. A member whose lists have all landed loses to
        // it, because it is the same case at a higher price (each member's
        // lock). With nothing kept, the order below it is unchanged.
        assert_eq!(choose(true, &[], true), Choice::Kept);
        assert_eq!(choose(true, &[seen(false, 0)], true), Choice::Kept);
        assert_eq!(choose(true, &[seen(false, 0), seen(false, 0)], false), Choice::Kept);
        assert_eq!(choose(true, &[seen(true, 5)], false), Choice::Kept);
        assert_eq!(choose(false, &[seen(false, 0)], true), Choice::Take { at: 0, landed: true });
    }

    #[test]
    fn the_supply_is_the_lists_in_flight() {
        // The ceiling's arithmetic, in the two measured figures: the lists the
        // title opens **in one frame** — the peak the merged run's own line
        // printed, 588 of 300 direct at the constant that run falsified — times
        // the frames between a list's opening and its landing (2–3, `alive`
        // evidence in the record). One allocator to a list, because an
        // allocator a list has closed on cannot be reset — and so cannot serve
        // another list without the driver allocating in a pool the card may
        // still be working on — until that list has landed. Any ceiling under
        // the product is the counted share path in the steady state, which is
        // what this is for.
        assert_eq!(LISTS_A_FRAME, MERGED_RUN.peak, "the most opens in one frame the merged run printed");
        assert_eq!(LISTS_A_FRAME, 588, "no frame of the merged run opened over 588 lists");
        assert_eq!(FRAMES_IN_FLIGHT, 3, "a list lands 2–3 frames after its opening");
        assert_eq!(MOST_ALIVE[DIRECT], (LISTS_A_FRAME * FRAMES_IN_FLIGHT) as u64);
        assert_eq!(MOST_ALIVE[DIRECT], 1_764);
        assert!(MOST_ALIVE[DIRECT] >= 588 * FRAMES_IN_FLIGHT as u64, "the peak frame, 588");
        // …and above the pools the run held at once: 1,007 direct alive over a
        // ceiling of 900, of which the forced path made the ones sharing could
        // not — the ceiling was not merely reached, it had to be exceeded.
        assert!(MOST_ALIVE[DIRECT] > 1_007, "the run's direct alive, 1,007 of 900");
        // The copy queue's supply is its own measurement, not a fraction of the
        // direct one: its line reads 8.04 lists a frame on average and 10.7 at
        // its most, and the merged run's per-frame peak read 11 of 16, so 16 x 3
        // stands. The two are counted apart because a copy list cannot use a
        // direct allocator, and one allowance shared by both kinds is a ceiling
        // a full copy queue can spend.
        assert_eq!(COPIES_A_FRAME, 16, "the copy queue's most in one frame was 11 of 16");
        assert!(COPIES_A_FRAME >= MERGED_RUN.peak_copy, "11 of 16");
        assert_eq!(MOST_ALIVE[COPY], (COPIES_A_FRAME * FRAMES_IN_FLIGHT) as u64);
        assert_eq!(MOST_ALIVE[COPY], 48);
    }

    /// The ceiling is the **peak frame**, and the constant that preceded this
    /// one was derived from a window mean — which is why it was under the
    /// demand and why the run printed the figure that falsified it. A window's
    /// `opens a frame` is the mean of the ~30–60 frames inside it, so a frame
    /// above it is the ordinary case, not a contradiction: the merged run's
    /// windows read a mean of 237.6 (median 245.0, maximum 332.0) while one of
    /// its frames opened 588 lists, and 152 of its 2,512 windows held a frame
    /// over 300.
    #[test]
    fn the_ceiling_is_the_peak_frame_and_not_a_window_mean() {
        assert!(
            MERGED_RUN.window_max < LISTS_A_FRAME as f64,
            "the busiest window's mean ({}) is not the demand: the peak frame is",
            MERGED_RUN.window_max
        );
        assert!(MERGED_RUN.window_median < MERGED_RUN.window_max, "245.0 of 332.0");
        assert!(MERGED_RUN.mean < MERGED_RUN.window_median, "226.1 of 245.0");
        assert_eq!(MERGED_RUN.windows_over_300, 152, "of the run's 2,512 windows");
        assert!(MERGED_RUN.windows_over_300 > 0, "the old constant was exceeded inside the run it came from");
        assert!(MERGED_RUN.windows_over_300 * 4 < MERGED_RUN.windows, "a burst, not the steady state");
    }

    /// **Advance only**, and it is this constant's own instrument now: the peak
    /// the supply is sized on is this bucket's maximum, so a bucket that could
    /// move backwards would read the demand **low** — the one direction that
    /// hides a ceiling too small. A stale open (a thread that read an older
    /// frame and reached here after another moved on — the ordinary case on the
    /// allocator path this module is about) is counted into the frame that is
    /// current: the bucket is never restarted, and no open is lost.
    ///
    /// The last half drives the real counters. It is the only test that does,
    /// and the states it leaves (`OPENS_AT` on `base + 1`, one open recorded
    /// there) are read by `line` alone, which no test calls; a later test that
    /// drives `note_open` must take its own `base`.
    #[test]
    fn a_stale_open_is_counted_into_the_frame_that_is_current_and_no_bucket_is_restarted() {
        assert!(advances(u64::MAX, 1), "the first open of a run moves the bucket on");
        assert!(advances(7, 8), "a later frame moves the bucket on");
        assert!(!advances(7, 7), "the frame being recorded does not restart its own bucket");
        assert!(!advances(7, 6), "a stale open does not move the bucket back");

        // Two opens of a frame, one open from an older frame, then a frame that
        // moves the bucket on: the three go into the frame being recorded, so
        // the fold reads 3. The rule this replaced (`at != frame`) read 2 —
        // it folded the bucket early and restarted it on the stale open.
        let base = 1_000_000;
        note_open(COPY, base);
        note_open(COPY, base);
        note_open(COPY, base - 1);
        note_open(DIRECT, base + 1);
        assert_eq!(OPENS_MOST[COPY].load(Relaxed), 3, "the stale open was counted into the frame it reached");
        assert!(OPENS_MOST_RUN[COPY].load(Relaxed) >= 3, "and the run's peak kept it");
        assert_eq!(OPENS_AT.load(Relaxed), base + 1, "the bucket is now the frame that is current");
        assert_eq!(OPENS[DIRECT].load(Relaxed), 1, "and the new frame counts its own open");
    }

    /// The ceiling in pools, and the bytes that is at 64 KiB a pool — the
    /// figure the record states, so a change to either constant is read as the
    /// memory it may cost before it is made. It is an **estimate**: the layer
    /// charges a pool nothing (`crate::made::at(…, 0)`), so `cardmem` is where a
    /// pool's bytes become a measurement, and the number here is the one the
    /// record labels as an estimate rather than a reading.
    #[test]
    fn the_ceiling_in_pools_is_the_memory_the_record_states() {
        let pools = MOST_ALIVE[DIRECT] + MOST_ALIVE[COPY];
        assert_eq!(pools, 1_812, "1,764 direct + 48 copy");
        assert_eq!(pools * 64 * 1024 / (1024 * 1024), 113, "~113 MiB at 64 KiB a pool");
    }

    #[test]
    fn an_allocator_whose_lists_have_all_landed_is_taken_before_one_still_out() {
        // The open after a flight lands takes that allocator back, wherever it
        // sits in the set: it is the one whose pool may be reset on the spot,
        // so the list's own `Reset` costs no driver allocation. This is the
        // free-on-signal half of the policy — `out == 0` is the signal.
        assert_eq!(choose(false, &[seen(false, 0), seen(false, 4)], true), Choice::Take { at: 0, landed: true });
        assert_eq!(choose(false, &[seen(false, 4), seen(false, 0)], true), Choice::Take { at: 1, landed: true });
        assert_eq!(choose(false, &[seen(false, 4), seen(false, 0)], false), Choice::Take { at: 1, landed: true });
    }

    #[test]
    fn a_thread_with_no_landed_allocator_grows_while_the_ceiling_leaves_room() {
        // Nothing of the thread's has landed: one is taken for this open
        // alone rather than a pool whose lists are still out being reset.
        assert_eq!(choose(false, &[seen(false, 3), seen(false, 1)], true), Choice::Grow { forced: false });
        assert_eq!(choose(false, &[], true), Choice::Grow { forced: false });
    }

    #[test]
    fn at_the_ceiling_an_open_shares_the_allocator_with_the_fewest_lists_out() {
        // The ceiling reached: the one wait left, taken on the allocator with
        // the least on the card — the one most likely to have landed what it
        // holds. It is counted and named, so a run says whether it happened.
        assert_eq!(
            choose(false, &[seen(false, 5), seen(false, 2), seen(false, 7)], false),
            Choice::Take { at: 1, landed: false }
        );
    }

    #[test]
    fn an_allocator_a_list_is_recording_on_is_never_handed_to_another() {
        // The single recorder rule: `claim` refuses one, and the choice never
        // offers it — not as landed, not as the one with the fewest out. A
        // set made only of those grows, even past the ceiling: a list cannot
        // wait for an allocator.
        assert_eq!(choose(false, &[seen(true, 0)], true), Choice::Grow { forced: false });
        assert_eq!(choose(false, &[seen(true, 0)], false), Choice::Grow { forced: true });
        assert_eq!(choose(false, &[seen(true, 0), seen(false, 3)], false), Choice::Take { at: 1, landed: false });
    }

    #[test]
    fn an_allocator_with_a_list_on_the_card_is_not_reset() {
        // The rule every reset goes through (`may_reset`, and `reset_if_safe`
        // is the only call into the allocator's `Reset`): a pool is reset only
        // with no list recording on it and no list of it the card may still
        // run. A lease is given back once its flight has landed, so
        // `leases == 0` is that second half — and it is the lease, not the
        // `recording` flag, that keeps a reset off a live list.
        let mut state = State::default();
        assert!(may_reset(&state));
        state.recording = true;
        assert!(!may_reset(&state));
        state.recording = false;
        state.leases = 1;
        assert!(!may_reset(&state));
        state.leases = 2;
        assert!(!may_reset(&state));
        state.leases = 0;
        assert!(may_reset(&state));
    }

    /// Three host lists, no title: the second open, made while the first's
    /// list is out, takes an allocator of its own rather than sharing the one
    /// whose pool holds that list's command buffer; and once both have landed,
    /// the next open takes one of them back and resets its pool first.
    #[test]
    #[ignore = "requires D3D12; three host command lists, no title"]
    fn a_list_open_while_another_is_out_takes_another_allocator_and_the_landed_one_comes_back() {
        let host = crate::host::host().expect("a device");
        let closed =
            || crate::allocators::closed_list(DIRECT, &host.device).expect("a closed list");
        let (a, b, c) = (closed(), closed(), closed());
        let first = crate::allocators::open(DIRECT, Opened::Made, &a).expect("the first list opens");
        let first_at = first.allocator_for_test();
        let second = crate::allocators::open(DIRECT, Opened::Made, &b).expect("the second list opens");
        assert_ne!(
            first_at,
            second.allocator_for_test(),
            "the second open shared an allocator whose list was still out"
        );
        // Closed, and their leases given back as the landing of their flight
        // gives them: the next open takes the first back, and its pool is
        // reset before that list records — the call that puts the command
        // buffers of a landed list back in the pool.
        // SAFETY: our own closed lists.
        unsafe {
            a.Close().expect("the first list closes");
            b.Close().expect("the second list closes");
        }
        let resets = crate::allocators::resets_for_test();
        drop(first);
        drop(second);
        let third = crate::allocators::open(DIRECT, Opened::Made, &c).expect("the third list opens");
        assert_eq!(
            third.allocator_for_test(),
            first_at,
            "the allocator whose list had landed was not taken back"
        );
        assert!(
            crate::allocators::resets_for_test() > resets,
            "the pool of a landed allocator was not reset before its next list"
        );
        // SAFETY: our own closed list.
        unsafe { c.Close().expect("the third list closes") };
        drop(third);
    }

    #[test]
    fn retirement_defaults_to_wine_and_respects_explicit_limits() {
        assert_eq!(retirement_limit(None, false), 0);
        assert_eq!(retirement_limit(None, true), 600);
        assert_eq!(retirement_limit(Some(" 0 "), true), 0);
        assert_eq!(retirement_limit(Some("12"), false), 12);
        assert_eq!(retirement_limit(Some("invalid"), true), 600);
        assert_eq!(RETIRE_AFTER_WINE, 600);
    }

    #[test]
    fn retirement_allows_one_release_per_frame_even_with_late_callers() {
        let last = AtomicU64::new(u64::MAX);
        assert!(claim_retirement(&last, 0));
        assert!(!claim_retirement(&last, 0));
        assert!(claim_retirement(&last, 2));
        assert!(!claim_retirement(&last, 1));
        assert!(!claim_retirement(&last, 2));
        assert!(claim_retirement(&last, 3));
    }

    #[test]
    fn draining_allocators_keeps_the_per_kind_vector_allocation() {
        let mut allocators = Vec::with_capacity(8);
        allocators.extend([1, 2, 3]);
        let allocation = allocators.as_ptr();
        let capacity = allocators.capacity();
        let mut released = Vec::new();

        drain_preserving_capacity(&mut allocators, |allocator| released.push(allocator));

        assert_eq!(released, [1, 2, 3]);
        assert!(allocators.is_empty());
        assert_eq!(allocators.as_ptr(), allocation);
        assert_eq!(allocators.capacity(), capacity);
    }

    #[test]
    fn home_keeps_allocators_affine_per_thread_and_tracks_free_count() {
        let free_count = AtomicUsize::new(0);
        let heavy = Arc::new(Home::new());
        let light = Arc::new(Home::new());

        assert!(!heavy.has(DIRECT), "an empty home has nothing of a kind");
        assert!(heavy.keep(DIRECT, "heavy-1", &free_count).is_none());
        assert!(heavy.keep(DIRECT, "heavy-2", &free_count).is_none());
        assert!(light.keep(DIRECT, "light-1", &free_count).is_none());
        assert!(light.keep(COPY, "light-copy", &free_count).is_none());
        assert_eq!(free_count.load(Relaxed), 4);
        // What an open asks before it reads its set: is there stock of this
        // kind? A kind's stock is its own — the copy queue's does not answer
        // for the direct lists' — and the answer follows the pops (the order
        // below is last in, first out: an allocator that has just landed is
        // the hottest and the one whose command buffers are already back).
        assert!(heavy.has(DIRECT));
        assert!(!heavy.has(COPY));
        assert!(light.has(COPY));

        assert_eq!(light.pop(DIRECT, &free_count), Some("light-1"));
        assert_eq!(light.pop(DIRECT, &free_count), None);
        assert!(!light.has(DIRECT));
        assert_eq!(heavy.pop(DIRECT, &free_count), Some("heavy-2"));
        assert_eq!(heavy.pop(DIRECT, &free_count), Some("heavy-1"));
        assert!(!heavy.has(DIRECT));
        assert_eq!(light.pop(COPY, &free_count), Some("light-copy"));
        assert!(!light.has(COPY));
        assert_eq!(free_count.load(Relaxed), 0);
    }

    #[test]
    fn dropping_home_drains_buffered_items_and_invalidates_weak_return() {
        let free_count = AtomicUsize::new(0);
        let home = Arc::new(Home::new());
        let weak = Arc::downgrade(&home);

        assert!(home.keep(DIRECT, 10u32, &free_count).is_none());
        assert!(home.keep(COPY, 20u32, &free_count).is_none());
        assert_eq!(free_count.load(Relaxed), 2);
        assert!(home.has(DIRECT) && home.has(COPY));

        let drained = home.drain_all(&free_count);
        assert_eq!(drained, [10, 20]);
        assert_eq!(free_count.load(Relaxed), 0);
        assert!(!home.has(DIRECT) && !home.has(COPY));

        drop(home);
        assert!(weak.upgrade().is_none());
    }

    /// `HOME_MOST` is the most a thread's home keeps of a kind; past it, one
    /// given back is returned for the caller to drop (upstream 92a9e408).
    #[test]
    fn home_keeps_below_its_most() {
        for kind in [DIRECT, COPY] {
            let most = HOME_MOST[kind];
            assert!(home_keeps(0, kind));
            assert!(home_keeps(most - 1, kind), "the last place below the most, kind {kind}");
            assert!(!home_keeps(most, kind), "full, kind {kind}");
            assert!(!home_keeps(most + 600, kind), "past the most, kind {kind}");
        }
        // The cap is this tree's own supply, per kind: one thread's measured
        // frame of opens (588) times the frames in flight — not an order under it.
        assert_eq!(HOME_MOST[DIRECT], MOST_ALIVE[DIRECT] as usize);
        assert_eq!(HOME_MOST[COPY], MOST_ALIVE[COPY] as usize);
        assert!(HOME_MOST[DIRECT] >= LISTS_A_FRAME * FRAMES_IN_FLIGHT);
        assert!(HOME_MOST[COPY] >= COPIES_A_FRAME * FRAMES_IN_FLIGHT);
    }

    /// The frame-rate reuse this cap must not break: a thread opening its
    /// measured frame of direct lists (588, the run's peak, all one thread's),
    /// whose allocators come back to its home when their flights land, takes
    /// every one of them back out of the home on the next frame and makes no
    /// new allocator after the first frame. A cap under the three-frame supply
    /// (the 16 an earlier reading of upstream used here) drops ~572 a frame and
    /// remakes them, which this test fails on at `home.keep` returning `Some`.
    #[test]
    fn a_threads_measured_frame_of_opens_is_kept_and_reused_not_dropped() {
        let free_count = AtomicUsize::new(0);
        let home = Home::new();
        let mut made = 0usize;
        for frame in 0..=FRAMES_IN_FLIGHT {
            let mut opened = Vec::with_capacity(LISTS_A_FRAME);
            for _ in 0..LISTS_A_FRAME {
                let id = home.pop(DIRECT, &free_count).unwrap_or_else(|| {
                    made += 1;
                    made
                });
                opened.push(id);
            }
            assert_eq!(
                made, LISTS_A_FRAME,
                "frame {frame}: the home held {made} of the {LISTS_A_FRAME} opens; the rest were made again"
            );
            // The frame's lists have landed: every allocator goes back to the home.
            for id in opened {
                assert!(home.keep(DIRECT, id, &free_count).is_none(), "frame {frame}: a steady-state allocator was dropped");
            }
        }
        assert_eq!(free_count.load(Relaxed), LISTS_A_FRAME);
    }

    /// One kind's stock caps at `HOME_MOST` without touching the other kind's,
    /// the per-kind count stays equal to what the vector holds, and a place
    /// freed by a pop is taken again.
    #[test]
    fn home_gives_back_what_it_does_not_keep_per_kind() {
        let free_count = AtomicUsize::new(0);
        let home = Home::new();
        let most = HOME_MOST[DIRECT];
        for i in 0..most {
            assert!(home.keep(DIRECT, i, &free_count).is_none(), "kept below the most: {i}");
        }
        // Past the most, the very allocator given back comes back out to be
        // dropped, and the count of free ones stays at the most.
        assert_eq!(home.keep(DIRECT, 1000 + most, &free_count), Some(1000 + most));
        assert_eq!(home.keep(DIRECT, 1001 + most, &free_count), Some(1001 + most));
        assert_eq!(free_count.load(Relaxed), most);
        assert_eq!(home.free[DIRECT].load(Relaxed), most, "the per-kind count agrees with the vector");
        // The other kind has a most of its own.
        assert!(home.keep(COPY, 2000, &free_count).is_none(), "copy allocators: their own most");
        assert_eq!(free_count.load(Relaxed), most + 1);
        // What was kept comes out last first; nothing given back is in it.
        assert_eq!(home.pop(DIRECT, &free_count), Some(most - 1));
        let mut rest = Vec::new();
        while let Some(item) = home.pop(DIRECT, &free_count) {
            rest.push(item);
        }
        assert_eq!(rest.len(), most - 1);
        assert!(rest.iter().all(|&item| item < most), "a dropped allocator came back");
        assert_eq!(home.free[DIRECT].load(Relaxed), 0);
        // A place freed by a pop is taken again.
        assert!(home.keep(DIRECT, 3000, &free_count).is_none());
        assert_eq!(home.pop(COPY, &free_count), Some(2000));
        assert_eq!(home.pop(DIRECT, &free_count), Some(3000));
        assert_eq!(free_count.load(Relaxed), 0);
    }
}

impl Taken {
    /// The frame moved on (or the thread ends): its allocators take no
    /// more lists, and those with no lease out are reset.
    fn let_go(&mut self) {
        for kind in &mut self.by_kind {
            drain_preserving_capacity(kind, |pooled| {
                let mut state = lock(&pooled);
                state.taken = false;
                if state.leases == 0 {
                    drop(state);
                    free(pooled);
                }
            });
        }
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        self.let_go();
        if let Some(home) = self.home.take() {
            drop(home.drain_all(&FREE_COUNT));
        }
    }
}

thread_local! {
    static TAKEN: RefCell<Taken> = const {
        RefCell::new(Taken {
            frame: 0,
            by_kind: [Vec::new(), Vec::new()],
            home: None,
            seen: Vec::new(),
        })
    };
}

/// One of a thread's allocators as [`choose`] sees it: the two words the
/// policy asks about, read under its state lock, so that the choice is a
/// function of plain data a test can drive without a device.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Seen {
    /// A list is recording on it: [`claim`] refuses it.
    recording: bool,
    /// Lists opened on it whose flight has not landed: what it has on the
    /// card, and so what a reset of it or a list opened on it may wait for.
    out: u32,
}

/// The set an open does not read: the thread's kept stock answers it, and this
/// is what says so to [`choose`] without a stale survey standing in for one.
const NO_SET: &[Seen] = &[];

/// What [`open_with`] does next, over the set of allocators it has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Choice {
    /// Take one of the thread's own kept stock — an allocator that has landed
    /// and is reset, in the thread's [`Home`]. The first rule of the order,
    /// and the steady state's: the set is not read to make it.
    Kept,
    /// Take the member at this place in the set. `landed`: every list of it
    /// has come back, so its pool may be reset on the spot.
    Take { at: usize, landed: bool },
    /// Take one for this open alone — made, or kept reset by the thread's
    /// pool. `forced`: past the ceiling, because no member of the set could be
    /// shared — every one of them recording on, or no member at all
    /// ([`Where::Forced`]).
    Grow { forced: bool },
}

/// Where an open's allocator came from: what the policy chose, and what the
/// line counts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Where {
    /// One the thread had kept, or a member of its set, whose every list had
    /// landed. Its pool is reset before the list records — at the landing, or
    /// here — so the list's own `Reset` takes a command buffer out of it and
    /// asks the driver for nothing.
    ///
    /// **Believed** reset: vkd3d-proton answers `S_OK` without resetting a
    /// pool one of its submissions still references, and nothing in the
    /// allocator's interface says which happened (the module doc's "what the
    /// layer cannot see"). A landed open that pays ≥ 1 ms is the figure for
    /// it — [`note_clean`], printed by [`line`].
    Landed,
    /// One taken for this open alone, the ceiling leaving room.
    Grown,
    /// One whose earlier lists may still be on the card, taken because none of
    /// the thread's had landed and the ceiling was reached: `out` of its lists
    /// were still out. The one wait left — counted and named.
    Shared { out: u32 },
    /// One taken past the ceiling because no allocator of the thread's could be
    /// shared — every one of them recording on, or the set empty: a list cannot
    /// wait for an allocator, and [`claim`] never hands one to two recorders.
    Forced,
}

impl Where {
    /// The paths an open can take, as the number of places a table keyed by
    /// one has: [`Where::place`]'s bound, and `crate::cardcalls`'s count of the
    /// slow opens by path.
    pub(crate) const PLACES: usize = 4;

    /// Its place in such a table: the order the policy tries the paths, which
    /// is the order the logs name them.
    pub(crate) fn place(self) -> usize {
        match self {
            Where::Landed => 0,
            Where::Grown => 1,
            Where::Shared { .. } => 2,
            Where::Forced => 3,
        }
    }

    /// What a log calls it, after `from` or `onto`: the path an open took, so
    /// that a slow open says which pool it was made on as well as which
    /// allocator it got.
    pub(crate) fn said(self) -> &'static str {
        match self {
            Where::Landed => "an allocator whose lists had all landed",
            Where::Grown => "an allocator taken for the open",
            Where::Shared { .. } => "an allocator whose lists may still be on the card",
            Where::Forced => "an allocator taken past the ceiling",
        }
    }
}

/// The choice over a thread's set for a kind, in the order an open makes it:
/// the thread's own kept stock, else a member whose lists have all landed, else
/// room to grow, else the member with the fewest lists out, else a new one
/// whatever the ceiling says.
///
/// `stock` is whether the thread's [`Home`] holds an allocator of this kind —
/// one atomic load, and the answer needs nothing else: it has no lease out (a
/// landing put it there) and was reset when it landed. The set is not read for
/// it, which is why the steady state's open takes no member's lock.
///
/// `room` is whether the ceiling leaves room for one more ([`MOST_ALIVE`] for
/// the kind). The order is the cost model of the module doc: the kept stock and
/// a landed pool's reset wait for nothing and put its command buffers back,
/// growth is a `CreateCommandAllocator`, and a pool with lists out may make the
/// driver wait for the card.
fn choose(stock: bool, set: &[Seen], room: bool) -> Choice {
    if stock {
        return Choice::Kept;
    }
    if let Some(at) = set.iter().position(|s| !s.recording && s.out == 0) {
        return Choice::Take { at, landed: true };
    }
    if room {
        return Choice::Grow { forced: false };
    }
    // The fewest lists out, the first of equals (the set's order, which is the
    // order the thread took them in): the one with the least on the card, so
    // the least for the driver to drain.
    set.iter()
        .enumerate()
        .filter(|(_, s)| !s.recording)
        .min_by_key(|(_, s)| s.out)
        .map(|(at, _)| Choice::Take { at, landed: false })
        .unwrap_or(Choice::Grow { forced: true })
}

/// Fills this thread's scratch with what its set for `kind` looks like now, one
/// member's lock at a time, into the vector it already has: no allocation of an
/// open's own after the first. Only the shortage paths read the set — the
/// steady state is answered from the thread's kept stock ([`choose`]).
fn survey(taken: &mut Taken, kind: usize) {
    let mut seen = std::mem::take(&mut taken.seen);
    seen.clear();
    seen.extend(taken.by_kind[kind].iter().map(|p| {
        let state = lock(p);
        Seen { recording: state.recording, out: state.leases }
    }));
    taken.seen = seen;
}

/// Opens a list on an allocator of `kind` of this thread's (`with` resets a
/// list onto it, or makes one on it): the lease it holds, what `with` gave,
/// and the [`Where`] the allocator came from. `opened` is which kind of host
/// list it is, counted for [`split`]; the path is given back rather than kept
/// because the caller is the one that times the call (`crate::cardcalls`
/// names a slow open with the pool it was made on).
fn open_with<T>(
    kind: usize,
    opened: Opened,
    with: impl FnOnce(&ID3D12CommandAllocator) -> windows::core::Result<T>,
) -> windows::core::Result<(Lease, T, Where)> {
    let frame = crate::queue::presented();
    let (pooled, where_) = TAKEN
        .try_with(|taken| -> windows::core::Result<(Arc<Pooled>, Where)> {
            let mut taken = taken.borrow_mut();
            if taken.frame != frame {
                taken.let_go();
                taken.frame = frame;
            }
            // The thread's own kept stock first, and the set not read when it
            // has any: an allocator in a home has no lease out and was reset
            // when it landed, so this is the landed case — one atomic load,
            // then one lock the home and one the allocator. That is the open
            // path of the steady state; the survey below is warm-up, a
            // shortage, or a set of allocators all still in flight.
            let stock = taken.home.as_ref().is_some_and(|h| h.has(kind));
            if !stock {
                survey(&mut *taken, kind);
            }
            let set: &[Seen] = if stock { NO_SET } else { taken.seen.as_slice() };
            let choice = choose(stock, set, alive(kind) < MOST_ALIVE[kind]);
            settle(&mut *taken, kind, frame, choice)
        })
        .unwrap_or_else(|_| {
            // The thread is ending: one allocator for this list alone, counted
            // as a growth so that the line's opens add up, and made past the
            // ceiling if need be (a list cannot be refused).
            let p = take(kind, false, None, false)?.ok_or_else(windows::core::Error::empty)?;
            let _ = claim(&p, frame);
            COUNTS[GROWN].fetch_add(1, Relaxed);
            Ok((p, Where::Grown))
        })?;
    let lease = Lease { pooled, recording: AtomicBool::new(true) };
    COUNTS[LISTS].fetch_add(1, Relaxed);
    // The same opens the line's `opens` figure names: counted here, beside it,
    // so the split cannot disagree with the whole by a path that forgets it.
    OPENED_BY[opened as usize].fetch_add(1, Relaxed);
    // The frame's own count, for the peak the supply has to cover: beside
    // `LISTS` because it is the same event, and off the allocate-a-pool path.
    note_open(kind, frame);
    // The two opens that can pay something inside the list's `Reset`, timed
    // around the call that takes it: one onto an allocator whose lists may
    // still be on the card ([`note_wait`]), and one onto a pool we believed
    // clean — a landed one, where vkd3d-proton may have skipped the pool's
    // reset and so left the list's `Reset` the driver's allocation
    // ([`note_clean`]: the figure a skip would show). Nothing is read with the
    // switch off, and no other open pays for it.
    let timed = crate::cardzones::times()
        && matches!(where_, Where::Shared { .. } | Where::Landed);
    let began = if timed { Some(crate::host::now_us()) } else { None };
    let made = with(&lease.pooled.allocator)?;
    if let Some(began) = began {
        let us = crate::host::now_us().saturating_sub(began);
        match where_ {
            Where::Shared { out } => note_wait(us, &lease.pooled, out),
            Where::Landed => note_clean(us, &lease.pooled),
            Where::Grown | Where::Forced => {}
        }
    }
    Ok((lease, made, where_))
}

/// Takes `pooled` into this thread's set for the frame: lists may still be
/// opened on it, its landing does not return it to the home until the frame has
/// moved on ([`Taken::let_go`]), and it is the figure the line's "a thread's
/// set the most" reports.
fn keep(taken: &mut Taken, kind: usize, pooled: Arc<Pooled>) {
    taken.by_kind[kind].push(pooled);
    HW_SET.fetch_max(taken.by_kind[kind].len() as u64, Relaxed);
}

/// Carries out a [`Choice`]: the allocator the list is opened on, and where it
/// came from.
///
/// Every refusal falls to the next rule of the order and never to a wait of our
/// own making: a claim that loses a member to another thread, and the ceiling
/// reached between the choice and the growth, both end on the counted share
/// path ([`share`]).
fn settle(taken: &mut Taken, kind: usize, frame: u64, choice: Choice) -> windows::core::Result<(Arc<Pooled>, Where)> {
    match choice {
        Choice::Kept => {
            let kept = taken.home.as_ref().and_then(|h| h.pop(kind, &FREE_COUNT));
            if let Some(pooled) = kept {
                if claim_landed(&pooled, frame) {
                    COUNTS[LANDED].fetch_add(1, Relaxed);
                    keep(taken, kind, pooled.clone());
                    return Ok((pooled, Where::Landed));
                }
                // (Not reached: nothing is recording on an allocator in a home
                // and it has no lease out — that is what put it there. A pool
                // that fails the rule is dropped rather than reset under a
                // list, and counted apart from the let-go figure: nothing of
                // this one is on the card, which is not what that figure says.)
                COUNTS[KEPT_UNFIT].fetch_add(1, Relaxed);
            }
            share(taken, kind, frame)
        }
        Choice::Take { at, landed: true } => {
            let pooled = taken.by_kind[kind][at].clone();
            if claim_landed(&pooled, frame) {
                COUNTS[LANDED].fetch_add(1, Relaxed);
                Ok((pooled, Where::Landed))
            } else {
                grow_or_share(taken, kind, frame)
            }
        }
        Choice::Take { at, landed: false } => {
            let pooled = taken.by_kind[kind][at].clone();
            match claim(&pooled, frame) {
                Some(out) => {
                    COUNTS[SHARED].fetch_add(1, Relaxed);
                    Ok((pooled, Where::Shared { out }))
                }
                None => grow_or_share(taken, kind, frame),
            }
        }
        Choice::Grow { forced: true } => force(taken, kind, frame),
        Choice::Grow { forced: false } => grow_or_share(taken, kind, frame),
    }
}

/// Grows for this open alone, or — the ceiling having been reached between the
/// choice and the making — shares, which is the counted path.
fn grow_or_share(taken: &mut Taken, kind: usize, frame: u64) -> windows::core::Result<(Arc<Pooled>, Where)> {
    match grow(taken, kind, frame)? {
        Some(pooled) => Ok((pooled, Where::Grown)),
        None => share(taken, kind, frame),
    }
}

/// The choice after an allocator from the thread's kept stock could not be
/// claimed: the set's, with no room asked. Never a growth — a pool that failed
/// [`may_reset`] is not replaced with a new one, which would charge the ceiling
/// for an allocator the layer already had. One line, on the path both the kept
/// miss and the last resort take, so that the property is a function a test can
/// drive.
fn after_a_kept_miss(set: &[Seen]) -> Choice {
    choose(false, set, false)
}

/// The last resort with the ceiling reached: the thread's allocator with the
/// fewest lists out — the one most likely to have landed what it holds. This is
/// the only open that can wait for the card, it is counted and named for it
/// ([`Where::Shared`], [`line`]), and it is where the lane's 218 of 230 opens a
/// frame went to zero when the supply first covered the demand, and where the
/// merged run's residual — 2 a frame in 2,149 of its 2,512 windows, up to 9.3 —
/// goes to zero as the ceiling covers the peak: it is reached only when the
/// ceiling is genuinely spent and the thread has no allocator whose lists have
/// all landed. That is a rule of the code, not a hope: [`choose`] takes this
/// path only when there is no room to grow, and the run's 2,512 lines never
/// paired a share with an `alive` below the ceiling.
///
/// Past that — no allocator of the thread's can be shared, so that a share
/// would be the one thing the single-recorder rule forbids — one is made
/// whatever the ceiling says ([`force`]): a list cannot be refused. Neither
/// path resets a pool a list may be live on ([`may_reset`] gates every reset).
fn share(taken: &mut Taken, kind: usize, frame: u64) -> windows::core::Result<(Arc<Pooled>, Where)> {
    survey(taken, kind);
    let choice = after_a_kept_miss(&taken.seen);
    match choice {
        Choice::Take { at, landed: true } => {
            let pooled = taken.by_kind[kind][at].clone();
            if claim_landed(&pooled, frame) {
                COUNTS[LANDED].fetch_add(1, Relaxed);
                return Ok((pooled, Where::Landed));
            }
            force(taken, kind, frame)
        }
        Choice::Take { at, landed: false } => {
            let pooled = taken.by_kind[kind][at].clone();
            match claim(&pooled, frame) {
                Some(out) => {
                    COUNTS[SHARED].fetch_add(1, Relaxed);
                    Ok((pooled, Where::Shared { out }))
                }
                None => force(taken, kind, frame),
            }
        }
        // (With no stock and no room those are the two answers `choose` gives,
        // or growth past the ceiling — which is this.)
        Choice::Kept | Choice::Grow { .. } => force(taken, kind, frame),
    }
}

/// One allocator taken whatever the ceiling says: every allocator of the
/// thread's is recording on, so a share is what the single-recorder rule
/// forbids, and a list cannot wait for an allocator. Counted as past the
/// ceiling ([`Where::Forced`]) so that a run sees it give.
fn force(taken: &mut Taken, kind: usize, frame: u64) -> windows::core::Result<(Arc<Pooled>, Where)> {
    let home = taken.home.get_or_insert_with(|| Arc::new(Home::new())).clone();
    let pooled = take(kind, true, Some(&home), false)?.ok_or_else(windows::core::Error::empty)?;
    let _ = claim(&pooled, frame);
    keep(taken, kind, pooled.clone());
    COUNTS[GROWN].fetch_add(1, Relaxed);
    COUNTS[FORCED].fetch_add(1, Relaxed);
    Ok((pooled, Where::Forced))
}

/// One allocator's bookkeeping, the caller holding its `state`: the lease a
/// list takes, the recording flag, and the frame the counts say a list was
/// opened on it in. Answers how many of its lists were still out.
fn record(state: &mut State, frame: u64) -> u32 {
    let out = state.leases;
    state.recording = true;
    state.leases += 1;
    state.dirty = true;
    if state.frame != frame {
        state.frame = frame;
        COUNTS[USED].fetch_add(1, Relaxed);
    }
    out
}

/// Claims `pooled` for a list to record on, if none is recording on it.
/// Answers how many of its lists were still out (`Some(0)`: nothing of it is
/// on the card).
///
/// Not a reset guard: a list closed here and submitted may still be on the
/// card, and this hands the same allocator to the next list anyway — which is
/// legal (the allocator is not reset, and the two lists' commands live in their
/// own regions of it). What keeps the allocator from being reset under that
/// list is its lease, held until its flight lands.
fn claim(pooled: &Pooled, frame: u64) -> Option<u32> {
    let mut state = lock(pooled);
    if state.recording {
        return None;
    }
    Some(record(&mut state, frame))
}

/// [`claim`] for an allocator whose lists have all landed, its pool reset
/// first.
///
/// The reset is the point of the policy: it is the call that moves the command
/// buffers of the lists this allocator has run back into the pool, so the list
/// opened here takes one of them rather than asking the driver for a new
/// `VkCommandBuffer` — the allocation that waited 1.2 s in the record. It is
/// safe and it is cheap exactly because nothing of it is on the card, and it
/// happens here, at the moment the allocator is used, rather than at the
/// frame's end: a pool that lands mid-frame serves the next list at once. A
/// pool taken from the thread's kept stock was reset by its landing and needs
/// no second reset (`dirty` says so).
fn claim_landed(pooled: &Pooled, frame: u64) -> bool {
    let mut state = lock(pooled);
    if !may_reset(&state) {
        return false;
    }
    if state.dirty {
        reset_if_safe(pooled, &mut state);
    }
    // Taken for the frame: from here it is in this thread's set, so a landing
    // does not return it to a home until the frame has moved on.
    state.taken = true;
    record(&mut state, frame);
    true
}

/// Takes an allocator for this open alone: one this thread's [`Home`] kept
/// reset, or a new one while the ceiling leaves room. `None` where the home is
/// empty and the ceiling is reached — the caller shares instead, which is
/// counted and named, rather than making the allocator the ceiling counts.
fn grow(taken: &mut Taken, kind: usize, frame: u64) -> windows::core::Result<Option<Arc<Pooled>>> {
    let home = taken.home.get_or_insert_with(|| Arc::new(Home::new())).clone();
    let Some(pooled) = take(kind, true, Some(&home), true)? else {
        return Ok(None);
    };
    let _ = claim(&pooled, frame);
    keep(taken, kind, pooled.clone());
    COUNTS[GROWN].fetch_add(1, Relaxed);
    Ok(Some(pooled))
}

/// A reset allocator of `kind`, kept in this thread's [`Home`] pool or made,
/// taken by a thread (`taken`) or by one list alone. `ceiling` asks the count of
/// allocators alive of this kind before making one and answers `None` where it
/// is reached; with it `false` one is made anyway, counted as past the ceiling
/// (a list cannot be refused, so that is where the ceiling gives).
fn take(
    kind: usize,
    taken: bool,
    home: Option<&Arc<Home<Arc<Pooled>>>>,
    ceiling: bool,
) -> windows::core::Result<Option<Arc<Pooled>>> {
    let pooled = match home.and_then(|h| h.pop(kind, &FREE_COUNT)) {
        Some(pooled) => pooled,
        None => {
            if ceiling && !reserve_alive(kind) {
                return Ok(None);
            }
            if !ceiling {
                count_alive(kind);
            }
            let Some(host) = crate::host::host() else {
                release_alive(kind);
                return Err(windows::core::Error::empty());
            };
            crate::made::at(if kind == COPY { "copy command allocator" } else { "command allocator" }, 0);
            // SAFETY: plain object creation.
            let made = unsafe { host.device.CreateCommandAllocator(KINDS[kind]) };
            let allocator = match made {
                Ok(allocator) => allocator,
                Err(e) => {
                    // The count was taken before the object existed: give it
                    // back, so that the ceiling stays a bound.
                    release_alive(kind);
                    return Err(e);
                }
            };
            COUNTS[MADE].fetch_add(1, Relaxed);
            Arc::new(Pooled {
                allocator,
                kind,
                home: home.map(Arc::downgrade).unwrap_or_default(),
                resets: AtomicU32::new(0),
                state: Mutex::default(),
            })
        }
    };
    lock(&pooled).taken = taken;
    Ok(Some(pooled))
}

/// Opens the closed list `list`, of `kind`, for recording on one of this
/// thread's allocators: the lease it holds until its recording is done
/// with. The list's earlier submission need not have finished. `opened` says
/// which kind of list it is, for [`split`].
///
/// Timed as a whole and its `Reset` alone inside it (`crate::cardcalls`,
/// printed behind the frame line with `LARP_CARD_TIMES`): an open that costs a
/// second with a cheap reset is the claim of the allocator, the reset pool and
/// the locks, not the call into the driver. The reset is a call of its own
/// there (`cardcalls::timed_inner`), named with the allocator it was made
/// onto; where that reset is where the open's second went, the line names the
/// reset and counts the pair as one slow call, not two. The timing changes
/// nothing.
pub(crate) fn open(
    kind: usize,
    opened: Opened,
    list: &ID3D12GraphicsCommandList,
) -> windows::core::Result<Lease> {
    let nested = std::cell::Cell::new(crate::cardcalls::Nested::default());
    // Where the allocator came from, published to the timer so that a slow
    // open says which pool it was made on and not only which allocator it
    // got: the path is decided inside the timed region, so it is a cell the
    // open fills and `timed_open` reads when the call is made. One word, no
    // allocation, and nothing with the switch off.
    let path = std::cell::Cell::new(None);
    crate::cardcalls::timed_open(
        crate::cardcalls::Call::Open,
        crate::cardcalls::On::Nobody,
        &nested,
        &path,
        || {
            open_with(kind, opened, |allocator| {
                let on = crate::cardcalls::On::allocator(allocator, kind == COPY);
                // SAFETY: a closed list of ours, onto an allocator of its type
                // no other list is recording on.
                crate::cardcalls::timed_inner(crate::cardcalls::Call::Reset, on, &nested, || unsafe {
                    list.Reset(allocator, None)
                })
            })
            .map(|(lease, (), where_)| {
                path.set(Some(where_));
                lease
            })
        },
    )
}

/// A new list of `kind`, open for recording on one of this thread's
/// allocators, and its lease. `opened` is which kind of list it is, for
/// [`split`].
pub(crate) fn create(
    kind: usize,
    opened: Opened,
    device: &ID3D12Device,
) -> windows::core::Result<(Lease, ID3D12GraphicsCommandList)> {
    // SAFETY: plain object creation, on an allocator of its type no other
    // list is recording on.
    open_with(kind, opened, |allocator| unsafe {
        device.CreateCommandList(0, KINDS[kind], allocator, None)
    })
    .map(|(lease, list, _)| (lease, list))
}

/// A new list of `kind`, closed, on no allocator ([`open`] opens it).
pub(crate) fn closed_list(kind: usize, device: &ID3D12Device) -> windows::core::Result<ID3D12GraphicsCommandList> {
    // SAFETY: plain object creation.
    unsafe { device.cast::<ID3D12Device4>()?.CreateCommandList1(0, KINDS[kind], D3D12_COMMAND_LIST_FLAG_NONE) }
}

const USED: usize = 0;
const RESET: usize = 1;
const LISTS: usize = 2;
const SKIPPED: usize = 3;
const ALIVE: usize = 4;
const MADE: usize = 5;
const FREED: usize = 6;
const LANDED: usize = 7;
const GROWN: usize = 8;
const FORCED: usize = 9;
const SHARED: usize = 10;
const UNSAFE_TO_RESET: usize = 11;
const KEPT_UNFIT: usize = 12;
const RETIRED: usize = 13;
const DROPPED: usize = 14;
const COUNTS_LEN: usize = 15;
/// Since the last report: allocators a list was opened on in a frame
/// (counted once a frame each), allocator resets **asked for** — a skip
/// answers `S_OK` too, so this is not a count of pools made clean
/// ([`reset_if_safe`], and [`line`]'s *longest open onto a pool we believed
/// clean* is the figure for that) — lists opened on them,
/// host lists a submission did not send as they held nothing
/// ([`skipped`]); allocators alive; made and let go; opens that took an
/// allocator whose lists had all landed, one taken for the open, one past the
/// ceiling as none of the thread's could be shared, and one whose lists may
/// still be on the card; pools let go with a list of theirs possibly still on
/// the card (a figure expected to be 0); and allocators taken from a thread's
/// kept stock that could not be claimed (the same, and counted apart because it
/// is a different event: nothing of that pool is on the card); and, since the
/// start, allocators released for their age ([`retires`]); and reset
/// allocators dropped as their thread's pool kept [`HOME_MOST`] of their kind
/// ([`free`]).
static COUNTS: [AtomicU64; COUNTS_LEN] = [const { AtomicU64::new(0) }; COUNTS_LEN];

/// The most allocators alive at once — the ceiling's own figure read whole —
/// and the most one thread has held at once since the last line.
static HW_ALIVE: AtomicU64 = AtomicU64::new(0);
static HW_SET: AtomicU64 = AtomicU64::new(0);

/// The allocators alive now, per kind: the ceiling's own count, taken before an
/// allocator is made ([`reserve_alive`]) so that it is a bound up to the
/// ceiling rather than an estimate.
static ALIVE_KIND: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The opens made in the frame being recorded, per kind, the frame they belong
/// to, and the most any one frame made since the last line and over the run.
///
/// The supply argument is per frame — a frame's lists are what its allocators
/// have to cover — and the `allocators` line's "opens a frame" is a window
/// mean, so it does not bound the busiest frame inside the window. This does,
/// and per kind, because the two ceilings are per kind and the constant is now
/// the peak itself: one bucket for both would over-state the direct peak by the
/// copy queue's eleven a frame — with **no** headroom left to absorb it, since
/// the ceiling is the measured peak times the frames in flight, so a shared
/// bucket would fire the falsifier on the copy queue's opens — and it could not
/// falsify `COPIES_A_FRAME` at all.
static OPENS_AT: AtomicU64 = AtomicU64::new(u64::MAX);
static OPENS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static OPENS_MOST: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static OPENS_MOST_RUN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Whether an open in `frame` moves the peak's bucket on: **advance only** —
/// the sentinel (no frame recorded yet) or a frame later than the one the
/// bucket holds. A stale open never does: it is counted into the frame that is
/// current. One predicate, because it is the instrument the supply is sized on
/// (`LISTS_A_FRAME` is this bucket's maximum) and a test drives it.
fn advances(at: u64, frame: u64) -> bool {
    at == u64::MAX || frame > at
}

/// Counts one open of `kind` made in `frame`; a frame that has moved on
/// publishes what the last one reached, for both kinds.
///
/// **Advance only** ([`advances`]). A stale open is the ordinary case in this
/// module: a thread reads the frame, is held up on the allocator path — the
/// waits this lane is about, up to 1.2 s — and reaches here after another
/// thread has moved on. If that put the bucket back, the live frame's partial
/// count would be swapped out and folded as a frame of its own, and the peak
/// would read **low** — the one direction that cannot falsify a ceiling sized
/// on it. So `frame > at` (or the sentinel) is the only way in, and a stale open
/// falls through to the count of the frame that is current. The exact property:
/// no open is lost and no bucket is ever restarted. An open that straddles a
/// boundary is counted into the frame that is current, so the frame that loses
/// it can read low by at most the opens in flight at that instant — an open or
/// two — and the frame that gains it reads high by the same, which is why the
/// constant the peak sizes is the measurement and not a figure to subtract from.
fn note_open(kind: usize, frame: u64) {
    let at = OPENS_AT.load(Relaxed);
    if advances(at, frame) && OPENS_AT.compare_exchange(at, frame, Relaxed, Relaxed).is_ok() {
        for each in [DIRECT, COPY] {
            let done = OPENS[each].swap(0, Relaxed);
            OPENS_MOST[each].fetch_max(done, Relaxed);
            OPENS_MOST_RUN[each].fetch_max(done, Relaxed);
        }
    }
    OPENS[kind].fetch_add(1, Relaxed);
}

/// One of the opens that can pay something inside the list's `Reset`: how
/// many, and the longest of them with what a reader needs to act on it — the
/// allocator, how many of its lists were out, and the frame it was made in.
///
/// One record for both paths, under the one lock each window keeps: the two
/// figures are read together on the line and have to be one take, and a second
/// lock on the frame path would be a second thing to hold.
#[derive(Default)]
struct Wait {
    count: u64,
    us: u64,
    at: usize,
    out: u32,
    copy: bool,
    frame: u64,
}

impl Wait {
    /// Nothing recorded: the only state a `static` can start in.
    const NONE: Wait = Wait { count: 0, us: 0, at: 0, out: 0, copy: false, frame: 0 };
}

/// What one line prints of an open's two timed paths: the longest onto an
/// allocator whose lists may still be on the card ([`note_wait`]), and the
/// longest onto one we believed clean ([`note_clean`]).
#[derive(Default)]
struct Waits {
    shared: Wait,
    landed: Wait,
}

/// Since the last line, and over the run: the second is what makes a run's "it
/// did not happen" a measurement rather than one window's luck. Written only by
/// an open that shares, which is rare by design, and by a landed open that
/// crossed [`CLEAN_BAR_US`], which is the figure this lane is about.
static WAITS: Mutex<Waits> = Mutex::new(Waits { shared: Wait::NONE, landed: Wait::NONE });
static WAITS_RUN: Mutex<Waits> = Mutex::new(Waits { shared: Wait::NONE, landed: Wait::NONE });

/// One open made onto an allocator whose lists may still be on the card, and
/// what it took: counted and kept in both windows.
fn note_wait(us: u64, pooled: &Pooled, out: u32) {
    let at = pooled.allocator.as_raw() as usize;
    let copy = pooled.kind == COPY;
    let frame = crate::frame::current();
    for slot in [&WAITS, &WAITS_RUN] {
        let mut waits = slot.lock().unwrap_or_else(|e| e.into_inner());
        let wait = &mut waits.shared;
        wait.count += 1;
        if wait.count == 1 || us > wait.us {
            wait.us = us;
            wait.at = at;
            wait.out = out;
            wait.copy = copy;
            wait.frame = frame;
        }
    }
}

/// The bar under which a landed open is doing exactly what the policy promises:
/// a command buffer out of the pool and nothing from the driver. One
/// millisecond, not the ten a stall is measured at, because the promise is
/// cheaper than a frame: a pool that was reset hands the list a handle, and the
/// call that takes it is a few microseconds.
const CLEAN_BAR_US: u64 = 1_000;

/// One landed open — one onto a pool we *believed* clean — that crossed
/// [`CLEAN_BAR_US`], kept when it is the longest of the window and over the
/// run. This is the evidence a skipped reset would show: nothing in the timed
/// region but `vkAllocateCommandBuffers` and `vkBeginCommandBuffer` can cost a
/// millisecond on a pool that has a command buffer to give back.
///
/// Cheap in the steady state: under the bar this returns before a lock is
/// taken, so a landed open that costs what it should costs one compare and no
/// atomic at all.
fn note_clean(us: u64, pooled: &Pooled) {
    if us < CLEAN_BAR_US {
        return;
    }
    let at = pooled.allocator.as_raw() as usize;
    let copy = pooled.kind == COPY;
    let frame = crate::frame::current();
    for slot in [&WAITS, &WAITS_RUN] {
        let mut waits = slot.lock().unwrap_or_else(|e| e.into_inner());
        let wait = &mut waits.landed;
        wait.count += 1;
        if wait.count == 1 || us > wait.us {
            wait.us = us;
            wait.at = at;
            wait.copy = copy;
            wait.frame = frame;
        }
    }
}

/// The longest open onto a pool we believed clean, as the line says it — the
/// figure a reader is told to read as the evidence for a reset that may not
/// have been made. `none` is a measurement too: no landed open of the window
/// took [`CLEAN_BAR_US`], which is what the policy promises all of them.
fn clean_figure(wait: &Wait) -> String {
    if wait.count == 0 {
        return "none".to_owned();
    }
    format!(
        "{:.1} ms, on the {} allocator {:#x}, at frame {} ({} of the window's opens onto one over {} ms)",
        wait.us as f64 / 1e3,
        if wait.copy { "copy" } else { "direct" },
        wait.at,
        wait.frame,
        wait.count,
        CLEAN_BAR_US / 1000,
    )
}

/// The longest open onto an allocator whose lists may still be on the card, as
/// the line says it — the one wait the policy leaves.
fn wait_figure(wait: &Wait) -> String {
    if wait.count == 0 {
        return "none".to_owned();
    }
    format!(
        "{:.1} ms, on the {} allocator {:#x} with {} of its lists out, at frame {}",
        wait.us as f64 / 1e3,
        if wait.copy { "copy" } else { "direct" },
        wait.at,
        wait.out,
        wait.frame,
    )
}

/// The allocators alive of `kind` now — the ceiling is [`MOST_ALIVE`].
fn alive(kind: usize) -> u64 {
    ALIVE_KIND[kind].load(Relaxed)
}

/// [`reserve_alive`]'s arithmetic over a count, so that the half that can be
/// wrong alone — a count taken before the allocator exists, and given back when
/// it is not made — is a function a test can drive without a device. Answers
/// whether there was room; a refusal moves nothing.
fn reserve(count: &AtomicU64, ceiling: u64) -> bool {
    let mut alive = count.load(Relaxed);
    loop {
        if alive >= ceiling {
            return false;
        }
        match count.compare_exchange_weak(alive, alive + 1, Relaxed, Relaxed) {
            Ok(_) => return true,
            Err(now) => alive = now,
        }
    }
}

/// Gives a count taken by [`reserve`] back.
fn release(count: &AtomicU64) {
    count.fetch_sub(1, Relaxed);
}

/// Counts one more allocator of `kind` before it is made, if the ceiling has
/// room: answers whether it had. The count is taken before the object exists
/// and given back if the driver refuses it ([`release_alive`]), and its drop
/// gives the last one back — so the line's figure is a bound up to the ceiling.
/// Past it only the forced path grows ([`Where::Forced`]), and the line shows
/// that overshoot as its own figure. The 2026-12-12 run read 81 alive over a cap
/// of 64, taken by a load, after which no open of the run could grow again.
fn reserve_alive(kind: usize) -> bool {
    if !reserve(&ALIVE_KIND[kind], MOST_ALIVE[kind]) {
        return false;
    }
    let total = COUNTS[ALIVE].fetch_add(1, Relaxed) + 1;
    HW_ALIVE.fetch_max(total, Relaxed);
    true
}

/// Counts one more allocator of `kind` made past the ceiling: no allocator of
/// the thread's could be shared, and a list cannot be refused, so the last
/// resort gives here and the line counts it ([`Where::Forced`]).
fn count_alive(kind: usize) {
    ALIVE_KIND[kind].fetch_add(1, Relaxed);
    let total = COUNTS[ALIVE].fetch_add(1, Relaxed) + 1;
    HW_ALIVE.fetch_max(total, Relaxed);
}

/// Gives a count back: the driver did not make the allocator the ceiling had
/// been asked about.
fn release_alive(kind: usize) {
    release(&ALIVE_KIND[kind]);
    COUNTS[ALIVE].fetch_sub(1, Relaxed);
}

#[cfg(test)]
fn resets_for_test() -> u64 {
    COUNTS[RESET].load(Relaxed)
}

/// A submission did not send a host list: it was given back with nothing
/// recorded since (a title list submitted again with no reset).
pub(crate) fn skipped() {
    COUNTS[SKIPPED].fetch_add(1, Relaxed);
}

/// Since the last report (diagnostics): untouched host lists skipped without
/// submission (`crate::host::HostList::untouched`: no draw, dispatch, copy,
/// clear, texture state, barrier, or bottom-of-pipe write).
#[cfg(feature = "diagnostics")]
static UNTOUCHED: AtomicU64 = AtomicU64::new(0);

/// An untouched host list with no work was skipped without submission (diagnostics).
#[cfg(feature = "diagnostics")]
pub(crate) fn skipped_untouched() {
    UNTOUCHED.fetch_add(1, Relaxed);
}

/// What the line calls each kind of open, in [`Opened`]'s order: the one list
/// the printed names and the figures are paired by, so a kind cannot be printed
/// under another's name or another's figure.
const LABELS: [&str; OPENED] = [
    "a title list",
    "a part of a cut one",
    "a prelude",
    "the list behind a submission",
    "a list of ours sent ahead",
    "a copy queue list",
    "a list made",
];

/// A kind added to [`Opened`] without raising [`OPENED`] is caught at its first
/// open (the index is bounds-checked), and one added with it raised is caught
/// here — together with `LABELS`'s length, which the array type holds to
/// `OPENED`.
const _: () = assert!(
    Opened::Made as usize + 1 == OPENED,
    "a kind was added to `Opened`: raise `OPENED` and name it in `LABELS`"
);

/// The opens a frame, by the kind of host list that made them ([`Opened`]):
/// where a frame's lists come from, as a figure a frame each. Pure, so the text
/// and the sum can be read without a device.
///
/// `opens` is the line's own figure (`landed + grown + shared`), and the parts
/// are counted where that figure's opens are counted ([`open_with`]). Two
/// things can make the parts and the whole look wrong to a reader who adds them
/// up, and the text says which: a **count** that does not add up — the choice
/// and the kind are two separate swaps, so a line that falls between them names
/// the difference, and a few counts across a second boundary are expected — or
/// **figures** that each rounded, whose tenths need not add up to the whole's.
fn split(by: [u64; OPENED], opens: u64, frames: f64) -> String {
    let per = |n: u64| n as f64 / frames;
    // Each figure as the line prints it, once: the tenths below are read from
    // these, so the rounding a reader sees is the rounding that is added up.
    let figures: [String; OPENED] = std::array::from_fn(|i| format!("{:.1}", per(by[i])));
    let parts: u64 = by.iter().sum();
    let disagreement = if parts == opens {
        String::new()
    } else {
        format!(" (its parts make {parts} of the {opens} opens)")
    };
    let rounding = if !disagreement.is_empty() {
        String::new()
    } else {
        let added: u64 = figures.iter().map(|figure| tenths(figure)).sum();
        let whole = tenths(&format!("{:.1}", per(opens)));
        if added == whole {
            String::new()
        } else {
            format!(" (each rounded: they add to {}.{})", added / 10, added % 10)
        }
    };
    // The names and the figures printed from the one list, in its order: a kind
    // added to the enum cannot end up beside another's figure.
    let mut named = String::with_capacity(192);
    for (label, figure) in LABELS.iter().zip(&figures) {
        if !named.is_empty() {
            named.push_str(", ");
        }
        named.push_str(label);
        named.push(' ');
        named.push_str(figure);
    }
    format!("of the opens: {named}{disagreement}{rounding}")
}

/// A figure of the line as tenths (`"180.0"` → 1800): the line's own rounding,
/// so that what is added up is what a reader sees.
fn tenths(figure: &str) -> u64 {
    let (whole, fraction) = figure.split_once('.').unwrap_or((figure, "0"));
    whole.parse::<u64>().unwrap_or(0) * 10 + fraction.parse::<u64>().unwrap_or(0)
}

/// The run's first allocator line: the one thing this layer cannot print for
/// itself, said once at startup so that whoever reads the run knows where the
/// second detector is.
///
/// A pool's reset is asked for and its answer is checked for failure only
/// ([`reset_if_safe`]): vkd3d-proton returns `S_OK` without resetting a pool a
/// submission of its own still references, so this build cannot tell a skip
/// from a success. vkd3d's own `ERR` on that path (`command.c:2960`) is the
/// other detector, and it reaches a log only with its channel on — the
/// 2026-12-12 run's log carried **no** `:vkd3d-proton:` line at all in 51
/// minutes, so the absence of its warning there proves nothing about what it
/// saw. One variable, no rebuild: `VKD3D_DEBUG=err` (or `fixme`, to keep the
/// startup stubs that show the channel is live at all).
pub(crate) fn start() {
    tracing::info!(
        "command allocators: a pool's reset is asked for and the answer is checked for failure only — vkd3d-proton \
         returns S_OK without resetting a pool one of its submissions still references, so a skip and a success are \
         the same answer in this build. The other detector is vkd3d's own error channel (VKD3D_DEBUG=err, no rebuild), \
         and the next run sets it: the 2026-12-12 run logged 0 `:vkd3d-proton:` lines in 51 minutes, so the absence \
         of its warning proves nothing. What this build can print is `the longest open onto a pool we believed clean` \
         (LARP_CARD_TIMES; a landed open at or over 1 ms is an open the pool had no command buffer to give back to — \
         evidence of a skip or a page-in, and no figure here separates the two)."
    );
}

/// The report's line, per frame (every build, beside the host objects
/// made).
pub(crate) fn log(frames: f64) {
    let [used, reset, lists, skipped] = [USED, RESET, LISTS, SKIPPED].map(|i| COUNTS[i].swap(0, Relaxed));
    let free = FREE_COUNT.load(Relaxed);
    let retired = COUNTS[RETIRED].load(Relaxed);
    let dropped = COUNTS[DROPPED].swap(0, Relaxed);
    #[cfg(feature = "diagnostics")]
    let untouched = format!(
        "; host lists skipped as untouched (no work or barriers) {:.1}",
        UNTOUCHED.swap(0, Relaxed) as f64 / frames
    );
    #[cfg(not(feature = "diagnostics"))]
    let untouched = "";
    tracing::debug!(
        "command allocators a frame: {:.1} recorded into, {:.1} lists opened on them ({:.1} an allocator), {:.1} resets \
         asked (vkd3d answers S_OK to a skip); \
         {}+{} alive of the ceiling's {}+{}, {free} of them free (their reset asked for), {retired} released for their \
         age since the start, {:.1} reset and dropped as their thread kept its kind's {}+{} home cap; host lists not \
         sent as they held nothing {:.1}{untouched}",
        used as f64 / frames,
        lists as f64 / frames,
        lists as f64 / used.max(1) as f64,
        reset as f64 / frames,
        alive(DIRECT),
        alive(COPY),
        MOST_ALIVE[DIRECT],
        MOST_ALIVE[COPY],
        dropped as f64 / frames,
        HOME_MOST[DIRECT],
        HOME_MOST[COPY],
        skipped as f64 / frames,
    );
}

/// With `LARP_CARD_TIMES`, beside the host calls' line: where the opens found
/// their allocators, and the two paths an open can pay something inside the
/// list's `Reset` — named with the allocator each was taken on, and the frame.
///
/// Read it as the policy's evidence, not its proof. Opens onto one whose lists
/// had all landed are the ones whose `list.Reset` should cost the driver
/// nothing; `0` sharing one whose lists may still be on the card (the figure
/// says `expected 0`) is the claim that no open of this second reset or
/// allocated under a pool the card was still working on. But a landed pool's
/// reset is only *asked for*: vkd3d-proton answers `S_OK` without making one
/// when a submission still references the allocator, and nothing in this build
/// can tell that from a reset (the module doc's "what the layer cannot see").
/// **The figure for that is the last one**: the longest open onto a pool we
/// believed clean ([`clean_figure`]). A pool that was reset hands the list a
/// command buffer, so the open is microseconds; one that was skipped pays
/// `vkAllocateCommandBuffers` and `vkBeginCommandBuffer`, and a landed open at
/// or over [`CLEAN_BAR_US`] is the cheapest honest sign of it a release build
/// has. It is evidence, not proof: a page-in inside the same region costs what
/// a skip costs, and no figure here separates the two. Silent with the switch
/// off.
pub(crate) fn line(frames: f64) {
    if !crate::cardzones::times() {
        return;
    }
    // Its own counters, not `log`'s: that line is per five seconds and reads
    // `LISTS`/`RESET`/`USED`, and a second one draining them would divide its
    // figures by five. The opens here are the paths they took, added up.
    let [landed, grown, forced, shared, made, freed, unsafe_to_reset, kept_unfit] =
        [LANDED, GROWN, FORCED, SHARED, MADE, FREED, UNSAFE_TO_RESET, KEPT_UNFIT].map(|i| COUNTS[i].swap(0, Relaxed));
    let opened = landed + grown + shared;
    let by = OPENED_BY.each_ref().map(|c| c.swap(0, Relaxed));
    if opened == 0 {
        return;
    }
    let by_kind = split(by, opened, frames);
    let per = |n: u64| n as f64 / frames;
    // Both paths in one take: the two figures are read together, and a landed
    // open that crosses the bar while the line is being made must not be
    // printed with the other window's shared figure.
    let waits = std::mem::take(&mut *WAITS.lock().unwrap_or_else(|e| e.into_inner()));
    let all = WAITS_RUN.lock().unwrap_or_else(|e| e.into_inner()).shared.count;
    let longest = wait_figure(&waits.shared);
    let clean = clean_figure(&waits.landed);
    let bar = CLEAN_BAR_US / 1000;
    tracing::info!(
        "command allocators an open (LARP_CARD_TIMES), per frame over {frames:.0} frames, to frame {}: {:.1} opens, \
         {:.1} onto one whose lists had all landed, {:.1} onto one taken for the open ({:.1} of those past the ceiling, \
         none of the thread's shareable), {:.1} onto one whose lists may still be on the card (expected 0); \
         {:.1} made, {:.1} let go, {unsafe_to_reset} let go with a list of theirs possibly still on the card \
         (expected 0), {kept_unfit} taken from the kept stock and not claimable (expected 0); {by_kind}; \
         {} alive of the ceiling's {} ({} of {} direct, {} of {} copy), the most {}; a thread's set the most {}; \
         the most opens in one frame {} of {} direct, {} of {} copy (the run's {} and {}); the longest open onto one whose lists \
         may still be on the card {longest}; {all} of them so far; the longest open onto a pool we believed clean {clean} \
         — expected under {bar} ms, because a pool that was reset hands the list a command buffer out of it and asks the \
         driver for nothing, so an open onto one at or over the bar is the figure for a reset that was asked for and not \
         made (vkd3d-proton answers S_OK to a skip, and this build cannot tell the two answers apart)",
        crate::frame::current(),
        per(opened),
        per(landed),
        per(grown),
        per(forced),
        per(shared),
        per(made),
        per(freed),
        alive(DIRECT) + alive(COPY),
        MOST_ALIVE[DIRECT] + MOST_ALIVE[COPY],
        alive(DIRECT),
        MOST_ALIVE[DIRECT],
        alive(COPY),
        MOST_ALIVE[COPY],
        HW_ALIVE.load(Relaxed),
        HW_SET.swap(0, Relaxed),
        OPENS_MOST[DIRECT].swap(0, Relaxed),
        LISTS_A_FRAME,
        OPENS_MOST[COPY].swap(0, Relaxed),
        COPIES_A_FRAME,
        OPENS_MOST_RUN[DIRECT].load(Relaxed),
        OPENS_MOST_RUN[COPY].load(Relaxed),
    );
}