//! Fills of table constant views done at the list's close, on the thread
//! that records it, instead of by the submitting thread at submission.
//! A fill the close does not take stays a step of the submission.
//!
//! A table's constant view reads its bytes from the list's scratch memory,
//! filled from title memory (`draw.rs` `table_constants`). A fill whose
//! source lies in the transient pool, the one reservation labelled GPU
//! execute-read (`crate::regions::in_execute_read`), is done when the
//! title closes the list (`HostList::close`, at the title's Close or at a
//! cut): the GPU never writes that memory, so no title copy, shader or
//! flight changes it and no step of a submission orders against it; its
//! pages are reused only once the GPU passed the submission that released
//! them; the title's upload functions write a range before they bind it;
//! and what the title hands its callers to write is written by the
//! recording context before it closes the list (the premise; the check
//! below counts it).

#[cfg(feature = "diagnostics")]
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Since the last report: fills done at a close and their bytes, their
/// microseconds summed over threads, the closes that did any; fills left
/// to the submission with the source outside the transient pool, and the
/// bytes of those left; fills held for a
/// close that the submission did (no close came); the check's fills
/// compared, different and their bytes that differ.
#[cfg(feature = "diagnostics")]
static COUNTS: [AtomicU64; 11] = [const { AtomicU64::new(0) }; 11];

#[cfg(feature = "diagnostics")]
mod at {
    pub(super) const DONE: usize = 0;
    pub(super) const DONE_BYTES: usize = 1;
    pub(super) const DONE_US: usize = 2;
    pub(super) const CLOSES: usize = 3;
    pub(super) const LEFT_ELSEWHERE: usize = 4;
    pub(super) const LEFT: usize = 5;
    pub(super) const LEFT_BYTES: usize = 6;
    pub(super) const UNCLOSED: usize = 7;
    pub(super) const COMPARED: usize = 8;
    pub(super) const DIFFERENT: usize = 9;
    pub(super) const DIFFERENT_BYTES: usize = 10;
}

#[cfg(feature = "diagnostics")]
fn add(i: usize, n: u64) {
    COUNTS[i].fetch_add(n, Relaxed);
}

/// A list's fills held for its close: (destination in its scratch memory,
/// source in title memory, bytes); with the check, the bytes each copied
/// and where they are kept.
#[derive(Default)]
pub(crate) struct AtClose {
    fills: Vec<(usize, usize, usize)>,
    #[cfg(feature = "diagnostics")]
    kept: Vec<u8>,
    /// (source, bytes, offset in `kept`).
    #[cfg(feature = "diagnostics")]
    copied: Vec<(usize, usize, usize)>,
}

impl AtClose {
    /// Whether a fill of `len` bytes from `src` (made by `from`) is held for
    /// the close, then held; else it stays a step of the submission.
    pub(crate) fn hold(&mut self, dst: usize, src: usize, len: usize, from: crate::host::StepFrom) -> bool {
        if from != crate::host::StepFrom::FillTable {
            return false;
        }
        if !crate::regions::in_execute_read(src, len) {
            #[cfg(feature = "diagnostics")]
            {
                add(at::LEFT_ELSEWHERE, 1);
                add(at::LEFT, 1);
                add(at::LEFT_BYTES, len as u64);
            }
            return false;
        }
        self.fills.push((dst, src, len));
        true
    }

