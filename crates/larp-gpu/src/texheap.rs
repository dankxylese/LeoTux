//! Host textures for the textures the title places, cut from heaps that
//! stay.
//!
//! A committed texture is an allocation of the graphics kernel's on
//! Microsoft's runtime, and the title places textures by the thousand a
//! second while it streams: a capture of a drive had 171,774 of them in
//! 150 s at 0.31 ms each on the title's render thread, 72% of the time of
//! its long frames. A texture placed in a heap that
//! is there already asks the kernel for nothing.
//!
//! The heaps and their pieces are D3D12 Memory Allocator's (`d3d12ma/`,
//! built by `build.rs`), behind the functions here: heaps of [`BLOCK`]
//! bytes in two pools of the layer's, by what they may hold
//! (`d3d12ma/shim.cpp` has why the pools are the layer's and their heaps of
//! one size), and a piece taken back when the host destroys the texture
//! placed in it (the piece is the texture's private data).
//!
//! Whether a heap may be made for a texture is the budget's word
//! (`crate::cardmem::may_grow`): while the card's use with one more heap is
//! at or under the target, it may; from there a texture takes free space of
//! the heaps there are, which `crate::mips` holds free by dropping kept
//! textures. A texture that finds no room there has a heap made all the
//! same, counted: it is one the title shows. A texture larger than a heap
//! has a heap of its own, counted.
//!
//! A texture that takes 128 KiB or less at the default 64 KiB is placed
//! on 4 KiB instead where the host allows it and it then takes less
//! (`d3d12ma/shim.cpp` `on_4k`): the title streams tens of thousands of
//! textures smaller than 64 KiB, and at the default each takes that. They
//! have heaps of their own, so that their coming and going leaves the
//! larger textures' heaps whole spaces.
//! Counted with the budget's line (`crate::cardmem`).
//!
//! The layer lets a texture go only once the submissions that name
//! it have finished, so a piece is not taken again while the card may use
//! it. A piece holds what the texture before it held: the levels a
//! placement shows are uploaded before they are read
//! (`crate::texevents`).

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::{D3D12_RESOURCE_DESC, D3D12_RESOURCE_STATES, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4};
use windows::core::{HRESULT, Interface};

unsafe extern "C" {
    fn larp_d3d12ma_create(device: *mut c_void, adapter: *mut c_void, block: u64, heaps: *mut *mut c_void) -> HRESULT;
    fn larp_d3d12ma_texture(
        heaps: *mut c_void,
        device: *mut c_void,
        desc: *const D3D12_RESOURCE_DESC,
        state: i32,
        grow: i32,
        texture: *mut *mut c_void,
        bytes: *mut u64,
        how: *mut u32,
        saved: *mut u64,
    ) -> HRESULT;
    fn larp_d3d12ma_bytes(heaps: *mut c_void, all: *mut u64, taken: *mut u64);
    fn larp_d3d12ma_blocks(heaps: *mut c_void, count: *mut u64, bytes: *mut u64);
}

/// The size of a heap of the pools': textures of up to this are cut from
/// such heaps (the allocator's own default size for its heaps).
pub(crate) const BLOCK: u64 = 64 << 20;

/// The allocator and its pools (the shim's `Heaps`), kept for the run.
struct Allocator(*mut c_void);
// SAFETY: D3D12 Memory Allocator's allocator is made for use from any
// thread (its own locks).
unsafe impl Send for Allocator {}
// SAFETY: as above.
unsafe impl Sync for Allocator {}

static ALLOCATOR: OnceLock<Option<Allocator>> = OnceLock::new();

fn allocator(host: &crate::host::Host) -> Option<&'static Allocator> {
    ALLOCATOR
        .get_or_init(|| {
            // SAFETY: plain queries and object creation; the allocator
            // holds the device and the adapter it is given.
            let made = unsafe {
                (|| -> windows::core::Result<Allocator> {
                    let adapter: IDXGIAdapter = CreateDXGIFactory2::<IDXGIFactory4>(DXGI_CREATE_FACTORY_FLAGS(0))?
                        .EnumAdapterByLuid(host.device.GetAdapterLuid())?;
                    let mut allocator = std::ptr::null_mut();
                    larp_d3d12ma_create(host.device.as_raw(), adapter.as_raw(), BLOCK, &mut allocator).ok()?;
                    Ok(Allocator(allocator))
                })()
            };
            match made {
                Ok(allocator) => {
                    tracing::info!(
                        "placed textures: host textures cut from D3D12 Memory Allocator's heaps of {} MB in the \
                         layer's pools, a heap made while the card's budget allows",
                        BLOCK >> 20
                    );
                    Some(allocator)
                }
                Err(e) => {
                    tracing::error!(error = %e, "placed textures: no allocator for their host textures: none is made");
                    None
                }
            }
        })
        .as_ref()
}

