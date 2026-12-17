//! The measurement-only pixel probe for `4a399c417a239bc8` (T30-14): it must stay
//! labelled as not a fix, keep the translated program's signature, and do none of
//! the translated shader's sampling, discard or material work.

use std::path::Path;

const PROBE: &str = include_str!("../../../shaders/replace/4a399c417a239bc8.pixel.hlsl");

/// The source without its `//` comments, indentation trimmed.
fn code(source: &str) -> Vec<&str> {
    source
        .lines()
        .map(|l| l.split("//").next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .collect()
}

#[test]
fn the_probe_is_labelled_measurement_only_and_not_a_fix() {
    assert!(PROBE.contains("MEASUREMENT ONLY"), "the measurement-only label");
    assert!(PROBE.contains("NOT A FIX"), "the not-a-fix label");
    assert!(PROBE.contains("LARP_SHADOW_PS_PROBE"), "the switch that selects it");
    assert!(
        PROBE.to_ascii_lowercase().contains("shadow picture"),
        "the warning that the shadow picture breaks while the arm is on"
    );
}

#[test]
fn the_probe_declares_the_translated_signature_part_for_part() {
    let lines = code(PROBE);
    let source = lines.join("\n");
    for semantic in [
        "SV_Position",
        "TEXCOORD1",
        "COLOR1",
        "TEXCOORD2",
        "TEXCOORD3",
        "TEXCOORD4",
        "TEXCOORD5",
        "TEXCOORD6",
        "TEXCOORD7",
        "TEXCOORD8",
        "SV_Barycentrics",
        "SV_Target0",
        "SV_DepthGreaterEqual",
    ] {
        assert!(source.contains(semantic), "signature semantic {semantic} is missing");
    }
    assert!(!source.contains("TEXCOORD0"), "the translation has no TEXCOORD0 input");
    assert!(
        lines.iter().any(|l| l.contains("centroid float4") && l.contains(": SV_Position")),
        "SV_Position must be centroid, as the translation's depth export declares it"
    );
    assert_eq!(
        lines.iter().filter(|l| l.contains("nointerpolation")).count(),
        2,
        "TEXCOORD7 and TEXCOORD8 are the two nointerpolation inputs"
    );
}

#[test]
fn the_probe_does_no_sampling_discard_or_material_work() {
    let source = code(PROBE).join("\n");
    for banned in ["Sample", "Load", "discard", "Interlocked", "Texture", "Buffer", "RW"] {
        assert!(!source.contains(banned), "the probe still does {banned} work");
    }
    assert!(
        source.contains("o.depth = i.pos.z;"),
        "the probe exports the interpolated position depth"
    );
}

/// `apps/larp/build.rs` emits the `heap-2097152` wide variant only for a source
/// whose trimmed line is that include; without it `shader_replace::read` loads the
/// file with `wide = None`, `missing_wide_variants()` counts it and the host drops
/// to the 1,000,000-view heap (and `pick_heap_variant` refuses the probe on a wide
/// host). Every replacement source must therefore ask for the wide variant.
#[test]
fn every_replacement_source_requests_the_wide_heap_variant() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/replace");
    let mut sources: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "hlsl"))
        .collect();
    sources.sort();
    assert!(!sources.is_empty(), "no replacement sources under {}", dir.display());
    for path in sources {
        let text = std::fs::read_to_string(&path).unwrap();
        let has = text
            .lines()
            .any(|l| l.trim() == "#include \"view_heap_layout.hlsli\"");
        assert!(
            has,
            "{}: no view_heap_layout.hlsli include, so the build emits no heap-2097152 wide variant \
             (missing_wide_variants() counts it and the host view heap drops to 1,000,000 views)",
            path.display()
        );
    }
}
