//! The form a pixel program's killed lanes take past a kill: with their quad, or at the kill
//! (`LARP_NO_LIVE_QUADS`, A1; larp-amd `5d8a17b`, `1b44bb3`, `a36fdaf`).
//!
//! On the console a lane a kill removes is gone from the live mask, and the wave goes on in
//! whole-quad mode: `s_wqm` of the live mask into EXEC. A killed lane of a quad that still has
//! a live lane runs on, and the quad's reads and derivatives take its values; the lanes of a
//! quad without one leave at the kill. This translator emits that form (the "live quads" form):
//! at each kill whose mask an `s_wqm` widens (`structure::live_quad_sources`) the branch is the
//! lane's `Atom::QuadLive`, asked of the quad's four lanes (`isHelperLane` and four
//! `quadReadLaneAt`, `lower::Lower::quad_live`), and the lanes of a quad without a live lane
//! leave there. A program that does not translate so is translated in the other form, where
//! every killed lane leaves at the kill by its own bit and no kill asks its quad
//! (`structure::without_live_quads`, `emit::translate_built`).
//!
//! On AMD's Windows driver the first form removed the device seconds into the world
//! (`0x887A0006`, exit `-2005270523`, larp issues 353 and 430), and the other form ran on (88
//! minutes on an RX 6950 XT). So larp-amd translates the programs those reports name in the
//! other form whether they translate so or not: the five hashes of
//! `by_hash/leaves_at_kills.rs` (`5d8a17b`, `1b44bb3`, `a36fdaf`). Its `4157f79` adds, per PC,
//! the program a run lost the device at, from the device-removed breadcrumbs; that half is not
//! ported. The choice is a switch, `LARP_NO_LIVE_QUADS` (`0`, `all`, a list of hashes), and
//! unset it is larp-amd's default for a Windows AMD host. Under Wine/Proton it is none: there
//! the other form is what gave RDNA 4 cards rainbow glass and glow (larpcity issue 1087, its
//! gate 1039), so a run of ours takes it only where a run asks for it.
//!
//! What is asserted here is the choice — the list, the switch's parse, and which program takes
//! the form — which is all this tree lacks: the translation of either form exists and is not
//! re-asserted, and no container is built here. The cache carries the switch for every
//! translation (`crate::SWITCHES`) and the list per program (`by_hash::rules_for`), so a
//! switch turned on translates again, and an entry added later re-translates the program it
//! names and no other.

use super::by_hash;
use super::{NoLiveQuads, parse_no_live_quads};

/// The five programs device-removal reports name, with what named each: the two of larp issues
/// 353 and 430, one of larp-amd issue 119 (RX 6600), and two each learned on two players' PCs
/// in 4.5.1 (larp-amd issues 476 and 479 on RX 9000, 493 and 526 on RX 7000).
const NAMED: [(u64, &str); 5] = [
    (0x35df_f737_5942_8365, "35dff73759428365 (RX 9000, larp-amd 476/479)"),
    (0x43fc_2af1_f709_20f1, "43fc2af1f70920f1 (larp 353/430)"),
    (0x59b1_ba49_4f18_c894, "59b1ba494f18c894 (RX 6600, larp-amd 119)"),
    (0xb375_6505_5f2f_7d3b, "b37565055f2f7d3b (RX 7000, larp-amd 493/526)"),
    (0xc10e_7d95_d826_6d2a, "c10e7d95d8266d2a (larp 353/430)"),
];

/// Programs other tables here name, which no device-removal report named: a list is for the
/// programs it names, and these keep the form they had.
const NOT_NAMED: [u64; 3] = [0x9991_e29f_eaa2_6e3e, 0x6735_3810_417f_6c19, 0xd3e5_b737_ea7c_c150];

/// The list is the evidence: exactly the five programs the reports name, each once, and no
/// program it does not name. A duplicate would be an entry meant for another program.
#[test]
fn the_list_is_the_five_programs_device_removals_named() {
    let mut listed = by_hash::LEAVES_AT_KILLS.to_vec();
    listed.sort_unstable();
    let mut want: Vec<u64> = NAMED.iter().map(|e| e.0).collect();
    want.sort_unstable();
    assert_eq!(listed, want, "`by_hash/leaves_at_kills.rs`");
    for (h, what) in NAMED {
        assert!(by_hash::leaves_at_kills_of(h), "{what} ({h:016x}) is not in the list");
    }
    for h in NOT_NAMED {
        assert!(!by_hash::leaves_at_kills_of(h), "{h:016x} is no program a device removal named");
    }
}

