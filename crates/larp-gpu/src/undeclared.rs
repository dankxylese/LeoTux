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
//! The verdict is a **count**, not a rate: `{changed} of {wanted} pieces
//! changed ({bytes} bytes)` is the stretch's own tally, so one piece in 300
//! frames prints `1`, never `0` (1/300 a frame rounds to zero, and the claim
//! this instrument is read for is the literal `0 of 16384 pieces changed (0
//! bytes)`).
//!
//! **Piece numbers.** A copy's pieces are numbered from its first piece, not
//! from title memory's 64 KiB grid: `crate::shadow`'s `pieces_of` makes
//! `CardSpan::first` relative to the copy. A whole-copy sweep starts at 0, and
//! the piece a defect names is that numbering — 0 is the copy's first piece,
//! which begins `CardSpan::skew` bytes into its 64 KiB block of title memory.
//!
//! **What it cannot see.** A copy with no card side, or with no bytes from
//! before to compare with, cannot be hashed: its pieces are counted and the
//! line says so. (On today's stack the bytes from before are made for every
//! copy a submission declares a range in, before the sweep is planned —
//! `Shadow::card_make_before` — so this is the device-out-of-memory path, not
//! an everyday one.) A piece of a declared range whose compare was skipped
//! (`CardRange::compared` false, `MERGE_SETTLES` asking for a settle) is
//! covered here, not undeclared: the sweep measures what the title declared,
//! not what the card compared. The fed heap's and the other host copies'
//! writes are `crate::heapfeed`'s question, not this one. And because the sweep
//! stores no hash, a piece found differing is counted at every sweep until the
//! title writes it again (it is sent up) or a declared range holds it: the
//! figure is a **state** — pieces still differing — not an event rate.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// Title memory's 64 KiB piece: the unit the card's compare hashes and the
/// unit copies in the card's memory are watched in (`crate::shadow`'s
/// `PIECE`).
pub(crate) const PIECE: u64 = 64 << 10;

/// The most bytes one sweep hashes: the card's own budget for copies in its
/// memory (`crate::shadow`'s `CARD_MOST`, 1,024 MB), so a sweep never costs
/// the card more than the copies it watches. Pieces past it are counted, and
/// the line names the cap.
pub(crate) const MOST: u64 = 1024 << 20;

/// The submissions between sweeps when the switch says only "on": 300 is some
/// five seconds of a run's submissions, the stretch the frame line covers.
/// Submissions of both queues count (`crate::host::submissions`), so at two a
/// frame this is nearer two and a half seconds; a stretch between two lines may
/// therefore hold none, one, or several sweeps, and the line says which.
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
        // The covered intervals in order: a piece past this one's end takes the
        // next (`next += 1`). Without that advance every piece is read against
        // the first declared interval only, and a copy's second declared range
        // — thousands of them a frame in production — would be reported as
        // pieces nothing declared.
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

/// The pieces of a copy's span that changed where no declared range lay — the
/// assumption of `crate::shadow`'s note on copies in the card's memory,
/// measured. `differing` holds one byte per piece, nonzero where the card's
/// compare found the piece other than the hashes of its bytes from before, the
/// span's first piece `first` of the copy's own piece numbering
/// (`CardSpan::first`: 0 for the whole copy, which is what a sweep takes);
/// `declared` holds the piece intervals `[from, to)` the submission's declared
/// ranges hold, in that same numbering, in any order and overlapping.
///
/// Returns the pieces and their bytes, each piece counted whole: a copy's end
/// pieces are shorter than 64 KiB, so the bytes over-report by less than two
/// pieces of a copy while the count is exact.
pub(crate) fn uncovered(differing: &[u8], declared: &[(u32, u32)], first: u32) -> (u32, u64) {
    let pieces = for_each_undeclared(differing, declared, first, |_| {});
    (pieces, u64::from(pieces) * PIECE)
}

