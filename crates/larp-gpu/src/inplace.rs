//! `LARP_INPLACE_OBJECTS=1` (opt-in, default off): buffer objects' and taken
//! buffers' copies in card memory the CPU maps (GPU_UPLOAD), their bytes
//! written into them in place where that is as safe as the queued copy it
//! replaces.
//!
//! The queued copy (`crate::shadow::owned_upload`, `owned_sends`) puts the
//! bytes up on the copy queue ahead of the next submission, and every
//! submission waits for the copy queue (`Host::behind_copies`): the copy-queue
//! wait is a large part of the graphics queue's idle a frame. Written in
//! place, the bytes need no copy and no wait.
//!
//! The cut. A queued copy goes with the first host submission that takes the
//! sends after it was queued (`crate::shadow::owned_sends`, inside
//! `Host::submit` under the submission lock, under `OWNED_SENDS`'s lock).
//! Writes in place are numbered by the same moment: [`crate::shadow::cut`] is
//! called in every `Host::submit` right after the submission's sends were
//! taken, under `OWNED_SENDS`'s lock, and it waits for the bytes of every
//! write in place decided before it. A write in place decided before
//! submission `n`'s cut is seen by `n` whole, exactly as a copy queued then
//! would be.
//!
//! Per copy (every upload writes the copy whole, so the copy is the unit,
//! where the fed heap cuts its one buffer into stripes), two marks, each a
//! host submission number:
//! - `COPY`: the submission whose cut took the newest queued copy of the
//!   copy, or [`PENDING`] while that copy waits for a cut. Its copy has run
//!   once that submission has finished (`crate::host::finished`). Until then
//!   an in-place write could be overwritten by that older copy, so the copy
//!   is queued.
//! - `DIRECT`: the first submission that can see the copy's newest write in
//!   place: the one after the newest cut when the write was decided. While
//!   that submission is cut and not finished, an in-place write could change
//!   bytes it reads, so the copy is queued instead: its copy goes with the
//!   next cut.
//!
//! A write in place decided while a cut submission has not been handed to the
//! card (`CUT > EXECUTED`) also falls back to its queued copy: it would be
//! stamped for the next submission yet land ahead of that one's GPU reads.
//! This is the discipline of `crate::heapfeed::direct`, kept separately for
//! these copies: their marks live in the copies themselves (`Copy`), and
//! their writes and cut are ordered by `OWNED_SENDS`'s lock.
//!
//! A new copy starts with `COPY` [`PENDING`], so its first upload is queued,
//! as before. Only a buffer object's copy (`Shadow::uploaded_copy`) and a
//! taken buffer's copy (`Shadow::owned_copy`, not a readback object) are made
//! in mapped memory, and only where the switch is on and the device has GPU
//! upload heaps (`D3D12_FEATURE_D3D12_OPTIONS16::GPUUploadHeapSupported`).
//! Everywhere else the copy is unmapped and its upload queues as before.
//! Readback objects' copies (`crate::copyback`) stay on the old path.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

/// A copy's `COPY` mark while its newest queued copy waits for a cut.
pub(crate) const PENDING: u64 = u64::MAX;

/// Whether a write in place is safe for a copy whose marks are `copy` and
/// `direct`, with submissions up to `cut` cut and up to `finished` done.
pub(crate) fn may_write(copy: u64, direct: u64, finished: u64, cut: u64) -> bool {
    let copy_landed = copy <= finished;
    let seen_in_flight = direct > finished && direct <= cut;
    copy_landed && !seen_in_flight
}

/// Why an upload of a mapped copy is queued instead of written in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Queued {
    /// The copy is not in mapped memory (the switch off, no GPU upload heap,
    /// or a class that keeps the old copy).
    Unmapped,
    /// A queued copy into the same copy has not run (or not been cut).
    CopyPending,
    /// A submission in flight is the first to see the copy's newest write in
    /// place.
    InFlight,
    /// A cut submission has not been handed to the card yet.
    PostCut,
}

/// What an upload of a buffer object's or taken buffer's copy does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    InPlace,
    Queued(Queued),
}

/// What kind of copy an upload is for (the counters only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Class {
    Object,
    Taken,
}

/// The pure decision: in place only when the copy is mapped, its queued copy
/// has landed, no submission in flight reads it as its first viewer, and no
/// cut submission waits to be handed to the card.
pub(crate) fn decide(mapped: bool, copy: u64, direct: u64, finished: u64, cut: u64, post_cut: bool) -> Decision {
    if !mapped {
        return Decision::Queued(Queued::Unmapped);
    }
    if copy > finished {
        return Decision::Queued(Queued::CopyPending);
    }
    if !may_write(copy, direct, finished, cut) {
        return Decision::Queued(Queued::InFlight);
    }
    if post_cut {
        return Decision::Queued(Queued::PostCut);
    }
    Decision::InPlace
}

