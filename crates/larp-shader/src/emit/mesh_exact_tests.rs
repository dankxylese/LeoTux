//! `LARP_MESH_EXACT=1` (the exact lowering, `emit::meshexact`): the count plan's
//! group-uniformity.
//!
//! The console program sends a mesh group's own vertex and primitive counts from
//! one allocation request (`s_sendmsg` 9, `m0 = vertices | primitives << 12`); the
//! counts reach `m0` through the Xbox DXC idiom `v_cndmask_b32` ->
//! `v_readfirstlane_b32` (the `(1, 1)` substitution for an empty or oversized
//! meshlet). The exact (`Live`) lowering calls `setMeshOutputCounts` with those
//! two values in **every** lane and gates its vertex/primitive culls with them,
//! so they must be the same number in every lane of the group.
//!
//! A mesh program never sets this tree's `exchange`/`halves` (built only for
//! compute programs), so `v_readfirstlane_b32` lowers to `waveReadLaneFirst`
//! over the host wave; a console wave64 group of 128 threads is four host waves
//! of 32, and host waves 1 and 3 read their own lane 0 (thread 32 / 96) where
//! the console's wave-0 scalar is thread 0's. A count cone that touches a
//! per-lane value therefore is not group-uniform on the host: the plan must not
//! be taken (the maxima form is kept, `plan`'s `counts not uniform`), while the
//! title's canonical uniform cone (user data + `MeshGroup` through the same
//! `v_cndmask_b32` -> `v_readfirstlane_b32` pair) stays exact.
//!
//! The two programs below are the title's mesh program shape: wave64, 128
//! threads, maxima 128 x 128, thread id in v0 from `s_bfe_u32 s3` and `v_mbcnt`,
//! MeshGroup via `v_readfirstlane v5`, the `oob` `(1, 1)` workaround, the
//! `tid == 0` guarded allocation block (`s_cmpx_eq` EXEC + `s_cbranch_execz`),
//! the culled fallback export, and the `s28 > v0` / `s22 > v0` real exports.

use crate::native::{HwStage, MeshIo, NativeProgram, RootParam, RootType, StageIo};
use crate::{io, ir, resource, structure};

use super::container::SigElement;
use super::{lower, shader};

const S_ENDPGM: u32 = 0xBF81_0000;

const fn sop1(op: u32, sdst: u8, src0: u8) -> u32 {
    0xBE80_0000 | (sdst as u32) << 16 | (op << 8) | src0 as u32
}

const fn sop2(op: u32, sdst: u8, src0: u8, src1: u8) -> u32 {
    (2u32 << 30) | (op << 23) | ((sdst as u32) << 16) | ((src1 as u32) << 8) | src0 as u32
}

const fn sopk(op: u32, sdst: u8, imm: u16) -> u32 {
    (0xBu32 << 28) | (op << 23) | ((sdst as u32) << 16) | imm as u32
}

const fn sopc(op: u32, src0: u8, src1: u8) -> u32 {
    0xBF00_0000 | (op << 16) | ((src1 as u32) << 8) | src0 as u32
}

const fn sopp(op: u32, imm: u16) -> u32 {
    0xBF80_0000 | (op << 16) | imm as u32
}

const fn vop1(op: u16, vdst: u8, src0: u16) -> u32 {
    0x7E00_0000 | (vdst as u32) << 17 | (op as u32) << 9 | (src0 as u32 & 0x1FF)
}

const fn vopc(op: u32, vsrc1: u8, src0: u16) -> u32 {
    0x7C00_0000 | (op << 17) | (vsrc1 as u32) << 9 | (src0 as u32 & 0x1FF)
}

const fn vop3(op: u32, vdst: u8, src0: u16, src1: u16, src2: u16) -> [u32; 2] {
    [
        0xD400_0000 | (op << 16) | vdst as u32,
        (src2 as u32) << 18 | (src1 as u32) << 9 | src0 as u32,
    ]
}

