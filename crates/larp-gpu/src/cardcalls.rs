//! The host calls a submission makes — an allocator claimed and a list
//! `Reset` onto it, the list `Close`d, and the `ExecuteCommandLists` on a host
//! queue — timed and counted, in every build, printed behind the frame line
//! with `LARP_CARD_TIMES` (`crate::cardcalls`'s [`line`]).
//!
//! Why these calls. The 958 ms `mips` and 872 ms `preludes` stalls of the
//! 2026-12-11 dig are in one submission each, unnoted, with the card idle to
//! 34 % and no thread waiting on a lock: what is left is a call into the
//! driver that blocked. Wine's own memory-map lock was ruled out by
//! `crate::vmcalls`; these four are the host calls both stages share, and one
//! of them — an allocator handed to a list while an earlier list recorded from
//! it is still on the card (`crate::allocators`, `claim`) — has a
//! fence-shaped reason to block. A stage row says *where* the second was; this
//! says *which call* it was, which is what a run can be spent on.
//!
//! Not a stage. The stage rows (`crate::submitzones`) are the submission
//! lock holder's and are summed only inside a submission; these calls are made
//! by the sends that run *ahead* of one, by a drain under a held part, and by
//! the title's threads, and every one of them is counted wherever it is made.
//! The line is printed beside the stage rows, at the same switch and once a
//! second, so a reader has both at once.
//!
//! What the rows mean together. `allocators::open` is the whole call — the
//! claim of one of the thread's allocators, a taking from the reset pool or a
//! making, and the `Reset` of the list onto it — and `list.Reset` is that
//! `Reset` alone, inside its open. So the two rows are not added: an open that
//! costs 900 ms with a 5 ms reset is the claim, the pool and the locks, not the
//! call into the driver.
//!
//! With the switch off a call costs one atomic load (`crate::cardzones::times`
//! reads its `OnceLock`) and nothing else: no clock read, no counter touched —
//! every `timed` returns into `f` before it reaches one. With it on, a call
//! costs two clock reads and four relaxed adds, and the line's formatter runs
//! once a second.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// The host calls timed here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Call {
    /// `crate::allocators::open`: the claim of an allocator for a list, a
    /// taking from the reset pool or a making, and the `Reset` of the list
    /// onto it ([`Call::Reset`] is that part alone).
    Open,
    /// The `ID3D12GraphicsCommandList::Reset` inside an [`Call::Open`].
    Reset,
    /// A host list's `Close`.
    Close,
    /// `ExecuteCommandLists` of a submission's lists on a host queue.
    Execute,
}

/// How many calls are counted: one row each in the line.
pub(crate) const KINDS: usize = 4;

/// What the line calls them.
const NAMES: [&str; KINDS] = [
    "allocators::open",
    "list.Reset (inside an open)",
    "list.Close",
    "ExecuteCommandLists",
];

/// A call this long is not the call: it is a wait inside the driver — the
/// one allocator a list is reset onto still being read by the card, a queue
/// with no room, a fence's worth of work not yet done. Ten milliseconds, as
/// `crate::vmcalls` takes it: a frame is 16, and a stall is 900.
const SLOW_US: u64 = 10_000;

/// Per call: calls, microseconds, calls of [`SLOW_US`] or more, and their
/// microseconds.
const FIELDS: usize = 4;
static CALLS: [[AtomicU64; FIELDS]; KINDS] = [const { [const { AtomicU64::new(0) }; FIELDS] }; KINDS];

/// The longest call since the last line, microseconds, and its [`Call`] kind.
/// Two words, as `crate::vmcalls` keeps it: a race between them can leave a
/// shorter call's kind beside a longer figure, and the figure is the figure.
static LONGEST: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Whether the calls are timed and counted: the card's own switch
/// (`LARP_CARD_TIMES`), which is also when the line prints. A test build may
/// force it either way ([`set_on_for_test`]), as `crate::texsend` does, so a
/// test counts its own calls and nobody else's.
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

/// A clean slate for a test of the module's globals — the counters zeroed and
/// the switch back to the environment's. They outlive a test (a static
/// outlives every thread), so a test that does not do this sees the last one's.
#[cfg(test)]
fn reset_for_test() {
    for call in CALLS.iter() {
        for field in call {
            field.store(0, Relaxed);
        }
    }
    for word in LONGEST.iter() {
        word.store(0, Relaxed);
    }
    ON_TEST.store(0, Relaxed);
}

