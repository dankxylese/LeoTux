//! What the mip store held, per frame: the textures it kept and their MiB
//! against its own ceiling, and what it dropped for that ceiling and their MiB
//! a frame. Two lines read it: the unconditional 5 s release line
//! ([`release_line`], every build) and the per-second `LARP_CARD_TIMES` line
//! ([`line`], with the card's time summed).
//!
//! The store (`crate::mips`, "Kept textures") is where a stalled send's
//! question is answered — *was the store full?* — and its four figures already
//! exist: `Store::kept` and `Store::kept_bytes` are the level, and every drop
//! is `Store::drop_oldest`. This module carries the drops to both lines; the
//! level is read in `crate::mips::store_release_line` and `store_line`, under
//! the handles' lock, once a line. Each line sits beside the send's counts
//! line (`crate::texsend`), with that line's shape: "per frame over N frames,
//! to frame F".
//!
//! The drops are counted twice: `DROPS_ALWAYS` in every build for the 5 s
//! line, and `DROPS` only with `LARP_CARD_TIMES` on for the card-times line,
//! which takes (zeroes) its own counters every second. The two are separate so
//! neither line steals the other's figures.
//!
//! Two words are looser than they look. "Kept" is a **level at the frame the
//! line is written**, not a rate — the header's "per frame" is the drops' — so
//! the clause says "at the frame" and the kept bytes are printed against the
//! ceiling the store last computed (`Store::limit`): a reader need not redo the
//! budget arithmetic to see whether the store was full. That ceiling is `no
//! ceiling yet` until a trim has computed one — the store assigns it only once
//! it has a texture to keep, so a zero before then is "not measured", not "the
//! card reported no budget", and a *computed* zero (nothing may be kept) is
//! printed as a zero. "Dropped" is a rate: the drops since the last line, per
//! frame.
//!
//! MiB (`>> 20`), not the counts line's decimal MB: the ceiling is set and
//! reported in MiB (`LARP_KEPT_MIPS_MB`, `kept_limit`'s bounds, `kept_cap`'s
//! line), the kept bytes must compare with it on the line, and the card's own
//! figures in the release log (the budget, the target, the use) are MiB too.
//!
//! A drop always pays two relaxed adds into `DROPS_ALWAYS` (for the 5 s line)
//! and, while the card-times line wants them, one compare (`cardzones::times`,
//! a `OnceLock` load) plus two adds into `DROPS`; a second that draws neither
//! line builds no string and does not read the store. Nothing here reads a
//! clock: the store's figures are its own, already computed on the keep path.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// A kept texture left the store for its ceiling: counted, and its bytes.
static DROPS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The same drops for the unconditional 5 s release line ([`release_line`]):
/// counted in every build, so a default run can bin its dips by drops
/// without `LARP_CARD_TIMES` on. Kept apart from `DROPS` because the card-times
/// line takes (zeroes) its own counters every second.
static DROPS_ALWAYS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// MiB, as the line's figures are printed.
const MIB: f64 = 1_048_576.0;

/// The store's figures for one line: what it held at the frame and what it
/// dropped since the last line ([`line`]).
pub(crate) struct Figures {
    /// Kept textures, and their bytes: the level at the frame.
    pub(crate) kept: u64,
    pub(crate) bytes: u64,
    /// The kept-side ceiling the store last computed: `None` until a trim has
    /// computed one, because the store has kept nothing yet — which is not a
    /// ceiling of zero, the one a computed `kept_limit` of nothing gives, and
    /// the line prints the two differently.
    pub(crate) limit: Option<u64>,
    /// The drops since the last line, and their bytes.
    pub(crate) dropped: u64,
    pub(crate) dropped_bytes: u64,
}

/// Kept textures in the store at the frame: a count, not a byte figure.
/// Its own type because the pair was two `u64`s, and `Level { kept: bytes,
/// bytes: kept, .. }` compiled and printed "474 kept at the frame (4610 MiB
/// of a 512 MiB ceiling)" with every test green.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kept(pub(crate) u64);

/// The kept textures' bytes at the frame: a byte figure, not the count
/// ([`Kept`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bytes(pub(crate) u64);

/// What the store holds, as `crate::mips::Store` is read for the line
/// ([`line`]): a name per figure, and a type for each of the two that a
/// position alone could not tell apart. `Kept` and `Bytes` are distinct
/// types, so `Level { kept: bytes, bytes: kept, .. }` does not compile — the
/// swap the first form of this struct admitted, where both were `u64` and
/// every test passed on the wrong line. `limit` is `Option<u64>`: bytes, and
/// `None` until a trim has computed one, which is not a ceiling of zero (see
/// [`Figures::limit`]), so a bytes/limit swap does not compile either.
pub(crate) struct Level {
    /// Kept textures, and their bytes: the level at the frame.
    pub(crate) kept: Kept,
    pub(crate) bytes: Bytes,
    /// The ceiling the store last computed; see [`Figures::limit`].
    pub(crate) limit: Option<u64>,
}