/// The title's mesh program, wave64, 128 threads; with `lane_counts` the vertex
/// count is `v_readfirstlane(v0 + s8)` (a `flat`-derived value, the
/// multi-instance shape), else `s8 | v_readfirstlane(v5)` (user data + MeshGroup,
/// the title's canonical uniform cone).
fn title_mesh(lane_counts: bool) -> NativeProgram {
    let mut w: Vec<u32> = Vec::new();
    // v0 = flat thread id: (s3 bits 24-27) << 6 + mbcnt(lane).
    w.push(sop2(0x27, 10, 3, 0xFF)); // s_bfe_u32 s10, s3, <literal>
    w.push((4u32 << 16) | 24); // literal: width 4, offset 24 (the wave index)
    w.extend(vop3(0x365, 0, 193, 128, 0)); // v_mbcnt_lo_u32_b32 v0, -1, 0
    w.extend(vop3(0x366, 0, 193, 256, 0)); // v_mbcnt_hi_u32_b32 v0, -1, v0
    w.extend(vop3(0x346, 0, 10, 128 + 6, 256)); // v_lshl_add_u32 v0, s10, 6, v0
    w.push(vop1(0x001, 1, 242)); // v_mov_b32 v1, 1.0 (vertex position)
    w.push(vop1(0x001, 3, 128)); // v_mov_b32 v3, 0 (primitive indices)
    w.push(vop1(0x002, 12, 256 + 5)); // v_readfirstlane_b32 s12, v5 (MeshGroup)
    if lane_counts {
        w.extend(vop3(0x125, 2, 256, 8, 0)); // v_add_nc_u32 v2, v0, s8
        w.push(vop1(0x002, 22, 256 + 2)); // v_readfirstlane_b32 s22, v2
        w.push(sop1(0x03, 28, 9)); // s_mov_b32 s28, s9
    } else {
        w.push(sop2(0x10, 22, 8, 12)); // s_or_b32 s22, s8, s12
        w.push(sop1(0x03, 28, 9)); // s_mov_b32 s28, s9
    }
    // oob (count 0 or > 128) -> masks in s[0:1] (any) and s[2:3] (recomputed).
    w.push(sopc(0x06, 22, 128)); // s_cmp_eq_u32 s22, 0
    w.push(sopk(0x00, 14, 128)); // s_movk_i32 s14, 128
    w.push(sop2(0x0B, 0, 126, 128)); // s_cselect_b64 s[0:1], EXEC, 0
    w.push(sopc(0x06, 28, 128)); // s_cmp_eq_u32 s28, 0
    w.push(sop2(0x0B, 2, 126, 128)); // s_cselect_b64 s[2:3], EXEC, 0
    w.push(sopc(0x0A, 14, 22)); // s_cmp_lt_u32 s14, s22
    w.push(sop2(0x0B, 4, 126, 128)); // s_cselect_b64 s[4:5], EXEC, 0
    w.push(sopc(0x0A, 14, 28)); // s_cmp_lt_u32 s14, s28
    w.push(sop2(0x0B, 6, 126, 128)); // s_cselect_b64 s[6:7], EXEC, 0
    w.push(sop2(0x11, 0, 0, 2)); // s_or_b64 s[0:1], s[0:1], s[2:3]
    w.push(sop2(0x11, 2, 4, 6)); // s_or_b64 s[2:3], s[4:5], s[6:7]
    w.push(sop2(0x11, 0, 2, 0)); // s_or_b64 s[0:1], s[2:3], s[0:1]
    // The (1, 1) substitution: v6/v7 = any-oob ? 1 : s22/s28.
    w.extend(vop3(0x101, 6, 128, 129, 0)); // v_cndmask_b32 v6, 0, 1, s[0:1]
    w.push(vop1(0x002, 0, 256 + 6)); // v_readfirstlane_b32 s0, v6
    w.push(sop2(0x0E, 0, 129, 0)); // s_and_b32 s0, 1, s0
    w.push(sopc(0x06, 0, 129)); // s_cmp_eq_u32 s0, 1
    w.push(sop1(0x04, 0, 126)); // s_mov_b64 s[0:1], EXEC
    w.push(sop2(0x0B, 2, 126, 128)); // s_cselect_b64 s[2:3], EXEC, 0
    w.extend(vop3(0x101, 6, 22, 129, 2)); // v_cndmask_b32 v6, s22, 1, s[2:3]
    w.extend(vop3(0x101, 7, 28, 129, 2)); // v_cndmask_b32 v7, s28, 1, s[2:3]
    w.push(sop2(0x13, 4, 2, 193)); // s_xor_b64 s[4:5], s[2:3], -1
    w.push(vop1(0x002, 6, 256 + 6)); // v_readfirstlane_b32 s6, v6
    w.push(vop1(0x002, 7, 256 + 7)); // v_readfirstlane_b32 s7, v7
    // tid == 0 -> the allocation block; the rest of the wave skips to the join.
    w.push(vopc(0xD2, 0, 128)); // v_cmpx_eq_u32 0, v0 (EXEC = tid == 0)
    let br_skip_alloc = w.len();
    w.push(sopp(0x08, 0)); // s_cbranch_execz bb_join
    // bb_alloc: m0 = s6 | s7 << 12, s_sendmsg 9; not oob -> bb_join.
    w.push(sop2(0x1E, 7, 7, 128 + 12)); // s_lshl_b32 s7, s7, 12
    w.push(sop2(0x15, 106, 126, 2)); // s_andn2_b64 vcc, EXEC, s[2:3]
    w.push(sop2(0x10, 6, 7, 6)); // s_or_b32 s6, s7, s6
    w.push(sop1(0x03, 124, 6)); // s_mov_b32 m0, s6
    w.push(sopp(0x10, 9)); // s_sendmsg GS_ALLOC_REQ (9)
    let br_skip_oob = w.len();
    w.push(sopp(0x07, 0)); // s_cbranch_vccnz bb_join
    // bb_oob: the culled fallback primitive and the off position.
    w.push(sopp(0x0A, 0)); // s_barrier
    w.push(vop1(0x038, 6, 129)); // v_bfrev_b32 v6, 1 -> 0x80000000
    w.extend([0xF800_08C0, 0x0000_0000]); // exp pos0 off, done
    w.extend([0xF800_0941, 0x0000_0006]); // exp prim v6, done
    // bb_join: restore EXEC, barrier, real primitive export (s28 > v0).
    let bb_join = w.len();
    w.push(sop1(0x04, 126, 0)); // s_mov_b64 EXEC, s[0:1]
    w.push(sopp(0x0A, 0)); // s_barrier
    w.push(vopc(0xC4, 0, 28)); // v_cmp_gt_u32 vcc, s28, v0
    w.push(sop2(0x0F, 0, 106, 4)); // s_and_b64 s[0:1], vcc, s[4:5]
    w.push(sop1(0x24, 6, 0)); // s_and_saveexec_b64 s[6:7], s[0:1]
    let br_skip_prim = w.len();
    w.push(sopp(0x08, 0)); // s_cbranch_execz bb_vert_chk
    w.extend([0xF800_0941, 0x0000_0003]); // exp prim v3, done
    // bb_vert_chk: real vertex export (s22 > v0).
    let bb_vert_chk = w.len();
    w.push(sop1(0x04, 126, 6)); // s_mov_b64 EXEC, s[6:7]
    w.push(vopc(0xC4, 0, 22)); // v_cmp_gt_u32 vcc, s22, v0
    w.push(sop2(0x0F, 0, 106, 4)); // s_and_b64 s[0:1], vcc, s[4:5]
    w.push(sop1(0x24, 0, 0)); // s_and_saveexec_b64 s[0:1], s[0:1]
    let br_skip_vert = w.len();
    w.push(sopp(0x08, 0)); // s_cbranch_execz bb_end
    w.extend([0xF800_08CF, 0x0101_0101]); // exp pos0 v1, v1, v1, v1, done
    let bb_end = w.len();
    w.push(S_ENDPGM);

    let patch = |words: &mut [u32], at: usize, target: usize| {
        let rel = (target as isize - (at as isize + 1)) as i16 as u16;
        words[at] = (words[at] & 0xFFFF_0000) | u32::from(rel);
    };
    patch(&mut w, br_skip_alloc, bb_join);
    patch(&mut w, br_skip_oob, bb_join);
    patch(&mut w, br_skip_prim, bb_vert_chk);
    patch(&mut w, br_skip_vert, bb_end);

    NativeProgram {
        stage: HwStage::Ms,
        wave64: true,
        vgprs: 8,
        layout: vec![RootParam {
            root: RootType::Constants,
            table_offset_dwords: 0,
            sgprs: 2,
            base_register: 0,
            user_data: 0,
            slot: 0,
        }],
        used: Vec::new(),
        io: StageIo::Ms(MeshIo {
            outputs: Vec::new(),
            clip_cntl: 0,
            threads: 128,
            max_vertices: 128,
            max_primitives: 128,
            topology: 2,
            lds_bytes: 0,
        }),
        code: w.iter().flat_map(|x| x.to_le_bytes()).collect(),
    }
}

