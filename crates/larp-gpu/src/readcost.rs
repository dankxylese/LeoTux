//! A frame's copy bytes, charged to a key (`LARP_READ_COST=1`): who a
//! refresh was for and where in its copy it lay, the source of a copy of
//! memory the title never announces, and the class of a copy no bind asked
//! for; with conservation against the frame line's "copies" megabytes.
//!
//! Not in `crate::copystat`, where the rest of the copy counters live: a
//! release build does not compile that module (`lib.rs`, `cfg(feature =
//! "diagnostics")`), and this line has to print in a recorded run. Nothing
//! here changes what the layer does.
//!
//! The unit is one frame line. Every byte the line's `copies N MB` counts
//! is charged to exactly one key as it is copied, and the line says what
//! was charged against what was copied; a tally that lost a charge is said
//! as a discrepancy and a WARN, never as a breakdown.
//!
//! # What is charged, and what is not
//!
//! Charged, each byte once, in [`Key`]:
//!
//! - a refresh of a host copy that a bind asked for, by the bind's kind and
//!   the range the refresh covered in that copy ([`Key::Bind`]) — the
//!   pages the title's writes left stale, which is what the copy paid for;
//! - of that refresh, the bytes copied whole because the title announces
//!   nothing about their memory, by their source ([`Key::Whole`]): they are
//!   charged there instead of to the bind, so a bind's entry holds its
//!   watched bytes alone, and a range can be both a reader's and a whole
//!   copy's;
//! - a copy no bind asked for, by class ([`Key::Class`]): the title's own
//!   buffer copy, a fill of upload memory, and the by-size refresh path.
//!
//! Not in the figure this conserves against, so not charged here:
//!
//! - copies taken on the card (the copy queue's pieces, the fed heap's
//!   sends): they never run on the processor, so the frame line does not
//!   count them;
//! - fills that go to a list's prelude on the card;
//! - the fed graphics heap's takes: the feed copies at the title's
//!   announcements, not at binds, and its megabytes are its own line
//!   ("the fed graphics heap per frame", `crate::heapfeed`, queued by
//!   event); with `LARP_READ_COST=1` that line is INFO too, so the two
//!   together cover both copy populations;
//! - reads of title memory that copy nothing (`crate::safecopy` in place).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::askwhy::Who;

/// The key a frame's copy bytes are charged to.
///
/// A case is in the identity, so the same range stays two entries when it
/// is both a bind's refresh and a copy whole.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) enum Key {
    /// A refresh a bind asked for: the range it covered in the host copy,
    /// and who asked. The range is rendered as the line's `0x…+0x…`, so a
    /// reader can say whether a sampled read check would touch it.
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
/// A refresh the tally could not name a bind for: it should not happen,
/// and it is said apart rather than put under another key.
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

/// The keys a line lists at most, most bytes first.
const HEAVIEST: usize = 6;

/// A key is listed when it carries this much per frame.
const LISTED_MB: f64 = 0.1;

/// Whether copies are charged by key (`LARP_READ_COST=1`), read once and
/// kept: off, the copy paths pay one cached test and nothing else.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("LARP_READ_COST").is_some_and(|v| v == "1");
        if on {
            tracing::info!(
                "copies are charged by key (LARP_READ_COST=1): the bytes the frame line's copies MB counts, by the \
                 bind that asked for a refresh (its kind, and the range in its copy), by the source of a copy of \
                 memory the title never announces, and by class for a copy no bind asked for; not charged: copies \
                 taken on the card, fills that go to a list's prelude, the fed graphics heap's own takes (its line \
                 follows), and reads of title memory that copy nothing"
            );
        }
        on
    })
}

/// The heaviest `n` entries, most bytes first; ties in key order, so the
/// list is the same whatever order the map was walked in and a tie at the
/// cut keeps the same keys.
pub(crate) fn top(by: &[Entry], n: usize) -> Vec<Entry> {
    let mut v = by.to_vec();
    v.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.key.cmp(&b.key)));
    v.truncate(n);
    v
}

/// Whether `attributed` is within 1% of `total`, either way: a tally that
/// lost a charge and one that double-counted are both broken. Nothing
/// copied conserves only with nothing charged. No multiplication: a bound
/// of `diff * 100` would overflow on a run's bytes.
pub(crate) fn conserved(attributed: u64, total: u64) -> bool {
    attributed.abs_diff(total) <= total / 100
}

/// The bytes charged since the last line, by key.
static BY_KEY: Mutex<Option<HashMap<Key, u64>>> = Mutex::new(None);

fn charge(key: Key, bytes: u64) {
    if bytes == 0 {
        return;
    }
    let mut map = BY_KEY.lock().unwrap_or_else(|e| e.into_inner());
    *map.get_or_insert_with(HashMap::new).entry(key).or_insert(0) += bytes;
}

