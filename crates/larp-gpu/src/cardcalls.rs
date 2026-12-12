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
//! `Reset` alone, inside its open. The line's totals therefore leave the reset
//! out: an open that costs 900 ms with a 5 ms reset is the claim, the pool and
//! the locks, not the call into the driver, and adding the two charged one
//! driver-blocked reset twice (a 960 ms stall printed as 1,918 ms, one blocked
//! open as "2 slow"). Every other row is in the totals, so the rows of a line
//! add up to the totals plus the reset row, and the line says which row it
//! left out.
//!
//! With the switch off a call costs one atomic load (`crate::cardzones::times`
//! reads its `OnceLock`) and nothing else: no clock read, no counter touched —
//! every `timed` returns into `f` before it reaches one. With it on, a call
//! costs two clock reads and one turn of the window's lock ([`WINDOW`]: a call's
//! figures are charged and taken whole, so no call can be printed in halves),
//! and the line's formatter runs once a second.

use std::sync::Mutex;
#[cfg(test)]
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

/// One line's counts: every kind's four figures, and the window's longest call
/// with the kind it was.
///
/// Charged whole ([`counted`]) and taken whole ([`take_window`]), both under
/// [`WINDOW`]'s lock. Taken word by word instead, one call's count could be
/// printed in one line and its microseconds in the next, and a window whose
/// only content was such a half printed nothing *after* the counters had been
/// drained — a slow call in the window it stalled, in no line at all. The
/// longest is `None` until a call of the window is timed, so a window whose
/// calls are all under 1 µs keeps the kind of the call it holds (a zero
/// microsecond word beside a sentinel kind named `allocators::open` for a
/// window that made no open).
#[derive(Default)]
pub(crate) struct Window {
    calls: [[u64; FIELDS]; KINDS],
    longest: Option<(u64, Call)>,
}

/// The window being filled: written by each timed call, taken by the line.
/// A charge holds it for four adds and no host call, so no measured span
/// contains a wait for it; the line holds it once a second, for one move.
static WINDOW: Mutex<Window> = Mutex::new(Window { calls: [[0; FIELDS]; KINDS], longest: None });

/// The window, at a panic's poison or not.
fn lock() -> std::sync::MutexGuard<'static, Window> {
    WINDOW.lock().unwrap_or_else(|e| e.into_inner())
}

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

/// A clean slate for a test of the module's globals — the window emptied and
/// the switch back to the environment's. They outlive a test (a static
/// outlives every thread), so a test that does not do this sees the last one's.
#[cfg(test)]
fn reset_for_test() {
    *lock() = Window::default();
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
        // The clears we made since the last submission are the ones this call
        // flushes before it does anything else (vkd3d-proton `command.c:24094`):
        // taken before the call, so the window is what it flushed and not what
        // raced it (`crate::clears`).
        crate::clears::flushed();
        // SAFETY: closed lists and one of our own host queues.
        unsafe { queue.ExecuteCommandLists(lists) }
    });
}

/// One call of kind `call`, `us` long, charged to the window: every call in
/// its kind's calls and microseconds, a call of [`SLOW_US`] or more in its
/// slow ones too, and the longest of all of them with its kind.
fn counted(call: Call, us: u64) {
    let mut window = lock();
    let c = &mut window.calls[call as usize];
    c[0] += 1;
    c[1] += us;
    if us >= SLOW_US {
        c[2] += 1;
        c[3] += us;
    }
    if window.longest.is_none_or(|(longest, _)| us > longest) {
        window.longest = Some((us, call));
    }
}

/// The window's figures, emptied for the next line: one move, so a call lands
/// wholly in one window or wholly in the next.
fn take_window() -> Window {
    std::mem::take(&mut *lock())
}

/// With `LARP_CARD_TIMES`, beside the stage rows: the host calls of this
/// second, per frame. Nothing prints when no call was made.
pub(crate) fn line(frames: f64) {
    if !on() {
        return;
    }
    let text = text(frames, crate::frame::current(), &take_window());
    if !text.is_empty() {
        tracing::info!("{text}");
    }
}

/// Whether a kind is in the line's totals: every one but the `list.Reset` an
/// open contains.
fn in_the_totals(call: usize) -> bool {
    call != Call::Reset as usize
}

