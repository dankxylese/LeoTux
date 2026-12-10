//! A frame line's copy bytes, charged to a key (`LARP_READ_COST=1`): the kind
//! of the first bind that asked for a refresh and the range its asks covered,
//! the source of a copy of memory the title never announces, and the class of
//! a copy no bind asked for; with conservation against the frame line's
//! "copies" megabytes.
//!
//! Not in `crate::copystat`, where the rest of the copy counters live: a
//! release build does not compile that module (`lib.rs`, `cfg(feature =
//! "diagnostics")`), and this line has to print in a recorded run. Nothing
//! here changes what the layer does.
//!
//! The unit is one frame line. Every byte the line's `copies N MB` counts is
//! charged to exactly one key as it is copied, and the line says what was
//! charged against what was copied; a tally that lost a charge is said as a
//! discrepancy and a WARN, never as a breakdown.
//!
//! # What is charged, and what is not
//!
//! Charged, each byte once, in [`Key`]:
//!
//! - a refresh of a host copy that a bind asked for ([`Key::Bind`]): the bytes
//!   the refresh copied — the pages the title's writes left stale, which is
//!   what the copy paid for — under the kind of the **first** ask among those
//!   merged into it (a copy is one unit per submission, and its bytes are not
//!   split by asker), and the range those asks covered together. That range is
//!   the asks' union as the batch gathered them, not the copy's own span and
//!   not clipped to the heap inside it (the copy was already cut to its own
//!   end when the asks were made);
//! - of that refresh, the bytes copied whole because the title announces
//!   nothing about their memory, by their source ([`Key::Whole`]). They are
//!   charged there instead of to the bind, so a bind's entry holds its watched
//!   bytes alone — and a bind whose bytes were **all** copied whole keeps an
//!   entry of zero, so the reader is still named;
//! - a copy no bind asked for, by class ([`Key::Class`]): the title's own
//!   buffer copy, a fill of upload memory, and the by-size refresh path.
//!
//! Not in the figure this conserves against, so not charged here:
//!
//! - copies taken on the card (the copy queue's pieces, the fed heap's sends):
//!   they never run on the processor, so the frame line does not count them;
//! - fills that go to a list's prelude on the card;
//! - the fed graphics heap's takes: the feed copies at the title's
//!   announcements, not at binds, and its megabytes are its own line
//!   ("the fed graphics heap per frame", `crate::heapfeed`, queued by event);
//!   with `LARP_READ_COST=1` that line is INFO too, so the two together cover
//!   both copy populations;
//! - reads of title memory that copy nothing (`crate::safecopy` in place).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::askwhy::Who;

/// The key a frame line's copy bytes are charged to.
///
/// A case is in the identity, so the same range stays two entries when it is
/// both a bind's refresh and a copy whole.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) enum Key {
    /// A refresh a bind asked for: the range its asks covered in the host
    /// copy, and the kind of the first of them. The range is rendered as the
    /// line's `0x…+0x…`, so a reader can say whether a sampled read check
    /// would touch it.
    Bind { start: u64, len: u64, who: Who },
    /// A copy of memory the title announces nothing about: its source and
    /// length in title memory.
    Whole { src: u64, len: u64 },
    /// A copy no bind asked for, by class ([`CLASS_WORDS`]).
    Class(u8),
}

/// A copy no bind asked for: the title's own buffer copy, a fill of upload
/// memory, the by-size refresh path (`Shadow::take_exact`), and a refresh
/// whose bind was not recorded.
pub(crate) const CLASS_TITLE_COPY: u8 = 0;
pub(crate) const CLASS_FILL: u8 = 1;
pub(crate) const CLASS_EXACT: u8 = 2;
/// A refresh the tally could not name a bind for: it should not happen, and it
/// is said apart rather than put under another key.
pub(crate) const CLASS_UNASKED: u8 = 3;
const CLASS_WORDS: [&str; 4] = [
    "a title buffer copy",
    "a fill of upload memory",
    "a refresh asked for by its bytes",
    "a refresh no bind asked for",
];

/// One key's bytes since the last line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Entry {
    pub(crate) key: Key,
    pub(crate) bytes: u64,
}

