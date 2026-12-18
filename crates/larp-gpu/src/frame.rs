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
/// Limit the CPU time a single frame wait may spend spinning.
const MAX_SPIN_US: u64 = 10_000;

/// A switch value with surrounding whitespace and one pair of surrounding
/// double quotes gone, as a runtime switch reads it: `set LARP_X="0"` stores
/// `"0"`, read as `0` (`larp_core::switch` has this helper in newer trees).
fn unquoted(text: &str) -> &str {
    let value = text.trim();
    value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .map_or(value, str::trim)
}

/// `LARP_FRAME_SPIN_US`: how many microseconds at the end of a blocking frame
/// wait to spin instead of sleeping, [`MAX_SPIN_US`] at most; `0` (unset, an
/// empty value or `0`) keeps plain sleep, and anything that is not a number
/// reads as off with `true` (warned once by [`spin_margin`]).
fn parse_spin_margin(raw: Option<&str>) -> (Duration, bool) {
    let Some(text) = raw.map(unquoted).filter(|s| !s.is_empty()) else {
        return (Duration::ZERO, false);
    };
    match text.parse::<u64>() {
        Ok(us) => (Duration::from_micros(us.min(MAX_SPIN_US)), false),
        Err(_) => (Duration::ZERO, true),
    }
}

/// The spin margin, read once. Off unless `LARP_FRAME_SPIN_US` asks for it:
/// a configured frame rate can be far above what the frames actually run at,
/// so spinning is opt-in, and it says once when it is on or unreadable.
fn spin_margin() -> Duration {
    static MARGIN: OnceLock<Duration> = OnceLock::new();
    *MARGIN.get_or_init(|| {
        let raw = std::env::var_os("LARP_FRAME_SPIN_US");
        let raw_text = raw.as_ref().and_then(|v| v.to_str());
        let (margin, invalid) = if raw.is_some() && raw_text.is_none() {
            (Duration::ZERO, true)
        } else {
            parse_spin_margin(raw_text)
        };
        if invalid {
            tracing::warn!(
                value = ?raw,
                "LARP_FRAME_SPIN_US: invalid microsecond count, spinning disabled (said once)"
            );
        } else if !margin.is_zero() {
            tracing::info!(
                spin_us = margin.as_micros() as u64,
                "frame pacing: LARP_FRAME_SPIN_US set"
            );
        }
        margin
    })
}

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

/// One wait's plan: the tick it ends on, whether it is a poll, what it
/// answers, and the moment it is to wake (measured from the clock's start).
#[derive(Debug)]
struct Plan {
    tick: u64,
    poll: bool,
    hr: HRESULT,
    /// The planned wake, from the clock's start.
    target: Duration,
    /// How long the wait is planned to block.
    planned: Duration,
    /// How far past its tick a wait that ends without blocking already is:
    /// the tick it ends on has passed (the clamp below), so the wait is
    /// `past` late for it. Zero for every wait that blocks.
    past: Duration,
}

/// Plans a wait `elapsed` after the clock's start (`first` is the tick number
/// there, `previous` the tick the last wait for the kind ended on, `limit`
/// the title's time-out): the next tick after now and after `previous` (an
/// event happens once per tick: a wait woken a little early must not let the
/// next one end on the same tick), what the wait answers, and how long until
/// it.
///
/// A tick that has passed since the last wait for this kind ended — the frame
/// took longer than a tick — ends the wait at once on the tick that passed,
/// whatever the time-out: sleeping on to the next one cost 17 ms of every
/// 730 ms frame, and a time-out shorter than the wait (a poll at a 30 cap)
/// slept its whole time-out on a tick that had already passed (issue #4056,
/// ~33 ms a frame).
fn plan(
    elapsed: Duration,
    interval: Duration,
    first: u64,
    previous: u64,
    limit: Duration,
) -> Option<Plan> {
    let period = interval.as_nanos().max(1);
    let poll = limit < interval;
    let after = previous.checked_add(1)?;
    let next = first
        .checked_add(u64::try_from(elapsed.as_nanos() / period).ok()?)?
        .checked_add(1)?
        .max(after);
    let at = u128::from(next - first).checked_mul(period)?;
    let remaining = at.saturating_sub(elapsed.as_nanos());
    let (tick, hr, planned, past) = if next > after {
        // The tick that passed: `next` came from the grid (a bumped `next`
        // is `after`, which does not pass this branch), so `tick >= first`.
        let tick = next - 1;
        let at_tick = u128::from(tick.saturating_sub(first)).saturating_mul(period);
        let past = elapsed.as_nanos().saturating_sub(at_tick);
        (
            tick,
            S_OK,
            Duration::ZERO,
            Duration::from_nanos(u64::try_from(past).unwrap_or(u64::MAX)),
        )
    } else if remaining > limit.as_nanos() {
        (next, TIMEOUT, limit, Duration::ZERO)
    } else {
        (
            next,
            S_OK,
            Duration::from_nanos(u64::try_from(remaining).ok()?),
            Duration::ZERO,
        )
    };
    Some(Plan {
        tick,
        poll,
        hr,
        target: elapsed.checked_add(planned)?,
        planned,
        past,
    })
}

