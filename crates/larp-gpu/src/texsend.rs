//! What `Host::texture_send` made, per frame, in every build with the card's
//! time summed (`LARP_CARD_TIMES`): the textures and their megabytes, the
//! upload buffers, the megabytes copied into them, and the slots shown.
//!
//! The stall line says which of the send's four parts a stall was in
//! (`crate::submitzones`); these figures say whether that part was slow
//! because of a few big textures or thousands of small ones. Nothing is
//! counted with the switch off, and the line prints only when a send made
//! something worth naming.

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
        assert!(text.contains("per frame over 60 frames, to frame 4242"), "{text}");
        assert!(text.contains("LARP_CARD_TIMES"), "the line says the switch it needs: {text}");
    }

    /// A frame in which no send made anything has no line: an empty figure is
    /// not a finding, and the frame line already carries enough.
    #[test]
    fn counts_text_is_empty_when_nothing_was_made() {
        assert_eq!(text(60.0, 1, &[0; COUNTS]), "");
    }
}
