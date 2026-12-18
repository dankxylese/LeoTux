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
//! A stage that is a part of another ([`Place::part_of`], entered by [`part`])
//! is a zone and a row of its own, and its time is its parent's too: the stall
//! line names the part while it lasts, carries the whole of the stage it
//! belongs to beside it ([`whole_since`]), and the line behind the frame line
//! prints both rows without counting the part twice in the total. The send's
//! gathers are parts too (`TextureTake`, `TextureDue`, and the linger's own
//! gather), so no second of it falls between parts unnamed. A part of a part is
//! a part by the same rule — `mips` split into trim, send and slots,
//! `preludes` into lists, layouts and copy-back, `small_send` into its gather,
//! the copy queue's list, the retirement behind it, the readback list, the fed
//! heap, the tile mappings and the copy queue's fence — charged to the stage it
//! splits and, through it, to the stage above. Any stage's whole is read up
//! that chain, so a stall inside a part still carries the seconds of the stage
//! it belongs to, and every stage with parts names its glue (`/ other`) beside
//! them.
//! A reader of the trace finds the frames by "the title's present".
//!
//! The stages are also kept outside the profiler, in every build: the stage
//! the submitting thread is in is published ([`stage_now`]) so a stall report
//! can say where a prepare stands, and the time spent in each is summed
//! ([`line`], behind `LARP_CARD_TIMES`) so a log from a release run shows
//! which part of a prepare is the cost — a 3.1 s prepare inside
//! `started..prepared` could not be told apart from the card, a lock or the
//! driver before this (the stutter-hunt dig).
//!
//! Two windows were never summed, and a run showed them as a row nothing
//! printed: the sweep and the wait for the submission lock, both of which run
//! before it is held ([`PRE_LOCK`]), and the inside of `small_send / copies`,
//! which is 70 % of a 12,635-draw prepare (6.92 of 9.91 ms) in one row
//! ([`COPIES_PARTS`]). Both are rows now.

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
    /// `preludes`' per-list tail made: the list's own prelude list when it
    /// repeats (`sync_list`), its fills' list (`prelude`), and the layer's pass
    /// before it (`layers_before`).
    PreludeLists,
    /// `preludes`' `layouts_submitted`: one `stated` per recorded texture
    /// barrier, under its mutex.
    PreludeLayouts,
    /// `preludes`' `crate::copyback::behind`: the readbacks' copies behind the
    /// lists that wrote them.
    PreludeCopyback,
    /// `Batch::flush`.
    Flush,
    /// `ask_once_end`, `take_snapshots`, the settle for card results.
    Snapshots,
    PiecesSend,
    TextureSend,
    /// `texture_send`'s part for the mip handles ([`crate::mips`]).
    TextureMips,
    /// `mips`' look at the kept store (`crate::mips::submission`, its `trim`):
    /// the card's use, the ceiling and the drops.
    MipsTrim,
    /// `mips`' own send: the queue taken, the handles' copies recorded, the
    /// list closed and executed on the host queue, the buffers retired.
    MipsSend,
    /// `mips / send`'s making of the host textures its ops need: the
    /// `hosted.texture` creation in `find` (`crate::texevents::Hosted::texture`,
    /// `crate::texevents::Maker::Drain`).
    MipsMake,
    /// `mips / send`'s copy loop: the barriers and the `CopyTextureRegion`
    /// calls recording each upload and card copy.
    MipsCopies,
    /// `mips`' slots: the registry asked which slots show the drained handles,
    /// and one `descriptor::remake` per slot.
    MipsSlots,
    /// `texture_send`'s gather of what the texture events queued
    /// (`crate::texevents::take`, under the queue's lock).
    TextureTake,
    /// `texture_send`'s drain of what the texture events queued.
    TextureDrain,
    /// `texture_send`'s gather of the held slots that became due
    /// (`crate::texevents::due`, under the held slots' lock).
    TextureDue,
    /// `texture_send`'s flips of the held slots that became due.
    TextureFlips,
    /// `texture_send`'s end: the slots whose released texture nothing reads,
    /// gathered (`crate::texevents::lingered`) and made null.
    TextureLinger,
    /// The buffer objects' open uses (`crate::bufobj`): each list's uses
    /// taken (`HostList::take_open_uses`), each object of the class uploaded
    /// once a submission ahead of the lists that used it under an open write
    /// lock (`crate::shadow::object_written`), and the check's sweep once a
    /// frame (diagnostics). Not texture work and no part of the send: its
    /// time is this stage's alone.
    BufObjUses,
    SmallSend,
    /// `small_send`'s gather: what waits to be sent up, taken and split —
    /// the buffer objects' and taken buffers' own (`crate::shadow`'s owned
    /// sends), and, with copy batching on, the pieces and the fed heap too.
    SmallTake,
    /// `small_send`'s copy queue's list: the runs planned, every copy
    /// recorded, the list claimed, closed and run, and kept — what the stage
    /// packages and submits.
    SmallCopies,
    /// `small_send / copies`' gather of the copies it sends: the
    /// `Vec::with_capacity` and the three push loops of `small_and_heap_send`.
    CopiesGather,
    /// `small_send / copies`' pending destinations noted with
    /// `LARP_COPY_WAIT_SMART` (`Host::note_copy_dests`), under the pending
    /// guard.
    CopiesNote,
    /// `small_send / copies`' runs planned: the linear pass that proves the
    /// copies are already in emission order (`crate::host::copy_stream`) or
    /// the planner behind it (`copy_runs`).
    CopiesPlan,
    /// `small_send / copies`' recording of every copy: one
    /// `CopyBufferRegion` a call, folded where contiguous — the calls into
    /// vkd3d-proton themselves, and the per-copy glue around them.
    CopiesEmit,
    /// `small_send / copies`' list claimed: the pool's lock and the
    /// allocator open behind it (`crate::allocators`), per list the stage
    /// takes.
    CopiesOpen,
    /// `small_send / copies`' list closed and executed on the copy queue.
    CopiesClose,
    /// `small_send`'s buffers let go behind the copy queue's list: the upload
    /// memory of its own and the destinations, kept until the submission has
    /// finished.
    SmallRetire,
    /// `small_send`'s readback objects' own list, behind the flights that
    /// wrote them: the claim, the barrier and the copies recorded, the close,
    /// the execute, and the list kept with them.
    SmallReadback,
    /// `small_send`'s fed heap, to the copy queue where copy batching is off
    /// (`crate::heapfeed`).
    SmallHeap,
    /// `small_send`'s tile mappings of reserved buffers (`crate::sparse`),
    /// ahead of the copies, and the graphics queue put behind them.
    SmallTiles,
    /// `small_send`'s copy queue's fence, signalled behind what it was sent.
    SmallSignal,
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
    /// Not a place: how many of them there are ([`STAGES`]). Its discriminant
    /// is the count, so a place added above it and left out of [`Place::ALL`]
    /// is a length mismatch at compile time, not an index past [`SPENT_US`]
    /// at run time.
    #[doc(hidden)]
    Count,
}

impl Place {
    /// Every place, in the order [`Place::id`] counts them.
    const ALL: [Place; STAGES] = [
        Place::Lock,
        Place::Plan,
        Place::Blocked,
        Place::Sweep,
        Place::Begin,
        Place::AskOnce,
        Place::Steps,
        Place::Preludes,
        Place::PreludeLists,
        Place::PreludeLayouts,
        Place::PreludeCopyback,
        Place::Flush,
        Place::Snapshots,
        Place::PiecesSend,
        Place::TextureSend,
        Place::TextureMips,
        Place::MipsTrim,
        Place::MipsSend,
        Place::MipsMake,
        Place::MipsCopies,
        Place::MipsSlots,
        Place::TextureTake,
        Place::TextureDrain,
        Place::TextureDue,
        Place::TextureFlips,
        Place::TextureLinger,
        Place::BufObjUses,
        Place::SmallSend,
        Place::SmallTake,
        Place::SmallCopies,
        Place::CopiesGather,
        Place::CopiesNote,
        Place::CopiesPlan,
        Place::CopiesEmit,
        Place::CopiesOpen,
        Place::CopiesClose,
        Place::SmallRetire,
        Place::SmallReadback,
        Place::SmallHeap,
        Place::SmallTiles,
        Place::SmallSignal,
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

    /// The stage this one is a part of, where it is a part: the parts of
    /// `texture_send` are charged to its row as well as their own, and so are
    /// the parts of a part (`mips`' three) to `mips`'. `None` for a stage of
    /// its own. The stage a place belongs to, however deep, is [`whole_root`]'s
    /// walk up this chain.
    pub(crate) fn part_of(self) -> Option<Place> {
        match self {
            Place::TextureMips
            | Place::TextureTake
            | Place::TextureDrain
            | Place::TextureDue
            | Place::TextureFlips
            | Place::TextureLinger => Some(Place::TextureSend),
            Place::MipsTrim | Place::MipsSend | Place::MipsSlots => Some(Place::TextureMips),
            Place::MipsMake | Place::MipsCopies => Some(Place::MipsSend),
            Place::PreludeLists | Place::PreludeLayouts | Place::PreludeCopyback => Some(Place::Preludes),
            Place::SmallTake
            | Place::SmallCopies
            | Place::SmallRetire
            | Place::SmallReadback
            | Place::SmallHeap
            | Place::SmallTiles
            | Place::SmallSignal => Some(Place::SmallSend),
            Place::CopiesGather | Place::CopiesNote | Place::CopiesPlan | Place::CopiesEmit | Place::CopiesOpen | Place::CopiesClose => {
                Some(Place::SmallCopies)
            }
            _ => None,
        }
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
            Place::PreludeLists => "submit: preludes / lists",
            Place::PreludeLayouts => "submit: preludes / layouts",
            Place::PreludeCopyback => "submit: preludes / copyback",
            Place::Flush => "submit: flushes",
            Place::Snapshots => "submit: snapshots",
            Place::PiecesSend => "submit: pieces_send",
            Place::TextureSend => "submit: texture_send",
            Place::TextureMips => "submit: texture_send / mips",
            Place::MipsTrim => "submit: texture_send / mips / trim",
            Place::MipsSend => "submit: texture_send / mips / send",
            Place::MipsMake => "submit: texture_send / mips / send / make",
            Place::MipsCopies => "submit: texture_send / mips / send / copies",
            Place::MipsSlots => "submit: texture_send / mips / slots",
            Place::TextureTake => "submit: texture_send / take",
            Place::TextureDrain => "submit: texture_send / drain",
            Place::TextureDue => "submit: texture_send / due",
            Place::TextureFlips => "submit: texture_send / flips",
            Place::TextureLinger => "submit: texture_send / linger",
            Place::BufObjUses => "submit: bufobj uses",
            Place::SmallSend => "submit: small_send",
            Place::SmallTake => "submit: small_send / take",
            Place::SmallCopies => "submit: small_send / copies",
            Place::CopiesGather => "submit: small_send / copies / gather",
            Place::CopiesNote => "submit: small_send / copies / note",
            Place::CopiesPlan => "submit: small_send / copies / plan",
            Place::CopiesEmit => "submit: small_send / copies / emit",
            Place::CopiesOpen => "submit: small_send / copies / open",
            Place::CopiesClose => "submit: small_send / copies / close",
            Place::SmallRetire => "submit: small_send / retire",
            Place::SmallReadback => "submit: small_send / readback",
            Place::SmallHeap => "submit: small_send / heap",
            Place::SmallTiles => "submit: small_send / tiles",
            Place::SmallSignal => "submit: small_send / signal",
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
            Place::Count => "?",
        }
    }