    /// The held fills, done now on this thread: at the list's close, or
    /// (`closed` false) by the submission for a list that came to it
    /// without one.
    pub(crate) fn run(&mut self, closed: bool) {
        if self.fills.is_empty() {
            return;
        }
        let _zone = larp_tracy::zone!("list: fills of table constant views at the close");
        #[cfg(feature = "diagnostics")]
        {
            let started = std::time::Instant::now();
            for &(dst, src, len) in &self.fills {
                // Its source in place where views the runtime mapped show it
                // (`crate::safecopy::read`), as the step at submission reads it.
                let read = crate::safecopy::step();
                // With the check, the bytes are kept for [`Self::check`].
                let offset = self.kept.len();
                self.kept.resize(offset + len, 0);
                crate::host::copy_mapped(self.kept[offset..].as_mut_ptr(), src as *const u8, len, false);
                // SAFETY: `dst` is `len` bytes of the list's scratch memory,
                // which it holds until its reset; `kept` is ours.
                unsafe { std::ptr::copy_nonoverlapping(self.kept[offset..].as_ptr(), dst as *mut u8, len) };
                self.copied.push((src, len, offset));
                crate::safecopy::count_step(crate::host::StepFrom::FillTable, read.how(), len);
                drop(read);
                add(if closed { at::DONE_BYTES } else { at::LEFT_BYTES }, len as u64);
            }
            let n = self.fills.len() as u64;
            if closed {
                add(at::DONE, n);
                add(at::CLOSES, 1);
                add(at::DONE_US, started.elapsed().as_micros() as u64);
            } else {
                add(at::UNCLOSED, n);
                add(at::LEFT, n);
            }
        }
        #[cfg(not(feature = "diagnostics"))]
        {
            let _ = closed;
            // One look at the span the fills' sources lie in, instead of the
            // region, commit, span and view locks that
            // `crate::host::copy_mapped` takes per fill (five global locks per
            // 256 B–4 KiB fill, across every recording thread). The answers
            // hold: each fill is copied in place
            // (`crate::safecopy::copy_known`). Any other answer - a gap in
            // the span included - sends every fill the per-fill way, as
            // before, and so does a fill whose in-place read faulted.
            let mut per_fill: Vec<usize> = Vec::new();
            if let Some((at, span)) = source_bounds(&self.fills) {
                let taken = crate::regions::touches_taken(at, span);
                // A heap the title committed at its reservation is no view of
                // the runtime's, so neither the reading nor the views is
                // asked about it (`crate::safecopy::read` decides it the same
                // way).
                let committed = !taken && crate::regions::in_committed_heap(at, span);
                // While the runtime cannot change what the span shows, held
                // across the copies below: the views' answer holds only while
                // nothing changes the mapping, and `crate::watch` wants one
                // such hold a thread and never across anything that maps
                // title memory, which is why it is dropped before a per-fill
                // copy.
                let held = (!taken && !committed)
                    .then(|| crate::watch::title_memory_reading_now(at, span))
                    .flatten();
                let shown = held.is_some() && crate::titleviews::shown(at, span);
                if in_place(taken, committed, shown) {
                    for (i, &(dst, src, len)) in self.fills.iter().enumerate() {
                        if len > 0 && !crate::safecopy::copy_known(src as *const u8, dst as *mut u8, len) {
                            per_fill.push(i);
                        }
                    }
                } else {
                    per_fill.extend(0..self.fills.len());
                }
                drop(held);
            }
            // The fills that were not copied in place, and only those: the
            // whole list when the span's checks failed, one fill when its
            // in-place read faulted.
            for i in per_fill {
                let (dst, src, len) = self.fills[i];
                crate::host::copy_mapped(dst as *mut u8, src as *const u8, len, false);
            }
        }
        self.fills.clear();
    }

    /// Diagnostics builds, at the list's submission: each fill's bytes, kept
    /// at the close, against its source now, which the fill at submission
    /// would copy.
    #[cfg(feature = "diagnostics")]
    pub(crate) fn check(&mut self) {
        if self.copied.is_empty() {
            return;
        }
        static SAID: AtomicU64 = AtomicU64::new(0);
        let mut now: Vec<u8> = Vec::new();
        for &(src, len, offset) in &self.copied {
            now.clear();
            now.resize(len, 0);
            // Read as the fill at submission reads it.
            let read = crate::safecopy::step();
            crate::host::copy_mapped(now.as_mut_ptr(), src as *const u8, len, false);
            drop(read);
            add(at::COMPARED, 1);
            let then = &self.kept[offset..offset + len];
            if then != now.as_slice() {
                let differ = then.iter().zip(&now).filter(|(a, b)| a != b).count();
                let first = then.iter().zip(&now).position(|(a, b)| a != b).unwrap_or(0);
                add(at::DIFFERENT, 1);
                add(at::DIFFERENT_BYTES, differ as u64);
                if SAID.fetch_add(1, Relaxed) < 16 {
                    tracing::warn!(
                        "fills of table constant views: one filled at its list's close differs from its source at \
                         submission: {src:#x}+{len:#x}, {differ} bytes, the first at +{first:#x} ({}) (the first 16)",
                        crate::regions::describe(crate::regions::base_of(src))
                    );
                }
            }
        }
        self.kept.clear();
        self.copied.clear();
    }

