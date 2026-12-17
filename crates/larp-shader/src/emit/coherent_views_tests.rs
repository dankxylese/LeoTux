//! Globally coherent UAV heap handles for a compute program whose threads hand each other data
//! through memory across a group barrier (larp-amd `5414ec2`, ported from
//! blueoutpost/CNF-Larp-linux-amd).
//!
//! The console runs a thread group on one CU, whose vector cache the group's waves share. An
//! AMD RDNA host runs the group on a WGP: two CUs with separate caches, so a read after
//! `s_barrier` can see stale bytes the other CU wrote (mouth tearing in the replacement shader
//! the report names). A compute program that writes UAVs, runs `s_barrier` and reads views gets
//! its UAV heap handles annotated globally coherent (bit 14, `0x4000`, of their properties
//! word), and a typed UAV load is followed by a store that writes nothing so the handle counts
//! as written as well as read (`dxil-spirv` marks a read-only heap UAV handle NonWritable
//! otherwise). `LARP_COHERENT_VIEWS=0` disables. Whether `vkd3d-proton` carries the DXIL
//! coherence into SPIR-V's coherent accesses is not checked here.

use crate::native::{
    ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource,
};
use crate::{io, ir, resource, structure};

use super::lower;

const S_ENDPGM: u32 = 0xBF81_0000;
const S_BARRIER: u32 = 0xBF8A_0000;

const fn s_mov_b32(sdst: u8, src0: u8) -> u32 {
    0xBE80_0000 | (sdst as u32) << 16 | 0x03 << 8 | src0 as u32
}

const fn s_load_dwordx4(dst: u8, base: u8) -> [u32; 2] {
    [
        0x3D << 26 | 0x02 << 18 | (dst as u32) << 6 | (base as u32 >> 1),
        125 << 25,
    ]
}

const fn vop1(op: u16, vdst: u8, src0: u16) -> u32 {
    0x7E00_0000 | (vdst as u32) << 17 | (op as u32) << 9 | (src0 as u32 & 0x1FF)
}

/// MUBUF `op vdata, vaddr, s[srsrc:srsrc+3], 0 [idxen] offset:byte_off`
/// (soffset the inline constant 0).
const fn mubuf(op: u8, vdata: u8, vaddr: u8, srsrc: u8, idxen: bool, byte_off: u16) -> [u32; 2] {
    [
        0x38 << 26
            | (op as u32 >> 7 & 1) << 25
            | (op as u32 & 0x7F) << 18
            | (idxen as u32) << 13
            | (byte_off as u32 & 0xFFF),
        0x80 << 24
            | ((srsrc as u32 >> 2) & 0x1F) << 16
            | (vdata as u32) << 8
            | vaddr as u32,
    ]
}

/// A one-thread console compute program with a UAV table descriptor in `s[8:11]` (table user
/// data 4): root constants `s0..s3` copied to `v1..v4`, then `body`, then a store of `v0` to
/// byte 0. Translated straight through `lower`; the `dx.op` calls and handle annotations it
/// emitted.
fn ops_of(body: &[u32]) -> Vec<String> {
    let mut words = vec![s_mov_b32(5, 0x80)];
    words.extend_from_slice(&s_load_dwordx4(8, 4));
    for i in 0..4u8 {
        words.push(vop1(0x001, i + 1, i as u16));
    }
    words.extend_from_slice(body);
    words.extend_from_slice(&mubuf(0x1C, 0, 0, 8, false, 0));
    words.push(S_ENDPGM);
    let native = NativeProgram {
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
            threads: [1, 1, 1],
        }),
        code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
    };
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
    let stage_io = io::raise(&p, &native).expect("io::raise");
    let (_, ops) = super::shader::recording(|| {
        lower::lower(&lower::Parts {
            native: &native,
            p: &p,
            st: &st,
            io: &stage_io,
            res: &res,
            inputs: Vec::new(),
            outputs: Vec::new(),
            prims: Vec::new(),
            mesh_stride: 0,
        })
        .expect("lower");
    });
    ops
}

