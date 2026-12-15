//! Host copies of memory the GPU owns outside the title's alias pool
//! (`crate::shadow`'s owned copies), placed in heaps shared by many.
//!
//! Each such copy was a committed buffer of its own. Making one is a call
//! into the kernel, 1 to 3 ms on an RTX 5060, on the title's render thread
//! that binds the view asking for it. A frame reset made about 210 of them
//! in one frame (190 to 370 ms of the reset's stall), and the world's entry
//! 2,320 (640 ms). Placing a buffer in a heap made already takes
//! microseconds.
//!
//! A copy is placed at the next free offset of the heap made last, and a
//! range is never placed twice: a heap is zeroed when it is made, so a copy
//! starts with zeroed bytes, as a committed buffer did. When a copy does not
//! fit, a new heap is made there: each placed copy holds its heap
//! (`crate::poolheap::hold`), so a heap goes with the last copy in it, after
//! the card is done with that copy. A heap let go — retired, or replaced by the
//! heap made for this copy — is dropped only once the lock is let go: its
//! release can wait in the driver, and every other placement waits on that
//! lock. [`place_in`] lets the lock go across the heap's making too, so one
//! `CreateHeap` is not a wait for every other thread placing a copy. A copy
//! larger than [`LARGEST`] is committed as before, and so is one whose heap or
//! placement the host refuses.
//!
//! **What heaps keep.** A copy that lives on keeps its whole heap, with the
//! ranges of copies gone before it. So the bytes of the copies alive
//! (`Counts::live`) and of the heaps they keep (`Counts::kept`) are
//! counted, and a heap is made only while the heaps kept, with it, stay
//! within twice the copies alive and [`SLACK`] ([`may_grow`]). Past that a
//! copy is committed on its own until copies are let go. So the heaps
//! kept never pass twice the most bytes of copies alive at once, the slack
//! and the heap being filled; a committed buffer each kept the bytes alive.
//!
//! **Concurrent misses.** A miss reserves the candidate heap's bytes
//! (`Counts::reserved`) under the mutex, counted with `kept` by [`pressure`],
//! before releasing it to call `make`. A burst of misses therefore cannot all
//! pass [`may_grow`] with nothing counted as in flight and commit 16 MiB heaps
//! at once past the budget; the bytes committed at once stay within it. The
//! heap placed in now stays in place across `make` while copies still hold it,
//! so its tail can serve smaller concurrent copies. A drained heap that cannot
//! fit this request is retired before the budget check.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_DESC, D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS, D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_TYPE_DEFAULT, ID3D12Heap,
};

/// The bytes of a heap.
const HEAP: u64 = 16 << 20;
/// The largest copy placed: one heap holds 16 of them at least.
const LARGEST: u64 = 1 << 20;
/// A buffer's placement alignment.
const ALIGN: u64 = 1 << 16;
/// What the heaps kept may hold past twice the copies alive.
const SLACK: u64 = 64 << 20;

/// The bytes of copies placed and alive, of the heaps that hold them (with
/// the one placed in now), and of the heaps being made now. A heap being made
/// has its bytes reserved under the slab mutex ([`reserve`]) and counted with
/// [`Self::kept`] by [`pressure`], so a burst of concurrent misses cannot all
/// pass [`may_grow`] with nothing counted as in flight and commit heaps at
/// once past the budget.
#[derive(Default)]
struct Counts {
    live: AtomicU64,
    kept: AtomicU64,
    reserved: AtomicU64,
}

static COUNTS: Counts = Counts {
    live: AtomicU64::new(0),
    kept: AtomicU64::new(0),
    reserved: AtomicU64::new(0),
};

