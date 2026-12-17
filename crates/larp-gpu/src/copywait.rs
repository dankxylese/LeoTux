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
/// queue the card may still run. Joins all three in place.
///
/// `false` (the wait is kept) with the switch off, with nothing pending
/// recorded (no proof), with a copy whose destination is not known, or
/// where any range touched meets any pending destination — in this
/// submission's lists or in an earlier submission's.
pub(crate) fn skip_wait(smart: bool, pending: &mut Pending, current: &mut Vec<Dest>, earlier: &mut Vec<Dest>) -> bool {
    if !smart || pending.untracked || pending.dests.is_empty() {
        return false;
    }
    join(&mut pending.dests);
    if pending.dests.is_empty() {
        return false;
    }
    join(current);
    join(earlier);
    !meets(&pending.dests, current) && !meets(&pending.dests, earlier)
}

#[cfg(test)]
mod tests {
    use super::{Dest, Pending, join, skip_wait};

    fn d(shadow: usize, from: u64, to: u64) -> Dest {
        Dest { shadow, from, to }
    }

    #[test]
    fn the_switch_off_keeps_the_wait_even_when_nothing_is_touched() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = Vec::new();
        let mut earlier = Vec::new();
        assert!(!skip_wait(false, &mut pending, &mut current, &mut earlier), "switch off must keep master's wait");
    }

    #[test]
    fn nothing_pending_keeps_the_wait() {
        let mut pending = Pending::default();
        let mut current = vec![d(1, 0x1000, 0x2000)];
        let mut earlier = Vec::new();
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
        let mut current = Vec::new();
        let mut earlier = Vec::new();
        assert!(!skip_wait(true, &mut pending, &mut current, &mut earlier), "an unknown destination may be read anywhere");
    }

    #[test]
    fn lists_touching_nothing_copied_skip_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = vec![d(1, 0x2000, 0x3000), d(2, 0x1000, 0x2000)];
        let mut earlier = Vec::new();
        assert!(skip_wait(true, &mut pending, &mut current, &mut earlier), "disjoint ranges and another host copy are no consumer");
    }

    #[test]
    fn a_list_touching_a_copied_byte_keeps_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = vec![d(1, 0x1f00, 0x2001)];
        let mut earlier = Vec::new();
        assert!(!skip_wait(true, &mut pending, &mut current, &mut earlier), "the lists read a byte the copy writes");
    }

    #[test]
    fn a_range_ending_where_a_copy_begins_does_not_meet_it() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = vec![d(1, 0x0000, 0x1000), d(1, 0x2000, 0x3000)];
        let mut earlier = Vec::new();
        assert!(skip_wait(true, &mut pending, &mut current, &mut earlier), "half-open ranges touch without meeting");
    }

    #[test]
    fn the_same_offsets_in_another_host_copy_do_not_meet() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = vec![d(2, 0x1000, 0x2000)];
        let mut earlier = vec![d(3, 0x1000, 0x2000)];
        assert!(skip_wait(true, &mut pending, &mut current, &mut earlier), "a copy's destinations are its own host copy's bytes");
    }

    #[test]
    fn an_earlier_in_flight_submission_touching_a_copied_byte_keeps_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = Vec::new();
        let mut earlier = vec![d(1, 0x1800, 0x1900)];
        assert!(!skip_wait(true, &mut pending, &mut current, &mut earlier), "an earlier in-flight list may still read the copied bytes");
    }

    #[test]
    fn earlier_in_flight_submissions_touching_nothing_copied_skip_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        let mut current = Vec::new();
        let mut earlier = vec![d(1, 0x0000, 0x1000), d(4, 0x1000, 0x2000)];
        assert!(skip_wait(true, &mut pending, &mut current, &mut earlier));
    }

    #[test]
    fn several_copies_where_one_is_met_keeps_the_wait() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x1000, 0x2000)));
        pending.add(Some(d(1, 0x3000, 0x4000)));
        pending.add(Some(d(2, 0x5000, 0x6000)));
        let mut current = vec![d(1, 0x3f00, 0x4100)];
        let mut earlier = Vec::new();
        assert!(!skip_wait(true, &mut pending, &mut current, &mut earlier), "one met copy needs the wait");
        let mut earlier2 = vec![d(2, 0x5f00, 0x6100)];
        let mut current2 = Vec::new();
        assert!(!skip_wait(true, &mut pending, &mut current2, &mut earlier2), "an earlier submission meeting another copy needs it too");
    }

    #[test]
    fn a_copy_of_no_bytes_is_ignored() {
        let mut pending = Pending::default();
        pending.add(Some(d(1, 0x100, 0x100)));
        assert!(pending.is_empty());
        pending.add(Some(d(1, 0x1000, 0x1020)));
        pending.add(Some(d(1, 0x40, 0x40)));
        let mut current = vec![d(1, 0x100, 0x104)];
        let mut earlier = Vec::new();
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
        let mut current = vec![d(1, 0x118, 0x11c), d(1, 0x000, 0x010)];
        let mut earlier = Vec::new();
        assert!(!skip_wait(true, &mut pending, &mut current, &mut earlier), "the seam of two joined copies is still copied");
    }
}
