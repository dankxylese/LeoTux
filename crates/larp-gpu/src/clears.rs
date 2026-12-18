//! The memory we make that vkd3d-proton must zero, counted by what it will do
//! with it: one line beside the frame line with `LARP_CARD_TIMES`
//! (`crate::cardcalls`'s family), silent otherwise.
//!
//! Why this line. `ID3D12CommandQueue::ExecuteCommandLists` does not submit; it
//! enqueues to the queue's worker (`command.c:24065`, `:26466`) — so a
//! multi-second `ExecuteCommandLists` measured on our thread is a *block*, and
//! the first candidate is the memory-transfer flush it runs before anything
//! else (`command.c:24094` → `memory.c:322-553`). That flush is O(k) and its
//! overlap scan O(k²), where k is the number of zero-fill clears queued since
//! the previous `ExecuteCommandLists`. **k is what this line measures**: how
//! many of the host buffers and heaps we made are allocations vkd3d must
//! clear, and the most clears one `ExecuteCommandLists` had to flush.
//!
//! What vkd3d does with what we make, from its own source (all of it
//! vkd3d-proton 3.2, `0959f0e49`):
//!
//! - A resource we make **committed**, or a heap we make whole, gets a memory
//!   allocation of its size (`vkd3d_allocate_heap_memory` → `memory.c:2301`,
//!   `resource.c:4486` for a buffer). Under `VKD3D_VA_BLOCK_SIZE` — 2 MiB,
//!   `vkd3d_private.h:332-333` — vkd3d suballocates it out of a 2 MiB chunk
//!   (`memory.c:2205`), and a suballocation is *never* one the driver zeroes:
//!   `implementation_can_zero_clear_alloc` is `… && !suballocate`
//!   (`memory.c:2234-2236`), so the allocation queues one `CLEAR_ALLOCATION`
//!   (`memory.c:2238-2241`).
//! - A **placed** resource has no allocation at all — it binds its heap's
//!   memory (`resource.c:4551`, no `vkd3d_allocate_memory` on that path) — so
//!   it queues nothing. A heap of ours is one allocation of 128 MiB and up
//!   (`crate::heaps`), over the block, so the driver zeroes it at allocation
//!   and vkd3d queues nothing for it either.
//! - An allocation at or over 2 MiB gets its own `vkAllocateMemory`, which
//!   RADV zeroes for us (`memory.c:2149-2158`), so no clear is queued.
//! - A clear is only *queued* when the memory is not host-visible:
//!   `vkd3d_memory_transfer_queue_fill_allocation` memsets when
//!   `allocation->cpu_address` is set (`memory.c:568-572`). Upload and
//!   read-back memory is therefore cleared on this thread, not in the flush —
//!   real work, but not k.
//!
//! So the figure that answers the stall is **queued clears**, and the rows say
//! what it was made of.
//!
//! What is counted, and from where. Everything the layer makes goes through
//! one of the account's doors (`crate::hostmem`), so they are the hooks:
//! [`committed`] from `hostmem::committed` (every committed buffer and
//! texture), [`heap`] from `hostmem::heap` (a heap one maker uses whole —
//! `crate::poolheap`, `crate::ownedslab`, the fed heap's own,
//! `Host::uav_buffer_in_heap`), [`heaps`] from `hostmem::heap_of_pieces` (a
//! heap of `crate::heaps`'s), and [`placed`] from `crate::heaps::buffer`. Every
//! production `ExecuteCommandLists` is `crate::cardcalls::execute`'s, so every
//! flush is a peak here.
//!
//! What is not counted, said plainly so the line cannot be read for more than
//! it holds: a texture placed in D3D12 Memory Allocator's heaps
//! (`crate::texheap`) — no allocation of its own, and its bytes are
//! `crate::texsend`'s "textures" row and `crate::cardmem`'s account; the
//! diagnostics build's and the ignored hardware tests' one-off resources
//! (`crate::capture`, `crate::passrec`, the `#[ignore]` tests of
//! `crate::residency` and `crate::indirect`); and anything made by a site that
//! does not name itself — which is why [`unknown`] exists, so a site that
//! cannot classify its creation counts it in the line's unclassified bucket
//! instead of guessing.
//!
//! Cost. With the switch off a call is one load of the card's switch
//! (`crate::cardzones::times` reads a `OnceLock`) and a return: no atomic
//! touched, no clock read, so this module is free in a release run that does
//! not ask for it. With it on a creation is two to four relaxed adds, and an
//! `ExecuteCommandLists` two swaps — the counters are plain atomics, never
//! allocations, so the instrument cannot be what a stall is made of.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{
    D3D12_CPU_PAGE_PROPERTY_WRITE_BACK, D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE,
    D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_CUSTOM, D3D12_HEAP_TYPE_GPU_UPLOAD,
    D3D12_HEAP_TYPE_READBACK, D3D12_HEAP_TYPE_UPLOAD,
};