    /// The word the stall line's whole figure is named with: the stage's name
    /// without the `submit: ` the rows are prefixed with, so a stall inside
    /// `small_send / copies` reads `small_send 905.6 ms in all of it` beside the
    /// prepare's 1092.0 ms — the word the stage itself is named by everywhere
    /// else. Asked of the stage a part belongs to ([`whole_root`]), which is a
    /// stage with parts; any other answers its row's name.
    pub(crate) fn short_name(self) -> &'static str {
        match self {
            Place::TextureSend => "texture_send",
            Place::Preludes => "preludes",
            Place::SmallSend => "small_send",
            _ => self.name(),
        }
    }
}

/// How many places there are: [`Place::Count`]'s discriminant, which is the
/// length [`Place::ALL`] must have.
const STAGES: usize = Place::Count as usize;

/// The parts of `texture_send`, in the order they run: its gathers (take,
/// due, linger), the drain between the first two, and the flips and linger
/// pass. Their rows add up to the send's but for the glue between them.
pub(crate) const SEND_PARTS: [Place; 6] = [
    Place::TextureMips,
    Place::TextureTake,
    Place::TextureDrain,
    Place::TextureDue,
    Place::TextureFlips,
    Place::TextureLinger,
];

/// The parts of `mips`, in the order they run: the kept store's trim, the
/// handles' copies sent, and the slots made again. Its rows add up to `mips`'
/// but for the glue between them.
pub(crate) const MIPS_PARTS: [Place; 3] = [Place::MipsTrim, Place::MipsSend, Place::MipsSlots];

/// The parts of `mips / send`, in the order they run: the host textures its
/// ops need made (`/ make`), then their copies recorded (`/ copies`). What
/// neither covers — the list opened, closed and sent, the buffers retired, the
/// send's own accounting — is the send's glue (`/ other`).
pub(crate) const MIPS_SEND_PARTS: [Place; 2] = [Place::MipsMake, Place::MipsCopies];

/// The parts of `preludes`, in the order they run inside a submission's list
/// loop: each list's tail made (its prelude list), the layouts submitted, and
/// the copy-back behind the lists — all of it after the last list.
pub(crate) const PRELUDE_PARTS: [Place; 3] =
    [Place::PreludeLists, Place::PreludeLayouts, Place::PreludeCopyback];

/// The parts of `small_send`, in the order they run: what waits gathered, the
/// copy queue's list, the buffers let go behind it, the readback objects' own
/// list, the fed heap where copy batching is off, the tile mappings and the
/// copy queue's fence. The tile mappings run before the copies where pieces
/// wait and again after them; the fed heap's copies are the batched path's
/// gather instead. Their rows add up to the stage's but for the glue between
/// them.
pub(crate) const SMALL_PARTS: [Place; 7] = [
    Place::SmallTake,
    Place::SmallCopies,
    Place::SmallRetire,
    Place::SmallReadback,
    Place::SmallHeap,
    Place::SmallTiles,
    Place::SmallSignal,
];

/// The parts of `copies`, in the order they run inside the stage: the copies
/// gathered, the pending destinations noted, the runs planned, the copies
/// recorded on the list, the list claimed, and the list closed and executed.
/// Their rows add up to the stage's but for the glue between them. `copies` is
/// where 70 % of a 12,635-draw prepare is (`small_send / copies` 6.92 ms of
/// 9.91 ms of preparing) and none of it could be told apart from the driver's
/// own calls before these; the 1,050 ms glue of one run is split by
/// `CopiesGather` and `CopiesNote`.
pub(crate) const COPIES_PARTS: [Place; 6] = [
    Place::CopiesGather,
    Place::CopiesNote,
    Place::CopiesPlan,
    Place::CopiesEmit,
    Place::CopiesOpen,
    Place::CopiesClose,
];

/// The parts [`text`] subtracts from `place`'s row to name its glue (`/ other`
/// beside it): a stage with no parts has no glue to name. Every part of a stage
/// is in its stage's list ([`Place::part_of`] is the one table, this the other,
/// and a test holds them equal).
fn parts(place: Place) -> &'static [Place] {
    match place {
        Place::TextureSend => &SEND_PARTS,
        Place::TextureMips => &MIPS_PARTS,
        Place::MipsSend => &MIPS_SEND_PARTS,
        Place::Preludes => &PRELUDE_PARTS,
        Place::SmallSend => &SMALL_PARTS,
        Place::SmallCopies => &COPIES_PARTS,
        _ => &[],
    }
}

/// The word [`PUBLISHED`] holds: the publishing thread's id in the high 32 bits,
/// its stage's [`Place::id`] in the low 32 (`0`: nothing published — a thread id
/// is never 0, and no place is entered unpublished).
const NOTHING: u64 = 0;

fn published_word(tid: u32, place: Place) -> u64 {
    (u64::from(tid) << 32) | u64::from(place.id())
}

/// The stage the submitting thread that holds the submission lock is in: the
/// word above, and the moment it began (microseconds,
/// [`crate::host::now_us`]). Read by the stall line, in every build
/// ([`stage_now`]).
static PUBLISHED: [AtomicU64; 2] = [AtomicU64::new(NOTHING), AtomicU64::new(0)];

/// The moment the stage the publisher's stage belongs to began
/// ([`PUBLISHED_WHOLE`], published with the part): the stall line's
/// whole-stage figure, so a stall inside a part still carries the seconds of
/// the stage it belongs to. `WHOLE_NOTHING` until a stage with parts is entered
/// — not 0, which is a real moment (`crate::host::now_us` is 0 for the first
/// microsecond of the process).
static PUBLISHED_WHOLE: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(WHOLE_NOTHING)];

/// [`PUBLISHED_WHOLE`]'s "no stage": the clock's 0 is a moment, so 0 cannot be
/// the sentinel for the moment. The stage's slot is 0 for "none" instead — a
/// place's id plus one is never 0.
const WHOLE_NOTHING: u64 = u64::MAX;

/// Per place, the microseconds the submission-lock holder spent in it since the
/// last frame line ([`line`]).
static SPENT_US: [AtomicU64; STAGES] = [const { AtomicU64::new(0) }; STAGES];

/// Whether the per-stage sums are kept (`LARP_CARD_TIMES`). A test build may
/// force it either way ([`set_sums_for_test`]), as `crate::safecopy`'s switch
/// does, so a wiring test counts its own stages and nobody else's.
fn sums_on() -> bool {
    #[cfg(test)]
    match SUMS_TEST.load(Relaxed) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    crate::cardzones::times()
}

/// 0: the environment's, 1: on, 2: off (tests only).
#[cfg(test)]
static SUMS_TEST: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
fn set_sums_for_test(on: Option<bool>) {
    SUMS_TEST.store(match on {
        Some(true) => 1,
        Some(false) => 2,
        None => 0,
    }, Relaxed);
}

/// A clean slate for a test of this module's globals — the sums zeroed, nothing
/// published, the switch back to the environment's, the stage dropped and this
/// thread off the submit path. They outlive a test (a static outlives every
/// thread), so a wiring test that does not do this sees the last one's array,
/// and its verdict depends on the order the harness ran them in.
#[cfg(test)]
fn reset_for_test() {
    for slot in SPENT_US.each_ref() {
        slot.store(0, Relaxed);
    }
    PUBLISHED[1].store(0, Relaxed);
    PUBLISHED[0].store(NOTHING, Release);
    PUBLISHED_WHOLE[0].store(0, Relaxed);
    PUBLISHED_WHOLE[1].store(WHOLE_NOTHING, Relaxed);
    WHOLE_SINCE.with(|s| s.set(0));
    SUMS_TEST.store(0, Relaxed);
    STAGE.with(|s| s.take());
    SINCE.with(|s| s.set(0));
    CHAINING.with(|c| c.set(false));
    HOLDING.with(|h| h.set(false));
    INSIDE.with(|i| i.set(false));
    PRE_LOCK.with(|p| p.set((0, 0)));
    // The submitter `stage_now` filters on is a static of `crate::host`'s.
    crate::host::set_submitting_tid(0);
}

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
    /// Whether this thread is on the submit path ([`submission`]).
    static INSIDE: Cell<bool> = const { Cell::new(false) };
    /// Whether this thread holds the submission lock ([`preparing`]): only its
    /// stages are summed and published. Two submitters overlap (a title thread
    /// in `execute` and the relay in `execute_late`), and the one *waiting* for
    /// the lock would otherwise publish "submit: the submission lock" over the
    /// stage the one inside it has been in for seconds.
    static HOLDING: Cell<bool> = const { Cell::new(false) };
    /// When this thread's stage with parts began ([`to`] with a stage that has
    /// parts): the whole-stage figure a part's stall line carries.
    static WHOLE_SINCE: Cell<u64> = const { Cell::new(0) };
    /// Whether the open this thread is in is charged up the chain of parts: set
    /// by [`part`] where the stage it interrupts is its parent ([`Place::part_of`]),
    /// by nothing else. A [`to`] inside the part clears it — what it enters is a
    /// stage, not the part — and a guard's drop puts back what it found, so a
    /// nested part's drop returns the thread to the chain it was in.
    static CHAINING: Cell<bool> = const { Cell::new(false) };
    /// The microseconds this thread spent before it took the submission lock,
    /// by the two stages that run there: [`Place::Sweep`]'s and
    /// [`Place::Lock`]'s. Nothing is summed while the lock is not held (a second
    /// submitter waiting for it publishes nothing, and its time is not the
    /// prepare's), so the wait for the lock — and the sweep ahead of it — would
    /// otherwise be charged to nothing at all: they were the two rows no run
    /// ever printed. The thread that takes the lock keeps what it spent there
    /// and [`preparing`] sums it, once, for that thread only.
    static PRE_LOCK: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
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
        Place::PreludeLists => at!("submit: preludes / lists"),
        Place::PreludeLayouts => at!("submit: preludes / layouts"),
        Place::PreludeCopyback => at!("submit: preludes / copyback"),
        Place::Flush => at!("submit: flushes"),
        Place::Snapshots => at!("submit: snapshots"),
        Place::PiecesSend => at!("submit: pieces_send"),
        Place::TextureSend => at!("submit: texture_send"),
        Place::TextureMips => at!("submit: texture_send / mips"),
        Place::MipsTrim => at!("submit: texture_send / mips / trim"),
        Place::MipsSend => at!("submit: texture_send / mips / send"),
        Place::MipsMake => at!("submit: texture_send / mips / send / make"),
        Place::MipsCopies => at!("submit: texture_send / mips / send / copies"),
        Place::MipsSlots => at!("submit: texture_send / mips / slots"),
        Place::TextureTake => at!("submit: texture_send / take"),
        Place::TextureDrain => at!("submit: texture_send / drain"),
        Place::TextureDue => at!("submit: texture_send / due"),
        Place::TextureFlips => at!("submit: texture_send / flips"),
        Place::TextureLinger => at!("submit: texture_send / linger"),
        Place::BufObjUses => at!("submit: bufobj uses"),
        Place::SmallSend => at!("submit: small_send"),
        Place::SmallTake => at!("submit: small_send / take"),
        Place::SmallCopies => at!("submit: small_send / copies"),
        Place::CopiesGather => at!("submit: small_send / copies / gather"),
        Place::CopiesNote => at!("submit: small_send / copies / note"),
        Place::CopiesPlan => at!("submit: small_send / copies / plan"),
        Place::CopiesEmit => at!("submit: small_send / copies / emit"),
        Place::CopiesOpen => at!("submit: small_send / copies / open"),
        Place::CopiesClose => at!("submit: small_send / copies / close"),
        Place::SmallRetire => at!("submit: small_send / retire"),
        Place::SmallReadback => at!("submit: small_send / readback"),
        Place::SmallHeap => at!("submit: small_send / heap"),
        Place::SmallTiles => at!("submit: small_send / tiles"),
        Place::SmallSignal => at!("submit: small_send / signal"),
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
        Place::Count => return Zone::off(),
    })
}