/// The lowest piece of a copy's span that changed where no declared range lay
/// (`uncovered`), in the copy's own numbering, for the line that names a
/// defect.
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
    /// The pieces of the whole spans the sweep set out for: every copy the
    /// submission declared a range in, counted from the copies themselves at
    /// plan time and **not** from the buckets below, so a copy lost between the
    /// plan and its read (or counted twice) shows in [`Swept::reconciles`].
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
    /// Pieces left unhashed because the sweep's cap ([`MOST`]) was reached.
    pub skipped: u64,
    /// Pieces left unhashed for want of room in the compare's results (the
    /// free half they are taken from). A different cause from the cap, and
    /// named as such on the line.
    pub noroom: u64,
    /// Pieces of copies with no card side, or no bytes from before, to
    /// compare with.
    pub untwinned: u64,
}

impl Swept {
    /// The stated accounting: every piece a sweep set out to hash is one it
    /// hashed, one the cap left out, one the results' room left out, or one of
    /// a copy with no bytes from before — and of those hashed, every one is in
    /// a declared range or outside every one. A tally that adds up without one
    /// of those, or counts a piece in two of them, fails here rather than
    /// printing a clean line.
    pub(crate) fn reconciles(&self) -> bool {
        self.wanted == self.hashed_pieces + self.skipped + self.noroom + self.untwinned
            && self.hashed_pieces == self.covered + self.undeclared
    }
}

/// One stretch between two lines: the sums of [`Swept`] over its sweeps, and
/// what happened to those sums.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stretch {
    pub sum: Swept,
    /// The sweeps the stretch took: none, one, or several (a sweep every
    /// [`EVERY`] submissions, a line every five seconds).
    pub sweeps: u64,
    /// Sweeps whose tally did not add up: a stretch that holds one is not a
    /// verdict.
    pub broken: u64,
}

/// Since the last line ([`line`]): the totals in the order of [`Swept`]'s
/// fields, then the sweeps taken and the ones that did not add up (index 10).
static TALLY: [AtomicU64; 11] = [const { AtomicU64::new(0) }; 11];

/// The first piece found changed where no declared range lay since the last
/// line: the copy's address, the piece (the copy's numbering), that piece's
/// bytes, and the submission it was found after.
static FIRST: Mutex<Option<(usize, u32, u64, u64)>> = Mutex::new(None);

/// A sweep's tallies join the stretch the next line reports; one that does not
/// add up is said at once, in every build — a `debug_assert` is compiled out of
/// the release build that reads the line, and a silent miscount prints a clean
/// zero.
pub(crate) fn swept(tally: Swept) {
    if !tally.reconciles() {
        tracing::warn!(
            "card copies: the undeclared sweep's tally does not add up: {} pieces set out for, {} hashed + {} left by \
             its cap + {} left for want of room + {} of copies with no bytes from before; of those hashed, {} in \
             declared ranges + {} outside every one — this stretch's line is not a verdict",
            tally.wanted,
            tally.hashed_pieces,
            tally.skipped,
            tally.noroom,
            tally.untwinned,
            tally.covered,
            tally.undeclared
        );
        TALLY[10].fetch_add(1, Ordering::Relaxed);
    }
    let add = |i: usize, n: u64| TALLY[i].fetch_add(n, Ordering::Relaxed);
    add(0, tally.wanted);
    add(1, tally.hashed_pieces);
    add(2, tally.hashed_bytes);
    add(3, tally.covered);
    add(4, tally.undeclared);
    add(5, tally.changed);
    add(6, tally.skipped);
    add(7, tally.noroom);
    add(8, tally.untwinned);
    add(9, 1);
}

/// A piece changed where no declared range lay: kept for the line, the first
/// one since the last line only. `bytes` is that piece's own, not the
/// stretch's.
pub(crate) fn first_defect(copy: usize, piece: u32, bytes: u64, submission: u64) {
    let mut first = FIRST.lock().unwrap_or_else(|e| e.into_inner());
    if first.is_none() {
        *first = Some((copy, piece, bytes, submission));
    }
}