/// A host texture of `desc` (the host's layout) in `state`, placed in a
/// piece of a heap of the allocator's (module comment: whether one may be
/// made for it). `None`, said once, if the allocator or the host refuses
/// it.
#[track_caller]
pub(crate) fn texture(
    host: &crate::host::Host,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> Option<ID3D12Resource> {
    let allocator = allocator(host)?;
    let mut texture = std::ptr::null_mut();
    let (mut bytes, mut how, mut saved) = (0u64, 0u32, 0u64);
    let grow = crate::cardmem::may_grow(BLOCK);
    // SAFETY: the allocator and the device are live; `desc` is a whole
    // description the caller holds; the out pointers are ours.
    let made = unsafe {
        larp_d3d12ma_texture(
            allocator.0,
            host.device.as_raw(),
            desc,
            state.0,
            grow.into(),
            &mut texture,
            &mut bytes,
            &mut how,
            &mut saved,
        )
    };
    if made.is_err() || texture.is_null() {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::error!(
                error = %windows::core::Error::from(made),
                bytes,
                "placed textures: a host texture could not be placed in a heap: none is made (said once)"
            );
        });
        return None;
    }
    match how & 3 {
        1 => crate::cardmem::add(crate::cardmem::PAST_TARGET, 1),
        2 => crate::cardmem::add(crate::cardmem::OWN_HEAP, 1),
        _ => {}
    }
    crate::cardmem::add(crate::cardmem::PLACED, 1);
    if how & 4 != 0 {
        crate::cardmem::add(crate::cardmem::PLACED_SMALL, 1);
        crate::cardmem::add(crate::cardmem::PLACED_SMALL_SAVED, saved);
    }
    crate::made::at("texture placed in a heap", bytes);
    // SAFETY: a reference the call gave us.
    Some(unsafe { ID3D12Resource::from_raw(texture) })
}

/// The bytes of the heaps on the card and, of them, those in pieces taken
/// (the allocator's own counts); `None` before the first texture. A piece
/// given back is free space of its heap, for the next texture: the heap
/// itself goes back to the system only when it is empty, so letting
/// textures go lowers the second figure and, as a rule, not the card's
/// memory in use.
pub(crate) fn bytes() -> Option<[u64; 2]> {
    let allocator = ALLOCATOR.get()?.as_ref()?;
    let (mut heaps, mut taken) = (0u64, 0u64);
    // SAFETY: the allocator is live for the run; the out pointers are ours.
    unsafe { larp_d3d12ma_bytes(allocator.0, &mut heaps, &mut taken) };
    Some([heaps, taken])
}

/// The pools' heaps, their count and bytes, and the bytes of all the
/// allocator's heaps (the rest are heaps of one texture); `None` before
/// the first texture. A pass over the heaps: for a line, not a frame.
pub(crate) fn blocks() -> Option<[u64; 3]> {
    let allocator = ALLOCATOR.get()?.as_ref()?;
    let (mut count, mut pooled, mut all, mut taken) = (0u64, 0u64, 0u64, 0u64);
    // SAFETY: the allocator is live for the run; the out pointers are ours.
    unsafe {
        larp_d3d12ma_blocks(allocator.0, &mut count, &mut pooled);
        larp_d3d12ma_bytes(allocator.0, &mut all, &mut taken);
    }
    Some([count, pooled, all])
}

/// The allocator's search, for the tests: a heap on one of its virtual blocks
/// (`d3d12ma/test_shim.cpp`), which carries the same metadata a heap of a device's does and needs
/// neither a device nor memory. A virtual block is not a heap: `IsVirtual()` is true here and false
/// for every heap a texture is placed in, which halves the first size class's step (8 bytes against
/// 64) and gives it 32 lists against 4 — so the index arithmetic of that branch is argued in
/// `D3D12MemAlloc.cpp`'s note and in the lane record, not tested. The crate's `test-shim` feature
/// compiles those helpers and its own dev-dependency turns it on for the tests alone; no build of
/// the layer holds either.
#[cfg(all(test, feature = "test-shim"))]
mod testheap {
    use std::ffi::c_void;

