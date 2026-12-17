//! Host float fast-paths (`LARP_HOST_FLOAT`): bit 0 native `FMax`/`FMin`, bit 1
//! `legacy_mul` with one never-zero factor, bit 2 `med3` clamp for two non-NaN
//! constants, bit 3 plain-product `legacy_mul`. Bits 0..2 ported from larpcity
//! `6dfc156c`/`236f4d10` (#484, #3059); bit 3 is the fork fast-math form
//! measured in larp-amd #1386.
//!
//! These run on the host (no GPU device): they lower a tiny console compute
//! program and read the emitted DXIL, pinning that each bit is inactive until
//! `LARP_HOST_FLOAT` enables it, that the default (off) output is the master's,
//! that the signed finite legacy-multiply form keeps its zero compares without
//! bit 3, and that bit 3 drops them for the plain `fmul`.
//! The bit-exact GPU/WARP cases live in `buffer_tests` (`host_float_tests`).

use crate::native::{
    ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource,
};
use crate::{io, ir, resource, structure};

use super::lower::{self, Parts};

const S_ENDPGM: u32 = 0xBF81_0000;

const fn s_mov_b32(sdst: u8, src0: u8) -> u32 {
    0xBE80_0000 | (sdst as u32) << 16 | 0x03 << 8 | src0 as u32
}

const fn s_load_dwordx4(dst: u8, base: u8) -> [u32; 2] {
    [0x3D << 26 | 0x02 << 18 | (dst as u32) << 6 | (base as u32 >> 1), 125 << 25]
}

/// VOP1 `op vdst, src0` (`src0`: 0..105 = SGPR, 128..=255 = inline/literal,
/// 256.. = VGPR).
const fn vop1(op: u16, vdst: u8, src0: u16) -> u32 {
    0x7E00_0000 | (vdst as u32) << 17 | (op as u32) << 9 | (src0 as u32 & 0x1FF)
}

/// VOP2 `op vdst, src0, vsrc1`.
const fn vop2(op: u32, vdst: u8, vsrc1: u8, src0: u16) -> u32 {
    (op << 25) | ((vdst as u32) << 17) | ((vsrc1 as u32) << 9) | (src0 as u32 & 0x1FF)
}

/// VOP3 `v_med3_f32 vdst, src0, src1, src2`.
const fn vop3_med3(vdst: u8, src0: u16, src1: u16, src2: u16) -> [u32; 2] {
    [
        (0x35 << 26) | (0x157 << 16) | (vdst as u32),
        ((src2 as u32) << 18) | ((src1 as u32) << 9) | (src0 as u32),
    ]
}

const fn vgpr(n: u8) -> u16 {
    256 + n as u16
}

const fn mubuf(op: u8, vdata: u8, srsrc: u8, byte_off: u16) -> [u32; 2] {
    [
        0x38 << 26 | (op as u32) << 18 | (byte_off as u32 & 0xFFF),
        0x80 << 24 | ((srsrc as u32 >> 2) & 0x1F) << 16 | (vdata as u32) << 8,
    ]
}

