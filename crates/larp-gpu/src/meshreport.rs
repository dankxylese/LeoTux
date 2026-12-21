//! The mesh count report (`LARP_MESH_EXACT=report|verify`, and the
//! translation tally for every mode): the host's binder for the report
//! buffer at `larp_shader::emit::mesh_report_slot` and its reader.
//!
//! A translation made under `report` or `verify` adds, thread 0 of each mesh
//! workgroup, the program's own counts to the buffer every view heap shows
//! at that slot (`larp_shader::emit::meshreport` is the layout and the
//! arithmetic): one bucket per group id's low bits, a wrapping u32 sum per
//! cell. [`attach`] makes the buffer once, in memory the CPU maps
//! (`Host::shared_buffer`, the diagnostics pool), when the device is made
//! and before any translation; [`show`] puts it in each view heap; [`report`]
//! folds the buckets into one sum per cell, clears what it read, and prints
//! the counts and verify's verdict as one INFO line a report period —
//! release too, for the A/B — with the translator's tally
//! (`mesh_exact_summary`) when it changes.
//!
//! The buffer is diagnostics for the lowering: the counts the shaders run
//! with are computed in-shader (`emit::meshcounts`), and the report carries
//! them and verify's must-be-zero counters back to the host. A host that
//! cannot make the buffer says so once and the switch acts as off
//! (`set_mesh_report_binder(Missing)`): never report atomics into a null
//! slot, never silent.

use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use larp_shader::emit::meshreport as fmt;
use larp_shader::emit::{MeshExact, MeshReportBinder};

use crate::hostmem::Pool;

/// The buffer's dwords ([`fmt::DWORDS`]: `MESH_REPORT_BUCKETS *
/// MESH_REPORT_DWORDS`).
const DWORDS: usize = fmt::DWORDS;
/// The buffer's bytes ([`fmt::BYTES`]).
const BYTES: u64 = fmt::BYTES;

struct Made {
    buffer: ID3D12Resource,
    data: usize,
}

// SAFETY: D3D12 objects are free-threaded; `data` is a persistent mapping.
unsafe impl Send for Made {}
// SAFETY: as above.
unsafe impl Sync for Made {}

static MADE: OnceLock<Option<Made>> = OnceLock::new();

/// The dynamic slot the report buffer takes in a view heap whose first
/// dynamic slot is `first_dynamic`: the fourth (`heap_view`, the loop
/// report, the refused-write counter, then this), as `HostHeap::new`
/// reserves the fixed slots.
pub(crate) const fn slot_at(first_dynamic: u32) -> u32 {
    first_dynamic + 3
}

/// Makes the report buffer once and says whether the binder holds it.
///
/// Called from `host::create` with the device made, before anything
/// translates: the switch's effective mode is part of the shader cache's and
/// the warm manifest's key, so the binder's answer must precede both. With a
/// mode set and the buffer not made, the binder is `Missing` and every
/// mesh-exact mode reads as off from here on (the fail-safe), named once.
pub(crate) fn attach(host: &crate::host::Host) {
    let mode = larp_shader::emit::mesh_exact();
    if mode == MeshExact::Off {
        return;
    }
    let made = MADE.get_or_init(|| {
        let (buffer, data) = host.shared_buffer(Pool::Diagnostics, BYTES)?;
        crate::host::name(&buffer, || "mesh count report".into());
        // SAFETY: the whole mapping of BYTES bytes, written before any
        // shader can reach it (no translation has run yet).
        unsafe { std::ptr::write_bytes(data, 0, BYTES as usize) };
        Some(Made { buffer, data: data as usize })
    });
    let bound = made.is_some();
    larp_shader::emit::set_mesh_report_binder(if bound {
        MeshReportBinder::Bound
    } else {
        MeshReportBinder::Missing
    });
    if bound {
        tracing::info!(
            slot = larp_shader::emit::mesh_report_slot(),
            "mesh count report: buffer made ({} bytes) and shown at the view heap slot when the heap is made (LARP_MESH_EXACT={})",
            BYTES,
            mode.name()
        );
    } else {
        tracing::warn!(
            "mesh count report: no buffer could be made for the binder; LARP_MESH_EXACT={} acts as off (the maxima form; never silent)",
            mode.name()
        );
    }
}

