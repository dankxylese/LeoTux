//! The submit path's zones in the profiler (builds that are its client,
//! `larp_tracy::ON`; nothing otherwise): the title's queue calls and
//! present, the frame event wait, the layer's places around a submission
//! ([`enter`]), the stages of a submission one after another inside it
//! ([`submission`], [`to`]), and the waits and host calls inside those
//! ([`within`], [`host`]).
//!
//! A place entered is a zone until its guard goes; a stage is a zone from
//! its [`to`] until the next one or the end of the place it is in. A place
//! entered inside a stage is a zone inside the stage's, its own stages end
//! with it, and the stage goes on after it: zones end in the order they
//! began.
//! A reader of the trace finds the frames by "the title's present".
//!
//! The stages are also kept outside the profiler, in every build: the stage
//! the submitting thread is in is published ([`stage_now`]) so a stall report
//! can say where a prepare stands, and the time spent in each is summed
//! ([`line`], behind `LARP_CARD_TIMES`) so a log from a release run shows
//! which part of a prepare is the cost — a 3.1 s prepare inside
//! `started..prepared` could not be told apart from the card, a lock or the
//! driver before this (the stutter-hunt dig).

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering::Acquire, Ordering::Relaxed, Ordering::Release};

use larp_tracy::Zone;

/// A place or stage that has a zone.
#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Place {
    // `Host::submit`, stage by stage.
    /// Waiting for the submission lock.
    Lock,
    /// `plan_card_order`.
    Plan,
    /// `late_blocked` and the settle or wait it asks for.
    Blocked,
    /// The sweep, with the settle made for it.
    Sweep,
    /// `make_waiting`, `shadow::preparing`.
    Begin,
    /// The one write-watch asking, its rechecks and the settles they ask for.
    AskOnce,
    /// `run_deferred` of each list (with its planned fills' wait).
    Steps,
    /// `prelude` of each list.
    Preludes,
    /// `Batch::flush`.
    Flush,
    /// `ask_once_end`, `take_snapshots`, the settle for card results.
    Snapshots,
    PiecesSend,
    TextureSend,
    SmallSend,
    CardBefore,
    /// The host's `ExecuteCommandLists` of the lists, its `Signal`, the
    /// card clock's signal.
    Execute,
    /// After the send: the ranges the flight declares, until the return.
    After,
    /// A submission that is waited for: from its execute to the return.
    Sync,
    // Outside `Host::submit`.
    /// The title's `ExecuteCommandLists`, outside what is below.
    Queue,
    /// `execute_late` around its submission: joining the line of flights.
    Join,
    /// `execute_late` after the join: the settle or wait it asks for
    /// (fewer than 256 lists in the air; bottom-of-pipe writes).
    Most,
    /// `land`: landed flights' lists reset and kept.
    Land,
    /// `queue::release_held`, outside the submissions it makes.
    Release,
    /// The title's present, outside the above.
    Present,
    /// The title's queue `Signal`.
    Signal,
    /// The title's queue `Wait`.
    Wait,
    /// The frame event wait (`frame::wait`, sleeping to the tick).
    FrameWait,
}

impl Place {
    /// Every place, in the order [`Place::id`] counts them.
    const ALL: [Place; 26] = [
        Place::Lock,
        Place::Plan,
        Place::Blocked,
        Place::Sweep,
        Place::Begin,
        Place::AskOnce,
        Place::Steps,
        Place::Preludes,
        Place::Flush,
        Place::Snapshots,
        Place::PiecesSend,
        Place::TextureSend,
        Place::SmallSend,
        Place::CardBefore,
        Place::Execute,
        Place::After,
        Place::Sync,
        Place::Queue,
        Place::Join,
        Place::Most,
        Place::Land,
        Place::Release,
        Place::Present,
        Place::Signal,
        Place::Wait,
        Place::FrameWait,
    ];

    /// This place's number: what [`PUBLISHED`] holds and [`SPENT_US`] is
    /// indexed by.
    pub(crate) fn id(self) -> u32 {
        self as u32
    }

    /// The place numbered `id`, if there is one.
    pub(crate) fn from_id(id: u32) -> Option<Place> {
        Place::ALL.get(id as usize).copied()
    }