thread_local! {
    /// Bytes charged to [`Key::Whole`] on this thread since the refresh
    /// being charged, whose count includes them.
    static WHOLE_SINCE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn take_whole_since() -> u64 {
    WHOLE_SINCE.with(|c| c.replace(0))
}

/// A copy of `len` bytes at `src` of title memory the title announces
/// nothing about, taken whole (`Shadow::update_free`).
pub(crate) fn whole(src: usize, len: usize) {
    if !on() {
        return;
    }
    WHOLE_SINCE.with(|c| c.set(c.get() + len as u64));
    charge(Key::Whole { src: src as u64, len: len as u64 }, len as u64);
}

/// A refresh of the host copy `span` copied `bytes`; `who` asked for it
/// (`None`: the ask was not recorded, said as its own class).
pub(crate) fn refresh(span: (u64, u64), bytes: usize, who: Option<Who>) {
    if !on() {
        return;
    }
    let bytes = (bytes as u64).saturating_sub(take_whole_since());
    charge(
        match who {
            Some(who) => Key::Bind { start: span.0, len: span.1, who },
            None => Key::Class(CLASS_UNASKED),
        },
        bytes,
    );
}

/// The by-size path (`Shadow::take_exact`) copied `bytes` of one copy.
pub(crate) fn exact(bytes: usize) {
    if !on() {
        return;
    }
    let bytes = (bytes as u64).saturating_sub(take_whole_since());
    charge(Key::Class(CLASS_EXACT), bytes);
}

/// A copy no bind asked for, of class `class`, copied `bytes`.
pub(crate) fn class(class: u8, bytes: usize) {
    if !on() {
        return;
    }
    charge(Key::Class(class), bytes as u64);
}

/// The article a bind kind's words take in the line: the kinds are nouns
/// one of, but indirect arguments are a plural and an index buffer starts
/// with a vowel.
fn article(who: Who) -> &'static str {
    match who {
        Who::Indirect => "",
        Who::Index => "an ",
        _ => "a ",
    }
}

/// A key in the line's words: its range, its megabytes a frame, and what it
/// is.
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

/// The frame line's breakdown of what it copied, by key (`LARP_READ_COST`).
/// `copied`: the bytes the frame line's "copies N MB" counted over the same
/// stretch, which is what the charges have to add up to.
pub(crate) fn line(frames: f64, copied: f64) {
    if !on() {
        return;
    }
    let map = {
        let mut map = BY_KEY.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *map.get_or_insert_with(HashMap::new))
    };
    let entries: Vec<Entry> = map.into_iter().map(|(key, bytes)| Entry { key, bytes }).collect();
    let attributed: u64 = entries.iter().map(|e| e.bytes).sum();
    let total = copied.max(0.0).round() as u64;
    let mb = |v: u64| v as f64 / 1e6 / frames;
    let keys = entries.iter().filter(|e| mb(e.bytes) >= LISTED_MB).count();
    let heaviest: Vec<String> = top(&entries, HEAVIEST).iter().map(|e| words(e, frames)).collect();
    let ok = conserved(attributed, total);
    let verdict = if ok {
        "within 1%".to_owned()
    } else {
        format!(
            "{:.2} MB unaccounted, {:.1}% off, not within 1%",
            total.abs_diff(attributed) as f64 / 1e6 / frames,
            if total > 0 { total.abs_diff(attributed) as f64 * 100.0 / total as f64 } else { 100.0 }
        )
    };
    tracing::info!(
        "copies by key per frame ({frames:.0} frames): {keys} keys of {LISTED_MB} MB or more, {:.2} MB attributed of \
         {:.2} MB copied ({verdict}); the heaviest: {}",
        mb(attributed),
        mb(total),
        if heaviest.is_empty() { "none".to_owned() } else { heaviest.join(", ") },
    );
    if !ok {
        static WARNED: std::sync::Once = std::sync::Once::new();
        WARNED.call_once(|| {
            tracing::warn!(
                "copies by key: the tally does not conserve — {:.2} MB charged of {:.2} MB the frame line copied \
                 ({verdict}); a breakdown that does not add up is not one, and the keys above are not the whole \
                 cost",
                mb(attributed),
                mb(total),
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Conservation is within 1% of the total either way, and two empty
    /// figures conserve; a byte past 1% does not, and the bound is not
    /// computed by a multiplication that a large total would overflow.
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

    /// The heaviest keys are the same list whatever order the map was
    /// walked in, ties included, and a tie at the cut keeps the same keys:
    /// so two readings of one frame agree.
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
        // The three of 400 bytes tie; key order decides, so `c` (a class
        // after every bind) is the one cut.
        assert_eq!(&forward[1..], &[a, b], "the tie at the cut keeps the same keys");
        // Fewer than asked for is all of them, heaviest first.
        assert_eq!(top(&[a, c], 8), vec![a, c]);
        assert!(top(&[], 3).is_empty());
    }

    /// The same range, charged as a fed-heap bind's refresh and as a copy
    /// 'whole', stays two entries: one range read by a table CBV and
    /// copied whole is the copy's cost *and* the reader's, and neither
    /// hides the other.
    #[test]
    fn a_bind_and_a_whole_copy_of_the_same_bytes_are_two_entries() {
        let (start, len) = (0x1_0000, 0x4000);
        let entries = [
            Entry { key: Key::Bind { start, len, who: Who::TableCbv }, bytes: 0x2000 },
            Entry { key: Key::Whole { src: start, len }, bytes: 0x2000 },
        ];
        let all = top(&entries, 8);
        assert_eq!(all.len(), 2, "one range, two keys: who asked, and that it was copied whole");
        assert_eq!(all.iter().map(|e| e.bytes).sum::<u64>(), 0x4000, "and the bytes are each one entry's");
    }

    /// A key reads as the line promises: the range, its megabytes a frame,
    /// and what it was.
    #[test]
    fn a_key_reads_as_its_range_and_its_megabytes_and_what_it_was() {
        let frames = 100.0;
        let bind = Entry { key: Key::Bind { start: 0x7f00_0000, len: 0x64_0000, who: Who::TableCbv }, bytes: 41_000_000 };
        assert_eq!(words(&bind, frames), "0x7f000000+0x640000 0.41 MB a table CBV");
        let whole = Entry { key: Key::Whole { src: 0x1000, len: 0x2000 }, bytes: 2_000_000 };
        assert_eq!(words(&whole, frames), "0x1000+0x2000 0.02 MB copied whole");
        let fill = Entry { key: Key::Class(CLASS_FILL), bytes: 30_000_000 };
        assert_eq!(words(&fill, frames), "a fill of upload memory 0.30 MB");
    }
}
