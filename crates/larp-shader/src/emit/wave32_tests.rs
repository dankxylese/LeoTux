//! The lane-uniform test (`lower::lane_uniform`) and a VALU instruction's implicit read of
//! its destination (A2; larp-amd `5f4426e`, cited as larpcity/larp PR 2096 and not in
//! larpcity main).
//!
//! `v_fmac_f32` and its family add into the destination: the register is an operand the
//! instruction reads, though the encoding names only the two sources. `Inst::reads` has it
//! all the same (a VGPR write reads the register's old value), but the check that walks a
//! vector operand's reads stops at the operand's own register (`x >= reg`). With the
//! destination below every source (`v_fmac_f32 v0, v1, v2`) that filter never reaches `v0`,
//! so a result each lane made its own is taken for the wave's: a value wrongly called
//! lane-uniform, and `v_readfirstlane_b32` of it reads this lane's own value where the
//! console reads the wave's first lane.
//!
//! Only the predicate's half of the commit is asserted here. What DPP's `row_mask` is
//! indexed by - and whether the console lane is composed for a wave the host cuts in two
//! without exchanging - shows in the operands of the emitted arithmetic, and this module
//! reads no emitted DXIL.

use std::collections::HashSet;

use super::lower;
use crate::ir::{self, Reg, Value};
use crate::structure;

const S_ENDPGM: u32 = 0xBF81_0000;

/// VOP1 `op vdst, src0` (`src0`: 0..=127 = SGPR, 128..=254 = constant, 256.. = VGPR).
const fn vop1(op: u16, vdst: u8, src0: u16) -> u32 {
    0x7E00_0000 | (vdst as u32) << 17 | (op as u32) << 9 | (src0 as u32 & 0x1FF)
}

/// VOP2 `op vdst, src0, vsrc1` (`src0` as in [`vop1`]; `vsrc1` is a VGPR, bits 9..16).
const fn vop2(op: u32, vdst: u8, src0: u16, vsrc1: u8) -> u32 {
    op << 25 | (vdst as u32) << 17 | (vsrc1 as u32) << 9 | (src0 as u32 & 0x1FF)
}

/// VOP3 with a scalar destination (VOP3B) `op vdst, src0, src1, src2, sdst`: `sdst` in bits
/// 8..14, where the plain VOP3 has `abs` and `opsel`.
const fn vop3b(op: u16, vdst: u8, sdst: u8, src0: u16, src1: u16, src2: u16) -> [u32; 2] {
    [
        0x35 << 26 | (op as u32 & 0x3FF) << 16 | (sdst as u32 & 0x7F) << 8 | vdst as u32,
        (src2 as u32 & 0x1FF) << 18 | (src1 as u32 & 0x1FF) << 9 | (src0 as u32 & 0x1FF),
    ]
}

/// `body` as a console wave-64 compute program of 8 VGPRs (its entry, then `body`, then the
/// end: no resource, no branch, one block), and the values `lane_uniform` says every lane of
/// the wave holds alike.
fn uniform_values(body: &[u32]) -> (ir::Program, HashSet<Value>) {
    let mut words = body.to_vec();
    words.push(S_ENDPGM);
    let code: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let p = ir::build(&code, true, 8).expect("ir::build");
    let st = structure::structure(&p).expect("structure");
    let all = lower::all_lane_blocks(&st).expect("no indirect exit");
    let alike = lower::lane_uniform(&p, &st, &all);
    (p, alike)
}

/// The value `name`'s instruction writes to `v<reg>`.
fn writes(p: &ir::Program, name: &str, reg: u8) -> Value {
    for block in &p.blocks {
        for inst in &block.insts {
            if inst.name() == name && let Some(v) = inst.write(Reg::V(reg)) {
                return v;
            }
        }
    }
    panic!("the program's {name} writes v{reg}")
}