/// The line [`line`] prints, or nothing when no call was made. Pure, so the
/// figures can be read without a run.
///
/// The totals leave `list.Reset` out, because its microseconds are already in
/// the `allocators::open` row that contains it: the rows of a line add up to
/// its totals plus the reset row it left out, and one driver-blocked reset
/// reads as one slow call, not two.
/// Every call is in the totals, so a window with nothing slow says `0 slow of
/// N` — a measurement, not a missing one — and every kind that was called has
/// a row, with the count of its own calls that crossed the bar. (A window that
/// holds only a nested reset — a take between an open's two charges — prints
/// that row with the totals at zero, which is what it holds.) The longest
/// call is named with its kind, or is `none` where no call of the window was
/// timed: one call that took the second is the figure a stall line and this
/// line have to agree on.
pub(crate) fn text(frames: f64, frame: u64, window: &Window) -> String {
    let calls = &window.calls;
    if calls.iter().all(|c| c[0] == 0) {
        return String::new();
    }
    let total: u64 = calls.iter().enumerate().filter(|(call, _)| in_the_totals(*call)).map(|(_, c)| c[0]).sum();
    let slow: u64 = calls.iter().enumerate().filter(|(call, _)| in_the_totals(*call)).map(|(_, c)| c[2]).sum();
    let micros: u64 = calls.iter().enumerate().filter(|(call, _)| in_the_totals(*call)).map(|(_, c)| c[1]).sum();
    let slow_micros: u64 =
        calls.iter().enumerate().filter(|(call, _)| in_the_totals(*call)).map(|(_, c)| c[3]).sum();
    let per = |n: u64| n as f64 / frames;
    let ms = |n: u64| n as f64 / 1e3 / frames;
    let longest = match window.longest {
        Some((us, call)) => format!("the longest {:.1} ms ({})", us as f64 / 1e3, NAMES[call as usize]),
        None => "the longest none".to_owned(),
    };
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
         {:.1} calls, {:.2} ms a frame, list.Reset left out of both (an open's figures contain it); \
         {slow} slow of {total} calls at {} ms or more ({:.2} ms a frame), {longest}; {}",
        per(total),
        ms(micros),
        SLOW_US / 1000,
        ms(slow_micros),
        rows.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window built directly: its kind rows and the longest call it holds
    /// (`None`: no call of it was timed).
    fn held(calls: [[u64; 4]; KINDS], longest: Option<(u64, Call)>) -> Window {
        Window { calls, longest }
    }

    /// Every call is in the total, every kind that was called has a row of its
    /// own at its calls and milliseconds a frame, and the slow ones are counted
    /// — so a window with no slow call still says how many calls there were
    /// ("0 slow of N"), which is a measurement, not a missing one. The one call
    /// left out of the total is the `list.Reset` an open contains, and the line
    /// says so.
    #[test]
    fn text_names_every_call_the_total_the_slow_ones_and_the_longest() {
        let mut calls = [[0u64; 4]; KINDS];
        calls[Call::Open as usize] = [60, 30_000, 1, 12_000];
        calls[Call::Reset as usize] = [60, 9_000, 0, 0];
        calls[Call::Close as usize] = [2_100, 42_000, 0, 0];
        calls[Call::Execute as usize] = [60, 30_000, 0, 0];
        let text = text(60.0, 4242, &held(calls, Some((12_000, Call::Open))));

        assert!(text.contains("(LARP_CARD_TIMES)"), "the line says the switch it needs: {text}");
        assert!(text.contains("per frame over 60 frames, to frame 4242"), "{text}");
        // 2,220 calls (2,280 less the 60 resets an open already contains) and
        // 102 ms over 60 frames: 37.0 a frame, 1.70 ms a frame.
        assert!(text.contains("37.0 calls, 1.70 ms a frame, list.Reset left out of both"), "{text}");
        // One call of the 2,220 at the bar, its 12 ms 0.20 ms a frame.
        assert!(text.contains("1 slow of 2220 calls at 10 ms or more (0.20 ms a frame)"), "{text}");
        assert!(text.contains("the longest 12.0 ms (allocators::open)"), "{text}");
        // Every kind that was called has its row, at its own figures a frame.
        assert!(text.contains("allocators::open 1.0 calls 0.50 ms, 1 slow"), "{text}");
        assert!(text.contains("list.Reset (inside an open) 1.0 calls 0.15 ms"), "{text}");
        assert!(text.contains("list.Close 35.0 calls 0.70 ms"), "{text}");
        assert!(text.contains("ExecuteCommandLists 1.0 calls 0.50 ms"), "{text}");
    }

    /// The stall this lane exists for, with the reset it contains: a driver
    /// that blocked one `Reset` was charged twice — 1,918.3 ms of a stall that
    /// was 960 ms, and "2 slow" for one blocked open. The totals are the rows
    /// without the nested reset, so the line reads one slow open; the reset's
    /// own row still says what it cost, inside it.
    #[test]
    fn the_totals_leave_out_the_reset_an_open_already_contains() {
        let mut calls = [[0u64; 4]; KINDS];
        calls[Call::Open as usize] = [1, 960_000, 1, 960_000];
        calls[Call::Reset as usize] = [1, 958_300, 1, 958_300];
        calls[Call::Close as usize] = [35, 700, 0, 0];
        let figures = held(calls, Some((960_000, Call::Open)));
        let text = text(1.0, 26_408, &figures);
        // The totals are the sum of the rows the line adds: every kind but the
        // nested reset.
        let rows: u64 = figures
            .calls
            .iter()
            .enumerate()
            .filter(|(call, _)| *call != Call::Reset as usize)
            .map(|(_, c)| c[0])
            .sum();
        assert_eq!(rows, 36, "the rows the totals sum");
        assert!(text.contains("36.0 calls, 960.70 ms a frame"), "{text}");
        assert!(text.contains("1 slow of 36 calls at 10 ms or more"), "{text}");
        assert!(!text.contains("2 slow of 2"), "one blocked reset is one slow call, not two: {text}");
        assert!(!text.contains("1918"), "and the stall is not charged twice: {text}");
        assert!(text.contains("list.Reset (inside an open) 1.0 calls 958.30 ms, 1 slow"), "{text}");
        assert!(text.contains("the longest 960.0 ms (allocators::open)"), "{text}");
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
        let text = text(1.0, 101_930, &held(calls, Some((958_300, Call::Open))));

        assert!(text.contains("allocators::open 1.0 calls 958.30 ms, 1 slow"), "{text}");
        assert!(text.contains("1 slow of 36 calls at 10 ms or more"), "{text}");
        assert!(text.contains("the longest 958.3 ms (allocators::open)"), "{text}");
        assert!(!text.contains("ExecuteCommandLists"), "a call not made has no row: {text}");
        assert!(
            !text.contains("list.Reset (inside an open) 1.0 calls"),
            "nor does a reset not made: {text}"
        );
    }

    /// A window in which nothing was called has no line: an empty figure is not
    /// a finding, and the frame line already carries enough.
    #[test]
    fn text_is_empty_when_no_call_was_made() {
        assert_eq!(text(60.0, 4242, &Window::default()), "");
        // A stale microsecond figure with no call behind it is not a window.
        let mut stale = [[0u64; 4]; KINDS];
        stale[Call::Open as usize] = [0, 5_000, 0, 0];
        assert_eq!(text(60.0, 4242, &held(stale, None)), "");
    }

    /// A window whose calls are all faster than the clock's step is still a
    /// window with a call in it: its kind is kept, where a bare microsecond
    /// figure with a sentinel kind printed "the longest 0.0 ms
    /// (allocators::open)" for a window that made no open at all.
    #[test]
    fn a_window_of_calls_under_a_microsecond_keeps_the_kind_it_timed() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        for _ in 0..3 {
            counted(Call::Close, 0);
        }
        let window = take_window();
        assert_eq!(window.longest, Some((0, Call::Close)), "a call of no whole microseconds keeps its kind");
        assert_eq!(window.calls[Call::Close as usize][0], 3);
        let text = text(1.0, 7, &window);
        assert!(text.contains("3.0 calls, 0.00 ms a frame"), "{text}");
        assert!(text.contains("the longest 0.0 ms (list.Close)"), "{text}");
        assert!(!text.contains("(allocators::open)"), "a window with no open must not name one: {text}");
    }

    /// A take that raced nothing invents no kind: the window the next line
    /// holds has no longest, and the line says so instead of naming the first
    /// kind, where two independent swaps could leave a real figure under the
    /// wrong kind.
    #[test]
    fn a_window_taken_with_no_call_in_it_names_no_longest() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        counted(Call::Open, 250);
        assert_eq!(take_window().longest, Some((250, Call::Open)));
        assert_eq!(take_window().longest, None, "a taken window starts with no longest, not a sentinel kind");
        let mut calls = [[0u64; 4]; KINDS];
        calls[Call::Close as usize] = [2, 400, 0, 0];
        let text = text(1.0, 9, &held(calls, None));
        assert!(text.contains("the longest none"), "{text}");
        assert!(!text.contains("(allocators::open)"), "a figure with no call behind it names no kind: {text}");
    }

    /// The window is taken whole: a call cannot land between the two halves of
    /// a take, so its count and its microseconds cannot be printed in
    /// different windows (and a window whose only content was such a half was
    /// an empty line after the counters had been drained).
    #[test]
    fn a_charge_cannot_land_inside_a_take() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let (while_held, taken) = std::thread::scope(|scope| {
            // A take in progress: the window's lock, as `take_window` holds it.
            let mut held = lock();
            let charge = scope.spawn(|| counted(Call::Close, 1_000));
            std::thread::yield_now();
            let while_held = held.calls[Call::Close as usize][0];
            let taken = std::mem::take(&mut *held);
            drop(held);
            charge.join().expect("the charge finished");
            (while_held, taken)
        });
        assert_eq!(while_held, 0, "the charge waits for the window a take holds");
        assert_eq!(taken.calls, [[0u64; 4]; KINDS], "the take did not see the charge");
        let next = take_window();
        assert_eq!(next.calls[Call::Close as usize][0], 1, "the charge landed in the next window, whole");
        assert_eq!(next.calls[Call::Close as usize][1], 1_000, "with its own microseconds");
    }

    /// The same invariant under load: every window a line prints is made of
    /// whole calls — its microseconds are its calls' — and no call is lost or
    /// counted twice across the windows.
    #[test]
    fn a_call_charged_while_a_window_is_taken_lands_whole_in_one_window() {
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        const THREADS: usize = 4;
        const EACH: usize = 5_000;
        const US: u64 = 1_000;
        let mut windows = Vec::new();
        std::thread::scope(|scope| {
            for _ in 0..THREADS {
                scope.spawn(|| {
                    for _ in 0..EACH {
                        counted(Call::Close, US);
                    }
                });
            }
            for _ in 0..2_000 {
                windows.push(take_window());
            }
        });
        // The producers have joined; what they charged after the last take is
        // the window the next line would print.
        windows.push(take_window());
        let calls: u64 = windows.iter().map(|w| w.calls[Call::Close as usize][0]).sum();
        let micros: u64 = windows.iter().map(|w| w.calls[Call::Close as usize][1]).sum();
        assert_eq!(calls, (THREADS * EACH) as u64, "no call is lost and none is counted twice");
        assert_eq!(micros, calls * US, "the microseconds of all the windows are their calls'");
        for window in &windows {
            let [n, us, slow, slow_us] = window.calls[Call::Close as usize];
            assert_eq!(us, n * US, "a window holds whole calls, {n} of them in {us} us");
            assert_eq!((slow, slow_us), (0, 0), "a 1 ms call is under the bar");
            if n > 0 {
                assert_eq!(window.longest, Some((US, Call::Close)), "the longest is a call the window holds");
            }
        }
    }

    /// The counter itself: every call adds its microseconds, and only a call at
    /// or over the bar raises the slow count (the bar is `>=`, not `>`), the
    /// longest of them all kept with its kind — set with the counts, in one
    /// window.
    #[test]
    fn every_call_is_counted_and_a_call_at_the_bar_is_slow() {
        let _clean = Clean::take();
        counted(Call::Close, 1_000);
        counted(Call::Close, SLOW_US - 1);
        counted(Call::Open, SLOW_US);
        counted(Call::Execute, 20_000);
        let window = take_window();
        let calls = &window.calls;

        assert_eq!(calls[Call::Close as usize][0], 2, "every call is counted");
        assert_eq!(calls[Call::Close as usize][1], 1_000 + SLOW_US - 1, "and its microseconds");
        assert_eq!(calls[Call::Close as usize][2], 0, "a call under the bar is not slow");
        assert_eq!(calls[Call::Open as usize][2], 1, "a call exactly at the bar is slow");
        assert_eq!(calls[Call::Open as usize][3], SLOW_US, "the slow calls' microseconds");
        assert_eq!(calls[Call::Execute as usize][2], 1, "and so is one over it");
        assert_eq!(
            window.longest,
            Some((20_000, Call::Execute)),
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
        let window = take_window();
        assert_eq!(
            window.calls[Call::Close as usize][0], 2,
            "the failed call is counted too: {:?}",
            window.calls
        );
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
        assert_eq!(take_window().calls, [[0; 4]; KINDS], "no call lands with the switch off");
        assert_eq!(text(60.0, 4242, &Window::default()), "", "an empty window is no line");

        set_on_for_test(Some(true));
        assert!(on(), "the test override is on");
        assert_eq!(timed(Call::Open, || 7), 7);
        let window = take_window();
        assert_eq!(window.calls[Call::Open as usize][0], 1, "the same call is counted with the switch on");
        assert!(
            text(1.0, 7, &window).contains("allocators::open 1.0 calls"),
            "the line names it"
        );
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