    /// The place as the lines name it — the profiler's zone name, so a log and
    /// a trace say the same words. Kept in step with [`of`], which the
    /// profiler's own names come from.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Place::Lock => "submit: the submission lock",
            Place::Plan => "submit: plan_card_order",
            Place::Blocked => "submit: late_blocked",
            Place::Sweep => "submit: sweep",
            Place::Begin => "submit: make_waiting",
            Place::AskOnce => "submit: the write-watch asking",
            Place::Steps => "submit: steps (copies, refreshes, fills)",
            Place::Preludes => "submit: preludes",
            Place::Flush => "submit: flushes",
            Place::Snapshots => "submit: snapshots",
            Place::PiecesSend => "submit: pieces_send",
            Place::TextureSend => "submit: texture_send",
            Place::SmallSend => "submit: small_send",
            Place::CardBefore => "submit: card_before",
            Place::Execute => "submit: execute and signal",
            Place::After => "submit: after the send",
            Place::Sync => "submit: waited-for submission",
            Place::Queue => "the title's ExecuteCommandLists",
            Place::Join => "execute_late: join the line",
            Place::Most => "execute_late: the wait under 256 lists",
            Place::Land => "land: lists reset",
            Place::Release => "release_held",
            Place::Present => "the title's present",
            Place::Signal => "the title's queue Signal",
            Place::Wait => "the title's queue Wait",
            Place::FrameWait => "frame event wait",
        }
    }
}

/// How many places there are ([`Place::ALL`]).
const STAGES: usize = Place::ALL.len();

/// The stage the submitting thread is in (`u32::MAX`: none) and the moment it
/// began (microseconds, [`crate::host::now_us`]): read by the stall line, in
/// every build ([`stage_now`]).
static PUBLISHED: [AtomicU64; 2] = [AtomicU64::new(u32::MAX as u64), AtomicU64::new(0)];

/// Per place, the submitting thread's microseconds in it since the last frame
/// line ([`line`]).
static SPENT_US: [AtomicU64; STAGES] = [const { AtomicU64::new(0) }; STAGES];

/// A wait or host call inside a place ([`within`]).
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// Waiting for flights to land, or for the card.
    Landings,
    /// Waiting for the submission lock outside a submission.
    Lock,
    /// A host call of the layer's own: list resets and closes,
    /// `ExecuteCommandLists`, `UpdateTileMappings`, signals.
    Host,
}

thread_local! {
    /// The stage this thread is in, with the profiler's zone of it.
    static STAGE: RefCell<Option<(Place, Zone)>> = const { RefCell::new(None) };
    /// When this thread's stage began (`crate::host::now_us`).
    static SINCE: Cell<u64> = const { Cell::new(0) };
    /// Whether this thread is inside `Host::submit` ([`submission`]): only its
    /// stages are summed and published — a title thread's queue call is not a
    /// prepare.
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

fn of(place: Place) -> Zone {
    use larp_tracy::location as at;
    if !larp_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match place {
        Place::Lock => at!("submit: the submission lock"),
        Place::Plan => at!("submit: plan_card_order"),
        Place::Blocked => at!("submit: late_blocked"),
        Place::Sweep => at!("submit: sweep"),
        Place::Begin => at!("submit: make_waiting"),
        Place::AskOnce => at!("submit: the write-watch asking"),
        Place::Steps => at!("submit: steps (copies, refreshes, fills)"),
        Place::Preludes => at!("submit: preludes"),
        Place::Flush => at!("submit: flushes"),
        Place::Snapshots => at!("submit: snapshots"),
        Place::PiecesSend => at!("submit: pieces_send"),
        Place::TextureSend => at!("submit: texture_send"),
        Place::SmallSend => at!("submit: small_send"),
        Place::CardBefore => at!("submit: card_before"),
        Place::Execute => at!("submit: execute and signal"),
        Place::After => at!("submit: after the send"),
        Place::Sync => at!("submit: waited-for submission"),
        Place::Queue => at!("the title's ExecuteCommandLists"),
        Place::Join => at!("execute_late: join the line"),
        Place::Most => at!("execute_late: the wait under 256 lists"),
        Place::Land => at!("land: lists reset"),
        Place::Release => at!("release_held"),
        Place::Present => at!("the title's present"),
        Place::Signal => at!("the title's queue Signal"),
        Place::Wait => at!("the title's queue Wait"),
        Place::FrameWait => at!("frame event wait"),
    })
}

