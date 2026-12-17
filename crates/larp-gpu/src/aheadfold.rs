//! Folding the layer's own lists, recorded ahead of a submission, into the
//! submission's one `ExecuteCommandLists` call.
//!
//! Pure `std` (the host measures it too, like `copywait`): the decisions here
//! are the order the combined lists go in, the places kept in them, and
//! whether a late submission's send fence has to be its own fence rather than
//! a separate signal before its lists.

/// A submission's lists with the layer's ahead lists put in front of them.
pub(crate) struct Folded<L> {
    /// The combined lists: the ahead lists first, in the order recorded, then
    /// the submission's own lists in their order.
    pub(crate) lists: Vec<L>,
    /// Where each of the submission's runs' lists begins in `lists`, shifted
    /// by the ahead lists. No ahead list is named by one.
    pub(crate) firsts: Vec<usize>,
    /// Where the submission's fence groups end in `lists`, shifted by the
    /// ahead lists.
    pub(crate) ends: Vec<usize>,
}

/// Puts `ahead` in front of `lists`, in the order recorded, and shifts each
/// place in `firsts` and `ends` by `ahead.len()`. `firsts` are where each of
/// the submission's runs begins in `lists`; `ends` are the group boundaries
/// the submission's fence signals end at (`Host::send_groups`). An ahead list
/// is in the combined call before every run's lists, and no place in `firsts`
/// or `ends` names it.
pub(crate) fn prepend<L>(mut ahead: Vec<L>, mut lists: Vec<L>, firsts: &[usize], ends: &[usize]) -> Folded<L> {
    let k = ahead.len();
    ahead.append(&mut lists);
    Folded {
        lists: ahead,
        firsts: firsts.iter().map(|&i| i + k).collect(),
        ends: ends.iter().map(|&i| i + k).collect(),
    }
}

/// Whether the send fence of a late submission has to be the submission's own
/// fence (after its lists) rather than a signal before them
/// (`Host::sends_signal`): only for a late graphics submission that folded at
/// least one ahead list into its `ExecuteCommandLists`. `folded` is how many
/// lists were folded. A compute submission's lists are not folded; with
/// nothing folded the separate signal stays where it was, before the lists.
pub(crate) fn sends_signal_after_lists(late: bool, queue: usize, graphics: usize, folded: usize) -> bool {
    late && queue == graphics && folded > 0
}

#[cfg(test)]
mod tests {
    use super::{Folded, prepend, sends_signal_after_lists};

    fn run(ahead: Vec<&'static str>, lists: Vec<&'static str>, firsts: &[usize], ends: &[usize]) -> Folded<&'static str> {
        prepend(ahead, lists, firsts, ends)
    }

    #[test]
    fn ahead_lists_go_first_in_order_and_every_place_shifts_by_them() {
        // Two runs: p0's prelude and title list, then p1's and a list behind.
        let out = run(vec!["a", "b"], vec!["p0", "t0", "p1", "t1", "behind"], &[0, 2], &[3]);
        assert_eq!(out.lists, vec!["a", "b", "p0", "t0", "p1", "t1", "behind"]);
        assert_eq!(out.firsts, vec![2, 4], "each run's first list moved by the ahead lists");
        assert_eq!(out.ends, vec![5], "the group's end moved by them too");
    }

    #[test]
    fn nothing_folded_leaves_lists_and_places_alone() {
        let out = run(vec![], vec!["p0", "t0"], &[0], &[2]);
        assert_eq!(out.lists, vec!["p0", "t0"]);
        assert_eq!(out.firsts, vec![0]);
        assert_eq!(out.ends, vec![2]);
    }

    #[test]
    fn an_end_that_was_the_last_list_is_still_the_last_list() {
        // `Host::send_groups` lets an end equal to the list count mean the
        // submission itself and drops it; it must still name the end after
        // the shift.
        let out = run(vec!["a"], vec!["t0"], &[0], &[1]);
        assert_eq!(out.lists.len(), 2);
        assert_eq!(out.ends, vec![out.lists.len()], "the end is still the whole call");
    }

    #[test]
    fn a_late_graphics_submission_with_folded_lists_puts_the_send_fence_after_them() {
        assert!(sends_signal_after_lists(true, 0, 0, 1));
        assert!(sends_signal_after_lists(true, 0, 0, 4));
    }

    #[test]
    fn without_folded_lists_or_on_the_compute_queue_the_separate_signal_stays() {
        assert!(!sends_signal_after_lists(true, 0, 0, 0), "nothing folded: before the lists as before");
        assert!(!sends_signal_after_lists(true, 1, 0, 2), "a compute submission's lists are not folded");
        assert!(!sends_signal_after_lists(false, 0, 0, 2), "a synchronous submission folds nothing");
    }
}
