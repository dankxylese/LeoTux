//! The console's audio hardware (`AcpHal.dll`):
//!
//! * the APU heap: host memory with 32-bit device addresses;
//! * SHAPE context arrays allocated from it;
//! * the audio coprocessor's command and message queues, where every
//!   command completes at once and is acknowledged as the hardware would;
//! * the XMA decoder: enabled XMA contexts are decoded on a thread of ours
//!   into their output rings, like the hardware does.
//!
//! SHAPE's other units (rate conversion, EQ, filters, mixing through
//! flowgraphs) are not emulated, so voices that need them stay silent.
//! Mixed audio leaves through the host's WASAPI, which titles and
//! middleware reach through COM like on PC. fmod's console build sets up
//! the coprocessor inside `System_Create` and waits there for its first
//! command to be acknowledged; the title uses only XMA contexts.
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::alloc::Layout;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, RwLock, RwLockReadGuard};
use std::time::Instant;

use super::xasync::{E_INVALIDARG, E_NOTIMPL};
use super::xgameruntime::{HRESULT, S_OK};
use crate::{HleModule, hle_export};

/// Measures how long `Sleep(1)` takes in diagnostics builds (1 ms vs 15.6 ms).
#[cfg(feature = "diagnostics")]
pub fn timing_probe() {
    if !tracing::enabled!(tracing::Level::TRACE) {
        return;
    }
    let _ = std::thread::Builder::new().name("larp timing probe".into()).spawn(|| {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let at = Instant::now();
            // SAFETY: plain wait.
            unsafe { windows_sys::Win32::System::Threading::Sleep(1) };
            let ms = at.elapsed().as_secs_f32() * 1000.0;
            tracing::trace!(ms, "Sleep(1): took");
        }
    });
}

const E_FAIL: HRESULT = 0x8000_4005_u32 as i32;
const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// The APU heap.

struct Block {
    size: usize,
    apu: u32,
    layout: Layout,
    /// From the non-cached heap (`APU_ALLOC_NONCACHED`).
    non_cached: bool,
    /// Held in the process's working set (`LARP_AUDIO_LOCK`).
    locked: bool,
}

struct Heap {
    /// By host address.
    blocks: BTreeMap<usize, Block>,
    /// Host address by device address.
    by_apu: BTreeMap<u32, usize>,
    /// Free device address ranges, start to end, merged with neighbours.
    free: BTreeMap<u32, u32>,
    /// Set by `ApuCreateHeap` or the first allocation: the heap exists.
    created: bool,
    /// The cached and non-cached sizes `ApuCreateHeap` was given (0 for a
    /// heap made by the first allocation).
    sizes: [u32; 2],
}

static HEAP: Mutex<Heap> = Mutex::new(Heap {
    blocks: BTreeMap::new(),
    by_apu: BTreeMap::new(),
    free: BTreeMap::new(),
    created: false,
    sizes: [0; 2],
});

/// Device addresses start above 0, which means "none" to titles.
const APU_BASE: u32 = 0x0001_0000;

impl Heap {
    /// First fit in the free ranges.
    fn take(&mut self, size: u32, align: u32) -> Option<u32> {
        if self.free.is_empty() && !self.created {
            self.free.insert(APU_BASE, u32::MAX);
        }
        self.created = true;
        let (start, end, apu) = self.free.iter().find_map(|(&start, &end)| {
            let apu = start.checked_next_multiple_of(align)?;
            (apu.checked_add(size)? <= end).then_some((start, end, apu))
        })?;
        self.free.remove(&start);
        if start < apu {
            self.free.insert(start, apu);
        }
        if apu + size < end {
            self.free.insert(apu + size, end);
        }
        Some(apu)
    }

    fn give_back(&mut self, mut start: u32, mut end: u32) {
        if let Some((&before, &before_end)) = self.free.range(..start).next_back()
            && before_end == start
        {
            self.free.remove(&before);
            start = before;
        }
        if let Some(after_end) = self.free.remove(&end) {
            end = after_end;
        }
        self.free.insert(start, end);
    }
}

/// Why the APU heap could not give a block.
#[derive(Debug)]
enum HeapRefusal {
    /// No free device-address range fits the request.
    NoDeviceRange { size: usize, align: usize },
    /// The host allocator returned null for the block.
    HostAllocator { len_bytes: usize },
}

impl HeapRefusal {
    /// Reports the refusal. Called with no lock held: a host refusal is
    /// written to `crashes.log`, so its cause is on record if the title fails
    /// after it.
    fn report(&self) {
        match *self {
            Self::NoDeviceRange { size, align } => tracing::warn!(
                size,
                align,
                "no free APU device-address range fits the request"
            ),
            Self::HostAllocator { len_bytes } => tracing::warn!(
                len_bytes,
                "host allocator refused APU heap allocation"
            ),
        }
    }
}

/// Zeroed host memory and its device address.
fn heap_alloc(size: usize, align: usize, non_cached: bool) -> Result<(*mut u8, u32), HeapRefusal> {
    let mut heap = lock(&HEAP);
    let fit = Layout::from_size_align(size.max(1), align.max(16))
        .ok()
        .and_then(|layout| {
            let apu = heap.take(u32::try_from(layout.size()).ok()?, align as u32)?;
            Some((layout, apu))
        });
    let Some((layout, apu)) = fit else {
        return Err(HeapRefusal::NoDeviceRange { size, align });
    };
    // SAFETY: non-zero size.
    let ptr = unsafe { std::alloc::alloc_zeroed(layout) };
    if ptr.is_null() {
        heap.give_back(apu, apu + layout.size() as u32);
        return Err(HeapRefusal::HostAllocator {
            len_bytes: layout.size(),
        });
    }
    let heap_bytes = heap.sizes.iter().map(|&bytes| bytes as usize).sum();
    let locked = lock_audio_pages(ptr, layout.size(), heap_bytes);
    heap.blocks
        .insert(ptr as usize, Block { size, apu, layout, non_cached, locked });
    heap.by_apu.insert(apu, ptr as usize);
    // The big ones are named in the log: they are the title's audio memory
    // given out of our allocator, which the memory line counts as ours.
    if size >= 32 << 20 {
        tracing::info!(mb = size >> 20, at = ?ptr, "audio memory for the title from our allocator");
    }
    Ok((ptr, apu))
}

fn heap_free(ptr: *mut u8) {
    let mut heap = lock(&HEAP);
    let Some(block) = heap.blocks.remove(&(ptr as usize)) else {
        return;
    };
    heap.by_apu.remove(&block.apu);
    heap.give_back(block.apu, block.apu + block.layout.size() as u32);
    drop(heap);
    if block.locked {
        unlock_audio_pages(ptr, block.layout.size());
    }
    // SAFETY: allocated by `heap_alloc` with this layout.
    unsafe { std::alloc::dealloc(ptr, block.layout) };
}


/// An opt-in `LARP_*` switch: set (`1`, `on`, `true`) means on; unset, `0`,
/// `off` or `false` means off.
fn env_switch_on(name: &str) -> bool {
    match std::env::var(name) {
        Ok(v) => {
            let v = v.trim();
            !v.is_empty()
                && v != "0"
                && !v.eq_ignore_ascii_case("off")
                && !v.eq_ignore_ascii_case("false")
        }
        Err(_) => false,
    }
}

/// Whether a `LARP_*` switch, given as the environment would return it, is on.
#[cfg(test)]
fn env_switch_on_value(var: Option<&str>) -> bool {
    match var {
        Some(v) => {
            let v = v.trim();
            !v.is_empty()
                && v != "0"
                && !v.eq_ignore_ascii_case("off")
                && !v.eq_ignore_ascii_case("false")
        }
        None => false,
    }
}

/// Whether APU heap blocks stay in the process's working set
/// (`LARP_AUDIO_LOCK=1`: yes). The title's XMA input and rings live on this
/// heap; when a long session has paged most of larp's committed memory out,
/// a burst of new voices (a camera move) waits on those pages and the mixer
/// misses its deadline, which is heard as crackle. Locking the heap keeps
/// those pages resident. Off until asked; at most 1 GiB is locked, and the
/// first lock raises this process's working-set minimum once, for the heap's
/// own bytes and a headroom, under `WORKING_SET_CEILING` (a Wine or Windows
/// refusal is logged and leaves the per-block locks as they were).
fn audio_lock() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_switch_on("LARP_AUDIO_LOCK"))
}

/// Locked APU heap bytes so far (`LARP_AUDIO_LOCK`).
static AUDIO_LOCKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const AUDIO_LOCK_CAP: usize = 1 << 30;

/// The headroom the first lock puts above the heap's own bytes: room for the
/// heap's other pages and larp's own, without being another heap.
#[cfg(any(windows, test))]
const WORKING_SET_HEADROOM: usize = 64 << 20;

/// The most this process's working-set minimum is ever asked to be
/// (`LARP_AUDIO_LOCK`). The lock itself is capped at 1 GiB, so this covers a
/// full heap, the headroom and the process's own resident set, and is the
/// fixed bound on every ask.
#[cfg(any(windows, test))]
const WORKING_SET_CEILING: usize = 2 << 30;

/// A working-set minimum and maximum to ask the process for.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WorkingSetAsk {
    min: usize,
    max: usize,
}

/// What the per-block lock path does about the working-set quota.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quota {
    /// The one-time raise took: the block locks against a quota sized for the
    /// heap, and the per-block path does not grow it again.
    HeapSized,
    /// No raise was made, or it did not take (the bounds could not be read or
    /// the call was refused): each block grows the quota itself, as before.
    PerBlock,
}

/// The bounds to ask for: `want` bytes above the minimum the process reports,
/// the minimum never past [`WORKING_SET_CEILING`] and never below the one the
/// process already holds, the maximum a `want` of slack above the new minimum
/// (which is what the per-block growth did before this lane). `None` when
/// there is nothing to ask — nothing wanted, or a minimum already at the
/// ceiling, which is not ours to lower.
#[cfg(any(windows, test))]
fn working_set_ask(current_min: usize, current_max: usize, want: usize) -> Option<WorkingSetAsk> {
    if want == 0 || current_min >= WORKING_SET_CEILING {
        return None;
    }
    let min = current_min.saturating_add(want).min(WORKING_SET_CEILING);
    Some(WorkingSetAsk {
        min,
        // Never below what the process holds, and never pinned to the floor:
        // the ceiling bounds the minimum, which is the bound this switch is
        // about; the maximum is left room above it to grow into.
        max: current_max.max(min).saturating_add(want),
    })
}

/// What one block adds to the working-set minimum: twice the block, so the
/// pages around it have room, and never less than 64 MiB — the growth the
/// per-block path always had.
#[cfg(any(windows, test))]
fn block_want(size: usize) -> usize {
    size.saturating_mul(2).max(64 << 20)
}

/// What the one-time raise asks for: the heap's own bytes and the headroom.
#[cfg(any(windows, test))]
fn heap_want(heap_bytes: usize) -> usize {
    heap_bytes.saturating_add(WORKING_SET_HEADROOM)
}

/// How the quota stands after the one-time raise, from the bounds the process
/// reported (`None` if they could not be read), the heap's bytes and whether
/// the call was accepted. The ask is reported even when it was refused, so the
/// log can name what was asked for; [`Quota::PerBlock`] is the fail-open
/// answer and leaves the per-block path exactly as it was.
#[cfg(any(windows, test))]
fn quota_plan(
    read: Option<(usize, usize)>,
    heap_bytes: usize,
    accepted: bool,
) -> (Quota, Option<WorkingSetAsk>) {
    let Some((min, max)) = read else {
        return (Quota::PerBlock, None);
    };
    let ask = working_set_ask(min, max, heap_want(heap_bytes));
    let quota = if accepted && ask.is_some() {
        Quota::HeapSized
    } else {
        Quota::PerBlock
    };
    (quota, ask)
}

/// The quota the first audio lock works against, asked once: the first block to
/// want the lock supplies the heap's declared bytes and its own size, and the
/// answer is [`raise_working_set`]'s, cached for every block after it.
#[cfg(windows)]
fn quota_for_heap(heap_bytes: usize, block: usize) -> (Quota, Option<WorkingSetAsk>) {
    static RAISED: OnceLock<(Quota, Option<WorkingSetAsk>)> = OnceLock::new();
    *RAISED.get_or_init(|| raise_working_set(heap_bytes.max(block), heap_bytes))
}

/// The process's working-set bounds as it reports them, if it answers.
#[cfg(windows)]
fn working_set_bounds() -> Option<(usize, usize)> {
    use windows_sys::Win32::System::Memory::GetProcessWorkingSetSizeEx;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let (mut min, mut max, mut flags) = (0usize, 0usize, 0u32);
    // SAFETY: this process, two outputs for its quota, and the flags with them.
    (unsafe { GetProcessWorkingSetSizeEx(GetCurrentProcess(), &mut min, &mut max, &mut flags) } != 0)
        .then_some((min, max))
}

/// Raises this process's minimum working set once, before the first
/// `VirtualLock`, so the heap's pages have a quota to be held against:
/// `SetProcessWorkingSetSizeEx` with `QUOTA_LIMITS_HARDWS_MIN_ENABLE`, by the
/// heap's own bytes (`basis`: the declared size, or the first block's) and a
/// headroom, under [`WORKING_SET_CEILING`]. Returns what [`quota_plan`] decided
/// — [`Quota::PerBlock`] when the bounds could not be read or the call was
/// refused, which is the fail-open answer — and what was asked for, refused or
/// not, so the line can name it.
#[cfg(windows)]
fn raise_working_set(basis: usize, declared_heap: usize) -> (Quota, Option<WorkingSetAsk>) {
    use windows_sys::Win32::System::Memory::{
        QUOTA_LIMITS_HARDWS_MIN_ENABLE, SetProcessWorkingSetSizeEx,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let process = unsafe { GetCurrentProcess() };
    let read = working_set_bounds();
    // The decision, called twice and the same function the tests pin: once for
    // what to ask for (acceptance is not known yet), once for how it stands.
    let planned = quota_plan(read, basis, false);
    let Some(ask) = planned.1 else {
        match read {
            None => tracing::warn!(
                "working set: the bounds could not be read ({}), so none were asked for; each block grows the quota itself (LARP_AUDIO_LOCK)",
                std::io::Error::last_os_error()
            ),
            Some((min, max)) => tracing::info!(
                "working set: the process reports min {} MB (max {} MB), at or past the {} MB ceiling, so nothing was asked and each block's own growth is clamped by the same ceiling — both inert here (LARP_AUDIO_LOCK)",
                min >> 20,
                max >> 20,
                WORKING_SET_CEILING >> 20
            ),
        }
        return planned;
    };
    // SAFETY: this process; the bounds are the ones just read, grown.
    let accepted = unsafe {
        SetProcessWorkingSetSizeEx(process, ask.min, ask.max, QUOTA_LIMITS_HARDWS_MIN_ENABLE)
    } != 0;
    let refused = (!accepted).then(std::io::Error::last_os_error);
    // What the process reports after the call: the achieved bounds.
    let reports = working_set_bounds().map_or_else(
        || "nothing back".to_string(),
        |(min, max)| format!("{} MB (max {} MB)", min >> 20, max >> 20),
    );
    let basis_says = if declared_heap == basis {
        format!("the heap's {} MB", basis >> 20)
    } else {
        format!(
            "this block's {} MB (the heap declared no size)",
            basis >> 20
        )
    };
    if let Some(err) = refused {
        tracing::warn!(
            "working set: asked for min {} MB (max {} MB), the call was refused ({err}), the process reports {reports}; each block grows the quota itself, under the same ceiling (LARP_AUDIO_LOCK)",
            ask.min >> 20,
            ask.max >> 20
        );
    } else {
        tracing::info!(
            "working set: asked for min {} MB (max {} MB), the process reports {reports}; the ask is {basis_says} plus {} MB of headroom, and the per-block quota growth is off while this holds (LARP_AUDIO_LOCK)",
            ask.min >> 20,
            ask.max >> 20,
            WORKING_SET_HEADROOM >> 20
        );
    }
    quota_plan(read, basis, accepted)
}

/// Grows the working-set minimum by one block's worth ([`block_want`]), under
/// the same ceiling, and reports whether the call was accepted. False when the
/// bounds cannot be read or there is nothing left to ask: the block then stays
/// unlocked, which is the refusal it already was.
#[cfg(windows)]
fn grow_quota_by(size: usize) -> bool {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    let Some((min, max)) = working_set_bounds() else {
        return false;
    };
    let Some(ask) = working_set_ask(min, max, block_want(size)) else {
        return false;
    };
    // SAFETY: this process; the bounds it reports, grown by the block.
    (unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), ask.min, ask.max) }) != 0
}

/// Holds a newly allocated APU heap block in the working set; false if the
/// switch is off, the cap is full, or Windows refused. `heap_bytes` is the
/// whole heap `ApuCreateHeap` sized (0 for a heap made by its first block).
fn lock_audio_pages(ptr: *mut u8, size: usize, heap_bytes: usize) -> bool {
    if !audio_lock() || size == 0 {
        return false;
    }
    let held = AUDIO_LOCKED.load(std::sync::atomic::Ordering::Relaxed);
    if held.saturating_add(size) > AUDIO_LOCK_CAP {
        tracing::warn!(size, held, "audio heap block not locked: 1 GiB cap");
        return false;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Memory::VirtualLock;
        // The first block raises the quota for the whole heap, once. What that
        // decided is what this block works against: a fail-open `PerBlock`
        // grows the quota itself, as it always did; a `HeapSized` quota is
        // tried as it stands, and a refusal is grown by this block and retried
        // once (`ApuCreateHeap`'s sizes are not enforced, so a block can be
        // bigger than the heap claimed).
        let (quota, _) = quota_for_heap(heap_bytes, size);
        let grown = quota == Quota::PerBlock && grow_quota_by(size);
        // SAFETY: a heap block we just allocated, of `size` bytes.
        let mut ok = unsafe { VirtualLock(ptr.cast(), size) } != 0;
        let mut retried = false;
        if !ok && !grown && grow_quota_by(size) {
            retried = true;
            // SAFETY: as above, against the quota just grown.
            ok = unsafe { VirtualLock(ptr.cast(), size) } != 0;
        }
        if ok {
            AUDIO_LOCKED.fetch_add(size, std::sync::atomic::Ordering::Relaxed);
            if retried {
                tracing::info!(
                    size,
                    want_mb = block_want(size) >> 20,
                    "VirtualLock of an audio heap block was refused, the working-set quota grew by the block and the retry took (LARP_AUDIO_LOCK)"
                );
            }
            if size >= 1 << 20 {
                tracing::info!(
                    mb = size >> 20,
                    "audio heap kept in the working set (LARP_AUDIO_LOCK)"
                );
            }
        } else {
            tracing::warn!(size, retried, "VirtualLock of an audio heap block was refused");
        }
        ok
    }
    #[cfg(not(windows))]
    {
        let _ = (ptr, heap_bytes);
        false
    }
}

fn unlock_audio_pages(ptr: *mut u8, size: usize) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Memory::VirtualUnlock;
        // SAFETY: a block `lock_audio_pages` held with VirtualLock.
        unsafe { VirtualUnlock(ptr.cast(), size) };
        AUDIO_LOCKED.fetch_sub(size, std::sync::atomic::Ordering::Relaxed);
    }
    #[cfg(not(windows))]
    {
        let _ = (ptr, size);
    }
}

/// Sizes the heap once, before anything is allocated from it. The console
/// reserves both parts up front; we allocate per block, so the sizes only
/// decide whether the call is valid.
// shortcut: the cached and non-cached sizes are not enforced as limits;
// enforce them if a title relies on running out.
pub extern "system" fn ApuCreateHeap(cached: u32, non_cached: u32) -> HRESULT {
    const ALREADY_ALLOCATED: HRESULT = 0x8ACA_0001_u32 as i32;
    if cached == 0 {
        return E_INVALIDARG;
    }
    let mut heap = lock(&HEAP);
    if heap.created {
        return ALREADY_ALLOCATED;
    }
    heap.created = true;
    heap.sizes = [cached, non_cached];
    heap.free.insert(APU_BASE, u32::MAX);
    S_OK
}

/// The host address of a device address, null outside the heap.
pub extern "system" fn ApuMapApuAddress(apu: u32) -> *mut c_void {
    heap_unmap(apu).map_or(std::ptr::null_mut(), |p| p.cast())
}

/// The device address of any byte of a heap block, 0 elsewhere.
fn heap_map(ptr: usize) -> u32 {
    let heap = lock(&HEAP);
    match heap.blocks.range(..=ptr).next_back() {
        Some((&start, block)) if ptr < start + block.size.max(1) => {
            block.apu + (ptr - start) as u32
        }
        _ => 0,
    }
}

/// The host address of a device address, if a heap block holds it.
fn heap_unmap(apu: u32) -> Option<*mut u8> {
    let heap = lock(&HEAP);
    let (&start, &host) = heap.by_apu.range(..=apu).next_back()?;
    let block = &heap.blocks[&host];
    (apu < start.saturating_add(block.size.max(1) as u32))
        .then(|| (host + (apu - start) as usize) as *mut u8)
}

fn heap_range_fits(size: usize, offset: usize, len: usize) -> bool {
    offset.checked_add(len).is_some_and(|end| end <= size)
}

