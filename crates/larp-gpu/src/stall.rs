//! What our threads are waiting for when the title stops making frames.
//!
//! Each thread that waits at one of our locks or conditions notes what it
//! waits for in a slot of its own ([`doing`]: a word, an address or number,
//! and since when), and puts back what it noted before when the wait ends.
//! The noting is a few atomic stores, made only where a thread is about to
//! block (a lock found held, a condition waited on), so it costs nothing
//! on the paths that do not wait.
//!
//! A thread of ours ([`start`]) looks at the frame count once a second.
//! When no frame has begun for `LARP_STALL_S` seconds (20 by default; 0
//! turns it off) it says, once per stall, every slot that is not idle: the
//! thread (its id and name), what it waits for, where, and for how long;
//! and the state of the locks it can look at without waiting (the guards'
//! and the journal's: held or free, and the thread that last took each).
//! One run stopped for 4 min 30 s with nothing said; this says who waits for
//! whom.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

/// What a thread is doing, as noted in its slot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub(crate) enum Doing {
    /// Nothing noted (running, or never waited).
    Nothing = 0,
    /// A kept thread with nothing to do (`crate::shadow`'s wide refresh).
    Idle,
    /// Waiting for the guards' lock (`crate::watch`).
    GuardsLock,
    /// Waiting for the write-watch journal's lock.
    JournalLock,
    /// Waiting to read title memory in place while the runtime changes its
    /// mapping (argument: the address).
    ReadingWait,
    /// The runtime waiting to change title memory's mapping until reads in
    /// place end (argument: the address).
    ChangeWait,
    /// Our handler of a write to a guarded block (argument: the address).
    Handler,
    /// Waiting for the card (a fence).
    CardWait,
    /// Waiting for the line of submissions sent ahead to move (a flight
    /// landed, joined, or the relay moved).
    LineWait,
    /// Waiting for the other threads' jobs of a wide refresh.
    WideWait,
    /// Waiting for a pipeline another thread makes.
    PipelineWait,
    /// Making a pipeline on this thread (a draw or dispatch waits for it).
    PipelineMake,
}

impl Doing {
    fn from(n: u32) -> Doing {
        const ALL: [Doing; 12] = [
            Doing::Nothing,
            Doing::Idle,
            Doing::GuardsLock,
            Doing::JournalLock,
            Doing::ReadingWait,
            Doing::ChangeWait,
            Doing::Handler,
            Doing::CardWait,
            Doing::LineWait,
            Doing::WideWait,
            Doing::PipelineWait,
            Doing::PipelineMake,
        ];
        ALL.get(n as usize).copied().unwrap_or(Doing::Nothing)
    }
}

/// Threads with a slot at most; later ones note nothing.
const SLOTS: usize = 256;

/// A cache line of its own: only its thread writes it, and a slot shared
/// a line with two others before (each store of one thread took the line
/// from the others).
#[repr(align(64))]
struct Slot {
    /// The thread's id (0: free).
    thread: AtomicU32,
    what: AtomicU32,
    arg: AtomicU64,
    /// Milliseconds since the process's clock began, as [`COARSE`] had it.
    since: AtomicU64,
    /// Notes made ([`doing`]) and locks taken ([`took`]) by the thread
    /// (diagnostics; only the thread itself counts, with a plain store).
    #[cfg(feature = "diagnostics")]
    counts: [AtomicU64; 2],
}

static SLOT: [Slot; SLOTS] = [const {
    Slot {
        thread: AtomicU32::new(0),
        what: AtomicU32::new(0),
        arg: AtomicU64::new(0),
        since: AtomicU64::new(0),
        #[cfg(feature = "diagnostics")]
        counts: [const { AtomicU64::new(0) }; 2],
    }
}; SLOTS];

/// The process's clock in milliseconds ([`now_ms`]) as the thread that
/// watches for stalls last read it (every 100 ms): what a note stores,
/// with no clock read of its own. One run: 8,346 notes and 26,239 locks
/// taken a frame, each with a read of the clock.
static COARSE: AtomicU64 = AtomicU64::new(0);

/// [`COARSE`], or the clock itself while nothing keeps it (the watching
/// thread not started, or `LARP_STALL_S=0`).
fn coarse() -> u64 {
    match COARSE.load(Relaxed) {
        0 => now_ms(),
        at => at,
    }
}
static TAKEN: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// This thread's slot (`u32::MAX`: none yet; `SLOTS`: none left).
    static MINE: std::cell::Cell<u32> = const { std::cell::Cell::new(u32::MAX) };
}

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// [`now_ms`] for the lines that say how long something has been held
/// (`crate::queue`'s queue holder). Milliseconds since the process's clock
/// began, the same clock the slots and [`COARSE`] are in.
pub(crate) fn held_ms() -> u64 {
    now_ms()
}

