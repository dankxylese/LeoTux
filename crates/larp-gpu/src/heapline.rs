//! The heap's buffer-view line, at INFO in every build under `LARP_HEAP_LINE=1`
//! (`docs/environment-variables.md`): what the heap pass picked and refreshed per frame,
//! and a gauge of the title slots holding a buffer view now.
//!
//! The line is a diagnostics build's DEBUG line otherwise (the report's cadence, every
//! five seconds). Its figures are two kinds and say which: `per frame` over the
//! report's stretch for what the passes did, `so far` for the event counters, and
//! `now` for the gauge — the length of the host view heaps' set of title slots that
//! hold a buffer view (`descriptor::buffer_slot_gauge`), a current value and not a
//! count of writes.

use std::ffi::OsStr;

/// Whether the heap line prints at INFO in every build (`LARP_HEAP_LINE=1`), read
/// once and kept: off, it is a diagnostics build's DEBUG line alone.
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = enabled_of(std::env::var_os("LARP_HEAP_LINE").as_deref());
        if on {
            tracing::info!(
                "heap line: heap buffer views picked by index print at INFO, in every build (LARP_HEAP_LINE=1): \
                 per frame over the line's stretch, with a gauge of title slots holding a buffer view now"
            );
        }
        on
    })
}

/// [`on`]'s reading of the variable's value: only `1` turns it on.
fn enabled_of(value: Option<&OsStr>) -> bool {
    value.is_some_and(|v| v == "1")
}

/// One heap line's figures.
pub(crate) struct Figures {
    /// Heap passes over the buffer views picked by index, a frame.
    pub picked: f64,
    /// Their milliseconds, a frame.
    pub picked_ms: f64,
    /// Buffer views looked at by them, a frame.
    pub picked_views: f64,
    /// Host copies refreshed for them, a frame.
    pub picked_copies: f64,
    /// Slots written with a placed texture view, since the start.
    pub placed: u64,
    /// Slots written with a view of a texture object, since the start.
    pub objects: u64,
    /// Buffer views left null as the host would refuse them, since the start.
    pub refused: u64,
    /// Heap stores or atomics through a slot a refusal guard would drop, so far.
    pub refused_writes: u32,
    /// Title slots of the host view heaps holding a buffer view now.
    pub held: usize,
    /// Title slots of the host view heaps now.
    pub title: usize,
}

/// The line's text.
pub(crate) fn text(f: &Figures) -> String {
    format!(
        "heap buffer views picked by index per frame: {:.1} passes, {:.1} ms, {:.0} buffer views looked at, \
         {:.0} host copies refreshed; title slots holding a buffer view now: {} of {}; texture slots written \
         so far: {} placed, {} of objects; buffer views left null as the host would refuse them, so far: {}; \
         heap stores or atomics through a slot the guard would refuse, so far: {}",
        f.picked, f.picked_ms, f.picked_views, f.picked_copies, f.held, f.title, f.placed, f.objects, f.refused,
        f.refused_writes
    )
}

/// Says one report's heap line: at INFO with [`on`], else at DEBUG where the build shows it.
pub(crate) fn line(f: &Figures) {
    if on() {
        tracing::info!("{}", text(f));
    } else if tracing::enabled!(tracing::Level::DEBUG) {
        tracing::debug!("{}", text(f));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn figures() -> Figures {
        Figures {
            picked: 2.5,
            picked_ms: 0.4,
            picked_views: 12.3,
            picked_copies: 1.2,
            placed: 4,
            objects: 1,
            refused: 0,
            refused_writes: 0,
            held: 7,
            title: 100,
        }
    }

    /// The line's gauge is the count of title slots holding a buffer view at the
    /// print, not a running total: `held` of `title` now.
    #[test]
    fn the_line_reads_the_slots_holding_a_buffer_view_as_a_gauge_now() {
        let text = text(&figures());
        assert!(
            text.contains("title slots holding a buffer view now: 7 of 100"),
            "{text}"
        );
        // The per-frame figures keep their unit and the event counters stay `so far`.
        assert!(text.contains("2.5 passes, 0.4 ms"), "{text}");
        assert!(text.contains("texture slots written so far: 4 placed, 1 of objects"), "{text}");
    }

    /// A zero gauge reads as a zero, not as an omitted clause.
    #[test]
    fn a_zero_gauge_prints_zero() {
        let mut f = figures();
        f.held = 0;
        let text = text(&f);
        assert!(text.contains("title slots holding a buffer view now: 0 of 100"), "{text}");
    }

    /// Only `1` turns the switch on; unset and every other word leave the line at DEBUG.
    #[test]
    fn larp_heap_line_takes_only_one_as_on() {
        assert!(enabled_of(Some(OsStr::new("1"))));
        for off in [None, Some(""), Some("0"), Some("off"), Some("true"), Some(" 1 ")] {
            assert!(!enabled_of(off.map(OsStr::new)), "{off:?}");
        }
    }
}