/// The keys a line lists at most, most bytes first: enough to name where a
/// frame's copies go — and the ranges a sampled read check would have to reach
/// — without a line several hundred characters long.
const HEAVIEST: usize = 4;

/// A key is listed as heavy when it carries this much a frame.
const LISTED_MB: f64 = 0.1;

/// Whether copies are charged by key (`LARP_READ_COST=1`), read once and kept:
/// off, the copy paths pay one cached test and nothing else.
pub(crate) fn on() -> bool {
    #[cfg(test)]
    if let Some(on) = forced() {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("LARP_READ_COST").is_some_and(|v| v == "1");
        if on {
            tracing::info!(
                "copies are charged by key (LARP_READ_COST=1): the frame line's copies MB, by bind kind and the \
                 range its asks covered, by whole-copy source, and by class; card copies, prelude fills, the fed \
                 heap's own takes (its line follows) and reads that copy nothing are not in that figure"
            );
        }
        on
    })
}

/// The heaviest `n` entries, most bytes first; ties in key order, so the list
/// is the same whatever order the map was walked in and a tie at the cut keeps
/// the same keys.
pub(crate) fn top(by: &[Entry], n: usize) -> Vec<Entry> {
    let mut v = by.to_vec();
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.key.cmp(&b.key)));
    v.truncate(n);
    v
}

/// Whether `attributed` is within 1% of `total`, either way: a tally that lost
/// a charge and one that double-counted are both broken. Nothing copied
/// conserves only with nothing charged. No multiplication: a bound of
/// `diff * 100` would overflow on a run's bytes.
pub(crate) fn conserved(attributed: u64, total: u64) -> bool {
    attributed.abs_diff(total) <= total / 100
}

// ----- The tally, as a value -----
//
// The state is a plain map, so the charge sites' arithmetic can be driven and
// its keys read without a device: `the_frame_s_charges_keep_every_key_the_sites_give_them`
// below is that harness.

/// The bytes charged since the last line, by key.
#[derive(Default)]
struct Tally {
    by: HashMap<Key, u64>,
}

impl Tally {
    /// Charges `bytes` to `key`. A zero stays: a reader whose bytes were all
    /// copied whole is named by an entry of zero, not dropped.
    fn charge(&mut self, key: Key, bytes: u64) {
        *self.by.entry(key).or_insert(0) += bytes;
    }

    /// A copy of `len` bytes at `src` of memory the title announces nothing
    /// about, taken whole.
    fn whole(&mut self, src: usize, len: usize) {
        if len == 0 {
            return;
        }
        self.charge(Key::Whole { src: src as u64, len: len as u64 }, len as u64);
    }

    /// A refresh of `span` copied `bytes`, of which `whole` were charged to
    /// their source already; `who` asked for it (`None`: the ask was not
    /// recorded, said as its own class).
    fn refresh(&mut self, span: (u64, u64), bytes: usize, who: Option<Who>, whole: u64) {
        let bytes = (bytes as u64).saturating_sub(whole);
        let key = match who {
            Some(who) => Key::Bind { start: span.0, len: span.1, who },
            None => Key::Class(CLASS_UNASKED),
        };
        // Nothing copied and nothing charged whole is no cost, not a key.
        if bytes > 0 || whole > 0 {
            self.charge(key, bytes);
        }
    }

    /// The by-size path (`Shadow::take_exact`) copied `bytes`, of which
    /// `whole` were charged to their source already.
    fn exact(&mut self, bytes: usize, whole: u64) {
        let bytes = (bytes as u64).saturating_sub(whole);
        if bytes > 0 || whole > 0 {
            self.charge(Key::Class(CLASS_EXACT), bytes);
        }
    }

    /// A copy no bind asked for, of class `class`, copied `bytes`.
    fn class(&mut self, class: u8, bytes: usize) {
        if bytes == 0 {
            return;
        }
        self.charge(Key::Class(class), bytes as u64);
    }

    fn entries(&self) -> Vec<Entry> {
        self.by.iter().map(|(&key, &bytes)| Entry { key, bytes }).collect()
    }
}

/// The tally since the last line.
static TALLY: Mutex<Option<Tally>> = Mutex::new(None);

fn with(f: impl FnOnce(&mut Tally)) {
    let mut tally = TALLY.lock().unwrap_or_else(|e| e.into_inner());
    f(tally.get_or_insert_with(Tally::default));
}