    /// Whether no fill is held.
    pub(crate) fn is_empty(&self) -> bool {
        self.fills.is_empty()
    }

    /// At the list's reset.
    pub(crate) fn reuse(&mut self) {
        use crate::host::Reuse;
        self.fills.reuse();
        #[cfg(feature = "diagnostics")]
        {
            self.kept.reuse();
            self.copied.reuse();
        }
    }
}

/// Diagnostics: the report's line, per frame.
#[cfg(feature = "diagnostics")]
pub(crate) fn line(frames: f64) {
    let c: Vec<f64> = COUNTS.iter().map(|c| c.swap(0, Relaxed) as f64).collect();
    let f = |i: usize| c[i] / frames;
    if f(at::DONE) + f(at::LEFT) == 0.0 {
        return;
    }
    let check = format!(
        "; check: {:.0} compared with their source at submission, {:.1} different ({:.0} bytes)",
        f(at::COMPARED),
        f(at::DIFFERENT),
        f(at::DIFFERENT_BYTES)
    );
    tracing::debug!(
        "  fills of table constant views per frame: {:.0} done at their list's close ({:.2} MB, {:.2} ms summed over the \
         recording threads, at {:.0} closes); {:.0} left to the submission ({:.2} MB): {:.0} with the source \
         outside the transient pool, {:.0} held for a close that did not come{check}",
        f(at::DONE),
        f(at::DONE_BYTES) / 1e6,
        f(at::DONE_US) / 1e3,
        f(at::CLOSES),
        f(at::LEFT),
        f(at::LEFT_BYTES) / 1e6,
        f(at::LEFT_ELSEWHERE),
        f(at::UNCLOSED),
    );
}

/// The span of title memory the sources of `fills` (`(dst, src, len)`)
/// lie in: its start and length, from the first byte of the lowest to the
/// end of the highest, empty fills left out. None when every fill is
/// empty. The batched checks at the close look at it once for all the
/// fills: a span that touches what they refuse (gaps included) sends every
/// fill the per-fill way, as before.
#[cfg_attr(feature = "diagnostics", allow(dead_code))]
fn source_bounds(fills: &[(usize, usize, usize)]) -> Option<(usize, usize)> {
    let mut min_src = usize::MAX;
    let mut max_end = 0usize;
    for &(_, src, len) in fills {
        if len > 0 {
            min_src = min_src.min(src);
            max_end = max_end.max(src.saturating_add(len));
        }
    }
    (max_end > min_src).then(|| (min_src, max_end - min_src))
}

/// Whether a close does its fills in place, from the checks it batches
/// ([`AtClose::run`]): the span their sources lie in touches nothing taken,
/// and either lies in a heap the title committed at its reservation, or is
/// shown by views the runtime mapped (`shown`, taken under the watch's read
/// lock, so it is false when that lock could not be had). Any other answer
/// - a gap in the span included - sends every fill the per-fill way, as
/// before.
#[cfg_attr(feature = "diagnostics", allow(dead_code))]
fn in_place(taken: bool, committed: bool, shown: bool) -> bool {
    !taken && (committed || shown)
}

#[cfg(test)]
mod source_bounds_tests {
    use super::source_bounds;