/// This thread goes from the stage it is in to `next` (`None`: no stage). The
/// time it spent in the stage it leaves is summed, and inside a submission the
/// stage it enters is published as from now ([`stage_now`]).
fn leave_for(next: Option<Place>) {
    let now = crate::host::now_us();
    if INSIDE.with(|i| i.get())
        && let Some(before) = STAGE.with(|s| s.borrow().as_ref().map(|(place, _)| *place))
    {
        // The sums are a `LARP_CARD_TIMES` switch's; the published stage is
        // every build's (the stall line reads it).
        if crate::cardzones::times() {
            let spent = now.saturating_sub(SINCE.with(|s| s.get()));
            SPENT_US[before.id() as usize].fetch_add(spent, Relaxed);
        }
        match next {
            Some(next) => {
                // The moment before the stage, so a reader that sees the stage
                // sees a time no later than now.
                PUBLISHED[1].store(now, Relaxed);
                PUBLISHED[0].store(u64::from(next.id()), Release);
            }
            None => PUBLISHED[0].store(u64::MAX, Release),
        }
    }
    SINCE.with(|s| s.set(now));
}

/// The stage the submitting thread is in now, and since when (microseconds,
/// [`crate::host::now_us`]): the stall line's word for where a prepare stands.
pub(crate) fn stage_now() -> Option<(Place, u64)> {
    let id = PUBLISHED[0].load(Acquire);
    Place::from_id(id as u32).map(|place| (place, PUBLISHED[1].load(Relaxed)))
}

/// A place's zone and the stage it interrupts, until the guard goes.
#[must_use]
pub(crate) struct Opened {
    /// A submission's own zone, held to end it on drop (never read).
    _zone: Option<Zone>,
    outer: Option<(Place, Zone)>,
    /// Whether this opened a submission, whose end leaves no stage published.
    submission: bool,
}

/// In `place` until the guard goes.
pub(crate) fn enter(place: Place) -> Opened {
    leave_for(Some(place));
    let outer = STAGE.with(|s| s.replace(Some((place, of(place)))));
    Opened { _zone: None, outer, submission: false }
}

/// `Host::submit` until the guard goes: its first stage is the lock.
pub(crate) fn submission() -> Opened {
    INSIDE.with(|i| i.set(true));
    leave_for(Some(Place::Lock));
    let zone = larp_tracy::zone!("submission");
    let outer = STAGE.with(|s| s.replace(Some((Place::Lock, of(Place::Lock)))));
    Opened { _zone: Some(zone), outer, submission: true }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if self.submission {
            // Nothing is published from here on: the prepare is over.
            leave_for(None);
            INSIDE.with(|i| i.set(false));
        } else {
            leave_for(self.outer.as_ref().map(|(place, _)| *place));
        }
        // The last stage's zone, then this place's own (the `_zone` field, on
        // a submission), then the stage it interrupted goes on: zones end in
        // the order they began.
        drop(STAGE.with(|s| s.take()));
        if let Some((place, zone)) = self.outer.take() {
            STAGE.with(|s| *s.borrow_mut() = Some((place, zone)));
        }
    }
}

/// The next stage of a submission (or the next part of a place).
pub(crate) fn to(place: Place) {
    leave_for(Some(place));
    // Its zone ends before the next one begins: zones end in the order they
    // began.
    drop(STAGE.with(|s| s.take()));
    STAGE.with(|s| *s.borrow_mut() = Some((place, of(place))));
}

/// A wait or host call, a zone until it goes.
pub(crate) fn within(kind: Kind) -> Zone {
    use larp_tracy::location as at;
    if !larp_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match kind {
        Kind::Landings => at!("wait: landings or the card"),
        Kind::Lock => at!("wait: the submission lock"),
        Kind::Host => at!("host call"),
    })
}

