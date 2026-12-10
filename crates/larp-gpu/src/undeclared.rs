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

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// Title memory's 64 KiB piece: the unit the card's compare hashes and the
/// unit copies in the card's memory are watched in (`crate::shadow`'s
/// `PIECE`).
pub(crate) const PIECE: u64 = 64 << 10;

/// The most bytes one sweep hashes: the card's own budget for copies in its
/// memory (`crate::shadow`'s `CARD_MOST`, 1,024 MB), so a sweep never costs
/// the card more than the copies it watches. Pieces past it are counted, and
/// the line prints the cap.
pub(crate) const MOST: u64 = 1024 << 20;

/// The submissions between sweeps when the switch says only "on": 300 is some
/// five seconds of a run's submissions, the stretch the frame line covers.
pub(crate) const EVERY: u32 = 300;

/// `LARP_UNDECLARED`, read once: 0 off; else the submissions between sweeps.
/// Unset, `0`, `off`, `no` and `false` leave it off — the sweep is opt-in,
/// since it hashes whole copies on the card. `1`, `on`, `yes` and `true` take
/// the default cadence ([`EVERY`], not one submission); `all` takes every
/// submission; a number takes that many.
pub(crate) fn cadence() -> u32 {
    static CADENCE: OnceLock<u32> = OnceLock::new();
    *CADENCE.get_or_init(|| {
        let value = std::env::var_os("LARP_UNDECLARED");
        let text = value.as_deref().and_then(|v| v.to_str());
        let cadence = cadence_of(text);
        match (cadence, text.map(str::trim)) {
            (0, Some(text)) if !text.is_empty() && !off_word(text) => tracing::warn!(
                "card copies: LARP_UNDECLARED={text:?} names no cadence (`0`/`off`, `1`, `all`, or a number of \
                 submissions): the undeclared sweep is off"
            ),
            (0, _) => {}
            (every, _) => tracing::info!(
                every,
                "card copies: the undeclared sweep is on (LARP_UNDECLARED): every {every} submissions, the whole \
                 span of each copy a submission declares a range in is hashed again after its lists, and the pieces \
                 its declared ranges hold are subtracted"
            ),
        }
        cadence
    })
}

/// [`cadence`]'s reading of the variable's value, without the environment:
/// nothing to sweep for the words that leave it off, the default for the ones
/// that only say "on", and the number of submissions for a number.
fn cadence_of(text: Option<&str>) -> u32 {
    let Some(text) = text.map(str::trim) else {
        return 0;
    };
    match text.to_ascii_lowercase().as_str() {
        "" | "0" | "off" | "no" | "false" => 0,
        "1" | "on" | "yes" | "true" => EVERY,
        "all" => 1,
        other => other.parse::<u32>().unwrap_or(0),
    }
}

fn off_word(text: &str) -> bool {
    matches!(
        text.to_ascii_lowercase().as_str(),
        "0" | "off" | "no" | "false"
    )
}

/// Whether submission number `submission` is one the cadence `every` takes:
/// every nth, the first included; none when it is 0.
fn takes(submission: u64, every: u32) -> bool {
    every != 0 && submission % u64::from(every) == 0
}

/// Whether this submission — its number among those started
/// (`crate::host::submissions`) — is one the switch takes.
pub(crate) fn due(submission: u64) -> bool {
    takes(submission, cadence())
}

/// `declared` sorted, and the intervals that touch or overlap as one.
fn cover(declared: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut spans: Vec<(u32, u32)> = declared
        .iter()
        .copied()
        .filter(|&(from, to)| from < to)
        .collect();
    spans.sort_unstable();
    let mut out: Vec<(u32, u32)> = Vec::with_capacity(spans.len());
    for (from, to) in spans {
        match out.last_mut() {
            Some(last) if from <= last.1 => last.1 = last.1.max(to),
            _ => out.push((from, to)),
        }
    }
    out
}

