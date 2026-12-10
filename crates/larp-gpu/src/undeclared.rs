//! The undeclared-write sweep: the 64 KiB pieces of copies in the card's
//! memory that changed after a flight where no declared range lay.
//!
//! **What it asks.** `crate::shadow`'s note on copies in the card's memory
//! states its assumption: "What it assumes: shaders write a copy only in
//! ranges declared as written. A write outside them is seen by later
//! shaders, as before, and goes back to the title the next time a declared
//! range holds its piece (before: never)." The compare after a submission's
//! lists hashes only the declared spans (`Host::card_before`), and
//! `CARD_PASSES[2]` counts compares, not coverage: nothing looks at a piece
//! no declaration held.
//!
//! **How it is measured.** With [`cadence`] (the `LARP_UNDECLARED`
//! environment variable) on, `Host::card_before` records one more dispatch in
//! the compare's list, ahead of the declared compares: each copy this
//! submission declares a range in is hashed **whole**, with the compare that
//! flags a piece and stores no hash (`compare = 1`), into `CardWork::differs`
//! past the declared ranges' dwords. `Host::card_done` reads the flags, and
//! [`uncovered`] subtracts the pieces a declared range holds; the rest are
//! pieces that changed where no declared range lay. [`line`] prints them at
//! the frame line's cadence, at INFO, in every build.
//!
//! **What it cannot see.** A copy whose shader writes were never declared has
//! no bytes from before to compare with (a copy's hashes are made when a
//! write is first declared for it, `Shadow::card_make_before`): its pieces are
//! counted as unhashed and [`line`] refuses to read as a verdict — it names
//! them once and prints no zero. A piece of a declared range whose compare
//! was skipped (`CardRange::compared` false, `MERGE_SETTLES` asking for a
//! settle) is covered here, not undeclared: the sweep measures what the title
//! declared, not what the card compared. And it watches the copies in the
//! card's memory only: the fed heap's and the other host copies' writes are
//! `crate::heapfeed`'s question, not this one.

#[cfg(test)]
mod tests {
    use super::*;

    /// Title memory's piece: the unit the card's compare hashes.
    const PIECE: u64 = 64 << 10;

    /// One byte per piece, as [`uncovered`] takes them, nonzero where the
    /// card's compare found a piece other than its bytes from before.
    fn flags(changed: &[u32], pieces: u32) -> Vec<u8> {
        let mut out = vec![0u8; pieces as usize];
        for &p in changed {
            out[p as usize] = 1;
        }
        out
    }

    #[test]
    fn abutting_and_overlapping_declared_spans_cover_every_piece_between_them() {
        // Pieces 10..40 declared as three spans that abut (10..20, 20..30) and
        // overlap (25..40), given out of order: every changed piece inside them
        // is declared. A cover that stops at the first span's end, or that
        // assumes the spans arrive sorted and apart, calls pieces 20..40
        // undeclared and reports a defect that is not there.
        let declared = [(25, 40), (10, 20), (20, 30)];
        let inside = flags(&(10..40).collect::<Vec<_>>(), 48);
        assert_eq!(uncovered(&inside, &declared, 0), (0, 0));
        // And the covering is exact: pieces just outside the three spans are
        // not covered by them.
        let edges = flags(&[9, 40], 48);
        assert_eq!(uncovered(&edges, &declared, 0), (2, 2 * PIECE));
    }

    #[test]
    fn a_piece_a_declared_range_covers_only_half_of_is_covered() {
        // `Shadow::card_span` widens a declared range that starts or ends
        // inside a piece to the whole piece (a piece is the card's hashing
        // unit), so the interval `uncovered` is handed holds piece 7. A byte
        // of that piece that changed outside the declared bytes is a declared
        // piece's byte. A subtraction that reads the interval as whole pieces
        // only (`from + 1 .. to`) calls piece 7 undeclared.
        let differing = flags(&[7], 8);
        assert_eq!(uncovered(&differing, &[(7, 8)], 0), (0, 0));
    }

    #[test]
    fn a_declared_range_whose_compare_was_skipped_is_not_undeclared() {
        // A declared range whose compare the card skipped — the results area
        // was full, every piece is fetched instead (`CardRange::compared`
        // false) — is handed over in `declared` all the same: the assumption
        // is about what the title *declared*, not about what the card got to
        // compare, and the skipped compare is counted elsewhere. A sweep that
        // subtracts only the compared ranges reports these pieces as a defect.
        let differing = flags(&[3, 4], 8);
        assert_eq!(uncovered(&differing, &[(3, 5)], 0), (0, 0));
    }