/// Shows the report's buffer in view heap `heap` at the slot shaders add to
/// (`mesh_report_slot`), when a mesh-exact mode is on and `first_dynamic`,
/// the heap's first dynamic slot, puts that slot where shaders know it. A
/// heap whose slots lie elsewhere is warned of once and the binder fails
/// closed: the switch acts as off from there on.
pub(crate) fn show(heap: &crate::descriptor::host::HostHeap, first_dynamic: u32) {
    let mode = larp_shader::emit::mesh_exact();
    if mode == MeshExact::Off {
        return;
    }
    let slot = larp_shader::emit::mesh_report_slot();
    if slot_at(first_dynamic) != slot {
        tracing::warn!(
            first_dynamic,
            slot,
            "mesh count report: the view heap's slots lie elsewhere (the report's would be {}); LARP_MESH_EXACT={} acts as off",
            slot_at(first_dynamic),
            mode.name()
        );
        larp_shader::emit::set_mesh_report_binder(MeshReportBinder::Missing);
        return;
    }
    match MADE.get() {
        Some(Some(made)) => heap.raw_uav_at(slot, &made.buffer, 0, BYTES),
        _ => {
            tracing::warn!(
                "mesh count report: the binder has no buffer; LARP_MESH_EXACT={} acts as off",
                mode.name()
            );
            larp_shader::emit::set_mesh_report_binder(MeshReportBinder::Missing);
        }
    }
}

/// The report buffer's sums since the last line and since the start, and the
/// translator's tally when it changed: at INFO, in a release build too,
/// with the other per-period lines. Quiet with the effective mode off
/// (`attach` or `show` named the fail-safe once) and for a mode that does
/// not write the buffer when the tally has not changed.
pub(crate) fn report() {
    let mode = larp_shader::emit::mesh_exact();
    if mode == MeshExact::Off {
        return;
    }
    // The translator's tally: cumulative, so printed when it changes (its
    // last line is the run's final tally).
    static LAST_TALLY: Mutex<Option<String>> = Mutex::new(None);
    if let Some(line) = larp_shader::emit::mesh_exact_summary() {
        let mut last = LAST_TALLY.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_deref() != Some(line.as_str()) {
            tracing::info!(target: "larp_gpu::meshreport", "{line}");
            *last = Some(line);
        }
    }
    if !mode.counts() {
        return;
    }
    let Some(Some(made)) = MADE.get() else { return };
    let data = made.data as *mut u32;
    // SAFETY: the mapping of DWORDS dwords. Shaders atomic-add to its cells
    // while the CPU reads and clears it: an add in the same instant as the
    // read or the clear can be lost from this stretch's line (the guard is
    // `fmt::fold`'s bounds; the mapping does not move).
    let mut dwords = [0u32; DWORDS];
    for (i, d) in dwords.iter_mut().enumerate() {
        // SAFETY: as above.
        *d = unsafe { data.add(i).read_volatile() };
    }
    let stretch = fmt::fold(&dwords);
    if stretch.is_zero() {
        // Nothing said so far: no line (the tally above still prints when it
        // changes and the buffer is still zero).
        return;
    }
    // Clear what was read, so the next stretch's sums are its own.
    // SAFETY: as above.
    for i in 0..DWORDS {
        unsafe { data.add(i).write_volatile(0) };
    }
    static TOTAL: Mutex<fmt::Sums> = Mutex::new(fmt::Sums::ZERO);
    let mut total = TOTAL.lock().unwrap_or_else(|e| e.into_inner());
    total.add(&stretch);
    if let Some(line) = fmt::line(&stretch, &total, mode) {
        tracing::info!(target: "larp_gpu::meshreport", "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::slot_at;
    use larp_shader::emit::{heap_view_slot, mesh_report_slot, refused_write_slot};

    /// The report's buffer is the fourth dynamic slot of a view heap: the
    /// heap view's, the loop report's, the refused-write counter's, then
    /// this (the order `HostHeap::new` reserves them in, with whatever of
    /// the three before it is on).
    #[test]
    fn the_report_buffer_takes_the_fourth_dynamic_slot() {
        let first = heap_view_slot();
        assert_eq!(slot_at(first), mesh_report_slot());
        assert_eq!(slot_at(first), refused_write_slot() + 1);
        assert_ne!(slot_at(first + 1), mesh_report_slot(), "a heap whose slots lie elsewhere is refused");
    }

    /// The buffer's size is the shader's own: the buckets times the dwords
    /// of one, four bytes each.
    #[test]
    fn the_report_buffer_is_the_buckets_times_the_dwords_of_one() {
        assert_eq!(larp_shader::emit::meshreport::DWORDS, 64 * 16);
        assert_eq!(larp_shader::emit::meshreport::BYTES, 64 * 16 * 4);
        assert_eq!(larp_shader::emit::meshreport::BYTES % 16, 0, "a raw UAV's view is 16-byte aligned");
    }
}
