//! What `Host::texture_send` made, per frame, in every build with the card's
//! time summed (`LARP_CARD_TIMES`): the textures and their megabytes, the
//! upload buffers, the megabytes copied into them, and the slots shown.
//!
//! The stall line says which part of the send a stall was in
//! (`crate::submitzones`); these figures say whether the send was slow because
//! of a few big textures or thousands of small ones. They are the **send's**,
//! not a part's: the stage rows split the time, this says what the split did.
//!
//! Three words are looser than they look. "MB copied" is what the driver lays
//! out for the copies — the footprint's `RowPitch`, padding included — not the
//! textures' tight bytes; the copies' count and the levels' own bytes are
//! printed beside it (`crate::texpad`), so a reader can tell a copy that pads
//! from a submission that copies the same levels more than once: padding shows
//! in the bytes laid out per byte of levels, repeats in the copies per
//! texture. "Slots shown" counts the drain's mirror handles (each may make
//! several descriptor slots), the slots the mip path remakes, and the flips; it
//! is a count of show work, not of descriptor slots written.
//!
//! With the switch off nothing is incremented: the counters return before
//! touching an atomic. `made()` is the exception — it is still read twice per
//! send (two relaxed loads) so a send can report its texture delta when the
//! switch is on without a second code path. The line prints only when a send
//! made something worth naming.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::D3D12_PLACED_SUBRESOURCE_FOOTPRINT;

/// Textures made inside a send and their bytes; upload buffers a send put
/// ahead of its lists; the bytes those copies move; slots a send made show a
/// texture.
const MADE_TEXTURES: usize = 0;
const MADE_BYTES: usize = 1;
const UPLOAD_BUFFERS: usize = 2;
const COPIED_BYTES: usize = 3;
const SLOTS_SHOWN: usize = 4;
const COPY_CALLS: usize = 5;
const TIGHT_BYTES: usize = 6;
const COUNTS: usize = 7;

/// This frame's figures, by the constants above; zeroed by [`line`].
static FRAME: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

/// Textures made since the process began, and their bytes: a send reads it
/// before and after its parts ([`made`], [`submission`]), so the textures made
/// while it ran are charged to it.
static MADE_ALL: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Whether the figures are kept: the same switch as the card's time. A test
/// build may force it either way ([`set_on_for_test`]), as `submitzones` does,
/// so a wiring test counts its own figures and nobody else's.
fn on() -> bool {
    #[cfg(test)]
    match ON_TEST.load(Relaxed) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    crate::cardzones::times()
}

/// 0: the environment's, 1: on, 2: off (tests only).
#[cfg(test)]
static ON_TEST: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
fn set_on_for_test(on: Option<bool>) {
    ON_TEST.store(
        match on {
            Some(true) => 1,
            Some(false) => 2,
            None => 0,
        },
        Relaxed,
    );
}

/// A clean slate for a test of the module's globals: the frame's figures, the
/// since-start counts and the switch. They outlive a test, so a test that does
/// not do this sees the last one's.
#[cfg(test)]
fn reset_for_test() {
    for slot in FRAME.each_ref() {
        slot.store(0, Relaxed);
    }
    for slot in MADE_ALL.each_ref() {
        slot.store(0, Relaxed);
    }
    ON_TEST.store(0, Relaxed);
}

fn add(slot: usize, n: u64) {
    if on() {
        FRAME[slot].fetch_add(n, Relaxed);
    }
}

/// A host texture was made on the card, `bytes` of it
/// (`crate::texevents`'s `Hosted::texture`): counted for the send it happens
/// inside, if any.
pub(crate) fn texture_made(bytes: u64) {
    if !on() {
        return;
    }
    MADE_ALL[0].fetch_add(1, Relaxed);
    MADE_ALL[1].fetch_add(bytes, Relaxed);
}

/// The textures made since the process began, and their bytes.
pub(crate) fn made() -> (u64, u64) {
    (MADE_ALL[0].load(Relaxed), MADE_ALL[1].load(Relaxed))
}

/// A send whose parts began with `before` ([`made`]) ended: the textures made
/// between then and now are this frame's.
pub(crate) fn submission(before: (u64, u64)) {
    if !on() {
        return;
    }
    let (textures, bytes) = made();
    add(MADE_TEXTURES, textures.saturating_sub(before.0));
    add(MADE_BYTES, bytes.saturating_sub(before.1));
}

