//! Frame pacing: the title sets a frame interval and waits for each frame
//! to begin. Ours is a clock started by the first interval set, ticking
//! once per interval; the token is the frame number. Each event kind
//! (origin, vblank, flip) happens once per tick, so two waits for the same
//! kind never end on the same tick: the title polls the origin
//! with "token on time-out" (starting its next frame at once) and is paced
//! by a blocking wait for the flip before each present.
//!
//! `LARP_EVEN_PACING=1` replaces that grid for the origin with a schedule
//! kept from the last begin ([`even`]): one interval between begins, never
//! a shorter one to catch up after a late frame. Off unless set.
//!
//! shortcut: event offsets are ignored (every event is at the tick); tie
//! the clock to presentation if a title paces by them.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::object::{HRESULT, S_FALSE, S_OK, This};

/// What a wait returns when its time is up first.
const TIMEOUT: HRESULT = S_FALSE;
/// The frame-origin event: the one that starts frames and makes tokens.
const ORIGIN: u32 = 0;
/// Make the frame's token even if the wait times out (the title starts the
/// frame early).
const TOKEN_ON_TIMEOUT: u32 = 2;
const SIXTIETH: Duration = Duration::from_micros(16_667);

struct Clock {
    start: Instant,
    interval: Duration,
    /// The tick number at `start` (ticks go on across interval changes).
    first: u64,
}

static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);
static FRAME: AtomicU64 = AtomicU64::new(0);

/// The even schedule ([`even`]): when the last frame began, and what the
/// layer slept since.
#[derive(Clone, Copy)]
struct Schedule {
    begin: Option<Instant>,
    /// What the layer slept since that begin (the flip wait's grid, a poll's
    /// time-out). The frame's own time is measured without it, so a sleep
    /// cannot become the next interval.
    slept: Duration,
}

static SCHEDULE: Mutex<Schedule> = Mutex::new(Schedule {
    begin: None,
    slept: Duration::ZERO,
});

/// `LARP_EVEN_PACING=1`: a frame begins at least one interval after the last
/// one began, never sooner to catch up (see [`even`]). Off unless set.
fn even_pacing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_EVEN_PACING").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!(
                "frame pacing: even (a frame begins at least one interval after the last, never \
                 sooner to catch up)"
            );
        }
        on
    })
}

fn clock() -> std::sync::MutexGuard<'static, Option<Clock>> {
    CLOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn schedule_guard() -> std::sync::MutexGuard<'static, Schedule> {
    SCHEDULE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Even pacing, the `LARP_EVEN_PACING=1` switch, for the origin event's
/// begin: it is scheduled from the last begin instead of from the clock's
/// grid (Zelbrad/VIda-LARP `6426a77`, the `wait()` part of that change).
///
/// The grid is absolute — the clock's start plus whole intervals — so a
/// frame that missed its tick is followed by one begun at once *and* by the
/// next one pulled back to the grid point it left: intervals of 12 ms after
/// 45 ms ones at a 16.7 ms cap, which frame generation shows as a judder.
/// Here a begin is one interval after the last begin or later, and a late
/// frame re-anchors the schedule on the begin it actually got: no debt, no
/// catching up.
mod even {
    use std::time::{Duration, Instant};

    /// How late a begin may be and still keep the schedule instead of
    /// re-anchoring: a sleep's overshoot is a few hundred microseconds, a
    /// frame that missed its interval is milliseconds.
    pub(super) const SLACK: Duration = Duration::from_millis(2);

    /// One interval, as this schedule keeps it: the interval the title asked
    /// for, or the frame's own time when that is longer. When frames already
    /// outrun the asked interval (4K on a 60 cap: ~28 ms against 16.7) the
    /// switch is inert, by construction - the wait is zero either way.
    ///
    /// `took` keeps the anchor honest: without subtracting what the layer
    /// slept since the last begin, a held begin's target would be back-dated
    /// by the sleep. It does not lengthen a wait - a pace the frame already
    /// ran past yields `last + pace <= now`, i.e. zero - and the property that
    /// one slow frame costs one slow frame comes from [`wait`]'s saturating
    /// difference, not from this subtraction. Do not delete that difference.
    pub(super) fn interval(asked: Duration, took: Option<Duration>) -> Duration {
        match took {
            Some(took) if took > asked => took,
            _ => asked,
        }
    }

