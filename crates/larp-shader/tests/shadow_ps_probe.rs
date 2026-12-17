//! The measurement-only pixel probe for `4a399c417a239bc8` (T30-14): it must stay
//! labelled as not a fix, keep the translated program's signature, and do none of
//! the translated shader's sampling, discard or material work.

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
