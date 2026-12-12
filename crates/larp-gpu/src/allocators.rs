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
//! So an allocator is taken by a thread for the frame (`crate::queue`'s
//! presents) it is taken in, and every list that thread opens in that frame
//! records from it while no other list is recording from it (a second list
//! the thread has open at the same time takes a second allocator). Each
//! list opened on it holds a [`Lease`] until its recording is done with:
//! the list is opened again (its submission has finished by then), given
//! back once its flight has landed, or dropped. When the frame has moved on
//! and every lease is back, the allocator is reset and returned to the
//! thread that created it (or dropped if that thread has ended). Keeping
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
//! So an open takes its allocator in this order ([`choose`]), and the line
//! says which it was:
//!
//! 1. One of this thread's whose every list has landed: nothing recorded from
//!    it is on the card, so its pool is reset on the spot — a call that waits
//!    for nothing — and reset **there**, at the moment it is used, rather than
//!    at the frame's end. A pool that lands mid-frame therefore serves the
//!    next list in the same frame with its command buffers already back.
//!    Nothing else has to happen for that: `leases == 0` *is* the fence having
//!    signalled, because a lease is given back by the landing and by nothing
//!    else.
//! 2. Else one taken for this open alone — a new allocator, or one this
//!    thread's pool kept reset — while the caps leave room: [`MOST_HELD`]
//!    allocators a thread for a kind, [`MOST_ALIVE`] alive in the process.
//!    Growing costs a `CreateCommandAllocator` and one pool's worth of command
//!    memory; sharing a pool with lists on the card can cost a wait for the
//!    card, which is the trade this module makes.
//! 3. Else — both caps reached — the allocator of the thread's with the fewest
//!    lists still out, which is the one most likely to have landed what it
//!    holds. This is the only open that can wait for the card, and it is
//!    counted and named for it ([`Where::Shared`], [`line`]), so a run proves
//!    it either did not happen or where it did.
//! 4. A set every member of which a list is recording on takes a new allocator
//!    whatever the caps say ([`Where::Forced`]): a list cannot wait for an
//!    allocator, and [`claim`] never hands one to two recorders.
//!
//! The caps are counts, not bytes: the layer cannot read a pool's
//! command-stream memory (`crate::made::at(…, 0)` charges it nothing), and a
//! pool's memory is proportional to the lists recorded into it, so the pools
//! alive are what bounds the total. Both are stated where they are defined. A
//! request past them is still served — a list cannot be refused — and the
//! figure that says so is in the line, so an arm that reads the caps as a
//! promise can see it was not one.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, Weak};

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

/// The allocators a thread keeps for reuse, per kind, past which an open takes
/// one whose lists may still be on the card instead of making another
/// ([`Where::Shared`]): eight for the direct kind, four for the copy queue's.
///
/// Why eight: the record's frames record into twelve allocators over all
/// threads — 226.5 lists opened a frame, 18.9 to an allocator (`allocators`'
/// own line, `run-dirs/leotux-645cc19/stutter-*.stdout`) — so a thread that
/// records a submission's lists one after another needs a handful, with room
/// for the flights that have not landed; eight is that with the room. The copy
/// queue's lists are a tenth of the direct ones' (`crate::copyback`), hence
/// four. What the number bounds is the ordinary case: a set at the cap still
/// shares, and says so.
const MOST_HELD: [usize; 2] = [8, 4];

/// The allocators alive at once, all threads: the memory cap (a count, because
/// a pool's bytes cannot be read — see the module doc). The record's runs hold
/// 34 alive at the twelve-a-frame rate above; 64 leaves a thread room to grow
/// into a backlog without the layer holding twice the command memory the
/// workload needed. Past it an open shares ([`Where::Shared`]) and counts it.
const MOST_ALIVE: u64 = 64;

/// One thread's reset-and-free allocators, by kind (LIFO for hot reuse).
struct Home<T> {
    by_kind: Mutex<[Vec<T>; 2]>,
}

impl<T> Home<T> {
    fn new() -> Self {
        Self { by_kind: Mutex::new([Vec::new(), Vec::new()]) }
    }

