//! The mesh count report buffer's layout and reader (`LARP_MESH_EXACT=report`
//! or `verify`, [`super::meshexact`]).
//!
//! A shader under those modes adds, thread 0 of each mesh workgroup, its own
//! counts to the buffer the host shows at
//! [`super::shader::mesh_report_slot`] (`larp-gpu`'s `meshreport` binds it):
//! bucket `group id & (MESH_REPORT_BUCKETS - 1)`, one dword per cell of
//! [`super::shader::mesh_report_cell`], a wrapping u32 sum each. The host
//! folds the buckets into one sum per cell ([`fold`]), clears what it read
//! ([`clear`]), and in verify takes the must-be-zero cells as its verdict
//! ([`verdict`]). This module holds the layout, the arithmetic and the
//! line's words only: no device, so the reader is tested on the host and
//! shared with `larp-gpu`.

use super::meshexact::MeshExact;
use super::shader::{MESH_REPORT_BUCKETS, MESH_REPORT_DWORDS, mesh_report_cell as cell};

/// Dwords of the whole report buffer: one bucket per [`MESH_REPORT_BUCKETS`].
pub const DWORDS: usize = MESH_REPORT_BUCKETS as usize * MESH_REPORT_DWORDS as usize;
/// Bytes of the whole report buffer.
pub const BYTES: u64 = DWORDS as u64 * 4;
/// Cells of a bucket in use ([`cell::USED`]): the dwords past them stay zero.
pub const CELLS: usize = cell::USED as usize;

/// The bucket group `group` adds to (`group id & (MESH_REPORT_BUCKETS - 1)`),
/// as `Lower::mesh_report_at` computes it.
pub const fn bucket(group: u32) -> u32 {
    group & (MESH_REPORT_BUCKETS - 1)
}

/// The dword index of `cell` in `bucket` in a buffer of [`DWORDS`] dwords:
/// `bucket * MESH_REPORT_DWORDS + cell`; `None` past either bound. This is
/// the shader's own addressing: `base = bucket * (MESH_REPORT_DWORDS * 4)`
/// bytes, the cell at `base + cell * 4`.
pub const fn offset(bucket: u32, cell: u32) -> Option<usize> {
    if bucket < MESH_REPORT_BUCKETS && cell < MESH_REPORT_DWORDS {
        Some(bucket as usize * MESH_REPORT_DWORDS as usize + cell as usize)
    } else {
        None
    }
}

/// The report's cells folded over every bucket: one sum per cell. Each cell
/// is a wrapping u32 sum in the buffer, folded into u64 here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sums {
    /// Groups of programs with a count plan, thread 0 of each.
    pub groups: u64,
    /// The programs' own vertex counts (clamped to the declared maximum).
    pub vertices: u64,
    /// The declared maximum vertex counts (what the host is told today).
    pub vertices_declared: u64,
    /// The programs' own primitive counts (clamped).
    pub primitives: u64,
    /// The declared maximum primitive counts.
    pub primitives_declared: u64,
    /// Verify: a count above the declared maximum before the clamp.
    pub over_max: u64,
    /// Verify: a host wave whose lanes hold different counts.
    pub unequal: u64,
    /// Verify: a lane at or past the primitive count exported a primitive that is not culled.
    pub cut_primitives: u64,
    /// Verify: a lane at or past the vertex count exported a position.
    pub cut_vertices: u64,
    /// Verify: a primitive that is not culled names a vertex at or past the vertex count.
    pub cut_indices: u64,
    /// Groups of mesh programs without a count plan (the fallback class).
    pub fallback_groups: u64,
}

impl Sums {
    /// Every cell zero.
    pub const ZERO: Sums = Sums {
        groups: 0,
        vertices: 0,
        vertices_declared: 0,
        primitives: 0,
        primitives_declared: 0,
        over_max: 0,
        unequal: 0,
        cut_primitives: 0,
        cut_vertices: 0,
        cut_indices: 0,
        fallback_groups: 0,
    };

    /// No cell has a nonzero sum.
    pub fn is_zero(&self) -> bool {
        *self == Sums::ZERO
    }

    /// Adds `other`'s cells into `self`'s (the running total since the start).
    pub fn add(&mut self, other: &Sums) {
        self.groups += other.groups;
        self.vertices += other.vertices;
        self.vertices_declared += other.vertices_declared;
        self.primitives += other.primitives;
        self.primitives_declared += other.primitives_declared;
        self.over_max += other.over_max;
        self.unequal += other.unequal;
        self.cut_primitives += other.cut_primitives;
        self.cut_vertices += other.cut_vertices;
        self.cut_indices += other.cut_indices;
        self.fallback_groups += other.fallback_groups;
    }
}

impl Default for Sums {
    fn default() -> Self {
        Sums::ZERO
    }
}