/// The calling thread, as the slots and [`TAKER`] name it.
pub(crate) fn thread_id() -> u32 {
    // SAFETY: a plain query.
    unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

fn slot() -> Option<&'static Slot> {
    let i = MINE.try_with(|m| {
        if m.get() == u32::MAX {
            let i = TAKEN.fetch_add(1, Relaxed).min(SLOTS as u32);
            if (i as usize) < SLOTS {
                SLOT[i as usize].thread.store(thread_id(), Relaxed);
            }
            m.set(i);
        }
        m.get()
    });
    i.ok().and_then(|i| SLOT.get(i as usize))
}

/// What [`doing`] returns: puts the slot back as it was when dropped.
pub(crate) struct Noted {
    before: Option<(u32, u64, u64)>,
    /// The profiler's zone of it (`larp_tracy`).
    #[allow(dead_code)]
    zone: larp_tracy::Zone,
}

/// The profiler's zone of `what`.
fn zone(what: Doing) -> larp_tracy::Zone {
    use larp_tracy::location as at;
    if !larp_tracy::connected() {
        return larp_tracy::Zone::off();
    }
    larp_tracy::Zone::at(match what {
        Doing::Nothing => return larp_tracy::Zone::off(),
        Doing::Idle => at!("idle"),
        Doing::GuardsLock => at!("wait: the guards' lock"),
        Doing::JournalLock => at!("wait: the write-watch journal's lock"),
        Doing::ReadingWait => at!("wait: reading in place while the mapping changes"),
        Doing::ChangeWait => at!("wait: a mapping change until reads in place end"),
        Doing::Handler => at!("guard fault: a write to a guarded block"),
        Doing::CardWait => at!("wait: the card (a fence)"),
        Doing::LineWait => at!("wait: the line of flights"),
        Doing::WideWait => at!("wait: the other threads' refresh jobs"),
        Doing::PipelineWait => at!("pipeline: wait for another thread's"),
        Doing::PipelineMake => at!("pipeline: make here"),
    })
}

impl Drop for Noted {
    fn drop(&mut self) {
        if let (Some((what, arg, since)), Some(s)) = (self.before, slot()) {
            s.what.store(what, Relaxed);
            s.arg.store(arg, Relaxed);
            s.since.store(since, Relaxed);
        }
    }
}

/// Notes in this thread's slot that it is doing `what` (at `arg`) until
/// what this returns is dropped: plain stores into the thread's own cache
/// line, the time from [`COARSE`].
pub(crate) fn doing(what: Doing, arg: u64) -> Noted {
    let zone = zone(what);
    let Some(s) = slot() else {
        return Noted { before: None, zone };
    };
    #[cfg(feature = "diagnostics")]
    s.counts[0].store(s.counts[0].load(Relaxed) + 1, Relaxed);
    let before = (s.what.load(Relaxed), s.arg.load(Relaxed), s.since.load(Relaxed));
    s.arg.store(arg, Relaxed);
    s.since.store(coarse(), Relaxed);
    s.what.store(what as u32, Relaxed);
    Noted { before: Some(before), zone }
}

/// Diagnostics: notes made ([`doing`]) and locks taken ([`took`]) since
/// the last call, all threads: summed from the slots.
#[cfg(feature = "diagnostics")]
pub(crate) fn notes() -> [u64; 2] {
    static LAST: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    let taken = (TAKEN.load(Relaxed) as usize).min(SLOTS);
    std::array::from_fn(|i| {
        let all: u64 = SLOT[..taken].iter().map(|s| s.counts[i].load(Relaxed)).sum();
        all.saturating_sub(LAST[i].swap(all, Relaxed))
    })
}

/// The thread that last took a lock of [`crate::watch`] (0 the guards', 1
/// the journal's), and when ([`COARSE`]).
pub(crate) static TAKER: [[AtomicU64; 2]; 2] = [const { [const { AtomicU64::new(0) }; 2] }; 2];

/// Who holds a lock of ours *now* (0 the guards', 1 the journal's), per lock:
/// one word with the thread in the low 32 bits and the moment it took it
/// ([`COARSE`]'s milliseconds) in the high 32 — one store, so a reader never
/// pairs a thread with another's moment — and how many threads are inside it.
/// The count is the journal's: it is a read lock and several refresh threads
/// hold it at once, so the first one out must not clear the note while the
/// others are still in ([`released`]).
///
/// Stamped on every take — 26,239 of them a frame in one run — so no clock is
/// read for it. Unlike [`TAKER`], a thread that took the lock and let it go does
/// not stay here, so a lock found held names the thread inside it.
static HOLDER: [[AtomicU64; 2]; 2] = [const { [const { AtomicU64::new(0) }; 2] }; 2];