/// `f`, the host call `call`, timed and counted. A call is charged whether it
/// succeeds or fails: what is timed is the call, not its `Ok`.
///
/// Takes a closure rather than a list so that the layer's lists of several
/// interfaces (`ID3D12GraphicsCommandList` and its numbered ones) are one call
/// here, and so that a `?` inside the call stays where it was.
#[inline]
pub(crate) fn timed<T>(call: Call, f: impl FnOnce() -> T) -> T {
    if !on() {
        return f();
    }
    let started = std::time::Instant::now();
    let r = f();
    counted(call, started.elapsed().as_micros() as u64);
    r
}

/// A host list's `Close`, timed and counted ([`timed`]).
#[inline]
pub(crate) fn close<T>(f: impl FnOnce() -> T) -> T {
    timed(Call::Close, f)
}

/// `ExecuteCommandLists` of `lists` on the host `queue`, timed and counted
/// ([`timed`]).
#[inline]
pub(crate) fn execute(
    queue: &windows::Win32::Graphics::Direct3D12::ID3D12CommandQueue,
    lists: &[Option<windows::Win32::Graphics::Direct3D12::ID3D12CommandList>],
) {
    timed(Call::Execute, || {
        // SAFETY: closed lists and one of our own host queues.
        unsafe { queue.ExecuteCommandLists(lists) }
    });
}

/// One call of kind `call`, `us` long, counted: every call in its kind's calls
/// and microseconds, a call of [`SLOW_US`] or more in its slow ones too, and
/// the longest of all of them with its kind.
fn counted(call: Call, us: u64) {
    let c = &CALLS[call as usize];
    c[0].fetch_add(1, Relaxed);
    c[1].fetch_add(us, Relaxed);
    if us >= SLOW_US {
        c[2].fetch_add(1, Relaxed);
        c[3].fetch_add(us, Relaxed);
    }
    if LONGEST[0].fetch_max(us, Relaxed) < us {
        LONGEST[1].store(call as u64, Relaxed);
    }
}

/// The window's counters, zeroed.
fn take_calls() -> [[u64; FIELDS]; KINDS] {
    std::array::from_fn(|call| std::array::from_fn(|field| CALLS[call][field].swap(0, Relaxed)))
}

/// The longest call of the window and its kind, zeroed.
fn take_longest() -> [u64; 2] {
    [LONGEST[0].swap(0, Relaxed), LONGEST[1].swap(0, Relaxed)]
}

/// With `LARP_CARD_TIMES`, beside the stage rows: the host calls of this
/// second, per frame. Nothing prints when no call was made.
pub(crate) fn line(frames: f64) {
    if !on() {
        return;
    }
    let text = text(frames, crate::frame::current(), &take_calls(), take_longest());
    if !text.is_empty() {
        tracing::info!("{text}");
    }
}

/// The line [`line`] prints, or nothing when no call was made. Pure, so the
/// figures can be read without a run.
///
/// Every call is in the total, so a window with nothing slow says `0 slow of
/// N` — a measurement, not a missing one — and every kind that was called has
/// a row, with the count of its own calls that crossed the bar. The longest
/// call is named with its kind: one call that took the second is the figure a
/// stall line and this line have to agree on.
pub(crate) fn text(frames: f64, frame: u64, calls: &[[u64; FIELDS]; KINDS], longest: [u64; 2]) -> String {
    let total: u64 = calls.iter().map(|c| c[0]).sum();
    if total == 0 {
        return String::new();
    }
    let slow: u64 = calls.iter().map(|c| c[2]).sum();
    let micros: u64 = calls.iter().map(|c| c[1]).sum();
    let slow_micros: u64 = calls.iter().map(|c| c[3]).sum();
    let per = |n: u64| n as f64 / frames;
    let ms = |n: u64| n as f64 / 1e3 / frames;
    let kind = NAMES.get(longest[1] as usize).copied().unwrap_or("?");
    let rows: Vec<String> = calls
        .iter()
        .enumerate()
        .filter(|(_, c)| c[0] > 0)
        .map(|(call, c)| {
            let slow = if c[2] > 0 { format!(", {} slow", c[2]) } else { String::new() };
            format!("{} {:.1} calls {:.2} ms{slow}", NAMES[call], per(c[0]), ms(c[1]))
        })
        .collect();
    format!(
        "the host calls on our lists and queues (LARP_CARD_TIMES), per frame over {frames:.0} frames, to frame {frame}: \
         {:.1} calls, {:.2} ms a frame; {slow} slow of {total} calls at {} ms or more ({:.2} ms a frame), \
         the longest {:.1} ms ({kind}); {}",
        per(total),
        ms(micros),
        SLOW_US / 1000,
        ms(slow_micros),
        longest[0] as f64 / 1e3,
        rows.join(", ")
    )
}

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