/// Whether the wait hands out the new frame's token: the origin event, on a
/// wait that reached its tick or on a time-out the title starts its frame on.
fn issues_token(kind: u32, hr: HRESULT, flags: u32) -> bool {
    kind == ORIGIN && (hr == S_OK || flags & TOKEN_ON_TIMEOUT != 0)
}

/// Splits a wait into the coarse sleep before its deadline and the tail it
/// spins: `margin` off the end spins, and a wait no longer than the margin
/// does not sleep at all. No margin: the whole wait sleeps.
fn sleep_spin_split(wait: Duration, margin: Duration) -> (Duration, Duration) {
    if wait.is_zero() || margin.is_zero() {
        (wait, Duration::ZERO)
    } else if wait > margin {
        (wait - margin, margin)
    } else {
        (Duration::ZERO, wait)
    }
}

/// The spin margin a wait gets: `margin` only for a blocking wait that
/// reaches its tick (S_OK); a poll, a time-out, nothing to wait or the
/// switch unset gets none and sleeps plainly (a zero wait takes
/// [`block_plan`]'s zero-duration sleep, the yield).
fn spin_for(hr: HRESULT, poll: bool, planned: Duration, margin: Duration) -> Duration {
    if margin.is_zero() || planned.is_zero() || poll || hr != S_OK {
        Duration::ZERO
    } else {
        margin
    }
}

/// Blocks to `deadline` and returns what actually blocked and how late the
/// wake was past it, a coarse sleep's overshoot included. `margin` spins
/// instead of sleeping at the end of the wait ([`sleep_spin_split`]); the
/// clock and the sleep are passed in so tests can drive preemption and
/// overshoot.
fn wait_until(
    deadline: Instant,
    margin: Duration,
    mut now: impl FnMut() -> Instant,
    sleep: impl FnOnce(Duration),
) -> (Duration, Duration) {
    let began = now();
    let (coarse, _tail) = sleep_spin_split(deadline.saturating_duration_since(began), margin);
    if !coarse.is_zero() {
        sleep(coarse);
    }
    let mut end = began;
    if end < deadline {
        end = now();
        while end < deadline {
            std::hint::spin_loop();
            end = now();
        }
    }
    (
        end.saturating_duration_since(began),
        end.saturating_duration_since(deadline),
    )
}