    fn push(&self, kind: usize, item: T, free_count: &AtomicUsize) {
        self.by_kind.lock().unwrap_or_else(|e| e.into_inner())[kind].push(item);
        free_count.fetch_add(1, Relaxed);
    }

    fn pop(&self, kind: usize, free_count: &AtomicUsize) -> Option<T> {
        let item = self.by_kind.lock().unwrap_or_else(|e| e.into_inner())[kind].pop();
        if item.is_some() {
            free_count.fetch_sub(1, Relaxed);
        }
        item
    }

    fn drain_all(&self, free_count: &AtomicUsize) -> Vec<T> {
        let mut by_kind = self.by_kind.lock().unwrap_or_else(|e| e.into_inner());
        let mut drained = Vec::with_capacity(by_kind[DIRECT].len() + by_kind[COPY].len());
        for q in &mut *by_kind {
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
    dirty: bool,
}

impl Drop for Pooled {
    fn drop(&mut self) {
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
/// callers rather than four comments. Answers whether it reset.
///
/// Why an open wants this call made: it is what moves the command buffers of
/// the lists this allocator has run back into the pool
/// (`d3d12_command_allocator_reset_command_pool`, `command.c:2506-2546`), and
/// the list's own `Reset` then takes one of them instead of asking the driver
/// for a `VkCommandBuffer` (`command.c:2196-2219`) — the allocation the
/// 1,236 ms of the 2026-12-12 record waited in.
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

/// Resets an allocator no lease and no thread holds and returns it to its
/// owning thread's [`Home`] pool, or drops it if that thread has ended.
/// (Nothing else can reach it: no thread takes it, no list is on it.)
fn free(pooled: Arc<Pooled>) {
    let Some(home) = pooled.home.upgrade() else {
        return;
    };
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
    home.push(kind, pooled, &FREE_COUNT);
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
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    use super::{
        COPY, Choice, DIRECT, Home, LABELS, OPENED, Opened, Seen, State, choose, drain_preserving_capacity,
        may_reset, split,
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
    fn an_allocator_whose_lists_have_all_landed_is_taken_before_one_still_out() {
        // The open after a flight lands takes that allocator back, wherever it
        // sits in the set: it is the one whose pool may be reset on the spot,
        // so the list's own `Reset` costs no driver allocation. This is the
        // free-on-signal half of the policy — `out == 0` is the signal.
        assert_eq!(choose(&[seen(false, 0), seen(false, 4)], true), Choice::Take { at: 0, landed: true });
        assert_eq!(choose(&[seen(false, 4), seen(false, 0)], true), Choice::Take { at: 1, landed: true });
        assert_eq!(choose(&[seen(false, 4), seen(false, 0)], false), Choice::Take { at: 1, landed: true });
    }

    #[test]
    fn a_thread_with_no_landed_allocator_grows_while_the_caps_leave_room() {
        // Nothing of the thread's has landed: one is taken for this open
        // alone rather than a pool whose lists are still out being reset.
        assert_eq!(choose(&[seen(false, 3), seen(false, 1)], true), Choice::Grow { forced: false });
        assert_eq!(choose(&[], true), Choice::Grow { forced: false });
    }

    #[test]
    fn at_the_cap_an_open_shares_the_allocator_with_the_fewest_lists_out() {
        // Both caps reached: the one wait left, taken on the allocator with
        // the least on the card — the one most likely to have landed what it
        // holds. It is counted and named, so a run says whether it happened.
        assert_eq!(
            choose(&[seen(false, 5), seen(false, 2), seen(false, 7)], false),
            Choice::Take { at: 1, landed: false }
        );
    }

    #[test]
    fn an_allocator_a_list_is_recording_on_is_never_handed_to_another() {
        // The single recorder rule: `claim` refuses one, and the choice never
        // offers it — not as landed, not as the one with the fewest out. A
        // set made only of those grows, even past the caps: a list cannot
        // wait for an allocator.
        assert_eq!(choose(&[seen(true, 0)], true), Choice::Grow { forced: false });
        assert_eq!(choose(&[seen(true, 0)], false), Choice::Grow { forced: true });
        assert_eq!(choose(&[seen(true, 0), seen(false, 3)], false), Choice::Take { at: 1, landed: false });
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

        heavy.push(DIRECT, "heavy-1", &free_count);
        heavy.push(DIRECT, "heavy-2", &free_count);
        light.push(DIRECT, "light-1", &free_count);
        light.push(COPY, "light-copy", &free_count);
        assert_eq!(free_count.load(Relaxed), 4);

        assert_eq!(light.pop(DIRECT, &free_count), Some("light-1"));
        assert_eq!(light.pop(DIRECT, &free_count), None);
        assert_eq!(heavy.pop(DIRECT, &free_count), Some("heavy-2"));
        assert_eq!(heavy.pop(DIRECT, &free_count), Some("heavy-1"));
        assert_eq!(light.pop(COPY, &free_count), Some("light-copy"));
        assert_eq!(free_count.load(Relaxed), 0);
    }

    #[test]
    fn dropping_home_drains_buffered_items_and_invalidates_weak_return() {
        let free_count = AtomicUsize::new(0);
        let home = Arc::new(Home::new());
        let weak = Arc::downgrade(&home);

        home.push(DIRECT, 10u32, &free_count);
        home.push(COPY, 20u32, &free_count);
        assert_eq!(free_count.load(Relaxed), 2);

        let drained = home.drain_all(&free_count);
        assert_eq!(drained, [10, 20]);
        assert_eq!(free_count.load(Relaxed), 0);

        drop(home);
        assert!(weak.upgrade().is_none());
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

/// What [`open_with`] does next, over the set of allocators it has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Choice {
    /// Take the member at this place in the set. `landed`: every list of it
    /// has come back, so its pool may be reset on the spot.
    Take { at: usize, landed: bool },
    /// Take one for this open alone — made, or kept reset by the thread's
    /// pool. `forced`: past the caps, because every member of the set is
    /// recording on ([`Where::Forced`]).
    Grow { forced: bool },
}

/// Where an open's allocator came from: what the policy chose, and what the
/// line counts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Where {
    /// One of the thread's whose every list had landed. Its pool is reset
    /// first, so the list's own `Reset` takes a command buffer out of it and
    /// asks the driver for nothing.
    Landed,
    /// One taken for this open alone, the caps leaving room.
    Grown,
    /// One whose earlier lists may still be on the card, taken because none of
    /// the thread's had landed and both caps were reached: `out` of its lists
    /// were still out. The one wait left — counted and named.
    Shared { out: u32 },
    /// One taken past the caps because every one of the thread's was
    /// recording on: a list cannot wait for an allocator, and [`claim`] never
    /// hands one to two recorders.
    Forced,
}

/// The choice over a thread's set for a kind, in the order an open makes it: a
/// member whose lists have all landed, else room to grow, else the member with
/// the fewest lists out, else a new one whatever the caps say.
///
/// `room` is whether both caps leave room for one more — [`MOST_HELD`] for the
/// thread and [`MOST_ALIVE`] in the process. The order is the cost model of the
/// module doc: a landed pool's reset waits for nothing and puts its command
/// buffers back, growth is a `CreateCommandAllocator`, and a pool with lists
/// out may make the driver wait for the card.
fn choose(set: &[Seen], room: bool) -> Choice {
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

/// Opens a list on an allocator of `kind` of this thread's (`with` resets a
/// list onto it, or makes one on it): the lease it holds, and what `with`
/// gave. `opened` is which kind of host list it is, counted for [`split`].
fn open_with<T>(
    kind: usize,
    opened: Opened,
    with: impl FnOnce(&ID3D12CommandAllocator) -> windows::core::Result<T>,
) -> windows::core::Result<(Lease, T)> {
    let frame = crate::queue::presented();
    let (pooled, where_) = TAKEN
        .try_with(|taken| -> windows::core::Result<(Arc<Pooled>, Where)> {
            let mut taken = taken.borrow_mut();
            if taken.frame != frame {
                taken.let_go();
                taken.frame = frame;
            }
            // What the set looks like now, one member's lock at a time, into
            // the scratch this thread already has: no allocation of the open's
            // own after the first.
            let mut seen = std::mem::take(&mut taken.seen);
            seen.clear();
            seen.extend(taken.by_kind[kind].iter().map(|p| {
                let state = lock(p);
                Seen { recording: state.recording, out: state.leases }
            }));
            let room = taken.by_kind[kind].len() < MOST_HELD[kind] && alive() < MOST_ALIVE;
            let choice = choose(&seen, room);
            taken.seen = seen;
            match choice {
                Choice::Take { at, landed: true } => {
                    let pooled = taken.by_kind[kind][at].clone();
                    // Nothing on another thread takes a member of this set (it
                    // is this thread's), but a lease given back on a landing
                    // thread can have moved one to this thread's home: the
                    // claim is what decides, so a refusal grows instead.
                    if claim_landed(&pooled, frame) {
                        COUNTS[LANDED].fetch_add(1, Relaxed);
                        Ok((pooled, Where::Landed))
                    } else {
                        Ok((grow(&mut *taken, kind, frame)?, Where::Grown))
                    }
                }
                Choice::Take { at, landed: false } => {
                    let pooled = taken.by_kind[kind][at].clone();
                    match claim(&pooled, frame) {
                        Some(out) => {
                            COUNTS[SHARED].fetch_add(1, Relaxed);
                            Ok((pooled, Where::Shared { out }))
                        }
                        None => Ok((grow(&mut *taken, kind, frame)?, Where::Grown)),
                    }
                }
                Choice::Grow { forced } => {
                    let pooled = grow(&mut *taken, kind, frame)?;
                    if forced {
                        COUNTS[FORCED].fetch_add(1, Relaxed);
                        Ok((pooled, Where::Forced))
                    } else {
                        Ok((pooled, Where::Grown))
                    }
                }
            }
        })
        .unwrap_or_else(|_| {
            // The thread is ending: one allocator for this list alone, counted
            // as a growth so that the line's opens add up.
            let p = take(kind, false, None)?;
            let _ = claim(&p, frame);
            COUNTS[GROWN].fetch_add(1, Relaxed);
            Ok((p, Where::Grown))
        })?;
    let lease = Lease { pooled, recording: AtomicBool::new(true) };
    COUNTS[LISTS].fetch_add(1, Relaxed);
    // The same opens the line's `opens` figure names: counted here, beside it,
    // so the split cannot disagree with the whole by a path that forgets it.
    OPENED_BY[opened as usize].fetch_add(1, Relaxed);
    // The one wait left, timed around the call that takes it: an open onto an
    // allocator whose lists may still be on the card. Nothing is read with the
    // switch off, and no other open pays for it.
    let began = match where_ {
        Where::Shared { .. } if crate::cardzones::times() => Some(crate::host::now_us()),
        _ => None,
    };
    let made = with(&lease.pooled.allocator)?;
    if let (Some(began), Where::Shared { out }) = (began, where_) {
        note_wait(crate::host::now_us().saturating_sub(began), &lease.pooled, out);
    }
    Ok((lease, made))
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
/// frame's end: a pool that lands mid-frame serves the next list at once.
fn claim_landed(pooled: &Pooled, frame: u64) -> bool {
    let mut state = lock(pooled);
    if !may_reset(&state) {
        return false;
    }
    if state.dirty {
        reset_if_safe(pooled, &mut state);
    }
    record(&mut state, frame);
    true
}

/// Takes an allocator for this open alone: one this thread's [`Home`] kept
/// reset, or a new one. Past the caps only where every allocator of the set is
/// recording on ([`Where::Forced`]).
fn grow(taken: &mut Taken, kind: usize, frame: u64) -> windows::core::Result<Arc<Pooled>> {
    let home = taken.home.get_or_insert_with(|| Arc::new(Home::new())).clone();
    let pooled = take(kind, true, Some(&home))?;
    let _ = claim(&pooled, frame);
    taken.by_kind[kind].push(pooled.clone());
    COUNTS[GROWN].fetch_add(1, Relaxed);
    HW_SET.fetch_max(taken.by_kind[kind].len() as u64, Relaxed);
    Ok(pooled)
}

/// A reset allocator of `kind`, kept in this thread's [`Home`] pool or made,
/// taken by a thread (`taken`) or by one list alone.
fn take(kind: usize, taken: bool, home: Option<&Arc<Home<Arc<Pooled>>>>) -> windows::core::Result<Arc<Pooled>> {
    let kept = home.and_then(|h| h.pop(kind, &FREE_COUNT));
    let pooled = match kept {
        Some(p) => p,
        None => {
            let Some(host) = crate::host::host() else {
                return Err(windows::core::Error::empty());
            };
            crate::made::at(if kind == COPY { "copy command allocator" } else { "command allocator" }, 0);
            // SAFETY: plain object creation.
            let allocator: ID3D12CommandAllocator = unsafe { host.device.CreateCommandAllocator(KINDS[kind]) }?;
            COUNTS[MADE].fetch_add(1, Relaxed);
            HW_ALIVE.fetch_max(COUNTS[ALIVE].fetch_add(1, Relaxed) + 1, Relaxed);
            Arc::new(Pooled {
                allocator,
                kind,
                home: home.map(Arc::downgrade).unwrap_or_default(),
                state: Mutex::default(),
            })
        }
    };
    lock(&pooled).taken = taken;
    Ok(pooled)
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
    crate::cardcalls::timed_open(
        crate::cardcalls::Call::Open,
        crate::cardcalls::On::Nobody,
        &nested,
        || {
            open_with(kind, opened, |allocator| {
                let on = crate::cardcalls::On::allocator(allocator, kind == COPY);
                // SAFETY: a closed list of ours, onto an allocator of its type
                // no other list is recording on.
                crate::cardcalls::timed_inner(crate::cardcalls::Call::Reset, on, &nested, || unsafe {
                    list.Reset(allocator, None)
                })
            })
            .map(|(lease, ())| lease)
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
const COUNTS_LEN: usize = 12;
/// Since the last report: allocators a list was opened on in a frame
/// (counted once a frame each), allocator resets, lists opened on them,
/// host lists a submission did not send as they held nothing
/// ([`skipped`]); allocators alive; made and let go; opens that took an
/// allocator whose lists had all landed, one taken for the open, one past the
/// caps as every one of the thread's was recording, and one whose lists may
/// still be on the card; and pools let go with a list of theirs possibly still
/// on the card (a figure expected to be 0).
static COUNTS: [AtomicU64; COUNTS_LEN] = [const { AtomicU64::new(0) }; COUNTS_LEN];

/// The most allocators alive at once — the memory cap's own figure — and the
/// most one thread has held at once since the last line.
static HW_ALIVE: AtomicU64 = AtomicU64::new(0);
static HW_SET: AtomicU64 = AtomicU64::new(0);

/// The opens that had to share an allocator whose lists may still be on the
/// card: how many, and the longest of them with what a reader needs to act on
/// it — the allocator, and how many of its lists were out.
#[derive(Default)]
struct Wait {
    count: u64,
    us: u64,
    at: usize,
    out: u32,
    copy: bool,
}

/// Since the last line, and over the run: the second is what makes a run's "it
/// did not happen" a measurement rather than one window's luck. Written only by
/// an open that shares, which is rare by design.
static WAITS: Mutex<Wait> = Mutex::new(Wait { count: 0, us: 0, at: 0, out: 0, copy: false });
static WAITS_RUN: Mutex<Wait> = Mutex::new(Wait { count: 0, us: 0, at: 0, out: 0, copy: false });

/// One open made onto an allocator whose lists may still be on the card, and
/// what it took: counted and kept in both windows.
fn note_wait(us: u64, pooled: &Pooled, out: u32) {
    let at = pooled.allocator.as_raw() as usize;
    let copy = pooled.kind == COPY;
    for slot in [&WAITS, &WAITS_RUN] {
        let mut wait = slot.lock().unwrap_or_else(|e| e.into_inner());
        wait.count += 1;
        if wait.count == 1 || us > wait.us {
            wait.us = us;
            wait.at = at;
            wait.out = out;
            wait.copy = copy;
        }
    }
}

/// The allocators alive now (the cap is [`MOST_ALIVE`]).
fn alive() -> u64 {
    COUNTS[ALIVE].load(Relaxed)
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

/// The report's line, per frame (every build, beside the host objects
/// made).
pub(crate) fn log(frames: f64) {
    let [used, reset, lists, skipped] = [USED, RESET, LISTS, SKIPPED].map(|i| COUNTS[i].swap(0, Relaxed));
    let free = FREE_COUNT.load(Relaxed);
    #[cfg(feature = "diagnostics")]
    let untouched = format!(
        "; host lists skipped as untouched (no work or barriers) {:.1}",
        UNTOUCHED.swap(0, Relaxed) as f64 / frames
    );
    #[cfg(not(feature = "diagnostics"))]
    let untouched = "";
    tracing::debug!(
        "command allocators a frame: {:.1} recorded into, {:.1} lists opened on them ({:.1} an allocator), {:.1} reset; \
         {} alive, {free} of them reset and free; host lists not sent as they held nothing {:.1}{untouched}",
        used as f64 / frames,
        lists as f64 / frames,
        lists as f64 / used.max(1) as f64,
        reset as f64 / frames,
        COUNTS[ALIVE].load(Relaxed),
        skipped as f64 / frames,
    );
}

/// With `LARP_CARD_TIMES`, beside the host calls' line: where the opens found
/// their allocators, and the one wait that path takes — named with the
/// allocator it was taken on and how many of its lists were still out.
///
/// Read it as the policy's proof. Opens onto one whose lists had all landed are
/// the ones whose `list.Reset` costs the driver nothing; `0` sharing one whose
/// lists may still be on the card (the figure says `expected 0`) is the claim
/// that no open of this second reset or allocated under a pool the card was
/// still working on; and the longest of them, with its allocator and its lists
/// out, is where a stall of that shape would be. Silent with the switch off.
pub(crate) fn line(frames: f64) {
    if !crate::cardzones::times() {
        return;
    }
    // Its own counters, not `log`'s: that line is per five seconds and reads
    // `LISTS`/`RESET`/`USED`, and a second one draining them would divide its
    // figures by five. The opens here are the paths they took, added up.
    let [landed, grown, forced, shared, made, freed, unsafe_to_reset] =
        [LANDED, GROWN, FORCED, SHARED, MADE, FREED, UNSAFE_TO_RESET].map(|i| COUNTS[i].swap(0, Relaxed));
    let opened = landed + grown + shared;
    let by = OPENED_BY.each_ref().map(|c| c.swap(0, Relaxed));
    if opened == 0 {
        return;
    }
    let by_kind = split(by, opened, frames);
    let per = |n: u64| n as f64 / frames;
    let wait = std::mem::take(&mut *WAITS.lock().unwrap_or_else(|e| e.into_inner()));
    let all = WAITS_RUN.lock().unwrap_or_else(|e| e.into_inner()).count;
    let longest = match wait.count {
        0 => "none".to_owned(),
        _ => format!(
            "{:.1} ms, on the {} allocator {:#x} with {} of its lists out",
            wait.us as f64 / 1e3,
            if wait.copy { "copy" } else { "direct" },
            wait.at,
            wait.out
        ),
    };
    tracing::info!(
        "command allocators an open (LARP_CARD_TIMES), per frame over {frames:.0} frames, to frame {}: {:.1} opens, \
         {:.1} onto one whose lists had all landed, {:.1} onto one taken for the open ({:.1} of those past the caps, \
         every one of the thread's recording), {:.1} onto one whose lists may still be on the card (expected 0); \
         {:.1} made, {:.1} let go, {unsafe_to_reset} let go with a list of theirs possibly still on the card \
         (expected 0); {by_kind}; {} alive, the most {}; a thread's set the most {}; the longest open onto one whose lists \
         may still be on the card {longest}; {} of them so far",
        crate::frame::current(),
        per(opened),
        per(landed),
        per(grown),
        per(forced),
        per(shared),
        per(made),
        per(freed),
        COUNTS[ALIVE].load(Relaxed),
        HW_ALIVE.load(Relaxed),
        HW_SET.swap(0, Relaxed),
        all,
    );
}
