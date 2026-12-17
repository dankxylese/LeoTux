//! Whether a submission's lists may skip the wait for the copy queue's
//! fence (`LARP_COPY_WAIT_SMART`, opt-in, default off).
//!
//! The host puts every submission's queue behind the copy queue's fence,
//! for every copy sent to the copy queue so far (`Host::behind_copies`).
//! A submission's lists need that only where they read — or write — bytes
//! one of those copies writes. With the switch on, the wait is put on the
//! queue only when such a copy is pending and a range of its destination
//! is touched by this submission's lists or by an earlier submission's
//! lists the card may still run; otherwise the wait is left for a later
//! submission, and the submission's retirement (host `FINISHED`: its
//! upload memory, the copy queue's lists, the copies' destinations) still
//! waits for the copy queue's fence behind what it sent.
//!
//! The proof is here, free of the host: [`skip_wait`] over what the copy
//! queue was sent since the host queue last went behind it ([`Pending`])
//! and the ranges the host copies' readers touch (`current` for this
//! submission's lists, `earlier` for in-flight submissions of the same
//! queue before it). A destination that is not known (`Pending::add` of
//! `None`), or nothing pending recorded at all: the proof is unavailable
//! and the wait is kept, as it is with the switch off.
//!
//! Ranges are in the space the host copies' readers use: the host copy
//! (its `Shadow` pointer, as the layer keys them) and the title bytes
//! `[from, to)` the copy writes.

/// A range `[from, to)` of host copy `shadow` that a copy writes or a
/// submission's lists touch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Dest {
    /// The host copy, by its `Shadow` pointer (for a buffer of pieces, the
    /// buffer's host copy).
    pub(crate) shadow: usize,
    /// The first byte, in the copy's title-address space.
    pub(crate) from: u64,
    /// One past the last byte.
    pub(crate) to: u64,
}

/// The destinations of the copies the copy queue was sent, for one host
/// queue, since that queue last went behind the copy queue's fence.
/// Touched only under the submission lock (`Host::submitted`: `note_copy_dests`
/// from `copy_send_refs`, `behind_copies` and `behind_copies_for_lists` from
/// `Host::submit`), so it needs no lock of its own.
#[derive(Default, Debug)]
pub(crate) struct Pending {
    /// Joined per host copy ([`join`]) in place once [`skip_wait`] has run.
    dests: Vec<Dest>,
    /// A copy was sent whose destination is not known: anything may read
    /// what it writes, so the proof is unavailable.
    untracked: bool,
}

impl Pending {
    /// A copy was sent to the copy queue writing `dest`; `None`: its
    /// destination is not known. A copy of no bytes writes nothing and is
    /// the caller's to leave out.
    pub(crate) fn add(&mut self, dest: Option<Dest>) {
        match dest {
            Some(d) if d.from < d.to => self.dests.push(d),
            Some(_) => {}
            None => self.untracked = true,
        }
    }

    /// Nothing is pending for the host queue from now on.
    pub(crate) fn clear(&mut self) {
        self.dests.clear();
        self.untracked = false;
    }

    /// Whether nothing is pending (no destinations and nothing unknown).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn is_empty(&self) -> bool {
        self.dests.is_empty() && !self.untracked
    }
}

/// What a submission's lists touch of host copies whose card buffer is the
/// layer's: title ranges, and whether a touch is unknown (a dynamic heap
/// pick over a view heap whose picked views the layer cannot vouch for:
/// any copied byte may be read).
#[derive(Default, Debug)]
pub(crate) struct Touched {
    pub(crate) ranges: Vec<Dest>,
    /// A heap-picked view's span was unknown (no view pass yet, or a slot
    /// the title wrote since it): the wait is kept whatever the ranges say.
    pub(crate) unknown: bool,
}

impl Touched {
    /// Adds the touched range `[from, to)` of host copy `shadow`; an empty
    /// range is nothing.
    pub(crate) fn add_range(&mut self, shadow: usize, from: u64, to: u64) {
        if from < to {
            self.ranges.push(Dest { shadow, from, to });
        }
    }

    /// Adds a heap's picked owned spans (host copy pointer, from, to), as a
    /// list that runs a shader picking buffers from a view heap touches
    /// them: every owned view the heap's slots show is a candidate,
    /// whatever index the shader computes, on every list that binds such
    /// a stage (not only the list that ran the frame's view pass).
    pub(crate) fn add_picked(&mut self, picked: impl IntoIterator<Item = (usize, u64, u64)>) {
        for (shadow, from, to) in picked {
            self.add_range(shadow, from, to);
        }
    }
}

