use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::{E_ABORT, E_INVALIDARG};

use super::{
    Fallback, GraphicsState, QUADS, RECTANGLES, depth_state, first_topology_value, topology_observation,
    with_rect_fallback,
};

/// A state with one input element per record: `[semantic_index, format,
/// input_slot, aligned_byte_offset, input_slot_class, instance_data_step_rate]`.
fn state_with(fields: &[[u32; 6]]) -> GraphicsState {
    let names: Vec<_> = fields
        .iter()
        .map(|f| std::ffi::CString::new(format!("SEM{}", f[0])).unwrap())
        .collect();
    let mut graphics = GraphicsState::default();
    graphics.set_input_layout(names, fields.iter().copied());
    graphics
}

const PER_VERTEX: u32 = 0;

#[test]
fn elements_keeps_the_offsets_of_valid_records() {
    // A 4-byte format at offset 16, then an appended 4-byte element: the
    // offsets the pre-fix code produced must be the ones it still produces.
    let graphics = state_with(&[
        [0, 41, 0, 16, PER_VERTEX, 0],
        [1, 41, 0, u32::MAX, PER_VERTEX, 0],
    ]);
    let elements = graphics.elements();
    assert_eq!(elements.len(), 2);
    assert_eq!(elements[0].offset, 16);
    assert_eq!(elements[1].offset, 20);
    assert_eq!(elements[0].slot, 0);
    assert_eq!(elements[1].slot, 0);
}

#[test]
fn elements_saturates_the_running_offset_near_u32_max() {
    // A record with AlignedByteOffset = u32::MAX - 1 and a 4-byte format,
    // then an appended element: pre-fix the running offset panicked in
    // debug and wrapped to 2 in release, so the appended element read
    // offset 2; it must now saturate at u32::MAX.
    let graphics = state_with(&[
        [0, 41, 0, u32::MAX - 1, PER_VERTEX, 0],
        [1, 41, 0, u32::MAX, PER_VERTEX, 0],
    ]);
    let elements = graphics.elements();
    assert_eq!(elements.len(), 2);
    assert_eq!(elements[0].offset, u32::MAX - 1);
    assert_eq!(elements[1].offset, u32::MAX);
}

/// What a creation does: made, refused by the host, or passed over
/// because its blob is on disk (`super::super::blobs::unless_on_disk`).
#[derive(Clone, Copy)]
enum Outcome {
    Made,
    Refused,
    PassedOver,
}

/// Runs [`with_rect_fallback`] with creations that end as `outcomes`, in
/// order; returns how it ended, the stages asked for, and the retries.
fn run(gs: bool, outcomes: &[Outcome]) -> (Fallback<u32>, Vec<bool>, u32) {
    // Like `super::super::blobs::passed_over`: about the last creation.
    let passed = Cell::new(false);
    let asked = RefCell::new(Vec::new());
    let retries = Cell::new(0);
    let made = with_rect_fallback(
        gs,
        |with_gs| {
            let mut asked = asked.borrow_mut();
            let outcome = outcomes[asked.len()];
            asked.push(with_gs);
            passed.set(matches!(outcome, Outcome::PassedOver));
            match outcome {
                Outcome::Made => Ok(7),
                Outcome::Refused => Err(E_INVALIDARG.into()),
                Outcome::PassedOver => Err(E_ABORT.into()),
            }
        },
        || passed.get(),
        || retries.set(retries.get() + 1),
    );
    (made, asked.into_inner(), retries.get())
}

#[test]
fn the_fallback_without_the_geometry_stage_passed_over_is_not_refused() {
    // The geometry stage refused, the pipeline without it on disk: a warm
    // start, nothing for the host to refuse.
    let (made, asked, retries) = run(true, &[Outcome::Refused, Outcome::PassedOver]);
    assert!(matches!(made, Fallback::PassedOver), "{made:?}");
    assert_eq!(asked, [true, false]);
    assert_eq!(retries, 1);
}

#[test]
fn a_pipeline_passed_over_with_the_geometry_stage_is_not_tried_without_it() {
    let (made, asked, retries) = run(true, &[Outcome::PassedOver]);
    assert!(matches!(made, Fallback::PassedOver), "{made:?}");
    assert_eq!(asked, [true]);
    assert_eq!(retries, 0);
}

