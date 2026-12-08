//! Buffer shader resource views by byte offset.
//!
//! `ID3D12Device::CreateShaderResourceView` places a buffer view by element
//! and, on Microsoft's runtime, takes none that ends past the buffer's
//! first 4 GiB: it removes the device (DXGI_ERROR_INVALID_CALL), with or
//! without the debug layer, for raw, typed and structured views alike
//! (measured on D3D12Core 10.0.26100.9278 and on the Agility SDK's
//! 1.620.2; a raw view ending at byte
//! 0xFFFFFFC0 is taken, one ending at 0xFFFFFFF0 is not; unordered access
//! views are not held to it; vkd3d-proton takes any). A view inside a
//! host copy longer than 4 GiB needs a byte offset; the buffers of pieces
//! (`crate::pieces`) are far shorter.
//!
//! `ID3D12Device15::TryCreateShaderResourceView` with
//! `D3D12_SRV_DIMENSION_BUFFER_BYTE_OFFSET` places the view by a 64-bit
//! byte offset and size (Microsoft's `D3D12RevisedCreateViews.md`), is
//! taken anywhere in the buffer, and answers a view it refuses with an
//! error in place of the removal. It needs the Agility SDK's runtime
//! (`apps/larp` names it to the loader) and a driver that reports
//! `D3D12_OPTIONS22.CreateByteOffsetViewsSupported`. Where the device has
//! it every buffer view is made that way; where it has not (vkd3d-proton),
//! by element as before.
//!
//! `LARP_BYTE_VIEWS=0` makes every buffer view by element, as on a device
//! without them, so a device removal that goes with this path can be told
//! from one that does not (a view ending past 4 GiB is then refused again).

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

/// `ID3D12Device15`.
const DEVICE15: GUID = GUID::from_u128(0x76cff76f_1e9b_4450_8cdc_34f1af788e5b);
/// `D3D12_FEATURE_D3D12_OPTIONS22`.
const OPTIONS22: D3D12_FEATURE = D3D12_FEATURE(65);
/// `D3D12_SRV_DIMENSION_BUFFER_BYTE_OFFSET`.
const BYTE_OFFSET: D3D12_SRV_DIMENSION = D3D12_SRV_DIMENSION(12);

/// `D3D12_SHADER_RESOURCE_VIEW_DESC` with its `D3D12_BUFFER_SRV_BYTE_OFFSET`.
#[repr(C)]
struct Desc {
    format: DXGI_FORMAT,
    dimension: D3D12_SRV_DIMENSION,
    mapping: u32,
    offset: u64,
    size: u64,
    stride: u32,
    flags: D3D12_BUFFER_SRV_FLAGS,
}
const _: () = assert!(size_of::<Desc>() == size_of::<D3D12_SHADER_RESOURCE_VIEW_DESC>());

type TryCreate =
    unsafe extern "system" fn(*mut c_void, *mut c_void, *const Desc, D3D12_CPU_DESCRIPTOR_HANDLE) -> HRESULT;

/// The device as `ID3D12Device15`, with its `TryCreateShaderResourceView`.
struct ByOffset {
    device: IUnknown,
    create: TryCreate,
}
// SAFETY: a D3D12 device is free-threaded.
unsafe impl Send for ByOffset {}
// SAFETY: as above.
unsafe impl Sync for ByOffset {}

/// Asked of the host device once, and said.
fn by_offset(device: &ID3D12Device) -> Option<&'static ByOffset> {
    static BY_OFFSET: OnceLock<Option<ByOffset>> = OnceLock::new();
    BY_OFFSET
        .get_or_init(|| {
            if std::env::var("LARP_BYTE_VIEWS").is_ok_and(|v| matches!(v.trim(), "0" | "off")) {
                tracing::info!(
                    "buffer views by byte offset: off (LARP_BYTE_VIEWS=0), every buffer view is made by element"
                );
                return None;
            }
            // `D3D12_FEATURE_DATA_D3D12_OPTIONS22`: BOOL ShaderExecutionReorderingActuallyReorders,
            // BOOL CreateByteOffsetViewsSupported, UINT Max1DDispatchSize, UINT Max1DDispatchMeshSize.
            let mut options = [0i32; 4];
            // SAFETY: writes `options` of the given size.
            let asked =
                unsafe { device.CheckFeatureSupport(OPTIONS22, options.as_mut_ptr().cast(), size_of_val(&options) as u32) };
            let supported = asked.is_ok() && options[1] != 0;
            let mut raw: *mut c_void = std::ptr::null_mut();
            // SAFETY: a live device; `raw` takes a reference of its own.
            let device15 = unsafe { device.query(&DEVICE15, &mut raw) }
                .ok()
                .ok()
                .filter(|()| !raw.is_null())
                // SAFETY: the reference `query` gave.
                .map(|()| unsafe { IUnknown::from_raw(raw) });
            tracing::info!(
                device15 = device15.is_some(),
                asked = ?asked.as_ref().err(),
                supported,
                "buffer views by byte offset (ID3D12Device15, D3D12_OPTIONS22): without them a view ending past a \
                 buffer's first 4 GiB is refused by Microsoft's runtime, which removes the device"
            );
            let device = device15.filter(|_| supported)?;
            // `ID3D12Device15` adds RegisterTrimNotificationCallback,
            // UnregisterTrimNotificationCallback and then
            // TryCreateShaderResourceView to `ID3D12Device14`'s methods.
            let index = size_of::<ID3D12Device14_Vtbl>() / size_of::<usize>() + 2;
            // SAFETY: a COM object's first word is its table of methods,
            // which for this interface has more than `index` entries.
            let create = unsafe { *(*device.as_raw().cast::<*const TryCreate>()).add(index) };
            Some(ByOffset { device, create })
        })
        .as_ref()
}