/// A holder note's word: the thread and the moment it took the lock.
fn holder_word(thread: u32, at: u64) -> u64 {
    (at.min(u64::from(u32::MAX)) << 32) | u64::from(thread)
}

/// This thread (`thread`, [`took`]'s answer) holds lock `which` from now,
/// until [`released`]. The first thread in sets the word; the others inside it
/// only raise the count.
pub(crate) fn holding(which: usize, thread: u32) {
    let Some(held) = HOLDER.get(which) else { return };
    if held[1].fetch_add(1, Relaxed) == 0 {
        held[0].store(holder_word(thread, coarse()), Relaxed);
    }
}

/// This thread has let lock `which` go. The note is cleared by the last thread
/// out, so a read lock several threads hold keeps naming a holder while any of
/// them is in it — and only the holder's own count is its to lower.
///
/// The word is read *before* the count is lowered, and cleared only if it is
/// still that word: a reader counted in between (count 0 again, its own word
/// stamped) keeps its note instead of being left with a count of 1 and no
/// holder — the one case a held lock would read as "not noted".
pub(crate) fn released(which: usize) {
    let Some(held) = HOLDER.get(which) else { return };
    let seen = held[0].load(Relaxed);
    if held[1].fetch_sub(1, Relaxed) == 1 {
        clear_note(held, seen);
    }
}

/// The note `seen` cleared, if it is still the one there — and nothing else.
fn clear_note(held: &[AtomicU64; 2], seen: u64) {
    let _ = held[0].compare_exchange(seen, 0, Relaxed, Relaxed);
}

/// Who holds lock `which` now, and since when (`None`: free, or held with no
/// thread noted — a read lock's first reader may not have stored its word yet).
pub(crate) fn holder(which: usize) -> Option<(u32, u64)> {
    let held = HOLDER.get(which)?;
    if held[1].load(Relaxed) == 0 {
        return None;
    }
    match held[0].load(Relaxed) {
        0 => None,
        word => Some(((word & 0xffff_ffff) as u32, word >> 32)),
    }
}

/// This thread took lock `which` of [`TAKER`]. Stored only where it
/// changes: a thread that takes the lock again and again within the same
/// tenth of a second reads the line and leaves it shared.
pub(crate) fn took(which: usize) -> u32 {
    #[cfg(feature = "diagnostics")]
    if let Some(s) = slot() {
        s.counts[1].store(s.counts[1].load(Relaxed) + 1, Relaxed);
    }
    let me = thread_id();
    let (thread, at) = (u64::from(me), coarse());
    if TAKER[which][0].load(Relaxed) != thread {
        TAKER[which][0].store(thread, Relaxed);
    }
    if TAKER[which][1].load(Relaxed) != at {
        TAKER[which][1].store(at, Relaxed);
    }
    me
}

/// The seconds without a new frame after which the stall is said
/// (`LARP_STALL_S`, 20 by default; 0: never).
fn after_s() -> u64 {
    static S: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *S.get_or_init(|| parse_stall_s(std::env::var("LARP_STALL_S").ok().as_deref()))
}

/// `LARP_STALL_S`'s value in seconds, 20 when unset or not a number.
/// Trimmed like the other env numbers: `set LARP_STALL_S=0 && ...` in
/// cmd keeps the space, and a padded `0` must still turn the watcher off.
fn parse_stall_s(value: Option<&str>) -> u64 {
    value.and_then(|v| v.trim().parse().ok()).unwrap_or(20)
}

/// When the stall watcher dumps every thread's stack (`LARP_STALL_STACKS`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum StackDumps {
    /// At the second report of a stall, once a run (today's).
    Once,
    /// At every report: a 1 s in-world stall gets one too.
    Each,
    /// At every report once the stall has lasted this many seconds.
    After(f64),
}

impl StackDumps {
    /// Whether this report dumps: `report` counts from 1, `s` is the seconds
    /// without a frame, `dumped` what this stall has dumped already.
    fn wants(self, report: u32, s: u64, dumped: u32) -> bool {
        match self {
            StackDumps::Once => report == 2 && dumped == 0,
            StackDumps::Each => dumped < report,
            StackDumps::After(after) => dumped < report && s as f64 >= after,
        }
    }
}