    #[test]
    fn the_span_runs_from_the_lowest_source_to_the_highest_end() {
        assert_eq!(source_bounds(&[]), None);
        assert_eq!(source_bounds(&[(1, 0x5000, 0), (2, 0x9000, 0)]), None);
        assert_eq!(source_bounds(&[(1, 0x5000, 0x100)]), Some((0x5000, 0x100)));
        // Out of order, with a gap and an empty fill outside the others.
        assert_eq!(
            source_bounds(&[(1, 0x8000, 0x40), (2, 0x5000, 0x100), (3, 0x1000, 0), (4, 0x6000, 0x1000)]),
            Some((0x5000, 0x3040))
        );
        // A source at the top of memory does not wrap.
        assert_eq!(source_bounds(&[(1, usize::MAX - 4, 16)]), Some((usize::MAX - 4, 4)));
    }
}

#[cfg(test)]
mod in_place_tests {
    use super::in_place;

    /// A span a taken buffer meets is never copied in place, whatever else
    /// says; a committed heap's span is, and one the views show is, and
    /// every other answer is the per-fill way.
    #[test]
    fn only_a_span_nothing_taken_meets_and_a_heap_or_the_views_show_is_copied_in_place() {
        let mut in_place_ways = Vec::new();
        for taken in [false, true] {
            for committed in [false, true] {
                for shown in [false, true] {
                    let way = in_place(taken, committed, shown);
                    assert_eq!(way, !taken && (committed || shown), "{taken} {committed} {shown}");
                    if way {
                        in_place_ways.push((taken, committed, shown));
                    }
                }
            }
        }
        assert_eq!(
            in_place_ways,
            vec![(false, false, true), (false, true, false), (false, true, true)],
            "the three answers that copy in place, and no others"
        );
    }
}

#[cfg(test)]
mod run_tests {
    use super::AtClose;

    /// The bytes of a source, 1 KiB of them.
    fn source() -> Vec<u8> {
        (0..1024u32).map(|i| (i % 251) as u8).collect()
    }

    /// A close whose fills cannot be batched - the span their sources lie in
    /// is met by a taken buffer - copies every fill the per-fill way, and
    /// what it leaves in the destination is what the per-fill path always
    /// left: the source's bytes, fill by fill.
    #[test]
    fn a_close_whose_span_cannot_be_batched_fills_every_fill_anyway() {
        let src = source();
        let mut dst = vec![0u8; src.len()];
        let mut close = AtClose::default();
        close.fills.push((dst.as_mut_ptr() as usize, src.as_ptr() as usize, 256));
        close.fills.push((dst.as_mut_ptr() as usize + 512, src.as_ptr() as usize + 512, 256));
        // Between the two fills, inside the span they lie in: no fill reads
        // it, and the span's check fails on it as it always did.
        let between = src.as_ptr() as usize + 300;
        assert!(crate::regions::take(between, 8), "a buffer of the span is the GPU's");
        close.run(true);
        assert_eq!(&dst[..256], &src[..256], "the first fill");
        assert_eq!(&dst[512..768], &src[512..768], "the second");
        assert_eq!(&dst[256..512], &[0u8; 256][..], "and nothing else written");
        assert!(crate::regions::untake(between), "the buffer is ours again");
        assert!(close.is_empty(), "the fills are done");
    }

    /// A close whose span lies in a heap the title committed at its
    /// reservation copies its fills in place, and leaves the same bytes
    /// there; one that has no fill with bytes does nothing and clears.
    #[test]
    fn a_close_over_a_committed_span_fills_in_place() {
        let src = source();
        crate::regions::committed_at_its_reservation(src.as_ptr() as usize, src.len());
        let mut dst = vec![0u8; src.len()];
        let mut close = AtClose::default();
        close.fills.push((dst.as_mut_ptr() as usize, src.as_ptr() as usize, 512));
        close.fills.push((dst.as_mut_ptr() as usize + 512, src.as_ptr() as usize + 512, 512));
        close.run(true);
        assert_eq!(dst[..], src[..], "every fill, in place");
        assert!(close.is_empty(), "the fills are done");

        // Empty fills: a span of no bytes is no question, and there is
        // nothing to copy either way.
        let mut empty = AtClose::default();
        empty.fills.push((dst.as_mut_ptr() as usize, src.as_ptr() as usize, 0));
        empty.run(false);
        assert!(empty.is_empty(), "cleared, with nothing copied");
        assert_eq!(dst[..], src[..], "and nothing written");
    }
}