/// A send put `buffers` distinct upload buffers holding `copies` copies of
/// `bytes` ahead of its lists, of `tight` bytes of the levels themselves: the
/// padding is the difference, and the copies per texture is what says whether
/// the same levels went twice ("three words are looser than they look").
pub(crate) fn uploads(buffers: u64, bytes: u64, copies: u64, tight: u64) {
    add(UPLOAD_BUFFERS, buffers);
    add(COPIED_BYTES, bytes);
    add(COPY_CALLS, copies);
    add(TIGHT_BYTES, tight);
}

/// A send made `n` slots show a texture: a mirror of a handle, a slot remade,
/// or a flip.
pub(crate) fn shown(n: u64) {
    add(SLOTS_SHOWN, n);
}

/// The bytes one copy of a footprint moves, as the driver lays it out: the
/// `RowPitch` padding is in it.
pub(crate) fn footprint_bytes(footprint: &D3D12_PLACED_SUBRESOURCE_FOOTPRINT) -> u64 {
    let f = footprint.Footprint;
    u64::from(f.RowPitch) * u64::from(f.Height) * u64::from(f.Depth)
}

/// With `LARP_CARD_TIMES`, behind the frame line: what the sends over this
/// second made, per frame.
pub(crate) fn line(frames: f64) {
    if !on() {
        return;
    }
    let counts: [u64; COUNTS] = std::array::from_fn(|i| FRAME[i].swap(0, Relaxed));
    let text = text(frames, crate::frame::current(), &counts);
    if !text.is_empty() {
        tracing::info!("{text}");
    }
}