/// Whether a stretch set out to hash pieces and hashed none: a zero is then
/// not a verdict, and the line says why instead of printing one.
fn nothing_hashed(stretch: &Stretch) -> bool {
    stretch.sum.wanted > 0 && stretch.sum.hashed_pieces == 0
}

/// One stretch's words. Pure, so a test can hold the line's text to the
/// tally's: the verdict is a count (`{changed} of {wanted} pieces changed
/// ({bytes} bytes)`), never a rate rounded to zero, and the second line is the
/// identity a reader can check — what was set out for, what was hashed, and
/// every cause that took a piece out of the hashed.
fn line_words(stretch: &Stretch, frame: u64, frames: u64) -> String {
    let sum = &stretch.sum;
    let sweep_word = if stretch.sweeps == 1 {
        "sweep"
    } else {
        "sweeps"
    };
    let mut words = format!(
        "card copies: pieces changed where no declared range lay per frame (frame {frame}, {frames} frames, {} \
         {sweep_word}): {} of {} pieces changed ({} bytes), {} MB hashed, expected 0\n  since the last line: {} pieces set \
         out for = {} hashed + {} left by the cap of {} MB + {} left for want of room in the results + {} of copies \
         with no bytes from before; of those hashed, {} in declared ranges and {} outside every one, {} of them \
         changed",
        stretch.sweeps,
        sum.changed,
        sum.wanted,
        sum.changed * PIECE,
        sum.hashed_bytes >> 20,
        sum.wanted,
        sum.hashed_pieces,
        sum.skipped,
        MOST >> 20,
        sum.noroom,
        sum.untwinned,
        sum.covered,
        sum.undeclared,
        sum.changed,
    );
    if stretch.broken > 0 {
        words.push_str(&format!(
            "\n  the tally did not add up in {} of the stretch's sweeps: not a verdict",
            stretch.broken
        ));
    }
    words
}

