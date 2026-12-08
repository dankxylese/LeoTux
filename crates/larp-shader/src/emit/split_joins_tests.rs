//! Whether a scalar descriptor joined after a per-lane skip is taken wave-wide (the widened
//! form) or kept per lane (`LARP_AMD_SPLIT_JOINS`; larp-amd `9c7e942`, refining larpcity's
//! `0d2f75b`/`214411c`).
//!
//! On an AMD card under Windows `amdxc64` faults on what the widening makes of such a program
//! while it makes the pipeline (an access violation, RX 9070 XT, larp-amd issue 348), where the
//! per-lane form compiles. That is the compiler's defect, not a rule about uniform indices —
//! the widened handle is the wave's by construction (`lower::Lower::split_join`) — and under
//! Wine/Proton the DXIL is compiled by `vkd3d-proton` and never by `amdxc64`, so the widened
//! form stays there. Unset, the per-lane form is taken on a Windows AMD host only; the switch
//! takes it on any host, which is the only way a RADV run could exercise it.
//!
//! What is asserted here is the choice — the switch's parse, and the answer it gives for each
//! host — which is what the translator reads. That the join is then made per-lane (nothing
//! widened, every handle non-uniform) is asserted on translated programs in
//! `emit::buffer_tests::gpu` (`a_join_on_a_windows_amd_host_falls_back_to_non_uniform`).

use super::{AmdSplitJoins, parse_amd_split_joins};

/// Unset, empty, or a value that names no form takes the host's answer; `0`/`off`/`none` the
/// widened form anywhere; `1`/`on`/`all` the per-lane form anywhere, in any case.
#[test]
fn the_switch_is_the_hosts_answer_unless_it_names_a_form() {
    // (nothing, empty, blank, a number that is no form, a word that only contains one: all the
    // host's answer)
    for value in [None, Some(""), Some("  "), Some("2")] {
        let asked = parse_amd_split_joins(value);
        assert_eq!(asked, AmdSplitJoins::ByHost, "{value:?}");
    }
    for value in [Some("wine"), Some("all of them")] {
        let asked = parse_amd_split_joins(value);
        assert_eq!(asked, AmdSplitJoins::ByHost, "{value:?}");
    }
    for value in [Some("0"), Some("off"), Some(" OFF "), Some("none")] {
        let asked = parse_amd_split_joins(value);
        assert_eq!(asked, AmdSplitJoins::None, "{value:?}");
    }
    for value in [Some("1"), Some("on"), Some("ALL")] {
        let asked = parse_amd_split_joins(value);
        assert_eq!(asked, AmdSplitJoins::All, "{value:?}");
    }
}

/// Unset, the per-lane form only where the host is an AMD card under Windows; a switch that
/// names one form takes it on either host.
#[test]
fn the_host_bit_decides_only_where_the_switch_does_not() {
    for windows_amd in [false, true] {
        let by_host = AmdSplitJoins::ByHost.takes(windows_amd);
        assert_eq!(by_host, windows_amd, "{windows_amd}");
        assert!(!AmdSplitJoins::None.takes(windows_amd), "{windows_amd}");
        assert!(AmdSplitJoins::All.takes(windows_amd), "{windows_amd}");
    }
}