thread_local! {
    /// Bytes charged to [`Key::Whole`] on this thread since the refresh being
    /// charged, whose count includes them.
    static WHOLE_SINCE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn take_whole_since() -> u64 {
    WHOLE_SINCE.with(|c| c.replace(0))
}

/// A copy of `len` bytes at `src` of title memory the title announces nothing
/// about, taken whole (`Shadow::update_free`).
pub(crate) fn whole(src: usize, len: usize) {
    if !on() {
        return;
    }
    WHOLE_SINCE.with(|c| c.set(c.get() + len as u64));
    with(|t| t.whole(src, len));
}

/// A refresh of the host copy `span` copied `bytes`; `who` asked for it
/// (`None`: the ask was not recorded, said as its own class).
pub(crate) fn refresh(span: (u64, u64), bytes: usize, who: Option<Who>) {
    if !on() {
        return;
    }
    let whole = take_whole_since();
    with(|t| t.refresh(span, bytes, who, whole));
}

/// The by-size path (`Shadow::take_exact`) copied `bytes` of one copy.
pub(crate) fn exact(bytes: usize) {
    if !on() {
        return;
    }
    let whole = take_whole_since();
    with(|t| t.exact(bytes, whole));
}

/// A copy no bind asked for, of class `class`, copied `bytes`.
pub(crate) fn class(class: u8, bytes: usize) {
    if !on() {
        return;
    }
    with(|t| t.class(class, bytes));
}

// ----- The line -----

/// The article a bind kind's words take in the line: the kinds are nouns one
/// of, but indirect arguments are a plural and an index buffer starts with a
/// vowel.
fn article(who: Who) -> &'static str {
    match who {
        Who::Indirect => "",
        Who::Index => "an ",
        _ => "a ",
    }
}

/// A key in the line's words: its range, its megabytes a frame, and what it is.
fn words(e: &Entry, frames: f64) -> String {
    let mb = e.bytes as f64 / 1e6 / frames;
    match e.key {
        Key::Bind { start, len, who } => {
            format!("{start:#x}+{len:#x} {mb:.2} MB {}{}", article(who), crate::askwhy::words(who))
        }
        Key::Whole { src, len } => format!("{src:#x}+{len:#x} {mb:.2} MB copied whole"),
        Key::Class(class) => {
            format!("{} {mb:.2} MB", CLASS_WORDS.get(class as usize).copied().unwrap_or("a copy of no class"))
        }
    }
}

/// One line's figures: the keys the tally was charged, and what they add up to
/// against what the frame line copied.
struct Report {
    entries: Vec<Entry>,
    attributed: u64,
    total: u64,
}

impl Report {
    fn of(tally: Tally, copied: f64) -> Report {
        let mut entries = tally.entries();
        entries.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.key.cmp(&b.key)));
        let attributed = entries.iter().map(|e| e.bytes).sum();
        Report { entries, attributed, total: copied.max(0.0).round() as u64 }
    }

    fn ok(&self) -> bool {
        conserved(self.attributed, self.total)
    }

    /// How many keys carry [`LISTED_MB`] a frame or more.
    fn heavy(&self, frames: f64) -> usize {
        self.entries.iter().filter(|e| e.bytes as f64 / 1e6 / frames >= LISTED_MB).count()
    }

    /// How many readers' bytes were all copied whole: entries of zero that
    /// would otherwise have been dropped, and are the population a sampled
    /// read check would spend its samples on for nothing.
    fn wholly_whole(&self) -> usize {
        self.entries.iter().filter(|e| e.bytes == 0 && matches!(e.key, Key::Bind { .. })).count()
    }

    /// The line, its megabytes a frame over `frames` frames — the report's
    /// frame count, the one the frame line's own figures divide by.
    fn text(&self, frames: f64) -> String {
        let mb = |v: u64| v as f64 / 1e6 / frames;
        let heaviest: Vec<String> = top(&self.entries, HEAVIEST).iter().map(|e| words(e, frames)).collect();
        let verdict = if self.ok() {
            "within 1%".to_owned()
        } else {
            let off = self.total.abs_diff(self.attributed);
            format!(
                "{:.2} MB unaccounted, {:.1}% off, not within 1%",
                off as f64 / 1e6 / frames,
                if self.total > 0 { off as f64 * 100.0 / self.total as f64 } else { 100.0 }
            )
        };
        let whole_only = match self.wholly_whole() {
            0 => String::new(),
            n => format!("; {n} reader{} bytes were all copied whole", if n == 1 { "'s" } else { "s'" }),
        };
        format!(
            "copies by key per frame: {} keys of {LISTED_MB} MB or more, {:.2} MB attributed of {:.2} MB copied \
             ({verdict}){whole_only}; the heaviest: {}",
            self.heavy(frames),
            mb(self.attributed),
            mb(self.total),
            if heaviest.is_empty() { "none".to_owned() } else { heaviest.join(", ") },
        )
    }
}