/// A heap being made outside the slab mutex: its bytes count as kept by
/// [`pressure`] for as long as this is held, so a burst of misses reads them
/// as in flight, and they go back when it is let go — on unwinding too.
struct Reservation(&'static Counts);

impl Drop for Reservation {
    fn drop(&mut self) {
        self.0.reserved.fetch_sub(HEAP, Relaxed);
    }
}

/// A heap's share of `Counts::kept`, given back when the last copy in it
/// and the heap's turn as the one placed in are over.
struct Book {
    counts: &'static Counts,
}

impl Drop for Book {
    fn drop(&mut self) {
        self.counts.kept.fetch_sub(HEAP, Relaxed);
    }
}

/// A copy's place: kept with the copy, it counts the copy's bytes as alive
/// and its heap as kept until the copy is let go.
pub(crate) struct Placed {
    book: Arc<Book>,
    bytes: u64,
}

impl Drop for Placed {
    fn drop(&mut self) {
        self.book.counts.live.fetch_sub(self.bytes, Relaxed);
    }
}

/// Where in a heap whose next free offset is `next` a buffer of `size`
/// bytes goes (the offset, and the next free one after it); `None` if it
/// does not fit.
fn fit(next: u64, size: u64) -> Option<(u64, u64)> {
    let at = next.checked_next_multiple_of(ALIGN)?;
    let end = at.checked_add(size.checked_next_multiple_of(ALIGN)?)?;
    (end <= HEAP).then_some((at, end))
}

/// Whether one more heap may be made for a copy of `size` bytes, with
/// `live` bytes of copies alive and `kept` bytes of heaps kept.
fn may_grow(live: u64, kept: u64, size: u64) -> bool {
    kept.saturating_add(HEAP)
        <= live
            .saturating_add(size)
            .saturating_mul(2)
            .saturating_add(SLACK)
}

/// What a budget check reads as kept: the heaps kept and the heaps being made
/// now (`Counts::reserved`). A heap being made is reserved under the slab
/// mutex, before that mutex is released for `CreateHeap`, so the next miss
/// reads it as kept — a burst of misses cannot each pass [`may_grow`]
/// believing nothing is in flight.
fn pressure(kept: u64, reserved: u64) -> u64 {
    kept.saturating_add(reserved)
}

/// Takes one heap of growth budget for a placement of `size` bytes that will
/// make a heap; `None` when the budget refuses one, and the copy is committed
/// on its own. It takes the allocator, not just the counts, so it is reachable
/// only through the guard: the mutex is the barrier that makes the check and
/// the take one step against every other miss, and the reservation is in flight
/// before that guard is released. The bytes go back when the [`Reservation`] is
/// let go, however the factory ends.
fn reserve<H>(slabs: &mut Slabs<H>, size: u64) -> Option<Reservation> {
    let counts = slabs.counts;
    let kept = pressure(counts.kept.load(Relaxed), counts.reserved.load(Relaxed));
    if !may_grow(counts.live.load(Relaxed), kept, size) {
        return None;
    }
    counts.reserved.fetch_add(HEAP, Relaxed);
    Some(Reservation(counts))
}

/// The heap placed in now, and its next free offset.
struct Now<H> {
    heap: H,
    next: u64,
    book: Arc<Book>,
}

/// The heaps copies are placed in, of `H` (a host heap; a stand-in in the
/// tests).
struct Slabs<H> {
    counts: &'static Counts,
    now: Option<Now<H>>,
}

impl<H: Clone> Slabs<H> {
    /// Tries to place `bytes` (already a multiple of [`ALIGN`]) in the heap
    /// placed in now, making no new one: the heap, the offset in it, and the
    /// place to keep with the copy.
    fn try_fit(&mut self, bytes: u64) -> Option<(H, u64, Placed)> {
        let counts = self.counts;
        let n = self.now.as_mut()?;
        let (at, end) = fit(n.next, bytes)?;
        n.next = end;
        counts.live.fetch_add(bytes, Relaxed);
        let placed = Placed {
            book: n.book.clone(),
            bytes,
        };
        Some((n.heap.clone(), at, placed))
    }
}

/// Places a copy of `size` bytes in `slabs`, releasing the mutex across `make`
/// (`device.CreateHeap`) and across any retired or replaced heap's drop, so
/// concurrent recording threads are never stalled by a 16 MiB kernel heap
/// creation. A miss reserves the candidate heap's bytes under the mutex
/// ([`reserve`]), counted with the heaps kept, before it releases the mutex to
/// make one, so a burst of misses cannot all pass [`may_grow`] and commit heaps
/// at once past the budget. The heap placed in now stays across `make` while
/// copies still hold it, so its tail can serve smaller concurrent copies.
///
/// This is the one function that sees both sides of the guard — s2's
/// `place_locked` (`f77f29d3`, after upstream `134918fa`), which did not let
/// the guard go — and it is where the drop-after-the-unlock shape is kept.
fn place_in<H: Clone>(
    slabs: &Mutex<Slabs<H>>,
    size: u64,
    make: impl FnOnce() -> Option<H>,
) -> Option<(H, u64, Placed)> {
    if size == 0 || size > LARGEST {
        return None;
    }
    let bytes = size.next_multiple_of(ALIGN);
    // A heap let go is always dropped after the slab mutex is released. Both
    // retirement sites below can fire in one call (a drained current heap
    // before `make`, then another thread's installed heap after it), so they
    // accumulate here rather than overwrite: an overwrite would drop the first
    // retired heap at the assignment, under the mutex.
    let mut retired: Vec<H> = Vec::new();
    let (counts, reservation) = {
        let mut s = slabs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = s.try_fit(bytes) {
            return Some(hit);
        }
        // A drained current heap cannot serve this copy and must stop pinning
        // its budget before the pre-make check. Drop its Book under the lock —
        // an atomic, so `kept` drops at once — but defer the heap, which may
        // be the last reference and whose release waits in the driver, until
        // the mutex is let go.
        if s.now
            .as_ref()
            .is_some_and(|n| Arc::strong_count(&n.book) == 1)
            && let Some(now) = s.now.take()
        {
            let Now { heap, book, .. } = now;
            drop(book);
            retired.push(heap);
        }
        // Reserve the candidate under the mutex, so concurrent misses cannot
        // all pass the budget check with nothing counted as in flight. The
        // guard is the barrier: `reserve` takes `&mut Slabs`, so no caller can
        // take budget without it.
        let counts = s.counts;
        let reservation = reserve(&mut s, bytes)?;
        (counts, reservation)
    };
    // `make` runs unlocked; the reservation goes back even if it panics.
    let heap = make();
    let mut s = slabs.lock().unwrap_or_else(|e| e.into_inner());
    drop(reservation);
    if let Some(hit) = s.try_fit(bytes) {
        return Some(hit);
    }
    // The heap placed in now does not fit this copy. If its copies are all
    // gone, retire it: its book goes now (an atomic, so `kept` drops at once
    // and the budget below sees the truth, not a heap pinning bytes that serve
    // nothing); only the heap waits for the lock. It joins any heap the
    // pre-make check retired — both drop after the lock is let go, never under
    // it.
    if s.now
        .as_ref()
        .is_some_and(|n| Arc::strong_count(&n.book) == 1)
        && let Some(now) = s.now.take()
    {
        retired.push(now.heap);
    }
    if !may_grow(counts.live.load(Relaxed), counts.kept.load(Relaxed), bytes) {
        return None;
    }
    let Some(heap) = heap else {
        return None;
    };
    // The charge comes *after* the install: from the re-binding above until the
    // move below, the heap is a local of this function, held while the guard
    // is — so the statement after the re-binding is the move itself, and no
    // `return`, `?` or panic can sit in between and release the heap under the
    // lock. Both statements run under the guard, and the replaced heap is
    // dropped below, after it is let go.
    let replaced = s.now.replace(Now {
        heap,
        next: 0,
        book: Arc::new(Book { counts }),
    });
    counts.kept.fetch_add(HEAP, Relaxed);
    let result = s.try_fit(bytes);
    drop(s);
    if let Some(now) = replaced {
        drop(now);
    }
    drop(retired);
    result
}

static SLABS: Mutex<Slabs<ID3D12Heap>> = Mutex::new(Slabs {
    counts: &COUNTS,
    now: None,
});

/// Whether owned-copy slab placement is on (`LARP_COPY_SLAB`; unset, or
/// anything but `0`/`off`, leaves it on — `perf_flags`' own words, read once).
fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::perf_flags::env_bool(&ON, "LARP_COPY_SLAB", "owned-copy slab heaps")
}