/// `LARP_STALL_STACKS`, read once: `once` (unset, today's), `each`, or a
/// number of seconds to dump from.
fn stacks_each() -> StackDumps {
    static S: std::sync::OnceLock<StackDumps> = std::sync::OnceLock::new();
    *S.get_or_init(|| parse_stall_stacks(std::env::var("LARP_STALL_STACKS").ok().as_deref()))
}

/// `LARP_STALL_STACKS`'s value. Anything it does not name is `once`, the
/// behaviour without the switch.
fn parse_stall_stacks(value: Option<&str>) -> StackDumps {
    let Some(value) = value.map(str::trim) else {
        return StackDumps::Once;
    };
    match value.to_ascii_lowercase().as_str() {
        "" | "once" | "0" => StackDumps::Once,
        "each" | "all" => StackDumps::Each,
        other => other
            .parse::<f64>()
            .ok()
            .filter(|s| *s > 0.0)
            .map(StackDumps::After)
            .unwrap_or(StackDumps::Once),
    }
}

/// A tick of the watcher: the report this tick makes (`None`: none; otherwise
/// its number, counted from 1) and whether that report dumps every thread's
/// stack. Reports come at `after_s` seconds without a frame, then every
/// `3 x after_s` while the stall lasts — a title that has stopped for minutes
/// says so as it goes on, and a `LARP_STALL_STACKS` threshold above
/// `3 x LARP_STALL_S` is still met. Pure, so the schedule can be read without a
/// stall.
fn tick(said: u32, s: u64, after_s: u64, dumps: StackDumps, dumped: u32) -> Option<(u32, bool)> {
    if after_s == 0 {
        return None;
    }
    let next = if said == 0 { after_s } else { 3 * after_s * u64::from(said) };
    if s < next {
        return None;
    }
    let said = said + 1;
    Some((said, dumps.wants(said, s, dumped)))
}

#[cfg(test)]
mod tests {
    use super::{
        clear_note, coarse, holder, holder_word, holding, lock_word, name_of, name_this_thread, parse_stall_s,
        parse_stall_stacks, released, stacks_line, thread_id, tick, HOLDER, StackDumps,
    };
    use std::sync::atomic::Ordering::Relaxed;

    #[test]
    fn parse_stall_s_reads_a_padded_number_and_defaults_to_20() {
        assert_eq!(parse_stall_s(None), 20);
        assert_eq!(parse_stall_s(Some("30")), 30);
        assert_eq!(parse_stall_s(Some(" 30 ")), 30);
        assert_eq!(parse_stall_s(Some("0 ")), 0); // padded 0 still disables: start() checks == 0
        assert_eq!(parse_stall_s(Some("soon")), 20);
        assert_eq!(parse_stall_s(Some("-1")), 20);
    }

    /// `LARP_STALL_STACKS`: unset or `once` is today's behaviour (one dump a
    /// run, at the second report), `each` dumps at every report, a number dumps
    /// at every report once the stall has lasted that many seconds.
    #[test]
    fn parse_stall_stacks_reads_once_each_and_a_threshold_of_seconds() {
        assert_eq!(parse_stall_stacks(None), StackDumps::Once);
        assert_eq!(parse_stall_stacks(Some("")), StackDumps::Once);
        assert_eq!(parse_stall_stacks(Some(" 1 ")), StackDumps::After(1.0));
        assert_eq!(parse_stall_stacks(Some("once")), StackDumps::Once);
        assert_eq!(parse_stall_stacks(Some("EACH")), StackDumps::Each);
        assert_eq!(parse_stall_stacks(Some(" each ")), StackDumps::Each);
        assert_eq!(parse_stall_stacks(Some("2")), StackDumps::After(2.0));
        assert_eq!(parse_stall_stacks(Some("0.5")), StackDumps::After(0.5));
        assert_eq!(parse_stall_stacks(Some("0")), StackDumps::Once);
        // Zero is no threshold, however it is written: `After(0.0)` would dump at
        // the first report and read as `each` with a different line.
        assert_eq!(parse_stall_stacks(Some("0.0")), StackDumps::Once);
        assert_eq!(parse_stall_stacks(Some(" 0.00 ")), StackDumps::Once);
        assert_eq!(parse_stall_stacks(Some("-1")), StackDumps::Once);
        assert_eq!(parse_stall_stacks(Some("soon")), StackDumps::Once);
    }

