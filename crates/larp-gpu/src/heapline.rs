//! The heap's buffer-view line, at INFO in every build under `LARP_HEAP_LINE=1`
//! (`docs/environment-variables.md`): what the heap pass picked and refreshed per frame,
//! and a gauge of the title slots holding a buffer view now.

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