/// `len` bytes of title memory at a device address, if one heap block holds
/// them all.
fn heap_bytes<'a>(apu: u32, len: usize) -> Option<&'a mut [u8]> {
    let heap = lock(&HEAP);
    let (&start, &host) = heap.by_apu.range(..=apu).next_back()?;
    let offset = (apu - start) as usize;
    heap_range_fits(heap.blocks[&host].size, offset, len)
        // SAFETY: inside a live heap block, which the title and the audio
        // hardware share like on the console.
        .then(|| unsafe { std::slice::from_raw_parts_mut((host + offset) as *mut u8, len) })
}

pub extern "system" fn ApuAlloc(
    out: *mut *mut c_void,
    apu: *mut u32,
    size: u32,
    align: u32,
    flags: u32,
) -> HRESULT {
    if out.is_null() || size == 0 || align < 4 || !align.is_power_of_two() {
        return E_INVALIDARG;
    }
    const NON_CACHED: u32 = 2;
    let (ptr, address) = match heap_alloc(size as usize, align as usize, flags & NON_CACHED != 0) {
        Ok(block) => block,
        Err(refusal) => {
            refusal.report();
            return E_OUTOFMEMORY;
        }
    };
    // SAFETY: checked non-null; optional out parameter checked below.
    unsafe {
        out.write(ptr.cast());
        if !apu.is_null() {
            apu.write(address);
        }
    }
    S_OK
}

/// `ApuHeapState`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ApuHeapState {
    pub bytes_free: u32,
    pub bytes_allocated: u32,
    pub bytes_lost: u32,
    pub largest_free_block: u32,
    pub allocations: u32,
}

/// `ApuHeapGetState(state out, APU_ALLOC_CACHED or _NONCACHED)`: what the
/// title allocated from that heap; free is what is left of the size it
/// created the heap with (nothing for a heap made by the first
/// allocation), lost what blocks were rounded up by.
// shortcut: blocks are separate host allocations, so the free space is one
// block, as large as all of it.
pub extern "system" fn ApuHeapGetState(state: *mut ApuHeapState, flags: u32) -> HRESULT {
    const NOT_ALLOCATED: HRESULT = 0x8ACA_0002_u32 as i32;
    let non_cached = match flags {
        1 => false,
        2 => true,
        _ => return E_INVALIDARG,
    };
    if state.is_null() {
        return E_INVALIDARG;
    }
    let heap = lock(&HEAP);
    if !heap.created {
        return NOT_ALLOCATED;
    }
    let mut s = ApuHeapState::default();
    let mut used = 0u64;
    for block in heap.blocks.values().filter(|b| b.non_cached == non_cached) {
        s.allocations += 1;
        s.bytes_allocated = s.bytes_allocated.saturating_add(block.size as u32);
        s.bytes_lost = s.bytes_lost.saturating_add((block.layout.size() - block.size) as u32);
        used += block.layout.size() as u64;
    }
    s.bytes_free = u64::from(heap.sizes[usize::from(non_cached)]).saturating_sub(used) as u32;
    s.largest_free_block = s.bytes_free;
    // SAFETY: checked non-null.
    unsafe { state.write(s) };
    S_OK
}

pub extern "system" fn ApuFree(ptr: *mut c_void) {
    heap_free(ptr.cast());
}

pub extern "system" fn ApuMapVirtualAddress(ptr: *const c_void) -> u32 {
    heap_map(ptr as usize)
}

pub extern "system" fn ApuIsVirtualAddressValid(ptr: *const c_void, align: u32) -> bool {
    let apu = heap_map(ptr as usize);
    apu != 0 && (align == 0 || apu.is_multiple_of(align))
}

// SHAPE context arrays.

/// Six counts (rate conversion, EQ/compression, filter/volume, DMA, XMA,
/// PCM), then the six arrays and their device addresses.
#[repr(C, packed)]
pub struct ShapeContexts {
    counts: [u32; 6],
    arrays: [*mut c_void; 6],
    apu: [u32; 6],
}

/// Bytes per context: rate conversion, DMA and XMA as fmod clears them;
/// the others (not seen yet) get a generous upper bound.
const CONTEXT_BYTES: [usize; 6] = [32, 256, 256, 16, 64, 256];

static CONTEXTS: Mutex<Option<[usize; 6]>> = Mutex::new(None);

pub extern "system" fn AcpHalAllocateShapeContexts(contexts: *mut ShapeContexts) -> HRESULT {
    if contexts.is_null() {
        return E_INVALIDARG;
    }
    let mut allocated = lock(&CONTEXTS);
    if allocated.is_some() {
        return E_FAIL;
    }
    // SAFETY: the title passes its request; packed fields are copied out.
    let counts = unsafe { std::ptr::addr_of!((*contexts).counts).read_unaligned() };
    let mut arrays: [*mut c_void; 6] = [std::ptr::null_mut(); 6];
    let mut addresses = [0u32; 6];
    for i in 0..6 {
        if counts[i] == 0 {
            continue;
        }
        let (ptr, apu) = match heap_alloc(counts[i] as usize * CONTEXT_BYTES[i], 256, false) {
            Ok(block) => block,
            Err(refusal) => {
                arrays.iter().for_each(|&p| heap_free(p.cast()));
                drop(allocated);
                refusal.report();
                return E_OUTOFMEMORY;
            }
        };
        (arrays[i], addresses[i]) = (ptr.cast(), apu);
    }
    // SAFETY: as above.
    unsafe {
        std::ptr::addr_of_mut!((*contexts).arrays).write_unaligned(arrays);
        std::ptr::addr_of_mut!((*contexts).apu).write_unaligned(addresses);
    }
    *allocated = Some(arrays.map(|p| p as usize));
    let mut xma = XMA.write().unwrap_or_else(|e| e.into_inner());
    xma.array = arrays[4] as usize;
    xma.slots = (0..counts[4]).map(|_| Slot::default()).collect();
    S_OK
}

pub extern "system" fn AcpHalReleaseShapeContexts() -> HRESULT {
    match lock(&CONTEXTS).take() {
        Some(arrays) => {
            *XMA.write().unwrap_or_else(|e| e.into_inner()) = Xma::EMPTY;
            lock(&CARRIES).kept.clear();
            lock(&SEEN_FLOWGRAPHS).clear();
            arrays.iter().for_each(|&p| heap_free(p as *mut u8));
            S_OK
        }
        None => E_FAIL,
    }
}

// The XMA decoder.
//
// An XMA context (16 words in the shared context array) names up to two
// input buffers of 2 KiB packets, a ring of 256-byte output blocks the
// hardware fills with 16-bit PCM, and the read offset the title advances
// by command. Words and bit fields, as titles write them:
// 0: input 0 size in packets (0-11), loop count (12-19, 255 forever),
//    valid inputs (20-21), output size in blocks (22-26), write block
//    (27-31, hardware);
// 1: input 1 size (0-11), loop end subframe (12-13), loop start subframes
//    to skip (17-19), subframes to skip at the start (24-26), sample rate
//    (27-28: 24, 32, 44.1, 48 kHz), stereo (29), output writable (31);
// 2: read position in bits (0-25), error status (26-30), error (31);
// 3: loop start in bits (0-25); 4: loop end in bits (0-25), current input
//    (31); 5, 6: input addresses; 7: output address; 8: overlap buffer;
//    9: read block (0-4).
// Titles read back only the write block, "writable" and the read block,
// and take whatever lies between read and write.
//
// The overlap buffer (word 8) is how one voice's consecutive contexts go
// on from each other: the title copies it from one to the next. A context
// with one keeps what its decoder carries when its input runs out, instead
// of flushing it into the output; a context enabled with one written so
// goes on from it, so the seam is not decoded from a cold state.
//
// The title sizes the buffer for the hardware's own state, which need not
// hold our decoder's carry (half a frame per channel, about 1 KiB stereo):
// writing it all could run past the buffer into the title's memory, or not
// fit the buffer's heap block and be lost. So the carry itself stays with
// us, and the buffer holds only a small marker naming it
// (`CARRY_MARK_BYTES`): whether the title passes the buffer's address on or
// copies its bytes, the marker reaches the next context.
//
// shortcut: a voice that ends on a context with an overlap buffer loses
// its last half frame (5 ms at 48 kHz), which the next context would have
// added to.

use larp_formats::xma;

const ENABLE_XMA: u32 = 5;
const ENABLE_XMAS: u32 = 6;
const DISABLE_XMA: u32 = 7;
const DISABLE_XMAS: u32 = 8;
const ADVANCE_XMA_READ: u32 = 18;

const BLOCK_BYTES: usize = 256;
const SAMPLES_PER_BLOCK: usize = BLOCK_BYTES / 2;
/// Error status: the input ran out.
const INPUT_INVALID: u32 = 4;

/// The marker in an overlap buffer: a tag, the channel count, three bytes
/// unused, then the key of the carry we keep for it.
const CARRY_TAG: [u8; 4] = *b"VXO2";
const CARRY_MARK_BYTES: usize = 16;
/// Carries kept at most; past this the oldest go (a voice that never went
/// on from its buffer).
const CARRIES_KEPT: usize = 1024;

/// The carries named by overlap-buffer markers, by key; keys only grow, so
/// the first is the oldest.
struct Carries {
    next: u64,
    kept: BTreeMap<u64, xma::Carry>,
}

static CARRIES: Mutex<Carries> = Mutex::new(Carries { next: 1, kept: BTreeMap::new() });

/// The key a marker names, if `bytes` hold one for `channels`.
fn carry_mark(bytes: &[u8], channels: usize) -> Option<u64> {
    (bytes[..4] == CARRY_TAG && usize::from(bytes[4]) == channels)
        .then(|| u64::from_le_bytes(bytes[8..16].try_into().unwrap()))
}

/// Keeps what `decoder` carries for the context's overlap buffer: whether
/// it was kept (there is a buffer, in the heap, with room for the marker).
fn save_carry(context: ContextWords, decoder: &xma::Decoder) -> bool {
    let address = context.get(8);
    let channels = decoder.channels();
    if address == 0 {
        return false;
    }
    let Some(out) = heap_bytes(address, CARRY_MARK_BYTES) else {
        return false;
    };
    let mut carries = lock(&CARRIES);
    // A marker already there names a carry nobody went on from: replaced.
    if let Some(old) = carry_mark(out, channels) {
        carries.kept.remove(&old);
    }
    let key = carries.next;
    carries.next += 1;
    carries.kept.insert(key, decoder.carry());
    while carries.kept.len() > CARRIES_KEPT {
        carries.kept.pop_first();
    }
    out[..4].copy_from_slice(&CARRY_TAG);
    out[4] = channels as u8;
    out[5..8].fill(0);
    out[8..16].copy_from_slice(&key.to_le_bytes());
    true
}

/// A decoder that goes on from the carry the context's overlap buffer
/// names, if a context of the same channels kept one there; the marker is
/// cleared and the carry dropped, so a buffer is gone on from once.
fn resume_carry(context: ContextWords, channels: usize, rate: u32) -> Option<xma::Decoder> {
    let address = context.get(8);
    if address == 0 {
        return None;
    }
    let bytes = heap_bytes(address, CARRY_MARK_BYTES)?;
    let key = carry_mark(bytes, channels)?;
    bytes[..4].fill(0);
    let carry = lock(&CARRIES).kept.remove(&key)?;
    let mut decoder = xma::Decoder::new(channels, rate);
    decoder.resume(&carry).then_some(decoder)
}

struct Voice {
    decoder: Option<xma::Decoder>,
    pcm: VecDeque<i16>,
    /// Persistent scratch buffers reused across decoded frames and flushes.
    scratch: Vec<i16>,
    frame_buf: Vec<u8>,
    /// Samples per channel still to drop (start or loop subframe skips).
    skip: usize,
    ended: bool,
    trace: Trace,
}

const SLOT_INACTIVE: u8 = 0;
const SLOT_ACTIVE: u8 = 1;
const SLOT_DRAINED: u8 = 2;

/// What a voice did, for the debug log when it is disabled.
struct Trace {
    since: Instant,
    /// Samples per channel written to the ring.
    produced: usize,
    frames: u32,
    bad_frames: u32,
    /// The loudest sample written.
    peak: i16,
    /// Milliseconds after enabling when the input ran out.
    ended_ms: Option<u128>,
}

/// Counts read commands independently of the decoder's state.
#[derive(Clone, Copy, Default)]
struct Taken {
    blocks: usize,
    takes: u32,
    partial_takes: u32,
}

/// The mixer's read command must not wait for decoding: it only takes
/// `ring`, held only for live context snapshots and masked word updates.
/// All Rust accesses to shared context words use it; volatile alone does
/// not synchronize a read with the mixer's writes. Decoding uses a local
/// snapshot. A decoder pass takes `voice` for one block before moving to
/// the next context, so an empty voice gets a turn before another is filled.
/// When both locks are needed, take `voice` before `ring`.
/// Scheduling ported from the 67a25de source snapshot; decoder semantics,
/// overlap carry, input refill and ring-boundary fixes remain ours.
struct Slot {
    voice: Mutex<Option<Voice>>,
    ring: Mutex<Taken>,
    /// Lock-free state (`SLOT_INACTIVE` / `SLOT_ACTIVE` / `SLOT_DRAINED`) so
    /// `pump` and `voice_log` skip idle slots without locking `voice`.
    state: AtomicU8,
    /// When this voice's mixer take before the last was, in
    /// [`deadline_now_us`]'s microseconds ([`NEVER`] before its first): the
    /// gap each take is judged by is its own voice's, because one voice
    /// starved of blocks is the crackle this instrument is for and the
    /// mixer's takes of the other voices would hide it (`LARP_AUDIO_DEADLINE`).
    last_take_us: AtomicU64,
}

impl Default for Slot {
    fn default() -> Self {
        Slot {
            voice: Mutex::new(None),
            ring: Mutex::new(Taken::default()),
            state: AtomicU8::new(SLOT_INACTIVE),
            last_take_us: AtomicU64::new(NEVER),
        }
    }
}

struct Xma {
    /// Host address of the context array.
    array: usize,
    /// One entry per context, with separate decoding and ring locks.
    slots: Vec<Slot>,
}

impl Xma {
    const EMPTY: Xma = Xma {
        array: 0,
        slots: Vec::new(),
    };
}

/// Written only when the context arrays are allocated or released.
static XMA: RwLock<Xma> = RwLock::new(Xma::EMPTY);

fn xma() -> RwLockReadGuard<'static, Xma> {
    XMA.read().unwrap_or_else(|e| e.into_inner())
}

/// A context's words in title memory.
#[derive(Clone, Copy)]
struct Context(*mut u32);

impl Context {
    fn get(self, word: usize) -> u32 {
        // SAFETY: inside the context array; the title reads and writes it
        // concurrently, like the hardware's.
        unsafe { self.0.add(word).read_volatile() }
    }

    fn set(self, word: usize, value: u32) {
        // SAFETY: as above.
        unsafe { self.0.add(word).write_volatile(value) }
    }

    fn field(self, word: usize, shift: u32, bits: u32) -> u32 {
        (self.get(word) >> shift) & ((1 << bits) - 1)
    }

    fn set_field(self, word: usize, shift: u32, bits: u32, value: u32) {
        let mask = ((1u32 << bits) - 1) << shift;
        self.set(word, (self.get(word) & !mask) | ((value << shift) & mask));
    }

    /// The caller holds this slot's ring lock. Copying all words here
    /// also makes diagnostic reads use the same synchronization protocol.
    fn snapshot(self, _ring: &MutexGuard<'_, Taken>) -> ContextWords {
        ContextWords(std::array::from_fn(|word| self.get(word)))
    }
}

/// A worker's private view of the shared words, captured under `ring`.
/// Different fields in a word are still the same memory location: the
/// mixer's writable-bit update conflicts with an unguarded format read.
#[derive(Clone, Copy)]
struct ContextWords([u32; 16]);

impl ContextWords {
    fn get(&self, word: usize) -> u32 {
        self.0[word]
    }

    fn field(&self, word: usize, shift: u32, bits: u32) -> u32 {
        (self.get(word) >> shift) & ((1 << bits) - 1)
    }

    fn set_field(&mut self, word: usize, shift: u32, bits: u32, value: u32) {
        let mask = ((1u32 << bits) - 1) << shift;
        self.0[word] = (self.get(word) & !mask) | ((value << shift) & mask);
    }

    fn channels(&self) -> usize {
        channels_of(self.get(1))
    }

    fn rate(&self) -> u32 {
        rate_of(self.get(1))
    }
}

/// A context's channel count and rate from its format word (word 1: stereo in
/// bit 29, the rate in bits 27-28): the title's own words, one home for the
/// snapshot the decoder reads and the live read the deadline takes.
fn channels_of(formats: u32) -> usize {
    1 + ((formats >> 29) & 1) as usize
}

fn rate_of(formats: u32) -> u32 {
    const RATES: [u32; 4] = [24_000, 32_000, 44_100, 48_000];
    RATES[((formats >> 27) & 3) as usize]
}

/// Decode from a private snapshot without holding `ring`. Changes to
/// cursor/error/input state are applied immediately, but only their bit
/// fields are merged into the live words under the short ring lock.
/// Never write back a whole stale snapshot over the mixer's updates.
struct DecoderContext<'a> {
    live: Context,
    words: ContextWords,
    ring: &'a Mutex<Taken>,
}

impl<'a> DecoderContext<'a> {
    fn new(live: Context, ring: &'a Mutex<Taken>) -> Self {
        let words = live.snapshot(&lock(ring));
        Self { live, words, ring }
    }

    fn get(&self, word: usize) -> u32 {
        self.words.get(word)
    }

    fn field(&self, word: usize, shift: u32, bits: u32) -> u32 {
        self.words.field(word, shift, bits)
    }

    fn channels(&self) -> usize {
        self.words.channels()
    }

    fn rate(&self) -> u32 {
        self.words.rate()
    }

    fn set_field(&mut self, word: usize, shift: u32, bits: u32, value: u32) {
        self.words.set_field(word, shift, bits, value);
        let _ring = lock(self.ring);
        // Word 0 is shared too: the mixer reads its ring-size field while
        // decoding changes its input-valid bits or loop count.
        self.live.set_field(word, shift, bits, value);
    }
}

impl Xma {
    fn context(&self, index: u32) -> Option<Context> {
        ((index as usize) < self.slots.len() && self.array != 0)
            .then(|| Context((self.array + index as usize * 64) as *mut u32))
    }

    fn enable(&self, index: u32) {
        let Some(context) = self.context(index) else {
            return;
        };
        let slot = &self.slots[index as usize];
        let mut voice = lock(&slot.voice);
        let words = {
            let mut ring = lock(&slot.ring);
            context.set_field(2, 26, 6, 0);
            *ring = Taken::default();
            // A new life for the voice: the takes it made before this one are
            // its old self's, and judging its first take after it against them
            // would read a seconds-long gap against a ring that was never late
            // (`LARP_AUDIO_DEADLINE`). `Taken` and this reset together, so a
            // voice reused answers for no gap — except the one a take that read
            // the clock before this reset and stores it after can still leave;
            // the take itself is judged against NEVER, and only the next take's
            // gap is measured from that stamp.
            slot.last_take_us.store(NEVER, Ordering::Relaxed);
            context.snapshot(&ring)
        };
        tracing::debug!(
            index,
            words = ?words.0[..10].iter().map(|w| format!("{w:08x}")).collect::<Vec<_>>(),
            "XMA voice enabled"
        );
        #[cfg(feature = "diagnostics")]
        dump_input(index, words);
        // Going on from the context before it, if that one kept its carry.
        let channels = words.channels();
        let decoder = resume_carry(words, channels, words.rate());
        if decoder.is_some() {
            tracing::debug!(index, "XMA voice goes on from its overlap buffer");
        }
        *voice = Some(Voice {
            decoder,
            pcm: VecDeque::with_capacity(xma::FRAME_SAMPLES * channels),
            scratch: Vec::with_capacity(xma::FRAME_SAMPLES * channels),
            frame_buf: Vec::with_capacity(xma::PACKET_BYTES),
            skip: words.field(1, 24, 3) as usize * xma::SUBFRAME_SAMPLES,
            ended: false,
            trace: Trace {
                since: Instant::now(),
                produced: 0,
                frames: 0,
                bad_frames: 0,
                peak: 0,
                ended_ms: None,
            },
        });
        slot.state.store(SLOT_ACTIVE, Ordering::Release);
        drop(voice);
        wake_decoder();
    }

    fn disable(&self, index: u32) {
        let Some(context) = self.context(index) else {
            return;
        };
        let slot = &self.slots[index as usize];
        let (voice, taken, words) = {
            let mut voice = lock(&slot.voice);
            let ring = lock(&slot.ring);
            slot.state.store(SLOT_INACTIVE, Ordering::Release);
            (voice.take(), *ring, context.snapshot(&ring))
        };
        let Some(voice) = voice else {
            return;
        };
        let t = &voice.trace;
        tracing::debug!(
            index,
            ms = t.since.elapsed().as_millis(),
            produced = t.produced,
            taken = taken.blocks * SAMPLES_PER_BLOCK / words.channels(),
            takes = taken.takes,
            partial_takes = taken.partial_takes,
            frames = t.frames,
            bad_frames = t.bad_frames,
            peak = t.peak,
            input_ended_ms = ?t.ended_ms,
            read_bit = words.field(2, 0, 26),
            input_bits = words.field(0, 0, 12) * xma::PACKET_BYTES as u32 * 8,
            "XMA voice disabled"
        );
    }