/// Blocks as the plan says and returns what blocked and how late the wake
/// was: a planned wait to `deadline` through [`wait_until`] (with the spin
/// margin [`spin_for`] gave it), and a zero planned wait — a tick already
/// passed, a zero time-out, a poll that answers at once — one zero-duration
/// sleep: the yield `larp b5360b09` keeps on Windows (`Sleep(0)`, "including
/// the Windows yield on zero-duration waits"), which `vodka 0e53bc9` drops.
/// A title polling in a loop must still give up the core.
fn block_plan(
    planned: Duration,
    deadline: Instant,
    margin: Duration,
    now: impl FnMut() -> Instant,
    sleep: impl FnOnce(Duration),
) -> (Duration, Duration) {
    if planned.is_zero() {
        sleep(Duration::ZERO);
        return (Duration::ZERO, Duration::ZERO);
    }
    wait_until(deadline, margin, now, sleep)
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
    let (start, elapsed, interval, first, previous) = {
        let mut clock = clock();
        let now = Instant::now();
        let c = clock.get_or_insert_with(|| Clock {
            start: now,
            interval: SIXTIETH,
            first: 0,
        });
        (
            c.start,
            now.saturating_duration_since(c.start),
            c.interval,
            c.first,
            last(kind).load(Ordering::Relaxed),
        )
    };
    let limit = Duration::from_millis(u64::from(timeout_ms));
    let Plan {
        tick,
        poll,
        mut hr,
        mut target,
        mut planned,
        mut past,
    } = plan(elapsed, interval, first, previous, limit).unwrap_or(Plan {
        tick: previous,
        poll: limit < interval,
        hr: TIMEOUT,
        target: elapsed,
        planned: Duration::ZERO,
        past: Duration::ZERO,
    });
    // A poll: its time is up before the clock's next tick can come.
    let _timed = crate::framewaits::call(if poll {
        crate::framewaits::Call::EventPoll
    } else {
        crate::framewaits::Call::EventWait
    });
    // With `LARP_EVEN_PACING=1` a blocking wait for the origin takes the
    // even schedule instead ([`even`]): one interval after the last begin,
    // the frame's own time as the interval when that is longer than the
    // cap's, and none of the grid's catching up.
    let pacing = even_pacing();
    let origin = kind == ORIGIN;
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
        let wait = next_begin(even, now, last_begin, pace, planned);
        planned = wait.min(limit);
        hr = if wait > limit { TIMEOUT } else { S_OK };
        // The grid tick's lateness is not the even schedule's: clear it.
        past = Duration::ZERO;
        match elapsed.checked_add(planned) {
            Some(at) => target = at,
            None => {
                hr = TIMEOUT;
                planned = Duration::ZERO;
                target = elapsed;
            }
        }
    }
    let (blocked, wake_late) = if let Some(deadline) = start.checked_add(target) {
        let margin = spin_for(hr, poll, planned, spin_margin());
        block_plan(planned, deadline, margin, Instant::now, std::thread::sleep)
    } else {
        hr = TIMEOUT;
        (Duration::ZERO, Duration::ZERO)
    };
    // A wait that ended at once on a tick already passed (the clamp above)
    // did not block, and the trace's late_us is how long ago that tick was;
    // a blocked wait's lateness is what wait_until measured past its deadline.
    let _late = wake_late.max(past);
    if hr == S_OK {
        last(kind).fetch_max(tick, Ordering::Relaxed);
    }
    let slept = blocked;
    crate::framewaits::slept(slept.as_micros() as u64);
    if pacing {
        // Every sleep counts against the frame's own time, which is read at
        // the next begin; that begin starts the count again below. The
        // planned wait is counted, not the wake's measured overshoot, so the
        // even schedule sees what it slept before this change too.
        schedule_guard().slept += planned;
    }
    #[cfg(feature = "diagnostics")]
    {
        use crate::copystat::{C, add};
        add(C::PaceWaits, 1);
        add(C::PaceUs, slept.as_micros() as u64);
    }
    // A frame begun on a time-out takes no tick: its flip still does.
    if issues_token(kind, hr, flags) {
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
        planned_us = planned.as_micros() as u64,
        blocked_us = slept.as_micros() as u64,
        late_us = _late.as_micros() as u64,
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
    use super::{
        ORIGIN, S_OK, SIXTIETH, TIMEOUT, TOKEN_ON_TIMEOUT, block_plan, even, issues_token,
        next_begin, parse_spin_margin, plan, sleep_spin_split, spin_for, wait_until,
    };
    use std::time::{Duration, Instant};

    /// The 60 fps cap, as the title asks for it.
    const CAP: Duration = SIXTIETH;

    /// The spin margin [`parse_spin_margin`] gives `1500`.
    const MARGIN: Duration = Duration::from_micros(1_500);

    #[test]
    fn deadlines_survive_preemption_and_coarse_overshoot() {
        let epoch = Instant::now();
        let us = Duration::from_micros;
        for (limit, delay, blocked, hr) in [
            (16_000, 0, 8_000, S_OK),
            (16_000, 2_000, 6_000, S_OK),
            (16_000, 6_900, 1_100, S_OK),
            (16_000, 10_000, 0, S_OK),
            (3_000, 1_000, 2_000, TIMEOUT),
            (3_000, 9_000, 0, TIMEOUT),
            (8_000, 0, 8_000, S_OK),
        ] {
            let p = plan(us(8_000), us(16_000), 0, 0, us(limit)).unwrap();
            assert_eq!(p.hr, hr);
            // Preempted `delay` past the planned start, then an exact sleep:
            // what blocked is measured from the wake, not from the plan.
            let time = std::cell::Cell::new(epoch + us(8_000 + delay));
            let (actual, late) = wait_until(
                epoch + p.target,
                Duration::ZERO,
                || time.get(),
                |d| time.set(time.get() + d),
            );
            assert_eq!(actual, us(blocked));
            assert_eq!(late, us(delay).saturating_sub(p.planned));
        }
        // A coarse sleep that overshoots the deadline by 2 ms is measured as
        // late: 10 ms blocked for an 8 ms deadline…
        let time = std::cell::Cell::new(epoch);
        assert_eq!(
            wait_until(
                epoch + us(8_000),
                Duration::ZERO,
                || time.get(),
                |d| time.set(epoch + d + us(2_000))
            ),
            (us(10_000), us(2_000))
        );
        // …and with a spin margin the last 1.5 ms spins instead of sleeping
        // (a 6.5 ms sleep that wakes at 8.5 ms: 8.5 ms blocked, 0.5 ms late).
        let time = std::cell::Cell::new(epoch);
        assert_eq!(
            wait_until(
                epoch + us(8_000),
                MARGIN,
                || time.get(),
                |d| time.set(epoch + d + us(2_000))
            ),
            (us(8_500), us(500))
        );
    }

    #[test]
    fn sleep_spin_split_keeps_zero_overhead_and_puts_the_tail_at_the_end() {
        let us = Duration::from_micros;
        assert_eq!(
            sleep_spin_split(Duration::ZERO, MARGIN),
            (Duration::ZERO, Duration::ZERO)
        );
        assert_eq!(sleep_spin_split(us(500), MARGIN), (Duration::ZERO, us(500)));
        assert_eq!(sleep_spin_split(us(1_500), MARGIN), (Duration::ZERO, us(1_500)));
        assert_eq!(
            sleep_spin_split(us(1_501), MARGIN),
            (us(1), us(1_500))
        );
        assert_eq!(
            sleep_spin_split(CAP, MARGIN),
            (Duration::from_micros(16_667 - 1_500), us(1_500))
        );
        // No margin: the whole wait sleeps.
        assert_eq!(sleep_spin_split(CAP, Duration::ZERO), (CAP, Duration::ZERO));
    }

    #[test]
    fn only_a_reaching_blocking_wait_with_a_margin_gets_a_spin_tail() {
        let wait = Duration::from_millis(2);
        // Unset and zero disable spinning, so a wait keeps plain sleep.
        for off in [parse_spin_margin(None).0, parse_spin_margin(Some("0")).0] {
            assert_eq!(off, Duration::ZERO);
            assert_eq!(spin_for(S_OK, false, wait, off), Duration::ZERO);
        }
        // A poll, a time-out and a wait with nothing to wait for: plain sleep.
        assert_eq!(spin_for(S_OK, true, wait, MARGIN), Duration::ZERO);
        assert_eq!(spin_for(TIMEOUT, false, wait, MARGIN), Duration::ZERO);
        assert_eq!(spin_for(S_OK, false, Duration::ZERO, MARGIN), Duration::ZERO);
        // A blocking wait that reaches its tick spins its margin.
        assert_eq!(spin_for(S_OK, false, wait, MARGIN), MARGIN);
        assert_eq!(
            spin_for(S_OK, false, Duration::from_micros(500), MARGIN),
            MARGIN
        );
    }

    #[test]
    fn frame_spin_us_parses_default_zero_clamped_and_invalid() {
        let default = Duration::ZERO;
        assert_eq!(parse_spin_margin(None), (default, false));
        assert_eq!(parse_spin_margin(Some("")), (default, false));
        assert_eq!(parse_spin_margin(Some("  ")), (default, false));
        assert_eq!(parse_spin_margin(Some("0")), (Duration::ZERO, false));
        assert_eq!(parse_spin_margin(Some("\"0\"")), (Duration::ZERO, false));
        assert_eq!(
            parse_spin_margin(Some("750")),
            (Duration::from_micros(750), false)
        );
        assert_eq!(
            parse_spin_margin(Some("25000")),
            (Duration::from_micros(10_000), false)
        );
        assert_eq!(parse_spin_margin(Some("\"1500\"")), (MARGIN, false));
        assert_eq!(parse_spin_margin(Some("bad")), (default, true));
    }

    #[test]
    fn polls_catch_up_and_tokens() {
        let ms = Duration::from_millis;
        let check = |t, last, limit| {
            let p = plan(ms(t), ms(10), 0, last, ms(limit)).unwrap();
            (p.tick, p.hr, p.poll, p.planned, p.past)
        };
        // A poll that finds a tick passed ends at once on that tick (issue
        // #4056), whatever its time-out: 19 ms in, tick 1 (10 ms) has passed,
        // 9 ms ago — `past` is the wait's lateness for the tick it ends on.
        assert_eq!(check(19, 0, 0), (1, S_OK, true, ms(0), ms(9)));
        assert_eq!(check(19, 0, 1), (1, S_OK, true, ms(0), ms(9)));
        assert_eq!(check(97, 0, 10), (9, S_OK, false, ms(0), ms(7)));
        // A tick not yet passed: the poll times out, a longer time-out waits.
        assert_eq!(check(1, 2, 10), (3, TIMEOUT, false, ms(10), ms(0)));
        assert_eq!(check(1, 2, 29), (3, S_OK, false, ms(29), ms(0)));
        assert!(issues_token(ORIGIN, S_OK, 0));
        assert!(!issues_token(ORIGIN, TIMEOUT, 0));
        assert!(issues_token(ORIGIN, TIMEOUT, TOKEN_ON_TIMEOUT));
        assert!(!issues_token(1, S_OK, TOKEN_ON_TIMEOUT));
        assert!(plan(ms(1), ms(1), u64::MAX, 0, ms(1)).is_none());
        assert!(plan(ms(1), ms(1), 0, u64::MAX, ms(1)).is_none());
    }

    #[test]
    fn caps_stay_on_the_original_phase() {
        for hz in [30, 40, 60, 120, 240] {
            let interval = Duration::from_micros((1_000_000 + hz / 2) / hz);
            for i in 0..500 {
                let p = plan(
                    interval * i + Duration::from_micros(300),
                    interval,
                    12,
                    12 + u64::from(i),
                    interval,
                )
                .unwrap();
                assert_eq!(
                    (p.hr, p.target, p.tick),
                    (S_OK, interval * (i + 1), 13 + u64::from(i))
                );
            }
        }
    }

    #[test]
    fn a_missed_tick_ends_at_once_even_with_a_shorter_timeout() {
        // Issue #4056: at a 30 cap (33.3 ms), a poll whose time-out (16 ms)
        // is shorter than the wait to the next tick still ends at once on
        // the tick that passed, instead of sleeping its whole time-out.
        let interval = Duration::from_micros(33_333);
        let limit = Duration::from_millis(16);
        let elapsed = interval + Duration::from_millis(1);
        let p = plan(elapsed, interval, 0, 0, limit).unwrap();
        assert!(p.poll);
        assert_eq!((p.hr, p.tick, p.planned), (S_OK, 1, Duration::ZERO));
        assert_eq!(p.target, elapsed);
        // The trace's late_us on this path: how long ago tick 1 was.
        assert_eq!(p.past, Duration::from_millis(1));
        // Tick 1 has not passed yet: the poll waits out its time-out.
        let p = plan(Duration::from_millis(5), interval, 0, 0, limit).unwrap();
        assert_eq!((p.hr, p.tick, p.planned, p.past), (TIMEOUT, 1, limit, Duration::ZERO));
    }

    #[test]
    fn a_zero_planned_wait_takes_the_zero_duration_sleep_yield() {
        // larp b5360b09 keeps the Windows yield on a zero-duration wait
        // (`Sleep(0)`, "including the Windows yield on zero-duration waits"):
        // a poll that ends at once on a passed tick, a zero time-out, must
        // still take a zero-duration sleep, not skip blocking entirely.
        let epoch = Instant::now();
        let slept = std::cell::Cell::new(None);
        let (blocked, late) = block_plan(Duration::ZERO, epoch, Duration::ZERO, || epoch, |d| {
            slept.set(Some(d));
        });
        assert_eq!(slept.get(), Some(Duration::ZERO));
        assert_eq!((blocked, late), (Duration::ZERO, Duration::ZERO));

        // A planned wait is slept, not yielded: wait_until sleeps its coarse
        // part and measures the wake.
        let time = std::cell::Cell::new(epoch);
        let slept = std::cell::Cell::new(None);
        let (blocked, late) = block_plan(
            Duration::from_millis(8),
            epoch + Duration::from_millis(8),
            Duration::ZERO,
            || time.get(),
            |d| {
                slept.set(Some(d));
                time.set(time.get() + d);
            },
        );
        assert_eq!(slept.get(), Some(Duration::from_millis(8)));
        assert_eq!((blocked, late), (Duration::from_millis(8), Duration::ZERO));
    }

    #[test]
    fn a_wake_early_of_the_deadline_spins_the_rest() {
        // The spin loop inside wait_until: a sleep that wakes early leaves
        // the rest to spin (the clock advances a microsecond a read).
        let epoch = Instant::now();
        let us = Duration::from_micros;
        let time = std::cell::Cell::new(epoch);
        let reads = std::cell::Cell::new(0u32);
        let (blocked, late) = wait_until(
            epoch + us(8_000),
            MARGIN,
            || {
                let t = time.get();
                reads.set(reads.get() + 1);
                time.set(t + us(1));
                t
            },
            // The coarse part is 8 ms - 1.5 ms = 6.5 ms; waking at half of
            // it leaves 3.25 ms to spin.
            |d| time.set(time.get() + d / 2),
        );
        assert_eq!(blocked, us(8_000));
        assert_eq!(late, Duration::ZERO);
        assert!(reads.get() > 1_000, "the spin loop read the clock {} times", reads.get());
    }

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