/// The line [`line`] prints, or nothing when no send made anything. Pure, so
/// the figures can be read without a run.
pub(crate) fn text(frames: f64, frame: u64, counts: &[u64; COUNTS]) -> String {
    if counts.iter().all(|&n| n == 0) {
        return String::new();
    }
    let per = |slot: usize| counts[slot] as f64 / frames;
    let mb = |slot: usize| counts[slot] as f64 / 1e6 / frames;
    // The copies and the levels' own bytes, where they were counted: a build
    // whose sites do not count them says so by printing no ratio at all.
    let levels = if counts[TIGHT_BYTES] == 0 {
        format!("{:.1} copies", per(COPY_CALLS))
    } else {
        format!(
            "{:.1} copies ({:.2} MB of levels, {:.2} laid out per byte of levels)",
            per(COPY_CALLS),
            mb(TIGHT_BYTES),
            crate::texpad::laid_per_tight(counts[COPIED_BYTES], counts[TIGHT_BYTES])
        )
    };
    format!(
        "what texture_send made (LARP_CARD_TIMES), per frame over {frames:.0} frames, to frame {frame}: \
         {:.1} textures ({:.2} MB), {:.1} upload buffers, {:.2} MB copied, {levels}, {:.1} slots shown",
        per(MADE_TEXTURES),
        mb(MADE_BYTES),
        per(UPLOAD_BUFFERS),
        mb(COPIED_BYTES),
        per(SLOTS_SHOWN)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line names all four figures a reader needs to tell a few big
    /// textures from thousands of small ones, over the frames it covers.
    #[test]
    fn counts_text_gives_textures_uploads_mb_and_slots_a_frame() {
        let mut counts = [0u64; COUNTS];
        counts[MADE_TEXTURES] = 120;
        counts[MADE_BYTES] = 600_000_000;
        counts[UPLOAD_BUFFERS] = 60;
        counts[COPIED_BYTES] = 300_000_000;
        counts[SLOTS_SHOWN] = 1_800;
        let text = text(60.0, 4242, &counts);
        assert!(text.contains("2.0 textures (10.00 MB)"), "{text}");
        assert!(text.contains("1.0 upload buffers"), "{text}");
        assert!(text.contains("5.00 MB copied"), "{text}");
        assert!(text.contains("30.0 slots shown"), "{text}");
        assert!(text.contains("0.0 copies"), "a send that counted no levels prints no ratio: {text}");
        assert!(text.contains("per frame over 60 frames, to frame 4242"), "{text}");
        assert!(text.contains("LARP_CARD_TIMES"), "the line says the switch it needs: {text}");
    }

    /// A frame in which no send made anything has no line: an empty figure is
    /// not a finding, and the frame line already carries enough.
    #[test]
    fn counts_text_is_empty_when_nothing_was_made() {
        assert_eq!(text(60.0, 1, &[0; COUNTS]), "");
    }

    /// The counts are a switch's: off, a texture made and a send's submission
    /// add nothing; on, the same calls are on the frame's figures. The switch
    /// is the same one the stage sums keep (`LARP_CARD_TIMES`), forced either
    /// way here.
    ///
    /// The figures are decimal megabytes (`1_000_000`), not MiB: the line
    /// divides bytes by `1e6`, so a test that hands it `1 << 20` would read
    /// `1.05 MB` and the round numbers here would be wrong.
    #[test]
    fn the_counts_are_off_with_the_switch_off_and_on_with_it() {
        let _clean = Clean::take();
        set_on_for_test(Some(false));
        assert!(!on(), "the test override is off; a latch here would make the phase below a lie");
        texture_made(1_000_000);
        let before = made();
        assert_eq!(before, (0, 0), "nothing is counted with the switch off");
        submission(before);
        uploads(2, 3_000_000, 5, 1_500_000);
        shown(4);
        let counts: [u64; COUNTS] = std::array::from_fn(|i| FRAME[i].load(Relaxed));
        assert_eq!(counts, [0; COUNTS], "no add lands with the switch off");
        assert_eq!(text(1.0, 7, &counts), "", "an empty figure is no line");

        set_on_for_test(Some(true));
        assert!(on(), "the test override is on");
        texture_made(1_000_000);
        submission(before);
        uploads(2, 3_000_000, 5, 1_500_000);
        shown(4);
        let counts: [u64; COUNTS] = std::array::from_fn(|i| FRAME[i].load(Relaxed));
        assert_eq!(counts[MADE_TEXTURES], 1, "textures made: {counts:?}");
        assert_eq!(counts[MADE_BYTES], 1_000_000, "their bytes: {counts:?}");
        assert_eq!(counts[UPLOAD_BUFFERS], 2, "upload buffers: {counts:?}");
        assert_eq!(counts[COPIED_BYTES], 3_000_000, "copied bytes: {counts:?}");
        assert_eq!(counts[SLOTS_SHOWN], 4, "slots shown: {counts:?}");
        assert_eq!(counts[COPY_CALLS], 5, "copies: {counts:?}");
        assert_eq!(counts[TIGHT_BYTES], 1_500_000, "the levels' own bytes: {counts:?}");
        let text = text(1.0, 7, &counts);
        assert!(text.contains("1.0 textures (1.00 MB)"), "{text}");
        assert!(text.contains("2.0 upload buffers"), "{text}");
        assert!(text.contains("3.00 MB copied"), "{text}");
        assert!(text.contains("4.0 slots shown"), "{text}");
        assert!(
            text.contains("5.0 copies (1.50 MB of levels, 2.00 laid out per byte of levels)"),
            "the line names the copies and the levels' own bytes beside the driver's: {text}"
        );
    }

    /// The figure the record's arithmetic reads: the bytes the driver lays out
    /// for each byte of levels. 1.00 is a copy that pads nothing; over it is
    /// padding, and the copies per texture beside it say whether the levels
    /// went twice, which no ratio of bytes can show (`crate::texpad`).
    #[test]
    fn counts_text_prints_the_bytes_laid_out_per_byte_of_levels() {
        let mut counts = [0u64; COUNTS];
        counts[MADE_TEXTURES] = 176;
        counts[MADE_BYTES] = 45_440_000;
        counts[COPIED_BYTES] = 168_480_000;
        counts[COPY_CALLS] = 1_760;
        counts[TIGHT_BYTES] = 92_000_000;
        let text = text(1.0, 75637, &counts);
        assert!(text.contains("168.48 MB copied"), "{text}");
        assert!(text.contains("1760.0 copies"), "{text}");
        assert!(text.contains("92.00 MB of levels"), "{text}");
        assert!(text.contains("1.83 laid out per byte of levels"), "{text}");
    }

    /// The module's globals, clean for one test and clean again after it —
    /// panics included — so no test's figures depend on the order the harness
    /// ran them in. One test at a time on them.
    struct Clean(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

    impl Clean {
        fn take() -> Clean {
            static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
            reset_for_test();
            Clean(one)
        }
    }

    impl Drop for Clean {
        fn drop(&mut self) {
            reset_for_test();
        }
    }
}