    /// When each report dumps. The report count starts at 1, `s` is the seconds
    /// without a frame N, `dumped` what this stall has already dumped — so at a
    /// report, `dumped` is at most one behind it.
    #[test]
    fn stack_dumps_happen_at_the_report_the_switch_names() {
        // Once: the second report (3 x LARP_STALL_S), once per run.
        assert!(!StackDumps::Once.wants(1, 1, 0));
        assert!(StackDumps::Once.wants(2, 3, 0));
        assert!(!StackDumps::Once.wants(2, 3, 1), "said once");
        // Each: the first report on, so a 1 s in-world stall gets one.
        assert!(StackDumps::Each.wants(1, 1, 0));
        assert!(StackDumps::Each.wants(2, 3, 1));
        assert!(!StackDumps::Each.wants(2, 3, 2), "a dump for every report, not every tick");
        // A threshold: at every report from that many seconds on, once each.
        // Report 1 is short of it, so nothing.
        assert!(!StackDumps::After(1.5).wants(1, 1, 0));
        // Report 2 at 3 s is past it, with nothing dumped yet.
        assert!(StackDumps::After(1.5).wants(2, 3, 0));
        // And one dump in (report 1), report 2 is past it too: it dumps again —
        // `dumped` one behind `report` is that state, not "already dumped here".
        assert!(StackDumps::After(1.5).wants(2, 3, 1));
        // The report already dumped is the one that does not.
        assert!(!StackDumps::After(1.5).wants(2, 3, 2));
        // The threshold itself counts: a whole second at it dumps (`>=`).
        assert!(StackDumps::After(2.0).wants(1, 2, 0));
        assert!(!StackDumps::After(2.0).wants(1, 1, 0));
    }

    /// The line before the dump: it says whether this dump is the run's one.
    #[test]
    fn stacks_line_says_whether_the_dump_repeats() {
        assert_eq!(
            stacks_line("still no frame", true),
            "stall: still no frame; every thread's stack follows (LARP_STALL_STACKS: every report)"
        );
        assert_eq!(
            stacks_line("still no frame", false),
            "stall: still no frame; every thread's stack follows (said once)"
        );
    }

    /// Item 5: the guards' word names the thread holding the lock *now*, not
    /// only the last taker — the 0.8-1.2 s "between submissions" stalls are read
    /// from it. Its taker is a different thread here: the holder replaced it.
    #[test]
    fn lock_word_names_the_current_holder_of_a_lock_that_is_not_free() {
        let word = lock_word(
            "guards' lock",
            true,
            Some((740, "title: submits", 1_000)),
            (741, "dstorage-2", 4_000),
            4_109,
        );
        assert_eq!(
            word,
            "guards' lock held (last taken by thread 741 \"dstorage-2\" 109 ms ago; \
             held by thread 740 \"title: submits\" for 3109 ms)"
        );
        // Free: the holder clause is not there — nothing holds it to name.
        assert_eq!(
            lock_word("guards' lock", false, None, (741, "dstorage-2", 4_000), 4_109),
            "guards' lock free (last taken by thread 741 \"dstorage-2\" 109 ms ago)"
        );
    }

    /// A lock found held with no thread noted on it — the journal, whose readers
    /// share it, and whose first reader may not have stored its word yet — says
    /// so, in the words `crate::queue`'s line uses. It does not name thread 0
    /// for the process's whole uptime, and a lock nobody has taken since the
    /// process began does not either.
    #[test]
    fn lock_word_says_when_a_held_lock_has_no_thread_noted() {
        assert_eq!(
            lock_word("journal's", true, None, (0, "", 0), 4_109),
            "journal's held (no take noted; the thread holding it is not noted)"
        );
        // A taker that was noted, and a holder that was not.
        assert_eq!(
            lock_word("journal's", true, None, (741, "dstorage-2", 4_000), 4_109),
            "journal's held (last taken by thread 741 \"dstorage-2\" 109 ms ago; \
             the thread holding it is not noted)"
        );
        assert_eq!(
            lock_word("guards' lock", false, None, (0, "", 0), 4_109),
            "guards' lock free (no take noted)"
        );
    }