/// One copy's marks and, when made in mapped card memory, its CPU mapping.
pub(crate) struct Copy {
    mapped: usize,
    copy: AtomicU64,
    direct: AtomicU64,
}

impl Default for Copy {
    fn default() -> Self {
        Self::unmapped()
    }
}

impl Copy {
    /// A copy in memory the CPU does not map: its uploads queue as before.
    pub(crate) fn unmapped() -> Copy {
        Copy { mapped: 0, copy: AtomicU64::new(PENDING), direct: AtomicU64::new(0) }
    }

    /// A copy made in mapped `GPU_UPLOAD` memory, the mapping the whole copy.
    pub(crate) fn mapped(ptr: *mut u8) -> Copy {
        IN_USE.store(true, Release);
        Copy { mapped: ptr as usize, copy: AtomicU64::new(PENDING), direct: AtomicU64::new(0) }
    }

    pub(crate) fn is_mapped(&self) -> bool {
        self.mapped != 0
    }

    /// The CPU mapping of the copy's card buffer (whole copy).
    pub(crate) fn dst(&self) -> *mut u8 {
        self.mapped as *mut u8
    }

    /// [`decide`] for this copy's marks.
    pub(crate) fn decide(&self, finished: u64, cut: u64, post_cut: bool) -> Decision {
        decide(self.mapped != 0, self.copy.load(Relaxed), self.direct.load(Relaxed), finished, cut, post_cut)
    }

    /// The copy's bytes were written in place with submissions up to `cut`
    /// cut: the next one is the first to see it.
    pub(crate) fn wrote(&self, cut: u64) {
        if self.mapped != 0 {
            self.direct.fetch_max(cut + 1, Relaxed);
        }
    }

    /// The copy's bytes were queued for a copy: pending until a cut takes it.
    pub(crate) fn queued(&self) {
        if self.mapped != 0 {
            self.copy.store(PENDING, Relaxed);
        }
    }

    /// Submission `number`'s take of the queued copies includes one into
    /// this copy.
    pub(crate) fn sent(&self, number: u64) {
        if self.mapped != 0 {
            self.copy.store(number, Relaxed);
        }
    }
}

/// Whether any copy has been made in mapped memory: nothing to cut or wait
/// for before the first one.
static IN_USE: AtomicBool = AtomicBool::new(false);

/// Whether writes in place may be in use: one load.
pub(crate) fn in_use() -> bool {
    IN_USE.load(Acquire)
}

/// The newest host submission past its cut ([`cut_locked`]). Set under
/// `OWNED_SENDS`'s lock.
static CUT: AtomicU64 = AtomicU64::new(0);

/// The newest host submission whose lists were handed to the card
/// ([`executed`], fired from `Host::submit` right after the execute, on every
/// path past the cut via a guard).
static EXECUTED: AtomicU64 = AtomicU64::new(0);

/// Serializes the card-buffer memcpys of writes decided in place, in
/// announcement order. Taken while `OWNED_SENDS` is still held (so memcpy
/// order matches decision order) and released after the bytes land and
/// drain; never the reverse order.
static WRITE_ORDER: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Raised at each cut, under `OWNED_SENDS`'s lock; writes in place decided
/// under it are counted in [`WRITING`] by its parity until their bytes are
/// written.
static EPOCH: AtomicU64 = AtomicU64::new(0);
static WRITING: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Counters since the last line: buffer objects written in place (count,
/// bytes), taken buffers written in place (count, bytes), asked to queue with
/// a copy pending (count, bytes), asked to queue because the copy was seen in
/// flight or a cut was not yet executed (count, bytes).
static COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

/// The current cut's submission number, under `OWNED_SENDS`'s lock.
pub(crate) fn cut_now() -> u64 {
    CUT.load(Relaxed)
}

/// Whether a cut submission has not been handed to the card yet: writes in
/// place must fall back to their queued copies meanwhile.
pub(crate) fn post_cut() -> bool {
    CUT.load(Acquire) != EXECUTED.load(Acquire)
}

/// Submission `number` is past its last take of the copies' sends, under
/// `OWNED_SENDS`'s lock: from here on a write in place is first seen by the
/// next one. The epoch whose writes the cut waits for ([`wait_written`]).
pub(crate) fn cut_locked(number: u64) -> u64 {
    CUT.fetch_max(number, Relaxed);
    EPOCH.fetch_add(1, Relaxed)
}

/// Submission `number`'s lists were handed to the card: from here on a write
/// decided in place is first seen by a later submission, so the post-cut
/// window closes. `fetch_max` so a stale fire can never move it back.
pub(crate) fn executed(number: u64) {
    EXECUTED.fetch_max(number, Relaxed);
}

/// `n` writes in place decided under `OWNED_SENDS`'s lock (held): counted
/// until their bytes are written ([`written`]); the epoch to give it.
pub(crate) fn writing(n: usize) -> u64 {
    let epoch = EPOCH.load(Relaxed);
    WRITING[(epoch & 1) as usize].fetch_add(n as u64, Release);
    epoch
}

/// The `n` writes of `epoch` ([`writing`]) have their bytes in the card
/// buffer. The fence drains the processor's write-combining buffers first:
/// an `SFENCE` on x86-64, a `SeqCst` fence elsewhere.
pub(crate) fn written(epoch: u64, n: usize) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: `SFENCE` only orders the CPU's own stores; no memory is
    // touched.
    unsafe {
        std::arch::x86_64::_mm_sfence()
    };
    #[cfg(not(target_arch = "x86_64"))]
    std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
    WRITING[(epoch & 1) as usize].fetch_sub(n as u64, Release);
}