    unsafe extern "C" {
        /// A heap of `pieces` pieces of `piece` bytes, every other one free.
        fn larp_d3d12ma_test_heap(pieces: u32, piece: u64) -> *mut c_void;
        /// `rounds` requests for `bytes` on `align`, each given back: how many were refused.
        fn larp_d3d12ma_test_ask(heap: *mut c_void, bytes: u64, align: u64, rounds: u32) -> u32;
        /// A heap of the pieces `sizes`, in that order, those with their bit set in `holes` free.
        fn larp_d3d12ma_test_heap_of(sizes: *const u64, count: u32, holes: u32) -> *mut c_void;
        /// Where one request for `bytes` on `align`, by the allocator's strategy `flags`, was
        /// placed; `u64::MAX` where the heap refused it.
        fn larp_d3d12ma_test_place(heap: *mut c_void, bytes: u64, align: u64, flags: u32) -> u64;
        /// The heap's pieces, and the block itself.
        fn larp_d3d12ma_test_heap_free(heap: *mut c_void);
    }

    /// A heap of `pieces` pieces of `piece` bytes with every other one free: half of it free, and no
    /// free range larger than one piece.
    pub(super) fn fragmented(pieces: u32, piece: u64) -> *mut c_void {
        // SAFETY: a function of the shim's that makes a block and its pieces; no device is used.
        let heap = unsafe { larp_d3d12ma_test_heap(pieces, piece) };
        assert!(!heap.is_null(), "the allocator made no virtual block for the test's heap");
        heap
    }

    /// A heap of the pieces `sizes`, in that order, those with a bit set in `holes` given back: free
    /// ranges of chosen sizes at chosen offsets, and no free end.
    pub(super) fn of(sizes: &[u64], holes: u32) -> *mut c_void {
        // SAFETY: the shim reads the sizes before it returns; the block is the shim's to free.
        let heap = unsafe { larp_d3d12ma_test_heap_of(sizes.as_ptr(), sizes.len() as u32, holes) };
        assert!(!heap.is_null(), "the allocator made no virtual block for the test's heap");
        heap
    }

    /// How many of `rounds` requests for `bytes` on `align` the heap refuses; each piece taken is
    /// given back, so the heap is as it was between them.
    pub(super) fn refused(heap: *mut c_void, bytes: u64, align: u64, rounds: u32) -> u32 {
        // SAFETY: `heap` is live until `freed`, and the requests are made one at a time.
        unsafe { larp_d3d12ma_test_ask(heap, bytes, align, rounds) }
    }

    /// The offset one request for `bytes` on `align`, by the allocator's strategy `flags`, is placed
    /// at, the piece given back; `u64::MAX` where the heap refuses it.
    pub(super) fn place(heap: *mut c_void, bytes: u64, align: u64, flags: u32) -> u64 {
        // SAFETY: `heap` is live until `freed`.
        unsafe { larp_d3d12ma_test_place(heap, bytes, align, flags) }
    }

    /// The heap's pieces, and the block itself.
    pub(super) fn freed(heap: *mut c_void) {
        // SAFETY: made by this module, and freed once.
        unsafe { larp_d3d12ma_test_heap_free(heap) }
    }
}

#[cfg(test)]
mod search_tests {
    //! The allocator's own search of one heap (`BlockMetadata_TLSF::CreateAllocationRequest`), on
    //! heaps of virtual blocks: no device is used, and no texture is placed. Upstream's three tests
    //! for the change (VulkanMemoryAllocator `59734bb`, its issue #343), kept in their shape.
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    use super::testheap;

    /// `ALLOCATION_FLAG_STRATEGY_MIN_MEMORY` and `_MIN_TIME`.
    const MIN_MEMORY: u32 = 0x0001_0000;
    const MIN_TIME: u32 = 0x0002_0000;

    /// The piece a [`Fragmented`]'s heap is cut into.
    const PIECE: u64 = 64 << 10;

    /// A heap of `pieces` pieces of [`PIECE`] with every other one free: half of it free, and no
    /// free range larger than one piece — a heap a long session leaves a pool's.
    struct Fragmented(*mut c_void);

    impl Fragmented {
        fn new(pieces: u32) -> Self {
            Self(testheap::fragmented(pieces, PIECE))
        }

        /// How many of `rounds` requests for `bytes` the heap refuses (each piece taken is given
        /// back, so the heap is as it was between them).
        fn refused(&self, bytes: u64, rounds: u32) -> u32 {
            testheap::refused(self.0, bytes, PIECE, rounds)
        }