/// Calls `each` with the index in `differing` of every piece that changed
/// where no declared range lay, the lowest piece first; returns how many.
fn for_each_undeclared(
    differing: &[u8],
    declared: &[(u32, u32)],
    first: u32,
    mut each: impl FnMut(usize),
) -> u32 {
    let spans = cover(declared);
    let mut next = 0;
    let mut found = 0u32;
    for (i, &flag) in differing.iter().enumerate() {
        if flag == 0 {
            continue;
        }
        let Some(piece) = u32::try_from(i).ok().and_then(|i| first.checked_add(i)) else {
            break;
        };
        while spans.get(next).is_some_and(|&(_, to)| to <= piece) {
            next += 1;
        }
        if spans
            .get(next)
            .is_some_and(|&(from, to)| from <= piece && piece < to)
        {
            continue;
        }
        found += 1;
        each(i);
    }
    found
}

/// The pieces of a copy's whole span that changed where no declared range lay
/// — the assumption of `crate::shadow`'s note on copies in the card's memory,
/// measured. `differing` holds one byte per piece, nonzero where the card's
/// compare found the piece other than the hashes of its bytes from before,
/// the copy's first piece `first` of title memory's 64 KiB grid; `declared`
/// holds the piece intervals `[from, to)` the submission's declared ranges
/// hold, in that same grid, in any order and overlapping.
///
/// Returns the pieces and their bytes, each piece counted whole: a copy's end
/// pieces are shorter than 64 KiB, so the bytes over-report by less than two
/// pieces of a copy while the count is exact.
pub(crate) fn uncovered(differing: &[u8], declared: &[(u32, u32)], first: u32) -> (u32, u64) {
    let pieces = for_each_undeclared(differing, declared, first, |_| {});
    (pieces, u64::from(pieces) * PIECE)
}

/// The lowest piece of a copy that changed where no declared range lay
/// (`uncovered`), for the line that names a defect.
pub(crate) fn first_undeclared(
    differing: &[u8],
    declared: &[(u32, u32)],
    first: u32,
) -> Option<u32> {
    let mut first_changed = None;
    for_each_undeclared(differing, declared, first, |i| {
        if first_changed.is_none() {
            first_changed = Some(i);
        }
    });
    first_changed.map(|i| first.saturating_add(i as u32))
}

/// The pieces of `pieces` pieces starting at `first` that a declared range
/// holds: the covered side of a sweep's tally.
pub(crate) fn covered(pieces: u32, declared: &[(u32, u32)], first: u32) -> u64 {
    let (from, to) = (u64::from(first), u64::from(first) + u64::from(pieces));
    cover(declared)
        .iter()
        .map(|&(a, b)| u64::from(b).min(to).saturating_sub(u64::from(a).max(from)))
        .sum()
}

/// What one submission's sweep set out to do and found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Swept {
    /// The pieces of the whole spans swept (every copy the submission
    /// declared a range in).
    pub wanted: u64,
    /// The pieces actually hashed, and their bytes.
    pub hashed_pieces: u64,
    pub hashed_bytes: u64,
    /// Of the pieces hashed: those a declared range holds, and those no
    /// declared range did.
    pub covered: u64,
    pub undeclared: u64,
    /// The pieces no declared range held whose bytes changed: what the sweep
    /// exists to find.
    pub changed: u64,
    /// Pieces the cap left unhashed, and pieces of copies with no bytes from
    /// before to compare with.
    pub skipped: u64,
    pub untwinned: u64,
}

impl Swept {
    /// The stated accounting: every piece a sweep set out to hash is one a
    /// declared range holds, one no declared range holds, one the cap left
    /// out, or one of a copy with no bytes from before — and the pieces it
    /// hashed are the first two. A tally that adds up without one of those,
    /// or counts a piece in two of them, fails here rather than printing a
    /// clean line.
    pub(crate) fn reconciles(&self) -> bool {
        self.wanted == self.hashed_pieces + self.skipped + self.untwinned
            && self.hashed_pieces == self.covered + self.undeclared
    }
}

/// Since the last line ([`line`]): the sums of [`Swept`], and the sweeps and
/// copies they came from.
static TALLY: [AtomicU64; 9] = [
    // wanted pieces, hashed pieces, hashed bytes, covered, undeclared, changed,
    // skipped by the cap, of copies with no bytes from before, sweeps.
    const { AtomicU64::new(0) };
    9
];