/// `f`, a host call of the layer's own ([`Kind::Host`]).
pub(crate) fn host<R>(f: impl FnOnce() -> R) -> R {
    let _host = within(Kind::Host);
    f()
}

/// The microseconds in each place since the last call, by [`Place::id`], and
/// zeroed.
fn take_spent() -> [u64; STAGES] {
    SPENT_US.each_ref().map(|s| s.swap(0, Relaxed))
}

/// With `LARP_CARD_TIMES`, behind the frame line: the submitting thread's time
/// in each stage of preparing a submission, per frame. The send and allocation
/// stages are the ones a multi-second prepare has to show up in if
/// `heaps::take`, `CreateHeap`/`CreatePlacedResource`/`Map` or the staging cut
/// is the cost.
pub(crate) fn line(frames: f64) {
    if !crate::cardzones::times() {
        return;
    }
    let text = text(frames, crate::frame::current(), &take_spent());
    if !text.is_empty() {
        tracing::info!("{text}");
    }
}

/// The line [`line`] prints, or nothing when no stage was spent in. Pure, so
/// the figures can be read without a run.
pub(crate) fn text(frames: f64, frame: u64, spent: &[u64; STAGES]) -> String {
    let ms = |us: u64| us as f64 / 1e3 / frames;
    let named: Vec<String> = Place::ALL
        .iter()
        .zip(spent)
        .filter(|(_, us)| ms(**us) >= 0.005)
        .map(|(place, us)| format!("{} {:.2} ms", place.name(), ms(*us)))
        .collect();
    if named.is_empty() {
        return String::new();
    }
    let all: f64 = placed_total(spent, frames);
    format!(
        "the submitting thread's stages of a submission (LARP_CARD_TIMES), per frame over {frames:.0} frames, \
         to frame {frame}: {}; {all:.2} ms in all of them",
        named.join(", ")
    )
}

/// The milliseconds a frame of the stages that [`text`] names — the same stages,
/// so the list and its total agree.
fn placed_total(spent: &[u64; STAGES], frames: f64) -> f64 {
    spent
        .iter()
        .filter(|us| **us as f64 / 1e3 / frames >= 0.005)
        .map(|us| *us as f64 / 1e3 / frames)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every stage has its own id, in the order they are declared, and a name
    /// the lines print: `id` is what the published stage and the per-stage sums
    /// are indexed by, so a stage added without a slot would shift every other
    /// stage's figures.
    #[test]
    fn every_stage_has_its_own_id_and_its_printed_name() {
        for (i, place) in Place::ALL.iter().enumerate() {
            assert_eq!(place.id() as usize, i, "{place:?}");
            assert_eq!(Place::from_id(i as u32), Some(*place), "{place:?}");
        }
        assert_eq!(Place::from_id(u32::MAX), None, "the sentinel is no stage");
        assert_eq!(Place::PiecesSend.name(), "submit: pieces_send");
        assert_eq!(Place::SmallSend.name(), "submit: small_send");
        assert_eq!(Place::CardBefore.name(), "submit: card_before");
    }

    /// The stage line behind the frame line (`LARP_CARD_TIMES`): the send and
    /// allocation stages carry their own milliseconds a frame, which is where a
    /// multi-second prepare has to show up if `heaps::take` and the driver calls
    /// behind it are the cost.
    #[test]
    fn stage_text_gives_the_send_stages_their_ms_a_frame() {
        let mut spent = [0u64; STAGES];
        spent[Place::PiecesSend.id() as usize] = 246_000; // 4.10 ms a frame over 60
        spent[Place::SmallSend.id() as usize] = 30_000; // 0.50 ms
        spent[Place::Sweep.id() as usize] = 0; // not printed
        let text = text(60.0, 4242, &spent);
        assert!(text.contains("submit: pieces_send 4.10 ms"), "{text}");
        assert!(text.contains("submit: small_send 0.50 ms"), "{text}");
        assert!(!text.contains("submit: sweep"), "a stage with no time is left out: {text}");
        assert!(text.contains("per frame over 60 frames, to frame 4242"), "{text}");
        assert!(text.contains("4.60 ms in all of them"), "{text}");
    }
}