/// The card-buffer memcpy order of writes decided in place: take while
/// `OWNED_SENDS`'s lock is still held, hold across the bytes landing and
/// draining. Never acquire `OWNED_SENDS`'s lock while this is held.
pub(crate) fn write_order() -> std::sync::MutexGuard<'static, ()> {
    WRITE_ORDER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Waits until the writes in place of `epoch` (decided before its cut) have
/// their bytes in the card buffer: a short spin, then yields, then 1 ms sleep
/// backoff to avoid Windows priority-inversion starvation. `OWNED_SENDS`'s
/// lock is not held.
pub(crate) fn wait_written(epoch: u64) {
    let writing = &WRITING[(epoch & 1) as usize];
    for _ in 0..2_000 {
        if writing.load(Acquire) == 0 {
            return;
        }
        std::hint::spin_loop();
    }
    let mut yields = 0u32;
    while writing.load(Acquire) != 0 {
        if yields < 256 {
            yields += 1;
            std::thread::yield_now();
        } else {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

/// Counts a decision for an upload of `bytes` (`crate::shadow::owned_upload`).
/// Unmapped copies are master's path and counted nowhere here.
pub(crate) fn record_decision(decision: Decision, bytes: u64) {
    match decision {
        Decision::InPlace | Decision::Queued(Queued::Unmapped) => {}
        Decision::Queued(Queued::CopyPending) => {
            COUNTS[4].fetch_add(1, Relaxed);
            COUNTS[5].fetch_add(bytes, Relaxed);
        }
        Decision::Queued(Queued::InFlight | Queued::PostCut) => {
            COUNTS[6].fetch_add(1, Relaxed);
            COUNTS[7].fetch_add(bytes, Relaxed);
        }
    }
}

/// Counts bytes written in place.
pub(crate) fn record_in_place(class: Class, bytes: u64) {
    let i = match class {
        Class::Object => 0,
        Class::Taken => 2,
    };
    COUNTS[i].fetch_add(1, Relaxed);
    COUNTS[i + 1].fetch_add(bytes, Relaxed);
}

/// The meter's line, beside the copy queue's (`Host::copy_line`), when
/// anything was counted since the last one.
pub(crate) fn line(frames: f64) {
    let c: [u64; 8] = std::array::from_fn(|i| COUNTS[i].swap(0, Relaxed));
    if c.iter().all(|&v| v == 0) {
        return;
    }
    let in_place = c[0] + c[2];
    let all = in_place + c[4] + c[6];
    tracing::info!(
        "the buffer objects and taken buffers written in place (LARP_INPLACE_OBJECTS=1) per frame: buffer objects {:.1} ranges ({:.2} MB), \
         taken buffers {:.1} ({:.2} MB); queued instead, a copy into the buffer still pending {:.1} ({:.3} MB), \
         seen by a submission in flight or a cut not yet executed {:.1} ({:.3} MB); {:.2} % in place",
        c[0] as f64 / frames,
        c[1] as f64 / 1e6 / frames,
        c[2] as f64 / frames,
        c[3] as f64 / 1e6 / frames,
        c[4] as f64 / frames,
        c[5] as f64 / 1e6 / frames,
        c[6] as f64 / frames,
        c[7] as f64 / 1e6 / frames,
        if all == 0 { 0.0 } else { 100.0 * in_place as f64 / all as f64 },
    );
}

#[cfg(test)]
mod tests {
    use super::may_write;

    #[test]
    fn a_pending_copy_keeps_the_copy_queued() {
        assert!(!may_write(10, 0, 9, 9));
        assert!(!may_write(10, 0, 9, 12));
        assert!(may_write(10, 0, 10, 12));
        assert!(!may_write(super::PENDING, 0, u64::MAX - 1, u64::MAX - 1));
    }

    #[test]
    fn a_submission_in_flight_that_sees_the_copy_keeps_it_queued() {
        assert!(!may_write(0, 7, 6, 7));
        assert!(may_write(0, 7, 6, 6));
        assert!(may_write(0, 7, 7, 9));
    }
}