/// Whether the figures are kept: the same switch as the card's time. A test
/// build may force it either way ([`set_on_for_test`]), as `texsend` does, so
/// a wiring test counts its own figures and nobody else's.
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
pub(crate) fn set_on_for_test(on: Option<bool>) {
    ON_TEST.store(
        match on {
            Some(true) => 1,
            Some(false) => 2,
            None => 0,
        },
        Relaxed,
    );
}

/// A clean slate for a test of the module's globals: the drops since the last
/// line and the switch. They outlive a test, so a test that does not do this
/// sees the last one's.
#[cfg(test)]
fn reset_for_test() {
    for slot in DROPS.each_ref() {
        slot.store(0, Relaxed);
    }
    for slot in DROPS_ALWAYS.each_ref() {
        slot.store(0, Relaxed);
    }
    ON_TEST.store(0, Relaxed);
}

/// A kept texture left the store for its ceiling, `bytes` of it
/// (`crate::mips`'s `Store::drop_oldest`): with the switch off, one compare
/// and the 5 s line's count; with it on, also the card-times line's count.
pub(crate) fn dropped(bytes: u64) {
    DROPS_ALWAYS[0].fetch_add(1, Relaxed);
    DROPS_ALWAYS[1].fetch_add(bytes, Relaxed);
    if on() {
        DROPS[0].fetch_add(1, Relaxed);
        DROPS[1].fetch_add(bytes, Relaxed);
    }
}

/// The drops since the last call — their count, their bytes — zeroed, for
/// the unconditional 5 s release line ([`release_line`]).
pub(crate) fn take_dropped_always() -> (u64, u64) {
    (DROPS_ALWAYS[0].swap(0, Relaxed), DROPS_ALWAYS[1].swap(0, Relaxed))
}

/// The drops since the last line — their count, their bytes — zeroed, so each
/// line counts its own. The two swaps are not one: a drop landing between them
/// skews one line by one drop, which the next line corrects (the counts line's
/// per-slot swaps have the same shape).
pub(crate) fn take_dropped() -> (u64, u64) {
    (DROPS[0].swap(0, Relaxed), DROPS[1].swap(0, Relaxed))
}

/// The line, behind `LARP_CARD_TIMES`; nothing at all when the switch is off —
/// `level` is what reads the store (it answers `kept`, `bytes`, `limit`), so it
/// does not run.
pub(crate) fn line(frames: f64, level: impl FnOnce() -> Level) -> String {
    if !on() {
        return String::new();
    }
    let Level { kept, bytes, limit } = level();
    let (dropped, dropped_bytes) = take_dropped();
    text(
        frames,
        crate::frame::current(),
        &Figures { kept: kept.0, bytes: bytes.0, limit, dropped, dropped_bytes },
    )
}

/// The unconditional 5 s release line (`crate::host`'s meter): the store's
/// level against its ceiling and the drops a frame since the last line, in
/// every build. Quiet only until the store has been touched (no kept texture,
/// no ceiling yet, no drop): before that there is nothing to say. `level`
/// returns the figures already read (`None`: no store exists yet).
pub(crate) fn release_line(frames: f64, level: impl FnOnce() -> Option<Level>) -> String {
    let Some(Level { kept, bytes, limit }) = level() else {
        return String::new();
    };
    let (dropped, dropped_bytes) = take_dropped_always();
    let figures = Figures { kept: kept.0, bytes: bytes.0, limit, dropped, dropped_bytes };
    if figures.kept == 0 && figures.dropped == 0 && figures.limit.is_none() {
        return String::new();
    }
    release_text(frames, crate::frame::current(), &figures)
}

/// The line [`line`] prints: pure, so the figures can be read without a run.
pub(crate) fn text(frames: f64, frame: u64, f: &Figures) -> String {
    let snippet = figures_text(frames, f);
    format!(
        "what the mip store held (LARP_CARD_TIMES), per frame over {frames:.0} frames, to frame {frame}: {snippet}"
    )
}

/// The unconditional 5 s release line: pure, so its figures can be read
/// without a run. No switch in its label; the frame count is the meter's
/// frames since its last 5 s line.
pub(crate) fn release_text(frames: f64, frame: u64, f: &Figures) -> String {
    let snippet = figures_text(frames, f);
    format!("  mip store since the last line, per frame over {frames:.0} frames, to frame {frame}: {snippet}")
}

