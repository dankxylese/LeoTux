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
//! fit, a new heap is made and the last one is let go here: each placed copy
//! holds its heap (`crate::poolheap::hold`), so a heap goes with the last
//! copy in it, after the card is done with that copy. The heap let go is
//! handed back by [`place`] and released once the lock is let go: its release
//! can wait in the driver, and every other placement waits on that lock. A
//! copy larger than [`LARGEST`] is committed as before, and so is one whose
//! heap or placement the host refuses.
//!
//! **What heaps keep.** A copy that lives on keeps its whole heap, with the
//! ranges of copies gone before it. So the bytes of the copies alive
//! (`Counts::live`) and of the heaps they keep (`Counts::kept`) are
//! counted, and a heap is made only while the heaps kept, with it, stay
//! within twice the copies alive and [`SLACK`] ([`may_grow`]). Past that a
//! copy is committed on its own until copies are let go. So the heaps
//! kept never pass twice the most bytes of copies alive at once, the slack
//! and the heap being filled; a committed buffer each kept the bytes alive.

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
/// on its own. Call it with the slab mutex held: the check and the take are
/// then one step against every other miss, and the reservation is in flight
/// before the mutex is released. The bytes go back when the [`Reservation`]
/// is let go, however the factory ends.
fn reserve(counts: &'static Counts, size: u64) -> Option<Reservation> {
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

/// What a placement gave: the heap, the offset and the place to keep with
/// the copy (`None`: commit it on its own), and the heap placed in before,
/// if it was let go, to drop once the lock is let go: it may be the last
/// reference to the heap, and its release waits in the driver.
struct Placing<H> {
    placed: Option<(H, u64, Placed)>,
    gone: Option<H>,
}

impl<H: Clone> Slabs<H> {
    /// A heap and an offset in it, never placed before, for a buffer of
    /// `size` bytes, made by `make` if the last does not hold it; no
    /// placement for a copy to commit on its own.
    fn place(&mut self, size: u64, make: impl FnOnce() -> Option<H>) -> Placing<H> {
        let mut out = Placing {
            placed: None,
            gone: None,
        };
        if size == 0 || size > LARGEST {
            return out;
        }
        let bytes = size.next_multiple_of(ALIGN);
        let counts = self.counts;
        if let Some(n) = self.now.as_mut()
            && let Some((at, end)) = fit(n.next, bytes)
        {
            n.next = end;
            counts.live.fetch_add(bytes, Relaxed);
            let placed = Placed {
                book: n.book.clone(),
                bytes,
            };
            out.placed = Some((n.heap.clone(), at, placed));
            return out;
        }
        // The last heap is let go here: the copies in it hold it. Its book
        // goes now (an atomic); the heap after the lock.
        out.gone = self.now.take().map(|n| n.heap);
        if !may_grow(counts.live.load(Relaxed), counts.kept.load(Relaxed), bytes) {
            return out;
        }
        let Some(heap) = make() else { return out };
        let Some((at, end)) = fit(0, bytes) else {
            return out;
        };
        counts.kept.fetch_add(HEAP, Relaxed);
        let book = Arc::new(Book { counts });
        counts.live.fetch_add(bytes, Relaxed);
        let placed = Placed {
            book: book.clone(),
            bytes,
        };
        self.now = Some(Now {
            heap: heap.clone(),
            next: end,
            book,
        });
        out.placed = Some((heap, at, placed));
        out
    }
}

/// A placement in `slabs`: the lock, the placement, the unlock, and the heap
/// the placement let go only then — it may be the heap's last reference, and
/// its release waits in the driver while every other placement waits on that
/// lock. Every caller of [`Slabs::place`] goes through here, so the guard's
/// lifetime is one function's.
fn place_locked<H: Clone>(
    slabs: &Mutex<Slabs<H>>,
    size: u64,
    make: impl FnOnce() -> Option<H>,
) -> Option<(H, u64, Placed)> {
    let p = slabs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .place(size, make);
    // After the lock: the heap let go may be released here.
    drop(p.gone);
    p.placed
}

static SLABS: Mutex<Slabs<ID3D12Heap>> = Mutex::new(Slabs {
    counts: &COUNTS,
    now: None,
});

/// A heap and an offset in it, never placed before, for a buffer of
/// `size` bytes, and the place to keep with the copy; `None` for a copy to
/// commit on its own.
pub(crate) fn place(size: u64) -> Option<(ID3D12Heap, u64, Placed)> {
    place_locked(&SLABS, size, make)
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
    use std::sync::atomic::AtomicU32;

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
        let taken: Vec<Option<Reservation>> = (0..5).map(|_| reserve(c, ALIGN)).collect();
        assert_eq!(
            taken.iter().filter(|r| r.is_some()).count(),
            1,
            "one heap of headroom, taken once"
        );
        let left = reserve(c, ALIGN);
        assert!(left.is_none(), "the headroom is still taken");
    }

    /// The reservation is given back when it goes, so a heap that was never
    /// made gives its budget back: the refused burst leaves nothing in
    /// flight, and the next miss takes the headroom again.
    #[test]
    fn a_reservation_given_back_leaves_the_budget_as_it_was() {
        let c = counts();
        c.kept.store(3 * HEAP, Relaxed);
        let first = reserve(c, ALIGN).expect("one heap of headroom");
        assert!(reserve(c, ALIGN).is_none(), "the headroom is taken");
        drop(first);
        assert!(reserve(c, ALIGN).is_some(), "given back when let go");
    }

    /// A factory that unwinds leaves no reservation behind: the budget is not
    /// a heap smaller for the rest of the run because one `CreateHeap`
    /// panicked.
    #[test]
    fn a_reservation_released_by_a_panic_frees_the_budget() {
        let c = counts();
        c.kept.store(3 * HEAP, Relaxed);
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _held = reserve(c, ALIGN).expect("one heap of headroom");
            panic!("the heap's factory unwinds");
        }));
        assert!(unwound.is_err(), "the factory's panic is the test's");
        assert!(
            reserve(c, ALIGN).is_some(),
            "the budget is as it was before the panic"
        );
    }

    #[test]
    fn copies_and_heaps_are_counted_until_let_go() {
        let c = counts();
        let mut slabs = Slabs::<u32> {
            counts: c,
            now: None,
        };
        let a = slabs.place(1, || Some(1)).placed.unwrap();
        let b = slabs.place(ALIGN + 1, || unreachable!()).placed.unwrap();
        assert_eq!((a.0, a.1, b.0, b.1), (1, 0, 1, ALIGN));
        assert_eq!(
            (c.live.load(Relaxed), c.kept.load(Relaxed)),
            (3 * ALIGN, HEAP)
        );
        assert!(slabs.place(LARGEST + 1, || unreachable!()).placed.is_none());
        drop((a, b));
        assert_eq!(c.live.load(Relaxed), 0);
        // The heap placed in now is still kept.
        assert_eq!(c.kept.load(Relaxed), HEAP);
        slabs.now = None;
        assert_eq!(c.kept.load(Relaxed), 0);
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

    /// A heap let go for a new one is released after the lock, not under it:
    /// it may be the heap's last reference, and its release then waits in the
    /// driver while every other placement waits on the lock (upstream
    /// `134918fa`, #6276). Both ways a placement lets one go are driven —
    /// a new heap made, and the bound refusing one — through the allocator's
    /// own `place_locked`, not a copy of it, so an edit that held the guard
    /// across either release reds here.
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
        // first is let go.
        let mut kept = Vec::new();
        for n in 0..16 {
            let placed = place_locked(&slabs, LARGEST, || Some(stand()));
            assert!(
                placed.is_some(),
                "copy {n} of the largest size into a fresh heap"
            );
            kept.push(placed.unwrap());
        }
        let placed = place_locked(&slabs, LARGEST, || Some(stand()));
        assert!(placed.is_some(), "the first copy of a second heap");
        assert_eq!(
            (probe.under.load(Relaxed), probe.outside.load(Relaxed)),
            (0, 1),
            "the heap let go for a new one is released once, outside the lock"
        );
        // The copies still in it keep it, and the last of them goes outside
        // the lock too.
        kept.push(placed.unwrap());
        // The other way a heap is let go: the bound reached, so no third heap
        // may be made and the placement is refused. The second heap, full,
        // is handed back all the same, and outside the lock.
        counts.kept.store(4 * HEAP + SLACK, Relaxed);
        for n in 0..15 {
            let placed = place_locked(&slabs, LARGEST, || Some(stand()));
            assert!(placed.is_some(), "copy {n} into the second heap");
            kept.push(placed.unwrap());
        }
        let outside = probe.outside.load(Relaxed);
        let refused = place_locked(&slabs, LARGEST, || Some(stand()));
        assert!(refused.is_none(), "the bound refuses a third heap");
        assert_eq!(
            (probe.under.load(Relaxed), probe.outside.load(Relaxed)),
            (0, outside + 1),
            "the heap a refused placement lets go is released once, outside the lock"
        );
        drop(kept);
        assert_eq!(
            probe.under.load(Relaxed),
            0,
            "a heap was released under the lock"
        );
    }

    /// The heap let go for a new one comes back to the caller, to be let go
    /// after the lock, also when no new heap may be made: its share of the
    /// heaps kept goes at once, and a placement the bound refuses keeps no
    /// share it has to give back (upstream `134918fa`, #6276).
    #[test]
    fn the_heap_let_go_is_handed_back() {
        let c = counts();
        let mut slabs = Slabs::<u32> {
            counts: c,
            now: None,
        };
        let first = slabs.place(LARGEST, || Some(1));
        assert!(first.gone.is_none(), "nothing is let go for the first heap");
        let (_, _, keep) = first.placed.unwrap();
        // Fill its heap; the next placement makes a second, and hands the
        // first back.
        let mut alive = vec![keep];
        while slabs
            .now
            .as_ref()
            .is_some_and(|n| fit(n.next, LARGEST).is_some())
        {
            alive.push(slabs.place(LARGEST, || unreachable!()).placed.unwrap().2);
        }
        let second = slabs.place(LARGEST, || Some(2));
        assert_eq!(second.gone, Some(1));
        assert_eq!(second.placed.as_ref().map(|p| (p.0, p.1)), Some((2, 0)));
        drop(alive);
        drop(second);
        // With no new heap allowed (nothing alive, the bound reached) the
        // heap let go still comes back.
        c.kept.store(4 * HEAP + SLACK, Relaxed);
        while slabs
            .now
            .as_ref()
            .is_some_and(|n| fit(n.next, LARGEST).is_some())
        {
            drop(slabs.place(LARGEST, || unreachable!()));
        }
        let refused = slabs.place(LARGEST, || unreachable!());
        assert!(refused.placed.is_none());
        assert_eq!(refused.gone, Some(2));
    }

    /// Places 200,000 copies of 64 KiB, the `n`th let go `life(n)` copies
    /// later (never for `None`), and checks after each that the heaps kept
    /// stay within twice the most copies alive so far, the slack and the
    /// heap being filled. Returns the copies placed, those left to commit,
    /// and the bytes of copies alive and of heaps kept at the end.
    fn churn(life: impl Fn(u32) -> Option<u32>) -> (u32, u32, u64, u64) {
        let c = counts();
        let mut slabs = Slabs::<u32> {
            counts: c,
            now: None,
        };
        let mut alive: std::collections::BTreeMap<u32, Vec<Placed>> = Default::default();
        let mut forever = Vec::new();
        let (mut placed, mut committed, mut most) = (0, 0, 0);
        for n in 0..200_000u32 {
            alive.remove(&n);
            match slabs.place(ALIGN, || Some(n)).placed {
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