/// A hold of this long is not the critical section: it waited (or the host
/// paused). Ten milliseconds, as `crate::cardcalls`' `SLOW_US` takes it.
pub(crate) const HOLD_SLOW_US: u64 = 10_000;

/// A small critical section's longest hold in microseconds and how many
/// holds took [`HOLD_SLOW_US`] or more — the shape of `crate::cardcalls`'
/// slow-call count, for the pending-destinations guard and its push loop in
/// `Host::note_copy_dests`.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(crate) struct Holds {
    /// The longest hold, in microseconds.
    pub(crate) max_us: u64,
    /// How many holds took [`HOLD_SLOW_US`] or more.
    pub(crate) slow: u64,
}

impl Holds {
    /// Records one hold of `us` microseconds.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn record(&mut self, us: u64) {
        self.max_us = self.max_us.max(us);
        if us >= HOLD_SLOW_US {
            self.slow += 1;
        }
    }
}

/// The copy-wait line's clause after the skip count: the longest hold of
/// the pending-destinations guard and of its push loop in
/// `Host::note_copy_dests`, in microseconds, and how many of each took
/// [`HOLD_SLOW_US`] or more.
pub(crate) fn note_holds_text(guard: Holds, push: Holds) -> String {
    format!(
        "; note_copy_dests' longest pending-guard wait {} us and push loop {} us ({} and {} at {} ms or more)",
        guard.max_us,
        push.max_us,
        guard.slow,
        push.slow,
        HOLD_SLOW_US / 1000
    )
}

/// Sorts `ranges` by `(shadow, from)` and joins ranges of one host copy
/// that touch or overlap; drops empty ones.
pub(crate) fn join(ranges: &mut Vec<Dest>) {
    ranges.sort_unstable();
    let mut kept = 0usize;
    for i in 0..ranges.len() {
        let r = ranges[i];
        if r.from >= r.to {
            continue;
        }
        if kept > 0 && ranges[kept - 1].shadow == r.shadow && r.from <= ranges[kept - 1].to {
            if r.to > ranges[kept - 1].to {
                ranges[kept - 1].to = r.to;
            }
        } else {
            ranges[kept] = r;
            kept += 1;
        }
    }
    ranges.truncate(kept);
}

/// Whether any range of `a` meets any of `b`; both sorted by
/// `(shadow, from)` and disjoint per shadow ([`join`]).
fn meets(a: &[Dest], b: &[Dest]) -> bool {
    let (mut i, mut j) = (0usize, 0usize);
    while i < a.len() && j < b.len() {
        let (x, y) = (a[i], b[j]);
        match x.shadow.cmp(&y.shadow) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                if x.from < y.to && y.from < x.to {
                    return true;
                }
                if x.to <= y.from {
                    i += 1;
                } else {
                    j += 1;
                }
            }
        }
    }
    false
}

/// Whether the wait on the copy queue's fence may be skipped for a
/// submission's lists: `smart` is the switch; `pending` what the copy queue
/// was sent for this host queue since it last went behind it; `current` the
/// ranges this submission's lists touch of host copies whose card buffer is
/// the layer's; `earlier` those of earlier submissions on the same host
/// queue the card may still run. Joins the ranges in place.
///
/// `false` (the wait is kept) with the switch off, with nothing pending
/// recorded (no proof), with a copy whose destination is not known, with a
/// range the lists touch that is unknown (a heap pick the layer cannot
/// vouch for), or where any range touched meets any pending destination —
/// in this submission's lists or in an earlier submission's.
pub(crate) fn skip_wait(smart: bool, pending: &mut Pending, current: &mut Touched, earlier: &mut Touched) -> bool {
    if !smart || pending.untracked || pending.dests.is_empty() || current.unknown || earlier.unknown {
        return false;
    }
    join(&mut pending.dests);
    if pending.dests.is_empty() {
        return false;
    }
    join(&mut current.ranges);
    join(&mut earlier.ranges);
    !meets(&pending.dests, &current.ranges) && !meets(&pending.dests, &earlier.ranges)
}

#[cfg(test)]
mod tests {
    use super::{Dest, HOLD_SLOW_US, Holds, Pending, Touched, join, note_holds_text, skip_wait};

    fn d(shadow: usize, from: u64, to: u64) -> Dest {
        Dest { shadow, from, to }
    }

    fn t(ranges: Vec<Dest>) -> Touched {
        Touched { ranges, unknown: false }
    }