    /// Moves the title's read block on, which frees output space.
    fn advance_read(&self, index: u32, blocks: u32) {
        let Some(context) = self.context(index) else {
            return;
        };
        let slot = &self.slots[index as usize];
        // The mixer's take, timed for `LARP_AUDIO_DEADLINE`: with the switch
        // off this is one relaxed load and the take is what it was.
        let begun = take_begun();
        // Only short context snapshots/updates share this lock. The
        // decoder never holds it over decoding or copying output samples.
        let mut taken = lock(&slot.ring);
        // The ring's size, the decoder's write position and its writable bit are
        // the words this take reads and writes (`step` and `publish` move them),
        // so each is read once, here, before any of the take's own writes: the
        // figure below is what the take *found*. The format fields ride in the
        // same word 1, read under this lock because the mixer writes its bit —
        // and only under the switch, so a take with it off is one load as before.
        let words0 = context.get(0);
        let words1 = if begun.is_some() { context.get(1) } else { 0 };
        let size = (words0 >> 22) & 0x1f;
        // The ring's size as the title has it: a 0 is "not decodable yet"
        // (`step`), and the arithmetic below needs a span instead.
        let span = size.max(1);
        // The count is the title's: reduced first, so the sum stays small.
        let read_before = context.field(9, 0, 5) % span;
        let read = (read_before + blocks % span) % span;
        context.set_field(9, 0, 5, read);
        if blocks > 0 {
            context.set_field(1, 31, 1, 1);
        }
        taken.blocks += blocks as usize;
        taken.takes += 1;
        taken.partial_takes += u32::from(blocks < span);
        let timed = begun.map(|begun| {
            (
                begun,
                pack_ring(size, channels_of(words1), rate_of(words1)),
                // Whether the voice was in play at all: a take on a slot that
                // is not active has no deadline, because nothing is playing
                // there (`LARP_AUDIO_DEADLINE`).
                slot.state.load(Ordering::Acquire) != SLOT_INACTIVE,
                // What the take found waiting: a late take with the ring full
                // was the mixer's own absence, one with it empty was the
                // decoder's.
                held_blocks(size, words0 >> 27, read_before, words1 >> 31 == 1, blocks),
            )
        });
        drop(taken);
        if let Some((begun, ring, active, held)) = timed {
            take_done(begun, ring, active, held, slot, index);
        }
        wake_decoder();
    }

    /// Fill enabled contexts one block per round, releasing the voice's
    /// lock between blocks. Reuse the worker's list between passes.
    fn pump(&self, busy: &mut Vec<u32>) {
        if self.array == 0 {
            return;
        }
        let start = Instant::now();
        busy.clear();
        busy.extend((0..self.slots.len() as u32).filter(|&i| {
            self.slots[i as usize].state.load(Ordering::Acquire) != SLOT_INACTIVE
        }));
        let mut active = 0;
        let mut first = true;
        while !busy.is_empty() {
            busy.retain(|&index| {
                let Some(context) = self.context(index) else {
                    return false;
                };
                let slot = &self.slots[index as usize];
                let state = slot.state.load(Ordering::Acquire);
                if state == SLOT_INACTIVE {
                    return false;
                }
                if state == SLOT_DRAINED {
                    let ring = lock(&slot.ring);
                    if context.field(0, 20, 2) == 0 {
                        return false;
                    }
                    drop(ring);
                }
                let mut voice = lock(&slot.voice);
                let Some(voice) = &mut *voice else {
                    return false;
                };
                active += u32::from(first);
                let more = step(context, voice, &slot.ring);
                let next_state = if voice.ended && voice.pcm.is_empty() {
                    SLOT_DRAINED
                } else {
                    SLOT_ACTIVE
                };
                slot.state.store(next_state, Ordering::Release);
                more
            });
            first = false;
        }
        let took = start.elapsed();
        if took.as_millis() >= 4 {
            tracing::debug!(active, ms = took.as_millis(), "slow XMA decoding pass");
        }
    }
}

/// Decode and publish at most one output block. The mixer can advance its
/// read position throughout decoding; shared words are read from a snapshot.
fn step(context: Context, voice: &mut Voice, ring: &Mutex<Taken>) -> bool {
    let mut decoding = DecoderContext::new(context, ring);
    let size = decoding.field(0, 22, 5);
    if size == 0 || decoding.field(1, 31, 1) == 0 {
        return false;
    }
    // Preserve complete-block publication and the bounded empty-step guard
    // for skipped frames, input boundaries and malformed looping streams.
    for _ in 0..8 {
        if voice.pcm.len() >= SAMPLES_PER_BLOCK || !decode(&mut decoding, voice) {
            break;
        }
    }
    if voice.pcm.is_empty() || (voice.pcm.len() < SAMPLES_PER_BLOCK && !voice.ended) {
        return false;
    }
    // Keep our out-of-range ring-offset fix. Only the decoder moves this
    // write position; samples are ready before the ring lock is taken.
    let write = decoding.field(0, 27, 5) % size;
    let address = decoding.get(7) as usize + write as usize * BLOCK_BYTES;
    let Some(out) = heap_bytes(address as u32, BLOCK_BYTES) else {
        return false;
    };
    let take = voice.pcm.len().min(SAMPLES_PER_BLOCK);
    let (s0, s1) = voice.pcm.as_slices();
    let n0 = take.min(s0.len());
    let n1 = take - n0;
    let dst = out.as_chunks_mut::<2>().0;
    let mut peak = voice.trace.peak;
    for (dst_pair, &sample) in dst[..n0].iter_mut().zip(&s0[..n0]) {
        peak = peak.max(sample.saturating_abs());
        *dst_pair = sample.to_le_bytes();
    }
    for (dst_pair, &sample) in dst[n0..n0 + n1].iter_mut().zip(&s1[..n1]) {
        peak = peak.max(sample.saturating_abs());
        *dst_pair = sample.to_le_bytes();
    }
    if take < SAMPLES_PER_BLOCK {
        dst[take..].fill([0, 0]);
    }
    voice.trace.peak = peak;
    voice.pcm.drain(..take);
    voice.trace.produced += SAMPLES_PER_BLOCK / decoding.channels();
    publish(context, size, (write + 1) % size, ring);
    true
}

/// Recheck the live read position. A mixer read during decoding may have
/// freed room, so using the snapshot here could lose that update.
fn publish(context: Context, size: u32, write: u32, ring: &Mutex<Taken>) {
    let _ring = lock(ring);
    context.set_field(0, 27, 5, write);
    // Keep our read-offset wrap fix too: an out-of-range read block must
    // not leave a looping stream filling forever.
    if write == context.field(9, 0, 5) % size {
        context.set_field(1, 31, 1, 0);
    }
}

/// Decodes the next frame of the current input into `voice.pcm`; false
/// when there is nothing left to decode.
fn decode(context: &mut DecoderContext<'_>, voice: &mut Voice) -> bool {
    let valid = context.field(0, 20, 2);
    if voice.ended {
        // The title can refill either input while the context stays enabled.
        // Flush the previous tail once and leave the ring idle until a valid
        // buffer is published. The decoder resets its overlap when flushed.
        if valid == 0 {
            return false;
        }
        voice.ended = false;
        if context.field(2, 26, 5) == INPUT_INVALID {
            context.set_field(2, 26, 6, 0);
        }
    }
    let channels = context.channels();
    let mut current = context.field(4, 31, 1);
    if valid & (1 << current) == 0 {
        if valid & (1 << (1 - current)) == 0 {
            // Out of input: what the decoder carries goes to the overlap
            // buffer for the context after this one (the decoder keeps it
            // too, should the title refill this one); without a buffer, the
            // overlap tail, then nothing.
            if let Some(decoder) = &mut voice.decoder
                && !save_carry(context.words, decoder)
            {
                voice.scratch.clear();
                decoder.flush(&mut voice.scratch);
                voice.pcm.extend(&voice.scratch);
            }
            voice.ended = true;
            voice.trace.ended_ms = Some(voice.trace.since.elapsed().as_millis());
            context.set_field(2, 26, 5, INPUT_INVALID);
            context.set_field(2, 31, 1, 1);
            return !voice.pcm.is_empty();
        }
        current = 1 - current;
        context.set_field(4, 31, 1, current);
        context.set_field(2, 0, 26, 0);
    }
    let (address, packets) = match current {
        0 => (context.get(5), context.field(0, 0, 12)),
        _ => (context.get(6), context.field(1, 0, 12)),
    };
    let Some(data) = heap_bytes(address & !0x7ff, packets as usize * xma::PACKET_BYTES) else {
        context.set_field(0, 20 + current, 1, 0);
        return true;
    };
    let mut at = context.field(2, 0, 26) as usize;
    if at < 32 {
        at = 32 + xma::packet(data, 0).map_or(0, |p| p.first_frame_bit as usize);
    }
    let Some(frame) = xma::read_frame_into(data, at, &mut voice.frame_buf) else {
        // This input is used up.
        context.set_field(0, 20 + current, 1, 0);
        return true;
    };
    let decoder = voice.decoder.get_or_insert_with(|| xma::Decoder::new(channels, context.rate()));
    voice.scratch.clear();
    voice.trace.frames += 1;
    if let Err(e) = decoder.decode(&voice.frame_buf, frame.bits, &mut voice.scratch) {
        voice.trace.bad_frames += 1;
        if voice.trace.bad_frames <= 2 {
            tracing::debug!(
                at,
                bits = frame.bits,
                head = ?&voice.frame_buf[..voice.frame_buf.len().min(8)],
                %e,
                "XMA frame did not decode"
            );
        }
    }
    let mut next = frame.next.unwrap_or(0);
    let loops = context.field(0, 12, 8);
    let loop_end = context.field(4, 0, 26) as usize;
    let ends_loop = loop_end != 0
        && (frame.start == loop_end
            || (frame.start < loop_end && frame.next.is_none_or(|n| loop_end < n)));
    let looping = loops > 0 && ends_loop;
    if looping {
        let keep = (context.field(1, 12, 2) as usize + 1) * xma::SUBFRAME_SAMPLES * channels;
        voice.scratch.truncate(keep);
        next = context.field(3, 0, 26) as usize;
        if loops != 255 {
            context.set_field(0, 12, 8, loops - 1);
        }
    }
    // What is still to skip is this frame's (the stream's first, or a
    // loop's first when it is its last too).
    let skip = (voice.skip * channels).min(voice.scratch.len());
    voice.skip -= skip / channels;
    voice.pcm.extend(&voice.scratch[skip..]);
    if looping {
        // The loop's own skip is of its first frame, decoded next: not of
        // this one, its last.
        voice.skip = context.field(1, 17, 3) as usize * xma::SUBFRAME_SAMPLES;
    }
    if next == 0 {
        context.set_field(0, 20 + current, 1, 0);
    }
    context.set_field(2, 0, 26, next as u32);
    true
}

/// `LARP_XMA_DUMP=<dir>`: saves the context words (`<n>-<index>.ctx`)
/// and input buffer 0 (`.xma`) of the first 32 voices enabled, to test
/// the decoder on a title's streams outside the title.
#[cfg(feature = "diagnostics")]
fn dump_input(index: u32, context: ContextWords) {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let Some(dir) = std::env::var_os("LARP_XMA_DUMP") else {
        return;
    };
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if n >= 32 {
        return;
    }
    let dir = std::path::PathBuf::from(dir);
    let words: Vec<u8> = (0..16).flat_map(|w| context.get(w).to_le_bytes()).collect();
    let input = heap_bytes(
        context.get(5) & !0x7ff,
        context.field(0, 0, 12) as usize * xma::PACKET_BYTES,
    );
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(format!("{n:02}-{index}.ctx")), words);
    let _ = std::fs::write(dir.join(format!("{n:02}-{index}.xma")), input.unwrap_or_default());
}

/// The ms of `LARP_VOICE_LOG=<ms>`, shared with the Opus decoder's log.
#[cfg(feature = "diagnostics")]
pub(crate) fn voice_log_ms() -> Option<u128> {
    static MS: OnceLock<Option<u128>> = OnceLock::new();
    *MS.get_or_init(|| {
        std::env::var("LARP_VOICE_LOG")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&ms| ms > 0)
    })
}

/// `LARP_VOICE_LOG=<ms>`: every `ms`, a line per enabled voice with the
/// samples per channel decoded into its ring and taken from it by the title
/// since it was enabled. A voice heard while these stand still would hold a
/// lip sync clip that follows its play position.
#[cfg(feature = "diagnostics")]
fn voice_log(xma: &Xma) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let Some(ms) = voice_log_ms() else {
        return;
    };
    let mut last = lock(&LAST);
    if last.is_some_and(|t| t.elapsed().as_millis() < ms) {
        return;
    }
    *last = Some(Instant::now());
    drop(last);
    for (index, slot) in xma.slots.iter().enumerate() {
        if slot.state.load(Ordering::Acquire) == SLOT_INACTIVE {
            continue;
        }
        let Some(context) = xma.context(index as u32) else {
            continue;
        };
        let voice = lock(&slot.voice);
        let Some(voice) = voice.as_ref() else {
            continue;
        };
        let (taken, words) = {
            let ring = lock(&slot.ring);
            (*ring, context.snapshot(&ring))
        };
        let taken = taken.blocks * SAMPLES_PER_BLOCK / words.channels();
        tracing::info!(
            index,
            ms = voice.trace.since.elapsed().as_millis(),
            produced = voice.trace.produced,
            taken,
            read_bit = words.field(2, 0, 26),
            ended = voice.ended,
            "XMA voice position"
        );
    }
}

/// Starts the decoding thread on the first enabled voice, and has it fill
/// rings now: a voice just enabled or read from. The thread runs at
/// `LARP_XMA_PRIORITY=<-2..2>` (not given: above normal). The GPU's
/// helper and submission threads run above normal too
/// (`LARP_HELPER_PRIORITY=1`), and on a CPU of 8 cores their ten-odd
/// threads starved the decoder: a voice's output ring ran dry under a
/// submission's load and the audio lagged and stuttered (#1970). At the
/// helpers' level it takes its turn again; a user of many cores who
/// rather keeps the decoder out of the way of everything sets 0. If the
/// thread does not start, the log says so and there is nothing to wake.
fn wake_decoder() {
    static DECODER: OnceLock<Option<std::thread::Thread>> = OnceLock::new();
    static PARKED: AtomicBool = AtomicBool::new(false);
    static DIRTY: AtomicBool = AtomicBool::new(false);
    let Some(thread) = DECODER.get_or_init(|| {
        let priority = std::env::var("LARP_XMA_PRIORITY")
            .ok()
            .and_then(|v| v.trim().parse::<i32>().ok())
            .map_or(1, |p| p.clamp(-2, 2));
        tracing::info!(priority, "XMA decoder: thread (LARP_XMA_PRIORITY)");
        decoder_thread(std::thread::Builder::new()
            .name("larp XMA decoder".into())
            .spawn(move || {
                // This Rust-owned worker bypasses the title CreateThread hook.
                // Apply the same opt-in mode before its first decode.
                super::placement::apply_thread_denormal_mode();
                #[cfg(windows)]
                if priority != 0 {
                    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority};
                    // SAFETY: this thread's own priority.
                    unsafe { SetThreadPriority(GetCurrentThread(), priority) };
                }
                let mut busy = Vec::new();
                loop {
                    DIRTY.store(false, Ordering::SeqCst);
                    #[cfg(feature = "diagnostics")]
                    voice_log(&xma());
                    xma().pump(&mut busy);
                    if DIRTY.load(Ordering::Acquire) {
                        continue;
                    }
                    PARKED.store(true, Ordering::SeqCst);
                    if !DIRTY.load(Ordering::SeqCst) {
                        // A 256-byte output block lasts 2.7 ms at 48 kHz mono.
                        std::thread::park_timeout(std::time::Duration::from_millis(2));
                    }
                    PARKED.store(false, Ordering::Release);
                }
            }))
    }) else {
        return;
    };
    DIRTY.store(true, Ordering::SeqCst);
    if PARKED.load(Ordering::SeqCst) && PARKED.swap(false, Ordering::AcqRel) {
        thread.unpark();
    }
}

/// The decoder thread `spawned`, if it started. One that did not start is
/// logged, and nothing takes its place: it used to be the calling thread,
/// which never decodes, so every XMA voice stayed silent without a word.
fn decoder_thread<T>(
    spawned: std::io::Result<std::thread::JoinHandle<T>>,
) -> Option<std::thread::Thread> {
    match spawned {
        Ok(handle) => Some(handle.thread().clone()),
        Err(error) => {
            tracing::error!(%error, "XMA decoder thread did not start: XMA voices stay silent");
            None
        }
    }
}

/// Runs an XMA command; false for one this does not know.
fn xma_command(command: u32, word: impl Fn(usize) -> Option<u32>) -> bool {
    let xma = xma();
    match command {
        ENABLE_XMA => xma.enable(word(0).unwrap_or(u32::MAX)),
        DISABLE_XMA => xma.disable(word(0).unwrap_or(u32::MAX)),
        ENABLE_XMAS | DISABLE_XMAS => {
            for i in 0..xma.slots.len() as u32 {
                if word(i as usize / 32).unwrap_or(0) & (1 << (i % 32)) != 0 {
                    match command {
                        ENABLE_XMAS => xma.enable(i),
                        _ => xma.disable(i),
                    }
                }
            }
        }
        ADVANCE_XMA_READ => xma.advance_read(word(0).unwrap_or(u32::MAX), word(1).unwrap_or(0)),
        _ => return false,
    }
    true
}

// The mixer's deadline (`LARP_AUDIO_DEADLINE`).
//
// The title's mixer takes audio out of each voice's output ring with
// `ADVANCE_XMA_READ` (`Xma::advance_read`), and every take is an audio feed.
// The buffer behind it is the ring the take came from: `size` output blocks of
// 256 bytes, 16-bit samples, 128 samples a block across the voice's channels,
// at the voice's own rate (24, 32, 44.1 or 48 kHz — word 1's bits). Its
// duration at that format, `size x 128 / channels / rate` seconds, is how long
// that buffer plays without a refill, so a take that arrives longer after **that
// voice's** take before it than the ring lasts has let the buffer the mixer
// reads run out. That is the deadline here, and it is derived from the title's
// own context words and nothing else — not chosen. The voice's own gap is what
// is judged, because one starved voice is what a crackle is and a dozen other
// voices' takes would hide it.
//
// The gap is only a deadline for a voice that was **playing**. A ring drains
// only when the mixer takes from it, so between two takes of one voice the
// buffer is only ever refilled and its read/write words cannot say whether
// anything was playing; the mixer's own clock can. Every voice in play is fed
// from the mixer's takes, so a stop of the mixer leaves all of them together
// and their rings run out together, while a voice the mixer kept serving others
// past for longer than its ring was not being mixed — paused, muted, abandoned —
// and had no deadline to miss. Such a take is counted apart, `N of them to
// voices out of play`, and judges nothing (the first real reading counted 190 of
// 600 takes a second late off gaps of seconds against a 92 ms ring: idle voices,
// not starved ones). The test is [`in_play`]: the wait the mixer's own absence
// cannot account for must be within the ring.
//
// A second figure is kept beside it and not judged: the longest gap between
// **any** two takes, the mixer's own progress. That is the blocked-worker
// figure — a mixer stopped inside a host call for a second moves it even when
// every voice's take is in time against its ring — and it is printed apart from
// the late count so the two cannot be read as one.
//
// `LARP_AUDIO_DEADLINE` answers three questions from one line a second: the
// longest gap between two takes and how many takes missed their own voice's
// deadline, what the layer was doing at the worst of them (whether a submission
// was in flight, on which thread, how long it had been open), and the window's
// own totals (takes, late takes, the mixer's longest gap, the microseconds the
// take path held). A run's crackle against these figures is a measurement;
// without them the blocked-worker reading is a hypothesis.
//
// Two witnesses the first reading of this line lacked:
//
// **Whose thread takes.** The take is the **title's** call into us
// (`AcpHalSubmit`), so a late take is a title thread that did not arrive, not a
// decoder of ours that did not run — measured on 2026-12-13, every take came
// from thread 484, a title thread-pool thread (start `larp-image-…dll+0x2215ea0`)
// the title had raised to priority 15, and Wine gives a Windows priority 15 the
// same Linux nice (0) as everything else in the process, so nothing of ours can
// raise it and lowering ours cannot lose it its slot. The first take names the
// thread `title: mixes` so a line and the stall's dump say which thread it is
// without a start address to compare.
//
// **Which side was late.** `held_blocks` reads, at each late take, what the
// decoder had published past the read position the take came from. A take that
// missed its ring with the ring full was the mixer's own absence; one that found
// it empty was the decoder's (`LARP_XMA_PRIORITY`'s question, and the only one
// of the two switches that can touch this).
//
// Nothing in the take path allocates, formats or locks: a take under the
// switch reads the clock twice and makes a handful of relaxed atomic stores,
// and a take with the switch off is one relaxed load and no clock. The line is
// built on the reporting tick (`larp_gpu::on_second`), which is where the
// formatting, the two thread names and the lookups belong. It prints at INFO
// in every build, release included: an instrument that cannot print in a
// release run is not one.

