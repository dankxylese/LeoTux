//! Multi-wave descriptor joins (`LARP_WIDE_JOINS_ANY_GROUP`, upstream larp `143d75f3`, #226)
//! and the group barrier guard of the wave-wide retry (upstream `5abd782a`, #5980).
//!
//! `split_join` (`lower.rs`) admits a thread group of several console waves when
//! `by_hash::wide_joins_any_group(current_hash())` holds, and its comment states what the
//! retry guarantees: "Waves decide independently in a larger group. The retry still rejects a
//! group barrier inside a widened region, where other waves might never reach it." That
//! rejection is `BARRIER_IN_WIDE` in `widen_with` (`emit/mod.rs`, upstream `5abd782a`), which
//! upstream's #226 was written against and this tree's base (`645cc19`, 2026-12-08) predates.
//!
//! Without it, enabling the switch on a multi-wave group lets the retry take a per-lane skip
//! wave-wide although the skipped region holds `s_barrier`: the waves with a lane in EXEC
//! arrive at the barrier (or its loop), the others skip past it, and the descriptor read
//! across the group is the wrong one — the missing-texture class seen on `fleet-4a-wj`.
//!
//! What is asserted here, on the host: the predicate itself (`barrier_in_wide`) and a whole
//! translation through `emit` with the switch on and the program named as one of the three
//! (`545138fdb1d94e1b`, `8cb27ccf2d50c606`, `c309eb1b2234e63c`) — the barrier case falls back
//! to the per-lane descriptor (nothing widened, non-uniform), the no-barrier case widens
//! (one branch, uniform), and a group barrier after the join still widens.

use crate::native::{
    ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource,
};
use crate::{io, ir, resource, structure};

use super::by_hash::with_wide_joins_any_group;
use super::{by_hash, lower, shader};

const S_ENDPGM: u32 = 0xBF81_0000;
const S_BARRIER: u32 = 0xBF8A_0000;
const VCC_LO: u32 = 106;
const EXEC_LO: u32 = 126;

/// The three programs `wide_joins_any_group` names, and one it does not.
const SKY: u64 = 0x5451_38fd_b1d9_4e1b;
const WIDE_PROGRAMS: [u64; 3] = [SKY, 0x8cb2_7ccf_2d50_c606, 0xc309_eb1b_2234_e63c];
const OTHER: u64 = 0x1111_2222_3333_4444;

/// SOP1 `s_mov_b32 sdst, src0`.
const fn s_mov_b32(sdst: u8, src0: u8) -> u32 {
    0xBE80_0000 | (sdst as u32) << 16 | 0x03 << 8 | src0 as u32
}

/// SMEM `s_load_dwordx4 s[dst:dst+3], s[base:base+1], 0` (soffset = null).
const fn s_load_dwordx4(dst: u8, base: u8) -> [u32; 2] {
    [0x3D << 26 | 0x02 << 18 | (dst as u32) << 6 | (base as u32 >> 1), 125 << 25]
}

/// VOP1 `op vdst, src0` (`src0`: 0..105 = SGPR, 256..511 = VGPR).
const fn vop1(op: u16, vdst: u8, src0: u16) -> u32 {
    0x7E00_0000 | (vdst as u32) << 17 | (op as u32) << 9 | (src0 as u32 & 0x1FF)
}

/// MUBUF `buffer_store_dword vdata, off, s[srsrc:srsrc+3], 0 offset:byte_off`.
const fn buffer_store_dword(vdata: u8, srsrc: u8, byte_off: u16) -> [u32; 2] {
    [
        0x38 << 26 | 0x1C << 18 | (byte_off as u32 & 0xFFF),
        0x80 << 24 | ((srsrc as u32 >> 2) & 0x1F) << 16 | (vdata as u32) << 8,
    ]
}

/// VOPC `v_cmp_eq_u32 vcc_lo, k, v0` (`k` an inline constant 0..=64; v0: the thread's id).
const fn v_cmp_eq_v0(k: u32) -> u32 {
    0x7C00_0000 | 0xC2 << 17 | (128 + k)
}

/// SOP1 `s_and_saveexec_b32 s<sdst>, vcc_lo`.
const fn s_and_saveexec_vcc(sdst: u32) -> u32 {
    0xBE80_0000 | sdst << 16 | 0x3C << 8 | VCC_LO
}