/// The buffer view `desc` (dimension BUFFER) of `buffer` into the slot `at`:
/// by byte offset where the device has it, else by element. `element` is the
/// bytes of one of its elements (4 for a raw view, the stride of a
/// structured one, the format's size of a typed one). A view the runtime
/// refuses by byte offset leaves the slot as it was, said once.
pub(crate) fn srv(
    device: &ID3D12Device,
    buffer: &ID3D12Resource,
    desc: &D3D12_SHADER_RESOURCE_VIEW_DESC,
    element: u64,
    at: D3D12_CPU_DESCRIPTOR_HANDLE,
) {
    let Some(by_offset) = by_offset(device).filter(|_| element > 0) else {
        // SAFETY: a live buffer and a slot of a heap of ours.
        unsafe { device.CreateShaderResourceView(buffer, Some(desc), at) };
        crate::shows::wrote(at, Some(buffer), "as a buffer view");
        return;
    };
    // SAFETY: the caller's view is a buffer's.
    let view = unsafe { desc.Anonymous.Buffer };
    let by_bytes = Desc {
        format: desc.Format,
        dimension: BYTE_OFFSET,
        mapping: desc.Shader4ComponentMapping,
        offset: view.FirstElement * element,
        size: u64::from(view.NumElements) * element,
        stride: view.StructureByteStride,
        flags: view.Flags,
    };
    // SAFETY: the device's own method, a live buffer, a slot of a heap of ours.
    let made = unsafe { (by_offset.create)(by_offset.device.as_raw(), buffer.as_raw(), &by_bytes, at) };
    if made.is_ok() {
        crate::shows::wrote(at, Some(buffer), "as a buffer view");
    }
    if made.is_err() {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::warn!(
                error = %windows::core::Error::from(made),
                format = desc.Format.0,
                offset = format_args!("{:#x}", by_bytes.offset),
                size = format_args!("{:#x}", by_bytes.size),
                stride = by_bytes.stride,
                flags = by_bytes.flags.0,
                "buffer view by byte offset: refused, its slot is left as it was"
            );
        });
    }
}