/// A one-thread console compute program whose root constants `s0..s3` land in
/// `v1..v4`, runs `body`, stores `v0` to byte 0 of a raw UAV and ends. Lowered
/// straight through `lower` (the same entry `build_valu_cs` takes).
fn dxil_of(body: &[u32]) -> Vec<u8> {
    let mut words = vec![s_mov_b32(5, 0x80)];
    words.extend_from_slice(&s_load_dwordx4(8, 4));
    for i in 0..4u8 {
        words.push(vop1(0x001, i + 1, i as u16));
    }
    words.extend_from_slice(body);
    words.extend_from_slice(&mubuf(0x1C, 0, 8, 0));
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
    let res =
        resource::track(&p, &native.layout, native.stage, Some(&st)).expect("resource::track");
    let stage_io = io::raise(&p, &native).expect("io::raise");
    lower::lower(&Parts {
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
    .expect("lower")
    .dxil
}

struct ResetFloatBits(Option<u32>);
impl Drop for ResetFloatBits {
    fn drop(&mut self) {
        lower::set_test_host_float_bits(self.0);
    }
}

fn with_float_bits<R>(bits: u32, f: impl FnOnce() -> R) -> R {
    let prev = lower::set_test_host_float_bits(Some(bits));
    let _guard = ResetFloatBits(prev);
    f()
}

struct ResetShaderOpt(Option<u32>);
impl Drop for ResetShaderOpt {
    fn drop(&mut self) {
        super::set_test_shader_opt(self.0);
    }
}

fn with_shader_opt<R>(passes: u32, f: impl FnOnce() -> R) -> R {
    let prev = super::set_test_shader_opt(Some(passes));
    let _guard = ResetShaderOpt(prev);
    f()
}

fn fnv(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// `LARP_HOST_FLOAT`'s words and bitmask: trimmed, case-insensitive `0`/`off`
/// (off), `1`/`on` (bits 0..2, the exact forms), or a decimal or `0x`-hex
/// bitmask masked to bits 0..3; default off. `on` stays `0b111`: bit 3 is the
/// inexact plain product and is asked for explicitly (`8`).
#[test]
fn the_switch_parses_as_upstream_documents_it() {
    assert_eq!(lower::parse_host_float_bits(None), 0, "unset is off");
    for off in ["", "0", " 0 ", "off", "OFF", " off "] {
        assert_eq!(lower::parse_host_float_bits(Some(off)), 0, "{off:?}");
    }
    for on in ["1", " 1 ", "on", "ON", " on "] {
        assert_eq!(lower::parse_host_float_bits(Some(on)), 0b111, "{on:?}");
    }
    for (word, bits) in [
        ("2", 0b010),
        ("3", 0b011),
        ("4", 0b100),
        ("5", 0b101),
        ("6", 0b110),
        ("7", 0b111),
        (" 7\n", 0b111),
        ("8", 0b1000),
        ("9", 0b1001),
        ("10", 0b1010),
        ("12", 0b1100),
        ("14", 0b1110),
        ("15", 0b1111),
        ("0x8", 0b1000),
        ("0x9", 0b1001),
        ("0Xf", 0b1111),
        (" 0x8\n", 0b1000),
        ("0x10", 0),
    ] {
        assert_eq!(lower::parse_host_float_bits(Some(word)), bits, "{word:?}");
    }
    // Not the crate's switch words, and no hex prefix without `0x`.
    for other in ["true", "yes", "-1", "garbage", "3x", "0x"] {
        assert_eq!(lower::parse_host_float_bits(Some(other)), 0, "{other:?}");
    }
    assert_eq!(lower::resolve_host_float_bits(0b111), 0b111);
    assert_eq!(lower::resolve_host_float_bits(0b101), 0b101);
    assert_eq!(lower::resolve_host_float_bits(0b1000), 0b1000);
    assert_eq!(lower::resolve_host_float_bits(0b1111), 0b1111);
    assert_eq!(lower::resolve_host_float_bits(0b10000), 0);
    assert!(
        crate::SWITCHES.contains(&"LARP_HOST_FLOAT"),
        "the switch changes translated code and must key the shader cache"
    );
}

/// With the switch at its default (unset -> 0), the translated output is the
/// master's for a program exercising all three families. The number is the
/// FNV-1a of the DXIL at master `ef8c3c30` before this change (2804 bytes).
#[test]
fn default_off_output_is_identical_to_master() {
    let fixture = [
        vop2(0x10, 5, 2, vgpr(1)), // v5 = max(v1, v2)
        vop2(0x0F, 6, 2, vgpr(1)), // v6 = min(v1, v2)
        vop2(0x07, 7, 6, vgpr(5)), // v7 = legacy_mul(v5, v6)
        vop2(0x07, 8, 7, 244),     // v8 = legacy_mul(v7, 2.0)
        vop3_med3(0, vgpr(8), 243, 242)[0], // v0 = med3(v8, -1.0, 1.0)
        vop3_med3(0, vgpr(8), 243, 242)[1],
    ];
    let dxil = with_float_bits(0, || dxil_of(&fixture));
    assert_eq!(dxil.len(), 2804);
    assert_eq!(fnv(&dxil), 0xeeaf_e707_aadb_897b);
}

const fn v_mov_lit(vdst: u8, lit: u32) -> [u32; 2] {
    [vop1(0x01, vdst, 0xFF), lit]
}

/// Each bit changes only its own family of instructions, and nothing until the
/// switch names it (upstream `bitmask_isolates_each_fast_path_in_emitted_dxil`,
/// plus the lowerer seen with the clean-up passes off).
#[test]
fn each_bit_only_changes_its_own_lowering() {
    // Bit 0: FMax/FMin only.
    for op in [0x10u32, 0x0F] {
        let body = [vop2(op, 0, 2, vgpr(1))];
        let d0 = with_float_bits(0, || dxil_of(&body));
        let d1 = with_float_bits(1, || dxil_of(&body));
        let d2 = with_float_bits(2, || dxil_of(&body));
        let d4 = with_float_bits(4, || dxil_of(&body));
        assert_ne!(d0, d1, "op {op:#x}: bit 0 must change its lowering");
        assert_eq!(d0, d2, "op {op:#x}: bit 1 must not affect it");
        assert_eq!(d0, d4, "op {op:#x}: bit 2 must not affect it");
        let d8 = with_float_bits(8, || dxil_of(&body));
        assert_eq!(d0, d8, "op {op:#x}: bit 3 must not affect it");
    }

    // Bit 1: legacy_mul with one never-zero factor. Two dynamic operands stay
    // unchanged until bit 3.
    let dynamic_mul = [vop2(0x07, 0, 2, vgpr(1))];
    let m0 = with_float_bits(0, || dxil_of(&dynamic_mul));
    for (bits, what) in [
        (1, "bit 0"),
        (2, "bit 1"),
        (4, "bit 2"),
        (7, "bits 0..2"),
    ] {
        let got = with_float_bits(bits, || dxil_of(&dynamic_mul));
        assert_eq!(got, m0, "{what} must leave two dynamic legacy_mul operands unchanged");
    }

    // Bit 3: legacy_mul drops the guards and emits the plain product, matching
    // `v_mul_f32` byte for byte. With the clean-up passes off the lowerer alone
    // must produce it (including a zero constant factor, where the baseline
    // folds to +0).
    let plain_mul = [vop2(0x08, 0, 2, vgpr(1))];
    let plain0 = with_float_bits(0, || dxil_of(&plain_mul));
    let d8 = with_float_bits(8, || dxil_of(&dynamic_mul));
    let d15 = with_float_bits(15, || dxil_of(&dynamic_mul));
    assert_ne!(d8, m0, "bit 3 must drop the legacy_mul guards");
    assert_eq!(d8, plain0, "bit 3 must emit the plain fmul");
    assert_eq!(d15, plain0, "bit 3 with every bit set must emit the plain fmul");
    with_shader_opt(0, || {
        let base = with_float_bits(0, || dxil_of(&dynamic_mul));
        let plain = with_float_bits(0, || dxil_of(&plain_mul));
        let fast = with_float_bits(8, || dxil_of(&dynamic_mul));
        assert_eq!(fast, plain, "passes off: bit 3 emits the plain fmul");
        assert!(fast.len() < base.len(), "bit 3 must not bloat the DXIL");
        let zero_legacy = [vop2(0x07, 0, 2, 128)]; // legacy_mul(0.0, v2)
        let zero_plain = [vop2(0x08, 0, 2, 128)]; // 0.0 * v2, plain
        let z0 = with_float_bits(0, || dxil_of(&zero_legacy));
        let zp = with_float_bits(0, || dxil_of(&zero_plain));
        let z8 = with_float_bits(8, || dxil_of(&zero_legacy));
        assert_ne!(z0, zp, "master folds a zero factor of legacy_mul to +0");
        assert_eq!(z8, zp, "bit 3 gives the plain product even for a zero factor");
    });

    // Bit 1's own shortcut: with the clean-up passes off, a normal constant
    // factor is seen directly (one compare instead of two), while a subnormal
    // literal is not a normal constant and stays as the baseline.
    with_shader_opt(0, || {
        let normal_const = [vop2(0x07, 0, 1, 244)]; // 2.0 * v1
        let subnormal = [vop2(0x07, 0, 1, 0xFF), 0x0000_0001];
        let base = with_float_bits(0, || dxil_of(&normal_const));
        let b1 = with_float_bits(1, || dxil_of(&normal_const));
        let b2 = with_float_bits(2, || dxil_of(&normal_const));
        let b4 = with_float_bits(4, || dxil_of(&normal_const));
        assert_eq!(b1, base, "bit 0 must not affect legacy_mul");
        assert_eq!(b4, base, "bit 2 must not affect legacy_mul");
        assert_ne!(b2, base, "bit 1 must change legacy_mul with a normal constant");
        assert!(b2.len() < base.len(), "bit 1 must not bloat the DXIL");
        let sub0 = with_float_bits(0, || dxil_of(&subnormal));
        let sub2 = with_float_bits(2, || dxil_of(&subnormal));
        assert_eq!(sub2, sub0, "a subnormal constant must not take the normal-constant shortcut");
    });

    // Bit 2: med3 with two non-NaN inline constants, all three positions.
    for perm in [
        [vgpr(1), 128u16, 242u16], // (v, 0.0, 1.0)
        [128u16, vgpr(1), 242u16], // (0.0, v, 1.0)
        [128u16, 242u16, vgpr(1)], // (0.0, 1.0, v)
    ] {
        let body = vop3_med3(0, perm[0], perm[1], perm[2]);
        let d0 = with_float_bits(0, || dxil_of(&body));
        let d1 = with_float_bits(1, || dxil_of(&body));
        let d2 = with_float_bits(2, || dxil_of(&body));
        let d4 = with_float_bits(4, || dxil_of(&body));
        assert_eq!(d0, d1, "bit 0 must not affect med3");
        assert_eq!(d0, d2, "bit 1 must not affect med3");
        assert_ne!(d0, d4, "bit 2 must change the two-constant med3 clamp");
        let d8 = with_float_bits(8, || dxil_of(&body));
        assert_eq!(d0, d8, "bit 3 must not affect med3");
    }

    // No clamp when a constant is NaN or all three operands are dynamic.
    let mut nan_med = v_mov_lit(2, 0x7FC0_0000).to_vec();
    nan_med.extend_from_slice(&v_mov_lit(3, 1.0f32.to_bits()));
    nan_med.extend_from_slice(&vop3_med3(0, vgpr(1), vgpr(2), vgpr(3)));
    assert_eq!(
        with_float_bits(0, || dxil_of(&nan_med)),
        with_float_bits(4, || dxil_of(&nan_med)),
        "a NaN constant must fall back to the baseline med3"
    );
    let dynamic_med = vop3_med3(0, vgpr(1), vgpr(2), vgpr(3));
    assert_eq!(
        with_float_bits(0, || dxil_of(&dynamic_med)),
        with_float_bits(4, || dxil_of(&dynamic_med)),
        "three dynamic operands must fall back to the baseline med3"
    );
}

/// A constant half widened by `v_cvt_f32_f16` becomes the f32 constant at
/// lowering time: no `legacyF16ToF32` call is emitted, so the module is much
/// smaller than the same conversion of a register (the value itself is the
/// exhaustive widen model's, and the med3 test reads it back as a constant).
#[test]
fn immediate_half_widen_folds_to_a_float_constant() {
    // half 0x4200 is 3.0, whose f32 bits are 0x40400000.
    let convert = [vop1(0x00B, 0, 0xFF), 0x4200];
    let dynamic = [vop1(0x00B, 0, vgpr(1))];
    let folded = dxil_of(&convert);
    let called = dxil_of(&dynamic);
    assert!(
        folded.len() + 50 < called.len(),
        "the immediate widen must not emit the conversion call ({} vs {} bytes)",
        folded.len(),
        called.len()
    );
}

/// Folding the two half clamp constants to f32 constants lets the bit-2
/// `med3` clamp fire at a site whose constants arrived through
/// `legacyF16ToF32` of immediates.
#[test]
fn folded_half_immediates_unlock_the_med3_clamp() {
    let body = [
        vop1(0x00B, 1, 0xFF),
        0xBC00, // v1 = -1.0 (half)
        vop1(0x00B, 2, 0xFF),
        0x3C00, // v2 = +1.0 (half)
        vop3_med3(0, vgpr(4), vgpr(1), vgpr(2))[0], // v0 = med3(v4, v1, v2)
        vop3_med3(0, vgpr(4), vgpr(1), vgpr(2))[1],
    ];
    let off = with_float_bits(0, || dxil_of(&body));
    let clamp = with_float_bits(4, || dxil_of(&body));
    assert_ne!(
        clamp, off,
        "bit 2 must clamp med3 with two folded half constants"
    );
    assert!(
        clamp.len() < off.len(),
        "the clamp must be shorter than the NaN-safe med3"
    );
}

/// The legacy multiply's `0 * anything = +0` rule, signed zero included
/// (upstream `236f4d10`): a plain `fmul` turns `-3 * 0` and `5 * -0` into -0,
/// which a later reciprocal, sign or `< 0` tells apart from +0.
#[test]
fn signed_finite_legacy_mul_keeps_its_zero_compares() {
    let signed_legacy = [
        vop1(0x005, 3, vgpr(1)), // v_cvt_f32_i32 v3, v1 (finite, either sign)
        vop1(0x005, 4, vgpr(2)), // v_cvt_f32_i32 v4, v2 (finite, either sign)
        vop2(0x07, 0, 4, vgpr(3)), // v0 = legacy_mul(v3, v4)
    ];
    let signed_plain = [
        vop1(0x005, 3, vgpr(1)),
        vop1(0x005, 4, vgpr(2)),
        vop2(0x08, 0, 4, vgpr(3)), // v0 = v_mul_f32(v3, v4)
    ];
    let plain = with_float_bits(0, || dxil_of(&signed_plain));
    for bits in [0, 2, 7] {
        let legacy = with_float_bits(bits, || dxil_of(&signed_legacy));
        assert_ne!(
            legacy, plain,
            "bits={bits}: finite signed factors must keep legacy_mul's compares, not a plain fmul"
        );
    }
    // Bit 3 is the opt-in exception: the plain product, signed zero included.
    assert_eq!(
        with_float_bits(8, || dxil_of(&signed_legacy)),
        plain,
        "bits=8: bit 3 must emit the plain fmul for finite signed factors"
    );
    assert_eq!(
        with_float_bits(15, || dxil_of(&signed_legacy)),
        plain,
        "bits=15: bit 3 must emit the plain fmul for finite signed factors"
    );

    // With the clean-up passes off, the lowerer itself must not drop a compare
    // from finite factors of unknown sign, at any bit but 3.
    with_shader_opt(0, || {
        let base = with_float_bits(0, || dxil_of(&signed_legacy));
        for bits in [2, 7] {
            let fast = with_float_bits(bits, || dxil_of(&signed_legacy));
            assert_eq!(fast, base, "bits={bits}: finite signed factors keep both compares");
        }
        let plain = with_float_bits(0, || dxil_of(&signed_plain));
        let fast8 = with_float_bits(8, || dxil_of(&signed_legacy));
        assert_ne!(fast8, base, "bits=8: bit 3 drops both compares");
        assert_eq!(fast8, plain, "bits=8: bit 3 emits the plain fmul");

        // One never-zero constant factor: bit 1 drops only that factor's
        // compare, and the surviving guard still yields +0 for a zero of
        // either sign. Bit 3 drops the surviving guard as well.
        let const_legacy = [vop2(0x07, 0, 1, 245)]; // -2.0 * v1
        let const_plain = [vop2(0x08, 0, 1, 245)]; // -2.0 * v1, plain
        let base = with_float_bits(0, || dxil_of(&const_legacy));
        let fast = with_float_bits(2, || dxil_of(&const_legacy));
        let plain = with_float_bits(2, || dxil_of(&const_plain));
        assert_ne!(fast, base, "bit 1 drops the constant factor's compare");
        assert!(fast.len() < base.len());
        assert_ne!(fast, plain, "bit 1 keeps the other factor's zero compare");
        assert_eq!(
            with_float_bits(8, || dxil_of(&const_legacy)),
            with_float_bits(0, || dxil_of(&const_plain)),
            "bit 3 emits the plain fmul for a constant factor"
        );
    });
}