/// SOP2 `s_or_b32 exec_lo, exec_lo, s<s>`.
const fn s_or_exec(s: u32) -> u32 {
    0x8000_0000 | 0x10 << 23 | EXEC_LO << 16 | s << 8 | EXEC_LO
}

/// SOPP `s_cbranch_execz` `skip` dwords ahead of the next instruction.
const fn s_cbranch_execz(skip: u32) -> u32 {
    0xBF80_0000 | 8 << 16 | skip
}

/// A console wave32 compute program in a group of `threads` threads, with a raw buffer view
/// whose descriptor is in `s[8:11]` (table user data `s4`): the per-lane skip of
/// `s_and_saveexec_vcc` + `s_cbranch_execz` around a reload of the descriptor, then `s_or_exec`
/// back to the join, an optional group barrier after the join, then a store through the
/// joined descriptor and `s_endpgm`.
fn build(threads: u32, barrier_in_region: bool, barrier_after_join: bool) -> NativeProgram {
    let mut words = vec![s_mov_b32(5, 0x80)];
    words.extend_from_slice(&s_load_dwordx4(8, 4));
    for i in 0..4u8 {
        words.push(vop1(0x001, i + 1, i as u16));
    }
    let skip = if barrier_in_region { 3 } else { 2 };
    words.extend([v_cmp_eq_v0(0), s_and_saveexec_vcc(20), s_cbranch_execz(skip)]);
    words.extend_from_slice(&s_load_dwordx4(8, 4));
    if barrier_in_region {
        words.push(S_BARRIER);
    }
    words.push(s_or_exec(20));
    if barrier_after_join {
        words.push(S_BARRIER);
    }
    words.extend_from_slice(&buffer_store_dword(0, 8, 0));
    words.push(S_ENDPGM);
    NativeProgram {
        stage: HwStage::Cs,
        wave64: false,
        vgprs: 8,
        layout: vec![
            RootParam {
                root: RootType::Constants,
                table_offset_dwords: 0,
                sgprs: 4,
                base_register: 0,
                user_data: 0,
                slot: 0,
            },
            RootParam {
                root: RootType::Table,
                table_offset_dwords: 0,
                sgprs: 1,
                base_register: 0,
                user_data: 4,
                slot: 1,
            },
        ],
        used: vec![UsedResource {
            kind: ResourceType::Uav,
            root: RootType::Table,
            table_offset_dwords: 0,
            lower_bound: 0,
            stride: 0,
            dwords: 4,
            user_data: 4,
            slot: 1,
        }],
        io: StageIo::Cs(ComputeIo {
            rsrc2: 5 << 1,
            threads: [threads, 1, 1],
        }),
        code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
    }
}

/// The heap handles (`(sampler, nonuniform)`) and the number of branches the retry took
/// wave-wide, translating through `emit` with the program known as `hash` and the switch
/// forced to `wide` (`by_hash::with_program_hash` / `with_wide_joins_any_group`).
fn translated(threads: u32, barrier_in_region: bool, barrier_after_join: bool, hash: u64, wide: bool) -> (Vec<(bool, bool)>, usize) {
    shader::HEAP_HANDLES.with(|h| h.borrow_mut().clear());
    super::WIDENED.set(0);
    let native = build(threads, barrier_in_region, barrier_after_join);
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
    let raised = io::raise(&p, &native).expect("io::raise");
    let c = crate::dxbc::Container { digest: [0; 16], version: (0, 0), size: 0, parts: Vec::new(), raw: &[] };
    by_hash::with_program_hash(hash, || {
        with_wide_joins_any_group(wide, || {
            super::emit(&c, &native, &p, &st, &raised, &res).expect("emit");
        });
    });
    let handles = shader::HEAP_HANDLES.with(|h| h.take());
    assert!(!handles.is_empty(), "no heap handle made");
    (handles, super::WIDENED.get())
}

fn all_uniform(handles: &[(bool, bool)]) -> bool {
    handles.iter().all(|&(_, nonuniform)| !nonuniform)
}

fn all_non_uniform(handles: &[(bool, bool)]) -> bool {
    handles.iter().all(|&(_, nonuniform)| nonuniform)
}