/// The window's figures since the last line, and the state one take leaves for
/// the next: when any voice was last taken from, when this voice was, and which
/// ring the take came from.
static FEEDS: AtomicU64 = AtomicU64::new(0);
static LATE_TAKES: AtomicU64 = AtomicU64::new(0);
/// Takes that came to a voice out of play: longer after that voice's take
/// before it than its ring holds, while the mixer was serving other voices
/// throughout. Nothing was draining that ring, so there is no miss in it
/// ([`in_play`]); counted so a window says what it did not judge.
static IDLE_TAKES: AtomicU64 = AtomicU64::new(0);
/// The longest gap between **any** two takes: the mixer's own progress, which
/// is the blocked-worker figure — a mixer stopped for a second shows here even
/// when every voice's take is in time against its own ring.
static MIXER_GAP_US: AtomicU64 = AtomicU64::new(0);
static TAKE_PATH_US: AtomicU64 = AtomicU64::new(0);
/// No take yet, in [`deadline_now_us`]'s microseconds.
const NEVER: u64 = u64::MAX;
/// When any voice was last taken from (the mixer's clock, [`MIXER_GAP_US`]'s).
static LAST_TAKE_US: AtomicU64 = AtomicU64::new(NEVER);
/// The ring the last take came from ([`pack_ring`]): what "late" would have
/// meant in a window that missed nothing.
static LAST_RING: AtomicU64 = AtomicU64::new(0);
/// Whether a take has been seen at all: a window of none keeps printing once
/// one has (a mixer that stopped is the reading), and nothing prints before
/// audio starts.
static TAKES_EVER: AtomicBool = AtomicBool::new(false);

/// The worst late take of the window — its gap, the ring and voice it took from,
/// the thread that took it and what the layer's submitting thread was doing
/// then. The gap is written last and read first, so a reader that sees one sees
/// the rest of its record; two mixers racing may leave the later take's figures
/// beside the earlier gap in one window, which is a window's worth of error in
/// an instrument and nothing on the take path.
static WORST_GAP_US: AtomicU64 = AtomicU64::new(0);
static WORST_RING: AtomicU64 = AtomicU64::new(0);
static WORST_VOICE: AtomicU64 = AtomicU64::new(0);
static WORST_THREAD: AtomicU64 = AtomicU64::new(0);
static WORST_PHASE: AtomicU64 = AtomicU64::new(0);
static WORST_LISTS: AtomicU64 = AtomicU64::new(0);
static WORST_OPEN_US: AtomicU64 = AtomicU64::new(0);
static WORST_SUBMITTER: AtomicU64 = AtomicU64::new(0);
/// The blocks the least-fed **late** take of the window found waiting, with its
/// ring ([`held_words`]): no late take, `u64::MAX`. The figure that says which
/// side was late — a full ring at a late take is the mixer's own absence, an
/// empty one is the decoder's.
static MIN_LATE_HELD: AtomicU64 = AtomicU64::new(u64::MAX);

/// A window of takes, as the line prints it: the figures the take path
/// counted, the last ring's format, how long ago the last take was, and the
/// worst late take with the two threads it names. Read and reset on the
/// reporting tick, so the line is built there and nowhere else
/// ([`deadline_line`]).
#[derive(Debug)]
struct DeadlineWindow {
    feeds: u64,
    late: u64,
    /// Takes that came to a voice out of play (a disabled slot, or one the mixer
    /// was serving others past for longer than its ring): no miss in them, and
    /// printed so a window says what it did not judge.
    idle: u64,
    mixer_gap_us: u64,
    path_us: u64,
    last_ring: u64,
    last_take_ago_ms: Option<f64>,
    /// The fewest blocks a late take found waiting, with its ring's blocks
    /// (`held_blocks`): `None` for a window with nothing late. A late take that
    /// found the ring full is the mixer's own absence; one that found it empty
    /// is the decoder's.
    held: Option<(u32, u32)>,
    worst: Option<WorstTake>,
}

/// The worst late take of a window: the gap that missed, the ring and voice it
/// missed on, and the layer's state at that moment with its thread named.
#[derive(Debug)]
struct WorstTake {
    gap_us: u64,
    ring: u64,
    /// Its index in the context array: the ring's format is the same across a
    /// dozen voices, so the index is what names the voice that was late.
    index: u32,
    thread: u32,
    thread_name: String,
    submitting: larp_gpu::SubmissionState,
    submitter_name: String,
}

/// Whether the mixer's takes are timed and the line printed
/// (`LARP_AUDIO_DEADLINE`), read once; a test may force it either way.
fn deadline_on() -> bool {
    #[cfg(test)]
    match DEADLINE_ON_TEST.load(Ordering::Relaxed) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| env_switch_on("LARP_AUDIO_DEADLINE"))
}

/// 0: the environment's, 1: on, 2: off (tests only).
#[cfg(test)]
static DEADLINE_ON_TEST: AtomicU8 = AtomicU8::new(0);

#[cfg(test)]
fn set_deadline_on_for_test(on: Option<bool>) {
    DEADLINE_ON_TEST.store(
        match on {
            Some(true) => 1,
            Some(false) => 2,
            None => 0,
        },
        Ordering::Relaxed,
    );
}

/// The clock the gap is measured on: microseconds since the first instrumented
/// take, one `Instant` for the process (`larp_gpu`'s `now_us` is its own, and
/// this figure is never put beside one of those).
fn deadline_now_us() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_micros() as u64
}

/// This thread, as the log's lines name threads.
fn thread_of_this() -> u32 {
    // SAFETY: a plain query.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

/// How long a voice's output ring holds at the voice's own format, in
/// microseconds: `blocks` output blocks of [`SAMPLES_PER_BLOCK`] interleaved
/// samples across `channels` channels, at `rate` Hz. The deadline a take is
/// judged against (`LARP_AUDIO_DEADLINE`).
///
/// 0 when there is nothing to derive one from — no ring, no channels, no rate —
/// and [`late`] treats a 0 deadline as judging nothing, so a voice whose format
/// could not be read cannot report a miss it did not measure.
fn ring_us(blocks: u32, channels: usize, rate: u32) -> u64 {
    if blocks == 0 || channels == 0 || rate == 0 {
        return 0;
    }
    u64::from(blocks) * SAMPLES_PER_BLOCK as u64 * 1_000_000 / (channels as u64 * u64::from(rate))
}

/// Whether a take was one its voice's deadline can answer for: a voice the
/// mixer was actually playing.
///
/// The ring only drains when the mixer takes from it, so between two takes of
/// one voice the buffer is only ever refilled — its read and write words cannot
/// witness play. What can is the mixer's own clock: **every voice in play is fed
/// from the mixer's takes**, so a stop of the mixer leaves every one of them and
/// their rings play out together, while a voice the mixer kept serving others
/// past its ring was not being mixed at all — a paused, muted or abandoned
/// voice, whose ring nothing was draining.
///
/// So: the wait the mixer's own absence cannot account for (`gap` minus the
/// mixer's gap at this take) must be within the ring. Within it, the mixer was
/// taking no slower than the ring can bear, and a take past the ring is the
/// mixer's stop; beyond it, the mixer was taking from other voices at its own
/// cadence and not from this one, and this take is not a miss.
fn in_play(voice_gap_us: u64, mixer_gap_us: Option<u64>, deadline_us: u64) -> bool {
    voice_gap_us.saturating_sub(mixer_gap_us.unwrap_or(0)) <= deadline_us
}

/// Whether a take `gap_us` after the take before it missed the deadline: the
/// ring it takes from had played out. A deadline of 0 judges nothing.
fn late(gap_us: u64, deadline_us: u64) -> bool {
    deadline_us != 0 && gap_us > deadline_us
}

/// A ring in one word, as the line and the deadline need it: the blocks (bits
/// 0-5), the channels (8-15) and the rate (16-31).
fn pack_ring(blocks: u32, channels: usize, rate: u32) -> u64 {
    u64::from(blocks & 0x3f) | (channels as u64 & 0xff) << 8 | u64::from(rate) << 16
}

/// The blocks a take found waiting in its ring: the decoder's published write
/// position (`write`, word 0's bits 27-31) less the read position it took from,
/// modulo the ring's `size`. Both are the title's own words, read under the ring
/// lock; a ring with no size has nothing published and reads 0, and a *late*
/// take's figure is what the line reads — a full ring at a late take is the
/// mixer's own absence, an empty one is the decoder's (`LARP_AUDIO_DEADLINE`).
///
/// A ring that is **full** puts its write position back on the read position,
/// which is exactly what an empty one reads: `publish` clears the writable bit
/// when it catches up (`write == read`) and `advance_read` sets it again, so
/// `writable` — the bit the take found, before it set it — says which of the two
/// this is, and a full ring is the `size` it holds rather than the 0 it would
/// otherwise misreport.
///
/// The bit alone would also read a ring nothing was ever published into as full,
/// so the take's own `took` (the blocks the title asked it to advance by) has the
/// last word: a take that took nothing found nothing to take, and that is the
/// decoder's silence, not a full ring.
fn held_blocks(size: u32, write: u32, read: u32, writable: bool, took: u32) -> u32 {
    if size == 0 {
        return 0;
    }
    let held = (write % size + size - read % size) % size;
    if held == 0 && !writable && took > 0 {
        return size;
    }
    held
}

/// A late take's [`held_blocks`] with the ring it was taken from, in the one
/// word the window keeps its least: the held count in the high half, so
/// [`AtomicU64::fetch_min`] is a minimum over the figure the line prints and a
/// reader can never pair one take's count with another's ring.
fn held_words(held: u32, ring: u64) -> u64 {
    u64::from(held) << 32 | ring
}

fn unpack_ring(ring: u64) -> (u32, usize, u32) {
    (
        (ring & 0x3f) as u32,
        ((ring >> 8) & 0xff) as usize,
        ((ring >> 16) & 0xffff) as u32,
    )
}

/// [`ring_us`] of a packed ring.
fn deadline_of(ring: u64) -> u64 {
    let (blocks, channels, rate) = unpack_ring(ring);
    ring_us(blocks, channels, rate)
}

/// A ring and its format as the line names them: `4 blocks of 128 samples at
/// 48 kHz stereo`. Pure, so the deadline a run was judged against can be read
/// off the words without a title.
fn ring_words(ring: u64) -> String {
    let (blocks, channels, rate) = unpack_ring(ring);
    let layout = match channels {
        1 => "mono".to_string(),
        2 => "stereo".to_string(),
        n => format!("{n} channels"),
    };
    format!(
        "{blocks} blocks of {SAMPLES_PER_BLOCK} samples at {} kHz {layout}",
        rate as f64 / 1000.0
    )
}

/// `thread`'s words for a line — `, on thread 740 "title: submits"`, or without
/// the name when it has none, and nothing at all for thread 0 (no thread).
fn thread_words(thread: u32, name: &str) -> String {
    match (thread, name.is_empty()) {
        (0, _) => String::new(),
        (id, true) => format!(", on thread {id}"),
        (id, false) => format!(", on thread {id} \"{name}\""),
    }
}

/// The moment a take begins — for the gap to the take before it and the take
/// path's own time — or `None` when the switch is off: one relaxed load, and
/// no clock read.
fn take_begun() -> Option<u64> {
    deadline_on().then(deadline_now_us)
}

/// Notes the take that began at `begun_us`, for the voice `slot` (`index` in
/// the context array), the ring it took from (packed, [`pack_ring`]) and
/// whether that slot was active at the take. Two gaps come of one take: this
/// voice's, which is judged against the ring ([`take_window`]'s late count), and
/// the mixer's — the time since **any** voice was taken from — which is the
/// blocked-worker figure. The audio path's whole cost under the switch: one
/// clock read, and relaxed atomic stores. No lock, no allocation, no
/// formatting.
fn take_done(begun_us: u64, ring: u64, active: bool, held: u32, slot: &Slot, index: u32) {
    let now = deadline_now_us();
    let voice = slot.last_take_us.swap(now, Ordering::Relaxed);
    let mixer = LAST_TAKE_US.swap(now, Ordering::Relaxed);
    let gap = |previous: u64| (previous != NEVER).then(|| now.saturating_sub(previous));
    note_feed(gap(voice), gap(mixer), ring, now.saturating_sub(begun_us), index, active, held);
}

/// Counts one take into the window: the voice's gap to that voice's take before
/// it and the mixer's gap to any voice's (both `None` for a first), the ring it
/// took from, the microseconds it held, and which voice it was — and whether the
/// slot was active then.
///
/// A take past its ring's deadline is late only when the voice was in play
/// ([`in_play`]): when the mixer's own absence accounts for the wait, or when it
/// falls within the ring the mixer's cadence allows. A take on a voice out of
/// play — a disabled slot, or one the mixer was serving others past for longer
/// than its ring — is counted apart and judges nothing: nothing was draining
/// that ring, so it had no deadline to miss. The worst late take keeps the
/// layer's state, read as four relaxed loads ([`larp_gpu::submission`]) — the
/// one question a blocked worker's crackle turns on.
///
/// The voice's gap is the one judged, not the mixer's: with fifteen voices
/// taken in a pass the mixer's own gap is a fraction of a millisecond, and it is
/// only the bound the voice's wait is read against.
fn note_feed(
    voice_gap_us: Option<u64>,
    mixer_gap_us: Option<u64>,
    ring: u64,
    path_us: u64,
    index: u32,
    active: bool,
    held: u32,
) {
    FEEDS.fetch_add(1, Ordering::Relaxed);
    if !TAKES_EVER.load(Ordering::Relaxed) {
        // The first take names the thread that makes them: the mixer is the
        // **title's** thread (`AcpHalSubmit` is the title's call into us), and a
        // line that says `on thread 484 "title: mixes"` is a release log's own
        // witness of whose thread a late take was — the stall's thread dump then
        // prints its name, start and priority beside it. Once per process, and
        // `name_this_thread` is a no-op on the thread after its own first call.
        larp_gpu::name_this_thread("title: mixes");
        TAKES_EVER.store(true, Ordering::Relaxed);
    }
    TAKE_PATH_US.fetch_add(path_us, Ordering::Relaxed);
    // The ring a window of no late take names its deadline from: the last one
    // any take came from, which crosses a window's edge like the last take.
    LAST_RING.store(ring, Ordering::Relaxed);
    if let Some(gap_us) = mixer_gap_us {
        MIXER_GAP_US.fetch_max(gap_us, Ordering::Relaxed);
    }
    let Some(gap_us) = voice_gap_us else {
        return;
    };
    let deadline = deadline_of(ring);
    if deadline == 0 {
        // Nothing to judge it against: the ring's words could not be read, and
        // the line says so rather than counting this take as anything.
        return;
    }
    if !active || !in_play(gap_us, mixer_gap_us, deadline) {
        IDLE_TAKES.fetch_add(1, Ordering::Relaxed);
        return;
    }
    if !late(gap_us, deadline) {
        return;
    }
    LATE_TAKES.fetch_add(1, Ordering::Relaxed);
    // The blocks this late take found waiting, kept as the window's least: a
    // minimum over the high half of one word, so the figure and its ring are
    // never a pair from two takes.
    MIN_LATE_HELD.fetch_min(held_words(held, ring), Ordering::Relaxed);
    // The worst late take of the window, raised only by a larger gap, and the
    // gap is the record's publication: the figures are written before it and a
    // reader takes the gap first (`take_window`). Two mixers that race are
    // resolved by the compare and swap, and the loser leaves its figures for
    // the winner's gap — the one limit this has without a seqlock, worth a
    // window's figures only when two takes stamp in the same few instructions.
    let mut current = WORST_GAP_US.load(Ordering::Relaxed);
    while gap_us > current {
        let submitting = larp_gpu::submission();
        WORST_RING.store(ring, Ordering::Relaxed);
        WORST_VOICE.store(u64::from(index), Ordering::Relaxed);
        WORST_THREAD.store(u64::from(thread_of_this()), Ordering::Relaxed);
        WORST_PHASE.store(submitting.phase, Ordering::Relaxed);
        WORST_LISTS.store(submitting.lists, Ordering::Relaxed);
        WORST_OPEN_US.store(submitting.open_us, Ordering::Relaxed);
        WORST_SUBMITTER.store(u64::from(submitting.thread), Ordering::Relaxed);
        match WORST_GAP_US.compare_exchange_weak(
            current,
            gap_us,
            Ordering::AcqRel,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(raised) => current = raised,
        }
    }
}

/// The window's figures, taken and reset, with the two threads it names looked
/// up: the reporting tick's work, never the take path's.
///
/// The gap is the record's publication, so it is read **first**, then the
/// figures, and the gap is cleared by a compare and swap: a record a newer take
/// stamps while the tick is reading it fails that swap, and is left whole for
/// the next window instead of being printed with another take's figures. The
/// residual limit, without a seqlock: a tick that wins the swap can still print
/// the figures of a take that stamped between its load and its compare and
/// swap — a window's worth of error, in an instrument, on the tick's thread.
fn take_window() -> DeadlineWindow {
    let feeds = FEEDS.swap(0, Ordering::Relaxed);
    let late = LATE_TAKES.swap(0, Ordering::Relaxed);
    let idle = IDLE_TAKES.swap(0, Ordering::Relaxed);
    let mixer_gap_us = MIXER_GAP_US.swap(0, Ordering::Relaxed);
    let path_us = TAKE_PATH_US.swap(0, Ordering::Relaxed);
    let held = match MIN_LATE_HELD.swap(u64::MAX, Ordering::Relaxed) {
        u64::MAX => None,
        word => Some(((word >> 32) as u32, unpack_ring(word).0)),
    };
    let last_ring = LAST_RING.load(Ordering::Relaxed);
    let last_take_ago_ms = match LAST_TAKE_US.load(Ordering::Relaxed) {
        NEVER => None,
        at => Some(deadline_now_us().saturating_sub(at) as f64 / 1000.0),
    };
    // The claim first; the figures only if the claim is still this one at the
    // end of the read.
    let gap_us = WORST_GAP_US.load(Ordering::Acquire);
    let worst = if gap_us == 0 {
        None
    } else {
        let ring = WORST_RING.load(Ordering::Relaxed);
        let index = WORST_VOICE.load(Ordering::Relaxed) as u32;
        let thread = WORST_THREAD.load(Ordering::Relaxed) as u32;
        let submitter = WORST_SUBMITTER.load(Ordering::Relaxed) as u32;
        let submitting = larp_gpu::SubmissionState {
            phase: WORST_PHASE.load(Ordering::Relaxed),
            lists: WORST_LISTS.load(Ordering::Relaxed),
            open_us: WORST_OPEN_US.load(Ordering::Relaxed),
            thread: submitter,
        };
        // A newer take's gap in place of this one: not this window's to print.
        WORST_GAP_US
            .compare_exchange(gap_us, 0, Ordering::AcqRel, Ordering::Relaxed)
            .ok()
            .map(|_| WorstTake {
                gap_us,
                ring,
                index,
                thread,
                thread_name: larp_gpu::thread_name(thread),
                submitting,
                submitter_name: larp_gpu::thread_name(submitter),
            })
    };
    DeadlineWindow {
        feeds,
        late,
        idle,
        mixer_gap_us,
        path_us,
        last_ring,
        last_take_ago_ms,
        held,
        worst,
    }
}

/// The line (`LARP_AUDIO_DEADLINE`), printed once a second beside the frame
/// line's own lines (`larp_gpu::on_second`), at INFO in every build: the
/// window's takes and how many missed the deadline their voice's ring implies,
/// how many came to a voice out of play (takes that had no deadline to answer
/// for), the longest gap between any two takes (the mixer's own progress), the
/// microseconds the take path held, the fewest blocks a late take found waiting
/// in its ring (which side was late), and — for the worst late take — the voice,
/// ring and thread it missed on and what the layer's submitting thread was doing
/// at that moment. Pure, so the three shapes can be read without a title.
///
/// A window with no take keeps printing once one has been seen, with how long
/// ago it was: a mixer that has stopped is the reading this line exists for. A
/// window with nothing late still names the deadline the last take implied — or
/// says the ring could not be read, in which case nothing was judged — so a quiet
/// line cannot be mistaken for an instrument that never armed.
fn deadline_line(seconds: f64, window: &DeadlineWindow) -> String {
    let ms = |us: u64| us as f64 / 1000.0;
    let head = format!("audio deadline (LARP_AUDIO_DEADLINE), last {seconds:.1} s");
    if window.feeds == 0 {
        return match window.last_take_ago_ms {
            Some(ago) => format!("{head}: no take in the window; the last was {ago:.1} ms ago"),
            None => format!("{head}: no take in the window"),
        };
    }
    let missed = match window.late {
        0 => "none late for their voice".to_string(),
        n => format!("{n} late for their voice"),
    };
    let mut text = format!(
        "{head}: {} mixer takes, {missed}, {} of them to voices out of play, the longest gap between \
         two takes {:.1} ms; {:.2} ms in the take path",
        window.feeds,
        window.idle,
        ms(window.mixer_gap_us),
        ms(window.path_us)
    );
    // Which side was late, when anything was: the blocks the least-fed late
    // take found waiting. Full rings at late takes are the mixer's own absence
    // — the title's thread, which no switch of ours reaches — and an empty one
    // is the decoder's (`LARP_XMA_PRIORITY`'s question).
    if let Some((held, of)) = window.held {
        text.push_str(&format!(
            "; the fewest blocks any late take found waiting in its ring: {held} of {of}"
        ));
    }
    let Some(worst) = &window.worst else {
        let deadline = deadline_of(window.last_ring);
        if deadline == 0 {
            text.push_str(
                "; the ring of the last take could not be read, so no take was judged against a \
                 deadline",
            );
        } else {
            text.push_str(&format!(
                "; late would mean past {:.1} ms: the ring of the last take, {}",
                ms(deadline),
                ring_words(window.last_ring)
            ));
        }
        return text;
    };
    let taker = thread_words(worst.thread, &worst.thread_name);
    let submitter = thread_words(worst.submitting.thread, &worst.submitter_name);
    text.push_str(&format!(
        "; the worst late take is a gap of {:.1} ms against {:.1} ms (the ring it took from: \
         {}) on voice {}{taker}, and the layer then: {}{submitter}",
        ms(worst.gap_us),
        ms(deadline_of(worst.ring)),
        ring_words(worst.ring),
        worst.index,
        larp_gpu::submission_words(
            worst.submitting.phase,
            worst.submitting.lists,
            ms(worst.submitting.open_us),
        ),
    ));
    text
}

/// When the last line was printed: the window's own length, so a line is not
/// labelled "last 1.0 s" when the first one comes after a minute of loading.
/// Seeded where the instrument starts ([`deadline_start`]).
static REPORTED_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// Prints the line, once a second, and does nothing at all with the switch off.
fn deadline_report() {
    if !deadline_on() {
        return;
    }
    let seconds = {
        let mut last = lock(&REPORTED_AT);
        let seconds = last.as_ref().map_or(1.0, |t| t.elapsed().as_secs_f64());
        *last = Some(Instant::now());
        seconds
    };
    let window = take_window();
    if window.feeds == 0 && !TAKES_EVER.load(Ordering::Relaxed) {
        return;
    }
    tracing::info!("{}", deadline_line(seconds, &window));
}

/// Starts the instrument once: registers the line with the frame line's
/// reports, seeds the window's clock, and says at INFO that the switch took —
/// an instrument whose arming a release log cannot show is not one (three in
/// this tree could not print).
fn deadline_start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if !deadline_on() {
            return;
        }
        *lock(&REPORTED_AT) = Some(Instant::now());
        larp_gpu::on_second(deadline_report);
        tracing::info!(
            "audio deadline: every mixer take is timed against the ring it takes from, and a take \
             later than its own voice's ring is late only when the mixer's own absence is what \
             carried it there — a voice the mixer was serving others past is out of play, not \
             starved (LARP_AUDIO_DEADLINE); one line a second, the fewest blocks a late take found \
             waiting say which side was late, and the first take names the thread that makes them"
        );
    });
}