/// Folds a report buffer's dwords (of [`DWORDS`]; a shorter slice reads what
/// it has) into one sum per cell: the buckets only keep concurrent groups'
/// atomics apart.
pub fn fold(dwords: &[u32]) -> Sums {
    let mut sums = Sums::ZERO;
    for bucket in 0..MESH_REPORT_BUCKETS {
        let base = bucket as usize * MESH_REPORT_DWORDS as usize;
        let Some(b) = dwords.get(base..base + MESH_REPORT_DWORDS as usize) else {
            break;
        };
        let c = |cell: u32| u64::from(b[cell as usize]);
        sums.groups += c(cell::GROUPS);
        sums.vertices += c(cell::VERTICES);
        sums.vertices_declared += c(cell::VERTICES_DECLARED);
        sums.primitives += c(cell::PRIMITIVES);
        sums.primitives_declared += c(cell::PRIMITIVES_DECLARED);
        sums.over_max += c(cell::OVER_MAX);
        sums.unequal += c(cell::UNEQUAL);
        sums.cut_primitives += c(cell::CUT_PRIMITIVES);
        sums.cut_vertices += c(cell::CUT_VERTICES);
        sums.cut_indices += c(cell::CUT_INDICES);
        sums.fallback_groups += c(cell::FALLBACK_GROUPS);
    }
    sums
}

/// Zeroes a report buffer's dwords after its sums were read, so the next
/// stretch's sums are its own. Shaders may add in the same instant as the
/// read or the clear: a group's add then can be lost from that stretch's
/// line (the buffer's cells are sums, not per-group slots).
pub fn clear(dwords: &mut [u32]) {
    dwords.fill(0);
}

/// Verify's verdict over folded sums: the counters that must be zero — a
/// count above the declared maximum before the clamp (`over_max`), lanes of
/// a host wave with different counts (`unequal`), a position or primitive
/// exported past the counts (`cut_vertices`, `cut_primitives`) or a
/// primitive naming such a vertex (`cut_indices`) — and two sums the
/// lowering cannot produce: a clamped count above its declared maximum (a
/// torn read, or another program's write).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verdict {
    /// The cells that are not zero, by name and sum.
    pub mismatches: Vec<(&'static str, u64)>,
}

impl Verdict {
    /// Nothing mismatched.
    pub fn clean(&self) -> bool {
        self.mismatches.is_empty()
    }
}