/// Adds `spent` microseconds to `place`'s frame row ([`SPENT_US`]).
fn add_spent(place: Place, spent: u64) {
    if let Some(slot) = SPENT_US.get(place.id() as usize) {
        slot.fetch_add(spent, Relaxed);
    }
}

/// This thread goes from the stage it is in to `next` (`None`: no stage). The
/// time it spent in the stage it leaves is summed and, while it holds the
/// submission lock, the stage it enters is published as from now
/// ([`stage_now`]).
///
/// A stage that is a part of another ([`CHAINING`]) is charged up the chain at
/// the same instant and by the same amount: its row, its parent's, and every
/// stage above them, from one clock read and one subtraction. That is what
/// makes the chain monotone by construction — `mips / send`'s row, `mips`'s and
/// `texture_send`'s cannot invert by a microsecond, however deeply the parts
/// nest, because each level received the same `spent` value. A `to` inside a
/// part clears the chain for the stage it enters (`super::to`), so the time
/// after it is the entered stage's alone and is not counted twice in the line's
/// total.
fn leave_for(next: Option<Place>) {
    let now = crate::host::now_us();
    if INSIDE.with(|i| i.get())
        && HOLDING.with(|h| h.get())
        && let Some(before) = STAGE.with(|s| s.borrow().as_ref().map(|(place, _)| *place))
    {
        let tid = crate::stall::thread_id();
        // The sums are a `LARP_CARD_TIMES` switch's; the published stage is
        // every build's (the stall line reads it).
        if sums_on() {
            let spent = now.saturating_sub(SINCE.with(|s| s.get()));
            add_spent(before, spent);
            // A part's time is its ancestors' too, up the whole chain, from the
            // one `spent` above: the part's row and every parent's charge end at
            // one clock read, so no level can carry a microsecond the level
            // above it does not.
            if CHAINING.with(|c| c.get()) {
                let mut at = before.part_of();
                while let Some(ancestor) = at {
                    add_spent(ancestor, spent);
                    at = ancestor.part_of();
                }
            }
        }
        match next {
            Some(next) => {
                // The moment before the stage, so a reader that sees the stage
                // sees a time no later than now.
                PUBLISHED[1].store(now, Relaxed);
                // The stage a part belongs to is published with its own start
                // and with every part of it, however deep, so the stall line
                // carries that stage's whole from the first instant of it to
                // the last — the send's, `preludes`' or `small_send`'s.
                if let Some(root) = whole_root(next) {
                    PUBLISHED_WHOLE[1].store(WHOLE_SINCE.with(|s| s.get()), Relaxed);
                    PUBLISHED_WHOLE[0].store(u64::from(root.id()) + 1, Release);
                }
                PUBLISHED[0].store(published_word(tid, next), Release);
            }
            None => PUBLISHED[0].store(NOTHING, Release),
        }
    } else if INSIDE.with(|i| i.get())
        && sums_on()
        && let Some(before) = STAGE.with(|s| s.borrow().as_ref().map(|(place, _)| *place))
    {
        // On the submit path and not yet holding the lock: the sweep, then the
        // wait for it. Kept for the thread that takes the lock ([`preparing`]),
        // which is where these two rows are summed — and only there, so a
        // second submitter's wait is charged to nothing (as its stages are).
        let spent = now.saturating_sub(SINCE.with(|s| s.get()));
        match before {
            Place::Sweep => PRE_LOCK.with(|p| {
                let (_, lock) = p.get();
                p.set((spent, lock));
            }),
            Place::Lock => PRE_LOCK.with(|p| {
                let (sweep, _) = p.get();
                p.set((sweep, spent));
            }),
            _ => {}
        }
    }
    SINCE.with(|s| s.set(now));
}

/// This thread holds the submission lock: from here until [`prepared`] its
/// stages are published ([`stage_now`]) and summed. Called by
/// [`crate::host`]'s `submitting(1, …)`, which is where the lock has just been
/// taken — `submission` is entered before it, so a second submitter waiting for
/// the lock publishes nothing.
///
/// The lock is taken here, so what this thread spent before it — the sweep's
/// and the wait for the lock's — is summed now ([`PRE_LOCK`]), for this thread
/// and no other: one acquisition, one charge.
pub(crate) fn preparing() {
    HOLDING.with(|h| h.set(true));
    // The stage it is already in begins now.
    leave_for(STAGE.with(|s| s.borrow().as_ref().map(|(place, _)| *place)));
    let (sweep, lock) = PRE_LOCK.with(|p| p.replace((0, 0)));
    if sums_on() {
        if sweep > 0 {
            add_spent(Place::Sweep, sweep);
        }
        if lock > 0 {
            add_spent(Place::Lock, lock);
        }
    }
}

/// The submission lock let go ([`preparing`]): nothing more is published, and
/// no time is summed into the stage it was in.
pub(crate) fn prepared() {
    leave_for(None);
    HOLDING.with(|h| h.set(false));
    // A wait kept for a lock this submission did not take is not the next
    // one's (it would be summed with a figure from another instant).
    PRE_LOCK.with(|p| p.set((0, 0)));
}

/// The stage the thread that holds the submission lock is in now, and since when
/// (microseconds, [`crate::host::now_us`]): the stall line's word for where a
/// prepare stands. `None` unless the publisher is the thread
/// [`crate::host`] names as the submitter (`SUBMITTING[3]`), so a stale word
/// from a submission that ended cannot be read as the current one.
pub(crate) fn stage_now() -> Option<(Place, u64)> {
    let word = PUBLISHED[0].load(Acquire);
    let tid = (word >> 32) as u32;
    if word == NOTHING || tid != crate::host::submitting_tid() {
        return None;
    }
    Place::from_id(word as u32).map(|place| (place, PUBLISHED[1].load(Relaxed)))
}

/// The stage a place's chain of parts ends at — `mips / send`'s is the
/// `texture_send` — where that stage has parts ([`parts`]): the stage whose
/// whole a stall anywhere inside it is measured against, and the one a part's
/// stall line names. `None` for a stage with no parts, which loses nothing
/// between them: its own `for` is its whole.
fn whole_root(place: Place) -> Option<Place> {
    let mut root = place;
    while let Some(parent) = root.part_of() {
        root = parent;
    }
    (!parts(root).is_empty()).then_some(root)
}

/// The moment the stage `place` belongs to began (microseconds,
/// [`crate::host::now_us`]): `place` itself where it is a stage with parts, a
/// part of one, or a part of a part (`mips / trim`'s is the send's, `small_send
/// / copies`'s is `small_send`'s). The stall line's whole-stage figure, so a
/// stall inside a part — where the part's own `for` has just restarted — still
/// carries the seconds of the stage. `None` for a stage with no parts, and for
/// one whose root is not what was published last (another stage's whole is not
/// this one's).
pub(crate) fn whole_since(place: Place) -> Option<(Place, u64)> {
    let root = whole_root(place)?;
    if PUBLISHED_WHOLE[0].load(Acquire) != u64::from(root.id()) + 1 {
        return None;
    }
    let since = PUBLISHED_WHOLE[1].load(Relaxed);
    (since != WHOLE_NOTHING).then_some((root, since))
}

/// Tests: a stage's whole published without a clock to drive it, so the
/// clock's 0 (`crate::host::now_us`'s first microsecond) can be tried.
#[cfg(test)]
fn set_published_whole_for_test(place: Place, since: u64) {
    PUBLISHED_WHOLE[1].store(since, Relaxed);
    PUBLISHED_WHOLE[0].store(u64::from(place.id()) + 1, Relaxed);
}

/// A place's zone and the stage it interrupts, until the guard goes.
#[must_use]
pub(crate) struct Opened {
    /// A submission's own zone, held to end it on drop (never read).
    _zone: Option<Zone>,
    outer: Option<(Place, Zone)>,
    /// Whether this opened a submission, whose end leaves no stage published.
    submission: bool,
    /// Whether the thread was charged up a chain of parts when this opened
    /// ([`CHAINING`]), put back when this one ends: a nested part's drop
    /// returns the thread to the chain it was in.
    chaining: bool,
}

/// In `place` until the guard goes.
pub(crate) fn enter(place: Place) -> Opened {
    leave_for(Some(place));
    let outer = STAGE.with(|s| s.replace(Some((place, of(place)))));
    // A stage is not a part: what it spends is its own row's, until `part`
    // says otherwise.
    let chaining = CHAINING.with(|c| c.replace(false));
    Opened { _zone: None, outer, submission: false, chaining }
}