/// The first property word of each handle the program made (`handle <props0> <props1>`).
fn props0s(ops: &[String]) -> Vec<u32> {
    ops.iter()
        .filter_map(|o| o.strip_prefix("handle "))
        .filter_map(|rest| {
            let first = rest.split_whitespace().next()?;
            u32::from_str_radix(first.strip_prefix("0x")?, 16).ok()
        })
        .collect()
}

/// A compute program that writes UAVs, runs `s_barrier` and reads a view through a UAV heap
/// handle marks that handle globally coherent (bit `0x4000`).
#[test]
fn a_compute_program_reading_views_across_s_barrier_marks_its_uav_handles_globally_coherent() {
    let store = mubuf(0x1C, 1, 0, 8, false, 0);
    let load = mubuf(0x00, 0, 1, 8, true, 0);
    let mut body = store.to_vec();
    body.push(S_BARRIER);
    body.extend_from_slice(&load);
    let ops = ops_of(&body);
    let props = props0s(&ops);
    assert!(props.iter().any(|&p| p & 0x1000 != 0), "a UAV handle: {ops:?}");
    assert!(
        props.iter().any(|&p| p & 0x4000 != 0),
        "a globally coherent UAV handle: {ops:?}"
    );
}

/// `LARP_COHERENT_VIEWS`: on unless the literal `0` (trimmed); the switch is part of the
/// shader cache's key.
#[test]
fn the_switch_is_on_unless_it_is_the_literal_zero() {
    for on in [None, Some(""), Some("1"), Some("on"), Some("off"), Some("00")] {
        assert!(super::parse_coherent_views(on), "{on:?}");
    }
    assert!(!super::parse_coherent_views(Some("0")));
    assert!(!super::parse_coherent_views(Some(" 0 ")));
    assert!(crate::SWITCHES.contains(&"LARP_COHERENT_VIEWS"));
}

/// A typed UAV load in such a program is followed by a store that writes nothing, so the
/// handle counts as written as well as read; without `s_barrier` it is not.
#[test]
fn a_typed_uav_load_is_followed_by_a_store_that_writes_nothing() {
    let store = mubuf(0x1C, 1, 0, 8, false, 0);
    let load = mubuf(0x00, 0, 1, 8, true, 0);
    let mut marked = store.to_vec();
    marked.push(S_BARRIER);
    marked.extend_from_slice(&load);
    let ops = ops_of(&marked);
    let at = ops.iter().position(|o| o == "bufferLoad.f32").expect("a typed UAV load");
    let next = ops[at + 1..]
        .iter()
        .find(|o| o.contains("Store") || o.as_str() == "bufferLoad.f32");
    assert_eq!(next.map(String::as_str), Some("bufferStore.f32"), "{ops:?}");

    let mut plain = store.to_vec();
    plain.extend_from_slice(&load);
    let ops = ops_of(&plain);
    assert!(ops.iter().any(|o| o == "bufferLoad.f32"), "{ops:?}");
    assert!(!ops.iter().any(|o| o == "bufferStore.f32"), "{ops:?}");
}

/// Controls: the same program without `s_barrier`, and one with `s_barrier` but no view read,
/// mark nothing globally coherent.
#[test]
fn a_compute_program_without_barrier_or_without_a_view_read_marks_nothing_coherent() {
    let store = mubuf(0x1C, 1, 0, 8, false, 0);
    let load = mubuf(0x00, 0, 1, 8, true, 0);
    let mut no_barrier = store.to_vec();
    no_barrier.extend_from_slice(&load);
    let mut no_read = store.to_vec();
    no_read.push(S_BARRIER);
    for (what, body) in [
        ("without s_barrier", no_barrier),
        ("without a view read", no_read),
    ] {
        let ops = ops_of(&body);
        let props = props0s(&ops);
        assert!(props.iter().any(|&p| p & 0x1000 != 0), "{what}: a UAV handle: {ops:?}");
        assert!(
            !props.iter().any(|&p| p & 0x4000 != 0),
            "{what}: no globally coherent handle: {ops:?}"
        );
    }
}