    /// How long a begin still waits from `now`: until one interval after the
    /// last begin, or nothing when that has passed — a late frame is followed
    /// by a begin at once, never by a shortened interval to catch up, and a
    /// stall leaves one begin to make, not a queue of them.
    pub(super) fn wait(now: Instant, last_begin: Option<Instant>, interval: Duration) -> Duration {
        last_begin.map_or(Duration::ZERO, |last| (last + interval).saturating_duration_since(now))
    }

    /// The begin the schedule counts from, after a frame began at `now`: the
    /// target it was held for when the schedule made the begin and it met it
    /// (within `SLACK`), else `now`. Keeping the target while on time stops a
    /// sleep's overshoot from adding up; moving to `now` when late is what
    /// leaves no debt behind.
    pub(super) fn anchor(now: Instant, last_begin: Option<Instant>, interval: Duration) -> Instant {
        last_begin.map_or(now, |last| {
            let target = last + interval;
            if now.saturating_duration_since(target) < SLACK {
                target
            } else {
                now
            }
        })
    }

    /// The begin the schedule counts from, after a frame began at `now`: it
    /// was held by the schedule (`held`) or made by the title early on a
    /// time-out. A held begin is [`anchor`]; one nothing held is its own
    /// anchor, not the target it ran ahead of — otherwise the next interval
    /// would be counted from a point it never began at.
    pub(super) fn began(
        now: Instant,
        last_begin: Option<Instant>,
        interval: Duration,
        held: bool,
    ) -> Instant {
        if held {
            anchor(now, last_begin, interval)
        } else {
            now
        }
    }
}

/// The wait a begin gets: one interval after the last begin when the switch
/// is on ([`even`]), else `grid` — the wait the clock's ticks gave, untouched,
/// so the switch off is the pacing as it was.
fn next_begin(
    on: bool,
    now: Instant,
    last_begin: Option<Instant>,
    interval: Duration,
    grid: Duration,
) -> Duration {
    if on {
        even::wait(now, last_begin, interval)
    } else {
        grid
    }
}

/// Device method: a frame every `length` microseconds. The period is how
/// many intervals a frame may take to reach the display (pipeline depth),
/// not part of the rate.
pub(crate) extern "system" fn set_interval(
    _: This,
    _output: This,
    length: u32,
    _period: u32,
    _flags: u32,
) -> HRESULT {
    let interval = match length {
        0 => SIXTIETH,
        us => Duration::from_micros(u64::from(us)),
    };
    tracing::info!(?interval, "frame interval: asked by the title");
    // A new interval starts from now, after the last tick handed out.
    let first = LAST
        .iter()
        .map(|t| t.load(Ordering::Relaxed))
        .max()
        .unwrap_or(0);
    *clock() = Some(Clock {
        start: Instant::now(),
        interval,
        first,
    });
    S_OK
}

/// Device method: events are scheduled at every tick.
pub(crate) extern "system" fn schedule(
    _: This,
    _kind: u32,
    _offset: u32,
    _list: *const u8,
    _flags: u32,
) -> HRESULT {
    S_OK
}

/// Frames begun so far (frame waits that ended).
pub fn current() -> u64 {
    FRAME.load(Ordering::Relaxed)
}

/// Per event kind (origin, vblank, flip and later kinds): the last tick a
/// wait for it ended on.
static LAST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn last(kind: u32) -> &'static AtomicU64 {
    &LAST[(kind as usize).min(LAST.len() - 1)]
}