    /// The holder note is process-global: one test at a time on it, from a clean
    /// slot.
    static NOTE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn note_slot() -> std::sync::MutexGuard<'static, ()> {
        let one = NOTE.lock().unwrap_or_else(|e| e.into_inner());
        HOLDER[1][0].store(0, Relaxed);
        HOLDER[1][1].store(0, Relaxed);
        one
    }

    /// The holder note is the journal's shared read lock's too: the first reader
    /// in sets it, an inner reader does not replace it, and only the last one out
    /// clears it — the first out must not, or a lock found held would name no one.
    #[test]
    fn a_holder_note_is_set_by_the_first_thread_in_and_cleared_by_the_last_out() {
        let _one = note_slot();
        let (first, second) = (740, 741);
        holding(1, first);
        assert_eq!(holder(1).map(|(thread, _)| thread), Some(first));
        holding(1, second);
        assert_eq!(
            holder(1).map(|(thread, _)| thread),
            Some(first),
            "the reader already inside keeps the note while the second is in too"
        );
        released(1);
        assert!(holder(1).is_some(), "one reader is still inside: the note stays");
        released(1);
        assert_eq!(holder(1), None, "the last one out clears it");
    }

    /// Item 10: a name the layer gave its own thread may be replaced by a better
    /// one (a thread whose first queue call is the present, then submits), and a
    /// name the title gave is never touched.
    #[test]
    fn the_layer_replaces_its_own_name_and_leaves_the_title_s_alone() {
        /// Writes this thread's description, as the title's own code would.
        fn describe(text: &str) {
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: this thread, and the system copies the string.
            unsafe {
                use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadDescription};
                SetThreadDescription(GetCurrentThread(), wide.as_ptr());
            }
        }
        // Its own thread: the first name is the layer's, and a later call replaces
        // it — a thread that presented before it submitted is still the submitter.
        let ours = std::thread::spawn(|| {
            name_this_thread("title: presents");
            let first = name_of(thread_id());
            name_this_thread("title: submits");
            let second = name_of(thread_id());
            name_this_thread("title: submits");
            (first, second, name_of(thread_id()))
        })
        .join()
        .expect("a thread");
        assert_eq!(ours, ("title: presents".to_string(), "title: submits".to_string(), "title: submits".to_string()));
        // The title's own name on its own thread: kept, not replaced.
        let titled = std::thread::spawn(|| {
            describe("title: the title's name");
            name_this_thread("title: submits");
            name_of(thread_id())
        })
        .join()
        .expect("a thread");
        assert_eq!(titled, "title: the title's name");
        // And a thread the layer named, renamed by the title, keeps the title's.
        let renamed = std::thread::spawn(|| {
            name_this_thread("title: presents");
            describe("title: renamed");
            name_this_thread("title: submits");
            name_of(thread_id())
        })
        .join()
        .expect("a thread");
        assert_eq!(renamed, "title: renamed");
    }

    /// The clear is the word's, not the count's: a reader counted in after the
    /// last one read the note stamps its own, and the stale clear leaves it —
    /// `held` stays named while a thread is inside it, which is the case the line
    /// exists for.
    #[test]
    fn the_clear_step_leaves_a_word_that_arrived_after_the_read() {
        let _one = note_slot();
        holding(1, 740);
        // What the last one out reads before it lowers the count.
        let seen = HOLDER[1][0].load(Relaxed);
        assert_ne!(seen, 0);
        // A reader that arrives in that window stamps its own word.
        let theirs = holder_word(742, coarse());
        HOLDER[1][0].store(theirs, Relaxed);
        clear_note(&HOLDER[1], seen);
        assert_eq!(
            HOLDER[1][0].load(Relaxed),
            theirs,
            "a word that arrived after the read is not cleared by the stale one"
        );
        // The word it read is the one it may clear, and then the slot is free.
        clear_note(&HOLDER[1], theirs);
        assert_eq!(HOLDER[1][0].load(Relaxed), 0);
        released(1);
    }

    /// Item 11: the watcher does not stop at two reports, so a threshold above
    /// `3 x LARP_STALL_S` is met and a long stall goes on saying what moved.
    #[test]
    fn the_watcher_keeps_reporting_while_the_stall_lasts() {
        // after_s = 1: reports at 1 s, then every 3 s (3, 6, 9, ...).
        assert_eq!(tick(0, 0, 1, StackDumps::Each, 0), None);
        assert_eq!(tick(0, 1, 1, StackDumps::Each, 0), Some((1, true)));
        assert_eq!(tick(1, 1, 1, StackDumps::Each, 1), None, "not again before 3 s");
        assert_eq!(tick(1, 3, 1, StackDumps::Each, 1), Some((2, true)));
        assert_eq!(tick(2, 4, 1, StackDumps::Each, 2), None);
        assert_eq!(tick(2, 6, 1, StackDumps::Each, 2), Some((3, true)));
        assert_eq!(tick(3, 9, 1, StackDumps::Each, 3), Some((4, true)));
        // A threshold past the second report fires at the third (6 s), which only
        // exists because the watcher keeps reporting.
        assert!(!StackDumps::After(5.0).wants(2, 3, 0), "3 s is short of 5");
        assert_eq!(tick(1, 3, 1, StackDumps::After(5.0), 1), Some((2, false)));
        assert_eq!(tick(2, 6, 1, StackDumps::After(5.0), 1), Some((3, true)));
        // The switch off: the watcher does nothing at all.
        assert_eq!(tick(0, 100, 0, StackDumps::Each, 0), None);
    }
}

