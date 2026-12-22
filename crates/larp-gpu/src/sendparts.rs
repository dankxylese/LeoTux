//! The send's named parts (`prep_send` on the `LARP_LOG_HITCH_DETAIL` line).
//!
//! `prep_send_ms` is one figure: `Host::submit`'s send span, from the moment
//! `refreshed` is taken (the refreshes and steps done, before `pieces_send`)
//! to `prepared` (after `sends_signal`). In that span the submission sends its
//! pieces, textures (mip handles and texture events), the buffer objects' open
//! uses, the `small_send` copies (the copy queue's list), cuts, the copy
//! queue's fence signal, the tile mappings, `card_before` and the send's own
//! signal. A long frame's `prep_send` cannot say which of them it was, and the
//! `LARP_CARD_TIMES` stage row only averages them over 5 s.
//!
//! This module is the pure half of the split: the parts ([`Send`]), the
//! boundary clock that charges each part the time since the last mark
//! ([`Clock`]) and the glue that is left ([`other`]). `Host::submit` marks the
//! boundaries only while the hitch detail is on; `hitch_detail` adds the parts
//! and the glue to the sample the line prints.

use std::time::Instant;

/// A part of the send, in the order the submission's send runs them and in the
/// order the detail line prints them. `Signal` is marked twice: the copy
/// queue's fence signal runs before the tile mappings and the send's own
/// signal after `card_before`.
///
/// Each variant's doc names the field the detail line prints for it.
#[repr(usize)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Send {
    /// `host.rs`: `pieces_send` — the streamed pieces' uploads (copy batching off).
    /// Field `send_pieces_ms`.
    Pieces,
    /// `host.rs`: `texture_send` — the mip handles' copies and the texture
    /// events' drains, flips and linger. Field `send_texture_ms`.
    Texture,
    /// `host.rs`: the buffer objects' open uses and their uploads.
    /// Field `send_bufobj_ms`.
    BufObj,
    /// `host.rs`: `small_and_heap_send` (copy batching on) or `small_send` and
    /// the fed heap's copies — the gathers, the copy queue's list, the retire
    /// and the readback objects' list. Field `send_small_ms`.
    Small,
    /// `heapfeed::cut` and `shadow::cut`. Field `send_cuts_ms`.
    Cuts,
    /// `signal_copies` and `sends_signal`: the copy queue's fence and the
    /// send's own signal. Field `send_signal_ms`.
    Signal,
    /// `sparse::send`: the tile mappings of reserved buffers.
    /// Field `send_tiles_ms`.
    Tiles,
    /// `declared_writes` and `card_before`: the copies in the card's memory up
    /// and the ranges this submission's shaders may write. Field `send_card_ms`.
    Card,
}

/// How many parts the send has: the length of the clock's and the sample's
/// figures, and of the test's table (`Send::ALL`).
pub(crate) const SEND_PARTS: usize = 8;

impl Send {
    /// Every part, in the order the line prints them: the table a test walks
    /// to hold [`Send::id`] and the line's fields in step with the variants.
    #[cfg(test)]
    pub(crate) const ALL: [Send; SEND_PARTS] = [
        Send::Pieces,
        Send::Texture,
        Send::BufObj,
        Send::Small,
        Send::Cuts,
        Send::Signal,
        Send::Tiles,
        Send::Card,
    ];

    /// This part's slot in a clock's figures and in the line.
    pub(crate) fn id(self) -> usize {
        self as usize
    }

    /// The detail line's field for this part: the word the log is read by, so
    /// a test holds the printed name and the table together.
    #[cfg(test)]
    pub(crate) fn field(self) -> &'static str {
        match self {
            Send::Pieces => "send_pieces_ms",
            Send::Texture => "send_texture_ms",
            Send::BufObj => "send_bufobj_ms",
            Send::Small => "send_small_ms",
            Send::Cuts => "send_cuts_ms",
            Send::Signal => "send_signal_ms",
            Send::Tiles => "send_tiles_ms",
            Send::Card => "send_card_ms",
        }
    }
}

/// The send's clock: the moment of the last mark, and what each part has been
/// charged since [`Clock::begin`]. One read of the clock a mark.
pub(crate) struct Clock {
    last: Instant,
    parts: [u64; SEND_PARTS],
}

impl Clock {
    /// A clock from `at`: the send's start (`refreshed`), so the parts and the
    /// send's own figure share one base. No time is charged until the first
    /// mark, which charges everything since `at`.
    pub(crate) fn begin(at: Instant) -> Clock {
        Clock { last: at, parts: [0; SEND_PARTS] }
    }