/// The range arithmetic of a view made by element, and the null view that stands for one the
/// runtime does not take (A3: larp-amd `05e4140` + `f5642cc`).
///
/// A device without byte-offset views (`D3D12_OPTIONS22.CreateByteOffsetViewsSupported`, which
/// AMD's RDNA 2 drivers do not report) makes every buffer view by element, and Microsoft's
/// runtime removes the device for one that ends past the buffer's first 4 GiB: a raw view
/// ending at byte `0xFFFFFFC0` is taken, one ending at `0xFFFFFFF0` is not (the module above).
/// The fork saturates the element range, so a range whose product overflows `u64` is past the
/// limit instead of being wrapped back inside it, and puts a null view in the slot — one element
/// at byte 0, of the title's format, mapping, stride and flags — said once.
///
/// What is pinned here is the arithmetic alone, because it is all of the decision: the view is
/// made through `ID3D12Device::CreateShaderResourceView`, so a test that saw the slot's
/// descriptor would need a live device, and these make none. This box is not exposed to the
/// removal at all: its runtime reports the byte-offset views (a run's own line, `device15=true
/// asked=None supported=true` on RADV NAVI32), so `by_offset` is `Some` and every buffer view
/// here is made by byte offset, which takes a 64-bit offset and any range. The branch pinned
/// here is a device without them, and `LARP_BYTE_VIEWS=0`.
#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Dxgi::Common::{
        DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_UNKNOWN,
    };

    /// A buffer SRV description, as `descriptor/host.rs` builds the title's: format, component
    /// mapping, first element, count, stride, flags.
    fn buffer_srv(
        format: DXGI_FORMAT,
        mapping: u32,
        first: u64,
        count: u32,
        stride: u32,
        flags: D3D12_BUFFER_SRV_FLAGS,
    ) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
        D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
            Shader4ComponentMapping: mapping,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Buffer: D3D12_BUFFER_SRV {
                    FirstElement: first,
                    NumElements: count,
                    StructureByteStride: stride,
                    Flags: flags,
                },
            },
        }
    }

    /// The measured boundary is `0xFFFF_FFC0`, and a view's end is `first + count` elements of
    /// `element` bytes: a raw view of `0x3FFF_FFF0` dwords ends there and is taken, one dword
    /// more ends past it. Safer to get this from the constant than to repeat the number.
    #[test]
    fn a_views_by_element_range_is_first_plus_count_elements() {
        assert_eq!(LIMIT, 0xFFFF_FFC0, "the last byte the runtime takes");
        assert_eq!(element_view_end(0, 1, 4), 4);
        // The limit's own boundary, and one raw element past it, from either end of the range.
        assert_eq!(element_view_end(0, 0x3FFF_FFF0, 4), LIMIT);
        assert_eq!(element_view_end(0, 0x3FFF_FFF1, 4), 0xFFFF_FFC4);
        assert_eq!(element_view_end(0x3FFF_FFF0, 1, 4), 0xFFFF_FFC4);
        // Sixteen-byte elements reach the same byte at a quarter of the count.
        assert_eq!(element_view_end(0x0FFF_FFFC, 0, 16), LIMIT);
        assert_eq!(element_view_end(0x0FFF_FFFC, 1, 16), 0xFFFF_FFD0);
        // No element size, no byte range to measure.
        assert_eq!(element_view_end(100, 50, 0), 0);
    }

    /// A product that overflows is the end of the address space, not a small number: wrapping
    /// would put a view past the limit back inside it and make it as the range arithmetic says.
    #[test]
    fn a_range_that_overflows_saturates_at_the_end_of_the_address_space() {
        assert_eq!(element_view_end(u64::MAX - 2, 4, 4), u64::MAX);
        assert_eq!(element_view_end(u64::MAX / 2, 0, 4), u64::MAX);
        assert_eq!(element_view_end(u64::MAX, 1, 1), u64::MAX);
        assert!(element_view_end(u64::MAX / 2, 0, 4) > LIMIT);
    }

    /// A view ending at the limit is inside it; one element more is past it, wherever it starts;
    /// and a view of no element size is not measured (it is made as it was).
    #[test]
    fn only_a_view_that_ends_past_the_limit_is_past_it() {
        assert!(!past_limit(0, 0x3FFF_FFF0, 4), "ends at the last byte taken");
        assert!(past_limit(0, 0x3FFF_FFF1, 4), "one raw element past it");
        assert!(past_limit(0x3FFF_FFF0, 1, 4), "starts at its last element");
        assert!(past_limit(0x4000_0000, 1, 4), "a view of the byte past 4 GiB");
        assert!(!past_limit(0, 1, 8), "a typed element well inside it");
        assert!(!past_limit(100, 50, 0), "no element size: not measured");
        // Saturated, a range the description overflows is still past it.
        assert!(past_limit(u64::MAX - 3, 2, 8));
    }

    /// What stands in the slot instead: one element at byte 0, keeping the title's format,
    /// component mapping, stride and flags, so a translated shader reads the kind of handle it
    /// reads that buffer through (raw, structured, typed) and reads zeros.
    #[test]
    fn a_null_view_keeps_the_kind_of_the_view_it_stands_for() {
        let views = [
            buffer_srv(
                DXGI_FORMAT_R32_TYPELESS,
                D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                0x4000_0000,
                1024,
                0,
                D3D12_BUFFER_SRV_FLAG_RAW,
            ),
            buffer_srv(DXGI_FORMAT_R32G32B32A32_FLOAT, 0x0053, 0x1000_0000, 512, 0, D3D12_BUFFER_SRV_FLAG_NONE),
            buffer_srv(
                DXGI_FORMAT_UNKNOWN,
                D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                0x0400_0000,
                256,
                64,
                D3D12_BUFFER_SRV_FLAG_NONE,
            ),
        ];
        for view in views {
            // SAFETY: the caller's view is a buffer's.
            let buffer = unsafe { view.Anonymous.Buffer };
            let null = null_buffer_srv_desc(&view);
            assert_eq!(null.Format, view.Format);
            assert_eq!(null.ViewDimension, D3D12_SRV_DIMENSION_BUFFER, "still a buffer view");
            assert_eq!(null.Shader4ComponentMapping, view.Shader4ComponentMapping);
            // SAFETY: as above.
            let at_zero = unsafe { null.Anonymous.Buffer };
            assert_eq!(at_zero.FirstElement, 0);
            assert_eq!(at_zero.NumElements, 1);
            assert_eq!(at_zero.StructureByteStride, buffer.StructureByteStride);
            assert_eq!(at_zero.Flags.0, buffer.Flags.0);
            // The null is not itself a view the limit refuses.
            assert!(!past_limit(at_zero.FirstElement, at_zero.NumElements, 4));
        }
    }
}