/// The frame line's own line, at its cadence (called from `Host::log`'s five
/// seconds, at INFO in every build): pieces changed where no declared range
/// lay, over the copies the switch hashed since the last line.
///
/// A stretch that set out for pieces and hashed none prints no zero — the
/// counts and their causes, as a WARN, for that stretch only.
pub(crate) fn line(frames: f64) {
    if cadence() == 0 {
        return;
    }
    let v = TALLY.each_ref().map(|c| c.swap(0, Ordering::Relaxed));
    let stretch = Stretch {
        sum: Swept {
            wanted: v[0],
            hashed_pieces: v[1],
            hashed_bytes: v[2],
            covered: v[3],
            undeclared: v[4],
            changed: v[5],
            skipped: v[6],
            noroom: v[7],
            untwinned: v[8],
        },
        sweeps: v[9],
        broken: v[10],
    };
    let first = FIRST.lock().unwrap_or_else(|e| e.into_inner()).take();
    if nothing_hashed(&stretch) {
        tracing::warn!(
            "card copies: the undeclared sweep hashed nothing in this stretch: {} pieces set out for, {} left by its \
             cap of {} MB, {} left for want of room, {} of copies with no card side or no bytes from before — 0 \
             pieces hashed is not a verdict",
            stretch.sum.wanted,
            stretch.sum.skipped,
            MOST >> 20,
            stretch.sum.noroom,
            stretch.sum.untwinned
        );
        return;
    }
    if stretch.sweeps == 0 {
        // Nothing to say: no submission of the stretch declared a range in a
        // copy in the card's memory (the menu, or a build with no carded
        // copies). Silence here is the switch's startup line's job to explain.
        return;
    }
    tracing::info!(
        "{}",
        line_words(&stretch, crate::frame::current(), frames.max(1.0) as u64)
    );
    if let Some((copy, piece, bytes, submission)) = first {
        tracing::info!(
            "card copies: the first piece changed where no declared range lay: piece {piece} of the copy at {copy:#x} \
             ({bytes} bytes), after submission {submission}"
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
    fn two_disjoint_declared_spans_cover_their_own_pieces() {
        // Two spans with a gap between them (2..5 and 10..13), and the changed
        // pieces of the SECOND one read against the covering: the covering has
        // to move past a span whose end it has gone by (`next += 1`). With that
        // advance removed every piece is read against 2..5 and pieces 10..12
        // are reported as nothing's — the false defect this lane must not
        // print, over the thousands of ranges a frame production declares.
        let declared = [(2, 5), (10, 13)];
        assert_eq!(
            uncovered(&flags(&[2, 3, 4, 10, 11, 12], 16), &declared, 0),
            (0, 0)
        );
        // Given in the other order, the same.
        assert_eq!(
            uncovered(&flags(&[10, 11, 12], 16), &[(10, 13), (2, 5)], 0),
            (0, 0)
        );
        // The gap itself is nobody's: piece 7 lies between the two spans.
        assert_eq!(uncovered(&flags(&[7], 16), &declared, 0), (1, PIECE));
    }

    #[test]
    fn a_span_that_starts_after_the_first_one_ends_is_read_as_its_own() {
        // The second span begins the piece after the first ends (2..5, 6..9):
        // they touch at nothing, so `cover` keeps them apart and the covering
        // has to advance from one to the other at piece 6. A covering that
        // never advances reads pieces 6..8 as the first span's; one that
        // merges spans that merely come near reads the gap as declared.
        let declared = [(2, 5), (6, 9)];
        // Pieces 2..4 and 6..8, with piece 5 between the two spans left out:
        // nothing is reported.
        assert_eq!(
            uncovered(&flags(&[2, 3, 4, 6, 7, 8], 16), &declared, 0),
            (0, 0)
        );
        // Piece 5 is in neither span (the first ends before it, the second
        // starts after it), and piece 9 is just past the second: both
        // reported, piece 6 and 8 not.
        assert_eq!(
            uncovered(&flags(&[5, 6, 8, 9], 16), &declared, 0),
            (2, 2 * PIECE)
        );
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
    fn piece_indices_are_read_from_the_spans_first_piece() {
        // `first` is the span's first piece in the copy's own numbering
        // (`CardSpan::first`): 0 for a whole copy, which is what a sweep takes,
        // and higher for a span that starts part way in. A sweep that takes the
        // flags array's index for the piece number subtracts the wrong pieces:
        // here the declared 1024..1026 would be read as 0..2 and a changed
        // piece inside them reported.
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
        // Two disjoint intervals, each counted: the covering must not stop at
        // the first (the same advance `uncovered` needs).
        assert_eq!(covered(16, &[(2, 5), (10, 13)], 0), 6);
        // The tally: the pieces a sweep set out for are the ones it hashed, the
        // ones the cap left out, the ones the results' room left out and the
        // ones of copies with no bytes from before — and the ones it hashed are
        // those in a declared range plus those outside every one. A tally that
        // adds up without one of those, or counts a piece twice, fails here
        // instead of printing a clean line.
        let ok = Swept {
            wanted: 16,
            hashed_pieces: 16,
            hashed_bytes: 16 * PIECE,
            covered: 5,
            undeclared: 11,
            changed: 1,
            skipped: 0,
            noroom: 0,
            untwinned: 0,
        };
        assert!(ok.reconciles());
        // The cap and the results' room each take pieces out of the hashed;
        // both are wanted, and neither is covered or undeclared.
        assert!(Swept {
            wanted: 20,
            skipped: 4,
            ..ok
        }
        .reconciles());
        assert!(Swept {
            wanted: 20,
            noroom: 4,
            ..ok
        }
        .reconciles());
        assert!(Swept {
            wanted: 20,
            skipped: 2,
            noroom: 2,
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
        // A piece set out for twice: `wanted` is 17, the buckets still 16.
        assert!(!Swept { wanted: 17, ..ok }.reconciles());
        // A copy lost between the plan and its read, counted in the one bucket
        // that says so (`untwinned`), is exactly what keeps the tally honest:
        // it moves from hashed to untwinned and the sum still holds.
        assert!(Swept {
            wanted: 17,
            untwinned: 1,
            ..ok
        }
        .reconciles());
        // A copy with no bytes from before and nothing else changed: wanted
        // and not hashed.
        assert!(!Swept { untwinned: 4, ..ok }.reconciles());
    }

    #[test]
    fn the_first_undeclared_piece_names_the_defect() {
        // The one piece a run is reported by: the lowest changed piece no
        // declared range lay over, in the copy's own numbering.
        let differing = flags(&[2, 7, 9], 12);
        assert_eq!(first_undeclared(&differing, &[(7, 8)], 0), Some(2));
        assert_eq!(first_undeclared(&differing, &[(7, 8)], 1000), Some(1002));
        assert_eq!(first_undeclared(&differing, &[(0, 12)], 0), None);
        // A piece that did not change is not a defect whoever declared it.
        assert_eq!(first_undeclared(&flags(&[], 12), &[], 0), None);
    }

    #[test]
    fn the_headline_counts_pieces_and_bytes_never_a_rate() {
        // The verdict is the stretch's own count. One piece in 300 frames is
        // 1/300 a frame, which `{:.0}` rounds to 0 — the false clean this
        // instrument exists to refuse. 14 and 15 pieces (0.047 and 0.05 a
        // frame) are where a one-decimal rate would also lose the difference.
        let mut stretch = Stretch {
            sum: Swept {
                wanted: 16384,
                hashed_pieces: 16384,
                hashed_bytes: 1024 << 20,
                covered: 16000,
                undeclared: 384,
                changed: 0,
                skipped: 0,
                noroom: 0,
                untwinned: 0,
            },
            sweeps: 1,
            broken: 0,
        };
        assert_eq!(
            line_words(&stretch, 1234, 300),
            "card copies: pieces changed where no declared range lay per frame (frame 1234, 300 frames, 1 sweep): 0 \
             of 16384 pieces changed (0 bytes), 1024 MB hashed, expected 0\n  since the last line: 16384 pieces set \
             out for = 16384 hashed + 0 left by the cap of 1024 MB + 0 left for want of room in the results + 0 of \
             copies with no bytes from before; of those hashed, 16000 in declared ranges and 384 outside every one, 0 \
             of them changed"
        );
        for pieces in [1u64, 14, 15] {
            stretch.sum.changed = pieces;
            let words = line_words(&stretch, 1234, 300);
            let verdict = format!(
                "{pieces} of 16384 pieces changed ({} bytes), 1024 MB hashed, expected 0",
                pieces * PIECE
            );
            assert!(words.contains(&verdict), "{words}");
        }
        // The causes are on the line when they are not zero, and each is named:
        // the cap and the results' room are different reasons for the same gap,
        // and neither may hide behind the other.
        stretch.sum.changed = 0;
        stretch.sum.wanted = 20;
        stretch.sum.skipped = 2;
        stretch.sum.noroom = 2;
        let words = line_words(&stretch, 1234, 300);
        assert!(
            words.contains("2 left by the cap of 1024 MB + 2 left for want of room in the results"),
            "{words}"
        );
        // A stretch whose tally did not add up says so on its own line.
        stretch.broken = 1;
        assert!(line_words(&stretch, 1234, 300).contains("not a verdict"));
    }

    #[test]
    fn a_stretch_that_hashed_nothing_is_not_a_verdict() {
        // Something was set out for and nothing was hashed: the line refuses,
        // this stretch only. A stretch that set out for nothing has nothing to
        // refuse, and one that hashed what it set out for is a verdict.
        let set_out = Stretch {
            sum: Swept {
                wanted: 8,
                untwinned: 8,
                ..Swept::default()
            },
            sweeps: 1,
            broken: 0,
        };
        assert!(nothing_hashed(&set_out));
        assert!(!nothing_hashed(&Stretch::default()));
        assert!(!nothing_hashed(&Stretch {
            sum: Swept {
                wanted: 8,
                hashed_pieces: 8,
                ..Swept::default()
            },
            sweeps: 1,
            broken: 0
        }));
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