    /// Charges `part` the time since the last mark, and starts the next part.
    pub(crate) fn mark(&mut self, part: Send) {
        self.mark_at(part, Instant::now());
    }

    /// [`Clock::mark`] at `now` (nanoseconds since the last mark are added to
    /// `part`), so the arithmetic can be read without a clock.
    pub(crate) fn mark_at(&mut self, part: Send, now: Instant) {
        let spend = now.saturating_duration_since(self.last).as_nanos() as u64;
        let slot = part.id();
        self.parts[slot] = self.parts[slot].saturating_add(spend);
        self.last = now;
    }

    /// What each part has been charged so far, in nanoseconds, by [`Send::id`].
    pub(crate) fn parts(&self) -> [u64; SEND_PARTS] {
        self.parts
    }
}

/// The send's glue: its whole (`send_ns`, `prepared` less `refreshed`) less
/// what its parts were charged, saturating at none. A part charged more than
/// the send (a clock read out of order, never in a submission) is no debt.
pub(crate) fn other(send_ns: u64, parts: &[u64; SEND_PARTS]) -> u64 {
    let marked = parts.iter().fold(0u64, |sum, ns| sum.saturating_add(*ns));
    send_ns.saturating_sub(marked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Every part has its own slot, in the printed order, and the detail
    /// line's field for it: the names the lane record reads.
    #[test]
    fn every_part_has_its_own_id_and_the_lines_field_name() {
        assert_eq!(SEND_PARTS, 8, "pieces, texture, bufobj, small, cuts, signal, tiles, card");
        for (i, part) in Send::ALL.iter().enumerate() {
            assert_eq!(part.id(), i, "{part:?}");
        }
        assert_eq!(Send::Pieces.field(), "send_pieces_ms");
        assert_eq!(Send::Texture.field(), "send_texture_ms");
        assert_eq!(Send::BufObj.field(), "send_bufobj_ms");
        assert_eq!(Send::Small.field(), "send_small_ms");
        assert_eq!(Send::Cuts.field(), "send_cuts_ms");
        assert_eq!(Send::Signal.field(), "send_signal_ms");
        assert_eq!(Send::Tiles.field(), "send_tiles_ms");
        assert_eq!(Send::Card.field(), "send_card_ms");
    }

    /// The clock charges each mark the time since the last one, from the
    /// send's start; a part marked twice gets both its intervals, a part never
    /// marked nothing; and the send less the parts is the glue.
    #[test]
    fn the_clock_charges_each_part_the_time_since_the_last_mark() {
        let ms = Duration::from_millis;
        let t0 = Instant::now();
        let mut clock = Clock::begin(t0);
        clock.mark_at(Send::Texture, t0 + ms(2));
        clock.mark_at(Send::Cuts, t0 + ms(3));
        clock.mark_at(Send::Texture, t0 + ms(5));
        let parts = clock.parts();
        assert_eq!(parts[Send::Texture.id()], 2_000_000 + 2_000_000, "the first and the third interval: {parts:?}");
        assert_eq!(parts[Send::Cuts.id()], 1_000_000, "{parts:?}");
        for part in Send::ALL {
            if !matches!(part, Send::Texture | Send::Cuts) {
                assert_eq!(parts[part.id()], 0, "{part:?} was never marked: {parts:?}");
            }
        }
        // 10 ms send: 5 ms marked in the parts (2 + 1 + 2), 5 ms the glue.
        assert_eq!(other(10_000_000, &parts), 5_000_000, "the glue is the send less its parts");
    }

    /// The glue is the send less its parts, never a debt: nothing marked is
    /// all glue, nothing at all is none, and a part over the whole saturates.
    #[test]
    fn the_glue_is_what_the_parts_do_not_cover_and_never_underflows() {
        let mut parts = [0u64; SEND_PARTS];
        parts[Send::Card.id()] = 7_000_000;
        parts[Send::Small.id()] = 2_500_000;
        assert_eq!(other(10_000_000, &parts), 500_000);
        assert_eq!(other(0, &[0; SEND_PARTS]), 0, "a send with no time and no parts");
        assert_eq!(other(5_000_000, &[0; SEND_PARTS]), 5_000_000, "nothing marked: all glue");
        parts[Send::Card.id()] = 50_000_000;
        assert_eq!(other(10_000_000, &parts), 0, "a part over the whole leaves no glue, not a debt");
    }
}