fn figures(copied: f64) -> Report {
    let tally = {
        let mut tally = TALLY.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *tally.get_or_insert_with(Tally::default))
    };
    Report::of(tally, copied)
}

/// The frame line's breakdown of what it copied, by key (`LARP_READ_COST`).
///
/// `frames`: the frame line's own frame count — the report's, the one every
/// figure on that line divides by, **not** the last second's count; and
/// `copied`: what that line printed as copies, its mean times those same
/// frames. The charges were drained over the whole stretch, so a line that
/// divides them by the stretch and the total by one second reads hundreds of
/// percent off.
pub(crate) fn line(frames: f64, copied: f64) {
    if !on() {
        return;
    }
    let report = figures(copied);
    tracing::info!("{}", report.text(frames));
    if !report.ok() {
        // Once a run, and as what it is: the keys above are then not the whole
        // cost, and a breakdown that does not add up is not one.
        static WARNED: std::sync::Once = std::sync::Once::new();
        WARNED.call_once(|| {
            tracing::warn!(
                "copies by key: the tally does not conserve — {:.2} MB charged of {:.2} MB the frame line copied",
                report.attributed as f64 / 1e6 / frames,
                report.total as f64 / 1e6 / frames,
            );
        });
    }
}

/// The tests drive the charge sites themselves; a test process reads no
/// environment, and the tally would be shared between tests if it did.
#[cfg(test)]
static FORCE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