/// Clears the instrument's globals for one test (they are the process's).
#[cfg(test)]
fn reset_deadline_for_test() {
    DEADLINE_ON_TEST.store(0, Ordering::Relaxed);
    *lock(&REPORTED_AT) = None;
    FEEDS.store(0, Ordering::Relaxed);
    LATE_TAKES.store(0, Ordering::Relaxed);
    IDLE_TAKES.store(0, Ordering::Relaxed);
    MIXER_GAP_US.store(0, Ordering::Relaxed);
    TAKE_PATH_US.store(0, Ordering::Relaxed);
    LAST_TAKE_US.store(NEVER, Ordering::Relaxed);
    LAST_RING.store(0, Ordering::Relaxed);
    TAKES_EVER.store(false, Ordering::Relaxed);
    WORST_GAP_US.store(0, Ordering::Relaxed);
    WORST_RING.store(0, Ordering::Relaxed);
    WORST_VOICE.store(0, Ordering::Relaxed);
    WORST_THREAD.store(0, Ordering::Relaxed);
    WORST_PHASE.store(0, Ordering::Relaxed);
    WORST_LISTS.store(0, Ordering::Relaxed);
    WORST_OPEN_US.store(0, Ordering::Relaxed);
    WORST_SUBMITTER.store(0, Ordering::Relaxed);
    MIN_LATE_HELD.store(u64::MAX, Ordering::Relaxed);
}

/// The instrument's globals are the process's: tests of them run one at a time.
#[cfg(test)]
static DEADLINE_TESTS: Mutex<()> = Mutex::new(());

// The audio coprocessor.

const LOAD_FLOWGRAPH: u32 = 1;
const REGISTER_MESSAGES: u32 = 2;
const UNREGISTER_MESSAGES: u32 = 3;

const FLOWGRAPH_COMPLETED: u32 = 0x02;
const COMMAND_COMPLETED: u32 = 0x10;
const DISCONNECTED: u32 = 0x80;

/// Flowgraphs the title asked us to load. We acknowledge these requests but
/// do not execute the SHAPE graph yet; report each ID once so silent voices
/// can be tied to the missing host-side processing without flooding the log.
static SEEN_FLOWGRAPHS: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());

fn should_report_flowgraph(seen: &mut BTreeSet<u32>, flowgraph: u32) -> bool {
    seen.insert(flowgraph)
}

/// Audio frames of 128 samples at 48 kHz.
const FRAMES_PER_SECOND: u64 = 375;

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct Message {
    kind: u32,
    dropped: u32,
    usec: u32,
    data: [u8; 16],
}

struct State {
    connected: bool,
    /// Message kinds the title registered for.
    mask: u32,
    messages: VecDeque<Message>,
    /// Queue size given to `connect`.
    capacity: usize,
    /// Messages lost to a full queue since the last one queued.
    dropped: u32,
    since: Instant,
}

impl State {
    fn usec(&self) -> u64 {
        self.since.elapsed().as_micros() as u64
    }

    fn frame(&self) -> u32 {
        (self.usec() * FRAMES_PER_SECOND / 1_000_000) as u32
    }

    /// Queues a registered message; a full queue drops it and counts it in
    /// the next one that fits.
    fn post(&mut self, kind: u32, data: &[u8]) {
        if self.mask & kind == 0 {
            return;
        }
        if self.messages.len() >= self.capacity {
            self.dropped = self.dropped.saturating_add(1);
            tracing::debug!(kind, dropped = self.dropped, "coprocessor message dropped");
            return;
        }
        let mut message = Message {
            kind,
            dropped: std::mem::take(&mut self.dropped),
            usec: self.usec() as u32,
            data: [0; 16],
        };
        message.data[..data.len()].copy_from_slice(data);
        self.messages.push_back(message);
    }
}

/// The interface object: its method table, then our state.
#[repr(C)]
pub struct Acp {
    vtable: &'static AcpMethods,
    state: Mutex<State>,
}

/// Past the methods we know: a newer title's.
extern "system" fn beyond<const SLOT: usize>(_: *mut Acp) -> HRESULT {
    tracing::warn!(
        slot = format_args!("{SLOT:#x}"),
        "audio coprocessor method not implemented"
    );
    E_NOTIMPL
}

#[repr(C)]
struct AcpMethods {
    connect: extern "system" fn(*mut Acp, u32, u32) -> HRESULT,
    disconnect: extern "system" fn(*mut Acp) -> HRESULT,
    submit: extern "system" fn(*mut Acp, u32, u64, u32, *const c_void, u32) -> HRESULT,
    pop_message: extern "system" fn(*mut Acp, *mut Message) -> bool,
    message_count: extern "system" fn(*mut Acp) -> u32,
    release: extern "system" fn(*mut Acp),
    /// So that a method a newer title adds logs instead of jumping into
    /// whatever follows the table.
    spare: [extern "system" fn(*mut Acp) -> HRESULT; 8],
}

static ACP_METHODS: AcpMethods = AcpMethods {
    connect,
    disconnect,
    submit,
    pop_message,
    message_count,
    release,
    spare: [
        beyond::<0x30>,
        beyond::<0x38>,
        beyond::<0x40>,
        beyond::<0x48>,
        beyond::<0x50>,
        beyond::<0x58>,
        beyond::<0x60>,
        beyond::<0x68>,
    ],
};

fn state(this: *mut Acp) -> MutexGuard<'static, State> {
    // SAFETY: title code calls methods on the object `AcpHalCreate` made,
    // which lives until `release`.
    lock(unsafe { &(*this).state })
}

extern "system" fn connect(this: *mut Acp, commands: u32, messages: u32) -> HRESULT {
    if commands == 0 {
        return E_INVALIDARG;
    }
    let mut state = state(this);
    state.connected = true;
    state.capacity = messages as usize;
    S_OK
}

extern "system" fn disconnect(this: *mut Acp) -> HRESULT {
    let mut state = state(this);
    if !state.connected {
        return E_FAIL;
    }
    state.post(DISCONNECTED, &[]);
    state.connected = false;
    S_OK
}

/// Done at once: message registrations take effect, a flowgraph completes
/// unprocessed, a command with an id is acknowledged, and its notification
/// word is set.
extern "system" fn submit(
    this: *mut Acp,
    command: u32,
    id: u64,
    _frame: u32,
    data: *const c_void,
    notification: u32,
) -> HRESULT {
    static SEEN: AtomicU64 = AtomicU64::new(0);
    if command < 64 {
        let bit = 1u64 << command;
        if SEEN.load(Ordering::Relaxed) & bit == 0 && SEEN.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
            tracing::info!(command, "first coprocessor command of this kind");
        }
    }
    let mut state = state(this);
    let word = |at: usize| -> Option<u32> {
        // SAFETY: the command's data starts with these u32 fields.
        (!data.is_null()).then(|| unsafe { data.cast::<u32>().add(at).read_unaligned() })
    };
    match command {
        REGISTER_MESSAGES => state.mask |= word(0).unwrap_or(0),
        UNREGISTER_MESSAGES => state.mask &= !word(0).unwrap_or(0),
        LOAD_FLOWGRAPH => {
            let flowgraph = word(1).unwrap_or(0);
            if should_report_flowgraph(&mut lock(&SEEN_FLOWGRAPHS), flowgraph) {
                tracing::warn!(
                    flowgraph,
                    "audio flowgraph acknowledged without processing (SHAPE graph execution is not emulated)"
                );
            }
            state.post(FLOWGRAPH_COMPLETED, &flowgraph.to_le_bytes());
        }
        _ if xma_command(command, word) => {}
        // shortcut: context updates and the other SHAPE units' commands are
        // acknowledged but not carried out; add them when a title sends
        // them (each kind is logged once above).
        _ => {}
    }
    if id != 0 {
        let mut done = [0u8; 16];
        done[..4].copy_from_slice(&command.to_le_bytes());
        done[4..12].copy_from_slice(&id.to_le_bytes());
        done[12..].copy_from_slice(&state.frame().to_le_bytes());
        state.post(COMMAND_COMPLETED, &done);
    }
    if notification != 0
        && let Some(word) = heap_unmap(notification)
    {
        // SAFETY: a u32 in a heap block, which the title reads as volatile.
        unsafe { word.cast::<u32>().write_volatile(1) };
    }
    S_OK
}

extern "system" fn pop_message(this: *mut Acp, out: *mut Message) -> bool {
    let Some(message) = state(this).messages.pop_front() else {
        return false;
    };
    if !out.is_null() {
        // SAFETY: the title passes room for one message.
        unsafe { out.write_unaligned(message) };
    }
    true
}

extern "system" fn message_count(this: *mut Acp) -> u32 {
    state(this).messages.len() as u32
}

extern "system" fn release(this: *mut Acp) {
    // SAFETY: made by `AcpHalCreate` with `Box::into_raw`; released once.
    drop(unsafe { Box::from_raw(this) });
}