    #[test]
    fn the_switch_off_keeps_the_wait_even_when_nothing_is_touched() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = Touched::default();
        let mut earlier = Touched::default();
        assert!(!skip_wait(false, &mut pending, &mut current, &mut earlier), "switch off must keep master's wait");
    }

    #[test]
    fn nothing_pending_keeps_the_wait() {
        let mut pending = Pending::default();
        let mut current = t(vec![d(1, 0x1000, 0x2000)]);
        let mut earlier = Touched::default();
        assert!(
            !skip_wait(true, &mut pending, &mut current, &mut earlier),
            "no pending destination is no proof: wait as master does"
        );
    }

    #[test]
    fn an_unknown_destination_keeps_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        pending.add(None);
        let mut current = Touched::default();
        let mut earlier = Touched::default();
        assert!(!skip_wait(true, &mut pending, &mut current, &mut earlier), "an unknown destination may be read anywhere");
    }

    #[test]
    fn lists_touching_nothing_copied_skip_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = t(vec![d(1, 0x2000, 0x3000), d(2, 0x1000, 0x2000)]);
        let mut earlier = Touched::default();
        assert!(skip_wait(true, &mut pending, &mut current, &mut earlier), "disjoint ranges and another host copy are no consumer");
    }

    #[test]
    fn a_list_touching_a_copied_byte_keeps_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = t(vec![d(1, 0x1f00, 0x2001)]);
        let mut earlier = Touched::default();
        assert!(!skip_wait(true, &mut pending, &mut current, &mut earlier), "the lists read a byte the copy writes");
    }

    #[test]
    fn a_range_ending_where_a_copy_begins_does_not_meet_it() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = t(vec![d(1, 0x0000, 0x1000), d(1, 0x2000, 0x3000)]);
        let mut earlier = Touched::default();
        assert!(skip_wait(true, &mut pending, &mut current, &mut earlier), "half-open ranges touch without meeting");
    }

    #[test]
    fn the_same_offsets_in_another_host_copy_do_not_meet() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = t(vec![d(2, 0x1000, 0x2000)]);
        let mut earlier = t(vec![d(3, 0x1000, 0x2000)]);
        assert!(skip_wait(true, &mut pending, &mut current, &mut earlier), "a copy's destinations are its own host copy's bytes");
    }

    #[test]
    fn an_earlier_in_flight_submission_touching_a_copied_byte_keeps_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = Touched::default();
        let mut earlier = t(vec![d(1, 0x1800, 0x1900)]);
        assert!(!skip_wait(true, &mut pending, &mut current, &mut earlier), "an earlier in-flight list may still read the copied bytes");
    }

    #[test]
    fn earlier_in_flight_submissions_touching_nothing_copied_skip_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = Touched::default();
        let mut earlier = t(vec![d(1, 0x0000, 0x1000), d(4, 0x1000, 0x2000)]);
        assert!(skip_wait(true, &mut pending, &mut current, &mut earlier));
    }

    #[test]
    fn several_copies_where_one_is_met_keeps_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        pending.add(Some(d(1, 0x3000, 0x4000)));
        pending.add(Some(d(2, 0x5000, 0x6000)));
        let mut current = t(vec![d(1, 0x3f00, 0x4100)]);
        let mut earlier = Touched::default();
        assert!(!skip_wait(true, &mut pending, &mut current, &mut earlier), "one met copy needs the wait");
        let mut earlier2 = t(vec![d(2, 0x5f00, 0x6100)]);
        let mut current2 = Touched::default();
        assert!(!skip_wait(true, &mut pending, &mut current2, &mut earlier2), "an earlier submission meeting another copy needs it too");
    }

    #[test]
    fn a_copy_of_no_bytes_is_ignored() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x100, 0x100)));
        assert!(pending.is_empty());
        pending.add(Some(d(1, 0x1000, 0x1020)));
        pending.add(Some(d(1, 0x40, 0x40)));
        let mut current = t(vec![d(1, 0x100, 0x104)]);
        let mut earlier = Touched::default();
        assert!(skip_wait(true, &mut pending, &mut current, &mut earlier), "a zero-byte copy writes nothing to wait for");
        pending.clear();
        assert!(pending.is_empty());
    }

    #[test]
    fn join_merges_overlapping_and_touching_ranges_per_host_copy() {
        let mut ranges = vec![
            d(2, 0x20, 0x30),
            d(1, 0x10, 0x20),
            d(1, 0x00, 0x10),
            d(1, 0x15, 0x25),
            d(1, 0x40, 0x40),
            d(1, 0x50, 0x60),
            d(2, 0x30, 0x38),
            d(1, 0x25, 0x30),
        ];
        join(&mut ranges);
        assert_eq!(ranges, vec![d(1, 0x00, 0x30), d(1, 0x50, 0x60), d(2, 0x20, 0x38)]);
    }

    #[test]
    fn unsorted_touches_are_joined_before_the_comparison() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x100, 0x110)));
        pending.add(Some(d(1, 0x110, 0x120)));
        let mut current = t(vec![d(1, 0x118, 0x11c), d(1, 0x000, 0x010)]);
        let mut earlier = Touched::default();
        assert!(!skip_wait(true, &mut pending, &mut current, &mut earlier), "the seam of two joined copies is still copied");
    }

    #[test]
    fn an_unknown_heap_pick_on_the_current_lists_keeps_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = Touched { ranges: Vec::new(), unknown: true };
        let mut earlier = Touched::default();
        assert!(
            !skip_wait(true, &mut pending, &mut current, &mut earlier),
            "a heap pick the layer cannot vouch for may read any copied byte"
        );
    }

    #[test]
    fn an_unknown_heap_pick_on_an_earlier_submission_keeps_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = Touched::default();
        let mut earlier = Touched { ranges: Vec::new(), unknown: true };
        assert!(
            !skip_wait(true, &mut pending, &mut current, &mut earlier),
            "an earlier in-flight list with an unvouched heap pick may still read them"
        );
    }

    #[test]
    fn a_second_list_in_the_same_frame_records_the_picked_heap_spans() {
        // The frame's first list ran the view pass; a second list in the same
        // frame gets the same published owned spans recorded into its own
        // touches, and a pending copy into one of them keeps its wait.
        let picked = [(7usize, 0x100, 0x200), (9, 0x300, 0x380)];
        let mut first = Touched::default();
        let mut second = Touched::default();
        first.add_picked(picked);
        second.add_picked(picked);
        assert_eq!(second.ranges, vec![d(7, 0x100, 0x200), d(9, 0x300, 0x380)]);
        let mut pending = Pending::default();
        pending.add(Some(d(9, 0x340, 0x400)));
        let mut earlier = Touched::default();
        assert!(!skip_wait(true, &mut pending, &mut second, &mut earlier), "the second list's picked span is a consumer");
        let mut pending_elsewhere = Pending::default();
        pending_elsewhere.add(Some(d(7, 0x200, 0x300)));
        let mut second2 = Touched::default();
        second2.add_picked(picked);
        assert!(skip_wait(true, &mut pending_elsewhere, &mut second2, &mut earlier), "a copy beside the picked spans is not met");
    }

    #[test]
    fn an_empty_picked_snapshot_is_known_and_adds_nothing() {
        let mut touched = Touched::default();
        touched.add_picked(std::iter::empty());
        assert!(touched.ranges.is_empty());
        assert!(!touched.unknown);
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x10, 0x20)));
        let mut earlier = Touched::default();
        assert!(skip_wait(true, &mut pending, &mut touched, &mut earlier));
    }

    #[test]
    fn a_zero_length_picked_span_is_not_a_touch() {
        let mut touched = Touched::default();
        touched.add_range(7, 0x100, 0x100);
        assert!(touched.ranges.is_empty());
    }

    #[test]
    fn holds_keep_the_longest_and_count_slow_at_the_bar() {
        let mut holds = Holds::default();
        holds.record(4);
        holds.record(HOLD_SLOW_US - 1);
        assert_eq!(holds, Holds { max_us: HOLD_SLOW_US - 1, slow: 0 }, "under the bar is no slow hold");
        holds.record(HOLD_SLOW_US);
        assert_eq!(holds, Holds { max_us: HOLD_SLOW_US, slow: 1 }, "the bar counts, as in cardcalls");
        holds.record(7);
        holds.record(1_050_400);
        assert_eq!(holds, Holds { max_us: 1_050_400, slow: 2 }, "a longer slow hold keeps the maximum");
    }

    #[test]
    fn note_holds_text_names_both_maxes_and_the_slow_counts() {
        let text = note_holds_text(
            Holds { max_us: 12, slow: 0 },
            Holds { max_us: 1_050_400, slow: 1 },
        );
        assert!(text.contains("longest pending-guard wait 12 us and push loop 1050400 us"), "{text}");
        assert!(text.contains("(0 and 1 at 10 ms or more)"), "{text}");
        assert_eq!(HOLD_SLOW_US, 10_000);
    }
}