/// The next tick after now and after the last one a wait for `kind` ended
/// on (an event happens once per tick: a wait woken a little early must not
/// let the next one end on the same tick), and how long until it.
fn next_tick(kind: u32) -> (u64, Duration, Duration) {
    let mut clock = clock();
    let c = clock.get_or_insert_with(|| Clock {
        start: Instant::now(),
        interval: SIXTIETH,
        first: 0,
    });
    let elapsed = c.start.elapsed().as_nanos();
    let interval = c.interval;
    let interval_ns = interval.as_nanos().max(1);
    let tick =
        (c.first + (elapsed / interval_ns + 1) as u64).max(last(kind).load(Ordering::Relaxed) + 1);
    let at = u128::from(tick - c.first) * interval_ns;
    (
        tick,
        Duration::from_nanos(at.saturating_sub(elapsed) as u64),
        interval,
    )
}
/// Device method: blocks until the next tick (or the time-out); an origin
/// wait then hands out the new frame's token. Other events keep the token
/// the title passes. Ticks are absolute (start plus whole intervals), so
/// lateness never accumulates.
pub(crate) extern "system" fn wait(
    _: This,
    kind: u32,
    timeout_ms: u32,
    _list: *const u8,
    flags: u32,
    token: *mut u64,
) -> HRESULT {
    larp_tracy::title_thread_name("title: waits for frame events");
    let _zones = crate::submitzones::enter(crate::submitzones::Place::FrameWait);
    let origin = kind == ORIGIN;
    let (mut tick, mut wait, interval) = next_tick(kind);
    let limit = Duration::from_millis(u64::from(timeout_ms));
    // A poll: its time is up before the clock's next tick can come.
    let _timed = crate::framewaits::call(if limit < interval {
        crate::framewaits::Call::EventPoll
    } else {
        crate::framewaits::Call::EventWait
    });
    // A blocking wait for an event that has happened since the last wait
    // for it ended (a frame took longer than a tick) ends at once, on the
    // tick that passed: sleeping on to the next one cost 17 ms of every
    // 730 ms frame (one run: "2.0 frame waits sleeping 16.8 ms"). Polls (a
    // time-out shorter than a tick) answer as before.
    //
    // With `LARP_EVEN_PACING=1` a blocking wait for the origin takes the
    // even schedule instead ([`even`]): one interval after the last begin,
    // the frame's own time as the interval when that is longer than the
    // cap's, and none of the grid's catching up.
    let pacing = even_pacing();
    let even = origin && pacing && limit >= interval;
    let mut pace = interval;
    if even {
        let (last_begin, last_slept) = {
            let scheduled = schedule_guard();
            (scheduled.begin, scheduled.slept)
        };
        let now = Instant::now();
        // The last frame's own time: from its begin to now, less what the
        // layer slept in it. A sleep left in would raise the next interval,
        // whose sleep would raise the one after: one 45 ms hitch would pin
        // the loop at 45 ms for the rest of the run.
        let took = last_begin
            .map(|last| now.saturating_duration_since(last).saturating_sub(last_slept));
        pace = even::interval(interval, took);
        wait = next_begin(even, now, last_begin, pace, wait);
    } else if limit >= wait && tick > last(kind).load(Ordering::Relaxed) + 1 {
        tick -= 1;
        wait = Duration::ZERO;
    }
    let slept = wait.min(limit);
    crate::framewaits::slept(slept.as_micros() as u64);
    let hr = if wait > limit {
        std::thread::sleep(limit);
        TIMEOUT
    } else {
        std::thread::sleep(wait);
        last(kind).fetch_max(tick, Ordering::Relaxed);
        S_OK
    };
    if pacing {
        // Every sleep counts against the frame's own time, which is read at
        // the next begin; that begin starts the count again below.
        schedule_guard().slept += slept;
    }
    #[cfg(feature = "diagnostics")]
    {
        use crate::copystat::{C, add};
        add(C::PaceWaits, 1);
        add(C::PaceUs, wait.min(limit).as_micros() as u64);
    }
    // A frame begun on a time-out takes no tick: its flip still does.
    if origin && (hr == S_OK || flags & TOKEN_ON_TIMEOUT != 0) {
        if pacing {
            // The schedule counts from every begin — one it made and one the
            // title made early on a time-out alike: a begin left out would
            // have the next frame measured from the begin before it, and one
            // frame's overrun would read as two.
            let now = Instant::now();
            let mut scheduled = schedule_guard();
            // A poll that lands on a tick answers S_OK without the schedule holding
            // it; only an even-schedule begin may anchor on the target.
            scheduled.begin = Some(even::began(now, scheduled.begin, pace, even && hr == S_OK));
            scheduled.slept = Duration::ZERO;
        }
        // Tokens count frames (consecutive), not ticks.
        let frame = FRAME.fetch_add(1, Ordering::Relaxed) + 1;
        // The title's frame as it begins one: the origin event's new token.
        larp_tracy::frame_mark_named!("title frame (origin event)");
        crate::host::tick();
        crate::stall::start();
        // Which figure the memory gates use, and why, once a run: a capped
        // scope and an uncapped one must be told apart from the log, because
        // inside a cgroup the host's own available RAM is not the run's.
        crate::host::memory_gates_say();
        crate::reflex::submit_begin();
        if !token.is_null() {
            // SAFETY: checked non-null; the title passes its token.
            unsafe { token.write(frame) };
        }
    }
    #[cfg(feature = "diagnostics")]
    tracing::trace!(
        kind,
        timeout_ms,
        flags,
        hr,
        tick,
        wait_us = wait.as_micros() as u64,
        frame = current(),
        "frame wait: returned"
    );
    hr
}