/// A heap and an offset in it, never placed before, for a buffer of
/// `size` bytes, and the place to keep with the copy; `None` for a copy to
/// commit on its own.
pub(crate) fn place(size: u64) -> Option<(ID3D12Heap, u64, Placed)> {
    if !enabled() {
        return None;
    }
    place_in(&SLABS, size, make)
}

fn make() -> Option<ID3D12Heap> {
    let host = crate::host::host()?;
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: HEAP,
        Properties: D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        },
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    let made = unsafe { host.device.CreateHeap(&desc, &mut heap) };
    let Some(heap) = made.as_ref().ok().and(heap) else {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(error = ?made.err(), "host copies: no heap to place them in: each is made on its own (said once)")
        });
        return None;
    };
    crate::hostmem::heap(crate::hostmem::Pool::Copies, &heap);
    crate::host::name(&heap, || "host copies of memory the GPU owns".to_owned());
    tracing::debug!(
        live_mb = COUNTS.live.load(Relaxed) >> 20,
        kept_mb = (COUNTS.kept.load(Relaxed) + HEAP) >> 20,
        "host copies: a heap made for copies of memory the GPU owns"
    );
    Some(heap)
}

#[cfg(test)]
mod tests {
    use std::sync::Weak;
    use std::sync::atomic::{AtomicU32, AtomicUsize};
    use std::thread;

    use super::*;

