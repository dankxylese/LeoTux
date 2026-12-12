//! What a texture copy pays, in bytes, and what of it nothing owes.
//!
//! A copy into a texture is made from a *placed footprint* of a staging
//! buffer, and the driver fixes two things about that layout: a row's pitch is
//! the row's own bytes rounded up to `D3D12_TEXTURE_DATA_PITCH_ALIGNMENT`
//! (256), and a footprint starts on `D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT`
//! (512). Both are the API's, not ours: a tighter pitch is not a copy the
//! driver accepts, and a footprint off the 512 grid is not one it will read.
//! What our own correctness adds is the block row: a level of a
//! block-compressed format is stored, and detiled, in whole blocks, so a 2×2
//! level is four rows of one block and a level's height is a multiple of the
//! block's.
//!
//! So the bytes one copy lays out are
//!
//! ```text
//!   laid  = sum over levels of pitch(row bytes) × rows × depth, each
//!           footprint starting on a 512-byte boundary, and
//!   tight = sum over levels of row bytes × rows × depth,
//! ```
//!
//! and `laid - tight` is the padding. Which of it is owed:
//!
//! - **pitch rounding**: required (the API's) — and nothing at all for a level
//!   whose row is already a multiple of 256, which is every level of every
//!   texture at least 256 texels wide in an 8-bit format or 128 in a
//!   block-compressed one. It is a chain's small mips that pay it, not its
//!   body: a 1024-square BC1 chain lays out 1.01 bytes for each of its own
//!   (the test `a_1024_square_bc1_chain_pads_by_under_one_percent`).
//! - **block rows**: required (the format's, and our detiling's).
//! - **the 512-byte start of a footprint**: required (the API's), at most 511
//!   bytes a level.
//! - **a copy of levels the same submission already copied**: owed to
//!   nothing. That is the slack, and [`superseded`] is where it is found.
//!
//! The arithmetic is pure — no device, no resource, no global — so it can be
//! read and tested without a run. What one run laid out is
//! `crate::texsend`'s line, which prints the driver's bytes against the
//! levels' own (`crate::texsend::text`).
//!
//! Two of the three sites that stage a copy keep their own figures: the
//! footprints and their offsets are the driver's (`GetCopyableFootprints`,
//! `n` and `Offset`), and only the levels' own bytes — which it does not
//! return — are taken from [`Level::tight`]. [`plan`] and the rest of the
//! model are a *check* on those two walks, which is why nothing in a build
//! calls them: the tests are the proof, and a run is the figure.

/// `D3D12_TEXTURE_DATA_PITCH_ALIGNMENT`: a placed footprint's `RowPitch` is a
/// level's row bytes rounded up to this.
pub(crate) const PITCH: u64 = 256;

/// `D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT`: every placed footprint starts on
/// this, and so does every subresource of one staging buffer.
pub(crate) const PLACEMENT: u64 = 512;

/// One subresource as a copy lays it out: its rows (block rows for a
/// block-compressed format), a row's bytes with no padding
/// (`GetCopyableFootprints`' `pRowSizeInBytes`), and its depth slices.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Level {
    pub(crate) rows: u32,
    pub(crate) row_bytes: u64,
    pub(crate) depth: u32,
}

impl Level {
    /// The pitch the driver lays the level's rows at: the row rounded up to
    /// [`PITCH`], and never less than one row.
    #[allow(dead_code)] // the model: `plan` and the tests read it
    pub(crate) fn pitch(&self) -> u64 {
        self.row_bytes.next_multiple_of(PITCH).max(PITCH)
    }

    /// The bytes the copy lays out for it: its pitch, its rows, its depth.
    #[allow(dead_code)] // the model: `plan` and the tests read it
    pub(crate) fn laid(&self) -> u64 {
        self.pitch() * u64::from(self.rows) * u64::from(self.depth)
    }

    /// The level's own bytes: its rows by its row, with no padding.
    pub(crate) fn tight(&self) -> u64 {
        self.row_bytes * u64::from(self.rows) * u64::from(self.depth)
    }

    /// The bytes it pays and needs nothing for: its pitch padding.
    #[allow(dead_code)] // the model the tests and the record read; the sites use the driver's own numbers
    pub(crate) fn pad(&self) -> u64 {
        self.laid() - self.tight()
    }

    /// Whether its rows are already the driver's pitch: a level whose row is
    /// a multiple of [`PITCH`] is laid out exactly as it lies.
    #[allow(dead_code)] // as `pad` above
    pub(crate) fn exact(&self) -> bool {
        self.row_bytes % PITCH == 0
    }
}

