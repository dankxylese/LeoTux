//! Tests first: the host calls a submission makes, counted and printed
//! (`STANDARDS` §1 — this commit is the tests alone, and the module they drive
//! is the next one).

#[cfg(test)]
mod tests {
    use super::*;

    /// The window's figures as the line takes them, with no slow call and no
    /// longest: what a quiet window's text has to say on its own.
    fn quiet(calls: [[u64; 4]; KINDS]) -> String {
        text(60.0, 4242, &calls, [0, 0])
    }

    /// Every call is in the total, every kind that was called has a row of its
    /// own at its calls and milliseconds a frame, and the slow ones are counted
    /// — so a window with no slow call still says how many calls there were
    /// ("0 slow of N"), which is a measurement, not a missing one.
    #[test]
    fn text_names_every_call_the_total_the_slow_ones_and_the_longest() {
        let mut calls = [[0u64; 4]; KINDS];
        calls[Call::Open as usize] = [60, 12_000, 0, 0];
        calls[Call::Reset as usize] = [60, 9_000, 1, 10_000];
        calls[Call::Close as usize] = [2_100, 42_000, 0, 0];
        calls[Call::Execute as usize] = [60, 30_000, 0, 0];
        let text = text(60.0, 4242, &calls, [10_000, Call::Reset as usize as u64]);

        assert!(text.contains("(LARP_CARD_TIMES)"), "the line says the switch it needs: {text}");
        assert!(text.contains("per frame over 60 frames, to frame 4242"), "{text}");
        // 2,280 calls and 93 ms over 60 frames: 38.0 a frame, 1.55 ms a frame.
        assert!(text.contains("38.0 calls, 1.55 ms a frame"), "{text}");
        // One call of the 2,280 at the bar, its 10 ms 0.17 ms a frame.
        assert!(text.contains("1 slow of 2280 calls at 10 ms or more (0.17 ms a frame)"), "{text}");
        assert!(text.contains("the longest 10.0 ms (list.Reset (inside an open))"), "{text}");
        // Every kind that was called has its row, at its own figures a frame.
        assert!(text.contains("allocators::open 1.0 calls 0.20 ms"), "{text}");
        assert!(text.contains("list.Reset (inside an open) 1.0 calls 0.15 ms, 1 slow"), "{text}");
        assert!(text.contains("list.Close 35.0 calls 0.70 ms"), "{text}");
        assert!(text.contains("ExecuteCommandLists 1.0 calls 0.50 ms"), "{text}");
    }

    /// The run this lane exists for: one call of nearly a second among a
    /// second's cheap ones. It is named at its own kind's row and as the
    /// longest, and the total says how few of the calls were slow — the three
    /// figures the decision rule reads.
    #[test]
    fn text_names_the_slow_call_of_a_kind_and_the_bar_it_crossed() {
        let mut calls = [[0u64; 4]; KINDS];
        calls[Call::Open as usize] = [1, 958_300, 1, 958_300];
        calls[Call::Close as usize] = [35, 700, 0, 0];
        let text = text(1.0, 101_930, &calls, [958_300, Call::Open as usize as u64]);

        assert!(text.contains("allocators::open 1.0 calls 958.30 ms, 1 slow"), "{text}");
        assert!(text.contains("1 slow of 36 calls at 10 ms or more"), "{text}");
        assert!(text.contains("the longest 958.3 ms (allocators::open)"), "{text}");
        assert!(!text.contains("ExecuteCommandLists"), "a call not made has no row: {text}");
        assert!(!text.contains("list.Reset"), "nor does a reset not made: {text}");
    }

    /// A window in which nothing was called has no line: an empty figure is not
    /// a finding, and the frame line already carries enough.
    #[test]
    fn text_is_empty_when_no_call_was_made() {
        assert_eq!(quiet([[0; 4]; KINDS]), "");
        // A stale microsecond figure with no call behind it is not a window.
        let mut stale = [[0u64; 4]; KINDS];
        stale[Call::Open as usize] = [0, 5_000, 0, 0];
        assert_eq!(quiet(stale), "");
    }

    /// The counter itself: every call adds its microseconds, and only a call at
    /// or over the bar raises the slow count (the bar is `>=`, not `>`), the
    /// longest of them all kept with its kind.
    #[test]
    fn every_call_is_counted_and_a_call_at_the_bar_is_slow() {
        let _clean = Clean::take();
        counted(Call::Close, 1_000);
        counted(Call::Close, SLOW_US - 1);
        counted(Call::Open, SLOW_US);
        counted(Call::Execute, 20_000);
        let calls = take_calls();

        assert_eq!(calls[Call::Close as usize][0], 2, "every call is counted");
        assert_eq!(calls[Call::Close as usize][1], 1_000 + SLOW_US - 1, "and its microseconds");
        assert_eq!(calls[Call::Close as usize][2], 0, "a call under the bar is not slow");
        assert_eq!(calls[Call::Open as usize][2], 1, "a call exactly at the bar is slow");
        assert_eq!(calls[Call::Open as usize][3], SLOW_US, "the slow calls' microseconds");
        assert_eq!(calls[Call::Execute as usize][2], 1, "and so is one over it");
        assert_eq!(
            take_longest(),
            [20_000, Call::Execute as usize as u64],
            "the longest call and the kind it was"
        );
    }

    /// A call is charged whether it succeeds or fails: the timing wraps the
    /// call, not its `Ok`.
    #[test]
    fn a_call_is_counted_whether_it_succeeds_or_fails() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let made: Result<(), u8> = timed(Call::Close, || Ok(()));
        assert!(made.is_ok());
        let failed: Result<(), u8> = timed(Call::Close, || Err(1));
        assert!(failed.is_err());
        let calls = take_calls();
        assert_eq!(calls[Call::Close as usize][0], 2, "the failed call is counted too: {calls:?}");
    }

    /// The switch: off, the call is made and its value given, and nothing is
    /// counted (no clock read, no atomic touched) so no line prints; on, the
    /// same call is counted and the line names it.
    #[test]
    fn nothing_is_counted_while_the_switch_is_off() {
        let _clean = Clean::take();
        set_on_for_test(Some(false));
        assert!(!on(), "the test override is off; a latch here would make the phase below a lie");
        assert_eq!(timed(Call::Open, || 7), 7, "the call is still made, and its value given");
        assert_eq!(take_calls(), [[0; 4]; KINDS], "no call lands with the switch off");
        assert_eq!(take_longest(), [0, 0]);
        assert_eq!(quiet([[0; 4]; KINDS]), "", "an empty window is no line");

        set_on_for_test(Some(true));
        assert!(on(), "the test override is on");
        assert_eq!(timed(Call::Open, || 7), 7);
        let calls = take_calls();
        assert_eq!(calls[Call::Open as usize][0], 1, "the same call is counted with the switch on");
        assert!(text(1.0, 7, &calls, take_longest()).contains("allocators::open 1.0 calls"), "the line names it");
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