/// What vkd3d suballocates: below this an allocation is cut from a 2 MiB
/// chunk (`vkd3d_private.h:332-333`, gate at `memory.c:2205`) and so must be
/// cleared by a command.
const SUBALLOCATED: u64 = 2 << 20;

/// This window's creations, by what vkd3d will do with each.
const COMMITTED: usize = 0;
const COMMITTED_BYTES: usize = 1;
const HEAPS: usize = 2;
const HEAP_BYTES: usize = 3;
const PLACED: usize = 4;
const PLACED_BYTES: usize = 5;
/// Allocations under [`SUBALLOCATED`], so cleared by a command.
const SUBALLOC: usize = 6;
const SUBALLOC_BYTES: usize = 7;
/// Of those, the ones not host-visible: one `CLEAR_ALLOCATION` each, the k of
/// the next flush.
const QUEUED: usize = 8;
const QUEUED_BYTES: usize = 9;
/// Of those, the ones host-visible: a memset on this thread (`memory.c:568`).
const MEMSET: usize = 10;
const MEMSET_BYTES: usize = 11;
/// Allocations of their own (at or over [`SUBALLOCATED`]): the driver zeroes
/// them at allocation, so no clear is queued.
const OWN: usize = 12;
const OWN_BYTES: usize = 13;
/// Creations no door here could classify.
const UNCLASSIFIED: usize = 14;
const UNCLASSIFIED_BYTES: usize = 15;
const COUNTS: usize = 16;

/// The window's figures; zeroed by [`line`].
static FRAME: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

/// Clears queued since the last `ExecuteCommandLists`: its count and bytes.
/// Taken and zeroed at each one ([`flushed`]), so a figure here is a k that a
/// submission is about to pay for.
static SINCE_ECL: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The heaviest flush of the window: its clears, their bytes, and the frame it
/// was at. Replaced only by a heavier one, so the line names the worst a window
/// met rather than the last.
static PEAK: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// What a creation is, from the side of the code that makes it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Way {
    /// A committed resource: an allocation of its own size, suballocated
    /// under [`SUBALLOCATED`].
    Committed,
    /// A heap one maker uses whole: an allocation of the heap's size, granted
    /// the same way.
    Heap,
}

/// Whether memory of a heap of `heap`'s properties is mapped for the CPU, so
/// vkd3d clears it with a memset instead of a command (`memory.c:568-572`).
/// The rule is the heap's type, not `crate::hostmem`'s card-or-PC one: a
/// GPU upload heap on a large BAR is the card's memory *and* host-visible.
fn host_visible(heap: &D3D12_HEAP_PROPERTIES) -> bool {
    match heap.Type {
        D3D12_HEAP_TYPE_UPLOAD | D3D12_HEAP_TYPE_READBACK | D3D12_HEAP_TYPE_GPU_UPLOAD => true,
        D3D12_HEAP_TYPE_CUSTOM => {
            matches!(
                heap.CPUPageProperty,
                D3D12_CPU_PAGE_PROPERTY_WRITE_BACK | D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE
            )
        }
        _ => false,
    }
}

/// Whether the figures are kept and the line prints: the card's own switch
/// (`LARP_CARD_TIMES`), as `crate::texsend` and `crate::cardcalls` take it. A
/// test build may force it either way ([`set_on_for_test`]), so a test counts
/// its own figures and nobody else's.
fn on() -> bool {
    #[cfg(test)]
    match ON_TEST.load(Relaxed) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    crate::cardzones::times()
}

/// 0: the environment's, 1: on, 2: off (tests only).
#[cfg(test)]
static ON_TEST: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
fn set_on_for_test(on: Option<bool>) {
    ON_TEST.store(
        match on {
            Some(true) => 1,
            Some(false) => 2,
            None => 0,
        },
        Relaxed,
    );
}