/// In `place`, a part of the stage this thread is in ([`Place::part_of`]),
/// until the guard goes: the stall line names the part while it lasts, and
/// what it spends is summed into its own row and up the chain of stages it
/// belongs to ([`leave_for`]). A `place` whose parent is not the stage this
/// thread is in is entered as [`enter`] enters it — a stray part, its own row
/// and no parent's.
pub(crate) fn part(place: Place) -> Opened {
    let outer = STAGE.with(|s| s.borrow().as_ref().map(|(place, _)| *place));
    let opened = enter(place);
    if place.part_of().is_some() && place.part_of() == outer {
        CHAINING.with(|c| c.set(true));
    }
    opened
}

/// `Host::submit` until the guard goes: its first stage is the lock.
pub(crate) fn submission() -> Opened {
    INSIDE.with(|i| i.set(true));
    WHOLE_SINCE.with(|s| s.set(0));
    // Nothing kept from a submission this thread made before it.
    PRE_LOCK.with(|p| p.set((0, 0)));
    leave_for(Some(Place::Lock));
    let zone = larp_tracy::zone!("submission");
    let chaining = CHAINING.with(|c| c.replace(false));
    let outer = STAGE.with(|s| s.replace(Some((Place::Lock, of(Place::Lock)))));
    Opened { _zone: Some(zone), outer, submission: true, chaining }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if self.submission {
            // Nothing is published from here on: the prepare is over.
            leave_for(None);
            INSIDE.with(|i| i.set(false));
        } else {
            // What this place spent is its own row's and, where it is a part,
            // the chain's above it — from one clock read, in `leave_for`.
            leave_for(self.outer.as_ref().map(|(place, _)| *place));
        }
        // The last stage's zone, then this place's own (the `_zone` field, on
        // a submission), then the stage it interrupted goes on: zones end in
        // the order they began. And the chain this one found, for the stage it
        // returns to.
        drop(STAGE.with(|s| s.take()));
        if let Some((place, zone)) = self.outer.take() {
            STAGE.with(|s| *s.borrow_mut() = Some((place, zone)));
        }
        CHAINING.with(|c| c.set(self.chaining));
    }
}

/// The next stage of a submission (or the next part of a place). A part must
/// end (its guard dropped) before the next `to`: called inside a live part, the
/// part's row stops here — and so does the chain's charge, for the part's time
/// up to the `to` — and what comes after it is the entered stage's alone.
pub(crate) fn to(place: Place) {
    if whole_root(place) == Some(place) {
        // Before `leave_for` publishes it, so a reader that sees the stage sees
        // a whole that began no later than the stage's: the figure a stall
        // inside any of its parts carries.
        WHOLE_SINCE.with(|s| s.set(crate::host::now_us()));
    }
    leave_for(Some(place));
    // What it enters is a stage, not the part the thread was in: the chain
    // stops here, so the stage's own time is not charged to the part's parents
    // as well (the line's total adds both).
    CHAINING.with(|c| c.set(false));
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

/// The least a stage has to cost a frame to be worth a name in [`text`].
const SHOWN_MS: f64 = 0.005;

/// The stages [`text`] names and counts, with their milliseconds a frame: the
/// one list both the names and the total are made from, so the total cannot
/// come out as a sum of other stages than those printed. A part of a named
/// stage is named too, at 0.00 ms where it cost nothing: the six parts of a
/// slow `texture_send`, the three of `mips` and of `preludes`, and the seven of
/// `small_send`, are the split a reader came for.
fn shown(spent: &[u64; STAGES], frames: f64) -> impl Iterator<Item = (Place, f64)> + use<'_> {
    let over = move |ms: f64| ms >= SHOWN_MS;
    Place::ALL
        .iter()
        .zip(spent)
        .map(move |(place, us)| (*place, *us as f64 / 1e3 / frames))
        .filter(move |(place, ms)| {
            over(*ms)
                || place
                    .part_of()
                    .is_some_and(|parent| over(spent[parent.id() as usize] as f64 / 1e3 / frames))
        })
}

