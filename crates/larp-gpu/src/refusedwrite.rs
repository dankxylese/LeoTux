//! The refused heap write report (diagnostics builds,
//! `LARP_REFUSED_WRITE_REPORT=1`): how many heap stores and atomics went
//! through a view-heap slot the host's table does not call a buffer view
//! (`larp_shader::emit::refused_write_report`).
//!
//! A translation made with the switch adds one to a one-dword counter buffer at
//! the view-heap slot `larp_shader::emit::refused_write_slot`, where a raw heap
//! store or atomic would be refused (`Lower::heap_write_refusal`). The host
//! shows the buffer in every view heap ([`show`]); the heap-pass line prints the
//! count ([`count`]). The access itself is left as it was: the count is
//! diagnostics only.

use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::host::host;
use crate::hostmem::Pool;

/// The counter's dwords.
const DWORDS: usize = 1;

struct Made {
    buffer: ID3D12Resource,
    data: usize,
}

// SAFETY: D3D12 objects are free-threaded; `data` is a persistent mapping.
unsafe impl Send for Made {}
// SAFETY: as above.
unsafe impl Sync for Made {}

static MADE: OnceLock<Option<Made>> = OnceLock::new();

fn made() -> Option<&'static Made> {
    MADE.get_or_init(|| {
        let (buffer, data) = host()?.shared_buffer(Pool::Diagnostics, DWORDS as u64 * 4)?;
        crate::host::name(&buffer, || "refused heap write counter".into());
        tracing::debug!(
            slot = larp_shader::emit::refused_write_slot(),
            "refused heap write counter: stores and atomics through a slot the guard would refuse are \
             counted (LARP_REFUSED_WRITE_REPORT)"
        );
        Some(Made { buffer, data: data as usize })
    })
    .as_ref()
}

/// Shows the counter's buffer in view heap `heap` at the slot shaders add to,
/// if the switch is on and `first_dynamic`, the heap's first dynamic slot, puts
/// that slot where shaders know it.
pub(crate) fn show(heap: &crate::descriptor::host::HostHeap, first_dynamic: u32) {
    if !larp_shader::emit::refused_write_report() {
        return;
    }
    let slot = larp_shader::emit::refused_write_slot();
    if first_dynamic + 2 != slot {
        tracing::warn!(first_dynamic, slot, "refused heap write report: not shown in a view heap whose slots lie elsewhere");
        return;
    }
    if let Some(made) = made() {
        heap.raw_uav_at(slot, &made.buffer, 0, DWORDS as u64 * 4);
    }
}

/// The count shaders added since the start (0 without the switch or before the
/// buffer is made).
pub(crate) fn count() -> u32 {
    let Some(Some(made)) = MADE.get() else {
        return 0;
    };
    // SAFETY: inside the mapping; shaders atomic-add while the CPU reads a dword.
    unsafe { (made.data as *const u32).read_volatile() }
}
