//! A frame's copy bytes, charged to a key (`LARP_READ_COST=1`): who a
//! refresh was for and where in its heap it lay, the source of a copy of
//! memory the title never announces, and the class of a copy no bind asked
//! for; with conservation against the frame line's "copies" megabytes.
//!
//! Not in `crate::copystat`, where the rest of the copy counters live: a
//! release build does not compile that module (`lib.rs`, `cfg(feature =
//! "diagnostics")`), and this line has to print in a recorded run. Nothing
//! here changes what the layer does.
//!
//! The unit is the stretch between two frame lines. Every byte the line's
//! `copies N MB` counts is charged to exactly one key when it is copied,
//! and the line says what was charged against what was copied; a tally
//! that lost a charge is said as a discrepancy, never as a breakdown.

#![cfg_attr(not(test), allow(dead_code))]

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
}