/// Where the levels of one staging buffer go: each footprint's start, the
/// buffer's bytes as the driver lays them out, and the levels' own.
#[derive(Debug, Default)]
#[allow(dead_code)] // the model: the tests and the record read it (the sites use the driver's numbers)
pub(crate) struct Plan {
    pub(crate) offsets: Vec<u64>,
    pub(crate) laid: u64,
    pub(crate) tight: u64,
}

impl Plan {
    /// The bytes laid out for each byte of levels: 1.0 pads nothing.
    #[allow(dead_code)] // as `Level::pad`: `crate::texsend` divides the line's own two counts
    pub(crate) fn per_tight(&self) -> f64 {
        laid_per_tight(self.laid, self.tight)
    }
}

/// The walk `crate::mips::detile` and `crate::texevents`' footprints make when
/// they cut one staging buffer into per-subresource footprints: each level on
/// [`PLACEMENT`], the first at 0.
#[allow(dead_code)] // as `Plan`: a check on the two staging sites, not a second implementation of them
pub(crate) fn plan(levels: &[Level]) -> Plan {
    let mut plan = Plan { offsets: Vec::with_capacity(levels.len()), laid: 0, tight: 0 };
    for level in levels {
        // (A footprint starts on the placement alignment; the first at 0.)
        plan.laid = plan.laid.next_multiple_of(PLACEMENT);
        plan.offsets.push(plan.laid);
        plan.laid += level.laid();
        plan.tight += level.tight();
    }
    plan
}

/// The bytes laid out for each byte of levels: 1.0 is a copy that pads
/// nothing, and 0.0 where there are no levels to lay out (nothing is made of
/// nothing, and a ratio of it would read as a figure).
pub(crate) fn laid_per_tight(laid: u64, tight: u64) -> f64 {
    if tight == 0 {
        return 0.0;
    }
    laid as f64 / tight as f64
}

/// Which of one drain's uploads copy nothing a later upload in the same drain
/// does not: of each run of uploads into the same destination texture with the
/// same layout, all but the last.
///
/// `ids` is (texture, layout, has bytes) per upload, in the drain's order —
/// the two pointers identify a host texture and the layout its levels are
/// staged in, and the same pair means the same destination subresources with
/// the same parts. Two such copies are recorded one after the other in one
/// list, from the same title memory, the later read at a later time: the
/// destination ends with the later one's bytes either way, so the earlier
/// copy is work the submission does and the frame pays for and nothing reads.
///
/// An upload with no bytes (its memory was released before it was read)
/// neither supersedes an earlier one nor is superseded: a copy is skipped only
/// where a later copy of the same parts replaces it (fail-closed).
pub(crate) fn superseded(ids: &[(usize, usize, bool)]) -> Vec<bool> {
    let mut superseded = vec![false; ids.len()];
    let mut last: std::collections::HashMap<(usize, usize), usize> = std::collections::HashMap::new();
    for (i, &(texture, layout, has)) in ids.iter().enumerate() {
        if !has {
            continue;
        }
        if let Some(&earlier) = last.get(&(texture, layout)) {
            superseded[earlier] = true;
        }
        last.insert((texture, layout), i);
    }
    superseded
}

/// Whether a drain skips the copies a later upload of the same texture in the
/// same drain covers whole (`LARP_TEX_DEDUPE=1`).
///
/// Off by default. What it changes is what the driver is told to copy, and a
/// mistake in it is a stale level on the card rather than a slow one — so it
/// is an arm to be measured against the line's own figures
/// (`crate::texsend`: copies and bytes copied, and the levels' own bytes
/// beside them), not a default. The rule it applies is [`superseded`], which
/// only ever drops a copy a later copy in the same list replaces.
pub(crate) fn dedupe() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = asked(std::env::var("LARP_TEX_DEDUPE").ok().as_deref());
        if on {
            tracing::info!("texture copies: a drain skips the copies a later upload of the same texture covers (LARP_TEX_DEDUPE)");
        }
        on
    })
}

