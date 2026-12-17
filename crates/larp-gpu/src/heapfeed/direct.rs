//! `LARP_FED_GPU_UPLOAD=1` (opt-in, default off; LarpCity #5707, after Nipeno's
//! `RicerBoy/DropItLikeItsHot#289` design; ported from larp-amd `5414ec2` /
//! vodka `505b2e6`, `ddc2baa`): the fed heap's card buffer in card memory the
//! CPU maps (`GPU_UPLOAD`, `Shadow::fed_copy`), and an announcement written
//! into it in place where that is as safe as the queued copy it replaces.

#[cfg(test)]
mod tests {
    use super::{Marks, PENDING, SPAN, Verdict, mapped_heap_allowed, may_write};

    #[test]
    fn a_pending_copy_keeps_the_stripe_queued() {
        // Copy cut by submission 10; 9 finished: not yet run.
        assert!(!may_write(10, 0, 9, 9));
        assert!(!may_write(10, 0, 9, 12));
        // 10 finished: the copy has run.
        assert!(may_write(10, 0, 10, 12));
        // Not cut yet: never landed, whatever has finished.
        assert!(!may_write(PENDING, 0, u64::MAX - 1, u64::MAX - 1));
    }

    #[test]
    fn a_submission_in_flight_that_sees_the_stripe_keeps_it_queued() {
        // Written in place for submission 7, which is cut (7) and not finished (6).
        assert!(!may_write(0, 7, 6, 7));
        // Not yet cut: more writes for it are fine.
        assert!(may_write(0, 7, 6, 6));
        // Finished: fine.
        assert!(may_write(0, 7, 7, 9));
    }

    #[test]
    fn untouched_stripes_are_written_in_place() {
        assert!(may_write(0, 0, 0, 0));
        assert!(may_write(3, 2, 5, 8));
    }

    #[test]
    fn a_copy_not_cut_yet_holds_past_finished_submissions() {
        let m = Marks::new(4 * SPAN);
        m.sent([(0, 4 * SPAN as u64)].into_iter(), 10);
        m.queued(SPAN + 5, SPAN + 9);
        assert_eq!(m.check(SPAN, SPAN + 16, 11, 11), Verdict::CopyPending);
        assert_eq!(m.check(0, 16, 11, 11), Verdict::InPlace);
        m.sent([((SPAN + 5) as u64, 4)].into_iter(), 12);
        assert_eq!(m.check(SPAN, SPAN + 16, 11, 12), Verdict::CopyPending);
        assert_eq!(m.check(SPAN, SPAN + 16, 12, 12), Verdict::InPlace);
        // A range over two stripes is held by either.
        assert_eq!(m.check(SPAN - 4, SPAN + 4, 11, 12), Verdict::CopyPending);
    }

    #[test]
    fn the_first_fill_holds_every_stripe_until_it_has_run() {
        let m = Marks::new(3 * SPAN + 1);
        assert_eq!(m.check(0, 1, 50, 50), Verdict::CopyPending);
        assert_eq!(m.check(3 * SPAN, 3 * SPAN + 1, 50, 50), Verdict::CopyPending);
        m.sent([(0, (3 * SPAN + 1) as u64)].into_iter(), 51);
        assert_eq!(m.check(0, 3 * SPAN + 1, 50, 51), Verdict::CopyPending);
        assert_eq!(m.check(0, 3 * SPAN + 1, 51, 51), Verdict::InPlace);
        // Past the heap: not in place.
        assert_eq!(m.check(4 * SPAN, 4 * SPAN + 1, 51, 51), Verdict::CopyPending);
    }

    #[test]
    fn a_write_in_place_holds_its_stripe_while_its_first_viewer_runs() {
        let m = Marks::new(2 * SPAN);
        m.sent([(0, 2 * SPAN as u64)].into_iter(), 1);
        // Written with submissions cut up to 7: 8 sees it first.
        m.wrote(10, 20, 7);
        // 8 not cut yet: still in place.
        assert_eq!(m.check(0, 30, 7, 7), Verdict::InPlace);
        // 8 cut and running: queued.
        assert_eq!(m.check(0, 30, 7, 8), Verdict::InFlight);
        // The other stripe is free.
        assert_eq!(m.check(SPAN, SPAN + 30, 7, 8), Verdict::InPlace);
        // 8 finished.
        assert_eq!(m.check(0, 30, 8, 9), Verdict::InPlace);
        // A copy queued meanwhile wins over the in-flight reason.
        m.wrote(10, 20, 9);
        m.queued(0, 4);
        assert_eq!(m.check(0, 30, 9, 10), Verdict::CopyPending);
    }

    #[test]
    fn the_first_viewer_is_the_queued_copys_submission() {
        let m = Marks::new(SPAN);
        let mut x = 0x2545_F491_4F6C_DD1Du64;
        let (mut cut, mut calls) = (0u64, 0u64);
        let mut line: std::collections::VecDeque<u64> = std::collections::VecDeque::new();
        let mut waiting: Vec<(u64, Option<u64>)> = Vec::new();
        let mut seen_by_waiting_call = 0;
        for _ in 0..20_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            match x % 7 {
                0 | 1 => {
                    calls += 1;
                    line.push_back(calls);
                }
                2..=4 if !line.is_empty() || x.is_multiple_of(5) => {
                    let call = line.pop_front();
                    cut += 1;
                    for (marked, oldest) in waiting.drain(..) {
                        assert_eq!(marked, cut, "the queued copy would go with cut {cut}");
                        if oldest.is_some() {
                            assert_eq!(call, oldest, "a call made before the write gets its bytes");
                            seen_by_waiting_call += 1;
                        }
                    }
                }
                _ => {
                    m.wrote(0, 8, cut);
                    waiting.push((m.direct[0].load(std::sync::atomic::Ordering::Relaxed), line.front().copied()));
                }
            }
        }
        assert!(seen_by_waiting_call > 0);
    }

    #[test]
    fn no_upload_heaps_falls_back_to_the_copy_queue() {
        assert!(!mapped_heap_allowed(false));
        assert!(mapped_heap_allowed(true));
    }

    #[test]
    fn post_cut_window_and_epoch_wait() {
        use std::sync::atomic::Ordering::Relaxed;
        // P0: CUT past EXECUTED reads as post-cut until the execute fires.
        // (Kept in one test so no other test can interleave on the globals.)
        let cut = super::CUT.load(Relaxed).max(super::EXECUTED.load(Relaxed)) + 1;
        super::cut_locked(cut);
        assert!(super::post_cut(), "a cut without an execute must read as post-cut");
        super::executed(cut);
        assert!(!super::post_cut(), "the execute must close the window");
        // P2: the shared epoch carries an in-flight write past a cut: the
        // cut's waited epoch is the entered one, and its wait blocks until
        // the bytes land. (This is the exact pattern `heapfeed::cut` uses.)
        let epoch = super::writing(1);
        let waited = super::cut_locked(super::CUT.load(Relaxed) + 1);
        assert_eq!(waited, epoch);
        std::thread::scope(|s| {
            let waiter = s.spawn(|| super::wait_written(waited));
            std::thread::sleep(std::time::Duration::from_millis(20));
            assert!(!waiter.is_finished(), "the cut must wait for the entered write's bytes");
            super::written(epoch, 1);
            waiter.join().unwrap();
        });
        // Leave no trace: close the second cut's window again.
        super::executed(super::CUT.load(Relaxed));
        assert!(!super::post_cut());
    }
}