/// The figures alone, shared by the card-times line and the unconditional
/// 5 s release line: kept at the frame against the ceiling, and the drops a
/// frame since the last line.
fn figures_text(frames: f64, f: &Figures) -> String {
    let mib = |bytes: u64| bytes >> 20;
    let dropped_a_frame = f.dropped as f64 / frames;
    let dropped_mib_a_frame = f.dropped_bytes as f64 / frames / MIB;
    // A ceiling of zero is one the store computed and means nothing may be
    // kept; no ceiling at all is the store having kept nothing yet, before any
    // trim could compute one. Only the second is "not measured".
    let ceiling = match f.limit {
        Some(limit) => format!(" of a {} MiB ceiling", mib(limit)),
        None => ", no ceiling yet".to_owned(),
    };
    format!(
        "{} kept at the frame ({} MiB{ceiling}), {dropped_a_frame:.2} dropped a frame \
         ({dropped_mib_a_frame:.2} MiB a frame)",
        f.kept,
        mib(f.bytes),
    )
}

/// The module's globals, clean for one test and clean again after it — panics
/// included — so no test's figures depend on the order the harness ran them in.
/// One test at a time on them. Module level because the drops are shared state:
/// `crate::mips`'s drop test charges the same counter, so it takes this guard
/// too.
#[cfg(test)]
pub(crate) struct Clean(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

#[cfg(test)]
impl Clean {
    pub(crate) fn take() -> Clean {
        static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        reset_for_test();
        Clean(one)
    }
}

#[cfg(test)]
impl Drop for Clean {
    fn drop(&mut self) {
        reset_for_test();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line names all four figures a reader needs to tell a full store from
    /// an empty one, over the frames it covers, with the units it means: kept
    /// against its ceiling so "full?" is readable off the line, and the drops
    /// per frame so a trim that ran is visible.
    #[test]
    fn store_text_gives_kept_dropped_and_the_ceiling_over_its_frames() {
        let figures =
            Figures { kept: 4610, bytes: 474 << 20, limit: Some(512 << 20), dropped: 12, dropped_bytes: 40 << 20 };
        let text = text(40.0, 3536, &figures);
        assert!(text.contains("4610 kept at the frame (474 MiB of a 512 MiB ceiling)"), "{text}");
        assert!(text.contains("0.30 dropped a frame (1.00 MiB a frame)"), "{text}");
        assert!(text.contains("per frame over 40 frames, to frame 3536"), "{text}");
        assert!(text.contains("LARP_CARD_TIMES"), "the line says the switch it needs: {text}");
    }

    /// A ceiling the store computed as zero and one it never computed are two
    /// facts, and the line tells them apart. `Store::limit` is assigned by a
    /// trim that had a texture to keep, so an untouched store prints `0 MiB of
    /// a 0 MiB ceiling` for a limit that was never computed — which reads as
    /// "the card reported no budget" and is not that.
    #[test]
    fn store_text_tells_a_computed_zero_ceiling_from_one_never_computed() {
        let computed_none = Figures { kept: 0, bytes: 0, limit: Some(0), dropped: 0, dropped_bytes: 0 };
        let at_zero = text(1.0, 5, &computed_none);
        assert!(at_zero.contains("0 kept at the frame (0 MiB of a 0 MiB ceiling)"), "{at_zero}");
        assert!(at_zero.contains("0.00 dropped a frame (0.00 MiB a frame)"), "{at_zero}");

        let never = Figures { kept: 0, bytes: 0, limit: None, dropped: 0, dropped_bytes: 0 };
        let untrimmed = text(1.0, 5, &never);
        assert!(untrimmed.contains("0 kept at the frame (0 MiB, no ceiling yet)"), "{untrimmed}");
        assert!(
            !untrimmed.contains("of a 0 MiB ceiling"),
            "a ceiling never computed is not a ceiling of zero: {untrimmed}"
        );
    }

    /// The store is read into a named [`Level`], so its three figures cannot be
    /// passed in the wrong order; the line puts each where it says.
    #[test]
    fn the_level_carries_the_stores_three_figures_by_name() {
        // `line` is the switch's, so a test that reads it must force the switch
        // on and take the slate — a test that only stubs `on` on a host harness
        // passes and this one does not (found by the Wine gate, 2026-12-11).
        let _clean = Clean::take();
        set_on_for_test(Some(true));
        let level = || Level { kept: Kept(4610), bytes: Bytes(474 << 20), limit: Some(512 << 20) };
        let text = line(40.0, level);
        assert!(text.contains("4610 kept at the frame (474 MiB of a 512 MiB ceiling)"), "{text}");
    }

    /// `Kept` and `Bytes` are two types and not one `u64` under two names. The
    /// swap `Level { kept: bytes, bytes: kept, .. }` compiles only while the two
    /// figures are one type, and the line it printed — "474 kept at the frame
    /// (4610 MiB of a 512 MiB ceiling)" — passed every other test. A test cannot
    /// write the swap and ask the compiler to refuse it; it can pin the property
    /// that makes the compiler refuse it, which this does (both were `u64`
    /// before the split, and their `TypeId`s would be equal again).
    #[test]
    fn kept_and_bytes_are_two_types_so_the_swap_cannot_compile() {
        assert_ne!(
            std::any::TypeId::of::<Kept>(),
            std::any::TypeId::of::<Bytes>(),
            "one type for both figures lets `Level {{ kept: bytes, bytes: kept, .. }}` compile"
        );
    }

    /// The line is the switch's (`LARP_CARD_TIMES`, forced either way here):
    /// off, a drop is not counted and the store is not even read — the switch
    /// costs a compare a drop and a second, nothing else; on, the same calls
    /// are on the line.
    #[test]
    fn the_store_line_is_empty_with_the_switch_off_and_the_figures_with_it() {
        let _clean = Clean::take();
        set_on_for_test(Some(false));
        assert!(!on(), "the test override is off; a latch here would make the phase below a lie");
        dropped(1 << 20);
        assert_eq!(take_dropped(), (0, 0), "no drop is counted with the switch off");
        let unread = || -> Level { panic!("the store is not read with the switch off") };
        assert_eq!(line(40.0, unread), "", "the switch off is no line");

        set_on_for_test(Some(true));
        assert!(on(), "the test override is on");
        dropped(1 << 20);
        dropped(3 << 20);
        let text = line(40.0, || Level { kept: Kept(4610), bytes: Bytes(474 << 20), limit: Some(512 << 20) });
        assert!(text.contains("4610 kept at the frame (474 MiB of a 512 MiB ceiling)"), "{text}");
        assert!(text.contains("0.05 dropped a frame (0.10 MiB a frame)"), "{text}");
        assert_eq!(take_dropped(), (0, 0), "a line takes the drops it printed, so the next counts its own");
        dropped(2 << 20);
        assert_eq!(take_dropped(), (1, 2 << 20), "the drops are counted with the switch on");
    }

    /// The unconditional 5 s release line carries the same figures without
    /// `LARP_CARD_TIMES`: a drop is counted with the switch off, the line
    /// prints MiB against the ceiling and drops a frame, and nothing is said
    /// before the store exists or has been touched.
    #[test]
    fn the_release_line_reports_the_store_in_every_build_and_only_once_touched() {
        let _clean = Clean::take();
        set_on_for_test(Some(false));
        let untouched = || Some(Level { kept: Kept(0), bytes: Bytes(0), limit: None });
        assert_eq!(release_line(50.0, || None), "", "no store yet: no line");
        assert_eq!(release_line(50.0, untouched), "", "untouched store: no line");

        dropped(1 << 20);
        dropped(3 << 20);
        assert_eq!(take_dropped(), (0, 0), "the card-times counters stay off with the switch off");
        let full = || Some(Level { kept: Kept(16_972), bytes: Bytes(1_938 << 20), limit: Some(2_048 << 20) });
        let text = release_line(50.0, full);
        assert!(
            text.starts_with("  mip store since the last line, per frame over 50 frames, to frame ")
                && text.ends_with(
                    ": 16972 kept at the frame (1938 MiB of a 2048 MiB ceiling), 0.04 dropped a frame (0.08 MiB a frame)"
                ),
            "{text}"
        );
        assert!(!text.contains("LARP_CARD_TIMES"), "the release line names no switch: {text}");
        assert_eq!(
            release_line(50.0, full).contains("0.00 dropped a frame"),
            true,
            "a line takes the drops it printed, so the next counts its own"
        );
        // A store at its ceiling with no drop in the window still says so.
        let still = release_text(
            50.0,
            123,
            &Figures { kept: 16_972, bytes: 1_972 << 20, limit: Some(2_048 << 20), dropped: 0, dropped_bytes: 0 },
        );
        assert!(
            still.starts_with("  mip store since the last line, per frame over 50 frames, to frame 123: ")
                && still.contains("16972 kept at the frame (1972 MiB of a 2048 MiB ceiling), 0.00 dropped a frame"),
            "{still}"
        );
    }
}