#[test]
fn a_geometry_stage_the_host_refuses_falls_back_without_it() {
    let (made, asked, retries) = run(true, &[Outcome::Refused, Outcome::Made]);
    assert!(matches!(made, Fallback::Made(7, false)), "{made:?}");
    assert_eq!(asked, [true, false]);
    assert_eq!(retries, 1);
}

#[test]
fn refused_with_and_without_the_geometry_stage_is_refused() {
    let (made, asked, _) = run(true, &[Outcome::Refused, Outcome::Refused]);
    assert!(
        matches!(made, Fallback::Refused(ref e) if e.code() == E_INVALIDARG),
        "{made:?}"
    );
    assert_eq!(asked, [true, false]);
}

#[test]
fn a_pipeline_made_with_the_geometry_stage_keeps_it() {
    let (made, asked, retries) = run(true, &[Outcome::Made]);
    assert!(matches!(made, Fallback::Made(7, true)), "{made:?}");
    assert_eq!(asked, [true]);
    assert_eq!(retries, 0);
}

#[test]
fn without_a_geometry_stage_a_refusal_is_not_retried() {
    let (made, asked, retries) = run(false, &[Outcome::Refused]);
    assert!(matches!(made, Fallback::Refused(_)), "{made:?}");
    assert_eq!(asked, [false]);
    assert_eq!(retries, 0);
    let (made, ..) = run(false, &[Outcome::PassedOver]);
    assert!(matches!(made, Fallback::PassedOver), "{made:?}");
}

/// The line that settles S26 names the raw subobject-14 value, the host
/// topology type it maps to, and whether the rectangle geometry-stage
/// branch is taken (`RECTANGLES = 19`); 17 must never read as a rectangle.
#[test]
fn the_topology_line_names_the_raw_value_its_mapping_and_the_stage_branch() {
    assert_eq!(
        topology_observation(RECTANGLES),
        "pipeline topology: raw subobject-14 value 19 -> host topology type 3 (triangle), rectangle geometry stage branch taken"
    );
    assert_eq!(
        topology_observation(QUADS),
        "pipeline topology: raw subobject-14 value 32 -> host topology type 3 (triangle), rectangle geometry stage branch not taken"
    );
    assert_eq!(
        topology_observation(17),
        "pipeline topology: raw subobject-14 value 17 -> host topology type 3 (triangle), rectangle geometry stage branch not taken"
    );
    assert_eq!(
        topology_observation(2),
        "pipeline topology: raw subobject-14 value 2 -> host topology type 2 (line), rectangle geometry stage branch not taken"
    );
}

/// One line per distinct raw value: a value seen again is not printed, and
/// a new value is recorded in order.
#[test]
fn the_topology_line_prints_once_per_distinct_value() {
    let mut seen = Vec::new();
    assert!(first_topology_value(&mut seen, RECTANGLES));
    assert!(!first_topology_value(&mut seen, RECTANGLES), "a value seen again is not printed");
    assert!(first_topology_value(&mut seen, QUADS));
    assert!(first_topology_value(&mut seen, 3));
    assert!(!first_topology_value(&mut seen, QUADS), "a value seen again is not printed");
    assert_eq!(seen, [RECTANGLES, QUADS, 3]);
}

/// The depth and rasteriser state the pass line prints is read from the
/// state the layer parsed: the defaults, then a shadow caster's state.
#[test]
fn depth_state_reads_the_depth_and_rasteriser_fields() {
    use larp_core::passname::{DepthState, Formats, pipeline_text};
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_COMPARISON_FUNC_LESS_EQUAL, D3D12_CULL_MODE_NONE,
    };
    let mut graphics = GraphicsState::default();
    assert_eq!(depth_state(&graphics), DepthState::default(), "the layer's defaults");
    graphics.depth.DepthFunc = D3D12_COMPARISON_FUNC_LESS_EQUAL;
    graphics.rasterizer.CullMode = D3D12_CULL_MODE_NONE;
    graphics.rasterizer.DepthBias = 0;
    graphics.rasterizer.DepthBiasClamp = 0.001125;
    graphics.rasterizer.SlopeScaledDepthBias = 0.90625;
    graphics.rasterizer.DepthClipEnable = false.into();
    graphics.depth_bounds = true;
    let state = depth_state(&graphics);
    assert_eq!(
        state,
        DepthState {
            depth_enable: true,
            depth_write_mask: 1,
            depth_func: D3D12_COMPARISON_FUNC_LESS_EQUAL.0 as u32,
            depth_bounds: true,
            cull_mode: D3D12_CULL_MODE_NONE.0 as u32,
            depth_bias: 0,
            depth_bias_clamp: 0.001125,
            slope_scaled_depth_bias: 0.90625,
            depth_clip: false,
        }
    );
    let text = pipeline_text(&Formats {
        topology_type: 3,
        targets: &[],
        depth: 55,
        samples: 1,
        state,
        key: "k",
    });
    assert_eq!(
        text,
        "targets none; depth D16_UNORM; type triangle; samples 1; depth on write all func less_equal, \
         cull none, bias 0 clamp 0.001125 slope 0.90625, clip off, depth bounds on; key k"
    );
}