/// Whether [`dedupe`]'s switch is asked for: `1`, `on`, `yes` or `true`, in any
/// case and around spaces. Anything else — unset, empty, `0`, `off`, a word it
/// does not know — leaves the default, because a switch that drops copies is
/// not turned on by a typo.
fn asked(value: Option<&str>) -> bool {
    matches!(value.map(str::trim).map(str::to_ascii_lowercase).as_deref(), Some("1" | "on" | "yes" | "true"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A level of a BC1 texture (eight bytes a 4×4 block): its rows are block
    /// rows and its row's bytes are the blocks' bytes.
    fn bc1(width: u32, height: u32) -> Level {
        Level { rows: height.div_ceil(4).max(1), row_bytes: u64::from(width.div_ceil(4).max(1)) * 8, depth: 1 }
    }

    /// A level of an 8-bit single-channel texture: a row is a texel a byte.
    fn r8(width: u32, height: u32) -> Level {
        Level { rows: height.max(1), row_bytes: u64::from(width.max(1)), depth: 1 }
    }

    /// A whole mip chain, level 0 to 1×1, as one texture's copy lays it out.
    fn chain(top: u32, level: fn(u32, u32) -> Level) -> Vec<Level> {
        let mut levels = Vec::new();
        let mut side = top;
        while side >= 1 {
            levels.push(level(side, side));
            if side == 1 {
                break;
            }
            side /= 2;
        }
        levels
    }

    /// A level whose row is already 256 bytes pays no pitch padding at all:
    /// this is the body of every texture wide enough to have one.
    #[test]
    fn a_row_that_is_already_the_pitch_pays_nothing() {
        let level = bc1(1024, 1024);
        assert_eq!(level.pitch(), 2048, "256 blocks of 8 bytes a row");
        assert_eq!(level.laid(), 524_288, "2048 a row by 256 rows");
        assert_eq!(level.tight(), 524_288, "the same bytes with no padding");
        assert_eq!(level.pad(), 0);
        assert!(level.exact());
    }

    /// One block is laid out as a whole 256-byte row: the smallest level of
    /// any block-compressed chain pays 32 times its own bytes, and 248 bytes.
    #[test]
    fn a_one_block_level_is_laid_out_as_a_256_byte_row() {
        let level = bc1(1, 1);
        assert_eq!(level.pitch(), 256);
        assert_eq!(level.laid(), 256);
        assert_eq!(level.tight(), 8);
        assert_eq!(level.pad(), 248);
        assert!(!level.exact());
        assert_eq!(level.laid() / level.tight(), 32);
    }

    /// A depth slice multiplies both sides: it adds no padding of its own, so a
    /// volume's depth is not a source of it.
    #[test]
    fn depth_multiplies_the_levels_own_bytes_and_its_pitch_alike() {
        let level = Level { rows: 4, row_bytes: 256, depth: 6 };
        assert_eq!(level.laid(), 6 * 4 * 256);
        assert_eq!(level.tight(), level.laid());
        let padded = Level { rows: 4, row_bytes: 100, depth: 6 };
        assert_eq!(padded.pad(), 6 * 4 * (256 - 100), "the pitch's padding is per row, per slice");
    }

    /// Between two levels the buffer holds, the gap to the next footprint's
    /// 512-byte start is the driver's, and the plan counts it: the level before
    /// it pays it, not the level itself.
    #[test]
    fn the_gap_to_the_next_footprint_is_counted_and_is_the_apis() {
        let plan = plan(&[Level { rows: 1, row_bytes: 8, depth: 1 }, Level { rows: 1, row_bytes: 8, depth: 1 }]);
        assert_eq!(plan.offsets, vec![0, 512], "the second footprint starts on the placement alignment");
        assert_eq!(plan.laid, 512 + 256, "256 of level and 256 of gap for the first, 256 for the second");
        assert_eq!(plan.tight, 16);
        assert_eq!(plan.laid - plan.tight, 752, "248 of pitch and 504 of gap, of which the API requires all");
    }

    /// The chain of a texture wide enough to have a body: under one percent of
    /// what it lays out is padding, so a frame's padding cannot be what a
    /// several-times figure counts.
    #[test]
    fn a_1024_square_bc1_chain_pads_by_under_one_percent() {
        let plan = plan(&chain(1024, bc1));
        assert!(
            plan.per_tight() > 1.0 && plan.per_tight() < 1.02,
            "{} bytes laid out for {} of levels: {}",
            plan.laid,
            plan.tight,
            plan.per_tight()
        );
    }

    /// A narrow uncompressed texture pays the pitch on every row it has, at
    /// every level: 64 texels of R8 is a 64-byte row laid out as 256, and the
    /// chain settles at about six times its own bytes. This is the worst case
    /// a real texture reaches, and it is a small one (5 KB of levels).
    #[test]
    fn a_64_square_r8_chain_pays_the_pitch_on_every_row() {
        let plan = plan(&chain(64, r8));
        let ratio = plan.per_tight();
        assert!(ratio > 5.0 && ratio < 6.5, "{} for {}: {ratio}", plan.laid, plan.tight);
        assert!(!r8(64, 64).exact(), "a 64-byte row is not the driver's pitch");
        assert!(r8(256, 256).exact(), "a 256-byte row is");
    }

    /// A chain topping out at 256 texels — 87 KB of levels, an eighth of a
    /// megabyte — stays under three halves even in the format that pays the
    /// most. The bound the record's arithmetic rests on: a texture large enough
    /// to carry a frame's bytes cannot pad them several times over.
    #[test]
    fn a_chain_topping_out_at_256_texels_stays_under_three_halves() {
        let plan = plan(&chain(256, r8));
        assert!(plan.per_tight() < 1.51, "{} bytes laid out for {} of levels: {}", plan.laid, plan.tight, plan.per_tight());
        assert!(plan.tight > 80_000, "a chain this size is {} bytes of levels", plan.tight);
    }

    /// Laid out is never less than the levels' own bytes, and every footprint
    /// starts on the placement alignment — the two invariants the walk must
    /// hold for every shape, however odd.
    #[test]
    fn no_plan_lays_out_fewer_bytes_than_its_levels_and_every_offset_is_the_apis() {
        for width in [1u32, 2, 3, 4, 7, 8, 15, 16, 63, 64, 127, 128, 255, 256, 300, 512, 1024, 2048] {
            for level in [bc1, r8] {
                let plan = plan(&chain(width, level));
                assert!(plan.laid >= plan.tight, "{width}: {} laid out for {}", plan.laid, plan.tight);
                assert_eq!(plan.offsets.len(), chain(width, level).len());
                assert!(plan.offsets.iter().all(|offset| offset % PLACEMENT == 0), "{width}: {:?}", plan.offsets);
                assert!(plan.offsets.windows(2).all(|pair| pair[0] < pair[1]), "{width}: {:?}", plan.offsets);
            }
        }
    }

    /// Nothing laid out for nothing is a ratio of zero, not of one: an empty
    /// plan must not read as a copy that pads nothing.
    #[test]
    fn an_empty_plan_has_no_ratio() {
        assert_eq!(laid_per_tight(0, 0), 0.0);
        assert_eq!(plan(&[]).per_tight(), 0.0);
        assert_eq!(laid_per_tight(512, 256), 2.0);
    }

    /// The copies one drain can skip: a later upload of the same texture in the
    /// same layout covers the earlier one whole — same destination
    /// subresources, same parts, read from the same memory at a later time.
    #[test]
    fn a_later_upload_of_the_same_texture_and_layout_supersedes_the_earlier() {
        assert_eq!(superseded(&[(7, 11, true), (7, 11, true)]), vec![true, false]);
        assert_eq!(superseded(&[(7, 11, true)]), vec![false], "one upload supersedes nothing");
        assert_eq!(superseded(&[]), Vec::<bool>::new());
    }

    /// Another texture, or the same one in another layout, covers nothing: the
    /// parts differ, so both copies stay.
    #[test]
    fn another_texture_or_another_layout_supersedes_nothing() {
        assert_eq!(superseded(&[(7, 11, true), (7, 12, true)]), vec![false, false]);
        assert_eq!(superseded(&[(7, 11, true), (8, 11, true)]), vec![false, false]);
    }

    /// Three uploads of one texture leave the last, and two textures interleaved
    /// leave one each: the rule is per texture and layout, not per drain.
    #[test]
    fn only_the_last_of_each_run_survives() {
        assert_eq!(superseded(&[(7, 11, true), (7, 11, true), (7, 11, true)]), vec![true, true, false]);
        assert_eq!(
            superseded(&[(7, 11, true), (8, 11, true), (7, 11, true), (8, 11, true)]),
            vec![true, true, false, false]
        );
    }

    /// An upload whose bytes were never read supersedes nothing and is
    /// superseded by nothing: with no bytes to copy it covers no level, and a
    /// copy is dropped only where a later copy of the same parts replaces it.
    #[test]
    fn an_upload_with_no_bytes_neither_supersedes_nor_is_superseded() {
        assert_eq!(superseded(&[(7, 11, true), (7, 11, false)]), vec![false, false]);
        assert_eq!(superseded(&[(7, 11, false), (7, 11, true)]), vec![false, false]);
    }

    /// The switch is a word the owner sets, and a typo is not it.
    #[test]
    fn the_switch_is_on_only_for_the_words_it_names() {
        for on in ["1", "on", "ON", " yes ", "True"] {
            assert!(asked(Some(on)), "{on:?} is the switch");
        }
        for off in [None, Some(""), Some("0"), Some("off"), Some("no"), Some("ture")] {
            assert!(!asked(off), "{off:?} leaves the default");
        }
    }
}
