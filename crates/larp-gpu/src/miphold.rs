//! When a mip handle's exchange waits for a drain: a texture no drain has
//! sent never becomes the handle's entry, with or without an earlier entry.
//!
//! `texevents::handle_shows` inserts a handle's new texture as its registry
//! entry only once `Hosted::sent` is set, and `handle_sent` (called by
//! `Host::mips_send` after `set_sent`) makes it the entry. Until then it
//! waits in `Registry`'s `waiting` list. With `LARP_MIP_SEND_MAX` holding a
//! change's `Op::Shows` back from the drain, that wait can last more than one
//! submission: a slot showing nothing reads the creation-null record
//! (`Miss::Creation`), and a slot showing another texture is only made from
//! an entry whose copy the drain has already queued ahead of every list
//! after its write. A first change with no prior entry must wait as any
//! later one does; exposing the unsent texture as the entry let a slot made
//! at once (`SHOWED_OTHER`) read an unfilled, never-drained texture.

/// Whether `handle_shows` puts a texture with `sent` (the submission whose
/// drain first sent its copies, 0 before any) into `waiting` instead of
/// making it the handle's entry.
pub(crate) fn exchange_waits(sent: u64) -> bool {
    let _ = sent;
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsent_texture_waits_and_a_sent_one_does_not() {
        assert!(
            exchange_waits(0),
            "no drain has sent it: it waits, with or without an earlier entry"
        );
        for sent in [1, 2, 7, u64::MAX] {
            assert!(!exchange_waits(sent), "drained at submission {sent}");
        }
    }
}