/// Starts the thread that watches for stalls, once.
pub(crate) fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if after_s() == 0 {
        return;
    }
    ONCE.call_once(|| {
        COARSE.store(now_ms(), Relaxed);
        let _ = std::thread::Builder::new().name("larp-stall".into()).spawn(|| {
            let mut frame = crate::frame::current();
            let mut since = std::time::Instant::now();
            // Said at the time, and once more at three times it (what
            // moved between the two tells a slow wait from a stuck one).
            let mut said = 0;
            // What this stall has dumped (`LARP_STALL_STACKS`).
            let mut dumped = 0;
            let dumps = stacks_each();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(100));
                COARSE.store(now_ms(), Relaxed);
                crate::host::tick();
                let now = crate::frame::current();
                if now != frame {
                    (frame, since, said, dumped) = (now, std::time::Instant::now(), 0, 0);
                    continue;
                }
                let s = since.elapsed().as_secs();
                if let Some((said_next, dump)) = tick(said, s, after_s(), dumps, dumped) {
                    said = said_next;
                    say(&format!("no frame begun for {s} s (frame {frame})"));
                    if dump {
                        dumped += 1;
                        stacks("still no frame", !matches!(dumps, StackDumps::Once));
                    }
                }
            }
        });
    });
}

/// What prints every thread's stack (`larp_loader::dump_stacks`,
/// [`stacks_with`]).
static STACKS: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// Keeps `dump` for [`stacks`].
pub(crate) fn stacks_with(dump: fn()) {
    let _ = STACKS.set(dump);
}

/// Every thread's stack, where each thread waits during a stall (at a lock of
/// ours, the title's, or in the system). At the second report of a stall, three
/// times `LARP_STALL_S` without a frame, and once per run: a title that has
/// stopped for good says nothing else, and no debugger attaches from outside
/// under Proton. `LARP_STALL_STACKS` dumps at every report instead (`each`, or
/// from a threshold of seconds), so an in-world stall gets one too.
/// `LARP_STACKS` prints them at set times instead, in every build.
fn stacks(why: &str, repeat: bool) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Some(dump) = STACKS.get() else { return };
    if !repeat && DONE.swap(true, Relaxed) {
        return;
    }
    tracing::warn!("{}", stacks_line(why, repeat));
    dump();
}

/// The line before the dump ([`stacks`]): whether it is the run's one.
fn stacks_line(why: &str, repeat: bool) -> String {
    let word = if repeat {
        "LARP_STALL_STACKS: every report"
    } else {
        "said once"
    };
    format!("stall: {why}; every thread's stack follows ({word})")
}

/// Names this thread as the layer runs on it — `title_thread_name`'s word —
/// unless the title gave it a name of its own, which stays. Every build:
/// [`name_of`] and the stall line's `thread N "..."` read the description, and
/// `larp_tracy::title_thread_name` is compiled out without the profiler, which
/// is why the submit thread had no name in a release run (the stutter-hunt dig's
/// thread 740).
///
/// A name the layer gave may be replaced by another: a thread whose first queue
/// call is the present is named `title: presents` there, and named again when it
/// submits — its first name is the layer's, not the title's.
pub(crate) fn name_this_thread(name: &str) {
    thread_local! {
        /// The name the layer gave this thread, if it did.
        static GIVEN: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
        /// Whether this thread's description has been looked at.
        static LOOKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    let given = GIVEN.with(|g| g.borrow().clone());
    if given.as_deref() == Some(name) {
        return;
    }
    // Looked at before with no name of the layer's to show for it: the title's
    // own description, which is not ours to change.
    if LOOKED.with(|l| l.replace(true)) && given.is_none() {
        return;
    }
    let current = name_of(thread_id());
    match given {
        None if !current.is_empty() => return,
        // Something renamed it since the layer did: that name stays.
        Some(ours) if current != ours => return,
        _ => {}
    }
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: this thread, and the system copies the string.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadDescription};
        SetThreadDescription(GetCurrentThread(), wide.as_ptr());
    }
    GIVEN.with(|g| *g.borrow_mut() = Some(name.to_owned()));
}