/// Reads one subobject of the title's stream layout (its kind, then its
/// data) through [`GraphicsState::read`].
fn read_subobject<T>(graphics: &mut GraphicsState, kind: u32, value: &T) -> bool {
    let mut bytes = vec![0u8; 4 + std::mem::size_of::<T>()];
    bytes[..4].copy_from_slice(&kind.to_le_bytes());
    // SAFETY: plain bytes of a live value, read unaligned by `read`.
    unsafe {
        std::ptr::copy_nonoverlapping(
            (value as *const T).cast::<u8>(),
            bytes[4..].as_mut_ptr(),
            std::mem::size_of::<T>(),
        );
        graphics.read(kind, bytes.as_ptr())
    }
}

/// The state subobjects 10 (rasteriser) and 21 (DepthStencil1) are where the
/// pass line's depth and raster values come from, depth bounds included.
#[test]
fn the_state_subobjects_give_the_pass_line_its_depth_and_raster_fields() {
    use larp_core::passname::DepthState;
    use windows::Win32::Graphics::Direct3D12::{
        D3D12_COMPARISON_FUNC_LESS_EQUAL, D3D12_CULL_MODE_FRONT, D3D12_DEPTH_WRITE_MASK_ALL,
        D3D12_DEPTH_WRITE_MASK_ZERO, D3D12_DEPTH_STENCIL_DESC1, D3D12_RASTERIZER_DESC,
    };
    let raster = D3D12_RASTERIZER_DESC {
        CullMode: D3D12_CULL_MODE_FRONT,
        DepthBias: 7,
        DepthBiasClamp: 0.5,
        SlopeScaledDepthBias: 1.5,
        DepthClipEnable: false.into(),
        ..Default::default()
    };
    let depth = D3D12_DEPTH_STENCIL_DESC1 {
        DepthEnable: false.into(),
        DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ZERO,
        DepthFunc: D3D12_COMPARISON_FUNC_LESS_EQUAL,
        DepthBoundsTestEnable: true.into(),
        ..Default::default()
    };
    let mut graphics = GraphicsState::default();
    graphics.depth.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
    assert!(read_subobject(&mut graphics, 10, &raster));
    assert!(read_subobject(&mut graphics, 21, &depth));
    let state = depth_state(&graphics);
    assert_eq!(
        state,
        DepthState {
            depth_enable: false,
            depth_write_mask: 0,
            depth_func: D3D12_COMPARISON_FUNC_LESS_EQUAL.0 as u32,
            depth_bounds: true,
            cull_mode: D3D12_CULL_MODE_FRONT.0 as u32,
            depth_bias: 7,
            depth_bias_clamp: 0.5,
            slope_scaled_depth_bias: 1.5,
            depth_clip: false,
        }
    );
}

#[test]
fn a_pipeline_with_a_depth_target_alone_is_depth_only() {
    use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_UNKNOWN};
    let mut g = GraphicsState::default();
    g.depth.DepthEnable = true.into();
    g.depth_format = DXGI_FORMAT(40); // D32_FLOAT
    g.targets.NumRenderTargets = 0;
    assert!(g.depth_only(), "a shadow map's pipeline");
    g.targets.NumRenderTargets = 1;
    assert!(!g.depth_only(), "the picture's geometry");
    g.targets.NumRenderTargets = 0;
    g.depth_format = DXGI_FORMAT_UNKNOWN;
    assert!(!g.depth_only(), "no depth target at all");
    g.depth_format = DXGI_FORMAT(40);
    g.depth.DepthEnable = false.into();
    assert!(!g.depth_only(), "the depth test off");
}
