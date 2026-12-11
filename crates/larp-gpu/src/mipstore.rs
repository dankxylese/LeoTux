//! What the mip store held, per frame — tests first (the figures, their units and
//! the switch are implemented on top of these).
//!
//! The store (`crate::mips`, "Kept textures") is the one place a release run
//! can look to answer "was the store full when the send stalled?": its four
//! figures are kept textures and their bytes, and the textures it dropped for
//! its ceiling and their bytes. Every one of them is already computed on the
//! keep path; this module only carries the drops to the once-a-second line.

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
            Figures { kept: 4610, bytes: 474 << 20, limit: 512 << 20, dropped: 12, dropped_bytes: 40 << 20 };
        let text = text(40.0, 3536, &figures);
        assert!(text.contains("4610 kept at the frame (474 MiB of a 512 MiB ceiling)"), "{text}");
        assert!(text.contains("0.30 dropped a frame (1.00 MiB a frame)"), "{text}");
        assert!(text.contains("per frame over 40 frames, to frame 3536"), "{text}");
        assert!(text.contains("LARP_CARD_TIMES"), "the line says the switch it needs: {text}");
    }

    /// A store that holds nothing and drops nothing says so: with no budget
    /// the ceiling is zero and nothing may be kept, and that is the answer a
    /// run needs (not an empty line, which would read as "not measured").
    #[test]
    fn store_text_says_an_empty_store_and_a_zero_ceiling_plainly() {
        let text = text(1.0, 5, &Figures { kept: 0, bytes: 0, limit: 0, dropped: 0, dropped_bytes: 0 });
        assert!(text.contains("0 kept at the frame (0 MiB of a 0 MiB ceiling)"), "{text}");
        assert!(text.contains("0.00 dropped a frame (0.00 MiB a frame)"), "{text}");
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
        let unread = || -> (u64, u64, u64) { panic!("the store is not read with the switch off") };
        assert_eq!(line(40.0, unread), "", "the switch off is no line");

        set_on_for_test(Some(true));
        assert!(on(), "the test override is on");
        dropped(1 << 20);
        dropped(3 << 20);
        assert_eq!(take_dropped(), (2, 4 << 20), "the drops are counted with the switch on");
        let text = line(40.0, || (4610, 474 << 20, 512 << 20));
        assert!(text.contains("4610 kept at the frame (474 MiB of a 512 MiB ceiling)"), "{text}");
        assert!(text.contains("0.05 dropped a frame (0.10 MiB a frame)"), "{text}");
        assert_eq!(take_dropped(), (0, 0), "a line takes the drops it printed, so the next counts its own");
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