/// A console wave's VGPRs are the lanes' own: `v0` arrives holding each lane's value, and
/// nothing before the `v_fmac_f32` makes the lanes' values alike. The instruction adds into
/// it — a read of `v0` that is an operand of the instruction and is not one the encoding
/// names — so the value it writes is each lane's too, whatever the two sources are (here the
/// scalars `s0`, `s1` copied to `v1`, `v2`, which are the wave's).
///
/// The destination lies below both sources: `v0`'s read falls outside the operand check's
/// `x >= reg` window, which is what makes this the case for the implicit read rather than for
/// an operand the instruction names.
#[test]
fn a_value_fmac_adds_into_is_not_lane_uniform() {
    let (p, alike) = uniform_values(&[
        vop1(0x001, 1, 0),          // v_mov_b32 v1, s0
        vop1(0x001, 2, 1),          // v_mov_b32 v2, s1
        vop2(0x02b, 0, 256 + 1, 2), // v_fmac_f32 v0, v1, v2
    ]);
    // The premise: the operands the encoding names are the wave's.
    let (v1, v2) = (writes(&p, "v_mov_b32", 1), writes(&p, "v_mov_b32", 2));
    assert!(
        alike.contains(&v1) && alike.contains(&v2),
        "one scalar each, copied to a VGPR: both sources are the wave's"
    );
    let acc = writes(&p, "v_fmac_f32", 0);
    assert!(
        !alike.contains(&acc),
        "v_fmac_f32 reads v0, the value it adds into, and each lane holds its own there: the \
         result is not the wave's"
    );
}

/// The same instruction where the accumulator is the wave's as well (a scalar copied into
/// `v0` first): every lane adds the same two numbers into the same value, so the result is
/// the wave's. A check that sees the implicit read must keep saying so.
#[test]
fn a_value_fmac_adds_into_over_the_wave_is_lane_uniform() {
    let (p, alike) = uniform_values(&[
        vop1(0x001, 0, 2),          // v_mov_b32 v0, s2
        vop1(0x001, 1, 0),          // v_mov_b32 v1, s0
        vop1(0x001, 2, 1),          // v_mov_b32 v2, s1
        vop2(0x02b, 0, 256 + 1, 2), // v_fmac_f32 v0, v1, v2
    ]);
    let acc = writes(&p, "v_fmac_f32", 0);
    assert!(
        alike.contains(&acc),
        "every lane adds the wave's two values into the wave's one: the result is the wave's"
    );
}

/// `v_div_fmas_f32` selects on VCC - a lane mask it reads and no operand names, only `sdst` -
/// between the two forms of a value: the lanes that keep VCC's bit take the scaled one. So the
/// result is each lane's even where the three sources are the wave's (a divide's two operands
/// and its reciprocal, all scalars copied in here). A check that walks named operands alone
/// cannot vouch for a value it does not see the mask of.
#[test]
fn a_value_div_fmas_writes_is_not_lane_uniform() {
    let mut body = vec![
        vop1(0x001, 1, 0), // v_mov_b32 v1, s0
        vop1(0x001, 2, 1), // v_mov_b32 v2, s1
        vop1(0x001, 3, 2), // v_mov_b32 v3, s2
    ];
    // v_div_fmas_f32 v0, v1, v2, v3, vcc (106: the lane mask it selects on)
    body.extend_from_slice(&vop3b(0x16f, 0, 106, 256 + 1, 256 + 2, 256 + 3));
    let (p, alike) = uniform_values(&body);
    // The premise: the three operands the encoding names are the wave's.
    let sources = [1, 2, 3].map(|r| writes(&p, "v_mov_b32", r));
    assert!(
        sources.iter().all(|v| alike.contains(v)),
        "one scalar each, copied to a VGPR: the three sources are the wave's"
    );
    let scaled = writes(&p, "v_div_fmas_f32", 0);
    assert!(
        !alike.contains(&scaled),
        "v_div_fmas_f32 selects on VCC, which its fields do not name: the result is each lane's"
    );
}

/// SCC is the host wave's condition, not a lane's value: where the host cuts a console wave in
/// two, the halves need not agree on it, so a value copied from SCC - a constant operand, 253 -
/// is not the console wave's. VCCZ, EXECZ and LDS_DIRECT (251, 252, 254) are read the same way;
/// an interpolation attribute cannot arrive here at all, since only `Vintrp` fields carry one
/// and a field that is not `Valu` is skipped.
#[test]
fn a_value_copied_from_scc_is_not_lane_uniform() {
    let (p, alike) = uniform_values(&[
        vop1(0x001, 0, 253), // v_mov_b32 v0, scc
    ]);
    let copy = writes(&p, "v_mov_b32", 0);
    assert!(
        !alike.contains(&copy),
        "SCC is the host wave's: two host waves of one console wave need not share it"
    );
}