/// Unset: the list, on a Windows AMD host, where the reports are from; nothing under
/// Wine/Proton, where the form is what gave RDNA 4 cards rainbow glass and glow (larpcity
/// 1087/1039); and nothing for a program the reports do not name, on any host.
#[test]
fn unset_takes_the_list_on_a_windows_amd_host_and_nothing_under_wine() {
    for unset in [None, Some(""), Some("  ")] {
        let asked = parse_no_live_quads(unset);
        assert_eq!(asked, NoLiveQuads::ByHost, "{unset:?}");
        for (h, what) in NAMED {
            assert!(asked.takes(true, h, true), "{what} on a Windows AMD host");
            assert!(!asked.takes(false, h, true), "{what} under Wine/Proton (larpcity 1087/1039)");
        }
        assert!(!asked.takes(true, NOT_NAMED[0], true), "a program no report named");
        assert!(!asked.takes(false, NOT_NAMED[0], true), "a program no report named");
    }
}

/// `0`, `off`, `none` take none on any host; `1`, `on`, `all` take every program on any host.
#[test]
fn off_takes_none_and_all_takes_every_program_of_any_host() {
    let mut programs: Vec<(u64, &str)> = NAMED.to_vec();
    programs.push((NOT_NAMED[0], "another program"));
    for off in ["0", "off", "none", " OFF "] {
        let asked = parse_no_live_quads(Some(off));
        assert_eq!(asked, NoLiveQuads::None, "{off:?}");
        for windows_amd in [false, true] {
            for (h, what) in &programs {
                assert!(!asked.takes(windows_amd, *h, true), "{off:?} took {what}");
            }
        }
    }
    for all in ["1", "on", "all", "All"] {
        let asked = parse_no_live_quads(Some(all));
        assert_eq!(asked, NoLiveQuads::All, "{all:?}");
        for windows_amd in [false, true] {
            for (h, what) in &programs {
                assert!(asked.takes(windows_amd, *h, true), "{all:?} left {what} alone");
            }
        }
    }
}

/// A list takes the programs it names, in any order and spelling, on any host, and no other:
/// the form a run tries for one program is no reason to change another's translation.
#[test]
fn a_list_takes_the_programs_it_names_on_any_host() {
    let asked = parse_no_live_quads(Some(" C10E7D95D8266D2A ,43fc2af1f70920f1,c10e7d95d8266d2a,"));
    assert_eq!(asked, NoLiveQuads::Named(vec![0x43fc_2af1_f709_20f1, 0xc10e_7d95_d826_6d2a]));
    for windows_amd in [false, true] {
        assert!(asked.takes(windows_amd, 0xc10e_7d95_d826_6d2a, true), "a program the list names");
        assert!(asked.takes(windows_amd, 0x43fc_2af1_f709_20f1, true), "a program the list names");
        assert!(!asked.takes(windows_amd, 0x35df_f737_5942_8365, true), "a program it does not");
    }
}

/// A value that is no list of 16-digit hashes is taken as unset, so a typo turns nothing on
/// and an AMD host keeps its default rather than protecting no program at all.
#[test]
fn a_value_that_is_no_list_of_hashes_is_as_unset() {
    let values = [
        "yes",
        "c10e7d95",
        "c10e7d95d8266d2a,xyz",
        "c10e7d95d8266d2a;43fc2af1f70920f1",
        ",",
    ];
    for value in values {
        assert_eq!(parse_no_live_quads(Some(value)), NoLiveQuads::ByHost, "{value:?}");
    }
}

/// Only a pixel program with a kill whose killed lanes go on with their quad has the form to
/// leave: the hook consults this before it wraps the translation, so a program with no `s_wqm`
/// kill (`structure::live_quad_sources` empty) is translated as it is, whatever the switch
/// says of it by name or `all`.
#[test]
fn only_a_program_with_a_kill_that_goes_on_with_its_quad_takes_the_form() {
    for value in [None, Some("all"), Some("c10e7d95d8266d2a")] {
        let asked = parse_no_live_quads(value);
        for windows_amd in [false, true] {
            assert!(!asked.takes(windows_amd, 0xc10e_7d95_d826_6d2a, false), "{value:?}");
        }
    }
}

/// The switch is in the translator's identity: `larp-gpu` `shader_cache` keys every
/// translation on `crate::SWITCHES`, so a translation `LARP_NO_LIVE_QUADS` changed is never
/// served the form it was not made in.
#[test]
fn the_switch_is_part_of_the_translator_identity() {
    assert!(
        crate::SWITCHES.contains(&"LARP_NO_LIVE_QUADS"),
        "a translation `LARP_NO_LIVE_QUADS` changed would be served the other form's"
    );
}