/// The program lowered in the exact (`Live`) mode, with the lowered class and the
/// `dx.op` calls it recorded.
fn lowered(lane_counts: bool) -> (lower::Lowered, Vec<String>) {
    let native = title_mesh(lane_counts);
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
    let raised: io::Io = io::raise(&p, &native).expect("io::raise");
    let pos = SigElement {
        name: "SV_Position".into(),
        index: 0,
        kind: 3,
        comp: 9,
        interp: 0,
        row: Some(0),
        col: 0,
        cols: 4,
        usage: 15,
        half: false,
    };
    super::meshexact::with_mode(super::MeshExact::Live, || {
        shader::recording(|| {
            lower::lower(&lower::Parts {
                native: &native,
                p: &p,
                st: &st,
                io: &raised,
                res: &res,
                inputs: Vec::new(),
                outputs: vec![pos],
                prims: Vec::new(),
                mesh_stride: 128,
            })
            .expect("lower the title's mesh")
        })
    })
}

/// The title's canonical mesh program (counts from user data + MeshGroup): the
/// count cone is group-uniform, so the plan holds and the exact call is made at
/// the plan block's exit, after the program's own count computation.
#[test]
fn the_title_mesh_program_keeps_the_exact_call() {
    let (l, ops) = lowered(false);
    assert_eq!(l.mesh_class, Some("exact"), "the uniform cone keeps its plan: {:?}", l.mesh_class);
    assert!(l.mesh_plan.is_some());
    let call = ops.iter().position(|o| o == "setMeshOutputCounts").expect("a count call");
    let read = ops.iter().position(|o| o == "waveReadLaneFirst.i32").expect("the count read");
    assert!(read < call, "the exact call follows the program's count computation: {ops:?}");
}

