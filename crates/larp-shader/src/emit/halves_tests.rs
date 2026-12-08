//! The masked 16-bit wave sum (`lower.rs` `half_sum`) on a host whose waves are 64 lanes wide.
//!
//! `WaveActiveSum` of halves, as the compiler expands it in `CS_TransposeVecMatMulAlignedOperation`
//! and its neighbours of the face graph: a whole-wave section (`s_or_saveexec_b64 -1` ...
//! `v_cndmask_b32` of +0 into the inactive lanes, DPP steps, `v_permlanex16`, `v_readlane`
//! steps, `s_mov_b64 exec, s[4:5]`), inside a per-lane branch. The console's lanes that are
//! elsewhere count as +0 in its tree, and after each step of the tree they hold their run's
//! partial sum all the same: a lane that is here reads its partner run's partial sum from the
//! first lane of that run that is here, and +0 from a run that has none (44b6a8dd). Two host
//! waves of 32 cannot read a partner run whose lanes are in the other wave, so that shape stays
//! refused.
//!
//! The words are the wave OR fixture of the old tree (`victory-shader` `wave.rs`,
//! `WAVE_OR_V7_TO_S7`) with `v_add_f16` (VOP2 opcode 50) for `v_or_b32` (28), which is the
//! compiler's FP16 sum: the same shape `wave.rs` follows as `Op::AddH`.

use super::lower::{self, Parts};
use crate::native::{ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource};
use crate::{ShaderError, io, ir, resource, structure};

const S_ENDPGM: u32 = 0xBF81_0000;

/// SOP1 `s_mov_b32 sdst, src0`.
const fn s_mov_b32(sdst: u8, src0: u8) -> u32 {
    0xBE80_0000 | (sdst as u32) << 16 | 0x03 << 8 | src0 as u32
}

/// SMEM `s_load_dwordx4 s[dst:dst+3], s[base:base+1], 0`.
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

/// The compiler's FP16 wave sum of `v7`'s low halves into `s7`, as a whole-wave section:
/// pairs, then two pairs side by side, then the 32-lane halves (`row_mirror`), then the two
/// host halves through `v_permlanex16` and `v_readlane`.
const SUM_V7_TO_S7: [u32; 20] = [
    0xBE84_25C1, // s_or_saveexec_b64 s[4:5], -1
    0xD501_0001,
    0x0012_0E80, // v_cndmask_b32 v1, 0, v7, s[4:5]
    0x6402_02E9,
    0xDE54_C101, // v_add_f16 v1, v1, v1 dpp8:[1,0,3,2,5,4,7,6]
    0x6402_02E9,
    0x9360_1201, // v_add_f16 v1, v1, v1 dpp8:[2,2,0,0,6,6,4,4]
    0x6402_02E9,
    0x0009_2401, // v_add_f16 v1, v1, v1 dpp8:[4,4,4,4,0,0,0,0]
    0x6402_02FA,
    0xFF09_4001, // v_add_f16 v1, v1, v1 row_mirror bound_ctrl:1
    0xD778_0002,
    0x0201_0101, // v_permlanex16_b32 v2, v1, 0, 0
    0x6402_0302, // v_add_f16 v1, v2, v1
    0xD760_0007,
    0x0001_4101, // v_readlane_b32 s7, v1, 32
    0x6402_0207, // v_add_f16 v1, s7, v1
    0xD760_0007,
    0x0001_0101, // v_readlane_b32 s7, v1, 0
    0xBEFE_0404, // s_mov_b64 exec, s[4:5]
];

/// The sum inside `if (v0 <= s0) { ... }` with `masked`: the lanes above `s0` are elsewhere
/// (a thread past the end of its data), and on the console count as +0.
fn sum_program(masked: bool) -> Vec<u32> {
    if !masked {
        let mut words = vec![0x7E0E_0301]; // v_mov_b32 v7, v1
        words.extend_from_slice(&SUM_V7_TO_S7);
        words.push(0x7E00_0207); // v_mov_b32 v0, s7
        words.extend_from_slice(&buffer_store_dword(0, 8, 0));
        words.push(S_ENDPGM);
        return words;
    }
    let mut words = vec![
        0x7E0E_0301, // v_mov_b32 v7, v1
        0x7D86_0000, // v_cmp_le_u32 vcc, s0, v0: v0 <= s0
        0xBE8C_246A, // s_and_saveexec_b64 s[12:13], vcc
        0xBF88_0000, // s_cbranch_execz to the restore of EXEC (offset filled in below)
    ];
    words.extend_from_slice(&SUM_V7_TO_S7);
    words.push(0x7E00_0207); // v_mov_b32 v0, s7
    words.extend_from_slice(&buffer_store_dword(0, 8, 0));
    let restore = words.len() as u32;
    words.push(0xBEFE_040C); // s_mov_b64 exec, s[12:13]
    words[3] |= restore - 4; // past the section and the store, to the restore
    words.push(S_ENDPGM);
    words
}