/// The regression for `fleet-4a-wj`: with `LARP_WIDE_JOINS_ANY_GROUP=1`, a multi-wave group
/// whose skipped region holds `s_barrier` must not take the skip wave-wide (the retry refuses
/// with `BARRIER_IN_WIDE` and the join stays per-lane), for all three named programs. Without
/// the barrier the same group widens as the switch intends.
#[test]
fn a_group_barrier_in_the_skipped_region_stops_a_multi_wave_join_from_widening() {
    for hash in WIDE_PROGRAMS {
        let case = format!("{hash:016x}");
        let (handles, widened) = translated(128, false, false, hash, true);
        assert_eq!(widened, 1, "{case}, no barrier, switch on: {handles:?}");
        assert!(all_uniform(&handles), "{case}, no barrier, switch on: {handles:?}");
        let (handles, widened) = translated(128, true, false, hash, true);
        assert_eq!(widened, 0, "{case}, barrier in region, switch on: {handles:?}");
        assert!(all_non_uniform(&handles), "{case}, barrier in region, switch on: {handles:?}");
        let (handles, widened) = translated(128, true, false, hash, false);
        assert_eq!(widened, 0, "{case}, barrier in region, switch off: {handles:?}");
        assert!(all_non_uniform(&handles), "{case}, barrier in region, switch off: {handles:?}");
    }
    // An unnamed program does not widen however the switch is set.
    let (handles, widened) = translated(128, false, false, OTHER, true);
    assert_eq!(widened, 0, "unnamed program: {handles:?}");
    assert!(all_non_uniform(&handles), "unnamed program: {handles:?}");
}

/// A group barrier after the join is not in the widened region: the join still widens in a
/// multi-wave group. A group of one console wave widens with a barrier in the region too
/// (that gate is not the switch's to change).
#[test]
fn the_barrier_guard_allows_a_barrier_after_the_join_and_one_wave_groups() {
    let (handles, widened) = translated(128, false, true, SKY, true);
    assert_eq!(widened, 1, "barrier after the join: {handles:?}");
    assert!(all_uniform(&handles), "barrier after the join: {handles:?}");
    let (handles, widened) = translated(32, true, false, SKY, false);
    assert_eq!(widened, 1, "one wave, barrier in region: {handles:?}");
    assert!(all_uniform(&handles), "one wave, barrier in region: {handles:?}");
}

/// The predicate: a barrier inside a widened branch's region is found; none, an empty `wide`
/// set, an unrelated block id, or a barrier after the join is not; an indirect exit fails
/// closed (true).
#[test]
fn barrier_in_wide_finds_a_barrier_in_the_region_and_fails_closed_on_indirect_exit() {
    let native = build(128, true, false);
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let barrier = p.blocks.iter().position(|b| b.insts.iter().any(|i| i.name() == "s_barrier")).expect("a barrier block");
    let regions = lower::branch_regions(&st, true).expect("regions");
    let d = regions
        .iter()
        .find(|(_, region)| region.get(barrier).copied().unwrap_or(false))
        .map(|(d, _)| *d)
        .expect("a branch region holding the barrier");
    let wide = |b: usize| std::collections::HashSet::from([b]);
    assert!(super::barrier_in_wide(&p, &st, &wide(d)), "branch {d}'s region holds the barrier");
    assert!(!super::barrier_in_wide(&p, &st, &std::collections::HashSet::new()), "no branch widened");
    assert!(!super::barrier_in_wide(&p, &st, &wide(p.blocks.len() + 99)), "an out-of-range block id matches no region");
    let unbarriered = build(128, false, true);
    let q = ir::build(&unbarriered.code, unbarriered.wave64, unbarriered.vgprs).expect("ir::build");
    let qst = structure::structure(&q).expect("structure");
    let dq = lower::branch_regions(&qst, true)
        .expect("regions")
        .into_iter()
        .find(|(_, region)| region.iter().filter(|&&inside| inside).count() > 0)
        .map(|(d, _)| d)
        .expect("a branch region");
    assert!(!super::barrier_in_wide(&q, &qst, &wide(dq)), "the barrier is after the join");
    let mut indirect = st.clone();
    indirect.exits[0] = structure::LaneExit::Indirect;
    assert!(super::barrier_in_wide(&p, &indirect, &wide(d)), "an indirect exit fails closed");
}