/// A clean slate for a test of the module's globals — the window, the clears
/// pending and the peak emptied, and the switch back to the environment's.
/// They outlive a test, so a test that does not do this sees the last one's.
#[cfg(test)]
fn reset_for_test() {
    for slot in FRAME.each_ref() {
        slot.store(0, Relaxed);
    }
    for slot in SINCE_ECL.each_ref() {
        slot.store(0, Relaxed);
    }
    for slot in PEAK.each_ref() {
        slot.store(0, Relaxed);
    }
    ON_TEST.store(0, Relaxed);
}

fn add(slot: usize, n: u64) {
    FRAME[slot].fetch_add(n, Relaxed);
}

/// This window's figures, taken whole: the counters and the heaviest flush,
/// which [`line`] empties for the next window.
pub(crate) struct Figures {
    counts: [u64; COUNTS],
    /// The window's heaviest flush: clears, bytes, frame.
    peak: [u64; 3],
}

/// A creation of `bytes` that takes an allocation of its own, `way`: counted
/// by whether vkd3d will suballocate it, and — if it will — by whether the
/// clear lands in the flush or in a memset here.
fn allocation(way: Way, bytes: u64, visible: bool) {
    match way {
        Way::Committed => {
            add(COMMITTED, 1);
            add(COMMITTED_BYTES, bytes);
        }
        Way::Heap => {
            add(HEAPS, 1);
            add(HEAP_BYTES, bytes);
        }
    }
    if bytes < SUBALLOCATED {
        add(SUBALLOC, 1);
        add(SUBALLOC_BYTES, bytes);
        if visible {
            add(MEMSET, 1);
            add(MEMSET_BYTES, bytes);
        } else {
            add(QUEUED, 1);
            add(QUEUED_BYTES, bytes);
            SINCE_ECL[0].fetch_add(1, Relaxed);
            SINCE_ECL[1].fetch_add(bytes, Relaxed);
        }
    } else {
        add(OWN, 1);
        add(OWN_BYTES, bytes);
    }
}

/// A committed resource of `bytes` bytes was made in a heap of `heap`'s
/// properties (`crate::hostmem::committed`).
pub(crate) fn committed(bytes: u64, heap: &D3D12_HEAP_PROPERTIES) {
    if !on() {
        return;
    }
    allocation(Way::Committed, bytes, host_visible(heap));
}

/// A heap of `bytes` bytes was made for one maker (`crate::hostmem::heap`):
/// an allocation of the heap's size, granted as [`committed`]'s is.
pub(crate) fn heap(bytes: u64, heap: &D3D12_HEAP_PROPERTIES) {
    if !on() {
        return;
    }
    allocation(Way::Heap, bytes, host_visible(heap));
}

/// A heap of `bytes` bytes of `crate::heaps`' was made (`crate::hostmem`'s
/// `heap_of_pieces`). The door knows the heap's size and not its properties,
/// so a heap under the block — none is today; that module's heaps are 128 MiB
/// and its zeroed ones 4 to 64 MiB (`LARP_ZEROED_HEAP_MB`, 16 by default) —
/// is counted in the unclassified bucket rather than guessed at.
/// One over the block is an allocation of its own: the driver zeroes it and
/// vkd3d queues no clear.
pub(crate) fn heaps(bytes: u64) {
    if !on() {
        return;
    }
    if bytes < SUBALLOCATED {
        return unknown(bytes);
    }
    add(HEAPS, 1);
    add(HEAP_BYTES, bytes);
    add(OWN, 1);
    add(OWN_BYTES, bytes);
}

/// A buffer of `bytes` bytes was placed in a heap that stays
/// (`crate::heaps::buffer`): it takes no allocation of its own, so vkd3d
/// queues nothing for it.
pub(crate) fn placed(bytes: u64) {
    if !on() {
        return;
    }
    add(PLACED, 1);
    add(PLACED_BYTES, bytes);
}

/// A creation this module cannot classify, `bytes` bytes of it: counted in the
/// unclassified bucket, which the line prints, rather than guessed at. No site
/// needs it today; it is here so that a site which cannot tell a committed
/// resource from a placed one says so and is read as a gap.
pub(crate) fn unknown(bytes: u64) {
    if !on() {
        return;
    }
    add(UNCLASSIFIED, 1);
    add(UNCLASSIFIED_BYTES, bytes);
}