/// The name a thread was given (`SetThreadDescription`), if any.
pub(crate) fn name_of(thread: u32) -> String {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetThreadDescription, OpenThread, THREAD_QUERY_LIMITED_INFORMATION};
    // SAFETY: a handle opened and closed here; the description is the
    // system's string, freed with `LocalFree`.
    unsafe {
        let handle = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, thread);
        if handle.is_null() {
            return String::new();
        }
        let mut text: *mut u16 = std::ptr::null_mut();
        let ok = GetThreadDescription(handle, &mut text) >= 0 && !text.is_null();
        let mut name = String::new();
        if ok {
            let mut n = 0;
            while *text.add(n) != 0 && n < 256 {
                n += 1;
            }
            name = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
            windows_sys::Win32::Foundation::LocalFree(text.cast());
        }
        CloseHandle(handle);
        name
    }
}

/// The stall head's word for one of the locks the watcher can look at: whether
/// it is held, who last took it (`taker`: thread, name, when it took it), and —
/// when it is held — who is inside it now (`holder`: thread, name, since when;
/// `None` when no thread noted itself, as `crate::queue`'s line says it). Pure,
/// so the shape can be read without a stall.
fn lock_word(
    what: &str,
    held: bool,
    holder: Option<(u32, &str, u64)>,
    taker: (u32, &str, u64),
    now: u64,
) -> String {
    let (thread, name, at) = taker;
    // A lock nobody has taken since the process began has no taker to name:
    // its slot is 0, not a thread 0 that took it at the process's start.
    let taker = match thread {
        0 => "no take noted".to_string(),
        thread => format!(
            "last taken by thread {thread} \"{name}\" {} ms ago",
            now.saturating_sub(at)
        ),
    };
    if !held {
        return format!("{what} free ({taker})");
    }
    match holder {
        Some((thread, name, since)) => format!(
            "{what} held ({taker}; held by thread {thread} \"{name}\" for {} ms)",
            now.saturating_sub(since)
        ),
        None => format!("{what} held ({taker}; the thread holding it is not noted)"),
    }
}

/// Says what every thread with a slot is waiting for, and the locks'
/// state, under `why`.
pub(crate) fn say(why: &str) {
    let now = now_ms();
    let taken = (TAKEN.load(Relaxed) as usize).min(SLOTS);
    let mut lines = Vec::new();
    let mut idle = 0;
    for s in &SLOT[..taken] {
        let what = Doing::from(s.what.load(Relaxed));
        match what {
            Doing::Nothing => continue,
            Doing::Idle => {
                idle += 1;
                continue;
            }
            _ => {}
        }
        let thread = s.thread.load(Relaxed);
        let arg = s.arg.load(Relaxed);
        let at = format!("at {arg:#x}");
        lines.push(format!(
            "thread {thread} \"{}\": {what:?} {at} for {} ms",
            name_of(thread),
            now.saturating_sub(s.since.load(Relaxed))
        ));
    }
    // What waiting queues hold: a title thread may wait for a fence whose
    // signal a queue holds behind a wait (`crate::queue::held_report`).
    let queues = crate::queue::held_report();
    let locks = crate::watch::locks_state();
    // One lock of ours: who last took it ([`TAKER`]) and, while it is not free,
    // who is inside it now ([`HOLDER`]) — the field the "between submissions"
    // stalls are read from.
    let word = |w: usize, what: &str, held: bool| {
        let (thread, at) = (TAKER[w][0].load(Relaxed) as u32, TAKER[w][1].load(Relaxed));
        let taker_name = name_of(thread);
        // A read lock several threads hold names whichever of them noted
        // itself; one that is held with no note says so, as the queue's line
        // does, rather than naming thread 0 at the process's start.
        let noting = holder(w).map(|(inside, since)| (inside, name_of(inside), since));
        let holder = noting.as_ref().map(|(thread, name, since)| (*thread, name.as_str(), *since));
        lock_word(what, held, holder, (thread, taker_name.as_str(), at), now)
    };
    let head = format!(
        "stall: {why}; {}; {} threads of ours noted a wait ({idle} more idle); {}; {}; {}",
        crate::host::submitting_now(),
        lines.len(),
        word(0, "guards' lock", locks.0),
        word(1, "journal's", locks.1),
        locks.2
    );
    // Into a file of its own first (`stalls.log` in `LARP_DATA_DIR`):
    // if what stopped the title is the log itself (a writer that no
    // longer reads the output), the lines below never come out.
    if let Some(dir) = std::env::var_os("LARP_DATA_DIR") {
        use std::io::Write;
        if let Ok(mut file) =
            std::fs::OpenOptions::new().create(true).append(true).open(std::path::Path::new(&dir).join("stalls.log"))
        {
            let _ = writeln!(file, "{head}");
            for line in lines.iter().chain(&queues) {
                let _ = writeln!(file, "  {line}");
            }
        }
    }
    tracing::warn!("{head}");
    for line in lines.iter().chain(&queues) {
        tracing::warn!("  stall: {line}");
    }
}