/// Device method: no statistics are kept, so none are returned.
pub(crate) extern "system" fn statistics(
    _: This,
    _token: u64,
    _kinds: u32,
    count: *mut u32,
    _out: *mut u8,
) -> HRESULT {
    if !count.is_null() {
        // SAFETY: checked non-null.
        unsafe { count.write(0) };
    }
    S_OK
}


#[cfg(test)]
mod tests {
    use super::{SIXTIETH, even, next_begin};
    use std::time::{Duration, Instant};

    /// The 60 fps cap, as the title asks for it.
    const CAP: Duration = SIXTIETH;

    #[test]
    fn one_interval_is_kept_from_the_last_begin() {
        let t0 = Instant::now();
        // Asked again 10 ms after the last begin: the rest of the interval.
        assert_eq!(
            even::wait(t0 + Duration::from_millis(10), Some(t0), CAP),
            CAP - Duration::from_millis(10)
        );
        // At one interval there is nothing left to wait.
        assert_eq!(even::wait(t0 + CAP, Some(t0), CAP), Duration::ZERO);
        // A microsecond after it the begin is late, and the wait never goes
        // negative.
        assert_eq!(
            even::wait(t0 + CAP + Duration::from_micros(1), Some(t0), CAP),
            Duration::ZERO
        );
        // Before any begin the first frame is not held.
        assert_eq!(even::wait(t0, None, CAP), Duration::ZERO);
    }

    #[test]
    fn a_late_frame_is_not_caught_up() {
        let t0 = Instant::now();
        // A 45 ms frame at a 16.7 ms cap: its own overrun is the whole of its
        // interval, so the next begin waits nothing.
        let late = t0 + Duration::from_millis(45);
        assert_eq!(even::wait(late, Some(t0), CAP), Duration::ZERO);
        // The schedule counts from the begin it got, not from the grid point
        // it missed: no 28.3 ms catch-up interval follows.
        assert_eq!(even::anchor(late, Some(t0), CAP), late);
    }

    #[test]
    fn an_overrun_delays_the_next_by_its_own_time_not_the_cap() {
        // The interval paced to after a 45 ms frame is 45 ms, its own time —
        // not the cap's 16.7 ms, and not 16.7 ms on top of the frame.
        let pace = even::interval(CAP, Some(Duration::from_millis(45)));
        assert_eq!(pace, Duration::from_millis(45));

        let t0 = Instant::now();
        let began = t0 + Duration::from_millis(45);
        assert_eq!(even::wait(began, Some(t0), pace), Duration::ZERO);
        assert_eq!(even::anchor(began, Some(t0), pace), began);

        // Frames of 28 ms after it: each waits out its own time and no more.
        let pace = even::interval(CAP, Some(Duration::from_millis(28)));
        assert_eq!(pace, Duration::from_millis(28));
        let next = began + Duration::from_millis(28);
        assert_eq!(even::wait(next, Some(began), pace), Duration::ZERO);
    }

    #[test]
    fn a_stall_leaves_one_begin_to_make() {
        let t0 = Instant::now();
        let after = t0 + Duration::from_secs(5);
        // One begin at once when the stall ends…
        assert_eq!(even::wait(after, Some(t0), CAP), Duration::ZERO);
        let began = even::anchor(after, Some(t0), CAP);
        assert_eq!(began, after);
        // …and the one after it waits exactly one interval: five seconds do
        // not leave 300 begins owed.
        assert_eq!(even::wait(after, Some(began), CAP), CAP);
        assert_eq!(even::anchor(after + CAP, Some(began), CAP), after + CAP);
    }