#[cfg(test)]
fn forced() -> Option<bool> {
    match FORCE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    /// One test at a time: the tally and the switch are the process's, and two
    /// tests charging into them at once would read each other's bytes.
    static SERIAL: Mutex<()> = Mutex::new(());

    /// Turns the charge sites on for one test, and clears the tally on the way
    /// in and out, so a test's charges are its own.
    struct On(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

    impl On {
        fn new() -> On {
            let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            FORCE.store(2, Ordering::Relaxed);
            TALLY.lock().unwrap_or_else(|e| e.into_inner()).take();
            WHOLE_SINCE.with(|c| c.set(0));
            On(guard)
        }
    }

    impl Drop for On {
        fn drop(&mut self) {
            TALLY.lock().unwrap_or_else(|e| e.into_inner()).take();
            WHOLE_SINCE.with(|c| c.set(0));
            FORCE.store(0, Ordering::Relaxed);
        }
    }

    /// Conservation is within 1% of the total either way, and two empty figures
    /// conserve; a byte past 1% does not, and the bound is not computed by a
    /// multiplication that a large total would overflow.
    #[test]
    fn conservation_is_within_one_percent_either_way() {
        assert!(conserved(0, 0), "nothing copied, nothing charged to a key");
        assert!(conserved(100, 100), "all of it, charged");
        // Exactly 1% off, under and over, is inside the bound.
        assert!(conserved(99, 100), "1% short is within 1%");
        assert!(conserved(101, 100), "1% over is within 1%");
        // A byte past it is not.
        assert!(!conserved(98, 100), "2% short must not read as conserved");
        assert!(!conserved(102, 100), "2% over must not read as conserved");
        // A total a hundred times the 1% bound would overflow a bound of
        // `diff * 100 > total`.
        assert!(conserved(u64::MAX / 4, u64::MAX / 4));
        let total = 1_000_000_000_000u64;
        assert!(conserved(total - total / 100, total), "1% of 10^12 is inside");
        assert!(!conserved(total - total / 100 - 1, total), "past 1% of 10^12 is out");
    }

    /// The heaviest keys are the same list whatever order the map was walked
    /// in, ties included, and a tie at the cut keeps the same keys: so two
    /// readings of one line agree.
    #[test]
    fn top_is_the_same_list_whatever_order_the_keys_arrive_in() {
        let a = Entry { key: Key::Bind { start: 0x1000, len: 0x100, who: Who::TableCbv }, bytes: 400 };
        let b = Entry { key: Key::Bind { start: 0x2000, len: 0x100, who: Who::TableSrv }, bytes: 400 };
        let c = Entry { key: Key::Class(CLASS_TITLE_COPY), bytes: 400 };
        let d = Entry { key: Key::Class(CLASS_FILL), bytes: 900 };
        let forward = top(&[a, b, c, d], 3);
        let backward = top(&[d, c, b, a], 3);
        assert_eq!(forward, backward, "a tie must not depend on the order the keys came in");
        assert_eq!(forward[0], d, "the heaviest first");
        // The three of 400 bytes tie; key order decides, so `c` (a class after
        // every bind) is the one cut.
        assert_eq!(&forward[1..], &[a, b], "the tie at the cut keeps the same keys");
        // Fewer than asked for is all of them, heaviest first.
        assert_eq!(top(&[a, c], 8), vec![a, c]);
        assert!(top(&[], 3).is_empty());
    }

    /// A line's charges, made as the copy sites make them, keep every key the
    /// sites hand them: the whole copy's source and length, the reader's kind
    /// and its range, each class apart — and a reader whose bytes were all
    /// copied whole keeps an entry of zero rather than vanishing.
    ///
    /// This drives the entry points (`whole`, `refresh`, `class`, `exact`),
    /// not a hand-built list: a site that stops charging, charges the span
    /// instead of the bytes copied, forgets the whole copy's subtraction, maps
    /// a class to another, or drops a zero, changes what this reads.
    #[test]
    fn the_frame_s_charges_keep_every_key_the_sites_give_them() {
        let _on = On::new();
        // A 100-frame stretch: the figures below are per frame over it.
        const FRAMES: f64 = 100.0;
        whole(0x7f00_0000, 40_000_000);
        // The same range refreshed from the title: all of it was charged as
        // copied whole, so the reader keeps its range and none of the bytes.
        refresh((0x7f00_0000, 40_000_000), 40_000_000, Some(Who::TableCbv));
        // Watched bytes: the asks covered 20 MB, 25 MB were copied.
        refresh((0x7f40_0000, 20_000_000), 25_000_000, Some(Who::TableSrv));
        // A refresh whose asker was not recorded is said apart, not put under
        // a bind it may not have been.
        refresh((0x7f60_0000, 1_000_000), 1_000_000, None);
        class(CLASS_FILL, 15_000_000);
        class(CLASS_TITLE_COPY, 9_000_000);
        exact(6_000_000);

        let copied = 40_000_000.0 + 25_000_000.0 + 1_000_000.0 + 15_000_000.0 + 9_000_000.0 + 6_000_000.0;
        let report = figures(copied);
        let bytes = |key: Key| report.entries.iter().find(|e| e.key == key).map(|e| e.bytes);

        assert_eq!(
            bytes(Key::Whole { src: 0x7f00_0000, len: 40_000_000 }),
            Some(40_000_000),
            "the whole copy keeps its source and its length"
        );
        assert_eq!(
            bytes(Key::Bind { start: 0x7f00_0000, len: 40_000_000, who: Who::TableCbv }),
            Some(0),
            "a reader whose bytes were all copied whole is named by zero, not dropped"
        );
        assert_eq!(
            bytes(Key::Bind { start: 0x7f40_0000, len: 20_000_000, who: Who::TableSrv }),
            Some(25_000_000),
            "a bind is charged the bytes its refresh copied, not the span its asks covered"
        );
        assert_eq!(
            bytes(Key::Class(CLASS_UNASKED)),
            Some(1_000_000),
            "a refresh no bind was recorded for is its own class, not a kind it may not have had"
        );
        assert_eq!(bytes(Key::Class(CLASS_FILL)), Some(15_000_000), "a fill is its own class");
        assert_eq!(bytes(Key::Class(CLASS_TITLE_COPY)), Some(9_000_000), "a title copy is its own class");
        assert_eq!(bytes(Key::Class(CLASS_EXACT)), Some(6_000_000), "the by-size path is its own class");
        assert_eq!(report.entries.len(), 7, "one key per site, and no key that nothing charged");
        assert_eq!(report.attributed, copied as u64, "the bytes are charged once, and all of them");
        assert!(report.ok(), "every byte the frame line copied is in a key");

        // And the line those charges print, whole: 0.96 MB a frame over 100.
        assert_eq!(
            report.text(FRAMES),
            "copies by key per frame: 3 keys of 0.1 MB or more, 0.96 MB attributed of 0.96 MB copied (within 1%); \
             1 reader's bytes were all copied whole; the heaviest: 0x7f000000+0x2625a00 0.40 MB copied whole, \
             0x7f400000+0x1312d00 0.25 MB a table SRV, a fill of upload memory 0.15 MB, a title buffer copy 0.09 MB"
        );
    }

    /// The divisor is the report's frame count — the frame line's own, not the
    /// last second's — for the total and for every key alike: the charges are
    /// drained over the whole stretch, so a line that divides them by the
    /// stretch and the copies by one second reads hundreds of percent off and
    /// inflates every key.
    #[test]
    fn the_divisor_is_the_report_s_frames_not_the_last_second_s() {
        let _on = On::new();
        class(CLASS_FILL, 95_000_000);
        // The frame line's mean (0.95 MB a frame) times its 100 frames.
        let report = figures(0.95 * 100.0 * 1e6);
        assert!(report.ok(), "the same stretch's bytes: 0.95 MB a frame over 100 frames");
        assert!(
            report.text(100.0).contains("1 keys of 0.1 MB or more, 0.95 MB attributed of 0.95 MB copied (within 1%)"),
            "{}",
            report.text(100.0)
        );
        // The same charges again, against one second's 20 frames: five times
        // the megabytes, and a total that no longer matches them.
        class(CLASS_FILL, 95_000_000);
        let wrong = figures(0.95 * 20.0 * 1e6);
        assert!(!wrong.ok(), "a total of one second's frames does not conserve against the stretch's charges");
        assert!(
            wrong.text(20.0).contains("4.75 MB attributed of 0.95 MB copied (3.80 MB unaccounted, 400.0% off"),
            "the four-hundred-percent line this is here to prevent: {}",
            wrong.text(20.0)
        );
    }

    /// One range, two entries: the bind's and the whole copy's. The bytes are
    /// charged once, to the whole copy, which is where they came from; the
    /// reader is still in the list, with none.
    #[test]
    fn a_bind_and_a_whole_copy_of_the_same_range_are_two_entries() {
        let _on = On::new();
        let (start, len) = (0x1_0000usize, 0x40_0000usize);
        whole(start, len);
        refresh((start as u64, len as u64), len, Some(Who::TableCbv));
        let report = figures(len as f64);
        let bytes = |key: Key| report.entries.iter().find(|e| e.key == key).map(|e| e.bytes);
        assert_eq!(bytes(Key::Whole { src: start as u64, len: len as u64 }), Some(len as u64));
        assert_eq!(bytes(Key::Bind { start: start as u64, len: len as u64, who: Who::TableCbv }), Some(0));
        assert_eq!(report.entries.len(), 2, "one range, two keys: what was copied, and who asked");
        assert_eq!(report.attributed, len as u64, "and the bytes are one of the two, not both");
        assert!(report.ok());
        assert!(
            report.text(1.0).contains("4.19 MB attributed of 4.19 MB copied (within 1%)"),
            "4 MiB over one frame: {}",
            report.text(1.0)
        );
    }

    /// An empty line says so, and conserves only when nothing was copied.
    #[test]
    fn an_empty_line_conserves_and_names_no_key() {
        let _on = On::new();
        let report = figures(0.0);
        assert!(report.ok());
        assert_eq!(
            report.text(100.0),
            "copies by key per frame: 0 keys of 0.1 MB or more, 0.00 MB attributed of 0.00 MB copied (within 1%); \
             the heaviest: none"
        );
        assert!(!figures(1.0).ok(), "a byte copied with no charge to a key is not conserved");
    }
}