/// The first piece found changed where no declared range lay since the last
/// line: the copy's address, the piece, and the submission it was found after.
static FIRST: Mutex<Option<(usize, u32, u64, u64)>> = Mutex::new(None);

/// Whether the one warning that the sweep cannot run has been printed: a zero
/// is never reported in its place.
static REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A sweep's tallies join the stretch the next line reports.
pub(crate) fn swept(tally: Swept) {
    debug_assert!(
        tally.reconciles(),
        "the undeclared sweep's tally does not add up: {tally:?}"
    );
    let add = |i: usize, n: u64| TALLY[i].fetch_add(n, Ordering::Relaxed);
    add(0, tally.wanted);
    add(1, tally.hashed_pieces);
    add(2, tally.hashed_bytes);
    add(3, tally.covered);
    add(4, tally.undeclared);
    add(5, tally.changed);
    add(6, tally.skipped);
    add(7, tally.untwinned);
    add(8, 1);
}

/// A piece changed where no declared range lay: kept for the line, the first
/// one since the last line only.
pub(crate) fn first_defect(copy: usize, piece: u32, submission: u64, bytes: u64) {
    let mut first = FIRST.lock().unwrap_or_else(|e| e.into_inner());
    if first.is_none() {
        *first = Some((copy, piece, submission, bytes));
    }
}

/// The frame line's own line, at its cadence (called from `Host::log`'s five
/// seconds, at INFO in every build): pieces changed where no declared range
/// lay, per frame, over the copies the switch hashed.
///
/// With nothing hashed it prints no zero: a copy without bytes from before
/// cannot be compared, and 0 of 0 MB is not a verdict. It says so once.
pub(crate) fn line(frames: f64) {
    if cadence() == 0 {
        return;
    }
    let [wanted, hashed_pieces, hashed_bytes, covered, undeclared, changed, skipped, untwinned, sweeps] =
        TALLY.each_ref().map(|c| c.swap(0, Ordering::Relaxed));
    let first = FIRST.lock().unwrap_or_else(|e| e.into_inner()).take();
    if hashed_pieces == 0 {
        if sweeps > 0 && !REFUSED.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                "card copies: the undeclared sweep cannot run: {untwinned} pieces of the copies this stretch \
                 declared ranges in have no bytes from before to compare with (a copy's are made when a shader \
                 write is first declared for it) and {skipped} were left out by its cap of {} MB; 0 pieces hashed \
                 is not a verdict",
                MOST >> 20
            );
        }
        return;
    }
    let per_frame = changed as f64 / frames.max(1.0);
    tracing::info!(
        "card copies: pieces changed where no declared range lay per frame: {per_frame:.0} ({} MB) of {} MB hashed, \
         expected 0",
        (changed * PIECE) >> 20,
        hashed_bytes >> 20
    );
    tracing::debug!(
        "  {hashed_pieces} pieces hashed in {} MB over {sweeps} sweeps of the stretch, {wanted} set out for: \
         {covered} in declared ranges, {undeclared} outside every one, {changed} of them changed; {skipped} left \
         unhashed by the cap of {} MB, {untwinned} of copies with no bytes from before",
        hashed_bytes >> 20,
        MOST >> 20
    );
    if skipped > 0 {
        tracing::info!(
            "card copies: the undeclared sweep's cap left {skipped} pieces of this stretch unhashed (a sweep hashes \
             at most {} MB: the card's budget for copies in its memory)",
            MOST >> 20
        );
    }
    if let Some((copy, piece, submission, bytes)) = first {
        tracing::info!(
            "card copies: the first piece changed where no declared range lay: piece {piece} of the copy at \
             {copy:#x} ({bytes} bytes), after submission {submission}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(Swept {
            wanted: 20,
            skipped: 4,
            ..ok
        }
        .reconciles());
        // A piece lost from both buckets, or counted in both.
        assert!(!Swept {
            undeclared: 10,
            ..ok
        }
        .reconciles());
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