/// An `ExecuteCommandLists` is about to run (`crate::cardcalls::execute`): the
/// clears queued since the last one are the k its flush pays for
/// (`command.c:24094`), taken before the call so the window is what it flushes
/// and not what raced it.
///
/// Two submissions at once can swap between them (the count taken by one, the
/// bytes by the other); every clear is counted in exactly one flush, which is
/// what the peak is for, and none is lost.
pub(crate) fn flushed() {
    if !on() {
        return;
    }
    let count = SINCE_ECL[0].swap(0, Relaxed);
    let bytes = SINCE_ECL[1].swap(0, Relaxed);
    if count > PEAK[0].load(Relaxed) {
        PEAK[0].store(count, Relaxed);
        PEAK[1].store(bytes, Relaxed);
        PEAK[2].store(crate::frame::current(), Relaxed);
    }
}

/// The window's figures, emptied for the next line: each counter swapped, so
/// an add lands wholly in one window or wholly in the next.
fn take_window() -> Figures {
    Figures {
        counts: std::array::from_fn(|i| FRAME[i].swap(0, Relaxed)),
        peak: [0, 1, 2].map(|i| PEAK[i].swap(0, Relaxed)),
    }
}

/// With `LARP_CARD_TIMES`, beside the host calls it costs: the memory we gave
/// vkd3d to clear over this second, per frame, and the heaviest flush in it.
/// Nothing prints when nothing was made.
pub(crate) fn line(frames: f64) {
    if !on() {
        return;
    }
    let text = text(frames, crate::frame::current(), &take_window());
    if !text.is_empty() {
        tracing::info!("{text}");
    }
}