/// A mesh program whose counts come from a `flat`-derived value
/// (`v_readfirstlane(v0 + s8)`): its count cone is not group-uniform on the
/// host (host waves 1 and 3 of the console wave read thread 32 / 96), so the
/// plan must not be taken: the maxima form stays and the class names why.
#[test]
fn a_mesh_program_whose_counts_depend_on_the_lane_keeps_the_maxima_form() {
    let (l, ops) = lowered(true);
    assert_eq!(
        l.mesh_class,
        Some("counts not uniform"),
        "a lane-derived count cone must keep the maxima form"
    );
    assert!(l.mesh_plan.is_none(), "no count plan for a non-uniform cone");
    let call = ops.iter().position(|o| o == "setMeshOutputCounts").expect("a count call");
    let read = ops.iter().position(|o| o == "waveReadLaneFirst.i32").expect("the count read");
    assert!(call < read, "the maxima call is made in the prologue, before the program: {ops:?}");
}

/// A second shape: a wave32 mesh program of 128 threads whose allocation request
/// is guarded by the wave index (`MergedWaveInfo >> 24 == 0`), counts in user
/// data (`s8`, `s9`) or from the merged-wave info (`s3`). User-data counts are
/// uniform; a count taken from `s3` differs per console wave and is not.
fn simple_mesh(verts: u8, prims: u8) -> NativeProgram {
    let words: &[u32] = &[
        sop2(0x20, 10, 3, 128 + 24), // s_lshr_b32 s10, s3, 24 (the wave index)
        sopc(0x06, 10, 128), // s_cmp_eq_u32 s10, 0
        sopp(0x04, 4), // s_cbranch_scc0: waves 1..3 skip the request
        sop2(0x1E, 11, prims, 128 + 12), // s_lshl_b32 s11, s<prims>, 12
        sop2(0x10, 11, 11, verts), // s_or_b32 s11, s11, s<verts>
        sop1(0x03, 124, 11), // s_mov_b32 m0, s11
        sopp(0x10, 9), // s_sendmsg GS_ALLOC_REQ (9)
        vop1(0x001, 0, 128), // v_mov_b32 v0, 0 (primitive indices)
        vop1(0x001, 1, 242), // v_mov_b32 v1, 1.0 (position)
        0xF800_0141, 0x0000_0000, // exp prim v0, off, off, off
        0xF800_08CF, 0x0101_0101, // exp pos0 v1, v1, v1, v1, done
        S_ENDPGM,
    ];
    NativeProgram {
        stage: HwStage::Ms,
        wave64: false,
        vgprs: 4,
        layout: vec![RootParam {
            root: RootType::Constants,
            table_offset_dwords: 0,
            sgprs: 2,
            base_register: 0,
            user_data: 0,
            slot: 0,
        }],
        used: Vec::new(),
        io: StageIo::Ms(MeshIo {
            outputs: Vec::new(),
            clip_cntl: 0,
            threads: 128,
            max_vertices: 128,
            max_primitives: 128,
            topology: 2,
            lds_bytes: 0,
        }),
        code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
    }
}

fn lowered_simple(verts: u8, prims: u8) -> lower::Lowered {
    let native = simple_mesh(verts, prims);
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
    let raised: io::Io = io::raise(&p, &native).expect("io::raise");
    let pos = SigElement {
        name: "SV_Position".into(),
        index: 0,
        kind: 3,
        comp: 9,
        interp: 0,
        row: Some(0),
        col: 0,
        cols: 4,
        usage: 15,
        half: false,
    };
    super::meshexact::with_mode(super::MeshExact::Live, || {
        lower::lower(&lower::Parts {
            native: &native,
            p: &p,
            st: &st,
            io: &raised,
            res: &res,
            inputs: Vec::new(),
            outputs: vec![pos],
            prims: Vec::new(),
            mesh_stride: 128,
        })
        .expect("lower the simple mesh")
    })
}

#[test]
fn user_data_counts_are_exact_and_a_merged_wave_info_count_is_not() {
    assert_eq!(lowered_simple(8, 9).mesh_class, Some("exact"), "user-data counts are uniform");
    assert_eq!(
        lowered_simple(3, 9).mesh_class,
        Some("counts not uniform"),
        "a count from the merged-wave info differs per console wave"
    );
}