    #[test]
    fn one_interval_is_the_present_interval_when_the_cap_is_not_binding() {
        // 4K at a 60 fps cap: a frame takes ~28 ms, so the interval paced to
        // is 28 ms and not the cap's 16.7.
        assert_eq!(
            even::interval(CAP, Some(Duration::from_millis(28))),
            Duration::from_millis(28)
        );
        // Under the cap the asked interval is kept.
        assert_eq!(even::interval(CAP, Some(Duration::from_millis(10))), CAP);
        assert_eq!(even::interval(CAP, None), CAP);
    }

    #[test]
    fn a_hitch_does_not_become_the_interval() {
        // What `wait` measures: the gap from the last begin less what the
        // layer slept in it. A 45 ms gap in which the layer slept 17 ms is a
        // frame of 28 ms, so the interval comes back down after a hitch.
        let gap = Duration::from_millis(45);
        let slept = Duration::from_millis(17);
        let took = gap - slept;
        assert_eq!(even::interval(CAP, Some(took)), Duration::from_millis(28));
        // Measured without the subtraction the same gap would raise the
        // interval and keep it there: the ratchet this leaves out.
        assert_eq!(even::interval(CAP, Some(gap)), gap);
    }

    #[test]
    fn a_begin_the_title_made_early_is_its_own_anchor() {
        let t0 = Instant::now();
        let early = t0 + Duration::from_millis(4);
        // A begin the schedule held keeps the target, so a sleep's overshoot
        // does not add up…
        assert_eq!(even::began(early, Some(t0), CAP, true), t0 + CAP);
        // …but one the title made on a time-out is its own anchor, or the
        // next interval would be counted from a point it never began at.
        assert_eq!(even::began(early, Some(t0), CAP, false), early);
        // Late either way, the begin it got is the anchor.
        let late = t0 + Duration::from_millis(45);
        assert_eq!(even::began(late, Some(t0), CAP, true), late);
        assert_eq!(even::began(late, Some(t0), CAP, false), late);
    }

    #[test]
    fn off_leaves_the_grid_pacing_untouched() {
        let t0 = Instant::now();
        let grids = [
            Duration::ZERO,
            Duration::from_millis(3),
            CAP,
            Duration::from_millis(40),
        ];
        let begins = [None, Some(t0), Some(t0 + Duration::from_millis(50))];
        for grid in grids {
            for last in begins {
                assert_eq!(next_begin(false, t0, last, CAP, grid), grid);
            }
        }
        // On, the grid's wait is not what is slept: the pair is a
        // specification, not a duplicate.
        assert_eq!(next_begin(true, t0, Some(t0), CAP, Duration::ZERO), CAP);
    }

    #[test]
    fn a_begin_the_schedule_did_not_hold_cannot_anchor_ahead() {
        // A poll that lands on a tick answers S_OK without the even schedule
        // holding it; anchoring on the target would push the next begin out by
        // up to one interval. Only a held begin may anchor on it.
        let t0 = Instant::now();
        let early = t0 + Duration::from_millis(10);
        assert_eq!(even::began(early, Some(t0), CAP, false), early);
        assert_eq!(even::began(early, Some(t0), CAP, true), t0 + CAP);
    }

    #[test]
    fn an_overrun_leaves_zero_wait_and_the_next_interval_from_it() {
        // The property the saturating difference carries: one slow frame costs
        // one slow frame, and the interval after it is counted from the begin
        // it actually got - not from a grid point it missed.
        let t0 = Instant::now();
        let slow = t0 + Duration::from_millis(45);
        let pace = even::interval(CAP, Some(Duration::from_millis(45)));
        assert_eq!(even::wait(slow, Some(t0), pace), Duration::ZERO);
        let anchored = even::began(slow, Some(t0), pace, true);
        assert_eq!(anchored, slow);
        assert_eq!(even::wait(slow, Some(anchored), pace), pace);
    }
}