    #[test]
    fn an_empty_declared_set_reports_every_changed_piece() {
        // A copy nothing was declared for: there is nothing to subtract, so
        // every changed piece is one the layer never copies back. A sweep that
        // takes an empty `declared` as "all covered" reports 0 here, which is
        // the false clean bill this instrument exists to refuse.
        let differing = flags(&[0, 4, 9], 10);
        assert_eq!(uncovered(&differing, &[], 0), (3, 3 * PIECE));
        // Nothing changed, nothing to report, declared or not.
        assert_eq!(uncovered(&vec![0u8; 10], &[], 0), (0, 0));
    }

    #[test]
    fn piece_indices_are_read_from_the_span_first_piece() {
        // A copy that does not start on a piece boundary has its first piece
        // at a number above 0 (`CardSpan::first`, `skew`), and the declared
        // intervals live in that same grid. A sweep that takes the differing
        // array's index for the piece number subtracts the wrong pieces: here
        // pieces 1024 and 1025 (declared) are read as 0 and 1, and both are
        // reported, with piece 1029 (undeclared) still found.
        let differing = flags(&[0, 1, 5], 8);
        assert_eq!(uncovered(&differing, &[(1024, 1026)], 1024), (1, PIECE));
    }

    #[test]
    fn a_sweep_accounts_for_every_piece_it_set_out_to_hash() {
        // The pieces of a span a declared interval holds, and only those of it
        // that lie in the span: 1024..1026 and 1030..1033 are 5 of 16.
        assert_eq!(covered(16, &[(1024, 1026), (1030, 1033)], 1024), 5);
        // An interval that runs past the span's end is cut to it.
        assert_eq!(covered(2, &[(1024, 1030)], 1024), 2);
        // The tally: the pieces a sweep wanted are the ones in a declared
        // range, the ones outside every one, the ones the cap left out and the
        // ones of copies with no bytes from before — and the ones it hashed
        // are the first two. A tally that adds `covered` and `undeclared` into
        // `wanted` without the other two, or that counts a piece twice, fails
        // here instead of printing a clean line.
        let ok = Swept {
            wanted: 16,
            hashed_pieces: 16,
            hashed_bytes: 16 * PIECE,
            covered: 5,
            undeclared: 11,
            changed: 1,
            skipped: 0,
            untwinned: 0,
        };
        assert!(ok.reconciles());
        // The cap leaves a piece out: it was wanted, not hashed, and not
        // reported as either covered or undeclared.
        assert!(Swept { wanted: 20, skipped: 4, ..ok }.reconciles());
        // A piece lost from both buckets, or counted in both.
        assert!(!Swept { undeclared: 10, ..ok }.reconciles());
        assert!(!Swept { covered: 6, ..ok }.reconciles());
        // A piece hashed but set out for twice.
        assert!(!Swept { wanted: 17, ..ok }.reconciles());
        // A copy with no bytes from before: wanted and not hashed.
        assert!(!Swept { untwinned: 4, ..ok }.reconciles());
    }

    #[test]
    fn the_first_undeclared_piece_names_the_defect() {
        // The one piece a run is reported by: the lowest changed piece no
        // declared range lay over, and its index in title memory's pieces.
        let differing = flags(&[2, 7, 9], 12);
        assert_eq!(first_undeclared(&differing, &[(7, 8)], 0), Some(2));
        assert_eq!(first_undeclared(&differing, &[(7, 8)], 1000), Some(1002));
        assert_eq!(first_undeclared(&differing, &[(0, 12)], 0), None);
        // A piece that did not change is not a defect whoever declared it.
        assert_eq!(first_undeclared(&flags(&[], 12), &[], 0), None);
    }

    #[test]
    fn the_switch_reads_one_as_the_default_cadence_and_off_for_what_it_cannot_read() {
        // `=1` is "on", not "every submission": a sweep hashes the whole span
        // of every copy a submission declares a range in (up to the card's
        // 1,024 MB), which is not something to do 60 times a second unless the
        // run says so. A parse that takes `1` as one submission costs 300
        // times what the line promises.
        assert_eq!(cadence_of(None), 0);
        for off in ["", "0", "off", "OFF", "no", "false", "forgot"] {
            assert_eq!(cadence_of(Some(off)), 0, "{off:?} must leave the sweep off");
        }
        assert_eq!(cadence_of(Some("1")), EVERY);
        assert_eq!(cadence_of(Some("on")), EVERY);
        assert_eq!(cadence_of(Some(" all ")), 1);
        assert_eq!(cadence_of(Some("300")), 300);
        assert_eq!(cadence_of(Some("2")), 2);
    }

    #[test]
    fn the_cadence_takes_the_submissions_it_names() {
        // Every nth submission, the first one included; a cadence of 0 takes
        // none, so an off switch costs one comparison a submission.
        assert!(takes(0, 300));
        assert!(takes(300, 300));
        assert!(takes(600, 300));
        assert!(!takes(299, 300));
        assert!(!takes(1, 300));
        assert!(takes(7, 1));
        assert!(!takes(0, 0));
        assert!(!takes(300, 0));
    }
}