        /// What one refusal of two pieces' bytes takes: the least of several timed runs.
        fn refusal(&self, rounds: u32) -> Duration {
            let run = || {
                let from = Instant::now();
                assert_eq!(self.refused(2 * PIECE, rounds), rounds);
                from.elapsed() / rounds
            };
            (0..7).map(|_| run()).min().unwrap()
        }
    }

    impl Drop for Fragmented {
        fn drop(&mut self) {
            testheap::freed(self.0);
        }
    }

    #[test]
    fn a_fragmented_heap_places_what_fits_and_refuses_what_does_not() {
        let heap = Fragmented::new(1024);
        assert_eq!(heap.refused(PIECE / 4, 64), 0);
        assert_eq!(heap.refused(PIECE, 64), 0);
        assert_eq!(heap.refused(PIECE + 1, 64), 64);
        assert_eq!(heap.refused(2 * PIECE, 64), 64);
        assert_eq!(heap.refused(PIECE, 64), 0, "a refusal leaves the heap as it was");
    }

    /// The search still goes on to the lists of larger pieces when the first one it finds does not
    /// fit: a 96 KiB hole at 64 KiB cannot hold 64 KiB on 256 KiB, the 128 KiB hole at 256 KiB can,
    /// and it is in a later list.
    #[test]
    fn a_piece_in_a_later_list_is_found_when_the_first_fails_alignment() {
        const K: u64 = 1 << 10;
        let sizes = [64 * K, 96 * K, 96 * K, 128 * K, 128 * K];
        let heap = Fragmented(testheap::of(&sizes, 0b01010));
        let place = |bytes, align, flags| testheap::place(heap.0, bytes, align, flags);
        assert_eq!(place(96 * K, 1, MIN_MEMORY), 64 * K, "the first hole is where the test means it to be");
        assert_eq!(place(128 * K, 1, MIN_MEMORY), 256 * K, "and the second");
        for (flags, name) in [(0, "default"), (MIN_TIME, "MIN_TIME"), (MIN_MEMORY, "MIN_MEMORY")] {
            assert_eq!(place(64 * K, 256 * K, flags), 256 * K, "{name}");
        }
        assert_eq!(place(64 * K, 512 * K, 0), u64::MAX, "no hole starts on 512 KiB");
    }

    /// A hole one list above the best fit is still reached when the best-fit list's blocks are too
    /// small: 64 KiB at 0 cannot hold 65 KiB, the 66 KiB hole later in the heap can, and it sits in
    /// the list just above the one the search walks and refuses. The two holes are kept apart by an
    /// allocated piece between them: adjacent freed pieces coalesce into one block, so a mask that
    /// freed both would leave a single 130 KiB hole at 0 and a 65 KiB request would correctly land
    /// there (measured — this test failed that way on its first form).
    #[test]
    fn a_hole_one_list_above_the_best_fit_is_still_placed() {
        const K: u64 = 1 << 10;
        // 64 KiB at 0, 8 KiB at 64 KiB (left allocated), 66 KiB at 72 KiB.
        let heap = Fragmented(testheap::of(&[64 * K, 8 * K, 66 * K], 0b101));
        let place = |bytes, flags| testheap::place(heap.0, bytes, 1, flags);
        assert_eq!(place(64 * K, MIN_MEMORY), 0, "the exact fit is the one taken");
        for (flags, name) in [(0, "default"), (MIN_TIME, "MIN_TIME"), (MIN_MEMORY, "MIN_MEMORY")] {
            assert_eq!(place(65 * K, flags), 72 * K, "one list up, {name}");
        }
        assert_eq!(place(66 * K, MIN_MEMORY), 72 * K, "the whole of it");
        assert_eq!(place(66 * K + 1, MIN_MEMORY), u64::MAX, "and not a byte more");
    }

    /// The search gives the same answers as the released file's, so only its cost can be told apart:
    /// it must not walk every free piece of a heap to refuse. The assertion is on the ratio of two
    /// times measured here, each the least of seven runs: about 1 once a heap says so from its
    /// lists, about 300 with the released initializers (upstream measured 113 us against 0.36 us).
    #[test]
    fn a_refusal_does_not_walk_the_free_pieces() {
        let few = Fragmented::new(16).refusal(20_000);
        let many = Fragmented::new(64 << 10).refusal(200);
        println!("a refusal by a heap of 8 free pieces {few:?}, of 32,768 free pieces {many:?}");
        assert!(many < few * 32, "8 free pieces {few:?}, 32,768 free pieces {many:?}");
    }
}