/// Verify's verdict over `sums`.
pub fn verdict(sums: &Sums) -> Verdict {
    let mut mismatches: Vec<(&'static str, u64)> = Vec::new();
    for (name, n) in [
        ("over_max", sums.over_max),
        ("unequal", sums.unequal),
        ("cut_vertices", sums.cut_vertices),
        ("cut_primitives", sums.cut_primitives),
        ("cut_indices", sums.cut_indices),
    ] {
        if n != 0 {
            mismatches.push((name, n));
        }
    }
    if sums.vertices > sums.vertices_declared {
        mismatches.push(("vertices_above_declared", sums.vertices - sums.vertices_declared));
    }
    if sums.primitives > sums.primitives_declared {
        mismatches.push(("primitives_above_declared", sums.primitives - sums.primitives_declared));
    }
    Verdict { mismatches }
}

/// The report line for one stretch and the running total since the start,
/// in `mode` (`report` or `verify`): groups, the counts against the declared
/// maxima, the fallback groups; in verify, the verdict over the total (the
/// must-be-zero cells: `clean`, or `MISMATCHED` with them named). `None`
/// for a mode that does not write the buffer, or with both sums zero.
pub fn line(stretch: &Sums, total: &Sums, mode: MeshExact) -> Option<String> {
    if !mode.counts() {
        return None;
    }
    if stretch.is_zero() && total.is_zero() {
        return None;
    }
    let share = |n: u64, d: u64| {
        if d == 0 {
            "no declared".to_owned()
        } else {
            format!("{:.1}%", 100.0 * n as f64 / d as f64)
        }
    };
    let counts = |s: &Sums| {
        format!(
            "groups {}, vertices {} of declared {} ({}), primitives {} of declared {} ({}), fallback groups {}",
            s.groups,
            s.vertices,
            s.vertices_declared,
            share(s.vertices, s.vertices_declared),
            s.primitives,
            s.primitives_declared,
            share(s.primitives, s.primitives_declared),
            s.fallback_groups
        )
    };
    let mut line = format!(
        "mesh count report (LARP_MESH_EXACT={}): since the last line: {}; since the start: {}",
        mode.name(),
        counts(stretch),
        counts(total)
    );
    if mode == MeshExact::Verify {
        let v = verdict(total);
        if v.clean() {
            line.push_str("; verify clean (must-be-zero all 0)");
        } else {
            let shown: Vec<String> =
                v.mismatches.iter().map(|(name, n)| format!("{name} {n}")).collect();
            line.push_str(&format!("; verify MISMATCHED (must be zero): {}", shown.join(", ")));
        }
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::super::shader::{MESH_REPORT_BUCKETS, MESH_REPORT_DWORDS, mesh_report_cell as cell};
    use super::{BYTES, CELLS, DWORDS, Sums, bucket, clear, fold, line, offset, verdict};
    use super::super::meshexact::MeshExact;

    /// The buffer is the buckets times the dwords of one, every used cell of
    /// every bucket lies inside it and none shares a dword, and the bucket
    /// is the group id's low bits.
    #[test]
    fn the_report_buffer_is_the_buckets_times_the_dwords_of_one() {
        assert_eq!(MESH_REPORT_BUCKETS, 64);
        assert_eq!(MESH_REPORT_DWORDS, 16);
        assert_eq!(DWORDS, 64 * 16);
        assert_eq!(BYTES, 1024 * 4);
        assert_eq!(CELLS, cell::USED as usize);
        assert!(CELLS <= MESH_REPORT_DWORDS as usize, "the cells in use fit a bucket");
        let mut seen = std::collections::BTreeSet::new();
        for b in 0..MESH_REPORT_BUCKETS {
            for c in 0..cell::USED {
                let at = offset(b, c).expect("a cell in the buffer");
                assert!(at < DWORDS);
                assert!(seen.insert(at), "cell {c} of bucket {b} shares dword {at}");
            }
        }
        assert_eq!(seen.len(), MESH_REPORT_BUCKETS as usize * CELLS);
        assert_eq!(offset(MESH_REPORT_BUCKETS, 0), None);
        assert_eq!(offset(0, MESH_REPORT_DWORDS), None);
        for g in [0u32, 1, 63, 64, 65, 127, 128, u32::MAX] {
            assert_eq!(bucket(g), g & 63);
            assert!(bucket(g) < MESH_REPORT_BUCKETS);
        }
    }

    /// The reader's dword indices are the shader's own addressing
    /// (`emit::lower::mesh_report_at` and `mesh_add`).
    #[test]
    fn the_layout_is_the_shaders_addressing() {
        for (group, cell_at) in [
            (0u32, cell::GROUPS),
            (64, cell::VERTICES),
            (65 + 62, cell::UNEQUAL),
            (7, cell::FALLBACK_GROUPS),
        ] {
            let base = (group & (MESH_REPORT_BUCKETS - 1)) * (MESH_REPORT_DWORDS * 4);
            let at = base + cell_at * 4;
            assert_eq!(
                offset(bucket(group), cell_at),
                Some((at / 4) as usize),
                "group {group} cell {cell_at}"
            );
        }
    }

    /// Folding adds each bucket's cells and reads none of the unused dwords.
    #[test]
    fn folding_adds_every_buckets_cell_and_ignores_the_unused() {
        let mut dwords = vec![0u32; DWORDS];
        let put = |d: &mut [u32], b: u32, c: u32, n: u32| {
            let at = offset(b, c).expect("a cell in the buffer");
            d[at] = d[at].wrapping_add(n);
        };
        put(&mut dwords, 3, cell::GROUPS, 1);
        put(&mut dwords, 3, cell::VERTICES, 10);
        put(&mut dwords, 3, cell::VERTICES_DECLARED, 16);
        put(&mut dwords, 3, cell::PRIMITIVES, 2);
        put(&mut dwords, 3, cell::PRIMITIVES_DECLARED, 4);
        put(&mut dwords, 63, cell::GROUPS, 2);
        put(&mut dwords, 63, cell::VERTICES, 6);
        put(&mut dwords, 63, cell::VERTICES_DECLARED, 8);
        put(&mut dwords, 63, cell::PRIMITIVES, 3);
        put(&mut dwords, 63, cell::PRIMITIVES_DECLARED, 7);
        // A wrapping sum in one bucket folds as its wrapped value.
        put(&mut dwords, 16, cell::VERTICES, u32::MAX);
        put(&mut dwords, 16, cell::VERTICES, 3);
        // An unused dword: read by no cell.
        dwords[offset(3, cell::USED).expect("in the bucket")] = 1234;
        let s = fold(&dwords);
        assert_eq!(s.groups, 3);
        assert_eq!(s.vertices, 10 + 6 + 2);
        assert_eq!(s.vertices_declared, 24);
        assert_eq!(s.primitives, 5);
        assert_eq!(s.primitives_declared, 11);
        assert_eq!(s.fallback_groups, 0);
        assert_eq!(s.over_max + s.unequal + s.cut_vertices + s.cut_primitives + s.cut_indices, 0);
    }

    /// Clearing zeroes the whole buffer; a cleared buffer folds to zero.
    #[test]
    fn clearing_zeroes_the_whole_buffer() {
        let mut dwords = vec![u32::MAX; DWORDS];
        clear(&mut dwords);
        assert!(dwords.iter().all(|&d| d == 0));
        assert!(fold(&dwords).is_zero());
        // A shorter slice clears what it has.
        let mut short = vec![7u32; 3];
        clear(&mut short);
        assert_eq!(short, vec![0; 3]);
    }

    /// Verify is clean with the must-be-zero cells zero, and names each that
    /// is not: the four counters first, then the two sums the lowering
    /// cannot produce.
    #[test]
    fn verify_is_clean_at_the_counters_zero_and_names_what_is_not() {
        let clean = Sums {
            groups: 4,
            vertices: 40,
            vertices_declared: 64,
            primitives: 12,
            primitives_declared: 32,
            ..Sums::ZERO
        };
        assert!(verdict(&clean).clean());
        assert_eq!(verdict(&clean).mismatches, Vec::new());
        let bad = Sums { over_max: 2, unequal: 1, cut_vertices: 3, cut_primitives: 4, cut_indices: 5, ..clean };
        let v = verdict(&bad);
        assert!(!v.clean());
        assert_eq!(
            v.mismatches,
            vec![
                ("over_max", 2),
                ("unequal", 1),
                ("cut_vertices", 3),
                ("cut_primitives", 4),
                ("cut_indices", 5),
            ]
        );
        let torn = Sums {
            vertices: 9,
            vertices_declared: 8,
            primitives: 5,
            primitives_declared: 4,
            ..Sums::ZERO
        };
        assert_eq!(
            verdict(&torn).mismatches,
            vec![("vertices_above_declared", 1), ("primitives_above_declared", 1)]
        );
    }

    /// The line names the mode, the stretch's sums and the total's, and in
    /// verify the verdict; nothing for a mode that does not write the buffer
    /// or a zero report.
    #[test]
    fn the_line_names_the_mode_the_sums_and_the_verdict() {
        let stretch = Sums {
            groups: 2,
            vertices: 6,
            vertices_declared: 8,
            primitives: 3,
            primitives_declared: 4,
            ..Sums::ZERO
        };
        let total = Sums {
            groups: 10,
            vertices: 50,
            vertices_declared: 80,
            primitives: 20,
            primitives_declared: 40,
            ..Sums::ZERO
        };
        let report = line(&stretch, &total, MeshExact::Report).expect("a report line");
        assert_eq!(
            report,
            "mesh count report (LARP_MESH_EXACT=report): since the last line: groups 2, \
             vertices 6 of declared 8 (75.0%), primitives 3 of declared 4 (75.0%), fallback groups 0; \
             since the start: groups 10, vertices 50 of declared 80 (62.5%), primitives 20 of \
             declared 40 (50.0%), fallback groups 0"
        );
        let verify = line(&stretch, &total, MeshExact::Verify).expect("a verify line");
        assert!(verify.starts_with("mesh count report (LARP_MESH_EXACT=verify): "), "{verify}");
        assert!(verify.ends_with("; verify clean (must-be-zero all 0)"), "{verify}");
        let bad = Sums { unequal: 2, ..total };
        let mismatched = line(&Sums::ZERO, &bad, MeshExact::Verify).expect("a verify line");
        assert!(mismatched.ends_with("; verify MISMATCHED (must be zero): unequal 2"), "{mismatched}");
        assert_eq!(line(&stretch, &total, MeshExact::Live), None);
        assert_eq!(line(&stretch, &total, MeshExact::Off), None);
        assert_eq!(line(&Sums::ZERO, &Sums::ZERO, MeshExact::Verify), None);
        // A stretch with no activity in verify (can happen before the first
        // mesh draw): a total with activity still prints, with its verdict.
        let only_total = line(&Sums::ZERO, &total, MeshExact::Verify).expect("a verify line");
        assert!(only_total.contains("since the last line: groups 0, vertices 0 of declared 0 (no declared)"));
        assert!(only_total.ends_with("; verify clean (must-be-zero all 0)"));
    }

    /// `add` sums the cells for the running total.
    #[test]
    fn the_running_total_adds_every_cell() {
        let a = Sums { groups: 1, vertices: 2, vertices_declared: 4, primitives: 3, primitives_declared: 6, fallback_groups: 1, ..Sums::ZERO };
        let mut total = Sums::ZERO;
        total.add(&a);
        total.add(&a);
        assert_eq!(total.groups, 2);
        assert_eq!(total.vertices, 4);
        assert_eq!(total.vertices_declared, 8);
        assert_eq!(total.primitives, 6);
        assert_eq!(total.primitives_declared, 12);
        assert_eq!(total.fallback_groups, 2);
        assert_eq!(total.over_max + total.unequal + total.cut_vertices + total.cut_primitives + total.cut_indices, 0);
        assert!(!total.is_zero());
    }
}