/// The line [`line`] prints, or nothing when nothing was made. Pure, so the
/// figures can be read without a run.
///
/// It answers three questions in one line: how many host objects we made a
/// frame and their megabytes, how many of the allocations behind them are
/// suballocations vkd3d must clear, and — the figure the dig's candidate turns
/// on — the most clears one `ExecuteCommandLists` flushed, with the frame it
/// was at. The middle group's rows add up to the allocations: suballocated
/// (queued plus memset) and their own.
pub(crate) fn text(frames: f64, frame: u64, figures: &Figures) -> String {
    let counts = &figures.counts;
    if counts.iter().all(|&n| n == 0) {
        return String::new();
    }
    let per = |slot: usize| counts[slot] as f64 / frames;
    let mb = |slot: usize| counts[slot] as f64 / 1e6 / frames;
    let made = counts[COMMITTED] + counts[HEAPS] + counts[PLACED] + counts[UNCLASSIFIED];
    let made_bytes = counts[COMMITTED_BYTES]
        + counts[HEAP_BYTES]
        + counts[PLACED_BYTES]
        + counts[UNCLASSIFIED_BYTES];
    let allocations = counts[COMMITTED] + counts[HEAPS];
    let [peak, peak_bytes, peak_frame] = figures.peak;
    format!(
        "the memory we gave vkd3d to clear (LARP_CARD_TIMES), per frame over {frames:.0} frames, to frame {frame}: {:.1} made \
         ({:.2} MB): {:.1} committed ({:.2} MB), {:.1} heaps ({:.2} MB), {:.1} placed in heaps that stay ({:.2} MB, no \
         allocation of their own); of the {:.1} with an allocation, {:.1} are under {} MiB and suballocated, so vkd3d must \
         clear each — {:.1} queued as a clear of {:.2} MB at the next ExecuteCommandLists (device-local), {:.1} cleared by a \
         memset here ({:.2} MB, host-visible) — and {:.1} are allocations of their own ({:.2} MB; the driver zeroes them at \
         allocation, no clear); the most one ExecuteCommandLists flushed: {peak} clears of {:.2} MB, at frame {peak_frame}; \
         {:.1} unclassified ({:.2} MB)",
        made as f64 / frames,
        made_bytes as f64 / frames / 1e6,
        per(COMMITTED),
        mb(COMMITTED_BYTES),
        per(HEAPS),
        mb(HEAP_BYTES),
        per(PLACED),
        mb(PLACED_BYTES),
        allocations as f64 / frames,
        per(SUBALLOC),
        SUBALLOCATED >> 20,
        per(QUEUED),
        mb(QUEUED_BYTES),
        per(MEMSET),
        mb(MEMSET_BYTES),
        per(OWN),
        mb(OWN_BYTES),
        peak_bytes as f64 / 1e6,
        per(UNCLASSIFIED),
        mb(UNCLASSIFIED_BYTES)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_HEAP_TYPE_DEFAULT, D3D12_MEMORY_POOL_L0, D3D12_MEMORY_POOL_L1,
    };

    /// A window built directly: its counters and its heaviest flush.
    fn held(counts: [u64; COUNTS], peak: [u64; 3]) -> Figures {
        Figures { counts, peak }
    }

    fn upload() -> D3D12_HEAP_PROPERTIES {
        D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_UPLOAD,
            ..Default::default()
        }
    }

    fn card() -> D3D12_HEAP_PROPERTIES {
        D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        }
    }

    /// The line answers the three questions the flush raises: what we made a
    /// frame, how much of it is suballocated and so cleared, and how heavy the
    /// heaviest flush of the window was, with the frame it was at. A reader
    /// must be able to tell a run where the clears are thousands from one where
    /// they are three without opening anything else.
    #[test]
    fn the_line_names_the_creations_the_suballocations_and_the_heaviest_flush() {
        let mut counts = [0u64; COUNTS];
        counts[COMMITTED] = 120;
        counts[COMMITTED_BYTES] = 7_680_000;
        counts[HEAPS] = 2;
        counts[HEAP_BYTES] = 256 << 20;
        counts[PLACED] = 600;
        counts[PLACED_BYTES] = 300 << 20;
        counts[SUBALLOC] = 118;
        counts[SUBALLOC_BYTES] = 6_100_000;
        counts[QUEUED] = 100;
        counts[QUEUED_BYTES] = 5_000_000;
        counts[MEMSET] = 18;
        counts[MEMSET_BYTES] = 1_100_000;
        counts[OWN] = 4;
        counts[OWN_BYTES] = 256 << 20;
        let text = text(60.0, 4887, &held(counts, [4_500, 29 << 20, 4860]));

        assert!(
            text.contains("(LARP_CARD_TIMES)"),
            "the line says the switch it needs: {text}"
        );
        assert!(
            text.contains("per frame over 60 frames, to frame 4887"),
            "{text}"
        );
        // 722 made: 7.68 MB + 256 MB + 300 MB over 60 frames.
        assert!(text.contains("12.0 made (9.84 MB)"), "{text}");
        assert!(text.contains("2.0 committed (0.13 MB)"), "{text}");
        assert!(text.contains("0.0 heaps (4.47 MB)"), "{text}");
        assert!(
            text.contains("10.0 placed in heaps that stay (5.24 MB, no allocation of their own)"),
            "{text}"
        );
        // 122 have an allocation (120 committed and 2 heaps); 118 of them
        // suballocated, 100 of those queued as clears.
        assert!(text.contains("of the 2.0 with an allocation"), "{text}");
        assert!(
            text.contains("2.0 are under 2 MiB and suballocated"),
            "{text}"
        );
        assert!(
            text.contains("1.7 queued as a clear of 0.08 MB at the next ExecuteCommandLists"),
            "{text}"
        );
        assert!(
            text.contains("0.3 cleared by a memset here (0.02 MB, host-visible)"),
            "{text}"
        );
        assert!(
            text.contains("0.1 are allocations of their own (4.47 MB"),
            "{text}"
        );
        // The figure the dig's candidate is read against.
        assert!(
            text.contains(
                "the most one ExecuteCommandLists flushed: 4500 clears of 30.41 MB, at frame 4860"
            ),
            "{text}"
        );
        assert!(text.contains("0.0 unclassified (0.00 MB)"), "{text}");
    }

    /// A window in which nothing was made has no line: an empty figure is not
    /// a finding, and the frame line already carries enough.
    #[test]
    fn nothing_made_is_no_line() {
        assert_eq!(text(60.0, 1, &held([0; COUNTS], [0; 3])), "");
    }

    /// The classification, which is the whole point: a device-local allocation
    /// under 2 MiB is one `CLEAR_ALLOCATION` in the next flush; the same
    /// allocation host-visible is a memset here and no clear; one at or over
    /// 2 MiB is the driver's to zero and no clear either. A placed buffer has
    /// no allocation at all.
    #[test]
    fn a_suballocation_is_queued_only_when_the_driver_cannot_zero_it() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        committed(64 << 10, &card());
        committed(64 << 10, &upload());
        committed(4 << 20, &card());
        heap(128 << 20, &card());
        placed(64 << 10);
        let w = take_window();
        assert_eq!(w.counts[COMMITTED], 3, "{:?}", w.counts);
        assert_eq!(w.counts[HEAPS], 1, "{:?}", w.counts);
        assert_eq!(w.counts[PLACED], 1, "{:?}", w.counts);
        // Two suballocations (the two 64 KiB ones), one of them the card's.
        assert_eq!(w.counts[SUBALLOC], 2, "{:?}", w.counts);
        assert_eq!(w.counts[QUEUED], 1, "{:?}", w.counts);
        assert_eq!(w.counts[QUEUED_BYTES], 64 << 10, "{:?}", w.counts);
        assert_eq!(
            w.counts[MEMSET], 1,
            "upload memory is cleared by a memset: {:?}",
            w.counts
        );
        // The 4 MiB buffer and the 128 MiB heap: allocations of their own.
        assert_eq!(w.counts[OWN], 2, "{:?}", w.counts);
        assert_eq!(
            w.counts[OWN_BYTES],
            (4 << 20) + (128 << 20),
            "{:?}",
            w.counts
        );
        assert_eq!(w.counts[UNCLASSIFIED], 0, "{:?}", w.counts);
    }

    /// GPU upload memory is the card's and host-visible at once: `crate::hostmem`
    /// puts it on the card, and vkd3d memsets it. Read by place alone, it would
    /// be counted as a queued clear that never happens.
    #[test]
    fn a_gpu_upload_heap_is_host_visible_though_it_lies_on_the_card() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let gpu_upload = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_GPU_UPLOAD,
            ..Default::default()
        };
        assert_eq!(
            crate::hostmem::place_of(&gpu_upload),
            crate::hostmem::Place::Card
        );
        committed(1 << 20, &gpu_upload);
        let w = take_window();
        assert_eq!(w.counts[MEMSET], 1, "{:?}", w.counts);
        assert_eq!(
            w.counts[QUEUED], 0,
            "a clear queued for memory vkd3d memsets is a figure that never happens: {:?}",
            w.counts
        );
    }

    /// A write-back or write-combined custom heap is the CPU's memory and
    /// mapped, as upload is; an L1 custom heap is the card's alone and is not.
    #[test]
    fn a_custom_heap_is_host_visible_only_where_it_is_mapped() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let custom = |page, pool| D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: page,
            MemoryPoolPreference: pool,
            ..Default::default()
        };
        for heap in [
            custom(D3D12_CPU_PAGE_PROPERTY_WRITE_BACK, D3D12_MEMORY_POOL_L0),
            custom(D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE, D3D12_MEMORY_POOL_L0),
        ] {
            committed(1 << 20, &heap);
        }
        committed(1 << 20, &custom(Default::default(), D3D12_MEMORY_POOL_L1));
        let w = take_window();
        assert_eq!(
            w.counts[MEMSET], 2,
            "the two mapped heaps are memsets: {:?}",
            w.counts
        );
        assert_eq!(
            w.counts[QUEUED], 1,
            "the L1 heap is the card's alone: {:?}",
            w.counts
        );
    }

    /// The peak is the heaviest flush of the window, not the last: a window
    /// that met one 4,500-clear flush and a thousand small ones reads 4,500.
    #[test]
    fn the_peak_keeps_the_heaviest_flush_and_its_frame() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        for _ in 0..3 {
            committed(64 << 10, &card());
        }
        flushed();
        // A heavier one later in the window replaces it.
        for _ in 0..7 {
            committed(64 << 10, &card());
        }
        flushed();
        // A lighter one after it does not.
        for _ in 0..2 {
            committed(64 << 10, &card());
        }
        flushed();
        let w = take_window();
        assert_eq!(
            w.peak[0], 7,
            "the heaviest flush, not the last: {:?}",
            w.peak
        );
        assert_eq!(
            w.peak[1],
            7 * (64 << 10),
            "with its own bytes: {:?}",
            w.peak
        );
    }

    /// A flush with nothing queued is not a peak of zero: a quiet second must
    /// not print "the most one ExecuteCommandLists flushed: 0".
    #[test]
    fn a_flush_with_nothing_queued_is_not_a_peak() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        flushed();
        let w = take_window();
        assert_eq!(w.peak[0], 0, "{:?}", w.peak);
    }

    /// Every clear is counted in exactly one flush, and a window's peak does
    /// not survive the line that printed it.
    #[test]
    fn the_clears_pending_are_taken_once_and_the_peak_emptied_by_the_line() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        for _ in 0..5 {
            committed(64 << 10, &card());
        }
        flushed();
        assert_eq!(SINCE_ECL[0].load(Relaxed), 0, "the flush took them");
        assert_eq!(SINCE_ECL[1].load(Relaxed), 0);
        let w = take_window();
        assert_eq!(w.peak[0], 5);
        assert_eq!(
            take_window().peak,
            [0; 3],
            "the next window starts with no peak"
        );
        flushed();
        let w = take_window();
        assert_eq!(w.peak[0], 0, "no clear was queued since: {:?}", w.peak);
    }

    /// A creation this module cannot classify is counted in the unclassified
    /// bucket, and the line prints it: a gap says so rather than reading as
    /// nothing made.
    #[test]
    fn a_creation_that_cannot_be_classified_is_printed_as_such() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        unknown(3_000_000);
        let w = take_window();
        assert_eq!(w.counts[UNCLASSIFIED], 1, "{:?}", w.counts);
        assert_eq!(
            w.counts[SUBALLOC], 0,
            "an unclassified creation is not guessed into a bucket: {:?}",
            w.counts
        );
        let text = text(1.0, 7, &w);
        assert!(text.contains("1.0 unclassified (3.00 MB)"), "{text}");
        assert!(
            text.contains("1.0 made (3.00 MB)"),
            "it is among what we made: {text}"
        );
    }

    /// The plan a heap of `crate::heaps`' is granted under is its size and not
    /// its place: 128 MiB is over the block, so it takes an allocation of its
    /// own and is never cleared. A heap of pieces under the block is not
    /// guessed at — that door does not know the heap's type.
    #[test]
    fn a_heap_of_pieces_is_an_allocation_of_its_own_and_a_small_one_is_not_guessed() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        heaps(128 << 20);
        let w = take_window();
        assert_eq!(w.counts[HEAPS], 1, "{:?}", w.counts);
        assert_eq!(w.counts[OWN], 1, "{:?}", w.counts);
        assert_eq!(w.counts[QUEUED], 0, "{:?}", w.counts);
        heaps(64 << 10);
        let w = take_window();
        assert_eq!(
            w.counts[HEAPS], 0,
            "a small heap of pieces is not counted as a heap: {:?}",
            w.counts
        );
        assert_eq!(
            w.counts[UNCLASSIFIED], 1,
            "it is a gap, said as one: {:?}",
            w.counts
        );
    }

    /// The switch: off, a creation of every kind adds nothing and no line
    /// prints; on, the same calls are on the window's figures — the instrument
    /// costs a release run that does not ask for it nothing.
    #[test]
    fn nothing_is_counted_while_the_switch_is_off() {
        let _clean = Clean::take();
        set_on_for_test(Some(false));
        assert!(
            !on(),
            "the test override is off; a latch here would make the phase below a lie"
        );
        committed(64 << 10, &card());
        heap(128 << 20, &card());
        heaps(128 << 20);
        placed(64 << 10);
        unknown(1 << 20);
        flushed();
        assert_eq!(
            take_window().counts,
            [0; COUNTS],
            "no add lands with the switch off"
        );
        assert_eq!(SINCE_ECL[0].load(Relaxed), 0, "and nothing is queued");

        set_on_for_test(Some(true));
        assert!(on(), "the test override is on");
        committed(64 << 10, &card());
        let w = take_window();
        assert_eq!(
            w.counts[COMMITTED], 1,
            "the same creation is counted with the switch on: {:?}",
            w.counts
        );
        assert_eq!(w.counts[QUEUED], 1, "{:?}", w.counts);
    }

    /// The module's globals, clean for one test and clean again after it —
    /// panics included — so no test's figures depend on the order the harness
    /// ran them in. One test at a time on them.
    struct Clean(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

    impl Clean {
        fn take() -> Clean {
            static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            reset_for_test();
            Clean(one)
        }
    }

    impl Drop for Clean {
        fn drop(&mut self) {
            reset_for_test();
        }
    }
}
