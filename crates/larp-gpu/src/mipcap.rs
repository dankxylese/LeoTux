//! The mip send's cap (`LARP_MIP_SEND_MAX`): the number of whole changes a
//! submission's mip drain sends, the rest left queued for the next one.
//!
//! `mips::take` drains every op queued since the last drain (`OPS`), so the
//! new area's streaming burst (123 host textures and 566 copies in one
//! prepare at the world entry, the room-exit dig) is recorded in one
//! submission. The switch caps a drain at whole changes: a change's ops end
//! with its `Op::Shows` exchange, one per completed change, so a prefix that
//! stops after the cap's `Shows` never takes an exchange without the uploads
//! and card copies before it and never splits a change's order across a
//! boundary (`mips::take` holds the queue's lock across the split). A queue
//! holding a loaded handle's change (`Op::Shows::loaded`) is taken whole
//! ([`take_len`]): the title may already name that texture (`object_asked`)
//! before a drain has sent its upload. Unset, empty, `0` or a value that is
//! not a positive decimal integer (ASCII digits only) leaves the cap off:
//! every queued op is taken, as before.

/// The cap `LARP_MIP_SEND_MAX` asks for: a positive decimal count of whole
/// changes (ASCII digits only; a leading `+` is not), or `None` when the
/// switch is off (unset, empty, `0`, or anything that is not one).
pub(crate) fn parse(value: Option<&str>) -> Option<usize> {
    let text = value?.trim();
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let max: usize = text.parse().ok()?;
    (max > 0).then_some(max)
}

/// How many items at the front of a queue of `len` make up at most `max`
/// whole changes, where `ends_change(i)` is true for the item that ends one
/// (a change's `Shows`). All of them when the queue has `max` or fewer ends.
/// `max` is a positive cap from [`parse`]; a cap of 0 takes nothing.
pub(crate) fn prefix(len: usize, max: usize, ends_change: impl Fn(usize) -> bool) -> usize {
    if max == 0 {
        return 0;
    }
    let mut ends = 0usize;
    for i in 0..len {
        if ends_change(i) {
            ends += 1;
            if ends == max {
                return i + 1;
            }
        }
    }
    len
}

/// How many items a capped drain takes from a queue of `len`: every one when
/// the queue holds a loaded handle's change (`loaded`), whose texture the
/// title may already name (`object_asked` hands out its `Hosted` with no wait
/// on `sent`), so its upload is never held back by the cap; else the prefix
/// of at most `max` whole changes from [`prefix`].
pub(crate) fn take_len(len: usize, max: usize, loaded: bool, ends_change: impl Fn(usize) -> bool) -> usize {
    if loaded {
        len
    } else {
        prefix(len, max, ends_change)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_reads_a_positive_number_and_leaves_everything_else_off() {
        assert_eq!(parse(Some("30")), Some(30));
        assert_eq!(parse(Some(" 8 ")), Some(8));
        assert_eq!(parse(Some("1")), Some(1));
        for off in [
            None,
            Some(""),
            Some("  "),
            Some("0"),
            Some("+5"),
            Some("-1"),
            Some("2x"),
            Some("off"),
            Some("on"),
            Some("true"),
            Some("1.5"),
        ] {
            assert_eq!(parse(off), None, "{off:?}");
        }
    }

    #[test]
    fn take_len_drains_everything_when_a_loaded_change_waits_in_the_queue() {
        let ends = |at: &'static [usize]| move |i: usize| at.contains(&i);
        let at = &[1usize, 3, 4, 6][..];
        assert_eq!(take_len(7, 1, false, ends(at)), 2, "the cap's prefix with no loaded change");
        assert_eq!(take_len(7, 1, true, ends(at)), 7, "a loaded handle's upload is never held back by the cap");
        assert_eq!(take_len(7, 0, true, ends(at)), 7, "even a cap of none takes all with a loaded change");
    }

    #[test]
    fn prefix_takes_whole_changes_up_to_the_cap() {
        let ends = |at: &'static [usize]| move |i: usize| at.contains(&i);
        // [Upload, Shows, Upload, Shows, Shows, Upload, Shows]
        let at = &[1usize, 3, 4, 6][..];
        assert_eq!(prefix(7, 1, ends(at)), 2, "one change ends at its first Shows");
        assert_eq!(prefix(7, 2, ends(at)), 4);
        assert_eq!(prefix(7, 3, ends(at)), 5);
        assert_eq!(prefix(7, 9, ends(at)), 7, "fewer changes than the cap: all of them");
        assert_eq!(prefix(7, 1, ends(&[])), 7, "no change ends in the queue: nothing to stop at");
        assert_eq!(prefix(0, 5, ends(&[])), 0, "an empty queue");
        assert_eq!(prefix(3, 1, ends(&[0])), 1, "a whole change may be one op");
        assert_eq!(prefix(3, 1, ends(&[2])), 3, "an end at the last op");
        assert_eq!(prefix(3, 0, ends(&[0, 1, 2])), 0, "a cap of none takes nothing");
    }
}