/// A console compute program of 64 threads: 4 dwords of root constants in `s0..s3` (copied to
/// `v1..v4`), the descriptor of a raw buffer from a table (user data `s4`) in `s[8:11]`, and
/// `body`.
fn native_of(body: &[u32]) -> NativeProgram {
    let mut words = vec![s_mov_b32(5, 0x80)];
    words.extend_from_slice(&s_load_dwordx4(8, 4));
    for i in 0..4u8 {
        words.push(vop1(0x001, i + 1, i as u16));
    }
    words.extend_from_slice(body);
    NativeProgram {
        stage: HwStage::Cs,
        wave64: true,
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
            rsrc2: 5 << 1, // 5 user SGPRs: s0..s4
            threads: [64, 1, 1],
        }),
        code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
    }
}

/// The program through structure, resources and I/O, lowered (the whole of what a translation
/// does before DXIL is written).
fn translate(native: &NativeProgram, p: &ir::Program) -> Result<(), ShaderError> {
    let st = structure::structure(p).expect("structure");
    let res = resource::track(p, &native.layout, native.stage, Some(&st)).expect("resource::track");
    let io = io::raise(p, native).expect("io::raise");
    lower::lower(&Parts {
        native,
        p,
        st: &st,
        io: &io,
        res: &res,
        inputs: Vec::new(),
        outputs: Vec::new(),
        prims: Vec::new(),
        mesh_stride: 0,
    })
    .map(|_| ())
}

/// [`translate`] on a host whose widest wave is 64 lanes (`wave32` false) or 32, as the tip's own
/// tests say it (`buffer_tests`' `translated`): `lower::TEST_HOST_WAVE32` is per thread, so this
/// test's wave is not another test's — `set_host_max_wave` is process-wide, and a lowering at 32
/// that another thread reads mid-translation splits its waves and refuses this program.
fn translate_on_host_wave(native: &NativeProgram, p: &ir::Program, wave32: bool) -> Result<(), ShaderError> {
    let was = lower::TEST_HOST_WAVE32.replace(Some(wave32));
    let got = translate(native, p);
    lower::TEST_HOST_WAVE32.set(was);
    got
}

/// A wave sum of halves inside a per-lane branch, on a host of 64-lane waves: the lanes that are
/// here read their partner run's partial sum from the first lane of it that is here, and the
/// absent lanes count as the console's +0 (`half_sum`'s masked path). Two host waves of 32
/// cannot read a partner run in the other wave, and still refuse.
#[test]
fn a_sum_of_halves_where_not_every_lane_runs_translates_on_a_wave_of_64() {
    let native = native_of(&sum_program(true));
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    // the sum reaches the lowering as one: six additions of halves in a whole-wave section
    assert_eq!(
        p.blocks.iter().flat_map(|b| &b.insts).filter(|i| i.name() == "v_add_f16").count(),
        6,
        "the fixture is the compiler's six-step sum of halves"
    );
    let got = translate_on_host_wave(&native, &p, false);
    // two host waves of 32: still refused, the partner run is in the other wave
    let halves = translate_on_host_wave(&native, &p, true);
    assert!(
        got.is_ok(),
        "a sum of halves where not every lane runs, on a wave of 64: {got:?}"
    );
    assert!(
        matches!(
            halves,
            Err(ShaderError::Unsupported {
                what: "a wave sum of 16-bit floats where not every lane runs",
                ..
            })
        ),
        "the same on two host waves of 32: {halves:?}"
    );
}

/// The same sum where every lane runs: the sum read from the lane whose number differs in one
/// bit, on a host wave of 64 and on two host waves of 32 that exchange their halves' sums. The
/// path the masked case does not take, unchanged by it.
#[test]
fn a_sum_of_halves_where_every_lane_runs_translates_on_waves_of_64_and_of_32() {
    let native = native_of(&sum_program(false));
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("ir::build");
    for (host, wave32) in [(64, false), (32, true)] {
        let got = translate_on_host_wave(&native, &p, wave32);
        assert!(got.is_ok(), "a sum of halves over the wave, on waves of {host}: {got:?}");
    }
}