    fn counts() -> &'static Counts {
        Box::leak(Box::default())
    }

    #[test]
    fn copies_are_placed_one_after_another_on_64_kib() {
        assert_eq!(fit(0, 1), Some((0, ALIGN)));
        assert_eq!(fit(ALIGN, 3 * ALIGN), Some((ALIGN, 4 * ALIGN)));
        assert_eq!(fit(ALIGN + 1, ALIGN), Some((2 * ALIGN, 3 * ALIGN)));
    }

    #[test]
    fn a_copy_that_does_not_fit_asks_for_a_new_heap() {
        assert_eq!(fit(HEAP - ALIGN, ALIGN), Some((HEAP - ALIGN, HEAP)));
        assert_eq!(fit(HEAP - ALIGN, ALIGN + 1), None);
        assert_eq!(fit(HEAP, 1), None);
        assert_eq!(fit(u64::MAX - 1, ALIGN), None);
    }

    #[test]
    fn the_largest_copy_fits_a_fresh_heap_many_times() {
        const { assert!(LARGEST <= HEAP / 16) };
        assert_eq!(fit(0, LARGEST), Some((0, LARGEST)));
    }

    /// One heap of headroom, and what the budget answers once it is taken: a
    /// placement may make a heap while the heaps kept *and* the heaps being
    /// made stay within twice the copies alive, the slack and the heap being
    /// filled. 48 MiB kept leaves room for exactly one more heap inside the
    /// 64 MiB slack.
    #[test]
    fn a_heap_being_made_counts_against_the_budget() {
        let kept = 3 * HEAP;
        assert!(
            may_grow(0, pressure(kept, 0), ALIGN),
            "the last heap of headroom"
        );
        assert!(
            !may_grow(0, pressure(kept, HEAP), ALIGN),
            "the same heap, already being made, is past the bound"
        );
        // Nothing reserved leaves the check as it was; a reserved heap counts
        // as kept, never as nothing in flight.
        assert_eq!(pressure(kept, 0), kept);
        assert_eq!(pressure(kept, HEAP), kept + HEAP);
    }

    /// A burst of misses near the budget: the first takes the one heap of
    /// headroom, the rest are refused, so the heaps committed at once stay
    /// within the bound. Without the reservation every one of them would pass
    /// [`may_grow`] with nothing counted in flight, and five 16 MiB heaps
    /// would be committed at once — twice the slack over the bound.
    #[test]
    fn a_burst_of_misses_takes_the_budget_for_one_heap() {
        let c = counts();
        // The bound leaves one heap: 48 MiB kept, 64 MiB slack, nothing alive.
        c.kept.store(3 * HEAP, Relaxed);
        // Taken through the guard, as a placement takes it: `reserve` needs the
        // allocator, so nothing can take budget without the mutex.
        let slabs = Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
        });
        let mut s = slabs.lock().unwrap();
        let taken: Vec<Option<Reservation>> = (0..5).map(|_| reserve(&mut s, ALIGN)).collect();
        assert_eq!(
            taken.iter().filter(|r| r.is_some()).count(),
            1,
            "one heap of headroom, taken once"
        );
        let left = reserve(&mut s, ALIGN);
        assert!(left.is_none(), "the headroom is still taken");
    }

    /// The reservation is given back when it goes, so a heap that was never
    /// made gives its budget back: the refused burst leaves nothing in
    /// flight, and the next miss takes the headroom again.
    #[test]
    fn a_reservation_given_back_leaves_the_budget_as_it_was() {
        let c = counts();
        c.kept.store(3 * HEAP, Relaxed);
        let slabs = Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
        });
        let mut s = slabs.lock().unwrap();
        let first = reserve(&mut s, ALIGN).expect("one heap of headroom");
        assert!(reserve(&mut s, ALIGN).is_none(), "the headroom is taken");
        drop(first);
        assert!(reserve(&mut s, ALIGN).is_some(), "given back when let go");
    }

    /// A factory that unwinds leaves no reservation behind: the budget is not
    /// a heap smaller for the rest of the run because one `CreateHeap`
    /// panicked.
    #[test]
    fn a_reservation_released_by_a_panic_frees_the_budget() {
        let c = counts();
        c.kept.store(3 * HEAP, Relaxed);
        let slabs = Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
        });
        let mut s = slabs.lock().unwrap();
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _held = reserve(&mut s, ALIGN).expect("one heap of headroom");
            panic!("the heap's factory unwinds");
        }));
        assert!(unwound.is_err(), "the factory's panic is the test's");
        assert!(
            reserve(&mut s, ALIGN).is_some(),
            "the budget is as it was before the panic"
        );
    }

    #[test]
    fn copies_and_heaps_are_counted_until_let_go() {
        let c = counts();
        let slabs = Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
        });
        let a = place_in(&slabs, 1, || Some(1)).unwrap();
        let b = place_in(&slabs, ALIGN + 1, || unreachable!()).unwrap();
        assert_eq!((a.0, a.1, b.0, b.1), (1, 0, 1, ALIGN));
        assert_eq!(
            (c.live.load(Relaxed), c.kept.load(Relaxed)),
            (3 * ALIGN, HEAP)
        );
        assert!(place_in(&slabs, LARGEST + 1, || unreachable!()).is_none());
        drop((a, b));
        assert_eq!(c.live.load(Relaxed), 0);
        // The heap placed in now is still kept.
        assert_eq!(c.kept.load(Relaxed), HEAP);
        slabs.lock().unwrap().now = None;
        assert_eq!(c.kept.load(Relaxed), 0);
    }

    /// The heap is made with the slab mutex let go, so a 16 MiB `CreateHeap`
    /// is not a wait for every other thread placing a copy.
    #[test]
    fn slabs_mutex_is_released_across_heap_creation() {
        let c = counts();
        let slabs = Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
        });
        let placed = place_in(&slabs, ALIGN, || {
            assert!(
                slabs.try_lock().is_ok(),
                "SLABS mutex must not be held during CreateHeap"
            );
            Some(42)
        })
        .unwrap();
        assert_eq!((placed.0, placed.1), (42, 0));
        assert_eq!(c.live.load(Relaxed), ALIGN);
        assert_eq!(c.kept.load(Relaxed), HEAP);
        drop(placed);
        slabs.lock().unwrap().now = None;
        assert_eq!(c.live.load(Relaxed), 0);
        assert_eq!(c.kept.load(Relaxed), 0);
    }

    /// A miss whose factory fails is still placed when another thread's heap
    /// landed while it was unlocked: the reservation is not wasted on the
    /// heap that was never made.
    #[test]
    fn failed_creation_can_still_use_a_concurrent_placement() {
        let c = counts();
        let slabs = Mutex::new(Slabs {
            counts: c,
            now: None,
        });
        let second = place_in(&slabs, ALIGN, || {
            let first = place_in(&slabs, ALIGN, || Some(7)).expect("other heap");
            assert_eq!((first.0, first.1), (7, 0));
            None
        })
        .expect("reuse the installed heap");
        assert_eq!((second.0, second.1), (7, ALIGN));
        assert_eq!(c.kept.load(Relaxed), HEAP);
        assert_eq!(c.live.load(Relaxed), ALIGN);
    }

    /// Two misses that both make a heap commit one: the loser's heap is let go
    /// and counts nothing as kept.
    #[test]
    fn concurrent_heap_creation_reuses_winner_without_double_counting_kept() {
        let c = counts();
        let slabs = Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
        });
        let mut winner_placed = None;
        let loser_placed = place_in(&slabs, ALIGN, || {
            // Simulate a second thread racing to create and install heap #100
            // while this thread is unlocked inside CreateHeap.
            winner_placed = place_in(&slabs, ALIGN, || Some(100));
            Some(200)
        })
        .unwrap();
        let winner_placed = winner_placed.unwrap();
        // Both placements land in heap #100 at disjoint 64 KiB offsets, and
        // heap #200 is dropped without adding to `kept`.
        assert_eq!((winner_placed.0, winner_placed.1), (100, 0));
        assert_eq!((loser_placed.0, loser_placed.1), (100, ALIGN));
        assert_eq!(c.live.load(Relaxed), 2 * ALIGN);
        assert_eq!(c.kept.load(Relaxed), HEAP);
    }

    /// A stand-in heap that says where it was let go: while the allocator's
    /// lock was held, or after it.
    struct Stand {
        probe: Arc<Probe>,
    }

    impl Clone for Stand {
        fn clone(&self) -> Self {
            Stand {
                probe: self.probe.clone(),
            }
        }
    }

    impl Drop for Stand {
        fn drop(&mut self) {
            self.probe.say();
        }
    }

    /// Counts the stand-in heaps let go under the allocator's lock, and after
    /// it: `try_lock` on that lock answers `WouldBlock` while this thread
    /// holds it, as it would waiting for another holder. A stand-in heap is
    /// all a release can be seen through, so the probe holds the lock weakly
    /// and looks at it from the heap's `Drop`.
    struct Probe {
        lock: Weak<Mutex<Slabs<Stand>>>,
        under: AtomicU32,
        outside: AtomicU32,
    }

    impl Probe {
        fn say(&self) {
            let held = self
                .lock
                .upgrade()
                .is_some_and(|slabs| slabs.try_lock().is_err());
            let count = if held { &self.under } else { &self.outside };
            count.fetch_add(1, Relaxed);
        }
    }

    /// A heap let go is released after the lock, not under it: it may be the
    /// heap's last reference, and its release then waits in the driver while
    /// every other placement waits on the lock (upstream `134918fa`, #6276).
    /// Both ways a heap can be let go are driven — replaced by the heap made
    /// for this copy, and retired because its copies are gone while the bound
    /// refuses a new one — through the allocator's own `place_in`, not a copy
    /// of it, so an edit that held the guard across either release reds here.
    #[test]
    fn the_heap_let_go_is_released_after_the_lock() {
        // Sixteen copies of the largest size fill a heap exactly; the two
        // counts below rest on it.
        const { assert!(HEAP == 16 * LARGEST) };
        // The allocator outlives the heaps, as `SLABS` does.
        let counts = counts();
        let slabs = Arc::new(Mutex::new(Slabs { counts, now: None }));
        let probe = Arc::new(Probe {
            lock: Arc::downgrade(&slabs),
            under: AtomicU32::new(0),
            outside: AtomicU32::new(0),
        });
        let stand = || Stand {
            probe: probe.clone(),
        };
        // Sixteen fill a heap; the seventeenth is placed in a second, and the
        // first is let go — with its copies still alive, so only the heap goes.
        let mut kept = Vec::new();
        for n in 0..16 {
            let placed = place_in(&slabs, LARGEST, || Some(stand()));
            assert!(
                placed.is_some(),
                "copy {n} of the largest size into a fresh heap"
            );
            kept.push(placed.unwrap());
        }
        let placed = place_in(&slabs, LARGEST, || Some(stand()));
        assert!(placed.is_some(), "the first copy of a second heap");
        kept.push(placed.unwrap());
        assert_eq!(
            (probe.under.load(Relaxed), probe.outside.load(Relaxed)),
            (0, 1),
            "the heap let go for a new one is released once, outside the lock"
        );
        // The other way: the second heap is filled, its copies let go, and the
        // bound refuses a third — so the drained heap is retired, and released
        // outside the lock as well.
        for n in 0..15 {
            let placed = place_in(&slabs, LARGEST, || Some(stand()));
            assert!(placed.is_some(), "copy {n} more into the second heap");
            kept.push(placed.unwrap());
        }
        drop(kept);
        counts.kept.store(4 * HEAP + SLACK, Relaxed);
        let outside = probe.outside.load(Relaxed);
        let refused = place_in(&slabs, LARGEST, || Some(stand()));
        assert!(refused.is_none(), "the bound refuses a third heap");
        assert_eq!(
            (probe.under.load(Relaxed), probe.outside.load(Relaxed)),
            (0, outside + 1),
            "the heap a refused placement retires is released once, outside the lock"
        );
        assert_eq!(
            probe.under.load(Relaxed),
            0,
            "a heap was released under the lock"
        );
    }

    /// A heap stand-in whose every clone counts its drops under its own heap
    /// id, so a test can say which heap dropped, and which of those drops ran
    /// with the SLABS mutex held (`under`) apart from those after it
    /// (`outside`). The `Drop` itself never panics: a probe that panicked while
    /// the mutex was held would unwind with other heaps still to drop in the
    /// same unwinding, abort the binary, and take the other tests' results with
    /// it. Each test reads the two counts at its end instead, so a regression is
    /// one named failure with the suite intact.
    #[derive(Clone)]
    struct DropProbe {
        id: usize,
        drops: Arc<Mutex<Vec<usize>>>,
        under: Arc<AtomicUsize>,
        outside: Arc<AtomicUsize>,
        slabs: Weak<Mutex<Slabs<DropProbe>>>,
    }

    impl Drop for DropProbe {
        fn drop(&mut self) {
            let held = self
                .slabs
                .upgrade()
                .is_some_and(|slabs| slabs.try_lock().is_err());
            let count = if held { &self.under } else { &self.outside };
            count.fetch_add(1, Relaxed);
            let mut drops = self.drops.lock().unwrap_or_else(|e| e.into_inner());
            if drops.len() <= self.id {
                drops.resize(self.id + 1, 0);
            }
            drops[self.id] += 1;
        }
    }

    /// The heap a miss retires, by name: heap #0's copies are gone and it
    /// cannot fit the copy, so it drops — once, after the mutex is let go.
    #[test]
    fn retired_heap_is_dropped_after_slabs_mutex_is_released() {
        let c = counts();
        let drops = Arc::new(Mutex::new(Vec::new()));
        let under = Arc::new(AtomicUsize::new(0));
        let outside = Arc::new(AtomicUsize::new(0));
        let slabs = Arc::new(Mutex::new(Slabs::<DropProbe> {
            counts: c,
            now: None,
        }));
        let probe = |id: usize| DropProbe {
            id,
            drops: Arc::clone(&drops),
            under: Arc::clone(&under),
            outside: Arc::clone(&outside),
            slabs: Arc::downgrade(&slabs),
        };

        // Install heap #0, then let its copy go: the heap is then claimed only
        // by the slab itself, so a miss retires it.
        let first = place_in(&slabs, LARGEST, || Some(probe(0))).unwrap();
        drop(first);
        // Fill the heap so the next copy misses.
        slabs.lock().unwrap().now.as_mut().unwrap().next = HEAP;
        let before = drops.lock().unwrap()[0];

        let next = place_in(&slabs, LARGEST, || Some(probe(1))).unwrap();
        // Heap #0 is retired (no copies left): it is dropped, and the drop ran
        // after the SLABS mutex was let go (the probe read `try_lock` at its
        // drop). Heap #1 is the one installed, so it has not dropped.
        assert_eq!(
            drops.lock().unwrap()[0],
            before + 1,
            "the retired heap is dropped"
        );
        assert_eq!(c.kept.load(Relaxed), HEAP);

        drop(next);
        let old = slabs.lock().unwrap().now.take();
        drop(old);
        assert_eq!(c.live.load(Relaxed), 0);
        assert_eq!(c.kept.load(Relaxed), 0);
        assert_eq!(
            under.load(Relaxed),
            0,
            "a heap was dropped with the SLABS mutex held"
        );
        assert!(outside.load(Relaxed) >= 2, "both heaps' drops were seen");
    }

    /// The heap a new installation replaces, and a candidate left unused when a
    /// concurrent placement wins the tail, are both dropped after the SLABS
    /// mutex is released (each probe reads `try_lock` at its drop, and the test
    /// reads the counts at its end). The unused candidate goes on the early
    /// return after `make`, so both drop paths are covered here, not only the
    /// retired-heap one.
    #[test]
    fn replaced_and_unused_heaps_are_dropped_after_slabs_mutex_is_released() {
        let c = counts();
        let drops = Arc::new(Mutex::new(Vec::new()));
        let under = Arc::new(AtomicUsize::new(0));
        let outside = Arc::new(AtomicUsize::new(0));
        let slabs = Arc::new(Mutex::new(Slabs::<DropProbe> {
            counts: c,
            now: None,
        }));
        let next = AtomicUsize::new(0);
        let probe = || DropProbe {
            id: next.fetch_add(1, Relaxed),
            drops: Arc::clone(&drops),
            under: Arc::clone(&under),
            outside: Arc::clone(&outside),
            slabs: Arc::downgrade(&slabs),
        };

        // Install heap #0 with a live copy, then fill it so the next copy
        // misses.
        let first = place_in(&slabs, LARGEST, || Some(probe())).unwrap();
        slabs.lock().unwrap().now.as_mut().unwrap().next = HEAP;

        // A miss installs heap #1: heap #0 is replaced. Its copy is still
        // alive, so its book stays, but the heap itself is dropped after the
        // lock is let go.
        let second = place_in(&slabs, LARGEST, || Some(probe())).unwrap();
        assert_eq!(drops.lock().unwrap()[0], 1, "heap #0 is the replaced one");
        assert_eq!(c.kept.load(Relaxed), 2 * HEAP);

        // Fill heap #1, then miss again. A concurrent placement inside this
        // call's factory installs heap #2 (replacing heap #1), so this call's
        // own candidate (heap #3) is unused and drops on the early return after
        // `make`. Both drop after the lock is let go; heap #2 stays in place.
        slabs.lock().unwrap().now.as_mut().unwrap().next = HEAP;
        let mut inner = None;
        let third = place_in(&slabs, LARGEST, || {
            inner = Some(place_in(&slabs, ALIGN, || Some(probe())).unwrap());
            Some(probe()) // unused: the inner placement already took the tail
        })
        .unwrap();
        {
            let d = drops.lock().unwrap();
            assert_eq!(d[1], 1, "heap #1 is the replaced one");
            assert_eq!(d[2], 0, "heap #2 is installed, not dropped");
            assert_eq!(d[3], 1, "the unused candidate (heap #3) is dropped");
        }
        assert_eq!(slabs.lock().unwrap().now.as_ref().unwrap().heap.id, 2);
        assert_eq!(c.kept.load(Relaxed), 3 * HEAP);

        drop((first, second, third, inner.unwrap()));
        let old = slabs.lock().unwrap().now.take();
        drop(old);
        assert_eq!(c.live.load(Relaxed), 0);
        assert_eq!(c.kept.load(Relaxed), 0);
        assert_eq!(
            under.load(Relaxed),
            0,
            "a heap was dropped with the SLABS mutex held"
        );
        assert!(outside.load(Relaxed) >= 4, "every heap's drops were seen");
    }

    /// One `place_in` call can retire twice: its pre-make check retires a
    /// drained current heap, then while the call runs unlocked in `make`
    /// another placement installs a heap that the post-make check retires too.
    /// Both retired heaps must drop after the mutex is released — the post-make
    /// site must not overwrite (and so drop under the lock) the pre-make
    /// retirement. Every DropProbe drop reads `try_lock` at the drop and the
    /// test reads `under` at its end, so a drop under the lock (the overwrite)
    /// fails this test by name whatever the counts say.
    ///
    /// A heap's value is cloned into the returned tuple, and each copy counts
    /// its own drop, so a heap fully released counts twice: its tuple copy when
    /// the tuple is let go, and the slab's own copy when it is retired.
    #[test]
    fn both_retirement_sites_drop_their_heaps_after_the_mutex_is_released() {
        let c = counts();
        let drops = Arc::new(Mutex::new(Vec::new()));
        let under = Arc::new(AtomicUsize::new(0));
        let outside = Arc::new(AtomicUsize::new(0));
        let slabs = Arc::new(Mutex::new(Slabs::<DropProbe> {
            counts: c,
            now: None,
        }));
        let probe = |id: usize| DropProbe {
            id,
            drops: Arc::clone(&drops),
            under: Arc::clone(&under),
            outside: Arc::clone(&outside),
            slabs: Arc::downgrade(&slabs),
        };

        // Install heap #0 and let the whole tuple go: its copy counts its drop,
        // and the slab's own copy is left as the one a miss retires. Fill the
        // heap so the miss cannot fit its tail.
        let first = place_in(&slabs, LARGEST, || Some(probe(0))).unwrap();
        drop(first);
        assert_eq!(
            drops.lock().unwrap()[0],
            1,
            "heap #0's tuple copy is dropped"
        );
        slabs.lock().unwrap().now.as_mut().unwrap().next = HEAP;

        // A miss retires heap #0's slab copy before `make`. Inside the unlocked
        // `make`, a nested placement installs heap #1; its whole tuple is let go
        // and the heap is filled, so the outer call's post-make check retires
        // heap #1's slab copy too. Heap #2 is the outer candidate, installed.
        let placed = place_in(&slabs, LARGEST, || {
            let inner_copy = place_in(&slabs, ALIGN, || Some(probe(1))).unwrap();
            drop(inner_copy);
            slabs.lock().unwrap().now.as_mut().unwrap().next = HEAP;
            Some(probe(2))
        })
        .unwrap();
        {
            let d = drops.lock().unwrap();
            // Each retired heap counted both copies: its tuple's (let go above)
            // and the slab's (retired, dropped after the mutex — the probe
            // asserted that at each drop). Heap #2 is installed, not dropped.
            assert_eq!(
                d.len(),
                2,
                "heaps #0 and #1 released, #2 installed: {:?}",
                d
            );
            assert_eq!(d[0], 2, "heap #0's copies are both dropped");
            assert_eq!(d[1], 2, "heap #1's copies are both dropped");
        }
        assert_eq!(slabs.lock().unwrap().now.as_ref().unwrap().heap.id, 2);
        assert_eq!(c.kept.load(Relaxed), HEAP);
        assert_eq!(c.live.load(Relaxed), LARGEST);

        drop(placed);
        assert_eq!(
            drops.lock().unwrap()[2],
            1,
            "heap #2's tuple copy is dropped"
        );
        let old = slabs.lock().unwrap().now.take();
        drop(old);
        assert_eq!(c.live.load(Relaxed), 0);
        assert_eq!(c.kept.load(Relaxed), 0);
        assert_eq!(
            drops.lock().unwrap()[2],
            2,
            "heap #2's slab copy is dropped"
        );
        assert_eq!(
            under.load(Relaxed),
            0,
            "a heap was dropped with the SLABS mutex held"
        );
        assert!(outside.load(Relaxed) >= 6, "every heap's drops were seen");
    }

    /// Five threads miss together from a fresh slab. No wall-clock deadline: a
    /// barrier starts them together and the joins wait as long as scheduling
    /// needs, so a loaded runner cannot fail this spuriously (the earlier
    /// `recv_timeout(1 s)` could). A regression that calls `make` under SLABS is
    /// caught immediately and deterministically by
    /// `slabs_mutex_is_released_across_heap_creation`'s `try_lock` probe.
    #[test]
    fn concurrent_misses_coalesce_on_one_heap_without_a_deadline() {
        const THREADS: usize = 5;
        let c = counts();
        let slabs = Arc::new(Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
        }));
        let barrier = Arc::new(std::sync::Barrier::new(THREADS));
        let mut handles = Vec::with_capacity(THREADS);

        for id in 0..THREADS {
            let slabs = Arc::clone(&slabs);
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                place_in(&slabs, ALIGN, || Some(id as u32 + 1))
            }));
        }
        let results: Vec<Option<(u32, u64, Placed)>> =
            handles.into_iter().map(|h| h.join().unwrap()).collect();

        // The first miss always creates and installs; the rest coalesce on it or
        // reserve alongside it. How many land depends only on scheduling, so the
        // assertions are on the invariants, not the counts.
        let placed: Vec<(u32, u64)> = results
            .iter()
            .filter_map(|r| r.as_ref().map(|(heap, offset, _)| (*heap, *offset)))
            .collect();
        assert!(!placed.is_empty(), "at least one copy is placed");
        let winner = placed[0].0;
        assert!(
            placed.iter().all(|(heap, _)| *heap == winner),
            "every placed copy shares the one heap"
        );
        let mut offsets: Vec<u64> = placed.iter().map(|(_, offset)| *offset).collect();
        offsets.sort_unstable();
        offsets.dedup();
        assert_eq!(offsets.len(), placed.len(), "offsets are distinct");
        // Exactly one heap is kept, whatever the interleaving: a second install
        // would need a post-make miss, and the installed heap's tail fits all of
        // them. Nothing is left reserved.
        assert_eq!(c.kept.load(Relaxed), HEAP);
        assert_eq!(c.reserved.load(Relaxed), 0);
        assert_eq!(c.live.load(Relaxed), placed.len() as u64 * ALIGN);

        drop(results);
        let old = slabs.lock().unwrap().now.take();
        drop(old);
        assert_eq!(c.live.load(Relaxed), 0);
        assert_eq!(c.kept.load(Relaxed), 0);
    }

    /// Near the budget (48 MiB kept of the 64 MiB slack), a burst of five
    /// concurrent misses reserves under SLABS: only the headroom for one heap is
    /// in flight, the rest fall back to their own buffers, and the committed
    /// bytes never pass the cap. Without the reservation all five would pass
    /// `may_grow` with nothing counted and commit 16 MiB heaps at once (a 128 MiB
    /// peak, twice the cap).
    #[test]
    fn concurrent_misses_near_the_budget_create_at_most_one_heap() {
        const THREADS: usize = 5;
        let c = counts();
        c.kept.store(3 * HEAP, Relaxed);
        let slabs = Arc::new(Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
        }));
        let creators = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(std::sync::Barrier::new(THREADS));
        let mut handles = Vec::with_capacity(THREADS);

        for id in 0..THREADS {
            let slabs = Arc::clone(&slabs);
            let creators = Arc::clone(&creators);
            let peak = Arc::clone(&peak);
            let barrier = Arc::clone(&barrier);
            handles.push(thread::spawn(move || {
                barrier.wait();
                place_in(&slabs, ALIGN, || {
                    creators.fetch_add(1, Relaxed);
                    let in_flight = (c.kept.load(Relaxed) + c.reserved.load(Relaxed)) as usize;
                    peak.fetch_max(in_flight, Relaxed);
                    Some(id as u32 + 1)
                })
            }));
        }
        let results: Vec<Option<(u32, u64, Placed)>> =
            handles.into_iter().map(|h| h.join().unwrap()).collect();

        // The headroom is one heap: the first miss reserves it, every other miss
        // is refused at the budget check or placed in the installed heap. At most
        // one `CreateHeap` runs per burst.
        assert!(
            creators.load(Relaxed) <= 1,
            "creators {}",
            creators.load(Relaxed)
        );
        // Kept plus reserved, as seen inside a factory, never passes four heaps:
        // a stampede of five would show 48 + 80 MiB here.
        assert!(
            peak.load(Relaxed) <= 4 * HEAP as usize,
            "peak {}",
            peak.load(Relaxed)
        );
        // Every miss is placed or falls back to its own buffer; nothing
        // stranded.
        let placed = results.iter().filter(|r| r.is_some()).count();
        assert!(placed >= 1, "the creating miss is placed");
        assert_eq!(c.reserved.load(Relaxed), 0);
        assert_eq!(c.kept.load(Relaxed), 4 * HEAP);
        assert_eq!(c.live.load(Relaxed), placed as u64 * ALIGN);

        drop(results);
        let old = slabs.lock().unwrap().now.take();
        drop(old);
    }

    /// A full current heap with no live copies must be retired before the
    /// pre-make budget check. Three older heaps remain pinned by one copy each.
    /// The fourth heap is drained through ordinary placements, so this reaches
    /// the production state without injecting internal state from the factory.
    #[test]
    fn a_drained_full_current_heap_is_retired_before_the_budget_check() {
        let c = counts();
        let slabs = Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
        });
        let mut pinned = Vec::new();

        for heap_id in 0..4 {
            let mut copies = Vec::with_capacity((HEAP / ALIGN) as usize);
            for _ in 0..(HEAP / ALIGN) {
                let (heap, _, placed) =
                    place_in(&slabs, ALIGN, || Some(heap_id)).expect("each heap fits");
                assert_eq!(heap, heap_id);
                copies.push(placed);
            }
            if heap_id < 3 {
                pinned.push(copies.pop().expect("keep one copy in each older heap"));
            }
            drop(copies);
        }

        {
            let s = slabs.lock().unwrap();
            let now = s.now.as_ref().expect("the fourth heap remains current");
            assert_eq!(now.next, HEAP);
            assert_eq!(Arc::strong_count(&now.book), 1);
        }
        assert_eq!(c.live.load(Relaxed), 3 * ALIGN);
        assert_eq!(c.kept.load(Relaxed), 4 * HEAP);
        assert_eq!(c.reserved.load(Relaxed), 0);

        let placed = place_in(&slabs, ALIGN, || Some(4))
            .expect("retiring the drained current heap frees one heap of budget");
        assert_eq!((placed.0, placed.1), (4, 0));
        assert_eq!(c.live.load(Relaxed), 4 * ALIGN);
        assert_eq!(c.kept.load(Relaxed), 4 * HEAP);
        assert_eq!(c.reserved.load(Relaxed), 0);

        drop(placed);
        drop(pinned);
        let now = slabs.lock().unwrap().now.take();
        drop(now);
        assert_eq!(c.live.load(Relaxed), 0);
        assert_eq!(c.kept.load(Relaxed), 0);
    }

    /// A factory that unwinds gives its reservation back: the budget is not a
    /// heap smaller for the rest of the run.
    #[test]
    fn a_panicking_heap_factory_releases_its_reservation() {
        let c = counts();
        let slabs = Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = place_in(&slabs, ALIGN, || -> Option<u32> {
                panic!("simulated heap creation panic");
            });
        }));
        assert!(result.is_err());
        assert_eq!(c.reserved.load(Relaxed), 0);
        assert_eq!(c.kept.load(Relaxed), 0);
        assert_eq!(c.live.load(Relaxed), 0);
    }

    /// Places 200,000 copies of 64 KiB, the `n`th let go `life(n)` copies
    /// later (never for `None`), and checks after each that the heaps kept
    /// stay within twice the most copies alive so far, the slack and the
    /// heap being filled. Returns the copies placed, those left to commit,
    /// and the bytes of copies alive and of heaps kept at the end.
    fn churn(life: impl Fn(u32) -> Option<u32>) -> (u32, u32, u64, u64) {
        let c = counts();
        let slabs = Mutex::new(Slabs::<u32> {
            counts: c,
            now: None,
        });
        let mut alive: std::collections::BTreeMap<u32, Vec<Placed>> = Default::default();
        let mut forever = Vec::new();
        let (mut placed, mut committed, mut most) = (0, 0, 0);
        for n in 0..200_000u32 {
            alive.remove(&n);
            match place_in(&slabs, ALIGN, || Some(n)) {
                Some((_, _, p)) => {
                    placed += 1;
                    match life(n) {
                        Some(l) => alive.entry(n + l.max(1)).or_default().push(p),
                        None => forever.push(p),
                    }
                }
                None => committed += 1,
            }
            let (live, kept) = (c.live.load(Relaxed), c.kept.load(Relaxed));
            most = most.max(live);
            assert!(
                kept <= 2 * most + SLACK + HEAP,
                "kept {kept} most alive {most} at {n}"
            );
        }
        (
            placed,
            committed,
            c.live.load(Relaxed),
            c.kept.load(Relaxed),
        )
    }

    /// Copies let go after a few hundred others, as a frame's are: all are
    /// placed.
    #[test]
    fn short_lived_copies_are_all_placed() {
        let (placed, committed, _, kept) = churn(|n| Some(200 + n % 300));
        assert_eq!((placed, committed), (200_000, 0));
        // The copies of about two heaps alive at the end.
        assert!(kept <= 3 * HEAP, "kept {kept}");
    }

    /// Lifetimes from one copy to about 100,000, spread: the heaps kept stay
    /// within the bound, and every copy is placed or committed.
    #[test]
    fn staggered_lifetimes_stay_within_the_bound() {
        let (placed, committed, _, _) = churn(|n| Some(n.wrapping_mul(2_654_435_761) % 100_000));
        assert_eq!(placed + committed, 200_000);
    }

    /// One copy in seven kept for good pins every heap: past the bound the
    /// rest are committed on their own, and the heaps kept stay within it.
    #[test]
    fn copies_kept_for_good_fall_back_to_their_own_buffers() {
        let (placed, committed, _, _) = churn(|n| (n % 7 != 0).then_some(300));
        assert!(
            placed > 0 && committed > 0,
            "placed {placed} committed {committed}"
        );
    }
}