/// The line [`line`] prints, or nothing when no stage was worth a name. Pure, so
/// the figures can be read without a run.
pub(crate) fn text(frames: f64, frame: u64, spent: &[u64; STAGES]) -> String {
    let stages: Vec<(Place, f64)> = shown(spent, frames).collect();
    if stages.is_empty() {
        return String::new();
    }
    let mut named: Vec<String> = Vec::with_capacity(stages.len() + 3);
    // A stage that has parts names its glue beside itself: its own row less its
    // parts' (each of them printed, at 0.00 where it cost nothing), so no
    // second of a slow stage is left unattributed — the send's, `mips`',
    // `preludes`' and `small_send`'. A stage printed only because its own parent
    // was named has no row worth a glue figure of its own.
    for (place, ms) in &stages {
        named.push(format!("{} {ms:.2} ms", place.name()));
        let its = parts(*place);
        if its.is_empty() || *ms < SHOWN_MS {
            continue;
        }
        let whole = spent[place.id() as usize];
        let theirs: u64 = its.iter().map(|part| spent[part.id() as usize]).sum();
        let glue = whole.saturating_sub(theirs) as f64 / 1e3 / frames;
        named.push(format!("{} / other {glue:.2} ms", place.name()));
    }
    // The total is of the stages named that are no part of another: a part's
    // time is its parent's too, and adding both would count it twice. A part
    // whose parent shows less than it (a stray part, charged while its parent
    // was no stage) is not its parent's, and counts on its own.
    let all: f64 = stages
        .iter()
        .filter(|(place, _)| match place.part_of() {
            Some(parent) => spent[parent.id() as usize] < spent[place.id() as usize],
            None => true,
        })
        .map(|(_, ms)| ms)
        .sum();
    format!(
        "the submitting thread's stages of a submission (LARP_CARD_TIMES), per frame over {frames:.0} frames, \
         to frame {frame}: {}; {all:.2} ms in all of them",
        named.join(", ")
    )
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

    /// What the line names: a stage at or over the floor ([`SHOWN_MS`]) is in it,
    /// one under it is not — the total is the sum of the stages named, so a
    /// stage the line leaves out cannot be in its total either.
    #[test]
    fn only_stages_at_or_over_the_floor_are_named_and_counted() {
        // Over 2000 frames: 0.005 ms a frame is exactly 10_000 us, and a stage
        // under the floor is 9_999.
        let frames = 2000.0;
        let mut spent = [0u64; STAGES];
        spent[Place::PiecesSend.id() as usize] = 10_000;
        spent[Place::SmallSend.id() as usize] = 9_999;
        let named: Vec<Place> = shown(&spent, frames).map(|(place, _)| place).collect();
        assert_eq!(named, vec![Place::PiecesSend], "the floor counts, a stage under it does not");
        let text = text(frames, 1, &spent);
        assert!(text.contains("submit: pieces_send 0.01 ms"), "0.005 ms a frame, shown to 2 places: {text}");
        assert!(!text.contains("submit: small_send"), "{text}");
        assert!(text.contains("0.01 ms in all of them"), "the total is the named stages': {text}");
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

    /// `small_send / copies` is a stage with parts of its own: the runs
    /// planned, the copies recorded, the list claimed, and the list closed and
    /// executed. It held 6.92 ms of a 9.91 ms prepare at 12,635 draws and named
    /// none of it, so every part is a row under its whole path and the stage's
    /// glue (`/ other`) is what is left between them.
    #[test]
    fn a_part_of_copies_is_named_with_its_whole_path() {
        assert_eq!(Place::CopiesGather.name(), "submit: small_send / copies / gather");
        assert_eq!(Place::CopiesNote.name(), "submit: small_send / copies / note");
        assert_eq!(Place::CopiesPlan.name(), "submit: small_send / copies / plan");
        assert_eq!(Place::CopiesEmit.name(), "submit: small_send / copies / emit");
        assert_eq!(Place::CopiesOpen.name(), "submit: small_send / copies / open");
        assert_eq!(Place::CopiesClose.name(), "submit: small_send / copies / close");
        for part in COPIES_PARTS {
            assert_eq!(part.part_of(), Some(Place::SmallCopies), "{part:?} splits copies");
            assert!(parts(Place::SmallCopies).contains(&part), "{part:?} is not in copies' glue list");
        }
        assert_eq!(COPIES_PARTS.len(), 6, "gather, note, plan, emit, open, close");
        assert_eq!(Place::SmallCopies.part_of(), Some(Place::SmallSend), "copies is small_send's");
        // And up the chain: a part of the copies is the send's whole too.
        assert_eq!(whole_root(Place::CopiesEmit), Some(Place::SmallSend));
    }

    /// The two parts the 1,050 ms glue of `small_send / copies` is split
    /// into: the `copies` vec gathered in `small_and_heap_send` and the
    /// pending destinations noted in `copy_send_refs` (`/ gather` and
    /// `/ note`). Their rows sit under `copies` and come out of its glue,
    /// so a window reading `copies / other` at 1,050 ms says neither.
    #[test]
    fn the_copies_glue_is_split_into_gather_and_note() {
        let frames = 1000.0;
        let mut spent = [0u64; STAGES];
        spent[Place::SmallSend.id() as usize] = 7_000_000;
        spent[Place::SmallCopies.id() as usize] = 7_000_000;
        spent[Place::CopiesGather.id() as usize] = 1_000_000; // 1.00 ms a frame
        spent[Place::CopiesNote.id() as usize] = 2_000_000; // 2.00
        let text = text(frames, 7, &spent);
        assert!(text.contains("submit: small_send / copies / gather 1.00 ms"), "{text}");
        assert!(text.contains("submit: small_send / copies / note 2.00 ms"), "{text}");
        assert!(text.contains("submit: small_send / copies / other 4.00 ms"), "the glue is what neither part covers: {text}");
        assert_eq!(whole_root(Place::CopiesGather), Some(Place::SmallSend), "gather is copies' and the send's");
        assert_eq!(whole_root(Place::CopiesNote), Some(Place::SmallSend), "note is copies' and the send's");
    }

    /// The inside of `copies` is counted once, through the stage: its parts'
    /// rows add up beside it, `/ other` is the glue between them, and the total
    /// in the line is the stage's alone.
    #[test]
    fn stage_text_counts_every_part_of_copies_and_names_the_glue_once() {
        // Over 1000 frames a microsecond is a thousandth of a millisecond.
        let frames = 1000.0;
        let mut spent = [0u64; STAGES];
        spent[Place::SmallSend.id() as usize] = 8_000_000; // through its stage: 8.00 ms a frame
        spent[Place::SmallCopies.id() as usize] = 7_000_000; // 7.00
        spent[Place::CopiesEmit.id() as usize] = 6_000_000; // 6.00, the driver's calls
        spent[Place::CopiesPlan.id() as usize] = 400_000; // 0.40
        spent[Place::CopiesOpen.id() as usize] = 300_000; // 0.30
        spent[Place::CopiesClose.id() as usize] = 100_000; // 0.10
        let text = text(frames, 7, &spent);
        assert!(text.contains("submit: small_send / copies / emit 6.00 ms"), "{text}");
        assert!(text.contains("submit: small_send / copies / plan 0.40 ms"), "{text}");
        assert!(text.contains("submit: small_send / copies / open 0.30 ms"), "{text}");
        assert!(text.contains("submit: small_send / copies / close 0.10 ms"), "{text}");
        assert!(text.contains("submit: small_send / copies / other 0.20 ms"), "the glue: {text}");
        assert!(text.contains("8.00 ms in all of them"), "the parts are counted once: {text}");
    }

    /// The sweep and the wait for the submission lock are summed when the lock
    /// is taken, by the thread that takes it, and by no other: they run before
    /// it is held, where nothing is summed, so a run printed neither row. One
    /// acquisition, one charge — a second submitter waiting for the lock adds
    /// nothing (`the_stage_sums_count_the_lock_holder_only`).
    #[test]
    fn the_time_before_the_lock_is_summed_when_it_is_taken() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(true));
        let sub = submission();
        to(Place::Sweep);
        std::thread::sleep(std::time::Duration::from_millis(2));
        to(Place::Lock);
        std::thread::sleep(std::time::Duration::from_millis(3));
        to(Place::Plan);
        // Nothing is summed before the lock: the wait is kept, not charged.
        assert_eq!(take_spent(), [0; STAGES], "no stage is charged before the lock is held");
        preparing();
        let spent = take_spent();
        assert!(spent[Place::Sweep.id() as usize] >= 1_000, "the sweep is a row now: {spent:?}");
        assert!(spent[Place::Lock.id() as usize] >= 2_000, "the wait for the lock is a row now: {spent:?}");
        // Nothing else: the sweep's and the wait's figures are the two rows,
        // and the moment between `to(Plan)` and the lock is `Plan`'s own.
        for place in Place::ALL {
            if !matches!(place, Place::Sweep | Place::Lock | Place::Plan) {
                assert_eq!(spent[place.id() as usize], 0, "{place:?} was charged: {spent:?}");
            }
        }
        assert!(spent[Place::Plan.id() as usize] < 1_000, "the wait is not charged to Plan: {spent:?}");
        prepared();
        drop(sub);
    }

    /// What one submission's lock wait kept is not the next one's: a thread
    /// that passed the lock stage and never took the lock leaves nothing behind
    /// for the submission after it to be charged with.
    #[test]
    fn a_wait_that_did_not_take_the_lock_is_not_the_next_submissions() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(true));
        // A submitter that waits and walks away without the lock: `to(Plan)` is
        // where a wait for the lock would have been kept, and nothing is
        // flushed because `preparing()` is never reached.
        {
            let sub = submission();
            to(Place::Sweep);
            to(Place::Lock);
            std::thread::sleep(std::time::Duration::from_millis(2));
            to(Place::Plan);
            drop(sub);
        }
        let _ = take_spent();
        // The next submission takes the lock without waiting for it.
        let sub = submission();
        to(Place::Sweep);
        to(Place::Lock);
        to(Place::Plan);
        preparing();
        let spent = take_spent();
        assert!(spent[Place::Lock.id() as usize] < 2_000, "the last wait is not kept: {spent:?}");
        prepared();
        drop(sub);
    }

    /// The module's globals, clean for one test and clean again after it —
    /// panics included — so no test's array depends on the order the harness ran
    /// them in. One test at a time on them.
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
            // After the test's own guards have gone (it is taken first, so it
            // drops last): a submission's `Opened` may still add its last few
            // microseconds on the way out.
            reset_for_test();
        }
    }

    /// The wiring of item 1: only the thread that holds the submission lock
    /// publishes a stage, and only while `crate::host` names it as the submitter.
    /// A second submitter waiting for the lock — `execute_late`'s, when a title
    /// thread already has it — is on the submit path and passes through stages,
    /// and none of them may be read as the prepare's.
    #[test]
    fn only_the_thread_holding_the_submission_lock_publishes_a_stage() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        let sub = submission();
        to(Place::Sweep);
        assert_eq!(stage_now(), None, "a submitter waiting for the lock publishes nothing");
        preparing();
        to(Place::PiecesSend);
        assert_eq!(stage_now().map(|(place, _)| place), Some(Place::PiecesSend));
        // The word carries the publisher's thread: a stage that thread did not
        // publish is not the submitter's, whatever the slot holds.
        crate::host::set_submitting_tid(me.wrapping_add(1));
        assert_eq!(stage_now(), None, "another thread's stage is not the submitter's");
        crate::host::set_submitting_tid(me);
        assert_eq!(stage_now().map(|(place, _)| place), Some(Place::PiecesSend));
        // Let go: nothing is published, and a stale word is not read later.
        prepared();
        assert_eq!(stage_now(), None);
        to(Place::PiecesSend);
        assert_eq!(stage_now(), None, "off the lock, stages are not published at all");
        drop(sub);
    }

    /// The sums are the lock holder's: a submitter waiting for the lock adds
    /// nothing while it waits, and the holder's time is charged to the stage it
    /// was *in* when it left it — plus the two rows of the window before the
    /// lock was taken (the sweep and the wait for it, [`the_time_before_the_lock_is_summed_when_it_is_taken`]),
    /// which are the holder's own and nobody else's.
    #[test]
    fn the_stage_sums_count_the_lock_holder_only() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(true));
        let sub = submission();
        // Waiting for the lock: stages go by, and none of them is the prepare's.
        to(Place::Sweep);
        std::thread::sleep(std::time::Duration::from_millis(2));
        to(Place::Plan);
        to(Place::PiecesSend);
        assert_eq!(take_spent(), [0; STAGES], "a submitter waiting for the lock sums nothing");
        // The lock taken there: the time it spends in `PiecesSend` is that
        // stage's, charged when it moves on — and the wait it took the lock
        // after is the sweep's row, charged once, here.
        preparing();
        std::thread::sleep(std::time::Duration::from_millis(3));
        to(Place::CardBefore);
        let spent = take_spent();
        let slot = Place::PiecesSend.id() as usize;
        let mut expected = [0u64; STAGES];
        expected[slot] = spent[slot];
        expected[Place::Sweep.id() as usize] = spent[Place::Sweep.id() as usize];
        expected[Place::Lock.id() as usize] = spent[Place::Lock.id() as usize];
        assert_eq!(spent, expected, "the stage left, and the lock window's two rows: {spent:?}");
        assert!(spent[slot] >= 2_000, "PiecesSend carries its 3 ms: {spent:?}");
        assert!(spent[Place::Sweep.id() as usize] >= 1_000, "the 2 ms before the lock is a row: {spent:?}");
        prepared();
        drop(sub);
    }

    /// The six parts of `texture_send` are named with their parent, so the
    /// stall line can say which part a stall landed in and knows the parent it
    /// belongs to (whose row its time is in too). The gathers are parts as well
    /// as the work: `take` is the queue's lock, `due` the held slots' lock,
    /// `linger` the linger list and title memory.
    #[test]
    fn a_part_of_texture_send_is_named_with_its_parent() {
        assert_eq!(Place::TextureMips.name(), "submit: texture_send / mips");
        assert_eq!(Place::TextureTake.name(), "submit: texture_send / take");
        assert_eq!(Place::TextureDrain.name(), "submit: texture_send / drain");
        assert_eq!(Place::TextureDue.name(), "submit: texture_send / due");
        assert_eq!(Place::TextureFlips.name(), "submit: texture_send / flips");
        assert_eq!(Place::TextureLinger.name(), "submit: texture_send / linger");
        for part in SEND_PARTS {
            assert_eq!(part.part_of(), Some(Place::TextureSend), "{part:?}");
        }
        assert_eq!(SEND_PARTS.len(), 6, "the gathers are parts too");
        assert_eq!(Place::TextureSend.part_of(), None, "the send is no part of another stage");
        assert_eq!(Place::PiecesSend.part_of(), None, "a top-level stage has no parent");
    }

    /// The six new parts, each a part of the stage it splits (`mips` into trim,
    /// send and slots; `preludes` into lists, layouts and copyback), named with
    /// the whole path so a stall line says which step of which stage.
    #[test]
    fn a_part_of_a_part_is_named_with_its_whole_path() {
        assert_eq!(Place::MipsTrim.name(), "submit: texture_send / mips / trim");
        assert_eq!(Place::MipsSend.name(), "submit: texture_send / mips / send");
        assert_eq!(Place::MipsMake.name(), "submit: texture_send / mips / send / make");
        assert_eq!(Place::MipsCopies.name(), "submit: texture_send / mips / send / copies");
        assert_eq!(Place::MipsSlots.name(), "submit: texture_send / mips / slots");
        assert_eq!(Place::PreludeLists.name(), "submit: preludes / lists");
        assert_eq!(Place::PreludeLayouts.name(), "submit: preludes / layouts");
        assert_eq!(Place::PreludeCopyback.name(), "submit: preludes / copyback");
        for part in MIPS_PARTS {
            assert_eq!(part.part_of(), Some(Place::TextureMips), "{part:?} splits mips");
        }
        for part in MIPS_SEND_PARTS {
            assert_eq!(part.part_of(), Some(Place::MipsSend), "{part:?} splits mips / send");
            assert_eq!(whole_root(part), Some(Place::TextureSend), "{part:?} is the send's whole's");
        }
        for part in PRELUDE_PARTS {
            assert_eq!(part.part_of(), Some(Place::Preludes), "{part:?} splits preludes");
        }
        assert_eq!(MIPS_PARTS.len(), 3, "trim, send, slots");
        assert_eq!(MIPS_SEND_PARTS.len(), 2, "make, copies");
        assert_eq!(PRELUDE_PARTS.len(), 3, "lists, layouts, copyback");
        assert_eq!(
            Place::TextureMips.part_of(),
            Some(Place::TextureSend),
            "mips is still one of the send's own parts"
        );
        assert_eq!(Place::Preludes.part_of(), None, "preludes is no part of a stage, so its parts end there");
    }

    /// `small_send` split into the work it is made of: what waits gathered
    /// (`/ take`), the copy queue's list (`/ copies`), the buffers let go behind
    /// it (`/ retire`), the readback objects' own list (`/ readback`), the fed
    /// heap's copies where copy batching is off (`/ heap`), the tile mappings
    /// (`/ tiles`) and the copy queue's fence (`/ signal`). The stage held
    /// 905.6 ms of a 1092.0 ms prepare at the car entry and named none of it.
    #[test]
    fn a_part_of_small_send_is_named_with_its_whole_path() {
        assert_eq!(Place::SmallTake.name(), "submit: small_send / take");
        assert_eq!(Place::SmallCopies.name(), "submit: small_send / copies");
        assert_eq!(Place::SmallRetire.name(), "submit: small_send / retire");
        assert_eq!(Place::SmallReadback.name(), "submit: small_send / readback");
        assert_eq!(Place::SmallHeap.name(), "submit: small_send / heap");
        assert_eq!(Place::SmallTiles.name(), "submit: small_send / tiles");
        assert_eq!(Place::SmallSignal.name(), "submit: small_send / signal");
        for part in SMALL_PARTS {
            assert_eq!(part.part_of(), Some(Place::SmallSend), "{part:?} splits small_send");
        }
        assert_eq!(SMALL_PARTS.len(), 7, "take, copies, retire, readback, heap, tiles, signal");
        assert_eq!(Place::SmallSend.part_of(), None, "the stage is no part of another");
        assert_eq!(parts(Place::SmallSend).len(), 7, "the stage's glue list is its seven");
    }

    /// The stall line's whole figure is named with the stage's own word — its
    /// row's name without the `submit: ` the rows are prefixed with — so the
    /// figure a reader matches against the prepare's is named as the stage has
    /// always been named in a run. Only a stage with parts is ever asked
    /// ([`whole_root`] answers one).
    #[test]
    fn a_stages_whole_is_named_with_the_stages_own_word() {
        for place in Place::ALL {
            if place.part_of().is_none() && !parts(place).is_empty() {
                let word = place.name().strip_prefix("submit: ").expect("a stage's row is prefixed with it");
                assert_eq!(place.short_name(), word, "{place:?} is not named with its own word");
            }
        }
        assert_eq!(Place::TextureSend.short_name(), "texture_send");
        assert_eq!(Place::Preludes.short_name(), "preludes");
        assert_eq!(Place::SmallSend.short_name(), "small_send");
        assert_eq!(Place::PiecesSend.part_of(), None, "a stage with parts is what is asked");
        assert!(parts(Place::PiecesSend).is_empty(), "and this one has none, so nothing asks it");
    }

    /// The buffer objects' open-uses loop is a stage of its own, not the
    /// send's: `Host::submit` opens it after `texture_send` and before
    /// `small_send`, so the send's row is its own work and `/ other` its glue,
    /// while each list's open uses taken and each object's upload once a
    /// submission have a row of their own. No part of any stage: nothing
    /// charges the loop's time to the send's row.
    #[test]
    fn the_buffer_objects_loop_is_a_stage_of_its_own_and_not_the_sends() {
        assert_eq!(Place::BufObjUses.name(), "submit: bufobj uses");
        assert_eq!(Place::BufObjUses.part_of(), None, "no stage owns the loop's time");
        assert!(parts(Place::BufObjUses).is_empty(), "a stage with no parts names no glue");
        assert!(!SEND_PARTS.contains(&Place::BufObjUses), "the send does not claim it");
        assert_eq!(whole_root(Place::BufObjUses), None, "it carries no stage's whole");
        // In the stage line: the send's glue is its own work less its six
        // parts, and the loop is a row beside it, counted once in the total.
        let frames = 1000.0;
        let mut spent = [0u64; STAGES];
        spent[Place::TextureSend.id() as usize] = 350_000; // 0.35 ms a frame
        spent[Place::TextureMips.id() as usize] = 90_000; // 0.09
        spent[Place::TextureTake.id() as usize] = 20_000; // 0.02
        spent[Place::TextureDrain.id() as usize] = 80_000; // 0.08
        spent[Place::TextureDue.id() as usize] = 20_000; // 0.02
        spent[Place::TextureFlips.id() as usize] = 10_000; // 0.01
        spent[Place::TextureLinger.id() as usize] = 10_000; // 0.01
        spent[Place::BufObjUses.id() as usize] = 500_000; // 0.50, its own
        let text = text(frames, 7, &spent);
        assert!(text.contains("submit: texture_send 0.35 ms"), "{text}");
        assert!(text.contains("submit: texture_send / other 0.12 ms"), "the send's glue is its own: {text}");
        assert!(text.contains("submit: bufobj uses 0.50 ms"), "the loop is a row of its own: {text}");
        assert!(text.contains("0.85 ms in all of them"), "the loop counts once beside the send: {text}");
    }

    /// Every part of a stage is in the list that stage's glue is computed from
    /// ([`parts`]), and every entry of a list is that stage's part: a part named
    /// in a row but missing from its parent's list would stay in `/ other` and
    /// be read as glue, and one listed but no part of it would be subtracted
    /// from a stage that never contained it.
    #[test]
    fn every_part_of_a_stage_is_in_that_stages_glue_list() {
        for place in Place::ALL {
            if let Some(parent) = place.part_of() {
                assert!(parts(parent).contains(&place), "{place:?} splits {parent:?} but is not in its list");
            }
            for part in parts(place) {
                assert_eq!(part.part_of(), Some(place), "{place:?} lists {part:?}, which is no part of it");
            }
        }
        assert_eq!(parts(Place::TextureSend).len(), 6, "the send's list is its six parts");
        for part in SEND_PARTS {
            assert!(parts(Place::TextureSend).contains(&part), "{part:?} is one of the send's");
        }
        assert_eq!(parts(Place::TextureMips).len(), 3, "mips' list is its three");
        assert_eq!(parts(Place::MipsSend).len(), 2, "send's list is its two");
        for part in MIPS_SEND_PARTS {
            assert!(parts(Place::MipsSend).contains(&part), "{part:?} is one of mips / send's");
        }
        assert_eq!(parts(Place::Preludes).len(), 3, "preludes' list is its three");
        assert_eq!(parts(Place::SmallSend).len(), 7, "small_send's list is its seven");
        for part in SMALL_PARTS {
            assert!(parts(Place::SmallSend).contains(&part), "{part:?} is one of small_send's");
        }
        assert!(parts(Place::PiecesSend).is_empty(), "a stage with no parts names no glue");
    }

    /// The crown decision: `part()` publishes the part — so `stage_now` names
    /// it while it runs — and publishes the stage the part belongs to
    /// (`whole_since`), then both go back to the parent on the drop. A `part()`
    /// that published the parent would leave a stall line saying `texture_send`
    /// while the drain ate the seconds.
    #[test]
    fn part_publishes_the_part_it_opens_and_the_stage_it_belongs_to() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        // Publication is every build's: the sums are off here on purpose.
        set_sums_for_test(Some(false));
        let sub = submission();
        preparing();
        to(Place::TextureSend);
        {
            let _part = part(Place::TextureTake);
            assert_eq!(stage_now().map(|(place, _)| place), Some(Place::TextureTake), "the part is published");
            assert_eq!(
                whole_since(Place::TextureTake).map(|(place, _)| place),
                Some(Place::TextureSend),
                "the stage it belongs to is published with it"
            );
        }
        assert_eq!(stage_now().map(|(place, _)| place), Some(Place::TextureSend), "back to the parent");
        assert!(whole_since(Place::TextureSend).is_some(), "the parent still carries the whole");
        prepared();
        drop(sub);
    }

    /// Every one of the send's parts is published under its own name: the six
    /// are opened by hand at six work sites in `host.rs`, and one that publishes
    /// the parent (or a neighbour) would hide exactly the seconds it exists for.
    #[test]
    fn every_part_of_the_send_is_published_with_its_own_name() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(false));
        let sub = submission();
        preparing();
        to(Place::TextureSend);
        for &one in &SEND_PARTS {
            {
                let _part = part(one);
                assert_eq!(stage_now().map(|(place, _)| place), Some(one), "{one:?} is not what was published");
            }
            assert_eq!(stage_now().map(|(place, _)| place), Some(Place::TextureSend), "{one:?} left a stage behind");
        }
        prepared();
        drop(sub);
    }

    /// The whole's moment is published with a sentinel that is not the clock's
    /// 0: `now_us` is 0 for the first microsecond of the process, so a test
    /// that is first to touch the clock (a filtered or serial run) would
    /// otherwise read a real stage's whole as unpublished.
    #[test]
    fn a_whole_that_began_at_microsecond_zero_is_still_published() {
        let _clean = Clean::take();
        set_published_whole_for_test(Place::TextureSend, 0);
        assert_eq!(whole_since(Place::TextureSend), Some((Place::TextureSend, 0)), "0 is a moment, not the sentinel");
        assert_eq!(whole_since(Place::TextureMips), Some((Place::TextureSend, 0)), "a part reads the same moment");
        assert_eq!(whole_since(Place::PiecesSend), None, "another stage reads no whole");
    }

    /// The parent lookup walks the chain of parts to the stage a stall line
    /// carries the whole of: a part of a part reads its stage's whole
    /// (`mips / send` reads `texture_send`'s), and no stage reads another's —
    /// `preludes`' parts read `preludes`', not the send's, and a stage with no
    /// parts reads nothing (nothing of it is lost between parts).
    #[test]
    fn the_whole_of_a_stage_with_parts_is_read_from_any_depth_and_no_other() {
        let _clean = Clean::take();
        set_published_whole_for_test(Place::TextureSend, 0);
        for place in [Place::TextureSend, Place::TextureMips, Place::MipsTrim, Place::MipsSlots] {
            assert_eq!(whole_since(place), Some((Place::TextureSend, 0)), "{place:?} is the send's, from any depth");
        }
        set_published_whole_for_test(Place::Preludes, 5);
        assert_eq!(whole_since(Place::Preludes), Some((Place::Preludes, 5)), "preludes is its own whole");
        assert_eq!(whole_since(Place::PreludeLists), Some((Place::Preludes, 5)), "{:?}", Place::PreludeLists);
        assert_eq!(
            whole_since(Place::MipsSend),
            None,
            "the send's whole is not read as preludes' successor's: the published stage is not this one's root"
        );
        set_published_whole_for_test(Place::SmallSend, 7);
        assert_eq!(whole_since(Place::SmallCopies), Some((Place::SmallSend, 7)), "small_send's parts read its whole");
        for place in [Place::PiecesSend, Place::CardBefore, Place::PreludeCopyback] {
            assert_eq!(whole_since(place), None, "{place:?} belongs to no stage with parts");
        }
    }

    /// A part opened inside `texture_send` is charged to its own row and to the
    /// send's: the send's time is what a stall line for the whole send says, and
    /// the part's is what the finer line says. The parent therefore never shows
    /// less than the part.
    #[test]
    fn a_part_is_its_own_row_and_part_of_its_parent() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(true));
        let sub = submission();
        preparing();
        to(Place::TextureSend);
        {
            let _part = part(Place::TextureDrain);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        to(Place::CardBefore);
        let spent = take_spent();
        let part = Place::TextureDrain.id() as usize;
        let parent = Place::TextureSend.id() as usize;
        assert!(spent[part] >= 2_000, "the part is its own row: {spent:?}");
        assert!(spent[parent] >= spent[part], "the part's time is the parent's too: {spent:?}");
        prepared();
        drop(sub);
    }

    /// A part of a part is charged up the whole chain: `mips / send` is its own
    /// row, `mips`'s time and `texture_send`'s too — and the stall line carries
    /// the send's whole from that depth, because the part's own `for` has just
    /// restarted. The chain is asserted at both ends: each parent is at least
    /// the part under it (the sibling lane's one-microsecond inversion sat in
    /// the gap a floor-only assertion leaves) and at most it plus the glue the
    /// parent was measured spending above the part, so a charge added twice to a
    /// parent is caught as well.
    #[test]
    fn a_part_of_a_part_is_charged_up_the_whole_chain() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(true));
        let sub = submission();
        preparing();
        to(Place::TextureSend);
        {
            let _mips = part(Place::TextureMips);
            {
                let _send = part(Place::MipsSend);
                assert_eq!(
                    stage_now().map(|(place, _)| place),
                    Some(Place::MipsSend),
                    "the part of a part is what is published"
                );
                assert_eq!(
                    whole_since(Place::MipsSend).map(|(place, _)| place),
                    Some(Place::TextureSend),
                    "the send it belongs to is published with it"
                );
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
            assert_eq!(
                stage_now().map(|(place, _)| place),
                Some(Place::TextureMips),
                "back to the stage it splits"
            );
        }
        assert_eq!(stage_now().map(|(place, _)| place), Some(Place::TextureSend), "back to the send");
        // The glue `mips` and then the send spent above their parts, measured:
        // from just after `mips` is left to the `to` that ends the send.
        let glue = std::time::Instant::now();
        to(Place::CardBefore);
        let glue_us = glue.elapsed().as_micros() as u64;
        let spent = take_spent();
        let leaf = spent[Place::MipsSend.id() as usize];
        let mips = spent[Place::TextureMips.id() as usize];
        let send = spent[Place::TextureSend.id() as usize];
        assert!(leaf >= 2_000, "the part of a part is a row of its own: {spent:?}");
        assert!(mips >= leaf, "its time is the stage that splits: {spent:?}");
        assert!(send >= mips, "and the whole send's: {spent:?}");
        assert!(
            send - mips <= glue_us + 50,
            "the send carries `mips` once and its own glue, no more: {} us",
            send - mips
        );
        assert!(glue_us < 50_000, "and the glue measured under it is the glue, not another part: {glue_us} us");
        assert_eq!(spent[Place::MipsTrim.id() as usize], 0, "a part never opened has no row: {spent:?}");
        prepared();
        drop(sub);
    }

    /// Every one of `small_send`'s parts is published under its own name and
    /// with its stage's whole: the seven are opened by hand at eight work sites
    /// in `host.rs` and one that publishes the parent, or another stage's whole,
    /// would hide exactly the seconds it exists for.
    #[test]
    fn every_part_of_small_send_is_published_with_its_own_name() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(false));
        let sub = submission();
        preparing();
        to(Place::SmallSend);
        for &one in &SMALL_PARTS {
            {
                let _part = part(one);
                assert_eq!(stage_now().map(|(place, _)| place), Some(one), "{one:?} is not what was published");
                assert_eq!(
                    whole_since(one).map(|(place, _)| place),
                    Some(Place::SmallSend),
                    "{one:?} does not carry the stage's whole"
                );
            }
            assert_eq!(stage_now().map(|(place, _)| place), Some(Place::SmallSend), "{one:?} left a stage behind");
        }
        prepared();
        drop(sub);
    }

    /// A part of `small_send` is its own row and the stage's, and the stage's row
    /// is the part's plus the glue the stage spent above it — bounded at both
    /// ends. The floor alone is what the sibling lane asserted and a
    /// one-microsecond inversion got through it; the ceiling catches the other
    /// error, a part charged to its stage twice.
    #[test]
    fn a_part_of_small_send_is_charged_up_its_stage_with_a_bound_at_both_ends() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(true));
        let sub = submission();
        preparing();
        to(Place::SmallSend);
        {
            let _part = part(Place::SmallCopies);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        // The glue the stage spends above its part: from just after the part is
        // left to the `to` that ends the stage.
        let glue = std::time::Instant::now();
        to(Place::CardBefore);
        let glue_us = glue.elapsed().as_micros() as u64;
        let spent = take_spent();
        let part_us = spent[Place::SmallCopies.id() as usize];
        let stage_us = spent[Place::SmallSend.id() as usize];
        assert!(part_us >= 2_000, "the part is a row of its own: {spent:?}");
        assert!(stage_us >= part_us, "the stage is never under its part, by any microsecond: {spent:?}");
        assert!(
            stage_us - part_us <= glue_us + 50,
            "the stage carries its part once and its glue, no more: {} us",
            stage_us - part_us
        );
        assert!(glue_us < 50_000, "and the glue measured under it is the glue, not the part: {glue_us} us");
        assert_eq!(spent[Place::SmallHeap.id() as usize], 0, "a part never opened has no row: {spent:?}");
        prepared();
        drop(sub);
    }

    /// A part of `small_send` opened under another stage is a stray part: its
    /// own row, and `small_send`'s left at zero — no second is added to a stage
    /// that was not running.
    #[test]
    fn a_stray_part_of_small_send_charges_only_itself() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(true));
        let sub = submission();
        preparing();
        to(Place::PiecesSend);
        {
            let _part = part(Place::SmallCopies);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        to(Place::CardBefore);
        let spent = take_spent();
        assert!(spent[Place::SmallCopies.id() as usize] >= 1_000, "the stray part keeps its row: {spent:?}");
        assert_eq!(spent[Place::SmallSend.id() as usize], 0, "no small_send was the stage: {spent:?}");
        assert!(spent[Place::PiecesSend.id() as usize] < 1_000, "the part's time is not the interrupted stage's: {spent:?}");
        prepared();
        drop(sub);
    }

    /// The stage line carries `small_send`'s seven parts beside it, each at its
    /// own figure (0.00 where it cost nothing) and the glue it spent above them
    /// as `/ other`; the total is the stage's alone, so the parts are counted
    /// once, through it.
    #[test]
    fn stage_text_counts_every_part_of_small_send_and_names_the_glue_once() {
        // Over 1000 frames a microsecond is a thousandth of a millisecond, so
        // 10_000 us is 0.01 ms a frame.
        let frames = 1000.0;
        let mut spent = [0u64; STAGES];
        spent[Place::SmallSend.id() as usize] = 300_000; // 0.30 ms a frame
        spent[Place::SmallCopies.id() as usize] = 150_000; // 0.15
        spent[Place::SmallReadback.id() as usize] = 50_000; // 0.05
        spent[Place::SmallTake.id() as usize] = 30_000; // 0.03
        spent[Place::SmallSignal.id() as usize] = 20_000; // 0.02
        spent[Place::SmallRetire.id() as usize] = 10_000; // 0.01
        let text = text(frames, 7, &spent);
        assert!(text.contains("submit: small_send 0.30 ms"), "{text}");
        assert!(text.contains("submit: small_send / copies 0.15 ms"), "{text}");
        assert!(text.contains("submit: small_send / readback 0.05 ms"), "{text}");
        assert!(text.contains("submit: small_send / take 0.03 ms"), "{text}");
        assert!(text.contains("submit: small_send / signal 0.02 ms"), "{text}");
        assert!(text.contains("submit: small_send / retire 0.01 ms"), "{text}");
        assert!(text.contains("submit: small_send / heap 0.00 ms"), "a part that cost nothing is named: {text}");
        assert!(text.contains("submit: small_send / tiles 0.00 ms"), "the tile mappings are named too: {text}");
        assert!(text.contains("submit: small_send / other 0.04 ms"), "the glue is the stage less its parts: {text}");
        assert!(text.contains("0.30 ms in all of them"), "the parts are counted once, through the stage: {text}");
    }

    /// A part is charged to its parent only while the parent is the stage it
    /// interrupts: a stray part — one opened under another stage — is its own
    /// row and leaves `texture_send` at zero, so nothing is added to a parent
    /// that was not running.
    #[test]
    fn a_part_charges_its_parent_only_while_the_parent_is_the_stage() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(true));
        let sub = submission();
        preparing();
        to(Place::PiecesSend);
        {
            let _part = part(Place::TextureDrain);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        to(Place::CardBefore);
        let spent = take_spent();
        assert!(spent[Place::TextureDrain.id() as usize] >= 1_000, "the stray part keeps its row: {spent:?}");
        assert_eq!(spent[Place::TextureSend.id() as usize], 0, "no send was the stage: {spent:?}");
        assert!(spent[Place::PiecesSend.id() as usize] < 1_000, "the part's time is not the interrupted stage's: {spent:?}");
        prepared();
        drop(sub);
    }

    /// A `to()` inside a live part (forbidden by `to`'s doc, but cheap to
    /// survive) does not cut the part's charge to its parent, and the parent's
    /// charge stops at the `to`: the time after it belongs to the stage the
    /// `to` entered, and must not be in the parent as well — the printed total
    /// adds both, and would read longer than the wall.
    #[test]
    fn a_to_inside_a_part_does_not_cut_the_parent_charge() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(true));
        let sub = submission();
        preparing();
        to(Place::TextureSend);
        let held = part(Place::TextureDrain);
        std::thread::sleep(std::time::Duration::from_millis(2));
        to(Place::PiecesSend);
        std::thread::sleep(std::time::Duration::from_millis(40));
        drop(held);
        to(Place::CardBefore);
        let spent = take_spent();
        let parent = spent[Place::TextureSend.id() as usize];
        let after = spent[Place::PiecesSend.id() as usize];
        assert!((1_000..10_000).contains(&parent), "the part's charge stops at the to: {spent:?}");
        assert!(after >= 30_000, "the post-to time is the stage it went to: {spent:?}");
        let total_ms = (parent + after) as f64 / 1e3;
        assert!(total_ms <= 55.0, "the total does not count the post-to seconds twice: {total_ms} ms in {spent:?}");
        prepared();
        drop(sub);
    }

    /// A send that opens no part shows the parent alone: an empty send does not
    /// print six zero rows, and a reader is not sent looking in a part that
    /// never ran.
    #[test]
    fn a_send_that_opens_no_part_shows_the_parent_alone() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(true));
        let sub = submission();
        preparing();
        to(Place::TextureSend);
        std::thread::sleep(std::time::Duration::from_millis(2));
        to(Place::CardBefore);
        let spent = take_spent();
        assert!(spent[Place::TextureSend.id() as usize] >= 1_000, "the send carries its 2 ms: {spent:?}");
        for part in SEND_PARTS {
            assert_eq!(spent[part.id() as usize], 0, "no part was opened, so none has a row: {spent:?}");
        }
        prepared();
        drop(sub);
    }

    /// The stage line names a part under its parent and counts the parent once:
    /// a part's time is already in its parent's, so adding both to the total
    /// would make the line's sum larger than the time it describes. The glue
    /// between the parts is named `/ other`.
    #[test]
    fn stage_text_names_a_part_under_its_parent_and_counts_the_parent_once() {
        let frames = 2000.0;
        let mut spent = [0u64; STAGES];
        spent[Place::TextureSend.id() as usize] = 100_000; // 0.05 ms a frame
        spent[Place::TextureDrain.id() as usize] = 60_000; // 0.03 ms
        let text = text(frames, 7, &spent);
        assert!(text.contains("submit: texture_send 0.05 ms"), "{text}");
        assert!(text.contains("submit: texture_send / drain 0.03 ms"), "{text}");
        assert!(text.contains("0.05 ms in all of them"), "the part is not counted twice: {text}");
        assert!(text.contains("submit: texture_send / other 0.02 ms"), "the glue is named: {text}");
    }

    /// Every part of a send is printed beside it even where one cost nothing: a
    /// slow send's split is the six rows, and a 0.00 is the answer "not this
    /// part" rather than a missing row.
    #[test]
    fn stage_text_prints_every_part_of_a_named_send() {
        let frames = 2000.0;
        let mut spent = [0u64; STAGES];
        spent[Place::TextureSend.id() as usize] = 100_000; // 0.05 ms a frame
        spent[Place::TextureDrain.id() as usize] = 60_000; // 0.03 ms
        let text = text(frames, 7, &spent);
        for part in SEND_PARTS {
            if part == Place::TextureDrain {
                continue;
            }
            let row = format!("{} 0.00 ms", part.name());
            assert!(text.contains(&row), "a named send names its part at 0.00: {row} in {text}");
        }
        assert!(text.contains("submit: texture_send / drain 0.03 ms"), "{text}");
        assert!(text.contains("0.05 ms in all of them"), "the parts are still not counted twice: {text}");
    }

    /// The total does not lose a row: a part whose parent shows less than it (a
    /// stray part, charged while its parent was no stage) counts on its own
    /// rather than being subtracted into a 0.00 total; and `/ other` is not
    /// printed when the send is not named.
    #[test]
    fn stage_text_counts_a_stray_part_on_its_own() {
        let frames = 2000.0;
        let mut spent = [0u64; STAGES];
        spent[Place::TextureDrain.id() as usize] = 60_000; // 0.03 ms, no parent
        let text = text(frames, 7, &spent);
        assert!(text.contains("submit: texture_send / drain 0.03 ms"), "{text}");
        assert!(text.contains("0.03 ms in all of them"), "the stray part is in the total: {text}");
        assert!(!text.contains("/ other"), "nothing to name without the send's row: {text}");
        assert!(!text.contains("-0.00"), "{text}");
    }

    /// A part of a part is printed beside the stage it splits, which is printed
    /// beside the send: a 958 ms `mips` whose `send` row is 950 of them is read
    /// in three lines, and each stage's glue is named `/ other` — the send's
    /// (its own time less `mips` and the other five) and `mips`' (less trim,
    /// send and slots) — so no second of either is unattributed.
    #[test]
    fn stage_text_counts_a_part_of_a_part_once_and_names_every_glue() {
        let frames = 2000.0;
        let mut spent = [0u64; STAGES];
        spent[Place::TextureSend.id() as usize] = 200_000; // 0.10 ms a frame
        spent[Place::TextureMips.id() as usize] = 100_000; // 0.05
        spent[Place::MipsSend.id() as usize] = 80_000; // 0.04
        let text = text(frames, 7, &spent);
        assert!(text.contains("submit: texture_send / mips / send 0.04 ms"), "{text}");
        assert!(text.contains("submit: texture_send / mips / trim 0.00 ms"), "a part that cost nothing is named: {text}");
        assert!(text.contains("submit: texture_send / mips / slots 0.00 ms"), "{text}");
        assert!(text.contains("submit: texture_send / mips / other 0.01 ms"), "mips' glue is named: {text}");
        assert!(text.contains("submit: texture_send / other 0.05 ms"), "the send's glue is the send less mips: {text}");
        assert!(text.contains("0.10 ms in all of them"), "the leaf is counted once, through its stages: {text}");
    }

    /// A stray part of a part — charged while its parent was no stage — counts
    /// on its own; its own glue (its parts at 0.00) is named, and its absent
    /// parent's is not (a stage that never ran has nothing to attribute).
    #[test]
    fn stage_text_counts_a_stray_part_of_a_part_on_its_own() {
        let frames = 2000.0;
        let mut spent = [0u64; STAGES];
        spent[Place::MipsSend.id() as usize] = 60_000; // 0.03 ms, with mips and the send at zero
        let text = text(frames, 7, &spent);
        assert!(text.contains("submit: texture_send / mips / send 0.03 ms"), "{text}");
        assert!(text.contains("submit: texture_send / mips / send / other 0.03 ms"), "the stray send's own glue is named: {text}");
        assert!(text.contains("0.03 ms in all of them"), "the stray part is in the total: {text}");
        assert!(!text.contains("submit: texture_send / mips / other"), "no parent of the send ran, so no glue of it is named: {text}");
    }

    /// The room-exit dig's lever 1 asks for the split of `mips / send` into the
    /// lazy `hosted.texture` creation (`Hosted::texture`, `find`) and the
    /// `CopyTextureRegion` loop, with the list open/close/send as the send's own
    /// glue: two parts of `MipsSend`, named with its whole path, each charged up
    /// the chain to the send, and `send / other` what neither covers.
    #[test]
    fn the_mips_send_split_names_make_and_copies_and_the_send_glue() {
        assert_eq!(Place::MipsMake.name(), "submit: texture_send / mips / send / make");
        assert_eq!(Place::MipsCopies.name(), "submit: texture_send / mips / send / copies");
        assert_eq!(Place::MipsMake.part_of(), Some(Place::MipsSend), "make is mips / send's");
        assert_eq!(Place::MipsCopies.part_of(), Some(Place::MipsSend), "copies is mips / send's");
        assert_eq!(whole_root(Place::MipsMake), Some(Place::TextureSend), "make carries the send's whole");
        assert_eq!(whole_root(Place::MipsCopies), Some(Place::TextureSend), "copies carries the send's whole");
        let frames = 1000.0;
        let mut spent = [0u64; STAGES];
        spent[Place::TextureSend.id() as usize] = 4_000_000; // 4.00 ms a frame
        spent[Place::TextureMips.id() as usize] = 3_500_000; // 3.50
        spent[Place::MipsSend.id() as usize] = 3_000_000; // 3.00
        spent[Place::MipsMake.id() as usize] = 1_000_000; // 1.00
        spent[Place::MipsCopies.id() as usize] = 1_500_000; // 1.50
        let text = text(frames, 7, &spent);
        assert!(text.contains("submit: texture_send / mips / send 3.00 ms"), "{text}");
        assert!(text.contains("submit: texture_send / mips / send / make 1.00 ms"), "{text}");
        assert!(text.contains("submit: texture_send / mips / send / copies 1.50 ms"), "{text}");
        assert!(text.contains("submit: texture_send / mips / send / other 0.50 ms"), "the send's glue: {text}");
        assert!(text.contains("submit: texture_send / mips / other 0.50 ms"), "mips' glue is still mips less send: {text}");
        assert!(text.contains("submit: texture_send / other 0.50 ms"), "the send's glue is the send less mips: {text}");
        assert!(text.contains("4.00 ms in all of them"), "make and copies are counted once, through send: {text}");
    }

    /// Every stage that has parts names its glue, not only the send: `preludes`'
    /// three rows are the per-list tails, the layouts and the copy-back, and the
    /// rest of the row (the skip test, the hudless take, the group ends) is
    /// named rather than left to be guessed.
    #[test]
    fn stage_text_names_the_glue_of_every_stage_that_has_parts() {
        let frames = 2000.0;
        let mut spent = [0u64; STAGES];
        spent[Place::Preludes.id() as usize] = 200_000; // 0.10 ms a frame
        spent[Place::PreludeLists.id() as usize] = 100_000; // 0.05
        spent[Place::PreludeLayouts.id() as usize] = 60_000; // 0.03
        spent[Place::PreludeCopyback.id() as usize] = 20_000; // 0.01
        let text = text(frames, 7, &spent);
        assert!(text.contains("submit: preludes 0.10 ms"), "{text}");
        assert!(text.contains("submit: preludes / lists 0.05 ms"), "{text}");
        assert!(text.contains("submit: preludes / layouts 0.03 ms"), "{text}");
        assert!(text.contains("submit: preludes / copyback 0.01 ms"), "{text}");
        assert!(text.contains("submit: preludes / other 0.01 ms"), "the glue is named: {text}");
        assert!(text.contains("0.10 ms in all of them"), "the parts are counted once, through preludes: {text}");
    }

    /// The sums are a switch's (`LARP_CARD_TIMES`): off, a stage costs nothing to
    /// keep, and the published stage is still there for the stall line.
    #[test]
    fn with_the_sums_off_the_stage_is_still_published() {
        let _clean = Clean::take();
        let me = crate::stall::thread_id();
        crate::host::set_submitting_tid(me);
        set_sums_for_test(Some(false));
        let sub = submission();
        preparing();
        to(Place::SmallSend);
        std::thread::sleep(std::time::Duration::from_millis(2));
        to(Place::CardBefore);
        assert_eq!(take_spent(), [0; STAGES], "nothing is summed with the switch off");
        assert_eq!(stage_now().map(|(place, _)| place), Some(Place::CardBefore));
        // And it stays that way: the published stage is the only record kept.
        to(Place::PiecesSend);
        assert_eq!(take_spent(), [0; STAGES], "no stage is summed at any transition");
        assert_eq!(stage_now().map(|(place, _)| place), Some(Place::PiecesSend));
        prepared();
        drop(sub);
    }
}