pub extern "system" fn AcpHalCreate(out: *mut *mut Acp) -> HRESULT {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // The coprocessor object is made once, by fmod's `System_Create`, before
    // any audio frame: where `LARP_AUDIO_DEADLINE`'s line is registered so the
    // first window it prints is the whole run's.
    deadline_start();
    let acp = Box::new(Acp {
        vtable: &ACP_METHODS,
        state: Mutex::new(State {
            connected: false,
            mask: 0,
            messages: VecDeque::new(),
            capacity: 0,
            dropped: 0,
            since: Instant::now(),
        }),
    });
    // SAFETY: checked non-null.
    unsafe { out.write(Box::into_raw(acp)) };
    S_OK
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "audio",
        dlls: &["acphal.dll"],
        exports: vec![
            hle_export!(AcpHalAllocateShapeContexts),
            hle_export!(AcpHalReleaseShapeContexts),
            hle_export!(AcpHalCreate),
            hle_export!(ApuAlloc),
            hle_export!(ApuCreateHeap),
            hle_export!(ApuFree),
            hle_export!(ApuHeapGetState),
            hle_export!(ApuIsVirtualAddressValid),
            hle_export!(ApuMapApuAddress),
            hle_export!(ApuMapVirtualAddress),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heap_range_check_rejects_overflow_and_out_of_bounds() {
        assert!(heap_range_fits(16, 8, 8));
        assert!(heap_range_fits(16, 16, 0));
        assert!(!heap_range_fits(16, 8, 9));
        assert!(!heap_range_fits(16, usize::MAX - 7, 16));
    }

    #[test]
    fn audio_lock_is_off_until_asked() {
        assert!(!env_switch_on_value(None));
        assert!(!env_switch_on_value(Some("")));
        assert!(!env_switch_on_value(Some("0")));
        assert!(!env_switch_on_value(Some(" off ")));
        assert!(!env_switch_on_value(Some("False")));
        assert!(env_switch_on_value(Some("1")));
        assert!(env_switch_on_value(Some("on")));
        assert!(env_switch_on_value(Some("TRUE")));
    }

    /// The ask is the heap's own bytes plus a headroom above what the
    /// process already reports, and its max is never below either.
    #[test]
    fn the_working_set_ask_grows_by_the_heap_and_its_headroom() {
        let (min, max, heap) = (20 << 20, 60 << 20, 403 << 20);
        let ask = working_set_ask(min, max, heap_want(heap)).expect("an ask");
        assert_eq!(ask.min, min + heap + WORKING_SET_HEADROOM);
        assert_eq!(ask.min - min, heap + WORKING_SET_HEADROOM);
        assert!(ask.max >= ask.min, "max {} min {}", ask.max, ask.min);
        assert!(ask.max >= max, "a max the process has is not lowered");
    }

    /// No heap, however large, asks past the ceiling: the ceiling is the
    /// fixed bound, and it is above the lock cap plus the headroom so a full
    /// heap's pages fit inside it.
    #[test]
    fn the_working_set_ask_stops_at_its_ceiling() {
        assert!(WORKING_SET_CEILING >= AUDIO_LOCK_CAP + WORKING_SET_HEADROOM);
        assert!(WORKING_SET_HEADROOM <= 256 << 20, "a small headroom");
        assert!(WORKING_SET_CEILING <= 4 << 30, "a fixed ceiling");
        let ask = working_set_ask(20 << 20, 60 << 20, heap_want(3 << 30)).expect("an ask");
        assert_eq!(ask.min, WORKING_SET_CEILING);
        assert_eq!(
            working_set_ask(0, 0, usize::MAX).expect("an ask").min,
            WORKING_SET_CEILING
        );
        // The per-block fallback is clamped by the same ceiling.
        let near = WORKING_SET_CEILING - (1 << 20);
        assert_eq!(
            working_set_ask(near, near, 64 << 20).expect("an ask").min,
            WORKING_SET_CEILING
        );
    }

    /// Nothing is asked that lowers what the process already holds, a process
    /// at or past the ceiling is asked for nothing at all, and the maximum
    /// keeps the slack base had: a want above the new minimum, not the minimum
    /// itself.
    #[test]
    fn the_working_set_ask_never_lowers_the_bounds() {
        let (min, max) = (700 << 20, 900 << 20);
        let ask = working_set_ask(min, max, 200 << 20).expect("an ask");
        assert_eq!(ask.min, min + (200 << 20));
        assert_eq!(ask.max, max + (200 << 20));
        assert_eq!(ask.max - ask.min, 200 << 20, "the slack above the floor");
        assert_eq!(working_set_ask(min, max, 0), None);
        assert_eq!(
            working_set_ask(WORKING_SET_CEILING, WORKING_SET_CEILING, 1 << 20),
            None
        );
        assert_eq!(
            working_set_ask(WORKING_SET_CEILING + (1 << 30), 4 << 30, 1 << 20),
            None
        );
    }

    /// The per-block growth base had: twice the block, never under 64 MiB; it
    /// is what a refused lock against the heap-sized quota is retried with.
    #[test]
    fn the_per_block_growth_is_twice_the_block_or_64_mb() {
        assert_eq!(block_want(1 << 20), 64 << 20);
        assert_eq!(block_want(32 << 20), 64 << 20);
        assert_eq!(block_want(401 << 20), 802 << 20);
        assert_eq!(block_want(usize::MAX), usize::MAX);
    }

    /// The fail-open rule, as a decision: an unreadable quota is never
    /// written, a refused one is answered `PerBlock` rather than as if it had
    /// taken, and either way each block grows the quota itself, under the same
    /// ceiling.
    #[test]
    fn a_refused_or_unreadable_raise_leaves_the_per_block_growth_in_place() {
        let heap = 403 << 20;
        let read = Some((20 << 20, 60 << 20));
        let (quota, ask) = quota_plan(read, heap, true);
        assert_eq!(quota, Quota::HeapSized);
        assert_eq!(
            ask.expect("an ask").min,
            (20 << 20) + heap + WORKING_SET_HEADROOM
        );

        // The bounds could not be read: no ask, and no set of a min we cannot see.
        assert_eq!(quota_plan(None, heap, false), (Quota::PerBlock, None));
        assert_eq!(quota_plan(None, heap, true), (Quota::PerBlock, None));

        // The call was refused: the ask is still reported, and the per-block
        // growth (clamped by the ceiling) is what runs.
        let (quota, ask) = quota_plan(read, heap, false);
        assert_eq!(quota, Quota::PerBlock);
        assert!(ask.is_some(), "the refused ask is still reported");

        // At the ceiling there is nothing left to ask for.
        let at = Some((WORKING_SET_CEILING, WORKING_SET_CEILING));
        assert_eq!(quota_plan(at, heap, false), (Quota::PerBlock, None));
    }

    #[test]
    fn the_coprocessor_table_has_room_after_its_last_method() {
        let bytes = size_of::<AcpMethods>();
        assert!(bytes >= (6 + 8) * 8, "{bytes} bytes of table");
        let table = std::ptr::from_ref(&ACP_METHODS).cast::<*const ()>();
        let mut seen = Vec::new();
        for index in 6..6 + 8 {
            // SAFETY: a `repr(C)` table of function pointers, of at least this many.
            let entry = unsafe { table.add(index).read() };
            assert!(!entry.is_null(), "entry {index}");
            assert!(!seen.contains(&entry), "entry {index} repeats");
            seen.push(entry);
            type Spare = extern "system" fn(*mut Acp) -> HRESULT;
            // SAFETY: a spare entry, which takes the object and returns a result.
            let spare: Spare = unsafe { std::mem::transmute(entry) };
            assert_eq!(
                spare(std::ptr::null_mut()),
                crate::modules::xasync::E_NOTIMPL
            );
        }
    }

    #[test]
    fn heap_maps_every_byte_of_a_block() {
        let _serial = lock(&CONTEXT_TESTS);
        let (mut ptr, mut apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut ptr, &mut apu, 0x100, 128, 1), S_OK);
        assert!(apu != 0 && apu.is_multiple_of(128));
        let inner = ptr.cast::<u8>().wrapping_add(0x40).cast_const().cast();
        assert_eq!(ApuMapVirtualAddress(inner), apu + 0x40);
        assert!(ApuIsVirtualAddressValid(ptr, 128));
        assert_eq!(heap_unmap(apu + 4), Some(ptr.cast::<u8>().wrapping_add(4)));
        ApuFree(ptr);
        assert_eq!(ApuMapVirtualAddress(ptr), 0);
        assert_eq!(ApuAlloc(&mut ptr, &mut apu, 0x100, 6, 1), E_INVALIDARG);
    }

    /// The context arrays and the heap exist once per process: tests that
    /// allocate from them run one at a time (a concurrent allocation could
    /// take a freed range a test expects back).
    static CONTEXT_TESTS: Mutex<()> = Mutex::new(());

    #[test]
    fn heap_reuses_freed_addresses() {
        let _serial = lock(&CONTEXT_TESTS);
        let (mut a, mut b, mut c) = (
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        let (mut apu_a, mut apu_b, mut apu_c) = (0, 0, 0);
        assert_eq!(ApuAlloc(&mut a, &mut apu_a, 0x1000, 0x1000, 1), S_OK);
        assert_eq!(ApuAlloc(&mut b, &mut apu_b, 0x1000, 0x1000, 1), S_OK);
        ApuFree(a);
        assert_eq!(ApuAlloc(&mut c, &mut apu_c, 0x800, 0x800, 1), S_OK);
        // The freed range is free again, whichever part `c` took.
        assert!(
            lock(&HEAP)
                .free
                .iter()
                .any(|(&s, &e)| s <= apu_a + 0x800 && apu_a + 0x1000 <= e)
                || apu_c == apu_a
        );
        assert_eq!(
            ApuMapApuAddress(apu_b + 8),
            b.cast::<u8>().wrapping_add(8).cast()
        );
        assert!(ApuMapApuAddress(0).is_null());
        assert_eq!(
            ApuCreateHeap(64 << 20, 0),
            0x8ACA_0001_u32 as i32,
            "too late"
        );
        ApuFree(b);
        ApuFree(c);
    }

    /// The state of each heap counts what was allocated from it. (Other
    /// tests share the heap, so the counts are lower bounds.)
    #[test]
    fn heap_state_counts_each_heap() {
        let _serial = lock(&CONTEXT_TESTS);
        let mut ptr = std::ptr::null_mut();
        assert_eq!(ApuAlloc(&mut ptr, std::ptr::null_mut(), 100, 64, 2), S_OK);
        let mut state = ApuHeapState::default();
        assert_eq!(ApuHeapGetState(&mut state, 2), S_OK);
        assert!(state.allocations >= 1 && state.bytes_allocated >= 100, "{state:?}");
        assert_eq!(ApuHeapGetState(&mut state, 3), E_INVALIDARG);
        assert_eq!(ApuHeapGetState(std::ptr::null_mut(), 1), E_INVALIDARG);
        assert_eq!(size_of::<ApuHeapState>(), 20);
        ApuFree(ptr);
    }

    /// Two packets of three silent mono frames each: a fixed one-subframe
    /// layout, no transmitted coefficients.
    fn silent_stream() -> Vec<u8> {
        let mut data = vec![0xffu8; 2 * xma::PACKET_BYTES];
        let mut put = |at: usize, value: u32, width: usize| {
            for i in 0..width {
                let (p, bit) = (at + i, (value >> (width - 1 - i)) & 1);
                data[p / 8] = (data[p / 8] & !(0x80 >> (p % 8))) | ((bit as u8) << (7 - p % 8));
            }
        };
        for packet in 0..2 {
            let base = packet * xma::PACKET_BYTES * 8;
            put(base, 3 << 26, 32);
            for frame in 0..3 {
                let at = base + 32 + frame * 31;
                put(at, 31, 15); // length
                put(at + 15, 0b10, 2); // fixed layout, one 512-sample subframe
                put(at + 17, 0, 8 + 1 + 3 + 2); // gain, no trim, empty subframe
            }
        }
        data
    }

    fn observed_context(index: u32) -> ContextWords {
        let xma = xma();
        let ring = lock(&xma.slots[index as usize].ring);
        xma.context(index).unwrap().snapshot(&ring)
    }

    fn set_context_field(index: u32, word: usize, shift: u32, bits: u32, value: u32) {
        let xma = xma();
        let _ring = lock(&xma.slots[index as usize].ring);
        xma.context(index).unwrap().set_field(word, shift, bits, value);
    }

    /// Run real decoding while the mixer's read command updates the same
    /// context. Also run this under ThreadSanitizer: progress alone does
    /// not detect unsynchronized volatile reads/writes of shared words.
    #[test]
    fn xma_decode_and_mixer_reads_share_context_safely() {
        let _serial = lock(&CONTEXT_TESTS);
        let mut words = [0u32; 16];
        let (mut input, mut input_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut input, &mut input_apu, 0x1000, 0x800, 1), S_OK);
        let stream = silent_stream();
        // SAFETY: the input allocation holds both packets.
        unsafe { std::ptr::copy_nonoverlapping(stream.as_ptr(), input.cast(), stream.len()) };
        let (mut output, mut output_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut output, &mut output_apu, 4 * BLOCK_BYTES as u32, 256, 2), S_OK);
        let mut voice = queued_voice(0);
        voice.ended = false;
        let state = std::sync::Arc::new(Xma {
            array: words.as_mut_ptr() as usize,
            slots: vec![Slot {
                voice: Mutex::new(Some(voice)),
                ring: Mutex::new(Taken::default()),
                state: AtomicU8::new(SLOT_ACTIVE),
                last_take_us: AtomicU64::new(NEVER),
            }],
        });
        let context = state.context(0).unwrap();
        context.set(0, 2 | 20 << 12 | 1 << 20 | 4 << 22);
        context.set(1, 1 << 31 | 3 << 27);
        context.set(2, 32);
        context.set(3, 32);
        context.set(4, 63);
        context.set(5, input_apu);
        context.set(7, output_apu);
        let start = std::sync::Arc::new(std::sync::Barrier::new(2));
        let decoder = state.clone();
        let decoder_start = start.clone();
        let worker = std::thread::spawn(move || {
            decoder_start.wait();
            let mut busy = Vec::new();
            for _ in 0..1000 {
                decoder.pump(&mut busy);
                #[cfg(feature = "diagnostics")]
                voice_log(&decoder);
                std::thread::yield_now();
            }
        });
        start.wait();
        for _ in 0..1000 {
            state.advance_read(0, 1);
            std::thread::yield_now();
        }
        worker.join().unwrap();
        assert_eq!(lock(&state.slots[0].ring).blocks, 1000);
        assert!(lock(&state.slots[0].voice).as_ref().unwrap().trace.frames > 0);
        ApuFree(input);
        ApuFree(output);
    }

    #[test]
    fn xma_snapshot_keeps_format_and_merges_only_changed_fields() {
        let _serial = lock(&CONTEXT_TESTS);
        let mut words = [0u32; 16];
        let state = Xma { array: words.as_mut_ptr() as usize, slots: vec![Slot::default()] };
        let context = state.context(0).unwrap();
        context.set(0, 2 | 1 << 20 | 4 << 22 | 3 << 27);
        // Input 1 size, loop end/start skips, initial skip, 48 kHz stereo;
        // the output starts full (writable is clear).
        context.set(1, 3 | 2 << 12 | 5 << 17 | 2 << 24 | 3 << 27 | 1 << 29);
        let mut decoding = DecoderContext::new(context, &state.slots[0].ring);
        // The snapshot is alive, but holds no ring guard: the mixer can
        // free a block and set writable immediately.
        state.advance_read(0, 1);
        {
            let _ring = lock(&state.slots[0].ring);
            // Model live changes after the snapshot was taken.
            context.set_field(0, 0, 12, 9);
            context.set_field(0, 27, 5, 2);
        }
        decoding.set_field(0, 20, 1, 0);
        let live = context.snapshot(&lock(&state.slots[0].ring));
        assert_eq!(decoding.channels(), 2);
        assert_eq!(decoding.rate(), 48_000);
        assert_eq!(decoding.field(1, 0, 12), 3);
        assert_eq!(decoding.field(1, 12, 2), 2);
        assert_eq!(decoding.field(1, 17, 3), 5);
        assert_eq!(decoding.field(1, 24, 3), 2);
        assert_eq!(decoding.field(1, 31, 1), 0, "format reads use the private snapshot");
        assert_eq!(live.field(1, 31, 1), 1, "the mixer's update survives");
        assert_eq!(live.field(9, 0, 5), 1);
        assert_eq!(live.field(0, 20, 1), 0, "decoder change was applied");
        assert_eq!(live.field(0, 0, 12), 9, "unrelated live fields were not overwritten");
        assert_eq!(live.field(0, 27, 5), 2);
    }

    #[test]
    fn xma_publication_uses_the_live_read_position() {
        let _serial = lock(&CONTEXT_TESTS);
        let mut words = [0u32; 16];
        let state = Xma { array: words.as_mut_ptr() as usize, slots: vec![Slot::default()] };
        let context = state.context(0).unwrap();
        context.set(0, 4 << 22 | 3 << 27);
        context.set(1, 1 << 31);
        let ring = &state.slots[0].ring;
        let decoding = DecoderContext::new(context, ring);
        assert_eq!(decoding.field(9, 0, 5), 0);
        // A write wrapping to 0 would fill the ring against the snapshot's
        // old read position. A mixer read during decoding makes room.
        state.advance_read(0, 1);
        publish(context, 4, 0, ring);
        let live = context.snapshot(&lock(ring));
        assert_eq!(live.field(0, 27, 5), 0);
        assert_eq!(live.field(9, 0, 5), 1);
        assert_eq!(live.field(1, 31, 1), 1, "do not lose the mixer's freed space");
        // Publication still marks a ring full when its LIVE positions meet.
        state.advance_read(0, 3);
        publish(context, 4, 0, ring);
        assert_eq!(context.snapshot(&lock(ring)).field(1, 31, 1), 0);
    }

    #[test]
    fn xma_read_commands_do_not_wait_for_decoder_state() {
        let _serial = lock(&CONTEXT_TESTS);
        let mut words = [0u32; 16];
        let state = std::sync::Arc::new(Xma {
            array: words.as_mut_ptr() as usize,
            slots: vec![Slot::default()],
        });
        let context = state.context(0).unwrap();
        context.set(0, 4 << 22);
        let decoding = lock(&state.slots[0].voice);
        let reader = state.clone();
        let (done, finished) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            reader.advance_read(0, 1);
            done.send(()).unwrap();
        });
        let completed = finished.recv_timeout(std::time::Duration::from_secs(5)).is_ok();
        // Always release/join before asserting, so a regression does not
        // leave a thread using the context after its storage is released.
        drop(decoding);
        worker.join().unwrap();
        assert!(completed, "the mixer waited for the decoder's voice lock");
        assert_eq!(context.field(9, 0, 5), 1);
        assert_eq!(context.field(1, 31, 1), 1);
        assert_eq!(lock(&state.slots[0].ring).blocks, 1);
    }

    fn queued_voice(blocks: usize) -> Voice {
        Voice {
            decoder: None,
            pcm: std::iter::repeat_n(0, blocks * SAMPLES_PER_BLOCK).collect(),
            scratch: Vec::new(),
            frame_buf: Vec::new(),
            skip: 0,
            ended: true,
            trace: Trace {
                since: Instant::now(),
                produced: 0,
                frames: 0,
                bad_frames: 0,
                peak: 0,
                ended_ms: None,
            },
        }
    }

    #[test]
    fn xma_visits_the_next_voice_before_refilling_the_first() {
        let _serial = lock(&CONTEXT_TESTS);
        let mut words = [0u32; 32];
        let state = std::sync::Arc::new(Xma {
            array: words.as_mut_ptr() as usize,
            slots: (0..2).map(|_| Slot {
                voice: Mutex::new(Some(queued_voice(4))),
                ring: Mutex::new(Taken::default()),
                state: AtomicU8::new(SLOT_ACTIVE),
                last_take_us: AtomicU64::new(NEVER),
            }).collect(),
        });
        let mut outputs = Vec::new();
        for i in 0..2 {
            let (mut output, mut apu) = (std::ptr::null_mut(), 0);
            assert_eq!(ApuAlloc(&mut output, &mut apu, 4 * BLOCK_BYTES as u32, 256, 2), S_OK);
            outputs.push(output);
            let context = state.context(i).unwrap();
            context.set(0, 4 << 22);
            context.set(1, 1 << 31);
            context.set(7, apu);
        }
        // Block voice 1. Voice 0 must publish only its first block before
        // the scheduler visits voice 1, regardless of CPU timing.
        let second = lock(&state.slots[1].voice);
        let decoder = state.clone();
        let worker = std::thread::spawn(move || decoder.pump(&mut Vec::new()));
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        let first = loop {
            let produced = state.slots[0].voice.try_lock().ok()
                .and_then(|v| v.as_ref().map(|v| v.trace.produced));
            if produced.is_some_and(|n| n > 0) || Instant::now() >= deadline {
                break produced;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        drop(second);
        worker.join().unwrap();
        outputs.into_iter().for_each(|p| ApuFree(p));
        assert_eq!(first, Some(SAMPLES_PER_BLOCK), "one voice filled before the next got a turn");
    }

    /// A read block past the end of the ring (6 on a ring of four) is block
    /// 2 of it: a stream that loops forever fills blocks 0 and 1 and the
    /// pass ends. It used to fill the ring for good, holding the voice.
    #[test]
    fn xma_read_blocks_past_the_ring_end_wrap() {
        let _serial = lock(&CONTEXT_TESTS);
        let mut request = ShapeContexts {
            counts: [0, 0, 0, 0, 4, 0],
            arrays: [std::ptr::null_mut(); 6],
            apu: [0; 6],
        };
        assert_eq!(AcpHalAllocateShapeContexts(&mut request), S_OK);
        let context = Context(request.arrays[4].cast::<u32>().wrapping_add(16));
        let (mut input, mut input_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut input, &mut input_apu, 0x1000, 0x800, 1), S_OK);
        let stream = silent_stream();
        // SAFETY: two packets were allocated.
        unsafe { std::ptr::copy_nonoverlapping(stream.as_ptr(), input.cast(), stream.len()) };
        let (mut output, mut output_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(
            ApuAlloc(&mut output, &mut output_apu, 0x400, 0x100, 2),
            S_OK
        );
        // SAFETY: the ring was just allocated.
        unsafe { output.cast::<u8>().write_bytes(0x55, 0x400) };

        // As in `xma_contexts_decode_into_their_output_rings`, but looping
        // forever from the first frame to the last, and read block 6.
        context.set(0, 2 | 255 << 12 | 1 << 20 | 4 << 22);
        context.set(1, 1 << 31 | 3 << 27);
        context.set(2, 32);
        context.set(3, 32);
        context.set(4, (xma::PACKET_BYTES * 8 + 32 + 2 * 31) as u32);
        context.set(5, input_apu);
        context.set(7, output_apu);
        context.set(9, 6);

        let mut acp = std::ptr::null_mut();
        assert_eq!(AcpHalCreate(&mut acp), S_OK);
        // SAFETY: just created.
        let m = unsafe { (*acp).vtable };
        assert_eq!((m.connect)(acp, 0x1000, 0x1000), S_OK);
        let submit = |command: u32, words: &[u32]| {
            assert_eq!(
                (m.submit)(acp, command, 0xf1, u32::MAX, words.as_ptr().cast(), 0),
                S_OK
            );
        };
        submit(ENABLE_XMA, &[1]);
        // A pass on a thread of its own (the decoding thread runs them too),
        // so that one that never ends fails this test instead of hanging it.
        let (done, passed) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            xma().pump(&mut Vec::new());
            let _ = done.send(());
        });
        let five = std::time::Duration::from_secs(5);
        let wait = || passed.recv_timeout(five).is_ok();
        let ended = wait();
        if !ended {
            // End it as a full ring would, to release the contexts below.
            set_context_field(1, 1, 31, 1, 0);
            assert!(wait(), "the XMA pass did not end on a full ring either");
        }
        let words = observed_context(1);
        let (write, writable) = (words.field(0, 27, 5), words.field(1, 31, 1));
        // SAFETY: the ring.
        let ring = unsafe { std::slice::from_raw_parts(output.cast::<u8>(), 0x400) }.to_vec();

        submit(DISABLE_XMA, &[1]);
        (m.release)(acp);
        ApuFree(input);
        ApuFree(output);
        assert_eq!(AcpHalReleaseShapeContexts(), S_OK);
        assert!(ended, "the XMA pass never ended");
        // Blocks 0 and 1 written (silence), 2 and 3 left for the title.
        assert_eq!((write, writable), (2, 0));
        assert!(ring[..0x200].iter().all(|&b| b == 0));
        assert!(ring[0x200..].iter().all(|&b| b == 0x55));
    }

    /// A write block past the end of the ring (6 on a ring of four) is block
    /// 2 of it: blocks 2, 3 and 0 are filled, up to the read block (1). It
    /// used to write block 6 first, past the ring's end.
    #[test]
    fn xma_write_blocks_past_the_ring_end_wrap() {
        let _serial = lock(&CONTEXT_TESTS);
        let mut request = ShapeContexts {
            counts: [0, 0, 0, 0, 4, 0],
            arrays: [std::ptr::null_mut(); 6],
            apu: [0; 6],
        };
        assert_eq!(AcpHalAllocateShapeContexts(&mut request), S_OK);
        let context = Context(request.arrays[4].cast::<u32>().wrapping_add(16));
        let (mut input, mut input_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut input, &mut input_apu, 0x1000, 0x800, 1), S_OK);
        let stream = silent_stream();
        // SAFETY: two packets were allocated.
        unsafe { std::ptr::copy_nonoverlapping(stream.as_ptr(), input.cast(), stream.len()) };
        let (mut output, mut output_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(
            ApuAlloc(&mut output, &mut output_apu, 0x800, 0x100, 2),
            S_OK
        );
        // SAFETY: the allocation was just made: the ring (four blocks) and a guard
        // area after it, which the pass must not touch.
        unsafe { output.cast::<u8>().write_bytes(0x55, 0x800) };

        // As in `xma_contexts_decode_into_their_output_rings`, but looping
        // forever from the first frame to the last; write block 6, read block 1.
        context.set(0, 2 | 255 << 12 | 1 << 20 | 4 << 22 | 6 << 27);
        context.set(1, 1 << 31 | 3 << 27);
        context.set(2, 32);
        context.set(3, 32);
        context.set(4, (xma::PACKET_BYTES * 8 + 32 + 2 * 31) as u32);
        context.set(5, input_apu);
        context.set(7, output_apu);
        context.set(9, 1);

        let mut acp = std::ptr::null_mut();
        assert_eq!(AcpHalCreate(&mut acp), S_OK);
        // SAFETY: just created.
        let m = unsafe { (*acp).vtable };
        assert_eq!((m.connect)(acp, 0x1000, 0x1000), S_OK);
        let submit = |command: u32, words: &[u32]| {
            assert_eq!(
                (m.submit)(acp, command, 0xf1, u32::MAX, words.as_ptr().cast(), 0),
                S_OK
            );
        };
        submit(ENABLE_XMA, &[1]);
        // A pass on a thread of its own (the decoding thread runs them too),
        // so that one that never ends fails this test instead of hanging it.
        let (done, passed) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            xma().pump(&mut Vec::new());
            let _ = done.send(());
        });
        let five = std::time::Duration::from_secs(5);
        let wait = || passed.recv_timeout(five).is_ok();
        let ended = wait();
        if !ended {
            // End it as a full ring would, to release the contexts below.
            set_context_field(1, 1, 31, 1, 0);
            assert!(wait(), "the XMA pass did not end on a full ring either");
        }
        let words = observed_context(1);
        let (write, writable) = (words.field(0, 27, 5), words.field(1, 31, 1));
        // SAFETY: the ring.
        let ring = unsafe { std::slice::from_raw_parts(output.cast::<u8>(), 0x800) }.to_vec();

        submit(DISABLE_XMA, &[1]);
        (m.release)(acp);
        ApuFree(input);
        ApuFree(output);
        assert_eq!(AcpHalReleaseShapeContexts(), S_OK);
        assert!(ended, "the XMA pass never ended");
        // Blocks 2, 3 and 0 written (silence), 1 left for the title, and
        // nothing past the ring.
        assert_eq!((write, writable), (1, 0));
        assert!(ring[0x400..].iter().all(|&b| b == 0x55), "written past the ring");
        let block = |n: usize| &ring[n * 0x100..(n + 1) * 0x100];
        assert!([0, 2, 3].iter().all(|&n| block(n).iter().all(|&b| b == 0)));
        assert!(block(1).iter().all(|&b| b == 0x55));
    }

    #[test]
    fn xma_contexts_decode_into_their_output_rings() {
        let _serial = lock(&CONTEXT_TESTS);
        let mut request = ShapeContexts {
            counts: [0, 0, 0, 0, 4, 0],
            arrays: [std::ptr::null_mut(); 6],
            apu: [0; 6],
        };
        assert_eq!(AcpHalAllocateShapeContexts(&mut request), S_OK);
        let context = Context(request.arrays[4].cast::<u32>().wrapping_add(16));

        let (mut input, mut input_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut input, &mut input_apu, 0x1000, 0x800, 1), S_OK);
        let stream = silent_stream();
        // SAFETY: two packets were allocated.
        unsafe { std::ptr::copy_nonoverlapping(stream.as_ptr(), input.cast(), stream.len()) };
        let (mut output, mut output_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(
            ApuAlloc(&mut output, &mut output_apu, 0x400, 0x100, 2),
            S_OK
        );
        // SAFETY: the ring was just allocated.
        unsafe { output.cast::<u8>().write_bytes(0x55, 0x400) };

        // As the title sets one up: two packets, input 0 valid, a ring of
        // four blocks, writable, 48 kHz mono, reading from the first frame.
        context.set(0, 2 | 1 << 20 | 4 << 22);
        context.set(1, 1 << 31 | 3 << 27);
        context.set(2, 32);
        context.set(5, input_apu);
        context.set(7, output_apu);

        let mut acp = std::ptr::null_mut();
        assert_eq!(AcpHalCreate(&mut acp), S_OK);
        // SAFETY: just created.
        let m = unsafe { (*acp).vtable };
        assert_eq!((m.connect)(acp, 0x1000, 0x1000), S_OK);
        let submit = |command: u32, words: &[u32]| {
            assert_eq!(
                (m.submit)(acp, command, 0xf1, u32::MAX, words.as_ptr().cast(), 0),
                S_OK
            );
        };
        submit(ENABLE_XMA, &[1]);
        xma().pump(&mut Vec::new());
        // Full: all four blocks written (silence), the write block wrapped
        // onto the read block, and the ring no longer writable.
        assert_eq!(observed_context(1).field(0, 27, 5), 0);
        assert_eq!(observed_context(1).field(1, 31, 1), 0);
        // SAFETY: the ring.
        let ring = unsafe { std::slice::from_raw_parts(output.cast::<u8>(), 0x400) };
        assert!(ring.iter().all(|&b| b == 0));

        // Read four blocks at a time until the input has run out and the
        // ring keeps room (the decoding thread may fill it too).
        for _ in 0..20 {
            submit(ADVANCE_XMA_READ, &[1, 4]);
            xma().pump(&mut Vec::new());
            let words = observed_context(1);
            if words.field(2, 31, 1) == 1 && words.field(1, 31, 1) == 1 {
                break;
            }
        }
        // Six frames and the flushed tail: 3,328 samples, 26 blocks.
        let produced = |x: &Xma| lock(&x.slots[1].voice).as_ref().map(|v| v.trace.produced);
        assert_eq!(produced(&xma()), Some(26 * SAMPLES_PER_BLOCK));
        assert_eq!(observed_context(1).field(0, 20, 2), 0, "input used up");
        assert_eq!(observed_context(1).field(2, 26, 5), INPUT_INVALID);

        // A count near `u32::MAX` wraps the read block like any other
        // (3 + 0xffff_ffff blocks on a ring of four is block 2); the sum
        // used to overflow.
        set_context_field(1, 9, 0, 5, 3);
        submit(ADVANCE_XMA_READ, &[1, u32::MAX]);
        assert_eq!(observed_context(1).field(9, 0, 5), 2);

        // Refill the other input without disabling the voice. The next
        // block must take a fresh snapshot, notice the new valid bit and
        // packet count, and clear the old input-exhaustion flags.
        {
            let state = xma();
            let _ring = lock(&state.slots[1].ring);
            context.set(6, input_apu);
            context.set_field(1, 0, 12, 2);
            context.set_field(0, 21, 1, 1);
        }
        xma().pump(&mut Vec::new());
        assert!(produced(&xma()).unwrap() > 26 * SAMPLES_PER_BLOCK);
        let words = observed_context(1);
        assert_eq!(words.field(4, 31, 1), 1, "switched to the refilled input");
        assert_eq!(words.field(2, 26, 6), 0, "input exhaustion flags cleared");

        submit(DISABLE_XMA, &[1]);
        assert_eq!(produced(&xma()), None);
        (m.release)(acp);
        ApuFree(input);
        ApuFree(output);
        assert_eq!(AcpHalReleaseShapeContexts(), S_OK);
    }

    /// A context with an overlap buffer keeps its carry there when its
    /// input runs out, instead of flushing it; the next context of the voice
    /// goes on from it, once.
    #[test]
    fn consecutive_contexts_go_on_through_the_overlap_buffer() {
        let _serial = lock(&CONTEXT_TESTS);
        let (mut input, mut input_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut input, &mut input_apu, 0x1000, 0x800, 1), S_OK);
        let stream = silent_stream();
        // SAFETY: two packets were allocated.
        unsafe { std::ptr::copy_nonoverlapping(stream.as_ptr(), input.cast(), stream.len()) };
        // A small buffer in a block of its own, smaller than the whole
        // carry: it used to be refused there, so the carry was never kept.
        let (mut overlap, mut overlap_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut overlap, &mut overlap_apu, 0x100, 0x80, 2), S_OK);
        // SAFETY: the buffer just allocated.
        unsafe { overlap.cast::<u8>().write_bytes(0x55, 0x100) };

        let mut words = [0u32; 16];
        let context = Context(words.as_mut_ptr());
        // Two packets, input 0 valid, 48 kHz mono, an overlap buffer.
        context.set(0, 2 | 1 << 20 | 4 << 22);
        context.set(1, 1 << 31 | 3 << 27);
        context.set(2, 32);
        context.set(5, input_apu);
        context.set(8, overlap_apu);
        let mut voice = Voice {
            decoder: None,
            pcm: VecDeque::new(),
            scratch: Vec::new(),
            frame_buf: Vec::new(),
            skip: 0,
            ended: false,
            trace: Trace {
                since: Instant::now(),
                produced: 0,
                frames: 0,
                bad_frames: 0,
                peak: 0,
                ended_ms: None,
            },
        };
        let ring = Mutex::new(Taken::default());
        let mut decoding = DecoderContext::new(context, &ring);
        for _ in 0..32 {
            if !decode(&mut decoding, &mut voice) || voice.ended {
                break;
            }
        }
        assert!(voice.ended);
        // Six frames, and no tail: it went to the buffer.
        assert_eq!(voice.pcm.len(), 6 * xma::FRAME_SAMPLES);
        // SAFETY: the buffer just allocated.
        let kept = unsafe { std::slice::from_raw_parts(overlap.cast::<u8>(), 0x100) }.to_vec();
        assert_eq!((&kept[..4], kept[4]), (&CARRY_TAG[..], 1));
        assert!(kept[CARRY_MARK_BYTES..].iter().all(|&b| b == 0x55), "written past the marker");

        // The next context, given the same buffer, goes on from it; once.
        let mut next = [0u32; 16];
        let following = Context(next.as_mut_ptr());
        following.set(1, 3 << 27);
        following.set(8, overlap_apu);
        let following = following.snapshot(&lock(&ring));
        assert!(resume_carry(following, 1, following.rate()).is_some());
        assert!(resume_carry(following, 1, following.rate()).is_none(), "gone on from once");
        // A context of other channels does not take it.
        assert!(save_carry(decoding.words, voice.decoder.as_ref().unwrap()));
        assert!(resume_carry(following, 2, 48_000).is_none());

        // A title that copies the buffer's bytes to another buffer: the
        // marker goes with them, and the carry with it.
        let (mut copy, mut copy_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut copy, &mut copy_apu, 0x100, 0x80, 2), S_OK);
        // SAFETY: both buffers are 0x100 bytes.
        unsafe { std::ptr::copy_nonoverlapping(overlap.cast::<u8>(), copy.cast::<u8>(), 0x100) };
        let following = overlap_context(copy_apu);
        assert!(resume_carry(following, 1, following.rate()).is_some(), "went on from the copy");
        ApuFree(input);
        ApuFree(overlap);
        ApuFree(copy);
    }

    /// A context of 48 kHz mono reading its overlap from `apu`, as a
    /// worker sees it.
    fn overlap_context(apu: u32) -> ContextWords {
        let mut words = [0u32; 16];
        words[1] = 3 << 27;
        words[8] = apu;
        ContextWords(words)
    }

    /// Past `CARRIES_KEPT` carries the oldest is dropped: its marker then
    /// names nothing, so the context starts afresh rather than going on
    /// from a carry of another voice; newer markers still go on.
    #[test]
    fn the_oldest_carry_is_dropped_and_its_marker_fails_closed() {
        let _serial = lock(&CONTEXT_TESTS);
        let decoder = xma::Decoder::new(1, 48_000);
        let (mut a, mut a_apu) = (std::ptr::null_mut(), 0);
        let (mut b, mut b_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut a, &mut a_apu, 0x100, 0x80, 2), S_OK);
        assert_eq!(ApuAlloc(&mut b, &mut b_apu, 0x100, 0x80, 2), S_OK);
        lock(&CARRIES).kept.clear();
        let (context_a, context_b) = (overlap_context(a_apu), overlap_context(b_apu));

        assert!(save_carry(context_a, &decoder));
        // Each save into `b` over a cleared marker leaves the one before
        // behind, as a buffer the title reused for something else would.
        for _ in 0..CARRIES_KEPT {
            // SAFETY: the buffer just allocated.
            unsafe { b.cast::<u8>().write_bytes(0, CARRY_MARK_BYTES) };
            assert!(save_carry(context_b, &decoder));
        }
        assert_eq!(lock(&CARRIES).kept.len(), CARRIES_KEPT);

        let kept_before = lock(&CARRIES).kept.len();
        assert!(resume_carry(context_a, 1, 48_000).is_none(), "dropped");
        // SAFETY: the buffer just allocated.
        let tag = unsafe { std::slice::from_raw_parts(a.cast::<u8>(), 4) };
        assert_eq!(tag, [0; 4], "the stale marker is cleared");
        assert_eq!(
            lock(&CARRIES).kept.len(),
            kept_before,
            "no other carry taken"
        );
        assert!(resume_carry(context_a, 1, 48_000).is_none());

        // The newest goes on, once.
        assert!(resume_carry(context_b, 1, 48_000).is_some());
        assert!(resume_carry(context_b, 1, 48_000).is_none());
        lock(&CARRIES).kept.clear();
        ApuFree(a);
        ApuFree(b);
    }

    /// Releasing the contexts drops every kept carry: a marker left in a
    /// buffer from before does not go on in the contexts allocated after.
    #[test]
    fn releasing_the_contexts_drops_the_carries() {
        let _serial = lock(&CONTEXT_TESTS);
        let mut request = ShapeContexts {
            counts: [0, 0, 0, 0, 1, 0],
            arrays: [std::ptr::null_mut(); 6],
            apu: [0; 6],
        };
        assert_eq!(AcpHalAllocateShapeContexts(&mut request), S_OK);
        let (mut buffer, mut apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut buffer, &mut apu, 0x100, 0x80, 2), S_OK);
        let context = overlap_context(apu);
        assert!(save_carry(context, &xma::Decoder::new(1, 48_000)));
        assert!(!lock(&CARRIES).kept.is_empty());

        assert_eq!(AcpHalReleaseShapeContexts(), S_OK);
        assert!(lock(&CARRIES).kept.is_empty());
        assert!(resume_carry(context, 1, 48_000).is_none());
        ApuFree(buffer);
    }

    /// A loop over the first two frames, which ends after the second
    /// frame's second subframe and starts two subframes into the first.
    /// Each end of the loop is cut in its own frame.
    #[test]
    fn a_loop_skips_subframes_of_its_first_frame() {
        let _serial = lock(&CONTEXT_TESTS);
        let (mut input, mut input_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut input, &mut input_apu, 0x1000, 0x800, 1), S_OK);
        let stream = silent_stream();
        // SAFETY: two packets were allocated.
        unsafe { std::ptr::copy_nonoverlapping(stream.as_ptr(), input.cast(), stream.len()) };

        // Frames start at bits 32, 63 and 94 of each packet.
        let (first, second, third) = (32, 63, 94);
        let (end_subframe, skip_subframes) = (1, 2);
        let mut words = [0u32; 16];
        let context = Context(words.as_mut_ptr());
        // Two packets, one loop, input 0 valid; 48 kHz mono.
        context.set(0, 2 | 1 << 12 | 1 << 20 | 4 << 22);
        context.set(
            1,
            1 << 31 | 3 << 27 | end_subframe << 12 | skip_subframes << 17,
        );
        context.set(2, first);
        context.set(3, first);
        context.set(4, second);
        context.set(5, input_apu);
        let mut voice = Voice {
            decoder: None,
            pcm: VecDeque::new(),
            scratch: Vec::new(),
            frame_buf: Vec::new(),
            skip: 0,
            ended: false,
            trace: Trace {
                since: Instant::now(),
                produced: 0,
                frames: 0,
                bad_frames: 0,
                peak: 0,
                ended_ms: None,
            },
        };
        let ring = Mutex::new(Taken::default());
        let mut decoding = DecoderContext::new(context, &ring);
        let mut step = |expect_next: u32| {
            let before = voice.pcm.len();
            assert!(decode(&mut decoding, &mut voice));
            assert_eq!(context.field(2, 0, 26), expect_next);
            voice.pcm.len() - before
        };
        let subframe = xma::SUBFRAME_SAMPLES;
        // Before the loop: the first frame whole.
        assert_eq!(step(second), 4 * subframe);
        // The loop's last frame: its first two subframes, then back.
        assert_eq!(step(first), 2 * subframe, "the loop's last frame");
        assert_eq!(context.field(0, 12, 8), 0, "one loop, taken");
        // The loop's first frame again: without its first two subframes.
        assert_eq!(step(second), 2 * subframe, "the loop's first frame");
        // No loops left: both frames whole, and on to the third.
        assert_eq!(step(third), 4 * subframe);
        ApuFree(input);
    }

    #[test]
    fn each_unprocessed_audio_flowgraph_is_reported_once() {
        let mut seen = BTreeSet::new();
        assert!(should_report_flowgraph(&mut seen, 0x1234));
        assert!(!should_report_flowgraph(&mut seen, 0x1234));
        assert!(should_report_flowgraph(&mut seen, 0x5678));
    }

    #[test]
    fn full_message_queues_count_drops() {
        let mut acp = std::ptr::null_mut();
        assert_eq!(AcpHalCreate(&mut acp), S_OK);
        // SAFETY: just created.
        let m = unsafe { (*acp).vtable };
        assert_eq!((m.connect)(acp, 16, 2), S_OK);
        let mask = COMMAND_COMPLETED;
        assert_eq!(
            (m.submit)(
                acp,
                REGISTER_MESSAGES,
                0,
                u32::MAX,
                (&raw const mask).cast(),
                0
            ),
            S_OK
        );
        for id in 1..=4 {
            assert_eq!((m.submit)(acp, 12, id, u32::MAX, std::ptr::null(), 0), S_OK);
        }
        assert_eq!((m.message_count)(acp), 2);
        let mut message = Message {
            kind: 0,
            dropped: 0,
            usec: 0,
            data: [0; 16],
        };
        assert!((m.pop_message)(acp, &mut message) && (m.pop_message)(acp, &mut message));
        assert_eq!((m.submit)(acp, 12, 5, u32::MAX, std::ptr::null(), 0), S_OK);
        assert!((m.pop_message)(acp, &mut message));
        let dropped = message.dropped;
        assert_eq!(dropped, 2);
        (m.release)(acp);
    }

    #[test]
    fn startup_as_fmod_does_it() {
        let _serial = lock(&CONTEXT_TESTS);
        // Context arrays: rate conversion, DMA and XMA.
        let mut request = ShapeContexts {
            counts: [0x200, 0, 0, 0x400, 0x200, 0],
            arrays: [std::ptr::null_mut(); 6],
            apu: [0; 6],
        };
        assert_eq!(size_of::<ShapeContexts>(), 0x60);
        assert_eq!(AcpHalAllocateShapeContexts(&mut request), S_OK);
        let arrays = request.arrays;
        assert!(!arrays[0].is_null() && !arrays[3].is_null() && !arrays[4].is_null());
        assert!(arrays[1].is_null());
        // SAFETY: 0x200 rate-conversion contexts of 32 bytes were allocated.
        unsafe { arrays[0].cast::<u8>().write_bytes(0, 0x200 << 5) };

        // Connect, register every message but frame starts, then wait for
        // the registration to be acknowledged.
        let mut acp = std::ptr::null_mut();
        assert_eq!(AcpHalCreate(&mut acp), S_OK);
        // SAFETY: just created.
        let m = unsafe { (*acp).vtable };
        assert_eq!((m.connect)(acp, 0x804, 0x804), S_OK);
        let mask = 0xfe_u32;
        let data = (&raw const mask).cast();
        assert_eq!(
            (m.submit)(acp, REGISTER_MESSAGES, 1, u32::MAX, data, 0),
            S_OK
        );
        let mut message = Message {
            kind: 0,
            dropped: 0,
            usec: 0,
            data: [0; 16],
        };
        assert!((m.pop_message)(acp, &mut message));
        let (kind, dropped) = (message.kind, message.dropped);
        assert_eq!((kind, dropped), (COMMAND_COMPLETED, 0));
        assert_eq!(
            u64::from_le_bytes(message.data[4..12].try_into().unwrap()),
            1
        );
        assert!(!(m.pop_message)(acp, &mut message));
        assert_eq!((m.disconnect)(acp), S_OK);
        assert_eq!((m.message_count)(acp), 1, "disconnected");
        (m.release)(acp);
        assert_eq!(AcpHalReleaseShapeContexts(), S_OK);
    }

    #[test]
    fn step_copies_wrapped_pcm_ring_via_as_slices() {
        let _serial = lock(&CONTEXT_TESTS);
        let (mut output, mut output_apu) = (std::ptr::null_mut(), 0);
        assert_eq!(ApuAlloc(&mut output, &mut output_apu, 0x400, 0x100, 2), S_OK);

        let mut words = [0u32; 16];
        let context = Context(words.as_mut_ptr());
        // 2 output blocks, writable, 48 kHz mono, no valid input (ended=true tail drain).
        context.set(0, 2 << 22);
        context.set(1, 1 << 31 | 3 << 27);
        context.set(7, output_apu);
        context.set(9, 1);

        let mut pcm = VecDeque::with_capacity(SAMPLES_PER_BLOCK + 16);
        let cap = pcm.capacity();
        let keep_first = 16usize;
        let pop_count = cap - 32;
        for _ in 0..pop_count {
            pcm.push_back(0);
        }
        for i in 0..keep_first as i16 {
            pcm.push_back((i - 64) * 10);
        }
        for _ in 0..pop_count {
            pcm.pop_front();
        }
        for i in keep_first as i16..SAMPLES_PER_BLOCK as i16 {
            pcm.push_back((i - 64) * 10);
        }
        let (s0, s1) = pcm.as_slices();
        assert!(!s0.is_empty() && !s1.is_empty(), "expected wrapped VecDeque slices");

        let mut voice = Voice {
            decoder: None,
            pcm,
            scratch: Vec::new(),
            frame_buf: Vec::new(),
            skip: 0,
            ended: true,
            trace: Trace {
                since: Instant::now(),
                produced: 0,
                frames: 0,
                bad_frames: 0,
                peak: 0,
                ended_ms: None,
            },
        };
        let ring = Mutex::new(Taken::default());
        assert!(step(context, &mut voice, &ring));
        assert!(voice.pcm.is_empty());
        assert_eq!(voice.trace.peak, 640);
        // SAFETY: output holds at least one 256-byte block.
        let written = unsafe { std::slice::from_raw_parts(output.cast::<u8>(), BLOCK_BYTES) };
        for (i, chunk) in written.as_chunks::<2>().0.iter().enumerate() {
            assert_eq!(i16::from_le_bytes(*chunk), (i as i16 - 64) * 10);
        }
        ApuFree(output);
    }

    /// A decoder thread that does not start leaves no decoder to wake. It
    /// used to be replaced by the calling thread, which never decodes, so
    /// every XMA voice stayed silent and nothing said why.
    #[test]
    fn a_decoder_thread_that_does_not_start_is_not_the_caller() {
        let failed: std::io::Result<std::thread::JoinHandle<()>> =
            Err(std::io::Error::other("injected spawn failure"));
        assert!(decoder_thread(failed).is_none());
        let handle = std::thread::Builder::new().spawn(|| {}).unwrap();
        let id = handle.thread().id();
        let started = decoder_thread(Ok(handle)).expect("a started thread is the decoder");
        assert_eq!(started.id(), id);
        assert_ne!(started.id(), std::thread::current().id());
    }

    /// The deadline `LARP_AUDIO_DEADLINE` judges a take against is the voice's
    /// own output ring, at the voice's own format: 256-byte blocks of 16-bit
    /// samples (128 a block, across the channels), at the rate word 1 names.
    /// Four blocks hold 256 samples a channel: 5.3 ms of stereo at 48 kHz,
    /// 10.7 ms of mono.
    #[test]
    fn the_deadline_is_the_ring_s_own_duration_at_the_title_s_format() {
        assert_eq!(ring_us(4, 2, 48_000), 5_333);
        assert_eq!(ring_us(4, 1, 48_000), 10_666);
        assert_eq!(ring_us(2, 1, 32_000), 8_000);
        assert_eq!(ring_us(32, 2, 44_100), 46_439);
        // Nothing to derive one from: no ring, or a format that is not one. A
        // deadline of 0 judges nothing, so a voice whose format could not be
        // read never reports a miss it did not measure.
        assert_eq!(ring_us(0, 2, 48_000), 0);
        assert_eq!(ring_us(4, 0, 48_000), 0);
        assert_eq!(ring_us(4, 2, 0), 0);
        assert!(!late(60_000, 0), "a deadline of 0 judges nothing");
        assert!(late(5_334, 5_333));
        assert!(!late(5_333, 5_333), "a take exactly one ring later is in time");
    }

    /// A ring carries the three figures the deadline and the line need — its
    /// blocks, its channels and its rate — in one word, and back out again.
    #[test]
    fn a_ring_packs_its_blocks_channels_and_rate_for_the_line() {
        let ring = pack_ring(4, 2, 48_000);
        assert_eq!(unpack_ring(ring), (4, 2, 48_000));
        assert_eq!(deadline_of(ring), 5_333);
        assert_eq!(ring_words(ring), "4 blocks of 128 samples at 48 kHz stereo");
        assert_eq!(
            ring_words(pack_ring(31, 1, 44_100)),
            "31 blocks of 128 samples at 44.1 kHz mono"
        );
    }

    /// A series of takes: the count, the ones that missed the deadline of the
    /// ring they took from, the mixer's own longest gap, and the worst late take
    /// kept with the ring and the thread it names. The two gaps are counted
    /// apart: a mixer that stops for 2 s with every voice in time is not a late
    /// take, and a voice the mixer left past its ring is. A take that came to a
    /// voice out of play is counted at all (see
    /// `a_voice_taken_after_a_long_silence_is_not_late`) and never as a miss.
    /// Then the window's reset: the next window starts empty and the take before
    /// the line is still the take before the next take, so a gap that crosses
    /// the line is measured rather than lost.
    #[test]
    fn a_series_of_takes_counts_the_late_ones_and_the_longest_gap() {
        let _serial = lock(&DEADLINE_TESTS);
        reset_deadline_for_test();
        let ring = pack_ring(4, 2, 48_000);
        let deadline = deadline_of(ring);
        // The first take has no take before it on its voice or on the mixer;
        // then 3 ms (in time), one ring exactly (in time), 30 ms and 1.2 s
        // (late for the voice), 2 ms (in time). Every mixer gap here covers its
        // voice's: the mixer was away for the wait.
        for (voice, mixer) in [
            (None, None),
            (Some(3_000), Some(1_000)),
            (Some(deadline), Some(deadline)),
            (Some(30_000), Some(40_000)),
            (Some(1_200_000), Some(1_500_000)),
            (Some(2_000), Some(500)),
        ] {
            note_feed(voice, mixer, ring, 100, 0, true, 0);
        }
        // The mixer away for 2 s while this voice was taken 1 ms after its own
        // last: the mixer's figure moves, the late count does not.
        note_feed(Some(1_000), Some(2_000_000), ring, 0, 0, true, 0);
        let window = take_window();
        assert_eq!((window.feeds, window.late, window.idle), (7, 2, 0), "{window:?}");
        assert_eq!(window.mixer_gap_us, 2_000_000, "the mixer's own longest gap");
        assert_eq!(window.path_us, 600);
        assert_eq!(window.last_ring, ring);
        let worst = window.worst.expect("the worst late take");
        assert_eq!((worst.gap_us, worst.ring), (1_200_000, ring));
        assert_eq!(worst.thread, thread_of_this());
        assert_eq!(
            worst.submitting,
            larp_gpu::SubmissionState::default(),
            "nothing is submitting in a test"
        );
        let next = take_window();
        assert_eq!(
            (next.feeds, next.late, next.idle, next.mixer_gap_us, next.path_us),
            (0, 0, 0, 0, 0)
        );
        assert!(next.worst.is_none(), "the worst late take was the window's");
        // A 9 ms gap against this ring's 5.3 ms is late, in a window whose mixer
        // stopped for 8 ms of it, and the take before it was the one before the
        // line.
        note_feed(Some(9_000), Some(8_000), ring, 10, 3, true, 0);
        let window = take_window();
        assert_eq!((window.late, window.idle), (1, 0), "{window:?}");
        assert_eq!(window.worst.expect("late").index, 3, "the voice that was late");
        reset_deadline_for_test();
    }

    /// The gate itself, without a title: a voice's wait is judged only as far as
    /// the mixer's own absence cannot account for it.
    #[test]
    fn a_take_is_judged_only_for_the_wait_the_mixer_did_not_spend_away() {
        // The ring's own duration.
        assert!(in_play(5_000, Some(1_000), 5_333), "in cadence: in play");
        assert!(in_play(30_000, Some(30_000), 5_333), "the mixer's own stop");
        assert!(in_play(30_000, Some(25_000), 5_333), "the stop and one ring");
        assert!(!in_play(30_000, Some(1_000), 5_333), "the mixer was serving others");
        assert!(!in_play(45_039_700, Some(500), 92_000), "45 s of silence is not a miss");
        assert!(
            !in_play(9_000, None, 5_333),
            "no mixer gap to attribute the wait to: not judged"
        );
        // A take whose ring could not be read is never counted as out of play
        // for being one: `note_feed` returns before the gate at a 0 deadline.
        assert!(!in_play(60_000, Some(0), 0));
    }

    /// The take path itself, not the counting alone: two voices on different
    /// rings — voice 0 four blocks at 48 kHz stereo (5.3 ms), voice 1 two blocks
    /// at 32 kHz mono (8.0 ms) — with the mixer away for 35 ms and voice 0 taken
    /// 30 ms into that stop. Voice 0's 30 ms against its own 5.3 ms ring is late
    /// (the mixer's absence carried it there); voice 1's take comes 0 ms after
    /// voice 0's and would be late against voice 0's ring, so a judging that
    /// mixed the voices up fails here. Both are in play: the mixer's stop covers
    /// each of their waits, so neither is counted out of play.
    #[test]
    fn a_voice_the_mixer_left_past_its_ring_is_late() {
        let _serial = lock(&DEADLINE_TESTS);
        // The contexts' tests too: this one drives `advance_read`, which the
        // heap and context tests do as well, and the instrument is process-wide.
        let _contexts = lock(&CONTEXT_TESTS);
        reset_deadline_for_test();
        set_deadline_on_for_test(Some(true));
        let mut words = [0u32; 32];
        let state = Xma {
            array: words.as_mut_ptr() as usize,
            slots: vec![Slot::default(), Slot::default()],
        };
        // Both voices were enabled: a take on a slot that is not active is out
        // of play whatever its gap (`note_feed`).
        for slot in &state.slots {
            slot.state.store(SLOT_ACTIVE, Ordering::Release);
        }
        // Four output blocks, 48 kHz stereo; two output blocks, 32 kHz mono.
        state.context(0).unwrap().set(0, 1 << 20 | 4 << 22);
        state.context(0).unwrap().set(1, 1 << 31 | 3 << 27 | 1 << 29);
        state.context(1).unwrap().set(0, 1 << 20 | 2 << 22);
        state.context(1).unwrap().set(1, 1 << 31 | 1 << 27);
        // The clock's own span matters: a synthetic "30 ms ago" needs 30 ms of
        // it, and the epoch begins at the instrument's first call.
        let _ = deadline_now_us();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let now = deadline_now_us();
        assert!(now > 40_000, "only {now} us of clock");
        state.slots[0]
            .last_take_us
            .store(now.saturating_sub(30_000), Ordering::Relaxed);
        state.slots[1]
            .last_take_us
            .store(now.saturating_sub(6_000), Ordering::Relaxed);
        // The mixer's own stop: its last take, from either voice, was 35 ms ago.
        LAST_TAKE_US.store(now.saturating_sub(35_000), Ordering::Relaxed);
        state.advance_read(0, 1);
        state.advance_read(1, 1);
        let window = take_window();
        set_deadline_on_for_test(None);
        reset_deadline_for_test();
        assert_eq!((window.feeds, window.late, window.idle), (2, 1, 0), "{window:?}");
        let worst = window.worst.expect("the starved voice's take is late");
        assert!(worst.gap_us >= 29_000, "{worst:?}");
        assert_eq!(worst.index, 0, "voice 0 was the starved one");
        assert_eq!(
            (worst.ring, worst.thread),
            (pack_ring(4, 2, 48_000), thread_of_this()),
            "its own ring, not voice 1's"
        );
        assert_eq!(window.last_ring, pack_ring(2, 1, 32_000), "the last take was voice 1's");
        assert!(
            window.mixer_gap_us >= 34_000,
            "the mixer was away for the stop: {}",
            window.mixer_gap_us
        );
    }

    /// A voice taken after a long silence is **not** late, and is not a miss at
    /// all: the first real reading counted 190 of 600 takes a second late on
    /// gaps of this shape, which made the count useless. The mixer was serving
    /// other voices throughout, so nothing was draining this voice's ring — the
    /// take is counted out of play, and the interval starts afresh from it, so
    /// the take after the silence is judged like any other.
    #[test]
    fn a_voice_taken_after_a_long_silence_is_not_late() {
        let _serial = lock(&DEADLINE_TESTS);
        let _contexts = lock(&CONTEXT_TESTS);
        reset_deadline_for_test();
        set_deadline_on_for_test(Some(true));
        let mut words = [0u32; 16];
        let state = Xma { array: words.as_mut_ptr() as usize, slots: vec![Slot::default()] };
        state.slots[0].state.store(SLOT_ACTIVE, Ordering::Release);
        state.context(0).unwrap().set(0, 1 << 20 | 4 << 22);
        state.context(0).unwrap().set(1, 1 << 31 | 3 << 27 | 1 << 29);
        let _ = deadline_now_us();
        std::thread::sleep(std::time::Duration::from_millis(60));
        let now = deadline_now_us();
        assert!(now > 50_000, "only {now} us of clock");
        // 50 ms of silence on this voice, nine times its 5.3 ms ring, while the
        // mixer took from another voice 1 ms ago.
        state.slots[0]
            .last_take_us
            .store(now.saturating_sub(50_000), Ordering::Relaxed);
        LAST_TAKE_US.store(now.saturating_sub(1_000), Ordering::Relaxed);
        state.advance_read(0, 1);
        // The take after the silence is measured from the silence's end, so it
        // is judged like any other: a millisecond later and in time, or — if the
        // test's own clock were slow — out of play again. Never a miss.
        state.advance_read(0, 1);
        let window = take_window();
        set_deadline_on_for_test(None);
        reset_deadline_for_test();
        assert_eq!(window.feeds, 2);
        assert_eq!(window.late, 0, "{window:?}");
        assert!(
            window.idle >= 1,
            "the take after the silence is not a miss: {window:?}"
        );
        assert!(window.worst.is_none(), "a resume is not the worst late take");
    }

    /// A voice reused after a disable is not judged against its last life: the
    /// gap is reset where the ring's counters are (`Xma::enable`), or a voice
    /// enabled after a second of silence would read a second-long gap against a
    /// ring that was never late and take the worst-late slot with it.
    #[test]
    fn a_voice_re_enabled_has_no_gap_to_answer_for() {
        let _serial = lock(&DEADLINE_TESTS);
        let _contexts = lock(&CONTEXT_TESTS);
        reset_deadline_for_test();
        set_deadline_on_for_test(Some(true));
        let mut words = [0u32; 16];
        let state = Xma { array: words.as_mut_ptr() as usize, slots: vec![Slot::default()] };
        state.context(0).unwrap().set(0, 1 << 20 | 4 << 22);
        state.context(0).unwrap().set(1, 1 << 31 | 3 << 27 | 1 << 29);
        state.advance_read(0, 1);
        let first = take_window();
        // Longer than the ring lasts: a take now is late unless the gap was
        // reset when the voice came back.
        std::thread::sleep(std::time::Duration::from_millis(20));
        state.disable(0);
        state.enable(0);
        state.advance_read(0, 1);
        let window = take_window();
        set_deadline_on_for_test(None);
        reset_deadline_for_test();
        assert_eq!(first.feeds, 1);
        assert_eq!(
            (window.feeds, window.late, window.idle),
            (1, 0, 0),
            "not late and not out of play: it had no gap to answer for at all: {window:?}"
        );
    }

    /// The format word's two bits of rate and one of channels, as the decoder
    /// reads them: one bit off is half or double the deadline, and nothing else
    /// on the line would say so.
    #[test]
    fn the_format_word_s_rate_and_channels_are_read_as_the_decoder_reads_them() {
        for (bits, rate) in [(0u32, 24_000), (1, 32_000), (2, 44_100), (3, 48_000)] {
            assert_eq!(rate_of(bits << 27), rate, "rate bits {bits}");
            assert_eq!(rate_of(bits << 27 | 1 << 29), rate, "the channels bit is not the rate's");
        }
        assert_eq!(channels_of(0), 1);
        assert_eq!(channels_of(1 << 29), 2);
        // The same ring halves when it is stereo: the 2x a wrong channels bit
        // would take with nothing to say so.
        assert_eq!(ring_us(4, 1, 48_000) / 2, ring_us(4, 2, 48_000));
    }

    /// The tick with the switch off does nothing at all — it returns before it
    /// reads or resets a figure, so a window's counts are still there.
    #[test]
    fn the_line_touches_nothing_with_the_switch_off() {
        let _serial = lock(&DEADLINE_TESTS);
        reset_deadline_for_test();
        note_feed(Some(1_000), Some(1_000), pack_ring(4, 2, 48_000), 10, 0, true, 0);
        set_deadline_on_for_test(Some(false));
        deadline_report();
        let window = take_window();
        set_deadline_on_for_test(None);
        reset_deadline_for_test();
        assert_eq!(window.feeds, 1, "the tick with the switch off consumed nothing");
        assert_eq!(window.path_us, 10);
    }

    /// The blocks a take found waiting: the decoder's write position less the
    /// read position the take came from, modulo the ring — and 0 for a ring
    /// whose size could not be read. The figure a late take's line prints, so a
    /// full ring (the mixer's own absence) cannot be read as an empty one (the
    /// decoder's) — and a full ring, whose positions coincide, is the one case
    /// the modulo alone would report as empty.
    #[test]
    fn the_blocks_a_take_found_waiting_are_the_ring_s_own_words() {
        // Published to block 3, taking from block 1: two blocks waiting.
        assert_eq!(held_blocks(4, 3, 1, true, 1), 2);
        // Nothing published past the read position, and the decoder may write:
        // an empty ring.
        assert_eq!(held_blocks(4, 1, 1, true, 1), 0);
        // The title's own ring, 23 blocks of 128 samples at 32 kHz mono, full:
        // its write position is back on its read position (`publish` cleared the
        // writable bit there), and it held all 23 blocks, not none.
        assert_eq!(
            held_blocks(23, 22, 22, true, 1),
            0,
            "the writer is at the reader, room to write"
        );
        assert_eq!(held_blocks(23, 22, 22, false, 1), 23, "caught up: the ring is full");
        assert_eq!(held_blocks(23, 21, 22, true, 1), 22, "one behind the reader, modulo 23");
        // The same words and a take that took nothing: nothing was ever
        // published, and the figure is the decoder's silence, not a full ring.
        assert_eq!(held_blocks(23, 22, 22, false, 0), 0);
        // No size in the words: nothing was published, and the take is not
        // judged at all (`deadline_of` reads 0).
        assert_eq!(held_blocks(0, 5, 3, false, 1), 0);
        // A write position read out of the field is reduced like the read one.
        assert_eq!(held_blocks(4, 7, 1, true, 1), 2);
        // The window's word: the figure in the high half, so a minimum over it
        // is a minimum over the figure, and its ring rides whole.
        let word = held_words(2, pack_ring(4, 2, 48_000));
        assert_eq!((word >> 32) as u32, 2);
        assert_eq!(unpack_ring(word), (4, 2, 48_000));
        assert!(held_words(1, u64::MAX >> 32) < held_words(2, 0), "the fewer blocks win");
    }

    /// A late take keeps the blocks it found waiting, and the line prints them:
    /// the one figure that says which side was late, since a take that missed
    /// its ring with the ring full was the mixer's own absence and one that
    /// found it empty was the decoder's (`LARP_XMA_PRIORITY`'s question). The
    /// reading is the position *before* the take: voice 0's ring is four blocks,
    /// the decoder had published to block 3 and the mixer was at block 1, so two
    /// blocks were waiting — a take that recorded the position after it would
    /// read one.
    #[test]
    fn a_late_take_records_the_blocks_the_ring_still_held() {
        let _serial = lock(&DEADLINE_TESTS);
        let _contexts = lock(&CONTEXT_TESTS);
        reset_deadline_for_test();
        set_deadline_on_for_test(Some(true));
        let mut words = [0u32; 16];
        let state = Xma { array: words.as_mut_ptr() as usize, slots: vec![Slot::default()] };
        state.slots[0].state.store(SLOT_ACTIVE, Ordering::Release);
        // Four blocks at 48 kHz stereo (5.3 ms), the write position at 3, the
        // read position at 1, the format word as the decoder reads it.
        state.context(0).unwrap().set(0, 1 << 20 | 4 << 22 | 3 << 27);
        state.context(0).unwrap().set(1, 1 << 31 | 3 << 27 | 1 << 29);
        state.context(0).unwrap().set(9, 1);
        let _ = deadline_now_us();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let now = deadline_now_us();
        assert!(now > 40_000, "only {now} us of clock");
        // 30 ms since this voice's take, the mixer away for 35: late, and in
        // play (the mixer's own stop carried it there).
        state.slots[0]
            .last_take_us
            .store(now.saturating_sub(30_000), Ordering::Relaxed);
        LAST_TAKE_US.store(now.saturating_sub(35_000), Ordering::Relaxed);
        state.advance_read(0, 1);
        let window = take_window();
        let line = deadline_line(1.0, &window);
        set_deadline_on_for_test(None);
        reset_deadline_for_test();
        assert_eq!((window.feeds, window.late, window.idle), (1, 1, 0), "{window:?}");
        assert_eq!(window.held, Some((2, 4)), "the blocks waiting before the take");
        assert!(
            line.contains("the fewest blocks any late take found waiting in its ring: 2 of 4"),
            "{line}"
        );
        // A window with nothing late says nothing about blocks: there was no
        // take to read, and a 0 would read as an empty ring.
        assert_eq!(take_window().held, None);
    }

    /// The first take names the thread that makes them, so the log says whose
    /// thread the mixer is: thread 484 in the 2026-12-13 run had no name, and
    /// the start address in the stall's dump was the only way to tell it from
    /// one of ours. A fresh thread, so the name can only have come from this
    /// take — a test's own thread may have taken for an earlier test.
    #[test]
    fn the_first_take_names_the_thread_that_makes_them() {
        let _serial = lock(&DEADLINE_TESTS);
        reset_deadline_for_test();
        let name = std::thread::spawn(|| {
            note_feed(Some(1_000), Some(1_000), pack_ring(4, 2, 48_000), 0, 0, true, 0);
            larp_gpu::thread_name(thread_of_this())
        })
        .join()
        .expect("the take's thread");
        reset_deadline_for_test();
        assert_eq!(name, "title: mixes", "the thread that takes is named for the log");
    }

    /// The line's answers, from one string: the window's takes, its late count
    /// for their own voices, how many of its takes came to voices out of play,
    /// the mixer's longest gap, the bytes of path time, the deadline, and — for
    /// the worst late take — the ring, the thread that took it and what the
    /// layer's submitting thread was doing at that moment.
    #[test]
    fn the_line_says_the_gaps_the_deadline_and_what_the_layer_was_doing() {
        let ring = pack_ring(4, 2, 48_000);
        let worst = WorstTake {
            gap_us: 30_100,
            ring,
            index: 12,
            thread: 6_120,
            thread_name: "title: mixer".to_string(),
            submitting: larp_gpu::SubmissionState {
                phase: 1,
                lists: 32,
                open_us: 1_236_900,
                thread: 740,
            },
            submitter_name: "title: submits".to_string(),
        };
        let busy = DeadlineWindow {
            feeds: 2_744,
            late: 3,
            idle: 0,
            mixer_gap_us: 1_204_600,
            path_us: 110,
            last_ring: ring,
            last_take_ago_ms: Some(0.2),
            held: Some((4, 4)),
            worst: Some(worst),
        };
        assert_eq!(
            deadline_line(1.0, &busy),
            "audio deadline (LARP_AUDIO_DEADLINE), last 1.0 s: 2744 mixer takes, 3 late for their \
             voice, 0 of them to voices out of play, the longest gap between two takes 1204.6 ms; \
             0.11 ms in the take path; the fewest blocks any late take found waiting in its \
             ring: 4 of 4; the worst late take is a gap of 30.1 ms against 5.3 ms (the \
             ring it took from: 4 blocks of 128 samples at 48 kHz stereo) on voice 12, on thread \
             6120 \"title: mixer\", and the layer then: the submitting thread is preparing a \
             submission (of 32 lists) for 1236.9 ms, on thread 740 \"title: submits\""
        );
        // Nothing late, and the takes that came to voices out of play named
        // apart from it: what "late" would have meant still prints, from the
        // ring of the last take, or a quiet window reads as a deadline that was
        // never applied.
        let quiet = DeadlineWindow {
            feeds: 2_744,
            late: 0,
            idle: 190,
            mixer_gap_us: 6_100,
            path_us: 110,
            last_ring: ring,
            last_take_ago_ms: Some(0.2),
            held: None,
            worst: None,
        };
        assert_eq!(
            deadline_line(1.0, &quiet),
            "audio deadline (LARP_AUDIO_DEADLINE), last 1.0 s: 2744 mixer takes, none late for \
             their voice, 190 of them to voices out of play, the longest gap between two takes 6.1 \
             ms; 0.11 ms in the take path; late would mean past 5.3 ms: the ring of the last take, \
             4 blocks of 128 samples at 48 kHz stereo"
        );
        // A ring the words could not give: nothing was judged, and the line says
        // which silence this is rather than printing "past 0.0 ms".
        let unreadable = DeadlineWindow {
            feeds: 7,
            late: 0,
            idle: 0,
            mixer_gap_us: 2_000,
            path_us: 80,
            last_ring: pack_ring(0, 2, 48_000),
            last_take_ago_ms: Some(0.1),
            held: None,
            worst: None,
        };
        assert_eq!(
            deadline_line(1.0, &unreadable),
            "audio deadline (LARP_AUDIO_DEADLINE), last 1.0 s: 7 mixer takes, none late for their \
             voice, 0 of them to voices out of play, the longest gap between two takes 2.0 ms; 0.08 \
             ms in the take path; the ring of the last take could not be read, so no take was \
             judged against a deadline"
        );
        // A window with no take at all: the mixer stopped, which is the case
        // this line exists for — with how long ago its last take was.
        let stopped = DeadlineWindow {
            feeds: 0,
            late: 0,
            idle: 0,
            mixer_gap_us: 0,
            path_us: 0,
            last_ring: ring,
            last_take_ago_ms: Some(3_456.7),
            held: None,
            worst: None,
        };
        assert_eq!(
            deadline_line(1.0, &stopped),
            "audio deadline (LARP_AUDIO_DEADLINE), last 1.0 s: no take in the window; the last was \
             3456.7 ms ago"
        );
        // Before audio starts there is nothing to say.
        let before = DeadlineWindow {
            feeds: 0,
            late: 0,
            idle: 0,
            mixer_gap_us: 0,
            path_us: 0,
            last_ring: 0,
            last_take_ago_ms: None,
            held: None,
            worst: None,
        };
        assert_eq!(
            deadline_line(1.0, &before),
            "audio deadline (LARP_AUDIO_DEADLINE), last 1.0 s: no take in the window"
        );
    }

    /// Fail-closed and off until asked: with the switch off a take reads no
    /// clock and notes nothing, so the mixer's own path is what it was.
    #[test]
    fn the_deadline_is_off_until_asked() {
        let _serial = lock(&DEADLINE_TESTS);
        reset_deadline_for_test();
        set_deadline_on_for_test(Some(false));
        assert!(!deadline_on());
        assert!(take_begun().is_none(), "a take with the switch off reads no clock");
        set_deadline_on_for_test(Some(true));
        assert!(deadline_on());
        assert!(take_begun().is_some());
        set_deadline_on_for_test(None);
        reset_deadline_for_test();
    }
}
/// Sizes and offsets as the console lays them out.
#[cfg(test)]
mod abi {
    use super::*;

    #[test]
    fn layouts_match_the_console() {
        assert_layout!(ShapeContexts, 96, { counts: 0, arrays: 24, apu: 72 });
        assert_layout!(Message, 28, { kind: 0, dropped: 4, usec: 8, data: 12 });
    }
}
