//! Clean-up of a finished module before it is written: the lowering emits
//! one instruction after another as the console code names them, and
//! nothing stands between it and the driver's compiler. Every pass here is
//! exact: the module computes the same values and has the same effects for
//! every input.
//!
//! - [`DEAD`]: instructions without an effect whose result nothing reads
//!   are left out (the lowering computes every dword of every register a
//!   console instruction writes; a guarded write reads the register's old
//!   value whether anything reads the new one or not).
//! - [`FOLD`]: integer arithmetic on constants is done here, and identities
//!   (`x + 0`, `x & -1`, a select between a value and itself, a cast there
//!   and back, a join of one value) give their operand. Float arithmetic is
//!   left alone: `x + 0.0` and `x * 1.0` are not `x` for every `x`.
//! - [`REUSE`]: an instruction without an effect whose operands are those
//!   of an earlier one that every path to it has run gives that one's
//!   result (a descriptor handle made again in each block, an index clamped
//!   again, a register read as a float again).
//! - [`FACTS`]: in the blocks only one side of a branch leads to, the
//!   branch's condition is that side's constant, and so is what the
//!   condition was made of (both terms of an `and` that held, the opposite
//!   comparison). The lowering branches on a lane's condition and then
//!   guards each instruction behind the branch with the same condition.
//! - [`LOADS`]: within a block, a read of the same place as an earlier read
//!   gives that one's result while no store, atomic, barrier or other call
//!   with an effect stands between them (another thread's unsynchronised
//!   store may fall between any two reads or before both: the title's code
//!   cannot tell which).
//! - [`FIXED`]: a read of a buffer the program cannot change gives the
//!   result of the same read in a block above it (one every path to it has
//!   run), as a value without an effect does: in a program that stores to
//!   no buffer, every buffer read; in any program, the reads of the host's
//!   own tables (the lists of view slots, the views' shifts and strides).
//!   The handles and bounds made from a slot so read are then one value
//!   for [`REUSE`]. A read whose first place is inside a branch or a loop
//!   stays there. Not by the view's kind alone: a program can hold a
//!   writable view of memory its read-only views lie in (one of the whole
//!   graphics heap, where its constants are).
//!
//! Which passes run is `emit::shader_opt()` (`LARP_SHADER_OPT`), part of
//! the translation and so of the shader cache's key.

use std::hash::{Hash, Hasher};

#[path = "d2.rs"]
mod d2;

use super::{
    Attr, Bin, Cast, Const, Func, FxHashMap, FxHasher, Inst, MdDef, Module, Op, PACKED_HALF_STEPS,
    Term, Ty, TypeDef, V, for_each_operand, pred, successors,
};
use crate::emit::lower::f16_to_f32_bits;
use crate::emit::shader::{ROOT_CBV_SPACE, SLOT_MEMORY, SLOT_SHIFTS, SLOT_STRIDES, SLOT_TABLES};

/// Dead-code elimination.
pub const DEAD: u32 = 1;
/// Constants folded, identities removed.
pub const FOLD: u32 = 2;
/// One instruction for one value.
pub const REUSE: u32 = 4;
/// What a branch taken says about its condition.
pub const FACTS: u32 = 8;
/// One read for one place within a block, while nothing is stored.
pub const LOADS: u32 = 16;
/// One read for one place of a buffer the program cannot change, over the
/// blocks above it.
pub const FIXED: u32 = 64;
/// Not a pass over the module: the lowering of a first-lane read in a
/// wave64 program run as two host waves skips the exchange that asks which
/// half has a lane where every lane is in EXEC (`lower.rs`,
/// `v_readfirstlane_b32`).
pub const FIRST: u32 = 32;
/// Native SM 6.2 16-bit float (`half`) lowering, where the host device's rounding was
/// found to be the console's (opt-in; no pass over the module, so not in [`MODULE`]).
pub const NATIVE_F16: u32 = 1024;
/// Replace trivial two-arm scalar diamonds with selects.
pub const DIAMONDS: u32 = 2048;
/// Sink cheap scalar instructions to the common dominator of their uses.
pub const SINK: u32 = 4096;
/// All passes over the module. [`FIRST`] and [`NATIVE_F16`] run during lowering.
pub const MODULE: u32 = DEAD | FOLD | REUSE | FACTS | LOADS | FIXED | DIAMONDS | SINK;
/// Keep diamonds and sinking opt-in, as native FP16 is.
pub const DEFAULT: u32 = DEAD | FOLD | REUSE | FACTS | LOADS | FIXED | FIRST;
/// Every recognized bit, including both lowering and module passes.
pub const ALL: u32 = MODULE | FIRST | NATIVE_F16;

/// Static IEEE-754 properties of an `f32` SSA value for bit-exact
/// `v_mul_legacy_f32` select folding.
#[derive(Clone, Copy, Default)]
struct FloatNonNeg {
    /// `Some(e)` proves the value is strictly finite (never `±Inf` or `NaN`)
    /// with `|v| <= 2^e`.
    bound: Option<f32>,
    /// Proves the IEEE-754 sign bit is `0` for every non-NaN outcome (never
    /// `-0.0`, never negative, and never a negative subnormal that flushes to
    /// `-0.0` under FTZ).
    nonneg_zero: bool,
    /// Proves the value is finite in `[0, 1]`, allowing either sign of zero.
    /// This suffices for `1 - v`, but not for dropping a zero guard on `v`.
    unit_interval: bool,
}

/// A bounded proof over one SSA root. Reserve the conservative answer
/// before descending so a back edge cannot prove its own premise. Entries
/// live only for this walk: simplification can change an instruction in place.
struct ProofMemo<T, const N: usize> {
    entries: [(u32, T); N],
    len: usize,
}

impl<T: Copy + Default, const N: usize> ProofMemo<T, N> {
    fn new() -> Self {
        Self { entries: [(0, T::default()); N], len: 0 }
    }

    fn prove(&mut self, id: u32, visit: impl FnOnce(&mut Self) -> T) -> T {
        if let Some((_, answer)) = self.entries[..self.len].iter().find(|(i, _)| *i == id) {
            return *answer;
        }
        let slot = self.len;
        if slot == N {
            return T::default();
        }
        self.entries[slot].0 = id;
        self.len += 1;
        let answer = visit(self);
        self.entries[slot].1 = answer;
        answer
    }
}

/// What the instructions a module writes use, of the features a shader
/// declares by flag (the validator's "flags must match usage").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Usage {
    /// A wave or quad operation.
    pub wave_ops: bool,
    /// A 64-bit integer, as a result or an operand.
    pub int64: bool,
    /// Native SM 6.2 16-bit integer or half-float values (`half` or `i16`).
    pub native_16bit: bool,
    /// A typed load of several components from a UAV.
    pub typed_uav_loads: bool,
    /// A handle from the view heap.
    pub heap_views: bool,
    /// A handle from the sampler heap.
    pub heap_samplers: bool,
    /// A 64-bit atomic.
    pub atomic64: bool,
}

const EMPTY_SLOT: u32 = u32::MAX;

/// Result of looking up (and inserting on miss) an instruction in [`InstSet`].
#[derive(Debug)]
enum Lookup {
    /// Identical earlier instruction already present in the set.
    Hit(V),
    /// Newly inserted with this hash (pass `(hash, inst_idx)` to [`InstSet::remove`]).
    Inserted(u64),
    /// Instruction kind is not value-numbered (Phi, Store, AtomicRmw, CmpXchg).
    Unkeyable,
}

/// Open-addressed hash set of instruction indices (`u32`) keyed by structural
/// value-numbering equality over `insts` and `types`, with backward-shift
/// deletion (zero tombstones, zero `Key`/`Vec<V>` heap allocations).
#[derive(Default)]
struct InstSet {
    slots: Vec<(u64, u32)>,
    len: usize,
}

#[inline]
fn inst_key_hash(insts: &[Inst], types: &[TypeDef], i: u32) -> Option<u64> {
    let inst = &insts[i as usize];
    let mut h = FxHasher::default();
    match &inst.op {
        Op::Bin(op, a, b) => {
            // Integer sums, products and bit operations whichever way round;
            // float ones as written (which NaN an operation of two NaNs gives
            // is the hardware's choice by operand).
            let commutes = matches!(op, Bin::Add | Bin::Mul | Bin::And | Bin::Or | Bin::Xor)
                && matches!(types[inst.ty.0 as usize], TypeDef::Int(_));
            let (a, b) = if commutes && b < a { (*b, *a) } else { (*a, *b) };
            h.add(0);
            h.add(u64::from(*op as u8));
            a.hash(&mut h);
            b.hash(&mut h);
        }
        Op::Cast(op, v) => {
            h.add(1);
            h.add(u64::from(*op as u8));
            h.add(u64::from(inst.ty.0));
            v.hash(&mut h);
        }
        Op::Cmp(p, a, b) => {
            h.add(2);
            h.add(u64::from(*p));
            a.hash(&mut h);
            b.hash(&mut h);
        }
        Op::Select(c, t, f) => {
            h.add(3);
            c.hash(&mut h);
            t.hash(&mut h);
            f.hash(&mut h);
        }
        Op::Extract(a, n) => {
            h.add(4);
            a.hash(&mut h);
            h.add(u64::from(*n));
        }
        Op::Call(f, args) => {
            h.add(5);
            h.add(u64::from(*f));
            h.add(args.len() as u64);
            for a in args {
                a.hash(&mut h);
            }
        }
        Op::Gep(ty, p, idx) => {
            h.add(6);
            h.add(u64::from(ty.0));
            p.hash(&mut h);
            h.add(idx.len() as u64);
            for x in idx {
                x.hash(&mut h);
            }
        }
        Op::Load(p) => {
            h.add(7);
            p.hash(&mut h);
        }
        _ => return None,
    }
    Some(h.finish())
}

#[inline]
fn inst_key_eq(insts: &[Inst], types: &[TypeDef], a_idx: u32, b_idx: u32) -> bool {
    let ia = &insts[a_idx as usize];
    let ib = &insts[b_idx as usize];
    match (&ia.op, &ib.op) {
        (Op::Bin(op1, x1, y1), Op::Bin(op2, x2, y2)) => {
            if op1 != op2 {
                return false;
            }
            let c1 = matches!(op1, Bin::Add | Bin::Mul | Bin::And | Bin::Or | Bin::Xor)
                && matches!(types[ia.ty.0 as usize], TypeDef::Int(_));
            let c2 = matches!(op2, Bin::Add | Bin::Mul | Bin::And | Bin::Or | Bin::Xor)
                && matches!(types[ib.ty.0 as usize], TypeDef::Int(_));
            let (x1, y1) = if c1 && y1 < x1 { (*y1, *x1) } else { (*x1, *y1) };
            let (x2, y2) = if c2 && y2 < x2 { (*y2, *x2) } else { (*x2, *y2) };
            x1 == x2 && y1 == y2
        }
        (Op::Cast(op1, v1), Op::Cast(op2, v2)) => op1 == op2 && ia.ty == ib.ty && v1 == v2,
        (Op::Cmp(p1, x1, y1), Op::Cmp(p2, x2, y2)) => p1 == p2 && x1 == x2 && y1 == y2,
        (Op::Select(c1, t1, f1), Op::Select(c2, t2, f2)) => c1 == c2 && t1 == t2 && f1 == f2,
        (Op::Extract(x1, n1), Op::Extract(x2, n2)) => x1 == x2 && n1 == n2,
        (Op::Call(f1, args1), Op::Call(f2, args2)) => f1 == f2 && args1 == args2,
        (Op::Gep(ty1, p1, idx1), Op::Gep(ty2, p2, idx2)) => {
            ty1 == ty2 && p1 == p2 && idx1 == idx2
        }
        (Op::Load(p1), Op::Load(p2)) => p1 == p2,
        _ => false,
    }
}

impl InstSet {
    fn grow(&mut self) {
        let new_cap = (self.slots.len() * 2).max(16);
        let mask = new_cap - 1;
        let mut next = vec![(0u64, EMPTY_SLOT); new_cap];
        for &(h, cur) in &self.slots {
            if cur == EMPTY_SLOT {
                continue;
            }
            let mut idx = (h as usize) & mask;
            while next[idx].1 != EMPTY_SLOT {
                idx = (idx + 1) & mask;
            }
            next[idx] = (h, cur);
        }
        self.slots = next;
    }

    fn get_or_insert(&mut self, insts: &[Inst], types: &[TypeDef], i: u32) -> Lookup {
        let Some(hash) = inst_key_hash(insts, types, i) else {
            return Lookup::Unkeyable;
        };
        if !self.slots.is_empty() {
            let mask = self.slots.len() - 1;
            let mut idx = (hash as usize) & mask;
            loop {
                let (h, cur) = self.slots[idx];
                if cur == EMPTY_SLOT {
                    if (self.len + 1) * 10 < self.slots.len() * 7 {
                        self.slots[idx] = (hash, i);
                        self.len += 1;
                        return Lookup::Inserted(hash);
                    }
                    break;
                }
                if h == hash && inst_key_eq(insts, types, cur, i) {
                    return Lookup::Hit(V::Inst(cur));
                }
                idx = (idx + 1) & mask;
            }
        }
        self.grow();
        let mask = self.slots.len() - 1;
        let mut idx = (hash as usize) & mask;
        while self.slots[idx].1 != EMPTY_SLOT {
            idx = (idx + 1) & mask;
        }
        self.slots[idx] = (hash, i);
        self.len += 1;
        Lookup::Inserted(hash)
    }

    fn remove(&mut self, hash: u64, i: u32) {
        if self.slots.is_empty() {
            return;
        }
        let mask = self.slots.len() - 1;
        let mut idx = (hash as usize) & mask;
        loop {
            let cur = self.slots[idx].1;
            debug_assert_ne!(cur, EMPTY_SLOT, "InstSet::remove of absent entry");
            if cur == EMPTY_SLOT {
                return;
            }
            if cur == i {
                break;
            }
            idx = (idx + 1) & mask;
        }
        let mut hole = idx;
        let mut next = (hole + 1) & mask;
        loop {
            let (h, cur) = self.slots[next];
            if cur == EMPTY_SLOT {
                break;
            }
            let ideal = (h as usize) & mask;
            let dist_hole = hole.wrapping_sub(ideal) & mask;
            let dist_next = next.wrapping_sub(ideal) & mask;
            if dist_hole < dist_next {
                self.slots[hole] = (h, cur);
                hole = next;
            }
            next = (next + 1) & mask;
        }
        self.slots[hole] = (0, EMPTY_SLOT);
        self.len -= 1;
    }

    #[inline]
    fn clear(&mut self) {
        if self.len > 0 {
            self.slots.fill((0, EMPTY_SLOT));
            self.len = 0;
        }
    }
}

/// Precomputed per-function flags for [`Module::merge`]'s [`FIXED`] pass so
/// instruction loops compare integer IDs instead of matching `dx.op.` strings.
struct FixedFuncs {
    buf_load: Vec<bool>,
    annotate: Option<u32>,
    binding: Option<u32>,
}

/// Precomputed per-function category for [`Module::usage`].
#[derive(Clone, Copy)]
enum UsageCall {
    Other,
    Wave,
    Heap,
    Atomic64,
    TypedLoad,
}

/// The blocks reached from the entry, each after the blocks that dominate
/// it, and each block's children in the dominator tree.
struct Tree {
    order: Vec<usize>,
    idom: Vec<usize>,
    children: Vec<Vec<usize>>,
    /// Per block: the reached blocks that branch to it, once per edge.
    preds: Vec<Vec<usize>>,
}

impl Tree {
    fn depths(&self) -> Vec<usize> {
        let mut depth = vec![0; self.idom.len()];
        for &b in &self.order[1..] {
            depth[b] = depth[self.idom[b]] + 1;
        }
        depth
    }

    fn common(&self, depth: &[usize], mut a: usize, mut b: usize) -> usize {
        while depth[a] > depth[b] {
            a = self.idom[a];
        }
        while depth[b] > depth[a] {
            b = self.idom[b];
        }
        while a != b {
            a = self.idom[a];
            b = self.idom[b];
        }
        a
    }
}

/// Whether block `a` dominates block `b` (both reached; see [`Tree::idom`]).
pub(super) fn dominates(idom: &[usize], a: usize, mut b: usize) -> bool {
    if a >= idom.len() || b >= idom.len() || idom[a] == usize::MAX || idom[b] == usize::MAX {
        return false;
    }
    loop {
        if b == a {
            return true;
        }
        if b == 0 {
            return false;
        }
        let d = idom[b];
        if d == b || d == usize::MAX {
            return false;
        }
        b = d;
    }
}

/// The comparison that holds exactly when `p` does not (floats 0-15,
/// integers 32-41).
fn opposite(p: u8) -> u8 {
    match p {
        0..=15 => 15 - p,
        pred::EQ => pred::NE,
        pred::NE => pred::EQ,
        pred::IUGT => pred::IULE,
        pred::IULE => pred::IUGT,
        pred::IUGE => pred::IULT,
        pred::IULT => pred::IUGE,
        pred::SGT => pred::SLE,
        pred::SLE => pred::SGT,
        pred::SGE => pred::SLT,
        _ => pred::SGE,
    }
}

/// What holds in the block being walked: values that are a known bit there
/// (direct-indexed by instruction ID: `0 = unknown, 1 = false, 2 = true`), and
/// comparisons (by their operands) with a known outcome, backed by flat undo
/// stacks to avoid per-block heap allocations during the dominator-tree walk.
struct Facts {
    bits: Vec<u8>,
    bits_undo: Vec<u32>,
    compares: FxHashMap<(u8, V, V), bool>,
    compares_undo: Vec<(u8, V, V)>,
}

impl Facts {
    fn new(num_insts: usize) -> Self {
        Self {
            bits: vec![0; num_insts],
            bits_undo: Vec::new(),
            compares: FxHashMap::default(),
            compares_undo: Vec::new(),
        }
    }
}

fn mask(bits: u32) -> u64 {
    if bits >= 64 { !0 } else { (1 << bits) - 1 }
}

/// `x` of `bits` bits as a signed number.
fn signed(bits: u32, x: u64) -> i64 {
    if bits < 64 && x >> (bits - 1) & 1 != 0 {
        (x | !mask(bits)) as i64
    } else {
        x as i64
    }
}

/// Decodes IEEE-754 binary16 bits into `f32` (preserving Inf/NaN classification).
pub(crate) fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exp = u32::from((bits >> 10) & 0x1F);
    let mant = u32::from(bits & 0x03FF);
    let out = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            let shift = mant.leading_zeros() - 21;
            let e = 127 - 14 - shift;
            let m = (mant << (shift + 13)) & 0x7F_FFFF;
            sign | (e << 23) | m
        }
    } else if exp == 0x1F {
        sign | 0x7F80_0000 | (mant << 13) | u32::from(mant != 0)
    } else {
        sign | ((exp + 112) << 23) | (mant << 13)
    };
    f32::from_bits(out)
}

/// What `v` stands for after the replacements so far.
fn resolve(repl: &[Option<V>], mut v: V) -> V {
    while let V::Inst(i) = v {
        match repl[i as usize] {
            Some(r) => v = r,
            None => break,
        }
    }
    v
}

/// Replaces every value `op` reads by `f` of it.
fn map_operands(op: &mut Op, mut f: impl FnMut(V) -> V) {
    match op {
        Op::Bin(_, a, b) | Op::Cmp(_, a, b) | Op::Store(a, b) | Op::AtomicRmw(_, a, b) => {
            *a = f(*a);
            *b = f(*b);
        }
        Op::Cast(_, v) | Op::Extract(v, _) | Op::Load(v) => *v = f(*v),
        Op::Select(a, b, c) | Op::CmpXchg(a, b, c) => {
            *a = f(*a);
            *b = f(*b);
            *c = f(*c);
        }
        Op::Call(_, args) => args.iter_mut().for_each(|a| *a = f(*a)),
        Op::Phi(inc) => inc.iter_mut().for_each(|x| x.0 = f(x.0)),
        Op::Gep(_, p, idx) => {
            *p = f(*p);
            idx.iter_mut().for_each(|i| *i = f(*i));
        }
    }
}

/// What a call does besides returning its result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    /// Nothing, and the result depends on the arguments alone for the whole
    /// run of the shader (arithmetic, handles, inputs, constant buffers,
    /// resource sizes).
    Pure,
    /// Nothing, but the result depends on memory a store may change
    /// (buffer and texture reads).
    Reads,
    /// Nothing, but the result depends on which lanes run the instruction
    /// (wave and quad operations).
    Lanes,
    /// Stores, atomics, barriers, outputs, discards: always kept.
    Writes,
}

pub(super) fn effect(f: &Func) -> Effect {
    let name = f.name.strip_prefix("dx.op.").unwrap_or(&f.name);
    match f.attr {
        Some(Attr::ReadNone) => Effect::Pure,
        // A shader cannot write a constant buffer or resize a resource.
        Some(Attr::ReadOnly)
            if name.starts_with("cbufferLoadLegacy") || name.starts_with("getDimensions") =>
        {
            Effect::Pure
        }
        Some(Attr::ReadOnly) if name.starts_with("wave") => Effect::Lanes,
        Some(Attr::ReadOnly) => Effect::Reads,
        // Declared with the attribute of calls that have effects, and have
        // none: they read the other lanes' values.
        _ if name.starts_with("wave") || name.starts_with("quad") => Effect::Lanes,
        _ => Effect::Writes,
    }
}

impl Module {
    /// Re-wraps or folds native `half` `Add`/`Sub`/`Mul` and `tertiary.f16` FMad
    /// instructions when folding/constant-propagation turns an operand into `±0.0h`
    /// after lowering.
    fn guard_folded_half_zeros(&mut self) -> bool {
        if !self.types.iter().any(|t| matches!(t, TypeDef::Half)) {
            return false;
        }
        enum HalfZeroCand {
            Bin {
                op: Bin,
                zero_bits: u16,
                other: V,
                expect_neg_other: u16,
            },
            Fma {
                a: V,
                b: V,
                c: V,
            },
        }
        let const_half = |m: &Self, v: V| -> Option<u16> {
            let V::Const(c) = v else { return None };
            match m.consts[c as usize].1 {
                Const::Half(bits) => Some(bits),
                _ => None,
            }
        };
        let half_zero_op = |m: &Self, id: u32| -> Option<HalfZeroCand> {
            let inst = &m.insts[id as usize];
            if !matches!(m.types[inst.ty.0 as usize], TypeDef::Half) {
                return None;
            }
            match &inst.op {
                Op::Bin(op @ (Bin::Add | Bin::Sub | Bin::Mul), a, b) => {
                    let (op, a, b) = (*op, *a, *b);
                    let ka = const_half(m, a).filter(|k| (k & 0x7FFF) == 0);
                    let kb = const_half(m, b).filter(|k| (k & 0x7FFF) == 0);
                    match (op, ka, kb) {
                        (Bin::Mul, Some(k), _) => Some(HalfZeroCand::Bin { op, zero_bits: k, other: b, expect_neg_other: 0 }),
                        (Bin::Mul, None, Some(k)) => Some(HalfZeroCand::Bin { op, zero_bits: k, other: a, expect_neg_other: 0 }),
                        (Bin::Add, Some(k), _) => Some(HalfZeroCand::Bin { op, zero_bits: k, other: b, expect_neg_other: 0x8000 }),
                        (Bin::Add, None, Some(k)) => Some(HalfZeroCand::Bin { op, zero_bits: k, other: a, expect_neg_other: 0x8000 }),
                        (Bin::Sub, Some(k), _) => Some(HalfZeroCand::Bin { op, zero_bits: k, other: b, expect_neg_other: 0x0000 }),
                        (Bin::Sub, None, Some(k)) => Some(HalfZeroCand::Bin {
                            op,
                            zero_bits: k ^ 0x8000,
                            other: a,
                            expect_neg_other: 0x8000,
                        }),
                        _ => None,
                    }
                }
                Op::Call(f, args)
                    if m.funcs[*f as usize].name == "dx.op.tertiary.f16"
                        && args.len() == 4
                        && m.int_value(args[0]) == Some(46) =>
                {
                    let (a, b, c) = (args[1], args[2], args[3]);
                    let has_zero = [a, b, c]
                        .into_iter()
                        .any(|v| const_half(m, v).is_some_and(|k| (k & 0x7FFF) == 0));
                    has_zero.then_some(HalfZeroCand::Fma { a, b, c })
                }
                _ => None,
            }
        };

        let mut candidates: FxHashMap<u32, HalfZeroCand> = FxHashMap::default();
        for blk in &self.blocks {
            for &id in &blk.body {
                if let Some(info) = half_zero_op(self, id) {
                    candidates.insert(id, info);
                }
            }
        }
        if candidates.is_empty() {
            return false;
        }

        let strip_bitcast = |m: &Self, mut v: V| -> V {
            while let V::Inst(i) = v {
                if let Op::Cast(Cast::Bitcast, inner) = m.insts[i as usize].op {
                    v = inner;
                } else {
                    break;
                }
            }
            v
        };
        let is_half_zero_select = |m: &Self, user_id: u32, raw_id: u32, other: V| -> bool {
            let Op::Select(cond, _, f) = m.insts[user_id as usize].op else {
                return false;
            };
            if f != V::Inst(raw_id) {
                return false;
            }
            let V::Inst(ci) = cond else {
                return false;
            };
            let Op::Cmp(pred::EQ, x, y) = m.insts[ci as usize].op else {
                return false;
            };
            let tested = if m.int_k(y) == Some((16, 0)) {
                x
            } else if m.int_k(x) == Some((16, 0)) {
                y
            } else {
                return false;
            };
            let target = strip_bitcast(m, other);
            if strip_bitcast(m, tested) == target {
                return true;
            }
            if let V::Inst(ai) = tested
                && let Op::Bin(Bin::And, a0, a1) = m.insts[ai as usize].op
            {
                let unwrapped = if m.int_k(a1) == Some((16, 0x7FFF)) {
                    Some(a0)
                } else if m.int_k(a0) == Some((16, 0x7FFF)) {
                    Some(a1)
                } else {
                    None
                };
                if let Some(u) = unwrapped {
                    return strip_bitcast(m, u) == target;
                }
            }
            false
        };

        let mut unguarded_use: FxHashMap<u32, bool> = FxHashMap::default();
        let mut guard_selects: std::collections::HashSet<u32> = std::collections::HashSet::new();
        for blk in &self.blocks {
            for &user_id in blk.phis.iter().chain(&blk.body) {
                for_each_operand(&self.insts[user_id as usize].op, |v| {
                    if let V::Inst(target) = v
                        && let Some(cand) = candidates.get(&target)
                    {
                        match *cand {
                            HalfZeroCand::Bin { other, .. } => {
                                if is_half_zero_select(self, user_id, target, other) {
                                    guard_selects.insert(user_id);
                                } else {
                                    unguarded_use.insert(target, true);
                                }
                            }
                            HalfZeroCand::Fma { .. } => {
                                unguarded_use.insert(target, true);
                            }
                        }
                    }
                });
            }
            if let Some(term) = blk.term {
                let mut check = |v: V| {
                    if let V::Inst(target) = v
                        && candidates.contains_key(&target)
                    {
                        unguarded_use.insert(target, true);
                    }
                };
                match term {
                    Term::CondBr(c, _, _) => check(c),
                    Term::Ret | Term::Br(_) => {}
                }
            }
        }

        let mut repl: FxHashMap<u32, V> = FxHashMap::default();
        for b in 0..self.blocks.len() {
            let body = std::mem::take(&mut self.blocks[b].body);
            for id in body {
                self.blocks[b].body.push(id);
                let Some(cand) = candidates.get(&id) else {
                    continue;
                };
                if !unguarded_use.get(&id).copied().unwrap_or(false) {
                    continue;
                }
                let replacement = match *cand {
                    HalfZeroCand::Bin {
                        op,
                        zero_bits,
                        other,
                        expect_neg_other,
                    } => {
                        if op == Bin::Mul {
                            if let Some(ob) = const_half(self, other) {
                                self.f16(Self::fold_half_mul_zero(zero_bits, ob))
                            } else {
                                self.emit_half_mul_guard(b, zero_bits, other)
                            }
                        } else if let Some(ob) = const_half(self, other) {
                            if (ob & 0x7FFF) == 0 {
                                let bits = if zero_bits == 0x8000 && ob == expect_neg_other {
                                    0x8000
                                } else {
                                    0x0000
                                };
                                self.f16(bits)
                            } else {
                                continue;
                            }
                        } else {
                            let g = self.emit_half_zero_sum_guard(
                                b,
                                zero_bits,
                                other,
                                expect_neg_other,
                                V::Inst(id),
                            );
                            if let V::Inst(gid) = g {
                                guard_selects.insert(gid);
                            }
                            g
                        }
                    }
                    HalfZeroCand::Fma { a, b: fb_in, c } => {
                        let za = const_half(self, a).filter(|k| (k & 0x7FFF) == 0);
                        let zb = const_half(self, fb_in).filter(|k| (k & 0x7FFF) == 0);
                        let zc = const_half(self, c).filter(|k| (k & 0x7FFF) == 0);
                        if let (Some(ka), Some(kb), Some(kc)) =
                            (const_half(self, a), const_half(self, fb_in), const_half(self, c))
                        {
                            // One operand is ±0.0h, so either the product is ±0 or the addend is ±0
                            // and the 22-bit product fits exactly in f32; f32 mul_add + RNE rounds once.
                            let r = f16_to_f32(ka).mul_add(f16_to_f32(kb), f16_to_f32(kc));
                            let bits = if r.is_nan() {
                                0x7E00
                            } else {
                                crate::emit::lower::f16_bits_rne_model(r.to_bits(), false) as u16
                            };
                            self.f16(bits)
                        } else if let Some((zero_bits, other)) = za.map(|k| (k, fb_in)).or_else(|| zb.map(|k| (k, a)))
                        {
                            // Compute (±0.0h) * other without a literal zero multiply (drivers fold
                            // 0 * Inf + c to c, dropping NaN), then add c; if c is also ±0.0h, guard
                            // the zero sum so signed zero is preserved.
                            let prod = if let Some(ob) = const_half(self, other) {
                                self.f16(Self::fold_half_mul_zero(zero_bits, ob))
                            } else {
                                self.emit_half_mul_guard(b, zero_bits, other)
                            };
                            if let Some(cz) = zc {
                                let raw = self.bin(b, Bin::Add, prod, c);
                                let g = self.emit_half_zero_sum_guard(b, cz, prod, 0x8000, raw);
                                if let V::Inst(gid) = g {
                                    guard_selects.insert(gid);
                                }
                                g
                            } else {
                                self.bin(b, Bin::Add, prod, c)
                            }
                        } else {
                            // c is ±0.0h and neither a nor b is a literal zero. The product of two
                            // halves has at most 22 mantissa bits and exponent in [-48, 30], so it is
                            // exact in f32 without underflow or rounding; fptrunc rounds once.
                            let cz = zc.expect("Fma candidate has a zero operand");
                            let f32t = self.float();
                            let f16t = self.half();
                            let widen = |m: &mut Self, v: V| -> V {
                                if let Some(k) = const_half(m, v)
                                    && (k & 0x7FFF) <= 0x7C00
                                {
                                    m.f32(f16_to_f32(k).to_bits())
                                } else {
                                    m.cast(b, Cast::FpExt, v, f32t)
                                }
                            };
                            let (fa, fb) = (widen(self, a), widen(self, fb_in));
                            let prod32 = self.bin(b, Bin::Mul, fa, fb);
                            let h = self.cast(b, Cast::FpTrunc, prod32, f16t);
                            if cz == 0x8000 {
                                // p + (-0.0) has the exact sign of p for every value including ±0.0.
                                h
                            } else {
                                // p + (+0.0) flips -0.0 to +0.0 while keeping tiny negative products
                                // (whose f32 value is strictly negative, not -0.0f) as -0.0h.
                                let i32t = self.int(32);
                                let bits = self.cast(b, Cast::Bitcast, prod32, i32t);
                                let neg0 = self.i32(0x8000_0000);
                                let is_neg0 = self.cmp(b, pred::EQ, bits, neg0);
                                let pos0 = self.f16(0x0000);
                                self.select(b, is_neg0, pos0, h)
                            }
                        }
                    }
                };
                repl.insert(id, replacement);
            }
        }
        if repl.is_empty() {
            return false;
        }
        let remap = |v: V| -> V {
            let mut cur = v;
            while let V::Inst(i) = cur {
                match repl.get(&i) {
                    Some(&next) => cur = next,
                    None => break,
                }
            }
            cur
        };
        for (idx, inst) in self.insts.iter_mut().enumerate() {
            if guard_selects.contains(&(idx as u32)) {
                continue;
            }
            map_operands(&mut inst.op, remap);
        }
        for blk in &mut self.blocks {
            if let Some(term) = &mut blk.term {
                match term {
                    Term::CondBr(c, _, _) => *c = remap(*c),
                    Term::Ret | Term::Br(_) => {}
                }
            }
        }
        true
    }

    /// Reads a `half` packed into a dword from where it was computed. The lowering does this
    /// too ([`Module::packed_half`]), but a register write under a lane mask only turns out to
    /// be unconditional here, once the mask is known.
    fn unpack_halves(&mut self) -> bool {
        if !self.types.iter().any(|t| matches!(t, TypeDef::Half)) {
            return false;
        }
        let mut changed = false;
        for b in 0..self.blocks.len() {
            let users: Vec<(u32, V, Cast)> = self.blocks[b]
                .body
                .iter()
                .filter_map(|&id| match self.insts[id as usize].op {
                    Op::Cast(Cast::Trunc, x)
                        if self.int_bits(self.insts[id as usize].ty) == Some(16)
                            && self.int_bits(self.type_of(x)) == Some(32) =>
                    {
                        Some((id, x, Cast::Bitcast))
                    }
                    Op::Call(f, ref args) if self.funcs[f as usize].name == "dx.op.legacyF16ToF32" => {
                        Some((id, args[1], Cast::FpExt))
                    }
                    _ => None,
                })
                // (a constant is for the folds of constants)
                .filter(|&(_, x, _)| matches!(x, V::Inst(_)))
                .collect();
            for (id, x, read) in users {
                // What the search adds goes to the end of the block: move it before its reader.
                let end = self.blocks[b].body.len();
                let half = self.packed_half_within(
                    b,
                    x,
                    false,
                    read == Cast::FpExt,
                    None,
                    &mut { PACKED_HALF_STEPS },
                );
                let added = self.blocks[b].body.split_off(end);
                let Some(h @ V::Inst(_)) = half else { continue };
                let body = &mut self.blocks[b].body;
                if let Some(at) = body.iter().position(|&i| i == id) {
                    body.splice(at..at, added);
                    self.insts[id as usize].op = Op::Cast(read, h);
                    changed = true;
                }
            }
        }
        changed
    }


    /// Runs the clean-up passes named in `passes` ([`ALL`]: every one).
    #[cfg(test)]
    fn optimise(&mut self, passes: u32) {
        self.optimise_shader(passes, false, false);
    }

    /// Run the selected passes, then the optional D2 mesh fence pruning
    /// before the final removal of dead instructions and declarations.
    pub(crate) fn optimise_shader(&mut self, passes: u32, mesh: bool, d2: bool) {
        let mut effects = (passes & (FOLD | REUSE | FACTS | LOADS | FIXED | DEAD) != 0)
            .then(|| self.effects());
        let mut dead_clean = false;
        if passes & (FOLD | REUSE | FACTS | LOADS | FIXED) != 0 {
            // Values merged in one round can make two joins the same in
            // the next (a loop's registers that only go round), and a
            // branch that goes one way leaves blocks with one way in.
            for _ in 0..4 {
                let eff = effects.as_deref().expect("effects computed");
                let mut changed = self.merge(passes, eff);
                let mut reached = None;
                if passes & FOLD != 0 {
                    if self.guard_folded_half_zeros() {
                        changed = true;
                        dead_clean = false;
                        if effects.as_ref().is_some_and(|e| e.len() != self.funcs.len()) {
                            effects = Some(self.effects());
                        }
                    }
                    changed |= self.unpack_halves();
                    if changed {
                        dead_clean = false;
                    }
                    let pruned = self.prune();
                    changed |= pruned;
                    if changed {
                        dead_clean = false;
                    }
                    if passes & DEAD != 0 && !dead_clean {
                        // Drop dead ALU and unread phis first so dead diamonds
                        // become empty trampolines for `simplify_cfg`.
                        let eff = effects.as_deref().expect("effects computed");
                        reached = Some(self.drop_dead_insts(eff));
                        dead_clean = true;
                    }
                    let simplified = self.simplify_cfg(reached);
                    if simplified {
                        dead_clean = false;
                    }
                    changed |= simplified;
                } else if changed {
                    dead_clean = false;
                }
                if !changed {
                    break;
                }
            }
        }
        if d2 && passes & LOADS != 0 {
            // Segment at the original barriers, even redundant ones. The
            // same-block raw SRV widening half of upstream d77e3a67 is not
            // ported (it needs the coalesce_raw_loads machinery this tree
            // does not have); only mesh fence pruning runs here.
            let pruned = mesh && self.pass_barrier();
            if pruned {
                dead_clean = false;
                if passes & DEAD == 0 {
                    self.drop_unused_functions();
                }
            }
        }
        if passes & DEAD != 0 {
            if !dead_clean {
                let effects = effects.as_deref().expect("effects computed");
                self.drop_dead_insts(effects);
            }
            self.drop_unused_functions();
            self.drop_unused_tables();
        }
        if passes & DIAMONDS != 0 {
            self.fold_simple_diamonds();
        }
        if passes & SINK != 0 {
            self.sink_to_lca();
        }
    }

    /// Whether `h` is a handle of a view the program cannot write through
    /// (a shader resource or constant buffer view), and not one of the
    /// title's memory (`SLOT_MEMORY`).
    fn read_only_handle(&self, h: V) -> bool {
        let V::Inst(id) = h else { return false };
        let Op::Call(f, args) = &self.insts[id as usize].op else {
            return false;
        };
        let field = |c: V, n: usize| match c {
            V::Const(c) => match &self.consts[c as usize].1 {
                Const::Aggregate(fields) => {
                    fields.get(n).and_then(|&x| self.int_k(V::Const(x))).map(|(_, x)| x)
                }
                _ => None,
            },
            _ => None,
        };
        match self.funcs[*f as usize].name.as_str() {
            // Resource properties: the kind in bits 0-7 (1-13: textures,
            // buffers, constant buffers), bits 12-14 a view written through.
            "dx.op.annotateHandle" => {
                let (Some(&inner), Some(&props)) = (args.get(1), args.get(2)) else {
                    return false;
                };
                if !field(props, 0).is_some_and(|k| k & 0x7000 == 0 && (1..=13).contains(&(k & 0xff))) {
                    return false;
                }
                match inner {
                    V::Inst(i) if matches!(&self.insts[i as usize].op, Op::Call(g, _)
                        if self.funcs[*g as usize].name == "dx.op.createHandleFromBinding") =>
                    {
                        self.read_only_handle(inner)
                    }
                    // Reject heap handles (`createHandleFromHeap`) and other dynamic
                    // sources conservatively: a heap SRV can alias a writable UAV.
                    _ => false,
                }
            }
            // The binding: (first, last, space, class), class 0 an SRV and 2
            // a CBV.
            "dx.op.createHandleFromBinding" => {
                let Some(&bind) = args.get(1) else { return false };
                let memory = u64::from(SLOT_MEMORY);
                matches!(field(bind, 3), Some(0 | 2))
                    && !(field(bind, 2) == Some(u64::from(ROOT_CBV_SPACE))
                        && field(bind, 0).is_some_and(|first| first <= memory)
                        && field(bind, 1).is_some_and(|last| memory <= last))
            }
            _ => false,
        }
    }

    /// Only scalar ALU whose result is defined independently of the active lanes.
    fn movable_scalar(&self, id: u32) -> bool {
        let inst = &self.insts[id as usize];
        if !matches!(
            self.types[inst.ty.0 as usize],
            TypeDef::Int(_) | TypeDef::Float | TypeDef::Double
        ) {
            return false;
        }
        match inst.op {
            Op::Bin(Bin::UDiv | Bin::SDiv | Bin::URem, _, _) => false,
            // A shift by the width or more has no defined result.
            Op::Bin(Bin::Shl | Bin::LShr | Bin::AShr, _, amount) => self
                .int_k(amount)
                .zip(self.int_bits(inst.ty))
                .is_some_and(|((_, k), bits)| k < u64::from(bits)),
            Op::Bin(..) => true,
            Op::Cast(Cast::FpToSi | Cast::FpToUi, _) => false,
            Op::Cast(..) | Op::Cmp(..) | Op::Select(..) => true,
            _ => false,
        }
    }

    /// Only a closed diamond: each arm has one predecessor and the join has
    /// exactly those two incoming edges. Reuse the phi ids as selects, so all
    /// their users (including downstream phi edges) keep the same definitions.
    fn fold_simple_diamonds(&mut self) {
        const MAX_ARM_OPS: usize = 6;
        if self.blocks.len() < 4 {
            return;
        }
        let mut incoming = vec![0usize; self.blocks.len()];
        for block in &self.blocks {
            for &to in successors(block.term).iter() {
                incoming[to] += 1;
            }
        }
        for entry in 0..self.blocks.len() {
            let Some(Term::CondBr(cond, t, f)) = self.blocks[entry].term else {
                continue;
            };
            let Some(Term::Br(join)) = self.blocks[t].term else {
                continue;
            };
            if t == f
                || join == 0
                || join == entry
                || incoming[join] != 2
                || self.blocks[join].phis.is_empty()
                || self.blocks[t].body.len() + self.blocks[f].body.len() > MAX_ARM_OPS
                || ![t, f].iter().all(|&b| {
                    b != 0
                        && b != entry
                        && b != join
                        && incoming[b] == 1
                        && self.blocks[b].phis.is_empty()
                        && matches!(self.blocks[b].term, Some(Term::Br(dest)) if dest == join)
                        && self.blocks[b].body.iter().all(|&i| self.movable_scalar(i))
                })
            {
                continue;
            }
            let selects: Option<Vec<_>> = self.blocks[join]
                .phis
                .iter()
                .map(|&p| {
                    let inst = &self.insts[p as usize];
                    if !matches!(
                        self.types[inst.ty.0 as usize],
                        TypeDef::Int(_) | TypeDef::Float | TypeDef::Double
                    ) {
                        return None;
                    }
                    let Op::Phi(edges) = &inst.op else {
                        return None;
                    };
                    match *edges.as_slice() {
                        [(a, x), (b, y)] if (x, y) == (t, f) => Some(Op::Select(cond, a, b)),
                        [(a, x), (b, y)] if (x, y) == (f, t) => Some(Op::Select(cond, b, a)),
                        _ => None,
                    }
                })
                .collect();
            let Some(selects) = selects else { continue };
            for arm in [t, f] {
                let block = std::mem::take(&mut self.blocks[arm]);
                self.blocks[entry].body.extend(block.body);
            }
            for (p, select) in std::mem::take(&mut self.blocks[join].phis)
                .into_iter()
                .zip(selects)
            {
                self.insts[p as usize].op = select;
                self.blocks[entry].body.push(p);
            }
            self.blocks[entry].term = Some(Term::Br(join));
            incoming[join] = 1;
        }
    }

    /// Reverse postorder puts definitions before uses, except for phi operands
    /// which are used on their incoming edges. Record those first, then walk
    /// backwards so each ordinary use is recorded at its final destination.
    fn sink_to_lca(&mut self) {
        if self.blocks.len() < 2 {
            return;
        }
        let tree = self.dominator_tree();
        let depth = tree.depths();
        let mut uses = vec![None; self.insts.len()];
        let record = |uses: &mut [Option<usize>], v, b| {
            if let V::Inst(i) = v {
                let site = &mut uses[i as usize];
                *site = Some(site.map_or(b, |old| tree.common(&depth, old, b)));
            }
        };
        // A region continues only when every path arrives without crossing
        // a hazard. An unvisited predecessor (back edge) starts a region too:
        // no instruction from outside a loop can move into it.
        let mut enter = vec![None; self.blocks.len()];
        let mut leave = vec![None; self.blocks.len()];
        for &b in &tree.order {
            let block = &self.blocks[b];
            for &p in &block.phis {
                if let Op::Phi(edges) = &self.insts[p as usize].op {
                    for &(v, from) in edges {
                        if tree.idom[from] != usize::MAX {
                            record(&mut uses, v, from);
                        }
                    }
                }
            }
            let preds = &tree.preds[b];
            if let Some(&first) = preds.first()
                && preds.iter().all(|&p| leave[p] == leave[first])
            {
                enter[b] = leave[first];
            }
            leave[b] = if block.body.iter().all(|&i| self.movable_scalar(i)) {
                enter[b].or(Some(b))
            } else {
                Some(b)
            };
        }
        let mut prepend = vec![Vec::new(); self.blocks.len()];
        let mut moved = vec![false; self.insts.len()];
        for &b in tree.order.iter().rev() {
            let block = &self.blocks[b];
            if let Some(Term::CondBr(c, ..)) = block.term {
                record(&mut uses, c, b);
            }
            let mut clear = true;
            for &id in block.body.iter().rev() {
                let inst = &self.insts[id as usize];
                clear &= self.movable_scalar(id);
                let mut dest = b;
                let cheap = !matches!(inst.op, Op::Bin(Bin::Mul, V::Inst(_), V::Inst(_)));
                if clear
                    && cheap
                    && let Some(to) = uses[id as usize]
                    && to != b
                    && enter[to] == leave[b]
                    && dominates(&tree.idom, b, to)
                {
                    dest = to;
                    prepend[to].push(id);
                    moved[id as usize] = true;
                }
                for_each_operand(&inst.op, |v| record(&mut uses, v, dest));
            }
        }
        for &b in &tree.order {
            let body = &mut self.blocks[b].body;
            body.retain(|&id| !moved[id as usize]);
            if !prepend[b].is_empty() {
                body.splice(..0, prepend[b].drain(..).rev());
            }
        }
    }

    /// Per function: what a call of it does.
    pub(super) fn effects(&self) -> Vec<Effect> {
        self.funcs.iter().map(effect).collect()
    }

    /// The blocks reached from the entry.
    pub(super) fn reached(&self) -> Vec<bool> {
        let mut seen = vec![false; self.blocks.len()];
        if self.blocks.is_empty() {
            return seen;
        }
        let mut stack = vec![0usize];
        seen[0] = true;
        while let Some(b) = stack.pop() {
            for &s in successors(self.blocks[b].term).iter() {
                if !seen[s] {
                    seen[s] = true;
                    stack.push(s);
                }
            }
        }
        seen
    }

    fn dominator_tree(&self) -> Tree {
        let n = self.blocks.len();
        let succs = |b: usize| successors(self.blocks[b].term);
        // Reverse postorder, as `write` lays the blocks out.
        let mut seen = vec![false; n];
        let mut post = Vec::new();
        let mut stack = vec![(0usize, 0usize)];
        seen[0] = true;
        while let Some(top) = stack.last_mut() {
            let (b, k) = *top;
            top.1 += 1;
            match succs(b).get(k) {
                Some(&s) if !seen[s] => {
                    seen[s] = true;
                    stack.push((s, 0));
                }
                Some(_) => {}
                None => {
                    post.push(b);
                    stack.pop();
                }
            }
        }
        post.reverse();
        let order = post;
        let mut number = vec![usize::MAX; n];
        for (k, &b) in order.iter().enumerate() {
            number[b] = k;
        }
        let mut preds = vec![Vec::new(); n];
        for &b in &order {
            for &s in succs(b).iter() {
                preds[s].push(b);
            }
        }
        // Immediate dominators (Cooper, Harvey and Kennedy's iteration).
        let mut idom = vec![usize::MAX; n];
        idom[0] = 0;
        let mut changed = true;
        while changed {
            changed = false;
            for &b in &order[1..] {
                let mut new = usize::MAX;
                for &p in &preds[b] {
                    if idom[p] == usize::MAX {
                        continue;
                    }
                    if new == usize::MAX {
                        new = p;
                        continue;
                    }
                    let (mut x, mut y) = (p, new);
                    while x != y {
                        while number[x] > number[y] {
                            x = idom[x];
                        }
                        while number[y] > number[x] {
                            y = idom[y];
                        }
                    }
                    new = x;
                }
                if idom[b] != new {
                    idom[b] = new;
                    changed = true;
                }
            }
        }
        let mut children = vec![Vec::new(); n];
        for &b in &order[1..] {
            children[idom[b]].push(b);
        }
        Tree {
            order,
            idom,
            children,
            preds,
        }
    }

    /// Notes that `v` (an i1) is `holds` in the block being walked, and what
    /// follows from it for the values `v` was made of.
    fn learn(&self, v: V, holds: bool, facts: &mut Facts, depth: u32) {
        let V::Inst(i) = v else { return };
        if facts.bits[i as usize] != 0 {
            return;
        }
        facts.bits[i as usize] = if holds { 2 } else { 1 };
        facts.bits_undo.push(i);
        if depth == 0 {
            return;
        }
        match self.insts[i as usize].op {
            // Both terms of an `and` that holds hold; neither of an `or`
            // that does not.
            Op::Bin(Bin::And, a, b) if holds => {
                self.learn(a, true, facts, depth - 1);
                self.learn(b, true, facts, depth - 1);
            }
            Op::Bin(Bin::Or, a, b) if !holds => {
                self.learn(a, false, facts, depth - 1);
                self.learn(b, false, facts, depth - 1);
            }
            Op::Bin(Bin::Xor, a, b) => {
                let (x, k) = match (self.int_k(a), self.int_k(b)) {
                    (None, Some((1, k))) => (a, k),
                    (Some((1, k)), None) => (b, k),
                    _ => return,
                };
                self.learn(x, holds != (k != 0), facts, depth - 1);
            }
            // The opposite comparison of the same operands.
            Op::Cmp(p, a, b) => {
                let key = (opposite(p), a, b);
                if let std::collections::hash_map::Entry::Vacant(e) = facts.compares.entry(key) {
                    e.insert(!holds);
                    facts.compares_undo.push(key);
                }
            }
            _ => {}
        }
    }

    /// The value of an f32 constant (unwrapping `bitcast` from `i32`); `None` for anything else.
    pub fn float_k(&self, mut v: V) -> Option<f32> {
        loop {
            match v {
                V::Const(i) => {
                    return match self.consts[i as usize].1 {
                        Const::Float(bits) => Some(f32::from_bits(bits)),
                        Const::Int(bits)
                            if matches!(self.types[self.consts[i as usize].0.0 as usize], TypeDef::Int(32)) =>
                        {
                            Some(f32::from_bits(bits as u32))
                        }
                        _ => None,
                    };
                }
                V::Inst(i) => match self.insts[i as usize].op {
                    Op::Cast(Cast::Bitcast, inner) => v = inner,
                    _ => return None,
                },
                _ => return None,
            }
        }
    }

    /// Sound upper bound on the unsigned 32-bit value of `v` (never
    /// underestimates; returns `u32::MAX` when unknown or `depth == 0`).
    pub fn known_u32_max(&self, v: V, depth: u32) -> u32 {
        let mut visiting = Vec::new();
        self.known_u32_max_inner(v, depth, &mut visiting)
    }

    fn known_u32_max_inner(&self, v: V, depth: u32, visiting: &mut Vec<u32>) -> u32 {
        if let Some((bits, k)) = self.int_k(v) {
            return if bits <= 32 { k as u32 } else { u32::MAX };
        }
        if depth == 0 {
            return u32::MAX;
        }
        let V::Inst(idx) = v else {
            return u32::MAX;
        };
        let TypeDef::Int(bits) = self.types[self.insts[idx as usize].ty.0 as usize] else {
            return u32::MAX;
        };
        if bits > 32 {
            return u32::MAX;
        }
        let type_max = if bits < 32 { (1u32 << bits) - 1 } else { u32::MAX };
        let next = depth - 1;
        let bound = match &self.insts[idx as usize].op {
            Op::Cast(Cast::ZExt, x) => match self.types[self.type_of(*x).0 as usize] {
                TypeDef::Int(b) if b < 32 => {
                    let bits_max = (1u32 << b) - 1;
                    self.known_u32_max_inner(*x, next, visiting).min(bits_max)
                }
                TypeDef::Int(32) => self.known_u32_max_inner(*x, next, visiting),
                _ => type_max,
            },
            Op::Cast(Cast::Trunc, x) => self.known_u32_max_inner(*x, next, visiting),
            Op::Bin(Bin::And, x, y) => self
                .known_u32_max_inner(*x, next, visiting)
                .min(self.known_u32_max_inner(*y, next, visiting)),
            Op::Bin(Bin::LShr, x, y) => match self.int_k(*y) {
                Some((_, s)) if s < u64::from(bits) => {
                    self.known_u32_max_inner(*x, next, visiting).min(type_max) >> (s as u32)
                }
                Some(_) => type_max,
                None => self.known_u32_max_inner(*x, next, visiting),
            },
            Op::Bin(Bin::Shl, x, y) => match self.int_k(*y) {
                Some((_, s)) if s < u64::from(bits) => {
                    let shifted = u64::from(self.known_u32_max_inner(*x, next, visiting)) << s;
                    if shifted <= u64::from(type_max) {
                        shifted as u32
                    } else {
                        type_max & !((1u32 << (s as u32)) - 1)
                    }
                }
                _ => type_max,
            },
            Op::Bin(Bin::Add, x, y) => {
                let sum = u64::from(self.known_u32_max_inner(*x, next, visiting))
                    + u64::from(self.known_u32_max_inner(*y, next, visiting));
                if sum <= u64::from(type_max) {
                    sum as u32
                } else {
                    type_max
                }
            }
            Op::Bin(Bin::Sub, x, y) => {
                if self.int_k(*y).is_some_and(|(_, k)| k == 0) {
                    self.known_u32_max_inner(*x, next, visiting)
                } else if self.int_k(*y).is_some_and(|(_, k)| k == 1)
                    && let V::Inst(sx) = *x
                    && let Op::Bin(Bin::Shl, one, w) = self.insts[sx as usize].op
                    && self.int_k(one).is_some_and(|(_, k)| k == 1)
                {
                    let mw = self.known_u32_max_inner(w, next, visiting);
                    if mw < bits {
                        (1u32 << mw) - 1
                    } else {
                        type_max
                    }
                } else {
                    type_max
                }
            }
            Op::Bin(Bin::Mul, x, y) => {
                let prod = u64::from(self.known_u32_max_inner(*x, next, visiting))
                    * u64::from(self.known_u32_max_inner(*y, next, visiting));
                if prod <= u64::from(type_max) {
                    prod as u32
                } else {
                    type_max
                }
            }
            Op::Bin(Bin::Or, x, y) => {
                let ma = self.known_u32_max_inner(*x, next, visiting);
                let mb = self.known_u32_max_inner(*y, next, visiting);
                if ma == 0 {
                    mb
                } else if mb == 0 {
                    ma
                } else {
                    u32::MAX >> (ma | mb).leading_zeros()
                }
            }
            Op::Bin(Bin::UDiv, x, y) => match self.int_k(*y) {
                Some((_, d)) if d > 0 && d <= u64::from(type_max) => {
                    self.known_u32_max_inner(*x, next, visiting) / (d as u32)
                }
                _ => type_max,
            },
            Op::Bin(Bin::URem, _, y) => match self.int_k(*y) {
                Some((_, d)) if d > 0 && d <= u64::from(type_max) => (d as u32) - 1,
                _ => type_max,
            },
            Op::Select(cond, x, y) => {
                if let Some((1, k)) = self.int_k(*cond) {
                    if k != 0 {
                        self.known_u32_max_inner(*x, next, visiting)
                    } else {
                        self.known_u32_max_inner(*y, next, visiting)
                    }
                } else if let V::Inst(ci) = *cond
                    && let Op::Cmp(p, ca, cb) = self.insts[ci as usize].op
                    && let Some((cb_bits, k)) = self.int_k(cb)
                    && cb_bits <= 32
                    && matches!(self.types[self.type_of(ca).0 as usize], TypeDef::Int(ab) if ab <= 32)
                    && self.known_u32_max_inner(ca, next, visiting) < k as u32
                {
                    match p {
                        pred::IUGE => self.known_u32_max_inner(*y, next, visiting),
                        pred::IULT => self.known_u32_max_inner(*x, next, visiting),
                        _ => self
                            .known_u32_max_inner(*x, next, visiting)
                            .max(self.known_u32_max_inner(*y, next, visiting)),
                    }
                } else {
                    self.known_u32_max_inner(*x, next, visiting)
                        .max(self.known_u32_max_inner(*y, next, visiting))
                }
            }
            Op::Phi(inc) => {
                if inc.is_empty() || visiting.contains(&idx) {
                    return type_max;
                }
                visiting.push(idx);
                let mut best = 0u32;
                for &(val, _) in inc {
                    best = best.max(self.known_u32_max_inner(val, next, visiting));
                    if best >= type_max {
                        break;
                    }
                }
                visiting.pop();
                best
            }
            Op::Call(f, args) => {
                let name = self.funcs[*f as usize].name.as_str();
                if name == "dx.op.binary.i32" && args.len() == 3 {
                    match self.int_value(args[0]) {
                        // UMin (40): min of both bounds.
                        Some(40) => self
                            .known_u32_max_inner(args[1], next, visiting)
                            .min(self.known_u32_max_inner(args[2], next, visiting)),
                        // UMax (39): max of both bounds.
                        Some(39) => self
                            .known_u32_max_inner(args[1], next, visiting)
                            .max(self.known_u32_max_inner(args[2], next, visiting)),
                        _ => type_max,
                    }
                } else if name == "dx.op.tertiary.i32"
                    && args.len() == 4
                    && self.int_value(args[0]) == Some(51)
                {
                    // Ubfe (51): unsigned bitfield extract of `width` bits.
                    match self.int_k(args[1]) {
                        Some((_, 0)) => 0,
                        Some((_, w)) if w < 32 => (1u32 << (w as u32)) - 1,
                        _ => type_max,
                    }
                } else if (name == "dx.op.flattenedThreadIdInGroup.i32"
                    || name == "dx.op.flattenedThreadIdInGroup")
                    && args.first().and_then(|&a| self.int_value(a)) == Some(96)
                {
                    1023
                } else if (name == "dx.op.threadIdInGroup.i32" || name == "dx.op.threadIdInGroup")
                    && args.first().and_then(|&a| self.int_value(a)) == Some(95)
                {
                    1023
                } else if name == "dx.op.waveGetLaneIndex"
                    && args.first().and_then(|&a| self.int_value(a)) == Some(111)
                {
                    127
                } else if name == "dx.op.unaryBits.i32"
                    && args.len() == 2
                    && self.int_value(args[0]) == Some(31)
                {
                    // Countbits (31): popcount of a 32-bit integer is in 0..=32.
                    32
                } else {
                    type_max
                }
            }
            _ => type_max,
        };
        bound.min(type_max)
    }

    /// Whether `v` is a provably finite, non-zero, normal `f32` value (never 0,
    /// subnormal, Inf, or NaN).
    pub fn is_provably_nonzero_finite_f32(&self, v: V) -> bool {
        if self.is_provably_nonzero_finite_f32_rec(v, 4) {
            return true;
        }
        let mut min_vis = Vec::new();
        if self
            .min_val_f32(v, 6, &mut min_vis)
            .is_some_and(|lo| lo >= 1e-30)
        {
            let mut max_vis = Vec::new();
            if self.max_abs_f32(v, 6, &mut max_vis).is_some() {
                return true;
            }
        }
        false
    }

    fn is_provably_nonzero_finite_f32_rec(&self, v: V, depth: u32) -> bool {
        if self.float_k(v).is_some_and(|k| k.is_normal()) {
            return true;
        }
        if depth == 0 {
            return false;
        }
        let V::Inst(idx) = v else {
            return false;
        };
        let next = depth - 1;
        match &self.insts[idx as usize].op {
            Op::Cast(Cast::Bitcast, inner) => {
                if self.types[self.type_of(*inner).0 as usize] == TypeDef::Float {
                    return self.is_provably_nonzero_finite_f32_rec(*inner, next);
                }
                if let V::Inst(j) = *inner
                    && let Op::Cast(Cast::Bitcast, f) = self.insts[j as usize].op
                    && self.types[self.type_of(f).0 as usize] == TypeDef::Float
                {
                    return self.is_provably_nonzero_finite_f32_rec(f, next);
                }
                false
            }
            Op::Select(_, x, y) => {
                self.is_provably_nonzero_finite_f32_rec(*x, next)
                    && self.is_provably_nonzero_finite_f32_rec(*y, next)
            }
            Op::Bin(Bin::Sub, a, b)
                if self.types[self.insts[idx as usize].ty.0 as usize] == TypeDef::Float =>
            {
                self.float_k(*a).is_some_and(|k| k == 0.0)
                    && self.is_provably_nonzero_finite_f32_rec(*b, next)
            }
            Op::Call(f, args) => {
                self.funcs[*f as usize].name == "dx.op.unary.f32"
                    && args.len() == 2
                    && self.int_value(args[0]) == Some(6)
                    && self.is_provably_nonzero_finite_f32_rec(args[1], next)
            }
            _ => false,
        }
    }

    /// Whether `agg` is a `dx.op.sampleCmp.f32` (64) or `dx.op.sampleCmpLevelZero.f32` (65) call.
    fn is_sample_cmp_call(&self, agg: V) -> bool {
        let V::Inst(j) = agg else { return false };
        let Op::Call(f, args) = &self.insts[j as usize].op else {
            return false;
        };
        let name = self.funcs[*f as usize].name.as_str();
        (name == "dx.op.sampleCmp.f32" && args.first().and_then(|&a| self.int_value(a)) == Some(64))
            || (name == "dx.op.sampleCmpLevelZero.f32"
                && args.first().and_then(|&a| self.int_value(a)) == Some(65))
    }

    /// Sound finite `f64` lower bound `lo` on `v` (`v >= lo` for all runtime
    /// bit patterns; `v` is provably NEVER `NaN` and NEVER `-Inf`, though `+Inf`
    /// is permitted).
    pub fn min_val_f32(&self, v: V, depth: u32, visiting: &mut Vec<u32>) -> Option<f64> {
        const MAX_ARITH_BOUND: f64 = 1e35;
        const ROUND_DOWN: f64 = 1.0 - 1e-6;
        const ROUND_UP: f64 = 1.0 + 1e-6;

        if let Some(k) = self.float_k(v) {
            return k.is_finite().then(|| f64::from(k));
        }
        if depth == 0 {
            return None;
        }
        let V::Inst(idx) = v else {
            return None;
        };
        let is_f32 = self.types[self.insts[idx as usize].ty.0 as usize] == TypeDef::Float;
        let next = depth - 1;
        match &self.insts[idx as usize].op {
            Op::Cast(Cast::UiToFp, _) if is_f32 => Some(0.0),
            Op::Cast(Cast::Bitcast, inner) => {
                if self.types[self.type_of(*inner).0 as usize] == TypeDef::Float {
                    return self.min_val_f32(*inner, next, visiting);
                }
                if let V::Inst(j) = *inner
                    && let Op::Cast(Cast::Bitcast, f) = self.insts[j as usize].op
                    && self.types[self.type_of(f).0 as usize] == TypeDef::Float
                {
                    return self.min_val_f32(f, next, visiting);
                }
                None
            }
            Op::Extract(agg, lane) if is_f32 && *lane < 4 && self.is_sample_cmp_call(*agg) => {
                Some(0.0)
            }
            Op::Select(_, x, y) if is_f32 => {
                let lx = self.min_val_f32(*x, next, visiting)?;
                let ly = self.min_val_f32(*y, next, visiting)?;
                Some(lx.min(ly))
            }
            Op::Phi(inc) if is_f32 => {
                if inc.is_empty() || visiting.contains(&idx) {
                    return None;
                }
                visiting.push(idx);
                let mut best = f64::INFINITY;
                let mut ok = true;
                for &(val, _) in inc {
                    if let Some(lo) = self.min_val_f32(val, next, visiting) {
                        best = best.min(lo);
                    } else {
                        ok = false;
                        break;
                    }
                }
                visiting.pop();
                (ok && best.is_finite()).then_some(best)
            }
            Op::Bin(Bin::Add, a, b) if is_f32 => {
                let la = self.min_val_f32(*a, next, visiting)?;
                let lb = self.min_val_f32(*b, next, visiting)?;
                let raw = la + lb;
                let lo = if la >= 0.0 && lb >= 0.0 {
                    (raw * ROUND_DOWN).max(la.max(lb))
                } else if raw >= 0.0 {
                    raw * ROUND_DOWN
                } else {
                    raw * ROUND_UP
                };
                (lo.is_finite() && lo >= -MAX_ARITH_BOUND).then_some(lo)
            }
            Op::Bin(Bin::Sub, a, b) if is_f32 => {
                let la = self.min_val_f32(*a, next, visiting)?;
                let mut max_vis = Vec::new();
                let mb = self.max_abs_f32(*b, next, &mut max_vis)?;
                let raw = la - mb;
                let lo = if raw >= 0.0 {
                    raw * ROUND_DOWN
                } else {
                    raw * ROUND_UP
                };
                (lo.is_finite() && lo >= -MAX_ARITH_BOUND).then_some(lo)
            }
            Op::Bin(Bin::Mul, a, b) if is_f32 => {
                if a == b {
                    let mut max_vis = Vec::new();
                    if self.max_abs_f32(*a, next, &mut max_vis).is_some() {
                        return Some(0.0);
                    }
                }
                let la = self.min_val_f32(*a, next, visiting)?;
                let lb = self.min_val_f32(*b, next, visiting)?;
                if la >= 0.0 && lb >= 0.0 {
                    let both_pos = la >= 1e-30 && lb >= 1e-30;
                    let both_finite = if both_pos {
                        true
                    } else {
                        let mut va = Vec::new();
                        let mut vb = Vec::new();
                        self.max_abs_f32(*a, next, &mut va).is_some()
                            && self.max_abs_f32(*b, next, &mut vb).is_some()
                    };
                    if both_finite {
                        let prod = la * lb;
                        let lo = if prod < 1e-35 { 0.0 } else { prod * ROUND_DOWN };
                        return (lo.is_finite()).then_some(lo);
                    }
                }
                None
            }
            Op::Call(f, args) => {
                let name = self.funcs[*f as usize].name.as_str();
                if name == "dx.op.unary.f32" && args.len() == 2 {
                    match self.int_value(args[0]) {
                        // Saturate: always in [0, 1].
                        Some(7) => Some(0.0),
                        // FAbs of finite: always >= 0.
                        Some(6) => {
                            let mut max_vis = Vec::new();
                            self.max_abs_f32(args[1], next, &mut max_vis).map(|_| 0.0)
                        }
                        // Sqrt of non-negative: >= 0 (and >= sqrt(lo) when lo >= 1e-30).
                        Some(24) => {
                            let lo = self.min_val_f32(args[1], next, visiting)?;
                            if lo >= 1e-30 {
                                Some(lo.sqrt() * ROUND_DOWN)
                            } else if lo >= 0.0 {
                                Some(0.0)
                            } else {
                                None
                            }
                        }
                        // Rsqrt of positive: >= 0 (and >= 1/sqrt(ma) when finite).
                        Some(25) => {
                            let lo = self.min_val_f32(args[1], next, visiting)?;
                            if lo >= 1e-30 {
                                let mut max_vis = Vec::new();
                                if let Some(ma) = self.max_abs_f32(args[1], next, &mut max_vis) {
                                    let lb = (1.0 / ma.max(lo).sqrt()) * ROUND_DOWN;
                                    Some(if lb < 1e-35 { 0.0 } else { lb })
                                } else {
                                    Some(0.0)
                                }
                            } else {
                                None
                            }
                        }
                        // Exp (exp2) of non-NaN / finite: >= 0 (or >= 2^lo when bounded below).
                        Some(21) => {
                            if let Some(lo) = self.min_val_f32(args[1], next, visiting) {
                                if lo >= -100.0 {
                                    Some(2.0f64.powf(lo.min(100.0)) * ROUND_DOWN)
                                } else {
                                    Some(0.0)
                                }
                            } else {
                                let mut max_vis = Vec::new();
                                let ma = self.max_abs_f32(args[1], next, &mut max_vis)?;
                                if ma <= 100.0 {
                                    Some(2.0f64.powf(-ma) * ROUND_DOWN)
                                } else {
                                    Some(0.0)
                                }
                            }
                        }
                        // Cos, Sin of finite: always >= -1.0.
                        Some(12 | 13) => {
                            let mut max_vis = Vec::new();
                            self.max_abs_f32(args[1], next, &mut max_vis).map(|_| -1.0)
                        }
                        // Frac of finite: always >= 0.0.
                        Some(22) => {
                            let mut max_vis = Vec::new();
                            self.max_abs_f32(args[1], next, &mut max_vis).map(|_| 0.0)
                        }
                        _ => None,
                    }
                } else if name == "dx.op.binary.f32" && args.len() == 3 {
                    match self.int_value(args[0]) {
                        // FMax (35): DXIL maxNum(NaN, y) == y, so if EITHER arg has a sound
                        // lower bound, the result is never NaN and always >= that bound.
                        Some(35) => {
                            let la = self.min_val_f32(args[1], next, visiting);
                            let lb = self.min_val_f32(args[2], next, visiting);
                            match (la, lb) {
                                (Some(a), Some(b)) => Some(a.max(b)),
                                (Some(a), None) => Some(a),
                                (None, Some(b)) => Some(b),
                                (None, None) => None,
                            }
                        }
                        // FMin (36): both args must have sound lower bounds.
                        Some(36) => {
                            let la = self.min_val_f32(args[1], next, visiting)?;
                            let lb = self.min_val_f32(args[2], next, visiting)?;
                            Some(la.min(lb))
                        }
                        _ => None,
                    }
                } else if is_f32 && self.is_sample_cmp_call(v) {
                    Some(0.0)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Sound finite `f64` upper bound `hi` on `v` (`v <= hi` for all runtime
    /// bit patterns; `v` is provably NEVER `NaN` and NEVER `+Inf`, though `-Inf`
    /// is permitted).
    pub fn max_val_f32(&self, v: V, depth: u32, visiting: &mut Vec<u32>) -> Option<f64> {
        const MAX_ARITH_BOUND: f64 = 1e35;
        const ROUND_DOWN: f64 = 1.0 - 1e-6;
        const ROUND_UP: f64 = 1.0 + 1e-6;

        if let Some(k) = self.float_k(v) {
            return k.is_finite().then(|| f64::from(k));
        }
        if depth == 0 {
            return None;
        }
        let V::Inst(idx) = v else {
            return None;
        };
        let is_f32 = self.types[self.insts[idx as usize].ty.0 as usize] == TypeDef::Float;
        let next = depth - 1;
        match &self.insts[idx as usize].op {
            Op::Cast(Cast::Bitcast, inner) => {
                if self.types[self.type_of(*inner).0 as usize] == TypeDef::Float {
                    return self.max_val_f32(*inner, next, visiting);
                }
                if let V::Inst(j) = *inner
                    && let Op::Cast(Cast::Bitcast, f) = self.insts[j as usize].op
                    && self.types[self.type_of(f).0 as usize] == TypeDef::Float
                {
                    return self.max_val_f32(f, next, visiting);
                }
                None
            }
            Op::Extract(agg, lane) if is_f32 && *lane < 4 && self.is_sample_cmp_call(*agg) => {
                Some(1.0)
            }
            Op::Select(_, x, y) if is_f32 => {
                let hx = self.max_val_f32(*x, next, visiting)?;
                let hy = self.max_val_f32(*y, next, visiting)?;
                Some(hx.max(hy))
            }
            Op::Phi(inc) if is_f32 => {
                if inc.is_empty() || visiting.contains(&idx) {
                    return None;
                }
                visiting.push(idx);
                let mut best = f64::NEG_INFINITY;
                let mut ok = true;
                for &(val, _) in inc {
                    if let Some(hi) = self.max_val_f32(val, next, visiting) {
                        best = best.max(hi);
                    } else {
                        ok = false;
                        break;
                    }
                }
                visiting.pop();
                (ok && best.is_finite()).then_some(best)
            }
            Op::Bin(Bin::Add, a, b) if is_f32 => {
                let ha = self.max_val_f32(*a, next, visiting)?;
                let hb = self.max_val_f32(*b, next, visiting)?;
                let raw = ha + hb;
                let hi = if raw >= 0.0 {
                    raw * ROUND_UP
                } else {
                    raw * ROUND_DOWN
                };
                (hi.is_finite() && hi <= MAX_ARITH_BOUND).then_some(hi)
            }
            Op::Bin(Bin::Sub, a, b) if is_f32 => {
                if self.float_k(*a).is_some_and(|k| k == 0.0) {
                    let mut min_vis = Vec::new();
                    return self.min_val_f32(*b, next, &mut min_vis).map(|lo| -lo);
                }
                let mut max_vis = Vec::new();
                self.max_abs_f32(v, depth, &mut max_vis)
            }
            Op::Call(f, args) => {
                let name = self.funcs[*f as usize].name.as_str();
                if name == "dx.op.unary.f32" && args.len() == 2 && self.int_value(args[0]) == Some(7)
                {
                    // Saturate: always <= 1.0.
                    Some(1.0)
                } else if name == "dx.op.binary.f32" && args.len() == 3 {
                    match self.int_value(args[0]) {
                        // FMin (36): DXIL minNum(NaN, y) == y, so if EITHER arg has a sound
                        // upper bound, the result is never NaN and always <= that bound.
                        Some(36) => {
                            let ha = self.max_val_f32(args[1], next, visiting);
                            let hb = self.max_val_f32(args[2], next, visiting);
                            match (ha, hb) {
                                (Some(a), Some(b)) => Some(a.min(b)),
                                (Some(a), None) => Some(a),
                                (None, Some(b)) => Some(b),
                                (None, None) => None,
                            }
                        }
                        // FMax (35): both args must have sound upper bounds.
                        Some(35) => {
                            let ha = self.max_val_f32(args[1], next, visiting)?;
                            let hb = self.max_val_f32(args[2], next, visiting)?;
                            Some(ha.max(hb))
                        }
                        _ => None,
                    }
                } else {
                    let mut max_vis = Vec::new();
                    self.max_abs_f32(v, depth, &mut max_vis)
                }
            }
            _ => {
                let mut max_vis = Vec::new();
                self.max_abs_f32(v, depth, &mut max_vis)
            }
        }
    }

    /// Sound `f64` upper bound on `|v|` when `v` is provably a finite `f32`
    /// (never `±Inf` or `NaN`), rejecting cyclic `Phi` nodes via `visiting`.
    pub fn max_abs_f32(&self, v: V, depth: u32, visiting: &mut Vec<u32>) -> Option<f64> {
        /// Safety ceiling well below `f32::MAX` (`~3.4e38`) so combined
        /// arithmetic results cannot overflow to `±Inf` under `f32` rounding.
        const MAX_ARITH_BOUND: f64 = 1e35;
        /// Conservative multiplicative slack per `f32` rounding step (`>> 2^-23`).
        const ROUND_SLACK: f64 = 1.0 + 1e-6;

        if let Some(k) = self.float_k(v) {
            return k.is_finite().then(|| f64::from(k).abs());
        }
        if depth == 0 {
            return None;
        }
        let V::Inst(idx) = v else {
            return None;
        };
        let is_f32 = self.types[self.insts[idx as usize].ty.0 as usize] == TypeDef::Float;
        let next = depth - 1;
        match &self.insts[idx as usize].op {
            Op::Cast(Cast::UiToFp, x) if is_f32 => {
                match self.types[self.type_of(*x).0 as usize] {
                    TypeDef::Int(b) if b <= 32 => {
                        Some(f64::from(self.known_u32_max(*x, 4) as f32))
                    }
                    TypeDef::Int(b) if b <= 64 => Some(u64::MAX as f64),
                    _ => None,
                }
            }
            Op::Cast(Cast::SiToFp, x) if is_f32 => {
                match self.types[self.type_of(*x).0 as usize] {
                    TypeDef::Int(b) if b <= 32 => Some(f64::from(u32::MAX)),
                    TypeDef::Int(b) if b <= 64 => Some(u64::MAX as f64),
                    _ => None,
                }
            }
            Op::Cast(Cast::Bitcast, inner) => {
                if self.types[self.type_of(*inner).0 as usize] == TypeDef::Float {
                    return self.max_abs_f32(*inner, next, visiting);
                }
                if let V::Inst(j) = *inner
                    && let Op::Cast(Cast::Bitcast, f) = self.insts[j as usize].op
                    && self.types[self.type_of(f).0 as usize] == TypeDef::Float
                {
                    return self.max_abs_f32(f, next, visiting);
                }
                None
            }
            Op::Extract(agg, lane) if is_f32 && *lane < 4 && self.is_sample_cmp_call(*agg) => {
                Some(1.0)
            }
            Op::Select(_, x, y) => {
                let mx = self.max_abs_f32(*x, next, visiting)?;
                let my = self.max_abs_f32(*y, next, visiting)?;
                Some(mx.max(my))
            }
            Op::Bin(op @ (Bin::Add | Bin::Sub), a, b) if is_f32 => {
                if *op == Bin::Sub && self.float_k(*a).is_some_and(|k| k == 0.0) {
                    return self.max_abs_f32(*b, next, visiting);
                }
                let ma = self.max_abs_f32(*a, next, visiting)?;
                let mb = self.max_abs_f32(*b, next, visiting)?;
                let bound = (ma + mb) * ROUND_SLACK;
                (bound.is_finite() && bound <= MAX_ARITH_BOUND).then_some(bound)
            }
            Op::Bin(Bin::Mul, a, b) if is_f32 => {
                let ma = self.max_abs_f32(*a, next, visiting)?;
                let mb = self.max_abs_f32(*b, next, visiting)?;
                let bound = (ma * mb) * ROUND_SLACK;
                (bound.is_finite() && bound <= MAX_ARITH_BOUND).then_some(bound)
            }
            Op::Bin(Bin::SDiv, num, den) if is_f32 => {
                // LLVM/DXIL FDiv is encoded as Bin::SDiv on Float types.
                let mn = self.max_abs_f32(*num, next, visiting)?;
                let eps = if let Some(k) = self.float_k(*den)
                    && k.is_finite()
                {
                    f64::from(k).abs()
                } else {
                    let mut min_vis = Vec::new();
                    self.min_val_f32(*den, next, &mut min_vis)?
                };
                if eps >= 1e-30 {
                    let bound = (mn / eps) * ROUND_SLACK;
                    (bound.is_finite() && bound <= MAX_ARITH_BOUND).then_some(bound)
                } else {
                    None
                }
            }
            Op::Phi(inc) if is_f32 => {
                if inc.is_empty() || visiting.contains(&idx) {
                    return None;
                }
                visiting.push(idx);
                let mut best = 0.0f64;
                let mut ok = true;
                for &(val, _) in inc {
                    if let Some(m) = self.max_abs_f32(val, next, visiting) {
                        best = best.max(m);
                    } else {
                        ok = false;
                        break;
                    }
                }
                visiting.pop();
                ok.then_some(best)
            }
            Op::Call(f, args) => {
                let name = self.funcs[*f as usize].name.as_str();
                if name == "dx.op.unary.f32" && args.len() == 2 {
                    match self.int_value(args[0]) {
                        // Saturate clamps NaN -> 0 and ±Inf -> [0, 1].
                        Some(7) => Some(1.0),
                        // FAbs preserves magnitude and finiteness.
                        Some(6) => self.max_abs_f32(args[1], next, visiting),
                        // Cos, Sin, Frac: bounded in [-1, 1] / [0, 1] iff input finite.
                        Some(12 | 13 | 22) => {
                            self.max_abs_f32(args[1], next, visiting).map(|_| 1.0)
                        }
                        // Exp (exp2): finite if upper-bounded <= 116 (exp2(-Inf) == 0).
                        Some(21) => {
                            let mut max_vis = Vec::new();
                            let hi = self.max_val_f32(args[1], next, &mut max_vis)?;
                            if hi <= 116.0 {
                                let bound = 2.0f64.powf(hi.max(-150.0)) * ROUND_SLACK;
                                (bound.is_finite() && bound <= MAX_ARITH_BOUND).then_some(bound)
                            } else {
                                None
                            }
                        }
                        // Log (log2): finite iff 0 < eps <= arg <= ma < +Inf.
                        Some(23) => {
                            let ma = self.max_abs_f32(args[1], next, visiting)?;
                            let mut min_vis = Vec::new();
                            let eps = self.min_val_f32(args[1], next, &mut min_vis)?;
                            if eps >= 1e-30 && ma >= eps {
                                let bound =
                                    eps.log2().abs().max(ma.log2().abs()) * ROUND_SLACK;
                                (bound.is_finite() && bound <= MAX_ARITH_BOUND).then_some(bound)
                            } else {
                                None
                            }
                        }
                        // Sqrt: finite iff 0 <= arg <= ma < +Inf.
                        Some(24) => {
                            let ma = self.max_abs_f32(args[1], next, visiting)?;
                            let mut min_vis = Vec::new();
                            let lo = self.min_val_f32(args[1], next, &mut min_vis)?;
                            if lo >= 0.0 {
                                let bound = ma.sqrt() * ROUND_SLACK;
                                (bound.is_finite() && bound <= MAX_ARITH_BOUND).then_some(bound)
                            } else {
                                None
                            }
                        }
                        // Rsqrt: finite iff arg >= eps >= 1e-30 (rsqrt(+Inf) == +0.0).
                        Some(25) => {
                            let mut min_vis = Vec::new();
                            let eps = self.min_val_f32(args[1], next, &mut min_vis)?;
                            if eps >= 1e-30 {
                                let bound = (1.0 / eps.sqrt()) * ROUND_SLACK;
                                (bound.is_finite() && bound <= MAX_ARITH_BOUND).then_some(bound)
                            } else {
                                None
                            }
                        }
                        // Round_{ne,ni,pi,z}: always finite iff input finite; grows by <= 1.
                        Some(26 | 27 | 28 | 29) => self
                            .max_abs_f32(args[1], next, visiting)
                            .map(|m| (m + 1.0).min(f64::from(f32::MAX))),
                        _ => None,
                    }
                } else if name == "dx.op.binary.f32" && args.len() == 3 {
                    match self.int_value(args[0]) {
                        // FMax: finite if both finite, or one finite and the other has a finite upper bound.
                        Some(35) => {
                            let fa = self.max_abs_f32(args[1], next, visiting);
                            let fb = self.max_abs_f32(args[2], next, visiting);
                            match (fa, fb) {
                                (Some(ma), Some(mb)) => Some(ma.max(mb)),
                                (None, Some(mb)) => self
                                    .fmin_operand_max_abs_f32(args[1], next, visiting)
                                    .or_else(|| {
                                        let mut max_vis = Vec::new();
                                        self.max_val_f32(args[1], next, &mut max_vis)
                                            .map(f64::abs)
                                    })
                                    .map(|ua| mb.max(ua)),
                                (Some(ma), None) => self
                                    .fmin_operand_max_abs_f32(args[2], next, visiting)
                                    .or_else(|| {
                                        let mut max_vis = Vec::new();
                                        self.max_val_f32(args[2], next, &mut max_vis)
                                            .map(f64::abs)
                                    })
                                    .map(|ub| ma.max(ub)),
                                (None, None) => None,
                            }
                        }
                        // FMin: finite if both finite, or one finite and the other has a finite lower bound.
                        Some(36) => {
                            let fa = self.max_abs_f32(args[1], next, visiting);
                            let fb = self.max_abs_f32(args[2], next, visiting);
                            match (fa, fb) {
                                (Some(ma), Some(mb)) => Some(ma.max(mb)),
                                (None, Some(mb)) => self
                                    .fmax_operand_max_abs_f32(args[1], next, visiting)
                                    .or_else(|| {
                                        let mut min_vis = Vec::new();
                                        self.min_val_f32(args[1], next, &mut min_vis)
                                            .map(f64::abs)
                                    })
                                    .map(|la| mb.max(la)),
                                (Some(ma), None) => self
                                    .fmax_operand_max_abs_f32(args[2], next, visiting)
                                    .or_else(|| {
                                        let mut min_vis = Vec::new();
                                        self.min_val_f32(args[2], next, &mut min_vis)
                                            .map(f64::abs)
                                    })
                                    .map(|lb| ma.max(lb)),
                                (None, None) => None,
                            }
                        }
                        _ => None,
                    }
                } else if name == "dx.op.tertiary.f32"
                    && args.len() == 4
                    && self.int_value(args[0]) == Some(46)
                {
                    // FMad(a, b, c) = a * b + c.
                    let ma = self.max_abs_f32(args[1], next, visiting)?;
                    let mb = self.max_abs_f32(args[2], next, visiting)?;
                    let mc = self.max_abs_f32(args[3], next, visiting)?;
                    let bound = (ma * mb + mc) * ROUND_SLACK;
                    (bound.is_finite() && bound <= MAX_ARITH_BOUND).then_some(bound)
                } else if (name == "dx.op.dot2.f32"
                    && args.len() == 5
                    && self.int_value(args[0]) == Some(54))
                    || (name == "dx.op.dot3.f32"
                        && args.len() == 7
                        && self.int_value(args[0]) == Some(55))
                    || (name == "dx.op.dot4.f32"
                        && args.len() == 9
                        && self.int_value(args[0]) == Some(56))
                {
                    let n = (args.len() - 1) / 2;
                    let mut sum = 0.0f64;
                    for k in 0..n {
                        let ma = self.max_abs_f32(args[1 + k], next, visiting)?;
                        let mb = self.max_abs_f32(args[1 + n + k], next, visiting)?;
                        sum += ma * mb;
                    }
                    let bound = sum * ROUND_SLACK;
                    (bound.is_finite() && bound <= MAX_ARITH_BOUND).then_some(bound)
                } else if is_f32 && self.is_sample_cmp_call(v) {
                    Some(1.0)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn fmax_operand_max_abs_f32(
        &self,
        v: V,
        depth: u32,
        visiting: &mut Vec<u32>,
    ) -> Option<f64> {
        if depth == 0 {
            return None;
        }
        let V::Inst(idx) = v else {
            return None;
        };
        if let Op::Call(f, args) = &self.insts[idx as usize].op
            && self.funcs[*f as usize].name == "dx.op.binary.f32"
            && args.len() == 3
            && self.int_value(args[0]) == Some(35)
        {
            return self
                .max_abs_f32(args[1], depth - 1, visiting)
                .or_else(|| self.max_abs_f32(args[2], depth - 1, visiting));
        }
        None
    }

    fn fmin_operand_max_abs_f32(
        &self,
        v: V,
        depth: u32,
        visiting: &mut Vec<u32>,
    ) -> Option<f64> {
        if depth == 0 {
            return None;
        }
        let V::Inst(idx) = v else {
            return None;
        };
        if let Op::Call(f, args) = &self.insts[idx as usize].op
            && self.funcs[*f as usize].name == "dx.op.binary.f32"
            && args.len() == 3
            && self.int_value(args[0]) == Some(36)
        {
            return self
                .max_abs_f32(args[1], depth - 1, visiting)
                .or_else(|| self.max_abs_f32(args[2], depth - 1, visiting));
        }
        None
    }

    /// Whether `v` (an `f32` value) is provably finite (never `±Inf` or `NaN`).
    pub fn is_provably_finite_f32(&self, v: V, depth: u32) -> bool {
        let mut visiting = Vec::new();
        self.max_abs_f32(v, depth, &mut visiting).is_some()
    }

    /// Whether `v` (an `f32` value) is provably non-negative with positive sign bit
    /// (never `-0.0` or negative).
    pub fn is_provably_nonneg_f32(&self, v: V, depth: u32) -> bool {
        if let Some(k) = self.float_k(v) {
            return !k.is_nan() && k.is_sign_positive();
        }
        if depth == 0 {
            return false;
        }
        let V::Inst(idx) = v else {
            return false;
        };
        let next = depth - 1;
        match &self.insts[idx as usize].op {
            Op::Cast(Cast::UiToFp, _) => true,
            Op::Select(_, x, y) => {
                self.is_provably_nonneg_f32(*x, next) && self.is_provably_nonneg_f32(*y, next)
            }
            Op::Call(f, args) => {
                self.funcs[*f as usize].name == "dx.op.unary.f32"
                    && args.len() == 2
                    && self.int_value(args[0]) == Some(6) // FAbs clears sign bit
            }
            _ => false,
        }
    }

    /// Whether `f` with `args` is `dx.op.binary.i32` `UMin` (opcode 40),
    /// returning its two operands `(a, b)`.
    fn umin_args(&self, f: u32, args: &[V]) -> Option<(V, V)> {
        if args.len() == 3
            && self.int_k(args[0]) == Some((32, 40))
            && self.funcs[f as usize].name == "dx.op.binary.i32"
        {
            Some((args[1], args[2]))
        } else {
            None
        }
    }

    /// Whether `v` is a `Const::Undef`.
    fn is_undef(&self, v: V) -> bool {
        matches!(v, V::Const(i) if self.consts[i as usize].1 == Const::Undef)
    }

    fn raw_load_mask(&self, args: &[V]) -> Option<u8> {
        if args.len() != 6 || self.int_k(args[0]) != Some((32, 139)) {
            return None;
        }
        let (_, m) = self.int_k(args[4])?;
        let mask = u8::try_from(m).ok()?;
        (1..=15).contains(&mask).then_some(mask)
    }

    // Even identical SSA operands can choose opposite zero signs through
    // undef. Only follow producers whose results are stable across uses.
    fn is_legacy_square(&self, a: V, b: V) -> bool {
        a == b && self.stable_square_input(a, &mut ProofMemo::new())
    }

    fn stable_square_input(&self, v: V, memo: &mut ProofMemo<bool, 32>) -> bool {
        if let V::Const(c) = v {
            return match &self.consts[c as usize].1 {
                Const::Int(_) | Const::Half(_) | Const::Float(_) => true,
                Const::Aggregate(fields) => {
                    fields.iter().all(|&x| self.int_k(V::Const(x)).is_some())
                }
                Const::Undef => false,
            };
        }
        let V::Inst(i) = v else { return false };
        memo.prove(i, |memo| self.stable_square_inst(i, memo))
    }

    fn stable_square_inst(&self, i: u32, memo: &mut ProofMemo<bool, 32>) -> bool {
        let mut stable = |x| self.stable_square_input(x, memo);
        let inst = &self.insts[i as usize];
        match &inst.op {
            Op::Cast(Cast::Bitcast | Cast::UiToFp | Cast::SiToFp, x) => stable(*x),
            Op::Bin(Bin::Add | Bin::Sub | Bin::Mul | Bin::And | Bin::Or | Bin::Xor, x, y)
            | Op::Cmp(_, x, y) => stable(*x) && stable(*y),
            // Opcode 4 also names integer division, which can produce poison.
            Op::Bin(Bin::SDiv, x, y) if self.types[inst.ty.0 as usize] == TypeDef::Float => {
                self.float_k(*y).is_some_and(f32::is_normal) && stable(*x)
            }
            Op::Bin(Bin::Shl | Bin::LShr | Bin::AShr, x, y) => {
                matches!(self.int_k(*y), Some((32, 0..=31))) && stable(*x)
            }
            Op::Select(c, x, y) => stable(*c) && stable(*x) && stable(*y),
            Op::Phi(incoming) => {
                (1..=8).contains(&incoming.len()) && incoming.iter().all(|&(x, _)| stable(x))
            }
            Op::Call(f, args) => match self.funcs[*f as usize].name.as_str() {
                "dx.op.unary.f32" => {
                    matches!(args.as_slice(), [op, x]
                        if matches!(self.int_value(*op), Some(6 | 7 | 12 | 13 | 24)) && stable(*x))
                }
                "dx.op.binary.f32" => {
                    matches!(args.as_slice(), [op, x, y]
                        if matches!(self.int_value(*op), Some(35 | 36)) && stable(*x) && stable(*y))
                }
                "dx.op.tertiary.f32" => {
                    matches!(args.as_slice(), [op, x, y, z]
                        if self.int_value(*op) == Some(46) && stable(*x) && stable(*y) && stable(*z))
                }
                "dx.op.binary.i32" => {
                    self.umin_args(*f, args).is_some_and(|(x, y)| stable(x) && stable(y))
                }
                "dx.op.threadIdInGroup.i32"
                | "dx.op.createHandleFromBinding"
                | "dx.op.createHandleFromHeap"
                | "dx.op.annotateHandle" => args.iter().copied().all(stable),
                _ => false,
            },
            Op::Extract(V::Inst(j), lane) if *lane < 4 => {
                let Op::Call(f, args) = &self.insts[*j as usize].op else { return false };
                match self.funcs[*f as usize].name.as_str() {
                    "dx.op.cbufferLoadLegacy.i32" => args.iter().copied().all(stable),
                    // Raw buffers take an unused undef element offset. Only
                    // lanes requested by the mask have a defined result.
                    "dx.op.rawBufferLoad.i32" | "dx.op.rawBufferLoad.f32" => {
                        self.raw_load_mask(args).is_some_and(|mask| mask & (1 << lane) != 0)
                            && (self.is_undef(args[3]) || stable(args[3]))
                            && stable(args[1])
                            && stable(args[2])
                            && stable(args[5])
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    fn is_pos_normal_f32_const(&self, v: V) -> bool {
        self.float_k(v).is_some_and(|k| k.is_normal() && k > 0.0)
    }

    /// For a finite magnitude just above a power of two, a rounded f32
    /// logarithm can miss the extra bit. Bound all subnormals by 2^-126.
    fn magnitude_ceiling(x: f32) -> f32 {
        let bits = x.abs().to_bits();
        let biased = bits >> 23;
        if biased == 0 {
            return -126.0;
        }
        (biased + u32::from(bits & 0x7f_ffff != 0)) as f32 - 127.0
    }

    /// Computes conservative, sound [`FloatNonNeg`] properties of an `f32` SSA
    /// value, valid under both FTZ=0 and FTZ=1.
    fn float_nonneg_info(&self, v: V) -> FloatNonNeg {
        const MAX_DEPTH: u32 = 8;
        self.float_nonneg_rec(v, MAX_DEPTH, &mut ProofMemo::new())
    }

    fn float_nonneg_rec(&self, v: V, depth: u32, memo: &mut ProofMemo<FloatNonNeg, 64>) -> FloatNonNeg {
        if let Some(f) = self.float_k(v) {
            return FloatNonNeg {
                bound: f.is_finite().then(|| Self::magnitude_ceiling(f)),
                nonneg_zero: !f.is_nan() && f.is_sign_positive(),
                unit_interval: (0.0..=1.0).contains(&f),
            };
        }
        let V::Inst(i) = v else {
            return FloatNonNeg::default();
        };
        if !matches!(self.types[self.insts[i as usize].ty.0 as usize], TypeDef::Float) {
            return FloatNonNeg::default();
        }
        let Some(depth) = depth.checked_sub(1) else {
            return FloatNonNeg::default();
        };
        memo.prove(i, |memo| self.float_nonneg_inst(i, depth, memo))
    }

    fn float_nonneg_inst(&self, i: u32, depth: u32, memo: &mut ProofMemo<FloatNonNeg, 64>) -> FloatNonNeg {
        let mut info = |x: V| self.float_nonneg_rec(x, depth, memo);
        // Derived arithmetic caps below 2^126 to rule out overflow into `±Inf`.
        let held = |e: f32| (e < 126.0).then_some(e);
        match &self.insts[i as usize].op {
            Op::Cast(Cast::UiToFp, x) => {
                let Some(bits) = self.int_bits(self.type_of(*x)) else {
                    return FloatNonNeg::default();
                };
                if bits <= 64 {
                    FloatNonNeg {
                        bound: Some(bits as f32),
                        nonneg_zero: true,
                        unit_interval: bits == 1,
                    }
                } else {
                    FloatNonNeg::default()
                }
            }
            Op::Cast(Cast::SiToFp, x) => {
                let Some(bits) = self.int_bits(self.type_of(*x)) else {
                    return FloatNonNeg::default();
                };
                if bits <= 64 {
                    FloatNonNeg {
                        bound: Some(bits as f32),
                        nonneg_zero: false,
                        unit_interval: false,
                    }
                } else {
                    FloatNonNeg::default()
                }
            }
            Op::Cast(Cast::Bitcast, x) => {
                if let V::Inst(j) = *x
                    && let Op::Cast(Cast::Bitcast, y) = self.insts[j as usize].op
                    && self.type_of(y) == self.insts[i as usize].ty
                {
                    return info(y);
                }
                FloatNonNeg::default()
            }
            Op::Bin(Bin::Add, a, b) => {
                let (pa, pb) = (info(*a), info(*b));
                FloatNonNeg {
                    bound: pa.bound.zip(pb.bound).and_then(|(ea, eb)| held(ea.max(eb) + 1.0)),
                    nonneg_zero: pa.nonneg_zero && pb.nonneg_zero,
                    unit_interval: false,
                }
            }
            Op::Bin(Bin::Sub, a, b) => {
                let (pa, pb) = (info(*a), info(*b));
                if pb.unit_interval
                    && let Some(ka) = self.float_k(*a)
                    && ka.is_finite()
                    && ka >= 1.0
                {
                    return FloatNonNeg {
                        bound: pa.bound,
                        nonneg_zero: true,
                        unit_interval: ka == 1.0,
                    };
                }
                FloatNonNeg {
                    bound: pa.bound.zip(pb.bound).and_then(|(ea, eb)| held(ea.max(eb) + 1.0)),
                    nonneg_zero: false,
                    unit_interval: false,
                }
            }
            Op::Bin(Bin::Mul, a, b) => {
                let (pa, pb) = (info(*a), info(*b));
                let same = self.is_legacy_square(*a, *b);
                FloatNonNeg {
                    bound: pa.bound.zip(pb.bound).and_then(|(ea, eb)| held(ea + eb)),
                    nonneg_zero: same || (pa.nonneg_zero && pb.nonneg_zero),
                    unit_interval: (pa.unit_interval && pb.unit_interval)
                        || (same && pa.bound.is_some_and(|e| e <= 0.0)),
                }
            }
            // As in max_abs_f32, binary opcode 4 is FDiv for a float result.
            Op::Bin(Bin::SDiv, a, b) => {
                let Some(k) = self.float_k(*b).filter(|k| k.is_normal()) else {
                    return FloatNonNeg::default();
                };
                // The exponent field gives the lower power of two exactly,
                // even one ULP below the next power (e.g. 0x417f_ffff).
                let lower = (k.abs().to_bits() >> 23) as f32 - 127.0;
                let bound = info(*a).bound.and_then(|e| held(e - lower));
                // Only an unsigned conversion or a constant +0 or >= 1 has
                // this proof. A nonzero result must remain normal under FTZ.
                let whole = match *a {
                    V::Inst(i) => matches!(self.insts[i as usize].op, Op::Cast(Cast::UiToFp, _)),
                    _ => self.float_k(*a).is_some_and(|x| x.to_bits() == 0 || x >= 1.0),
                };
                FloatNonNeg {
                    bound,
                    nonneg_zero: bound.is_some() && whole && k > 0.0 && lower < 125.0,
                    unit_interval: false,
                }
            }
            Op::Select(_, a, b) => {
                let (pa, pb) = (info(*a), info(*b));
                FloatNonNeg {
                    bound: pa.bound.zip(pb.bound).map(|(ea, eb)| ea.max(eb)),
                    nonneg_zero: pa.nonneg_zero && pb.nonneg_zero,
                    unit_interval: pa.unit_interval && pb.unit_interval,
                }
            }
            Op::Phi(incoming) => {
                if incoming.is_empty() || incoming.len() > 8 {
                    return FloatNonNeg::default();
                }
                let mut acc = info(incoming[0].0);
                for &(val, _) in &incoming[1..] {
                    let p = info(val);
                    acc.bound = acc.bound.zip(p.bound).map(|(ea, eb)| ea.max(eb));
                    acc.nonneg_zero &= p.nonneg_zero;
                    acc.unit_interval &= p.unit_interval;
                    if acc.bound.is_none() && !acc.nonneg_zero {
                        return FloatNonNeg::default();
                    }
                }
                acc
            }
            Op::Call(f, args) => {
                let Some((_, code)) = args.first().and_then(|&a| self.int_k(a)) else {
                    return FloatNonNeg::default();
                };
                match (self.funcs[*f as usize].name.as_str(), code, &args[1..]) {
                    // Saturate clamps infinities and maps NaN to zero, but can
                    // preserve -0 on a tie. Only inherit a proven clear sign.
                    ("dx.op.unary.f32", 7, [x]) => FloatNonNeg {
                        bound: Some(0.0),
                        nonneg_zero: info(*x).nonneg_zero,
                        unit_interval: true,
                    },
                    // FAbs: clears bit 31 unconditionally.
                    ("dx.op.unary.f32", 6, [x]) => {
                        let px = info(*x);
                        FloatNonNeg {
                            bound: px.bound,
                            nonneg_zero: true,
                            unit_interval: px.unit_interval,
                        }
                    }
                    // Exp (2^x): sign bit is always 0 for non-NaN; |x| <= 2^e <= 64 -> 2^x <= 2^(2^e).
                    ("dx.op.unary.f32", 21, [x]) => {
                        let px = info(*x);
                        FloatNonNeg {
                            bound: px.bound.and_then(|e| (e <= 6.0).then(|| 2f32.powf(e).ceil())),
                            nonneg_zero: true,
                            unit_interval: false,
                        }
                    }
                    // Rsqrt: rsqrt(-0.0) == -Inf, so require x already nonneg_zero.
                    ("dx.op.unary.f32", 25, [x]) => {
                        let px = info(*x);
                        FloatNonNeg {
                            bound: None,
                            nonneg_zero: px.nonneg_zero,
                            unit_interval: false,
                        }
                    }
                    // Sqrt: IEEE sqrt(-0.0) == -0.0, so require x already nonneg_zero.
                    ("dx.op.unary.f32", 24, [x]) => {
                        let px = info(*x);
                        if px.nonneg_zero {
                            FloatNonNeg {
                                bound: px.bound.map(|e| (e * 0.5).ceil()),
                                nonneg_zero: true,
                                unit_interval: px.unit_interval,
                            }
                        } else {
                            FloatNonNeg::default()
                        }
                    }
                    // Frc: finite nonneg input -> [+0.0, 1.0); conservative on negative/-0.0.
                    ("dx.op.unary.f32", 22, [x]) => {
                        let px = info(*x);
                        if px.bound.is_some() {
                            FloatNonNeg {
                                bound: Some(0.0),
                                nonneg_zero: px.nonneg_zero,
                                unit_interval: px.nonneg_zero,
                            }
                        } else {
                            FloatNonNeg::default()
                        }
                    }
                    // Cos / Sin of finite input -> [-1.0, 1.0].
                    ("dx.op.unary.f32", 12 | 13, [x]) => {
                        let px = info(*x);
                        FloatNonNeg {
                            bound: px.bound.map(|_| 0.0),
                            nonneg_zero: false,
                            unit_interval: false,
                        }
                    }
                    // Round_ne / Round_ni / Round_pi / Round_z.
                    ("dx.op.unary.f32", 26..=29, [x]) => {
                        let px = info(*x);
                        FloatNonNeg {
                            bound: px.bound.map(|e| e.ceil().max(0.0)),
                            nonneg_zero: px.nonneg_zero,
                            unit_interval: px.unit_interval,
                        }
                    }
                    // FMax / FMin: strictly positive normal constant in FMax guarantees
                    // result >= k > 0.0 (even for -0.0, -Inf, or NaN); FMax(x, +0.0) is
                    // intentionally NOT treated as nonneg_zero (IEEE-754-2008 max(-0.0, +0.0)).
                    ("dx.op.binary.f32", 35 | 36, [a, b]) => {
                        let (pa, pb) = (info(*a), info(*b));
                        let mut bound = pa.bound.zip(pb.bound).map(|(ea, eb)| ea.max(eb));
                        let mut clamp_unit = false;
                        if bound.is_none() {
                            let other = if code == 35 { 36 } else { 35 };
                            let (inner, outer_k) =
                                if self.float_k(*b).is_some() { (*a, *b) } else { (*b, *a) };
                            if let Some(ko) = self.float_k(outer_k).filter(|k| k.is_finite())
                                && let V::Inst(j) = inner
                                && let Op::Call(ifn, iargs) = &self.insts[j as usize].op
                                && self.funcs[*ifn as usize].name == "dx.op.binary.f32"
                                && iargs.first().and_then(|&x| self.int_k(x)).map(|x| x.1)
                                    == Some(other)
                                && let Some(&inner_k) =
                                    iargs[1..].iter().find(|&&x| self.float_k(x).is_some())
                                && let Some(ki) = self.float_k(inner_k).filter(|k| k.is_finite())
                            {
                                let eo = Self::magnitude_ceiling(ko);
                                let ei = Self::magnitude_ceiling(ki);
                                bound = Some(eo.max(ei));
                                clamp_unit = self.is_pos_normal_f32_const(outer_k)
                                    && self.is_pos_normal_f32_const(inner_k)
                                    && ko <= 1.0
                                    && ki <= 1.0;
                            }
                        }
                        let nonneg_zero = if code == 35 {
                            (pa.nonneg_zero && pb.nonneg_zero)
                                || self.is_pos_normal_f32_const(*a)
                                || self.is_pos_normal_f32_const(*b)
                        } else {
                            pa.nonneg_zero && pb.nonneg_zero
                        };
                        let unit_interval = (pa.unit_interval && pb.unit_interval) || clamp_unit;
                        FloatNonNeg {
                            bound,
                            nonneg_zero,
                            unit_interval,
                        }
                    }
                    // FMad(a, b, c) = a * b + c.
                    ("dx.op.tertiary.f32", 46, [a, b, c]) => {
                        let (pa, pb, pc) = (info(*a), info(*b), info(*c));
                        let ab_nonneg = self.is_legacy_square(*a, *b) || (pa.nonneg_zero && pb.nonneg_zero);
                        FloatNonNeg {
                            bound: pa
                                .bound
                                .zip(pb.bound)
                                .zip(pc.bound)
                                .and_then(|((ea, eb), ec)| held((ea + eb).max(ec) + 1.0)),
                            nonneg_zero: ab_nonneg && pc.nonneg_zero,
                            unit_interval: false,
                        }
                    }
                    _ => FloatNonNeg::default(),
                }
            }
            _ => FloatNonNeg::default(),
        }
    }

    /// The caller matched the zero comparisons against the multiply operands.
    /// With a single comparison only the *other* operand must be finite:
    /// infinity or NaN on the tested side keeps the original product.
    fn legacy_product_is_exact(&self, a: V, b: V, single_guard: Option<V>) -> bool {
        if self.is_legacy_square(a, b) {
            return true;
        }
        if self.is_provably_finite_f32(a, 6)
            && self.is_provably_finite_f32(b, 6)
            && self.is_provably_nonneg_f32(a, 6)
            && self.is_provably_nonneg_f32(b, 6)
        {
            return true;
        }
        let pa = self.float_nonneg_info(a);
        if !pa.nonneg_zero {
            return false;
        }
        let pb = self.float_nonneg_info(b);
        pb.nonneg_zero
            && (pa.bound.is_some() || single_guard == Some(a) || self.is_pos_normal_f32_const(b))
            && (pb.bound.is_some() || single_guard == Some(b) || self.is_pos_normal_f32_const(a))
    }

    pub(super) fn int_bits(&self, ty: Ty) -> Option<u32> {
        match self.types[ty.0 as usize] {
            TypeDef::Int(bits) => Some(bits),
            _ => None,
        }
    }

    /// Whether `bits` is an IEEE 754 binary16 signaling NaN (`0x7c01..=0x7dff` or `0xfc01..=0xfdff`).
    pub(super) fn is_f16_snan(bits: u16) -> bool {
        (bits & 0x7e00) == 0x7c00 && (bits & 0x01ff) != 0
    }

    /// An integer constant's width and value (the bits of that width).
    pub(crate) fn int_k(&self, v: V) -> Option<(u32, u64)> {
        let V::Const(i) = v else { return None };
        let (ty, Const::Int(x)) = &self.consts[i as usize] else {
            return None;
        };
        let bits = self.int_bits(*ty)?;
        Some((bits, *x as u64 & mask(bits)))
    }

    /// The constant `x` of the integer type `ty`, kept sign-extended as
    /// [`Module::i32`] and [`Module::bool`] keep theirs.
    fn k(&mut self, ty: Ty, bits: u32, x: u64) -> V {
        self.int_const(ty, signed(bits, x & mask(bits)))
    }

    /// The value instruction `i` is known to have without it, if any: a
    /// constant or an earlier value. May instead give `i` simpler operands
    /// (`changed` says so).
    fn simplify(&mut self, i: u32, changed: &mut bool) -> Option<V> {
        // A half widening of an integer constant is that constant's f32 value.
        if let Op::Call(f, args) = &self.insts[i as usize].op
            && self.funcs[*f as usize].name == "dx.op.legacyF16ToF32"
            && args.len() == 2
            && let Some((_, k)) = self.int_k(args[1])
        {
            let bits = f16_to_f32_bits(k as u32);
            return Some(self.f32(bits));
        }
        let ty = self.insts[i as usize].ty;
        match self.insts[i as usize].op {
            Op::Bin(op, a, b) => {
                // Floats: `x + 0.0`, `x * 1.0` and the like are not `x` for
                // every `x` (a negative zero, a signalling NaN).
                let bits = self.int_bits(ty)?;
                let (ka, kb) = (self.int_k(a).map(|k| k.1), self.int_k(b).map(|k| k.1));
                let all = mask(bits);
                if let (Some(x), Some(y)) = (ka, kb) {
                    // A shift by the width or more and a division by zero
                    // have no defined result: left as they are.
                    let amount = u32::try_from(y).ok().filter(|&y| y < bits);
                    let r = match op {
                        Bin::Add => x.wrapping_add(y),
                        Bin::Sub => x.wrapping_sub(y),
                        Bin::Mul => x.wrapping_mul(y),
                        Bin::And => x & y,
                        Bin::Or => x | y,
                        Bin::Xor => x ^ y,
                        Bin::Shl => x << amount?,
                        Bin::LShr => x >> amount?,
                        Bin::AShr => (signed(bits, x) >> amount?) as u64,
                        Bin::UDiv if y != 0 => x / y,
                        Bin::URem if y != 0 => x % y,
                        _ => return None,
                    };
                    return Some(self.k(ty, bits, r));
                }
                match (op, ka, kb) {
                    (
                        Bin::Add | Bin::Sub | Bin::Or | Bin::Xor | Bin::Shl | Bin::LShr | Bin::AShr,
                        _,
                        Some(0),
                    ) => Some(a),
                    (Bin::Add | Bin::Or | Bin::Xor, Some(0), _) => Some(b),
                    (Bin::Mul | Bin::UDiv, _, Some(1)) => Some(a),
                    (Bin::Mul, Some(1), _) => Some(b),
                    (Bin::Mul | Bin::And, _, Some(0)) => Some(b),
                    (Bin::Mul | Bin::And, Some(0), _) => Some(a),
                    (Bin::And, _, Some(m)) if m == all => Some(a),
                    (Bin::And, Some(m), _) if m == all => Some(b),
                    (Bin::Or, _, Some(m)) if m == all => Some(b),
                    (Bin::Or, Some(m), _) if m == all => Some(a),
                    (Bin::And | Bin::Or, _, _) if a == b => Some(a),
                    _ => None,
                }
            }
            Op::Cmp(p, a, b) if p <= pred::TRUE => {
                // Two float constants compare one way (`v_mul_legacy` asks
                // whether its constant factor is zero).
                let (V::Const(x), V::Const(y)) = (a, b) else {
                    return None;
                };
                let Some((x, y)) = (match (&self.consts[x as usize].1, &self.consts[y as usize].1) {
                    (Const::Float(x), Const::Float(y)) => Some((f32::from_bits(*x), f32::from_bits(*y))),
                    (Const::Half(x), Const::Half(y)) => Some((f16_to_f32(*x), f16_to_f32(*y))),
                    _ => None,
                }) else {
                    return None;
                };
                let unordered = x.is_nan() || y.is_nan();
                // Bits 0-2 of a predicate: equal, greater, less; bit 3:
                // or unordered.
                let holds = if unordered {
                    p & 8 != 0
                } else {
                    (p & 1 != 0 && x == y) || (p & 2 != 0 && x > y) || (p & 4 != 0 && x < y)
                };
                Some(self.bool(holds))
            }
            Op::Cmp(p, a, b) => {
                if !(pred::EQ..=pred::SLE).contains(&p) {
                    return None;
                }
                let holds = |x: u64, y: u64, bits: u32| {
                    let (sx, sy) = (signed(bits, x), signed(bits, y));
                    match p {
                        pred::EQ => x == y,
                        pred::NE => x != y,
                        pred::IUGT => x > y,
                        pred::IUGE => x >= y,
                        pred::IULT => x < y,
                        pred::IULE => x <= y,
                        pred::SGT => sx > sy,
                        pred::SGE => sx >= sy,
                        pred::SLT => sx < sy,
                        _ => sx <= sy,
                    }
                };
                if let (Some((bits, x)), Some((_, y))) = (self.int_k(a), self.int_k(b)) {
                    return Some(self.bool(holds(x, y, bits)));
                }
                if a == b {
                    return Some(self.bool(holds(0, 0, 32)));
                }
                // A bit widened and tested again is the bit.
                if p == pred::NE
                    && self.int_k(b).is_some_and(|k| k.1 == 0)
                    && let V::Inst(z) = a
                    && let Op::Cast(Cast::ZExt, x) = self.insts[z as usize].op
                    && self.type_of(x) == ty
                {
                    return Some(x);
                }
                None
            }
            Op::Select(mut c, mut t, mut f) => {
                if let Some((_, c)) = self.int_k(c) {
                    return Some(if c != 0 { t } else { f });
                }
                // Under the same condition an inner select is one of its
                // operands (two guarded writes of one register in a row).
                let mut inner = false;
                while let V::Inst(x) = t
                    && let Op::Select(c2, t2, _) = self.insts[x as usize].op
                    && c2 == c
                {
                    (t, inner) = (t2, true);
                }
                while let V::Inst(x) = f
                    && let Op::Select(c2, _, f2) = self.insts[x as usize].op
                    && c2 == c
                {
                    (f, inner) = (f2, true);
                }
                if t == f {
                    return Some(t);
                }
                if self.int_bits(ty) == Some(1)
                    && self.int_k(t).is_some_and(|k| k.1 == 1)
                    && self.int_k(f).is_some_and(|k| k.1 == 0)
                {
                    return Some(c);
                }
                if self.types[ty.0 as usize] == TypeDef::Float
                    && self.float_k(t).is_some_and(|k| k.to_bits() == 0)
                    && let V::Inst(m_id) = f
                    && self.insts[m_id as usize].ty == ty
                    && let Op::Bin(Bin::Mul, ma, mb) = self.insts[m_id as usize].op
                {
                    let eq_zero_operand = |m: &Self, v: V| -> Option<V> {
                        let V::Inst(ci) = v else { return None };
                        let Op::Cmp(pred::OEQ, x, y) = m.insts[ci as usize].op else {
                            return None;
                        };
                        if m.float_k(y).is_some_and(|k| k == 0.0) {
                            Some(x)
                        } else if m.float_k(x).is_some_and(|k| k == 0.0) {
                            Some(y)
                        } else {
                            None
                        }
                    };
                    // Each rule below gives the select's own value, the sign of a zero
                    // product included: a finite or nonzero factor alone does not, as
                    // `-3 * 0` is -0 where the select gives +0.
                    if let Some(z_arg) = eq_zero_operand(self, c)
                        && (z_arg == ma || z_arg == mb)
                    {
                        // Half-finite legacy_mul: `select(fcmp oeq z_arg, 0.0, 0.0, fmul(ma, mb))`.
                        if self.is_provably_nonzero_finite_f32(z_arg) {
                            return Some(f);
                        }
                        if self.legacy_product_is_exact(ma, mb, Some(z_arg)) {
                            return Some(f);
                        }
                    } else if let V::Inst(oi) = c
                        && let Op::Bin(Bin::Or, c1, c2) = self.insts[oi as usize].op
                        && let (Some(z1), Some(z2)) =
                            (eq_zero_operand(self, c1), eq_zero_operand(self, c2))
                        && ((z1 == ma && z2 == mb) || (z1 == mb && z2 == ma))
                    {
                        // Full legacy_mul: `select(or(fcmp oeq a, 0.0, fcmp oeq b, 0.0), 0.0, fmul(a, b))`.
                        let nz_a = self.is_provably_nonzero_finite_f32(ma);
                        let nz_b = self.is_provably_nonzero_finite_f32(mb);
                        if nz_a && nz_b {
                            return Some(f);
                        }
                        // A proven nonzero factor already removes its comparison.
                        let single = if nz_a { Some(mb) } else if nz_b { Some(ma) } else { None };
                        if self.legacy_product_is_exact(ma, mb, single) {
                            return Some(f);
                        }
                        let (c_ma, c_mb) = if z1 == ma { (c1, c2) } else { (c2, c1) };
                        if nz_a {
                            c = c_mb;
                            inner = true;
                        } else if nz_b {
                            c = c_ma;
                            inner = true;
                        }
                    }
                }
                if inner {
                    self.insts[i as usize].op = Op::Select(c, t, f);
                    *changed = true;
                }
                None
            }
            Op::Cast(op, x) => {
                let from = self.type_of(x);
                let through = match x {
                    V::Inst(y) => match self.insts[y as usize].op {
                        Op::Cast(op2, z) => Some((op2, z)),
                        _ => None,
                    },
                    _ => None,
                };
                match op {
                    Cast::Bitcast => {
                        if from == ty {
                            return Some(x);
                        }
                        // There and back: the bits are the same.
                        if let Some((Cast::Bitcast, z)) = through
                            && self.type_of(z) == ty
                        {
                            return Some(z);
                        }
                        let V::Const(c) = x else { return None };
                        let to_float = matches!(self.types[ty.0 as usize], TypeDef::Float);
                        let to_half = matches!(self.types[ty.0 as usize], TypeDef::Half);
                        match self.consts[c as usize].1 {
                            Const::Int(bits) if to_float && self.int_bits(from) == Some(32) => {
                                Some(self.f32(bits as u32))
                            }
                            Const::Int(bits) if to_half && self.int_bits(from) == Some(16) => {
                                let b16 = bits as u16;
                                if Self::is_f16_snan(b16) {
                                    return None;
                                }
                                Some(self.f16(b16))
                            }
                            Const::Float(bits) if self.int_bits(ty) == Some(32) => {
                                Some(self.int_const(ty, i64::from(bits as i32)))
                            }
                            Const::Half(bits) if self.int_bits(ty) == Some(16) => Some(self.i16(bits)),
                            _ => None,
                        }
                    }
                    Cast::ZExt | Cast::SExt | Cast::Trunc => {
                        let to = self.int_bits(ty)?;
                        if let Some((bits, k)) = self.int_k(x) {
                            let k = if op == Cast::SExt {
                                signed(bits, k) as u64
                            } else {
                                k
                            };
                            return Some(self.k(ty, to, k));
                        }
                        // Widened and narrowed again.
                        if op == Cast::Trunc
                            && let Some((Cast::ZExt | Cast::SExt, z)) = through
                            && self.type_of(z) == ty
                        {
                            return Some(z);
                        }
                        None
                    }
                    Cast::FpTrunc if self.types[ty.0 as usize] == TypeDef::Half => {
                        let f = self.float_k(x)?;
                        let bits = crate::emit::lower::f16_bits_rne_model(f.to_bits(), false) as u16;
                        Some(self.f16(bits))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// What kind of instruction `i` is for merging.
    fn class(&self, effects: &[Effect], i: u32) -> Effect {
        match &self.insts[i as usize].op {
            Op::Bin(..)
            | Op::Cast(..)
            | Op::Cmp(..)
            | Op::Select(..)
            | Op::Extract(..)
            | Op::Gep(..) => Effect::Pure,
            Op::Load(p) => {
                // A constant table reads the same whatever is stored.
                let base = match *p {
                    V::Inst(g) => match &self.insts[g as usize].op {
                        Op::Gep(_, base, _) => *base,
                        _ => *p,
                    },
                    _ => *p,
                };
                match base {
                    V::Global(g) if self.globals[g as usize].init.is_some() => Effect::Pure,
                    _ => Effect::Reads,
                }
            }
            Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => Effect::Writes,
            Op::Phi(_) => Effect::Lanes,
            Op::Call(f, _) => effects[*f as usize],
        }
    }

    /// Whether the program holds a store to a buffer or an atomic (texture
    /// stores change no buffer).
    fn stores_to_buffers(&self) -> bool {
        let is_store: Vec<bool> = self
            .funcs
            .iter()
            .map(|f| {
                let name = f.name.strip_prefix("dx.op.").unwrap_or(&f.name);
                name.starts_with("bufferStore")
                    || name.starts_with("rawBufferStore")
                    || name.starts_with("atomic")
            })
            .collect();
        if !is_store.iter().any(|&s| s) {
            return false;
        }
        self.blocks.iter().flat_map(|blk| &blk.body).any(|&i| {
            matches!(self.insts[i as usize].op, Op::Call(f, _) if is_store[f as usize])
        })
    }

    fn fixed_funcs(&self) -> FixedFuncs {
        let mut buf_load = Vec::with_capacity(self.funcs.len());
        let mut annotate = None;
        let mut binding = None;
        for (idx, f) in self.funcs.iter().enumerate() {
            let name = f.name.as_str();
            let short = name.strip_prefix("dx.op.").unwrap_or(name);
            buf_load.push(short.starts_with("rawBufferLoad") || short.starts_with("bufferLoad"));
            if name == "dx.op.annotateHandle" {
                annotate = Some(idx as u32);
            } else if name == "dx.op.createHandleFromBinding" {
                binding = Some(idx as u32);
            }
        }
        FixedFuncs { buf_load, annotate, binding }
    }

    /// [`FIXED`]: whether `i` reads a buffer the program cannot change:
    /// any buffer read where the program stores to none (`every`), else a
    /// read of one of the host's own tables, which no view of the title's
    /// lies in.
    fn fixed_read(&self, i: u32, every: bool, ff: &FixedFuncs) -> bool {
        let call = |v: V, expected_fn: Option<u32>| -> Option<&[V]> {
            let target = expected_fn?;
            let V::Inst(a) = v else { return None };
            let Op::Call(f, args) = &self.insts[a as usize].op else {
                return None;
            };
            (*f == target).then_some(&args[..])
        };
        let Op::Call(f, args) = &self.insts[i as usize].op else {
            return false;
        };
        if !ff.buf_load[*f as usize] {
            return false;
        }
        if every {
            return true;
        }
        // The handle's binding: (first, last, space, class), class 0 an SRV.
        let binding = || -> Option<bool> {
            let annotated = call(*args.get(1)?, ff.annotate)?;
            let made = call(*annotated.get(1)?, ff.binding)?;
            let V::Const(bind) = *made.get(1)? else {
                return None;
            };
            let Const::Aggregate(fields) = &self.consts[bind as usize].1 else {
                return None;
            };
            let field = |n: usize| match self.consts[*fields.get(n)? as usize].1 {
                Const::Int(x) => Some(x as u64 & 0xffff_ffff),
                _ => None,
            };
            let tables = [SLOT_TABLES, SLOT_SHIFTS, SLOT_STRIDES].map(u64::from);
            Some(tables.contains(&field(0)?) && field(2)? == u64::from(ROOT_CBV_SPACE) && field(3)? == 0)
        };
        binding().unwrap_or(false)
    }

    /// [`FOLD`], [`REUSE`], [`FACTS`], [`LOADS`] and [`FIXED`]: one walk over the
    /// dominator tree. Returns whether anything changed.
    fn merge(&mut self, passes: u32, effects: &[Effect]) -> bool {
        if self.blocks.is_empty() {
            return false;
        }
        let tree = self.dominator_tree();
        let fixed = (passes & FIXED != 0).then(|| (!self.stores_to_buffers(), self.fixed_funcs()));
        let mut repl: Vec<Option<V>> = vec![None; self.insts.len()];
        let mut changed = false;
        // Joins of one value: until none is left (one gone can leave
        // another with one value).
        if passes & FOLD != 0 {
            let mut again = true;
            while again {
                again = false;
                for &b in &tree.order {
                    for &p in &self.blocks[b].phis {
                        if repl[p as usize].is_some() {
                            continue;
                        }
                        let Op::Phi(incoming) = &self.insts[p as usize].op else {
                            continue;
                        };
                        let mut one = None;
                        let mut same = true;
                        for &(v, _) in incoming {
                            let v = resolve(&repl, v);
                            if v == V::Inst(p) {
                                continue;
                            }
                            match one {
                                None => one = Some(v),
                                Some(o) if o == v => {}
                                Some(_) => same = false,
                            }
                        }
                        if let (true, Some(v)) = (same, one) {
                            repl[p as usize] = Some(v);
                            again = true;
                            changed = true;
                        }
                    }
                }
            }
        }
        // The values every path to the block being walked has computed
        // (those of the blocks above it in the tree, and its own so far).
        let mut known = InstSet::default();
        let mut known_undo: Vec<(u64, u32)> = Vec::new();
        // The reads of the block being walked since its last store.
        let mut read = InstSet::default();
        let mut facts = Facts::new(self.insts.len());
        let mut joins: FxHashMap<Vec<(usize, V)>, V> = FxHashMap::default();
        let (yes, no) = (self.bool(true), self.bool(false));
        enum Step {
            Enter(usize),
            Leave(usize, usize, usize),
        }
        let mut steps = vec![Step::Enter(0)];
        while let Some(step) = steps.pop() {
            let b = match step {
                Step::Enter(b) => b,
                Step::Leave(known_mark, bits_mark, cmp_mark) => {
                    for (hash, idx) in known_undo.drain(known_mark..) {
                        known.remove(hash, idx);
                    }
                    for idx in facts.bits_undo.drain(bits_mark..) {
                        facts.bits[idx as usize] = 0;
                    }
                    for k in facts.compares_undo.drain(cmp_mark..) {
                        facts.compares.remove(&k);
                    }
                    continue;
                }
            };
            let known_mark = known_undo.len();
            let bits_mark = facts.bits_undo.len();
            let cmp_mark = facts.compares_undo.len();
            // Reached from one block alone, by one side of its branch: the
            // condition is that side's, here and in every block below.
            if passes & FACTS != 0
                && let [p] = tree.preds[b][..]
                && let Some(Term::CondBr(c, t, f)) = self.blocks[p].term
                && t != f
            {
                self.learn(resolve(&repl, c), b == t, &mut facts, 8);
            }
            let has_bits = !facts.bits_undo.is_empty();
            let known_bit = |facts_bits: &[u8], v: V| match v {
                V::Inst(idx) => match facts_bits[idx as usize] {
                    2 => yes,
                    1 => no,
                    _ => v,
                },
                _ => v,
            };
            read.clear();
            // Two joins of the same values from the same blocks are one.
            if passes & REUSE != 0 && self.blocks[b].phis.len() > 1 {
                joins.clear();
                for &p in &self.blocks[b].phis {
                    if repl[p as usize].is_some() {
                        continue;
                    }
                    let ty = self.insts[p as usize].ty;
                    let Op::Phi(incoming) = &self.insts[p as usize].op else {
                        continue;
                    };
                    let mut key: Vec<(usize, V)> = Vec::with_capacity(incoming.len() + 1);
                    for &(v, from) in incoming {
                        key.push((from, resolve(&repl, v)));
                    }
                    key.sort_unstable();
                    // The type too: an undefined value of one type is not
                    // that of another.
                    key.push((ty.0 as usize, V::Global(u32::MAX)));
                    match joins.get(&key) {
                        Some(&first) => {
                            repl[p as usize] = Some(first);
                            changed = true;
                        }
                        None => {
                            joins.insert(key, V::Inst(p));
                        }
                    }
                }
            }
            let body = std::mem::take(&mut self.blocks[b].body);
            let mut kept = Vec::with_capacity(body.len());
            for i in body {
                map_operands(&mut self.insts[i as usize].op, |v| {
                    let v = resolve(&repl, v);
                    if !has_bits {
                        return v;
                    }
                    let bit = known_bit(&facts.bits, v);
                    changed |= bit != v;
                    bit
                });
                if !facts.compares.is_empty()
                    && let Op::Cmp(p, x, y) = self.insts[i as usize].op
                    && let Some(&holds) = facts.compares.get(&(p, x, y))
                {
                    repl[i as usize] = Some(if holds { yes } else { no });
                    changed = true;
                    continue;
                }
                if passes & FOLD != 0
                    && let Some(v) = self.simplify(i, &mut changed)
                {
                    repl[i as usize] = Some(v);
                    changed = true;
                    continue;
                }
                let class = self.class(effects, i);
                let unchanging = match class {
                    Effect::Pure => passes & REUSE != 0,
                    Effect::Reads => fixed
                        .as_ref()
                        .is_some_and(|(every, ff)| self.fixed_read(i, *every, ff)),
                    _ => false,
                };
                if unchanging {
                    match known.get_or_insert(&self.insts, &self.types, i) {
                        Lookup::Hit(first) => {
                            repl[i as usize] = Some(first);
                            changed = true;
                            continue;
                        }
                        Lookup::Inserted(hash) => known_undo.push((hash, i)),
                        Lookup::Unkeyable => {}
                    }
                }
                // Reads of memory, and wave operations (the same lanes run
                // the whole block): the block's own earlier one.
                if passes & LOADS != 0
                    && matches!(class, Effect::Reads | Effect::Lanes)
                    && let Lookup::Hit(first) = read.get_or_insert(&self.insts, &self.types, i)
                {
                    repl[i as usize] = Some(first);
                    changed = true;
                    continue;
                }
                if class == Effect::Writes {
                    read.clear();
                }
                kept.push(i);
            }
            self.blocks[b].body = kept;
            if let Some(Term::CondBr(c, t, f)) = self.blocks[b].term {
                let c = resolve(&repl, c);
                let c = if has_bits { known_bit(&facts.bits, c) } else { c };
                self.blocks[b].term = Some(Term::CondBr(c, t, f));
            }
            steps.push(Step::Leave(known_mark, bits_mark, cmp_mark));
            for &c in tree.children[b].iter().rev() {
                steps.push(Step::Enter(c));
            }
        }
        if !changed {
            return false;
        }
        // Everything that read a replaced value reads its replacement
        // (joins read values from blocks walked after them).
        for blk in &mut self.blocks {
            blk.phis.retain(|&p| repl[p as usize].is_none());
            if let Some(Term::CondBr(c, t, f)) = blk.term {
                blk.term = Some(Term::CondBr(resolve(&repl, c), t, f));
            }
        }
        let (blocks, insts) = (&self.blocks, &mut self.insts);
        for blk in blocks {
            for &i in blk.phis.iter().chain(&blk.body) {
                map_operands(&mut insts[i as usize].op, |v| resolve(&repl, v));
            }
        }
        true
    }

    /// [`FOLD`]: a branch on a constant goes one way. The side not taken
    /// loses the branching block's values at its joins, and so do the joins
    /// of blocks that nothing reaches any more. Returns whether a branch
    /// changed.
    fn prune(&mut self) -> bool {
        let mut changed = false;
        for b in 0..self.blocks.len() {
            let Some(Term::CondBr(c, t, f)) = self.blocks[b].term else {
                continue;
            };
            // Both sides one block: two edges into it, left as they are.
            if t == f {
                continue;
            }
            let Some((_, k)) = self.int_k(c) else {
                continue;
            };
            let (taken, not) = if k != 0 { (t, f) } else { (f, t) };
            self.blocks[b].term = Some(Term::Br(taken));
            changed = true;
            for n in 0..self.blocks[not].phis.len() {
                let p = self.blocks[not].phis[n];
                if let Op::Phi(incoming) = &mut self.insts[p as usize].op {
                    incoming.retain(|&(_, from)| from != b);
                }
            }
        }
        if !changed {
            return false;
        }
        let reached = self.reached();
        let (blocks, insts) = (&self.blocks, &mut self.insts);
        for (_, blk) in blocks.iter().enumerate().filter(|(b, _)| reached[*b]) {
            for &p in &blk.phis {
                if let Op::Phi(incoming) = &mut insts[p as usize].op {
                    incoming.retain(|&(_, from)| reached[from]);
                }
            }
        }
        true
    }

    /// Simplifies the CFG in place by folding identical-target conditional
    /// branches (`CondBr(_, t, t)` -> `Br(t)`), threading empty phi-free
    /// trampolines into phi-free targets, and coalescing single-predecessor
    /// unconditional chains (`a: Br(b)` into `a`).
    fn simplify_cfg(&mut self, reached: Option<Vec<bool>>) -> bool {
        let n = self.blocks.len();
        if n <= 1 {
            return false;
        }
        let mut reached = reached.unwrap_or_else(|| self.reached());
        let mut pred_count = vec![0usize; n];
        for b in 0..n {
            if !reached[b] {
                continue;
            }
            for &s in successors(self.blocks[b].term).iter() {
                pred_count[s] += 1;
            }
        }
        let resolve_opt = |repl: &[Option<V>], v: V| -> V {
            if repl.is_empty() { v } else { resolve(repl, v) }
        };
        let mut repl: Vec<Option<V>> = Vec::new();
        let mut phi_marks = vec![0u32; self.insts.len()];
        let mut phi_gen = 0u32;
        let mut any_changed = false;
        let mut any_phi_replaced = false;

        loop {
            let mut round = false;

            // 1. Fold `CondBr(_, t, t)` -> `Br(t)` when every phi in `t`
            // agrees on a single incoming value for `b`.
            for b in 0..n {
                if !reached[b] {
                    continue;
                }
                let Some(Term::CondBr(_, t, f)) = self.blocks[b].term else {
                    continue;
                };
                if t != f {
                    continue;
                }
                let mut can_fold = true;
                for &p in &self.blocks[t].phis {
                    let Op::Phi(incoming) = &self.insts[p as usize].op else {
                        can_fold = false;
                        break;
                    };
                    let mut vals = incoming
                        .iter()
                        .filter(|&&(_, from)| from == b)
                        .map(|&(v, _)| resolve_opt(&repl, v));
                    if let Some(first) = vals.next()
                        && !vals.all(|v| v == first)
                    {
                        can_fold = false;
                        break;
                    }
                }
                if !can_fold {
                    continue;
                }
                for &p in &self.blocks[t].phis {
                    if let Op::Phi(incoming) = &mut self.insts[p as usize].op {
                        let mut kept_one = false;
                        incoming.retain(|&(_, from)| {
                            if from == b {
                                if kept_one {
                                    return false;
                                }
                                kept_one = true;
                            }
                            true
                        });
                    }
                }
                self.blocks[b].term = Some(Term::Br(t));
                pred_count[t] -= 1;
                round = true;
                any_changed = true;
            }

            // 2. Coalesce single-predecessor unconditional fallthrough `a -> b`.
            for a in 0..n {
                if !reached[a] {
                    continue;
                }
                while let Some(Term::Br(b)) = self.blocks[a].term {
                    if b == 0 || b == a || pred_count[b] != 1 {
                        break;
                    }
                    let mut phi_vals: Vec<(u32, V)> = Vec::new();
                    let mut ok = true;
                    if !self.blocks[b].phis.is_empty() {
                        phi_gen += 1;
                        for &pid in &self.blocks[b].phis {
                            phi_marks[pid as usize] = phi_gen;
                        }
                    }
                    for &p in &self.blocks[b].phis {
                        let Op::Phi(incoming) = &self.insts[p as usize].op else {
                            ok = false;
                            break;
                        };
                        let mut from_a = incoming
                            .iter()
                            .filter(|&&(_, from)| from == a)
                            .map(|&(v, _)| resolve_opt(&repl, v));
                        let Some(first) = from_a.next() else {
                            ok = false;
                            break;
                        };
                        if !from_a.all(|v| v == first) {
                            ok = false;
                            break;
                        }
                        if let V::Inst(id) = first {
                            if phi_marks[id as usize] == phi_gen {
                                ok = false;
                                break;
                            }
                            #[cfg(debug_assertions)]
                            debug_assert!(
                                !self.blocks[b].body.contains(&id),
                                "coalesced block {b} phi references instruction {id} in its own body"
                            );
                        }
                        phi_vals.push((p, first));
                    }
                    if !ok {
                        break;
                    }
                    if !phi_vals.is_empty() && repl.is_empty() {
                        repl.resize(self.insts.len(), None);
                    }
                    for (p, v) in phi_vals {
                        repl[p as usize] = Some(v);
                        any_phi_replaced = true;
                    }
                    let b_body = std::mem::take(&mut self.blocks[b].body);
                    let b_term = self.blocks[b].term.take();
                    self.blocks[b].phis.clear();
                    self.blocks[a].body.extend(b_body);
                    self.blocks[a].term = b_term;
                    reached[b] = false;
                    pred_count[b] = 0;

                    let succs = successors(b_term);
                    for (idx, &s) in succs.iter().enumerate() {
                        if succs[..idx].contains(&s) {
                            continue;
                        }
                        for &q in &self.blocks[s].phis {
                            if let Op::Phi(incoming) = &mut self.insts[q as usize].op {
                                for (_, from) in incoming.iter_mut() {
                                    if *from == b {
                                        *from = a;
                                    }
                                }
                            }
                        }
                    }
                    round = true;
                    any_changed = true;
                }
            }

            // 3. Thread jumps through empty phi-free trampolines (`e: Br(t)` with
            //    phi-free `t != 0`): `CondBr` threading preserves critical-edge
            //    splitters (dedicated exits and preheaders), while `Br` threading
            //    may point multiple predecessors at a phi-free target (repaired by
            //    `single_latches()` before `write()`):
            //    - Fold dead diamonds (`CondBr(_, a, b)` where both arms reach the
            //      same phi-free target `t`) -> `Br(t)`.
            //    - Thread `Br(dst)` -> `Br(t)`.
            //    - Thread a `CondBr` arm only when it holds the unique entry chain
            //      to a single-predecessor `t`.
            let mut thread_next = vec![None; n];
            for e in 1..n {
                if reached[e]
                    && self.blocks[e].phis.is_empty()
                    && self.blocks[e].body.is_empty()
                    && let Some(Term::Br(t)) = self.blocks[e].term
                    && t != 0
                    && t != e
                    && self.blocks[t].phis.is_empty()
                {
                    thread_next[e] = Some(t);
                }
            }
            let mut state = vec![0u8; n];
            state[0] = 2;
            let mut dest: Vec<usize> = (0..n).collect();
            let mut stack: Vec<usize> = Vec::new();
            for start in 1..n {
                if state[start] != 0 || thread_next[start].is_none() {
                    state[start] = 2;
                    continue;
                }
                stack.clear();
                let mut cur = start;
                let final_dest = loop {
                    if state[cur] == 2 {
                        break dest[cur];
                    }
                    if state[cur] == 1 {
                        let cyc_start =
                            stack.iter().position(|&b| b == cur).expect("cycle node on stack");
                        let rep = stack[cyc_start..]
                            .iter()
                            .copied()
                            .min_by_key(|&b| (pred_count[b] <= 1, b))
                            .expect("non-empty cycle");
                        if let Some(old_next) = thread_next[rep].take() {
                            self.blocks[rep].term = Some(Term::Br(rep));
                            pred_count[old_next] -= 1;
                            pred_count[rep] += 1;
                            round = true;
                            any_changed = true;
                        }
                        break rep;
                    }
                    if let Some(nxt) = thread_next[cur] {
                        state[cur] = 1;
                        stack.push(cur);
                        cur = nxt;
                    } else {
                        state[cur] = 2;
                        dest[cur] = cur;
                        break cur;
                    }
                };
                for b in stack.drain(..) {
                    state[b] = 2;
                    dest[b] = final_dest;
                }
            }

            let can_single_thread = |arm: usize, target: usize, pred_count: &[usize]| -> bool {
                if arm == target || !reached[target] || pred_count[target] != 1 {
                    return false;
                }
                let mut cur = arm;
                let mut steps = 0usize;
                while cur != target {
                    if pred_count[cur] != 1 || steps >= n {
                        return false;
                    }
                    let Some(nxt) = thread_next[cur] else {
                        return false;
                    };
                    cur = nxt;
                    steps += 1;
                }
                true
            };

            // Phase 3A: rewrite non-trampoline predecessors first so trampolines keep
            // stable terminators until Phase 3B reaps dead ones.
            for p in 0..n {
                if !reached[p] || thread_next[p].is_some() {
                    continue;
                }
                match self.blocks[p].term {
                    Some(Term::Br(dst)) => {
                        let ta = dest[dst];
                        if ta != dst {
                            self.blocks[p].term = Some(Term::Br(ta));
                            pred_count[dst] -= 1;
                            pred_count[ta] += 1;
                            round = true;
                            any_changed = true;
                        }
                    }
                    Some(Term::CondBr(c, a, b)) => {
                        let (ta, tb) = (dest[a], dest[b]);
                        if ta == tb && self.blocks[ta].phis.is_empty() {
                            self.blocks[p].term = Some(Term::Br(ta));
                            pred_count[a] -= 1;
                            pred_count[b] -= 1;
                            pred_count[ta] += 1;
                            round = true;
                            any_changed = true;
                        } else if ta != tb {
                            let mut na = a;
                            let mut nb = b;
                            let mut term_changed = false;
                            if a != ta && can_single_thread(a, ta, &pred_count) {
                                na = ta;
                                pred_count[a] -= 1;
                                pred_count[ta] += 1;
                                term_changed = true;
                            }
                            if b != tb && can_single_thread(b, tb, &pred_count) {
                                nb = tb;
                                pred_count[b] -= 1;
                                pred_count[tb] += 1;
                                term_changed = true;
                            }
                            if term_changed {
                                self.blocks[p].term = Some(Term::CondBr(c, na, nb));
                                round = true;
                                any_changed = true;
                            }
                        }
                    }
                    _ => {}
                }
            }

            let reap_dead_trampolines = |blocks: &mut [super::Block],
                                         reached: &mut [bool],
                                         pred_count: &mut [usize],
                                         thread_next: &[Option<usize>],
                                         round: &mut bool,
                                         any_changed: &mut bool| {
                let mut dead_q = Vec::new();
                for e in 1..n {
                    if reached[e] && pred_count[e] == 0 && thread_next[e].is_some() {
                        dead_q.push(e);
                    }
                }
                let mut qi = 0;
                while qi < dead_q.len() {
                    let e = dead_q[qi];
                    qi += 1;
                    if !reached[e] {
                        continue;
                    }
                    if let Some(Term::Br(nxt)) = blocks[e].term {
                        reached[e] = false;
                        blocks[e].term = None;
                        pred_count[nxt] -= 1;
                        if reached[nxt] && pred_count[nxt] == 0 && thread_next[nxt].is_some() {
                            dead_q.push(nxt);
                        }
                        *round = true;
                        *any_changed = true;
                    }
                }
            };

            // Phase 3B: reap dead trampolines using live terminators.
            reap_dead_trampolines(
                &mut self.blocks,
                &mut reached,
                &mut pred_count,
                &thread_next,
                &mut round,
                &mut any_changed,
            );

            // Phase 3C: shorten any surviving trampoline chains (critical-edge splitters).
            for e in 1..n {
                if !reached[e] || thread_next[e].is_none() {
                    continue;
                }
                if let Some(Term::Br(dst)) = self.blocks[e].term {
                    let ta = dest[dst];
                    if ta != dst {
                        self.blocks[e].term = Some(Term::Br(ta));
                        pred_count[dst] -= 1;
                        pred_count[ta] += 1;
                        round = true;
                        any_changed = true;
                    }
                }
            }

            // Phase 3D: reap interior trampolines orphaned by Phase 3C.
            reap_dead_trampolines(
                &mut self.blocks,
                &mut reached,
                &mut pred_count,
                &thread_next,
                &mut round,
                &mut any_changed,
            );

            if !round {
                break;
            }
        }

        if any_phi_replaced {
            for b in 0..n {
                if !reached[b] {
                    continue;
                }
                if let Some(Term::CondBr(c, t, f)) = self.blocks[b].term {
                    self.blocks[b].term = Some(Term::CondBr(resolve(&repl, c), t, f));
                }
            }
            let (blocks, insts) = (&self.blocks, &mut self.insts);
            for (b, blk) in blocks.iter().enumerate() {
                if !reached[b] {
                    continue;
                }
                for &i in blk.phis.iter().chain(&blk.body) {
                    map_operands(&mut insts[i as usize].op, |v| resolve(&repl, v));
                }
            }
        }

        any_changed
    }

    /// Whether instruction `i` must stay whatever reads it.
    fn has_effect(&self, effects: &[Effect], i: u32) -> bool {
        match &self.insts[i as usize].op {
            Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => true,
            Op::Call(f, _) => effects[*f as usize] == Effect::Writes,
            _ => false,
        }
    }

    /// Keeps the instructions with an effect, the branch conditions, and what
    /// they read, transitively; empties unreachable blocks and returns
    /// reachability (leaving function/table cleanup to [`Self::optimise`]).
    fn drop_dead_insts(&mut self, effects: &[Effect]) -> Vec<bool> {
        let reached = self.reached();
        let mut live = vec![false; self.insts.len()];
        let mut work: Vec<u32> = Vec::new();
        let mark = |live: &mut [bool], work: &mut Vec<u32>, v: V| {
            if let V::Inst(i) = v
                && !live[i as usize]
            {
                live[i as usize] = true;
                work.push(i);
            }
        };
        for (b, blk) in self.blocks.iter().enumerate() {
            if !reached[b] {
                continue;
            }
            for &i in &blk.body {
                if self.has_effect(effects, i) {
                    mark(&mut live, &mut work, V::Inst(i));
                }
            }
            if let Some(Term::CondBr(c, ..)) = blk.term {
                mark(&mut live, &mut work, c);
            }
        }
        while let Some(i) = work.pop() {
            for_each_operand(&self.insts[i as usize].op, |v| {
                mark(&mut live, &mut work, v)
            });
        }
        for (b, blk) in self.blocks.iter_mut().enumerate() {
            if reached[b] {
                blk.body.retain(|&i| live[i as usize]);
                blk.phis.retain(|&i| live[i as usize]);
            } else {
                blk.body.clear();
                blk.phis.clear();
            }
        }
        reached
    }

    /// See [`Usage`]: over the blocks reached from the entry.
    pub(crate) fn usage(&self) -> Usage {
        let mut u = Usage::default();
        let reached = self.reached();
        let wide = |ty: Ty| self.types[ty.0 as usize] == TypeDef::Int(64);
        let mut call_kind = Vec::with_capacity(self.funcs.len());
        let mut annotate_id = None;
        for (idx, f) in self.funcs.iter().enumerate() {
            let full = f.name.as_str();
            if full == "dx.op.annotateHandle" {
                annotate_id = Some(idx as u32);
            }
            let name = full.strip_prefix("dx.op.").unwrap_or(full);
            let kind = if name.starts_with("wave") || name.starts_with("quad") {
                UsageCall::Wave
            } else if name == "createHandleFromHeap" {
                UsageCall::Heap
            } else if name.starts_with("atomic") && name.ends_with(".i64") {
                UsageCall::Atomic64
            } else if name.starts_with("textureLoad") || name.starts_with("bufferLoad") {
                UsageCall::TypedLoad
            } else {
                UsageCall::Other
            };
            call_kind.push(kind);
        }
        let native16 = |ty: Ty| matches!(self.types[ty.0 as usize], TypeDef::Half | TypeDef::Int(16));
        // The first field of a handle's annotation: its kind, with the UAV
        // bit; the second: the component type and count.
        let annotation = |h: V| -> Option<(i64, i64)> {
            let target = annotate_id?;
            let V::Inst(a) = h else { return None };
            let Op::Call(f, args) = &self.insts[a as usize].op else {
                return None;
            };
            if *f != target {
                return None;
            }
            let V::Const(props) = *args.get(2)? else {
                return None;
            };
            let Const::Aggregate(fields) = &self.consts[props as usize].1 else {
                return None;
            };
            match (
                &self.consts[fields[0] as usize].1,
                &self.consts[fields[1] as usize].1,
            ) {
                (Const::Int(kind), Const::Int(components)) => Some((*kind, *components)),
                _ => None,
            }
        };
        for (_, blk) in self.blocks.iter().enumerate().filter(|(b, _)| reached[*b]) {
            for &i in blk.phis.iter().chain(&blk.body) {
                let inst = &self.insts[i as usize];
                u.int64 |= wide(inst.ty);
                u.native_16bit |= native16(inst.ty);
                for_each_operand(&inst.op, |v| {
                    let ot = self.type_of(v);
                    u.int64 |= wide(ot);
                    u.native_16bit |= native16(ot);
                });
                let Op::Call(f, args) = &inst.op else {
                    continue;
                };
                match call_kind[*f as usize] {
                    UsageCall::Wave => u.wave_ops = true,
                    UsageCall::Heap => match args.get(2).and_then(|&s| self.int_k(s)) {
                        Some((_, 0)) => u.heap_views = true,
                        _ => u.heap_samplers = true,
                    },
                    UsageCall::Atomic64 => u.atomic64 = true,
                    UsageCall::TypedLoad => {
                        u.typed_uav_loads |= args.get(1).and_then(|&h| annotation(h)).is_none_or(
                            |(kind, components)| kind & 0x1000 != 0 && components >> 8 & 0xff > 1,
                        );
                    }
                    UsageCall::Other => {}
                }
            }
        }
        u
    }

    /// A constant table no remaining load reads leaves the module (the
    /// validator refuses an internal declaration nothing uses). Shared
    /// memory stays declared whether it is read or not.
    fn drop_unused_tables(&mut self) {
        let mut used: Vec<bool> = self.globals.iter().map(|g| g.init.is_none()).collect();
        if used.iter().all(|&u| u) {
            return;
        }
        for blk in &self.blocks {
            for &i in blk.phis.iter().chain(&blk.body) {
                for_each_operand(&self.insts[i as usize].op, |v| {
                    if let V::Global(g) = v {
                        used[g as usize] = true;
                    }
                });
            }
        }
        for md in &self.mds {
            if let MdDef::Value(_, V::Global(g)) = md {
                used[*g as usize] = true;
            }
        }
        if used.iter().all(|&u| u) {
            return;
        }
        let mut new = vec![u32::MAX; used.len()];
        for (next, (old, _)) in used.iter().enumerate().filter(|u| *u.1).enumerate() {
            new[old] = next as u32;
        }
        let mut old = 0;
        self.globals.retain(|_| {
            old += 1;
            used[old - 1]
        });
        let renumber = |v: V| match v {
            V::Global(g) if used[g as usize] => V::Global(new[g as usize]),
            v => v,
        };
        for inst in &mut self.insts {
            map_operands(&mut inst.op, renumber);
        }
        for md in &mut self.mds {
            if let MdDef::Value(_, v) = md {
                *v = renumber(*v);
            }
        }
    }

    /// Declarations no remaining call names leave the module (the validator
    /// refuses an external function nothing uses); the others keep their
    /// order, so `main` stays function 0.
    fn drop_unused_functions(&mut self) {
        let mut used: Vec<bool> = self.funcs.iter().map(|f| f.body).collect();
        for blk in &self.blocks {
            for &i in blk.phis.iter().chain(&blk.body) {
                if let Op::Call(f, _) = self.insts[i as usize].op {
                    used[f as usize] = true;
                }
            }
        }
        for md in &self.mds {
            if let MdDef::Value(_, V::Func(f)) = md {
                used[*f as usize] = true;
            }
        }
        if used.iter().all(|&u| u) {
            return;
        }
        let mut new = vec![u32::MAX; used.len()];
        for (next, (old, _)) in used.iter().enumerate().filter(|u| *u.1).enumerate() {
            new[old] = next as u32;
        }
        let mut old = 0;
        self.funcs.retain(|_| {
            old += 1;
            used[old - 1]
        });
        self.func_ids = self
            .funcs
            .iter()
            .enumerate()
            .map(|(i, f)| (f.name.clone(), i as u32))
            .collect();
        // Instructions that left their block keep a stale number: nothing
        // reads them again.
        for inst in &mut self.insts {
            if let Op::Call(f, _) = &mut inst.op
                && used[*f as usize]
            {
                *f = new[*f as usize];
            }
        }
        for md in &mut self.mds {
            if let MdDef::Value(_, V::Func(f)) = md {
                *f = new[*f as usize];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    enum RefKey {
        Bin(u8, V, V),
        Cast(u8, Ty, V),
        Cmp(u8, V, V),
        Select(V, V, V),
        Extract(V, u32),
        Call(u32, Vec<V>),
        Gep(Ty, V, Vec<V>),
        Load(V),
    }

    fn ref_key(insts: &[Inst], types: &[TypeDef], i: u32) -> Option<RefKey> {
        let inst = &insts[i as usize];
        Some(match &inst.op {
            Op::Bin(op, a, b) => {
                let commutes = matches!(op, Bin::Add | Bin::Mul | Bin::And | Bin::Or | Bin::Xor)
                    && matches!(types[inst.ty.0 as usize], TypeDef::Int(_));
                let (a, b) = if commutes && b < a { (*b, *a) } else { (*a, *b) };
                RefKey::Bin(*op as u8, a, b)
            }
            Op::Cast(op, v) => RefKey::Cast(*op as u8, inst.ty, *v),
            Op::Cmp(p, a, b) => RefKey::Cmp(*p, *a, *b),
            Op::Select(c, t, f) => RefKey::Select(*c, *t, *f),
            Op::Extract(a, n) => RefKey::Extract(*a, *n),
            Op::Call(f, args) => RefKey::Call(*f, args.clone()),
            Op::Gep(ty, p, idx) => RefKey::Gep(*ty, *p, idx.clone()),
            Op::Load(p) => RefKey::Load(*p),
            _ => return None,
        })
    }

    #[test]
    fn inst_set_backward_shift_matches_hashmap_across_stress_ops() {
        let types = vec![TypeDef::Int(32), TypeDef::Float, TypeDef::Int(1)];
        let (i32t, f32t, i1t) = (Ty(0), Ty(1), Ty(2));

        // Build a diverse pool of instructions covering all 8 keyable Op variants
        // (including commutative int vs non-commutative float Bin, duplicate Calls/Geps)
        // plus unkeyable Phi/Store.
        let mut insts = Vec::new();
        let vals = [V::Const(0), V::Const(1), V::Const(2), V::Const(3), V::Const(4), V::Const(5)];
        for round in 0..3 {
            for &a in &vals {
                for &b in &vals {
                    // Commutative int Add (reversed on round 1 -> must collide!)
                    let (x, y) = if round == 1 { (b, a) } else { (a, b) };
                    insts.push(Inst { ty: i32t, op: Op::Bin(Bin::Add, x, y) });
                    // Non-commutative float Add (reversed -> must NOT collide when a != b!)
                    insts.push(Inst { ty: f32t, op: Op::Bin(Bin::Add, x, y) });
                    // Non-commutative int Sub
                    insts.push(Inst { ty: i32t, op: Op::Bin(Bin::Sub, x, y) });
                }
            }
            for k in 0..16u32 {
                insts.push(Inst { ty: f32t, op: Op::Cast(Cast::Bitcast, vals[(k % 6) as usize]) });
                insts.push(Inst { ty: i1t, op: Op::Cmp(pred::EQ, vals[(k % 6) as usize], vals[((k + 1) % 6) as usize]) });
                insts.push(Inst { ty: i32t, op: Op::Select(vals[0], vals[(k % 6) as usize], vals[((k + 2) % 6) as usize]) });
                insts.push(Inst { ty: i32t, op: Op::Extract(vals[(k % 6) as usize], k % 4) });
                insts.push(Inst { ty: i32t, op: Op::Call(k % 3, vec![vals[0], vals[(k % 6) as usize], vals[((k + 3) % 6) as usize]]) });
                insts.push(Inst { ty: i32t, op: Op::Gep(i32t, V::Global(0), vec![vals[0], vals[(k % 6) as usize]]) });
                insts.push(Inst { ty: i32t, op: Op::Load(vals[(k % 6) as usize]) });
            }
            insts.push(Inst { ty: i32t, op: Op::Phi(vec![(vals[0], 0)]) });
            insts.push(Inst { ty: i32t, op: Op::Store(vals[0], vals[1]) });
        }

        let mut set = InstSet::default();
        let mut ref_map: HashMap<RefKey, V> = HashMap::new();
        let mut active: Vec<(u64, u32, RefKey)> = Vec::new();
        let mut rng = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };

        for step in 0..2_000 {
            let action = next() % 10;
            if action == 0 && !active.is_empty() && step % 37 == 0 {
                set.clear();
                ref_map.clear();
                active.clear();
                assert_eq!(set.len, 0);
            } else if action < 4 && !active.is_empty() {
                // Remove from arbitrary position to exercise backward-shift across wrap boundaries.
                let pos = (next() as usize) % active.len();
                let (hash, idx, key) = active.swap_remove(pos);
                set.remove(hash, idx);
                let removed = ref_map.remove(&key);
                assert_eq!(removed, Some(V::Inst(idx)));
                assert_eq!(set.len, ref_map.len());
            } else {
                let idx = (next() as usize % insts.len()) as u32;
                let rk = ref_key(&insts, &types, idx);
                match (set.get_or_insert(&insts, &types, idx), rk) {
                    (Lookup::Unkeyable, None) => {}
                    (Lookup::Hit(got), Some(key)) => {
                        assert_eq!(ref_map.get(&key).copied(), Some(got));
                    }
                    (Lookup::Inserted(hash), Some(key)) => {
                        assert!(ref_map.insert(key.clone(), V::Inst(idx)).is_none());
                        active.push((hash, idx, key));
                    }
                    other => panic!("InstSet/HashMap divergence at step {step}: {other:?}"),
                }
                assert_eq!(set.len, ref_map.len());
            }
        }
        // Drain everything in reverse (LIFO dominator-tree pattern).
        while let Some((hash, idx, key)) = active.pop() {
            set.remove(hash, idx);
            assert_eq!(ref_map.remove(&key), Some(V::Inst(idx)));
        }
        assert_eq!(set.len, 0);
        assert!(ref_map.is_empty());
    }

    fn build_random_module(seed: u64) -> Module {
        let mut rng = seed ^ 0x517c_c1b7_2722_0a95;
        let mut next = || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };

        let mut m = Module::default();
        let void = m.void();
        let i1t = m.int(1);
        let i8t = m.int(8);
        let i32t = m.int(32);
        let f32t = m.float();
        let bind_ty = m.named_struct("dx.types.ResBind", vec![i32t, i32t, i32t, i8t]);
        let props_ty = m.named_struct("dx.types.ResourceProperties", vec![i32t, i32t]);
        let ptr_i8 = m.ptr(i8t);
        let handle_ty = m.named_struct("dx.types.Handle", vec![ptr_i8]);
        let res_ret = m.named_struct("dx.types.ResRet.i32", vec![i32t, i32t, i32t, i32t, i32t]);

        let main_ty = m.func_ty(void, vec![]);
        m.ptr(main_ty);
        let _main = m.function("main", main_ty, None, true);

        let f_bind_ty = m.func_ty(handle_ty, vec![i32t, bind_ty, i32t, i1t]);
        m.ptr(f_bind_ty);
        let f_bind = m.function("dx.op.createHandleFromBinding", f_bind_ty, Some(Attr::ReadNone), false);

        let f_ann_ty = m.func_ty(handle_ty, vec![i32t, handle_ty, props_ty]);
        m.ptr(f_ann_ty);
        let f_ann = m.function("dx.op.annotateHandle", f_ann_ty, Some(Attr::ReadNone), false);

        let f_load_ty = m.func_ty(res_ret, vec![i32t, handle_ty, i32t, i32t, i8t, i32t]);
        m.ptr(f_load_ty);
        let f_load = m.function("dx.op.rawBufferLoad.i32", f_load_ty, Some(Attr::ReadOnly), false);

        let f_store_ty = m.func_ty(void, vec![i32t, handle_ty, i32t, i32t, i32t, i32t, i32t, i32t, i8t, i32t]);
        m.ptr(f_store_ty);
        let f_store = m.function("dx.op.rawBufferStore.i32", f_store_ty, Some(Attr::NoUnwind), false);

        let f_bin_ty = m.func_ty(i32t, vec![i32t, i32t, i32t]);
        m.ptr(f_bin_ty);
        let f_bin = m.function("dx.op.binary.i32", f_bin_ty, Some(Attr::ReadNone), false);

        let f_wave_ty = m.func_ty(i32t, vec![i32t, i32t]);
        m.ptr(f_wave_ty);
        let f_wave = m.function("dx.op.waveReadLaneFirst.i32", f_wave_ty, Some(Attr::ReadOnly), false);

        // Unused function + unused constant table to exercise DEAD cleanup.
        let f_dead_ty = m.func_ty(i32t, vec![i32t]);
        m.ptr(f_dead_ty);
        let _f_dead = m.function("dx.op.unusedHelper", f_dead_ty, Some(Attr::ReadNone), false);
        let arr_ty = m.array(4, i32t);
        let c0 = m.i32(0);
        let c1 = m.i32(1);
        let c2 = m.i32(2);
        let c3 = m.i32(3);
        let tbl_init = m.aggregate(arr_ty, &[c0, c1, c2, c3]);
        let live_tbl = m.constant_global("live_tbl", tbl_init);
        let _dead_tbl = m.constant_global("dead_tbl", tbl_init);
        let lds = m.global("lds", arr_ty, 3);

        let b_entry = m.new_block();
        let b_then = m.new_block();
        let b_else = m.new_block();
        let b_join = m.new_block();
        let b_loop = m.new_block();
        let b_exit = m.new_block();

        let slot = m.i32(u32::from(SLOT_TABLES));
        let space = m.i32(ROOT_CBV_SPACE);
        let srv_cls = m.i8(0);
        let uav_cls = m.i8(1);
        let bind_srv = m.aggregate(bind_ty, &[slot, slot, space, srv_cls]);
        let bind_uav = m.aggregate(bind_ty, &[c1, c1, space, uav_cls]);
        let c11 = m.i32(11);
        let c16 = m.i32(16);
        let op_bind = m.i32(217);
        let op_ann = m.i32(216);
        let op_load = m.i32(139);
        let op_store = m.i32(140);
        let op_bin = m.i32(40);
        let op_wave = m.i32(118);
        let b_false = m.bool(false);
        let props = m.aggregate(props_ty, &[c11, c0]);
        let h_raw = m.call(b_entry, f_bind, vec![op_bind, bind_srv, slot, b_false]);
        let h_srv = m.call(b_entry, f_ann, vec![op_ann, h_raw, props]);
        let h_uav_raw = m.call(b_entry, f_bind, vec![op_bind, bind_uav, c1, b_false]);
        let h_uav = m.call(b_entry, f_ann, vec![op_ann, h_uav_raw, props]);

        let undef = m.undef(i32t);
        let mask15 = m.i8(15);
        let four = m.i32(4);
        let mut pool: Vec<V> = vec![c0, c1, c2, c3];

        // Entry: fixed loads, ALU, branch facts (And / Cmp).
        for k in 0..8 {
            let off = m.i32(((next() % 4) as u32) * 4);
            let r = m.call(b_entry, f_load, vec![op_load, h_srv, off, undef, mask15, four]);
            let v = m.extract(b_entry, r, (k % 4) as u32);
            pool.push(v);
        }
        let cmp_a = m.cmp(b_entry, pred::IULT, pool[4], pool[5]);
        let cmp_b = m.cmp(b_entry, pred::NE, pool[6], c0);
        let cond = m.bin(b_entry, Bin::And, cmp_a, cmp_b);
        m.terminate(b_entry, Term::CondBr(cond, b_then, b_else));

        // Both branches emit redundant ALU, opposite compares, selects, casts, GEPs, loads, waves.
        let mut branch_out = [c0; 2];
        for (bi, &blk) in [b_then, b_else].iter().enumerate() {
            let mut local = pool.clone();
            for _ in 0..24 {
                let a = local[next() as usize % local.len()];
                let b = local[next() as usize % local.len()];
                let v = match next() % 8 {
                    0 => m.bin(blk, Bin::Add, a, b),
                    1 => m.bin(blk, Bin::Xor, a, b),
                    2 => m.bin(blk, Bin::And, a, b),
                    3 => {
                        let f = m.cast(blk, Cast::Bitcast, a, f32t);
                        m.cast(blk, Cast::Bitcast, f, i32t)
                    }
                    4 => {
                        let c = m.cmp(blk, pred::IUGE, pool[4], pool[5]);
                        m.select(blk, c, a, b)
                    }
                    5 => {
                        let off = m.i32(((next() % 4) as u32) * 4);
                        let r = m.call(blk, f_load, vec![op_load, h_srv, off, undef, mask15, four]);
                        m.extract(blk, r, 0)
                    }
                    6 => m.call(blk, f_bin, vec![op_bin, a, b]),
                    _ => {
                        let p = m.element(blk, live_tbl, c1);
                        m.load(blk, p)
                    }
                };
                local.push(v);
            }
            let last_v = *local.last().unwrap();
            let w1 = m.call(blk, f_wave, vec![op_wave, last_v]);
            let w2 = m.call(blk, f_wave, vec![op_wave, last_v]);
            let sum = m.bin(blk, Bin::Add, w1, w2);
            if bi == 0 && seed.is_multiple_of(2) {
                let p = m.element(blk, lds, c0);
                m.store(blk, p, sum);
            }
            branch_out[bi] = sum;
            m.terminate(blk, Term::Br(b_join));
        }

        // Duplicate phis in join block -> REUSE deduplicates them.
        let p1 = m.phi(b_join, i32t);
        let p2 = m.phi(b_join, i32t);
        m.set_phi(p1, vec![(branch_out[0], b_then), (branch_out[1], b_else)]);
        m.set_phi(p2, vec![(branch_out[1], b_else), (branch_out[0], b_then)]);
        let joined = m.bin(b_join, Bin::Add, p1, p2);
        // Constant branch on some seeds to exercise prune().
        if seed.is_multiple_of(3) {
            let always = m.bool(true);
            m.terminate(b_join, Term::CondBr(always, b_loop, b_exit));
        } else {
            m.terminate(b_join, Term::Br(b_loop));
        }

        // Loop with induction phi + invariant table read.
        let l_phi = m.phi(b_loop, i32t);
        let inv_r = m.call(b_loop, f_load, vec![op_load, h_srv, c0, undef, mask15, four]);
        let inv_v = m.extract(b_loop, inv_r, 0);
        let l_next = m.bin(b_loop, Bin::Add, l_phi, inv_v);
        let l_cmp = m.cmp(b_loop, pred::IULT, l_next, c16);
        m.set_phi(l_phi, vec![(joined, b_join), (l_next, b_loop)]);
        m.terminate(b_loop, Term::CondBr(l_cmp, b_loop, b_exit));

        let exit_phi = m.phi(b_exit, i32t);
        if seed.is_multiple_of(3) {
            m.set_phi(exit_phi, vec![(joined, b_join), (l_next, b_loop)]);
        } else {
            m.set_phi(exit_phi, vec![(l_next, b_loop)]);
        }
        m.call(
            b_exit,
            f_store,
            vec![op_store, h_uav, c0, undef, exit_phi, exit_phi, exit_phi, exit_phi, mask15, four],
        );
        m.terminate(b_exit, Term::Ret);
        m
    }

    #[test]
    fn optimise_usage_and_write_are_deterministic_across_random_modules() {
        for seed in 0..50u64 {
            let mut m1 = build_random_module(seed);
            let mut m2 = build_random_module(seed);
            m1.optimise(ALL);
            m2.optimise(ALL);
            assert_eq!(m1.usage(), m2.usage());
            m1.single_latches();
            m2.single_latches();
            let b1 = m1.write();
            let b2 = m2.write();
            assert_eq!(b1, b2, "non-deterministic output on seed {seed}");
            assert!(b1.starts_with(b"BC\xC0\xDE"));
            // Unused helper function & unused constant table must be dropped.
            assert!(!m1.funcs.iter().any(|f| f.name == "dx.op.unusedHelper"));
            assert!(!m1.globals.iter().any(|g| g.name == "dead_tbl"));
        }
    }

    #[test]
    #[ignore = "release microbenchmark"]
    fn benchmark_bitcode_opt_and_write() {
        use std::hint::black_box;
        use std::time::Instant;

        // 1) Print combined digest of 50 seeded modules (for cross-branch bit-exact checks).
        let mut digest = blake3::Hasher::new();
        for seed in 0..50u64 {
            let mut m = build_random_module(seed);
            m.optimise(ALL);
            let u = m.usage();
            m.single_latches();
            let bytes = m.write();
            digest.update(&[
                u8::from(u.wave_ops),
                u8::from(u.int64),
                u8::from(u.typed_uav_loads),
                u8::from(u.heap_views),
                u8::from(u.heap_samplers),
                u8::from(u.atomic64),
            ]);
            digest.update(&(bytes.len() as u64).to_le_bytes());
            digest.update(&bytes);
        }
        println!("50-module blake3={}", digest.finalize().to_hex());

        // 2) Benchmark building + optimising + writing 2,000 complex modules.
        let t0 = Instant::now();
        let mut total_bytes = 0usize;
        for seed in 0..2_000u64 {
            let mut m = build_random_module(seed);
            m.optimise(ALL);
            let _ = black_box(m.usage());
            m.single_latches();
            total_bytes += black_box(m.write()).len();
        }
        let elapsed_mod = t0.elapsed();

        // 3) Benchmark large single-shader lowering + opt + write (200 shaders × 400 loop steps).
        let mut big_digest = blake3::Hasher::new();
        let t1 = Instant::now();
        let mut big_bytes = 0usize;
        for k in 0..200u32 {
            let mut s = crate::emit::shader::Shader::new(false);
            s.threads = Some([64, 1, 1]);
            let b = s.entry;
            let h_srv = s.root_srv_handle(0);
            let h_uav = s.root_uav_handle(1);
            let undef = s.m.undef(s.t.i32);
            let mask = s.m.i8(15);
            let four = s.m.i32(4);
            let mut acc = s.m.i32(k);
            for step in 0..400u32 {
                let off = s.m.i32((step % 32) * 4);
                let r = s.op(b, "rawBufferLoad.i32", Attr::ReadOnly, s.t.res_ret, 139, &[h_srv, off, undef, mask, four]);
                let v0 = s.m.extract(b, r, 0);
                let v1 = s.m.extract(b, r, 1);
                let m0 = s.op(b, "binary.i32", Attr::ReadNone, s.t.i32, 40, &[v0, v1]);
                let m1 = s.op(b, "binary.i32", Attr::ReadNone, s.t.i32, 40, &[v0, v1]);
                let sum = s.m.bin(b, Bin::Add, m0, m1);
                acc = s.m.bin(b, Bin::Xor, acc, sum);
            }
            let out_off = s.m.i32(0);
            s.op(b, "rawBufferStore.i32", Attr::NoUnwind, s.t.void, 140, &[h_uav, out_off, undef, acc, acc, acc, acc, mask, four]);
            s.m.terminate(b, Term::Ret);
            let dxil = black_box(s.finish());
            if k < 4 {
                big_digest.update(&dxil);
            }
            big_bytes += dxil.len();
        }
        let elapsed_big = t1.elapsed();
        println!("large-shader blake3={}", big_digest.finalize().to_hex());

        println!(
            "2000 complex modules (build+opt+usage+write): {:.2}ms ({total_bytes} bytes)",
            elapsed_mod.as_secs_f64() * 1e3
        );
        println!(
            "200 large shaders (Shader::op+opt+write+md5): {:.2}ms ({big_bytes} bytes)",
            elapsed_big.as_secs_f64() * 1e3
        );
    }

    struct Kit {
        m: Module,
        b: usize,
        reads: V,
        writes: V,
    }

    fn kit() -> Kit {
        let mut m = Module::default();
        let i32t = m.int(32);
        let void = m.void();
        let fty = m.func_ty(i32t, vec![i32t, i32t]);
        m.ptr(fty);
        let reads = m.function("dx.op.bufferLoad.i32", fty, Some(Attr::ReadOnly), false);
        let writes = m.function("dx.op.bufferStore.i32", fty, Some(Attr::NoUnwind), false);
        let main_ty = m.func_ty(void, vec![]);
        m.ptr(main_ty);
        m.function("main", main_ty, None, true);
        let b = m.new_block();
        Kit {
            m,
            b,
            reads,
            writes,
        }
    }

    fn stores(m: &Module, b: usize) -> Vec<Vec<V>> {
        m.blocks[b]
            .body
            .iter()
            .filter_map(|&i| match &m.insts[i as usize].op {
                Op::Call(g, args) if m.funcs[*g as usize].name.contains("Store") => {
                    Some(args.clone())
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn simplify_cfg_coalesces_chains_dead_diamonds_and_unlocks_cross_block_loads() {
        // 1. Chain `entry -> b1 -> b2` with chained single-pred phis and duplicate
        //    shared loads after an LDS store: coalescing into `entry` unlocks
        //    within-block `LOADS` reuse across the former block boundary.
        let mut k = kit();
        let i32t = k.m.int(32);
        let arr = k.m.array(4, i32t);
        let lds = k.m.global("lds", arr, 3);
        let (k0, k1) = (k.m.i32(0), k.m.i32(1));
        let (b1, b2) = (k.m.new_block(), k.m.new_block());

        let ptr0 = k.m.element(k.b, lds, k0);
        let ld0 = k.m.load(k.b, ptr0);
        k.m.store(k.b, ptr0, ld0);
        k.m.terminate(k.b, Term::Br(b1));

        let p1 = k.m.phi(b1, i32t);
        k.m.set_phi(p1, vec![(ld0, k.b)]);
        let ld1 = k.m.load(b1, ptr0);
        k.m.terminate(b1, Term::Br(b2));

        let p2 = k.m.phi(b2, i32t);
        k.m.set_phi(p2, vec![(p1, b1)]);
        let ld2 = k.m.load(b2, ptr0);
        let sum = k.m.bin(b2, Bin::Add, p2, ld1);
        let sum2 = k.m.bin(b2, Bin::Add, sum, ld2);
        k.m.call(b2, k.writes, vec![sum2, k1]);
        k.m.terminate(b2, Term::Ret);

        k.m.optimise(FOLD | REUSE | LOADS | DEAD);
        let reached = k.m.reached();
        assert_eq!(reached.iter().filter(|&&r| r).count(), 1);
        assert!(matches!(k.m.blocks[k.b].term, Some(Term::Ret)));
        let load_count = k.m.blocks[k.b]
            .body
            .iter()
            .filter(|&&id| matches!(k.m.insts[id as usize].op, Op::Load(_)))
            .count();
        assert_eq!(load_count, 2, "cross-block duplicate LDS load after store must reuse");
        k.m.write();

        // 2. Empty dead diamond collapses completely into a single straight-line block.
        let mut m = Module::default();
        let i32t = m.int(32);
        let void = m.void();
        let fty = m.func_ty(i32t, vec![i32t, i32t]);
        m.ptr(fty);
        let reads = m.function("dx.op.bufferLoad.i32", fty, Some(Attr::ReadOnly), false);
        let writes = m.function("dx.op.bufferStore.i32", fty, Some(Attr::NoUnwind), false);
        let main_ty = m.func_ty(void, vec![]);
        m.ptr(main_ty);
        m.function("main", main_ty, None, true);
        let b = m.new_block();
        let (one, two) = (m.i32(1), m.i32(2));
        let x = m.call(b, reads, vec![one, one]);
        let y = m.call(b, reads, vec![two, two]);
        let c = m.cmp(b, pred::IULT, x, y);
        let (then, other, join) = (m.new_block(), m.new_block(), m.new_block());
        m.terminate(b, Term::CondBr(c, then, other));
        let _dead_then = m.bin(then, Bin::Add, x, y);
        let _dead_other = m.bin(other, Bin::Xor, x, y);
        m.terminate(then, Term::Br(join));
        m.terminate(other, Term::Br(join));
        let p = m.phi(join, i32t);
        m.set_phi(p, vec![(x, then), (x, other)]);
        m.call(join, writes, vec![p, y]);
        m.terminate(join, Term::Ret);
        m.optimise(ALL);
        assert_eq!(m.reached().iter().filter(|&&r| r).count(), 1);
        assert!(matches!(m.blocks[b].term, Some(Term::Ret)));
        assert_eq!(stores(&m, b), [[x, y]]);
        m.write();

        // 3. Negative controls: live loop header and degenerate dead phi cycle.
        let mut k = kit();
        let i32t = k.m.int(32);
        let (k0, k1, k4) = (k.m.i32(0), k.m.i32(1), k.m.i32(4));
        let (head, pre, dead_cyc, exit) =
            (k.m.new_block(), k.m.new_block(), k.m.new_block(), k.m.new_block());
        k.m.terminate(k.b, Term::Br(head));
        let iv = k.m.phi(head, i32t);
        let next = k.m.bin(head, Bin::Add, iv, k1);
        let more = k.m.cmp(head, pred::IULT, next, k4);
        k.m.terminate(head, Term::CondBr(more, head, pre));
        k.m.set_phi(iv, vec![(k0, k.b), (next, head)]);
        k.m.call(pre, k.writes, vec![next, k0]);
        k.m.terminate(pre, Term::Br(dead_cyc));
        let ca = k.m.phi(dead_cyc, i32t);
        let cb = k.m.phi(dead_cyc, i32t);
        k.m.set_phi(ca, vec![(cb, pre)]);
        k.m.set_phi(cb, vec![(ca, pre)]);
        k.m.call(dead_cyc, k.writes, vec![next, k1]);
        k.m.terminate(dead_cyc, Term::Br(exit));
        k.m.terminate(exit, Term::Ret);
        // Without DEAD first, dead phi cycle prevents merging `dead_cyc` into `pre`.
        k.m.optimise(FOLD);
        assert!(matches!(k.m.blocks[pre].term, Some(Term::Br(t)) if t == dead_cyc));
        assert!(!k.m.blocks[dead_cyc].phis.is_empty());
        k.m.write();
        // With FULL passes, `drop_dead_insts` clears the dead cycle and coalesces cleanly.
        k.m.optimise(ALL);
        assert!(matches!(k.m.blocks[pre].term, Some(Term::Ret)));
        assert_eq!(stores(&k.m, pre), [[next, k0], [next, k1]]);
        k.m.write();
    }

    #[test]
    fn simplify_cfg_resolves_descending_block_phi_chain() {
        let mut k = kit();
        let i32t = k.m.int(32);
        let (one, two) = (k.m.i32(1), k.m.i32(2));
        let x_val = k.m.call(k.b, k.reads, vec![one, one]);
        let y_val = k.m.call(k.b, k.reads, vec![two, two]);
        let cond = k.m.cmp(k.b, pred::IULT, x_val, y_val);
        // Blocks in non-topological index order: chain `x(3) -> a(1) -> b(2)`.
        let a = k.m.new_block(); // 1
        let b = k.m.new_block(); // 2
        let x = k.m.new_block(); // 3
        let alt = k.m.new_block(); // 4
        k.m.terminate(k.b, Term::CondBr(cond, x, alt));
        k.m.call(alt, k.writes, vec![y_val, one]);
        k.m.terminate(alt, Term::Ret);

        // Allocate `p_b` before `p_a` so `p_b < p_a` in `insts`.
        let p_b = k.m.phi(b, i32t);
        let p_a = k.m.phi(a, i32t);
        k.m.set_phi(p_a, vec![(x_val, x)]);
        k.m.set_phi(p_b, vec![(p_a, a)]);

        k.m.terminate(x, Term::Br(a));
        k.m.terminate(a, Term::Br(b));
        k.m.call(b, k.writes, vec![p_b, two]);
        k.m.terminate(b, Term::Ret);

        k.m.optimise(FOLD | DEAD);
        let reached = k.m.reached();
        assert!(!reached[a] && !reached[b], "a and b must coalesce into x");
        assert!(reached[x]);
        assert!(matches!(k.m.blocks[x].term, Some(Term::Ret)));
        assert_eq!(stores(&k.m, x), [[x_val, two]]);
        k.m.write();
    }

    #[test]
    fn simplify_cfg_prune_then_coalesce_resolves_phi_via_repl() {
        // Exercises `prune()` -> `simplify_cfg` coalesce `repl` rewriting in one round.
        let mut k = kit();
        let i32t = k.m.int(32);
        let (k0, k1, k2) = (k.m.i32(0), k.m.i32(1), k.m.i32(2));
        let v1 = k.m.call(k.b, k.reads, vec![k0, k0]);
        let v2 = k.m.call(k.b, k.reads, vec![k1, k1]);
        let true_k = k.m.bool(true);
        // Descending block indices: exit(3) -> alt(2) -> join `j`(1), dead `o`(4).
        let j = k.m.new_block(); // 1
        let alt = k.m.new_block(); // 2
        let exit = k.m.new_block(); // 3
        let o = k.m.new_block(); // 4
        k.m.terminate(k.b, Term::CondBr(true_k, j, o));
        k.m.terminate(o, Term::Br(j));

        let phi = k.m.phi(j, i32t);
        k.m.set_phi(phi, vec![(v1, k.b), (v2, o)]);
        let cond_in = k.m.call(k.b, k.reads, vec![k2, k2]);
        let c = k.m.cmp(j, pred::IULT, phi, cond_in);
        k.m.terminate(j, Term::CondBr(c, exit, alt));

        k.m.call(alt, k.writes, vec![phi, k2]);
        k.m.terminate(alt, Term::Br(exit));
        let succ_phi = k.m.phi(exit, i32t);
        k.m.set_phi(succ_phi, vec![(phi, j), (k0, alt)]);
        k.m.call(exit, k.writes, vec![succ_phi, k1]);
        k.m.terminate(exit, Term::Ret);

        // Run `prune` + `simplify_cfg` directly (no `merge` beforehand) so `repl` fires.
        assert!(k.m.prune());
        assert!(k.m.simplify_cfg(None));
        let reached = k.m.reached();
        assert!(!reached[j] && !reached[o], "j must coalesce into entry after prune");
        let Some(Term::CondBr(term_c, _, _)) = k.m.blocks[k.b].term else {
            panic!("expected CondBr in entry");
        };
        let &Op::Cmp(_, ca, _) = &k.m.insts[match term_c {
            V::Inst(id) => id as usize,
            _ => panic!("expected cmp inst as condition"),
        }]
        .op
        else {
            panic!("expected cmp op");
        };
        assert_eq!(ca, v1, "cmp operand must resolve through repl to v1");
        assert_eq!(stores(&k.m, alt), [[v1, k2]], "store operand must resolve to v1");
        let Op::Phi(inc) = &k.m.insts[match succ_phi {
            V::Inst(id) => id as usize,
            _ => panic!("expected phi inst"),
        }]
        .op
        else {
            panic!("expected phi");
        };
        assert_eq!(inc, &[(v1, k.b), (k0, alt)], "successor phi must rewrite operand and block");
        k.m.write();
    }

    #[test]
    fn simplify_cfg_condbr_same_target_agreeing_phis_folds() {
        let mut k = kit();
        let i32t = k.m.int(32);
        let (k0, k1, k2) = (k.m.i32(0), k.m.i32(1), k.m.i32(2));
        let x = k.m.call(k.b, k.reads, vec![k0, k0]);
        let y = k.m.call(k.b, k.reads, vec![k1, k1]);
        let cond = k.m.cmp(k.b, pred::IULT, x, y);
        let b = k.m.new_block();
        let z = k.m.new_block();
        let t = k.m.new_block();
        let br_c = k.m.cmp(b, pred::IULT, y, k2);
        k.m.terminate(k.b, Term::CondBr(cond, b, z));
        k.m.terminate(b, Term::CondBr(br_c, t, t));
        k.m.terminate(z, Term::Br(t));
        let p = k.m.phi(t, i32t);
        k.m.set_phi(p, vec![(x, b), (x, b), (y, z)]);
        k.m.call(t, k.writes, vec![p, k0]);
        k.m.terminate(t, Term::Ret);

        assert!(k.m.simplify_cfg(None));
        assert!(matches!(k.m.blocks[b].term, Some(Term::Br(dst)) if dst == t));
        let Op::Phi(inc) = &k.m.insts[match p {
            V::Inst(id) => id as usize,
            _ => panic!("expected phi"),
        }]
        .op
        else {
            panic!("expected phi op");
        };
        assert_eq!(inc, &[(x, b), (y, z)]);
        k.m.write();
    }

    #[test]
    fn simplify_cfg_condbr_same_target_disagreeing_phis_kept() {
        let mut k = kit();
        let i32t = k.m.int(32);
        let (k0, k1) = (k.m.i32(0), k.m.i32(1));
        let x = k.m.call(k.b, k.reads, vec![k0, k0]);
        let y = k.m.call(k.b, k.reads, vec![k1, k1]);
        let cond = k.m.cmp(k.b, pred::IULT, x, y);
        let b = k.m.new_block();
        let t = k.m.new_block();
        k.m.terminate(k.b, Term::Br(b));
        k.m.terminate(b, Term::CondBr(cond, t, t));
        let p = k.m.phi(t, i32t);
        k.m.set_phi(p, vec![(x, b), (y, b)]);
        k.m.call(t, k.writes, vec![p, k0]);
        k.m.terminate(t, Term::Ret);

        k.m.optimise(ALL);
        assert!(matches!(k.m.blocks[k.b].term, Some(Term::CondBr(_, a, c)) if a == t && c == t));
        let Op::Phi(inc) = &k.m.insts[match p {
            V::Inst(id) => id as usize,
            _ => panic!("expected phi"),
        }]
        .op
        else {
            panic!("expected phi op");
        };
        assert_eq!(inc.len(), 2);
        k.m.write();
    }

    #[test]
    fn simplify_cfg_condbr_self_loop_same_target() {
        let mut k = kit();
        let (k0, k1) = (k.m.i32(0), k.m.i32(1));
        let x = k.m.call(k.b, k.reads, vec![k0, k0]);
        let cond = k.m.cmp(k.b, pred::IULT, x, k1);
        let b = k.m.new_block();
        k.m.terminate(k.b, Term::Br(b));
        k.m.call(b, k.writes, vec![x, k0]);
        k.m.terminate(b, Term::CondBr(cond, b, b));

        k.m.optimise(ALL);
        let reached = k.m.reached();
        assert!(reached[k.b] && reached[b], "loop entry k.b and self-loop b remain distinct");
        assert!(matches!(k.m.blocks[b].term, Some(Term::Br(dst)) if dst == b));
        k.m.write();
    }

    #[test]
    fn simplify_cfg_thread_into_existing_pred_target_phi_free() {
        let mut k = kit();
        let (k0, k1) = (k.m.i32(0), k.m.i32(1));
        let x = k.m.call(k.b, k.reads, vec![k0, k0]);
        let y = k.m.call(k.b, k.reads, vec![k1, k1]);
        let cond = k.m.cmp(k.b, pred::IULT, x, y);
        let e = k.m.new_block();
        let t = k.m.new_block();
        k.m.terminate(k.b, Term::CondBr(cond, e, t));
        k.m.terminate(e, Term::Br(t));
        k.m.call(t, k.writes, vec![x, k1]);
        k.m.terminate(t, Term::Ret);

        k.m.optimise(ALL);
        let reached = k.m.reached();
        assert!(!reached[e] && !reached[t]);
        assert!(matches!(k.m.blocks[k.b].term, Some(Term::Ret)));
        assert_eq!(stores(&k.m, k.b), [[x, k1]]);
        k.m.write();
    }

    #[test]
    fn simplify_cfg_no_thread_into_phi_target() {
        let mut k = kit();
        let i32t = k.m.int(32);
        let (k0, k1) = (k.m.i32(0), k.m.i32(1));
        let v1 = k.m.call(k.b, k.reads, vec![k0, k0]);
        let v2 = k.m.call(k.b, k.reads, vec![k1, k1]);
        let cond = k.m.cmp(k.b, pred::IULT, v1, v2);
        let e = k.m.new_block();
        let t = k.m.new_block();
        k.m.terminate(k.b, Term::CondBr(cond, e, t));
        k.m.terminate(e, Term::Br(t));
        let p = k.m.phi(t, i32t);
        k.m.set_phi(p, vec![(v1, e), (v2, k.b)]);
        k.m.call(t, k.writes, vec![p, k0]);
        k.m.terminate(t, Term::Ret);

        k.m.optimise(ALL);
        let reached = k.m.reached();
        assert!(reached[e] && reached[t], "empty edge block e must stay for t's phi");
        assert!(matches!(k.m.blocks[k.b].term, Some(Term::CondBr(_, a, b)) if a == e && b == t));
        let Op::Phi(inc) = &k.m.insts[match p {
            V::Inst(id) => id as usize,
            _ => panic!("expected phi"),
        }]
        .op
        else {
            panic!("expected phi op");
        };
        assert_eq!(inc, &[(v1, e), (v2, k.b)]);
        k.m.write();
    }

    #[test]
    fn simplify_cfg_trampoline_cycle_terminates() {
        let mut k = kit();
        let (k0, k1) = (k.m.i32(0), k.m.i32(1));
        let x = k.m.call(k.b, k.reads, vec![k0, k0]);
        let cond = k.m.cmp(k.b, pred::IULT, x, k1);
        let e1 = k.m.new_block();
        let e2 = k.m.new_block();
        let exit = k.m.new_block();
        k.m.terminate(k.b, Term::CondBr(cond, e1, exit));
        k.m.terminate(e1, Term::Br(e2));
        k.m.terminate(e2, Term::Br(e1));
        k.m.call(exit, k.writes, vec![x, k0]);
        k.m.terminate(exit, Term::Ret);

        k.m.optimise(ALL);
        let reached = k.m.reached();
        let live_empty: Vec<usize> = [e1, e2].into_iter().filter(|&b| reached[b]).collect();
        assert_eq!(live_empty.len(), 1, "cycle collapses to a single self-loop block");
        let rep = live_empty[0];
        assert!(matches!(k.m.blocks[rep].term, Some(Term::Br(dst)) if dst == rep));
        k.m.write();
    }

    #[test]
    fn simplify_cfg_trampoline_chain_descending_indices() {
        let mut k = kit();
        let (k0, k1, k2, k3, k4, k5) = (
            k.m.i32(0),
            k.m.i32(1),
            k.m.i32(2),
            k.m.i32(3),
            k.m.i32(4),
            k.m.i32(5),
        );
        let x = k.m.call(k.b, k.reads, vec![k0, k0]);
        let c0 = k.m.cmp(k.b, pred::IULT, x, k1);
        let c1 = k.m.cmp(k.b, pred::IULT, x, k2);
        let c2 = k.m.cmp(k.b, pred::IULT, x, k3);
        let c3 = k.m.cmp(k.b, pred::IULT, x, k4);
        let c4 = k.m.cmp(k.b, pred::IULT, x, k5);
        let e1 = k.m.new_block();
        let e2 = k.m.new_block();
        let e3 = k.m.new_block();
        let t = k.m.new_block();
        let p0 = k.m.new_block();
        let p1 = k.m.new_block();
        let p2 = k.m.new_block();
        let p3 = k.m.new_block();
        let p4 = k.m.new_block();
        // Every node in `e3 -> e2 -> e1 -> t` has `pred_count >= 2` (e3: 3, e2: 2, e1: 2, t: 2),
        // blocking Step 2 coalescing so Step 3 threads `p4`, folds `p0`/`p2`, and reaps `e3 -> e2 -> e1`.
        k.m.terminate(k.b, Term::CondBr(c0, p0, p1));
        k.m.call(p0, k.writes, vec![x, k0]);
        k.m.terminate(p0, Term::CondBr(c1, e3, e2));
        k.m.call(p1, k.writes, vec![x, k1]);
        k.m.terminate(p1, Term::CondBr(c2, p2, p3));
        k.m.call(p2, k.writes, vec![x, k2]);
        k.m.terminate(p2, Term::CondBr(c3, e3, e1));
        k.m.call(p3, k.writes, vec![x, k3]);
        k.m.terminate(p3, Term::CondBr(c4, p4, t));
        k.m.call(p4, k.writes, vec![x, k4]);
        k.m.terminate(p4, Term::Br(e3));
        k.m.terminate(e3, Term::Br(e2));
        k.m.terminate(e2, Term::Br(e1));
        k.m.terminate(e1, Term::Br(t));
        k.m.call(t, k.writes, vec![x, k0]);
        k.m.terminate(t, Term::Ret);

        assert!(k.m.simplify_cfg(None));
        let reached = k.m.reached();
        assert!(!reached[e3] && !reached[e2] && !reached[e1] && reached[t]);
        assert!(matches!(k.m.blocks[p0].term, Some(Term::Br(dst)) if dst == t));
        assert!(matches!(k.m.blocks[p2].term, Some(Term::Br(dst)) if dst == t));
        assert!(matches!(k.m.blocks[p4].term, Some(Term::Br(dst)) if dst == t));
        k.m.write();
    }

    #[test]
    fn simplify_cfg_coalesces_latch_into_header_self_loop() {
        let mut k = kit();
        let i32t = k.m.int(32);
        let (k0, k1, k4) = (k.m.i32(0), k.m.i32(1), k.m.i32(4));
        let h = k.m.new_block();
        let l = k.m.new_block();
        let exit = k.m.new_block();
        k.m.terminate(k.b, Term::Br(h));
        let iv = k.m.phi(h, i32t);
        k.m.terminate(h, Term::Br(l));
        let next = k.m.bin(l, Bin::Add, iv, k1);
        let c = k.m.cmp(l, pred::IULT, next, k4);
        k.m.terminate(l, Term::CondBr(c, h, exit));
        k.m.set_phi(iv, vec![(k0, k.b), (next, l)]);
        k.m.call(exit, k.writes, vec![next, k0]);
        k.m.terminate(exit, Term::Ret);

        k.m.optimise(ALL);
        let reached = k.m.reached();
        assert!(reached[h] && !reached[l], "latch l must coalesce into h");
        let Op::Phi(inc) = &k.m.insts[match iv {
            V::Inst(id) => id as usize,
            _ => panic!("expected phi"),
        }]
        .op
        else {
            panic!("expected phi op");
        };
        assert_eq!(inc, &[(k0, k.b), (next, h)]);
        k.m.single_latches();
        k.m.write();
    }

    #[test]
    fn simplify_cfg_ignores_unreachable_preds_fold_only_and_dead() {
        for passes in [FOLD, ALL] {
            let mut k = kit();
            let i32t = k.m.int(32);
            let (k0, k1) = (k.m.i32(0), k.m.i32(1));
            let x = k.m.call(k.b, k.reads, vec![k0, k0]);
            let c = k.m.cmp(k.b, pred::IULT, x, k1);
            let b = k.m.new_block();
            let u1 = k.m.new_block();
            let u2 = k.m.new_block();
            k.m.terminate(k.b, Term::Br(b));
            let p = k.m.phi(b, i32t);
            k.m.set_phi(p, vec![(x, k.b)]);
            k.m.call(b, k.writes, vec![p, k0]);
            k.m.terminate(b, Term::Ret);
            // Unreachable cycle referencing `p` and branching into `b`.
            let bt = k.m.bool(true);
            let uc = k.m.bin(u1, Bin::Xor, c, bt);
            let _ = k.m.bin(u1, Bin::Add, p, k1);
            k.m.terminate(u1, Term::CondBr(uc, u2, b));
            k.m.terminate(u2, Term::Br(u1));

            k.m.optimise(passes);
            k.m.write();
        }
    }

    #[test]
    fn simplify_cfg_preserves_dedicated_loop_exit() {
        let mut k = kit();
        let i32t = k.m.int(32);
        let (k0, k1, k4) = (k.m.i32(0), k.m.i32(1), k.m.i32(4));
        let init_v = k.m.call(k.b, k.reads, vec![k0, k0]);
        let init_c = k.m.cmp(k.b, pred::IULT, init_v, k4);
        let h = k.m.new_block();
        let exit_edge = k.m.new_block();
        let other_arm = k.m.new_block();
        let multi_exit = k.m.new_block();
        k.m.terminate(k.b, Term::CondBr(init_c, h, other_arm));
        let iv = k.m.phi(h, i32t);
        let next = k.m.bin(h, Bin::Add, iv, k1);
        let cont = k.m.cmp(h, pred::IULT, next, k4);
        k.m.terminate(h, Term::CondBr(cont, h, exit_edge));
        k.m.set_phi(iv, vec![(k0, k.b), (next, h)]);
        k.m.terminate(exit_edge, Term::Br(multi_exit));
        k.m.call(other_arm, k.writes, vec![init_v, k1]);
        k.m.terminate(other_arm, Term::Br(multi_exit));
        k.m.call(multi_exit, k.writes, vec![init_v, k0]);
        k.m.terminate(multi_exit, Term::Ret);

        k.m.optimise(ALL);
        let reached = k.m.reached();
        assert!(reached[exit_edge], "dedicated loop exit edge must be preserved");
        assert!(matches!(k.m.blocks[h].term, Some(Term::CondBr(_, back, ex)) if back == h && ex == exit_edge));
        k.m.write();
    }

    #[test]
    fn simplify_cfg_no_shared_latch_created() {
        let mut k = kit();
        let i32t = k.m.int(32);
        let (k0, k1, k4) = (k.m.i32(0), k.m.i32(1), k.m.i32(4));
        let h_out = k.m.new_block();
        let h_in = k.m.new_block();
        let l_out = k.m.new_block();
        let exit = k.m.new_block();
        k.m.terminate(k.b, Term::Br(h_out));

        let iv_out = k.m.phi(h_out, i32t);
        let next_out = k.m.bin(h_out, Bin::Add, iv_out, k1);
        let cond_out = k.m.cmp(h_out, pred::IULT, next_out, k4);
        k.m.terminate(h_out, Term::CondBr(cond_out, h_in, exit));
        k.m.set_phi(iv_out, vec![(k0, k.b), (next_out, l_out)]);

        let iv_in = k.m.phi(h_in, i32t);
        let next_in = k.m.bin(h_in, Bin::Add, iv_in, k1);
        let cond_in = k.m.cmp(h_in, pred::IULT, next_in, k4);
        k.m.call(h_in, k.writes, vec![iv_in, iv_out]);
        k.m.terminate(h_in, Term::CondBr(cond_in, h_in, l_out));
        k.m.set_phi(iv_in, vec![(k0, h_out), (next_in, h_in)]);

        k.m.terminate(l_out, Term::Br(h_out));
        k.m.call(exit, k.writes, vec![next_out, k0]);
        k.m.terminate(exit, Term::Ret);

        k.m.optimise(ALL);
        k.m.single_latches();
        let reached = k.m.reached();
        // Ensure no single block branches back to both h_out and h_in.
        for (b, blk) in k.m.blocks.iter().enumerate() {
            if !reached[b] {
                continue;
            }
            if let Some(Term::CondBr(_, t, f)) = blk.term {
                assert!(
                    !((t == h_in && f == h_out) || (t == h_out && f == h_in)),
                    "block {b} must not share a latch for both loops"
                );
            }
        }
        k.m.write();
    }

    #[test]
    fn optimise_final_dce_runs_after_last_cfg_change() {
        let mut k = kit();
        let (k0, k1) = (k.m.i32(0), k.m.i32(1));
        let dead_arg = k.m.call(k.b, k.reads, vec![k0, k0]);
        let cmp = k.m.cmp(k.b, pred::IULT, dead_arg, k1);
        let e1 = k.m.new_block();
        let e2 = k.m.new_block();
        let exit = k.m.new_block();
        k.m.terminate(k.b, Term::CondBr(cmp, e1, e2));
        k.m.terminate(e1, Term::Br(exit));
        k.m.terminate(e2, Term::Br(exit));
        k.m.call(exit, k.writes, vec![k0, k1]);
        k.m.terminate(exit, Term::Ret);

        k.m.optimise(ALL);
        assert!(matches!(k.m.blocks[k.b].term, Some(Term::Ret)));
        assert_eq!(stores(&k.m, k.b), [[k0, k1]]);
        assert!(
            !k.m.funcs.iter().any(|f| f.name == "dx.op.bufferLoad.i32"),
            "now-unused ReadOnly declaration must be dropped after final DCE"
        );
        k.m.write();
    }

    #[test]
    fn optimise_single_pass_flags_do_not_panic() {
        for flag in [DEAD, FOLD, FIRST, 0] {
            let mut m = build_random_module(7);
            m.optimise(flag);
            m.write();
        }
    }

    #[test]
    fn optimise_is_idempotent_with_cfg_simplification() {
        for seed in 0..30u64 {
            let mut m = build_random_module(seed);
            m.optimise(ALL);
            let b1 = m.write();
            m.optimise(ALL);
            let b2 = m.write();
            assert_eq!(b1, b2, "optimise(ALL) not idempotent on seed {seed}");
        }
    }

    #[test]
    fn loads_lanes_reuse_after_coalesce_but_not_across_join() {
        let build_wave_kit = || {
            let mut k = kit();
            let i1 = k.m.int(1);
            let i32t = k.m.int(32);
            let wty = k.m.func_ty(i1, vec![i32t, i1]);
            k.m.ptr(wty);
            let wave = k.m.function("waveAnyTrue.i1", wty, Some(Attr::ReadOnly), false);
            (k, wave)
        };
        let wave_calls = |m: &Module| -> usize {
            let reached = m.reached();
            m.blocks
                .iter()
                .enumerate()
                .filter(|&(b, _)| reached[b])
                .flat_map(|(_, blk)| blk.body.iter())
                .filter(|&&i| matches!(&m.insts[i as usize].op, Op::Call(f, _) if m.funcs[*f as usize].name == "waveAnyTrue.i1"))
                .count()
        };

        // 1. Coalesced `b -> b1` allows identical wave ops to merge within the combined block.
        let (mut k, wave) = build_wave_kit();
        let (k0, k1, op101) = (k.m.i32(0), k.m.i32(1), k.m.i32(101));
        let cond_src = k.m.call(k.b, k.reads, vec![k0, k0]);
        let bcond = k.m.cmp(k.b, pred::IULT, cond_src, k1);
        let w1 = k.m.call(k.b, wave, vec![op101, bcond]);
        let b1 = k.m.new_block();
        k.m.terminate(k.b, Term::Br(b1));
        let w2 = k.m.call(b1, wave, vec![op101, bcond]);
        let s1 = k.m.select(b1, w1, k1, k0);
        let s2 = k.m.select(b1, w2, k1, k0);
        let sum = k.m.bin(b1, Bin::Add, s1, s2);
        k.m.call(b1, k.writes, vec![sum, k0]);
        k.m.terminate(b1, Term::Ret);
        k.m.optimise(ALL);
        assert_eq!(wave_calls(&k.m), 1, "wave ops must reuse once b -> b1 coalesces");
        k.m.write();

        // 2. Across a non-empty diamond join, `join` cannot reuse `b`'s wave op.
        let (mut k, wave) = build_wave_kit();
        let (k0, k1, k2, op101) = (k.m.i32(0), k.m.i32(1), k.m.i32(2), k.m.i32(101));
        let cond_src = k.m.call(k.b, k.reads, vec![k0, k0]);
        let bcond = k.m.cmp(k.b, pred::IULT, cond_src, k1);
        let w_pre = k.m.call(k.b, wave, vec![op101, bcond]);
        let (bt, bf, join) = (k.m.new_block(), k.m.new_block(), k.m.new_block());
        k.m.terminate(k.b, Term::CondBr(bcond, bt, bf));
        k.m.call(bt, k.writes, vec![k1, k0]);
        k.m.terminate(bt, Term::Br(join));
        k.m.call(bf, k.writes, vec![k2, k0]);
        k.m.terminate(bf, Term::Br(join));
        let w_join = k.m.call(join, wave, vec![op101, bcond]);
        let s_pre = k.m.select(join, w_pre, k1, k0);
        let s_join = k.m.select(join, w_join, k1, k0);
        let sum = k.m.bin(join, Bin::Add, s_pre, s_join);
        k.m.call(join, k.writes, vec![sum, k1]);
        k.m.terminate(join, Term::Ret);
        k.m.optimise(ALL);
        assert_eq!(wave_calls(&k.m), 2, "wave op in join must not reuse pre-branch wave op");
        k.m.write();
    }

    /// The legacy-multiply selects keep their compares for finite factors of unknown
    /// sign with every `LARP_HOST_FLOAT` bit: `select(b == 0, 0, a * b)` and
    /// `select(a == 0 || b == 0, 0, a * b)` give +0 for `a = -3, b = 0`, the plain
    /// product -0 (upstream `236f4d10`).
    #[test]
    fn legacy_mul_selects_of_signed_finite_factors_stay() {
        struct FloatBitsGuard(Option<u32>);
        impl Drop for FloatBitsGuard {
            fn drop(&mut self) {
                crate::emit::lower::set_test_host_float_bits(self.0);
            }
        }
        let _guard = FloatBitsGuard(crate::emit::lower::set_test_host_float_bits(Some(0)));
        for bits in [0, 2, 7] {
            crate::emit::lower::set_test_host_float_bits(Some(bits));
            let mut k = kit();
            let (i32t, f32t) = (k.m.int(32), k.m.float());
            let (z0, z1) = (k.m.i32(0), k.m.i32(1));
            let a_i = k.m.call(k.b, k.reads, vec![z0, z0]);
            let b_i = k.m.call(k.b, k.reads, vec![z0, z1]);
            // Finite (|x| <= 2^31) and of either sign.
            let a = k.m.cast(k.b, Cast::SiToFp, a_i, f32t);
            let b = k.m.cast(k.b, Cast::SiToFp, b_i, f32t);
            let f0 = k.m.f32(0.0f32.to_bits());
            let m_half = k.m.bin(k.b, Bin::Mul, a, b);
            let b_zero = k.m.cmp(k.b, pred::OEQ, b, f0);
            let half = k.m.select(k.b, b_zero, f0, m_half);
            let m_full = k.m.bin(k.b, Bin::Mul, a, b);
            let a_zero = k.m.cmp(k.b, pred::OEQ, a, f0);
            let b_zero2 = k.m.cmp(k.b, pred::OEQ, b, f0);
            let either = k.m.bin(k.b, Bin::Or, a_zero, b_zero2);
            let full = k.m.select(k.b, either, f0, m_full);
            let out0 = k.m.cast(k.b, Cast::Bitcast, half, i32t);
            let out1 = k.m.cast(k.b, Cast::Bitcast, full, i32t);
            k.m.call(k.b, k.writes, vec![out0, out1]);
            k.m.terminate(k.b, Term::Ret);
            k.m.optimise(ALL);
            let body = &k.m.blocks[k.b].body;
            let count = |f: fn(&Op) -> bool| body.iter().filter(|&&id| f(&k.m.insts[id as usize].op)).count();
            // (the two products and the zero compares of `b` may merge; each select stays)
            assert_eq!(count(|op| matches!(op, Op::Select(..))), 2, "bits={bits}: both selects must stay");
            assert!(count(|op| matches!(op, Op::Cmp(..))) >= 2, "bits={bits}: compares of a and b must stay");
            k.m.write();
        }
    }

    #[test]
    fn folds_half_i16_bitcasts_and_half_compares() {
        let mut m = Module::default();
        let void = m.void();
        let i1t = m.int(1);
        let i16t = m.int(16);
        let f16t = m.half();
        let main_ty = m.func_ty(void, vec![]);
        m.function("main", main_ty, None, true);
        let sink_ty = m.func_ty(void, vec![f16t, i16t, i1t, i1t, i1t]);
        let sink = m.function("test.sink", sink_ty, None, false);

        let b = m.new_block();
        let one_i16 = m.i16(0x3C00);
        let two_h = m.f16(0x4000);
        let nan_h = m.f16(0x7E00);
        let one_h = m.f16(0x3C00);
        let sub_h = m.f16(0x0001);
        let zero_h = m.f16(0x0000);
        let h_from_i = m.cast(b, Cast::Bitcast, one_i16, f16t);
        let i_from_h = m.cast(b, Cast::Bitcast, two_h, i16t);
        let lt = m.cmp(b, pred::OLT, one_h, two_h);
        let nan_ord = m.cmp(b, pred::ORD, nan_h, two_h);
        let sub_gt = m.cmp(b, pred::OGT, sub_h, zero_h);
        m.call(b, sink, vec![h_from_i, i_from_h, lt, nan_ord, sub_gt]);
        m.terminate(b, Term::Ret);

        m.optimise(FOLD | DEAD);
        let Some(sink_call) = m.blocks[b].body.iter().copied().find(|&i| {
            matches!(&m.insts[i as usize].op, Op::Call(_, args) if args.len() == 5)
        }) else {
            panic!("missing sink call");
        };
        let Op::Call(_, args) = &m.insts[sink_call as usize].op else {
            unreachable!();
        };
        let args = args.clone();
        assert_eq!(args[0], m.f16(0x3C00));
        assert_eq!(args[1], m.i16(0x4000));
        assert_eq!(args[2], m.bool(true));
        assert_eq!(args[3], m.bool(false));
        assert_eq!(args[4], m.bool(true));
    }

    #[test]
    fn tracks_native_16bit_usage_and_clears_when_dead() {
        let mut m = Module::default();
        let void = m.void();
        let main_ty = m.func_ty(void, vec![]);
        m.function("main", main_ty, None, true);
        let b = m.new_block();
        let a = m.f16(0x3C00);
        let c = m.f16(0x4000);
        let _dead = m.bin(b, Bin::Add, a, c);
        m.terminate(b, Term::Ret);

        assert!(m.usage().native_16bit);
        m.optimise(DEAD);
        assert!(!m.usage().native_16bit);
    }

    #[test]
    fn const_bitcast_rejects_f16_snan_and_keeps_qnan_inf_and_finite() {
        let mut m = Module::default();
        let void = m.void();
        let f16t = m.half();
        let main_ty = m.func_ty(void, vec![]);
        m.function("main", main_ty, None, true);
        let sink_ty = m.func_ty(void, vec![f16t, f16t, f16t, f16t, f16t, f16t]);
        let sink = m.function("test.sink", sink_ty, None, false);

        let b = m.new_block();
        let (i_snan_pos, i_snan_neg, i_qnan, i_pinf, i_ninf, i_one) = (
            m.i16(0x7c01),
            m.i16(0xfdff),
            m.i16(0x7e00),
            m.i16(0x7c00),
            m.i16(0xfc00),
            m.i16(0x3c00),
        );
        let c_snan_pos = m.cast(b, Cast::Bitcast, i_snan_pos, f16t);
        let c_snan_neg = m.cast(b, Cast::Bitcast, i_snan_neg, f16t);
        let c_qnan = m.cast(b, Cast::Bitcast, i_qnan, f16t);
        let c_pinf = m.cast(b, Cast::Bitcast, i_pinf, f16t);
        let c_ninf = m.cast(b, Cast::Bitcast, i_ninf, f16t);
        let c_one = m.cast(b, Cast::Bitcast, i_one, f16t);
        m.call(b, sink, vec![c_snan_pos, c_snan_neg, c_qnan, c_pinf, c_ninf, c_one]);
        m.terminate(b, Term::Ret);

        m.optimise(FOLD);
        let sink_call = m.blocks[b]
            .body
            .iter()
            .copied()
            .find(|&i| matches!(&m.insts[i as usize].op, Op::Call(_, args) if args.len() == 6))
            .expect("sink call");
        let Op::Call(_, args) = &m.insts[sink_call as usize].op else {
            unreachable!();
        };
        let args = args.clone();
        assert_eq!(args[0], c_snan_pos);
        assert_eq!(args[1], c_snan_neg);
        assert_eq!(args[2], m.f16(0x7e00));
        assert_eq!(args[3], m.f16(0x7c00));
        assert_eq!(args[4], m.f16(0xfc00));
        assert_eq!(args[5], m.f16(0x3c00));
    }

    /// Once a lane mask is known to be all lanes, the packing of a `half` between its
    /// operation and its reader is gone, and what holds no `half` is read as before.
    #[test]
    fn halves_are_unpacked_once_a_lane_mask_is_known() {
        let mut m = Module::default();
        let (void, i1, i16t, i32t) = (m.void(), m.int(1), m.int(16), m.int(32));
        let (f16t, f32t) = (m.half(), m.float());
        let main_ty = m.func_ty(void, vec![]);
        m.function("main", main_ty, None, true);
        let source = |m: &mut Module, name, ty| {
            let t = m.func_ty(ty, vec![]);
            m.function(name, t, None, false)
        };
        let (half, dword, mask) =
            (source(&mut m, "test.half", f16t), source(&mut m, "test.dword", i32t), source(&mut m, "test.mask", i1));
        let widen_ty = m.func_ty(f32t, vec![i32t, i32t]);
        let widen = m.function("dx.op.legacyF16ToF32", widen_ty, Some(Attr::ReadNone), false);
        let sink_ty = m.func_ty(void, vec![f16t, f32t, f16t, i16t, i16t]);
        let sink = m.function("test.sink", sink_ty, None, false);

        let b = m.new_block();
        let (h, g) = (m.call(b, half, vec![]), m.call(b, half, vec![]));
        let (old, lane) = (m.call(b, dword, vec![]), m.call(b, mask, vec![]));
        let dwords = [h, g].map(|h| {
            let bits = m.cast(b, Cast::Bitcast, h, i16t);
            m.cast(b, Cast::ZExt, bits, i32t)
        });
        let all = m.int_const(i1, 1);
        let (k16, high) = (m.i32(16), m.i32(0xFFFF_0000));
        // `h` in the low half of the register and `g` in the high one, under a known mask.
        let kept = m.bin(b, Bin::And, old, high);
        let low = m.bin(b, Bin::Or, kept, dwords[0]);
        let low = m.select(b, all, low, old);
        let shifted = m.bin(b, Bin::Shl, dwords[1], k16);
        let both = m.bin(b, Bin::Or, shifted, dwords[0]);
        let both = m.select(b, all, both, old);
        let upper = m.bin(b, Bin::LShr, both, k16);
        // Under a mask that stays unknown, with no `half` on its other side.
        let masked = m.select(b, lane, dwords[0], old);
        let read = |m: &mut Module, x| {
            let bits = m.cast(b, Cast::Trunc, x, i16t);
            (bits, m.cast(b, Cast::Bitcast, bits, f16t))
        };
        let (from_low, from_upper) = (read(&mut m, low).1, read(&mut m, upper).1);
        let (from_masked, from_old) = (read(&mut m, masked).0, read(&mut m, old).0);
        let op = m.i32(131);
        let wide = m.call(b, widen, vec![op, low]);
        m.call(b, sink, vec![from_low, wide, from_upper, from_masked, from_old]);
        m.terminate(b, Term::Ret);

        m.optimise(FOLD | DEAD);
        let args = m.blocks[b]
            .body
            .iter()
            .find_map(|&i| match &m.insts[i as usize].op {
                Op::Call(_, args) if args.len() == 5 => Some(args.clone()),
                _ => None,
            })
            .expect("the sink");
        let cast = |v| match v {
            V::Inst(i) => match m.insts[i as usize].op {
                Op::Cast(op, x) => Some((op, x)),
                _ => None,
            },
            _ => None,
        };
        assert_eq!((args[0], args[2]), (h, g));
        assert_eq!(cast(args[1]), Some((Cast::FpExt, h)));
        assert_eq!(cast(args[3]), Some((Cast::Trunc, masked)));
        assert_eq!(cast(args[4]), Some((Cast::Trunc, old)));
        m.write();
    }

    struct Diamond {
        k: Kit,
        x: V,
        y: V,
        then: usize,
        other: usize,
    }

    fn diamond() -> Diamond {
        let mut k = kit();
        let (one, two) = (k.m.i32(1), k.m.i32(2));
        let x = k.m.call(k.b, k.reads, vec![one, one]);
        let y = k.m.call(k.b, k.reads, vec![two, two]);
        let c = k.m.cmp(k.b, pred::IULT, x, y);
        let (then, other, join) = (k.m.new_block(), k.m.new_block(), k.m.new_block());
        k.m.terminate(k.b, Term::CondBr(c, then, other));
        k.m.terminate(then, Term::Br(join));
        k.m.terminate(other, Term::Br(join));
        k.m.terminate(join, Term::Ret);
        Diamond {
            k,
            x,
            y,
            then,
            other,
        }
    }

    fn home(m: &Module, v: V) -> Option<usize> {
        let V::Inst(i) = v else { return None };
        (0..m.blocks.len()).find(|&b| m.blocks[b].body.contains(&i))
    }

    /// `b -> head (counted to 8, its own latch) -> exit`; the loop's header
    /// and its counter.
    fn counted(m: &mut Module, b: usize) -> (usize, V) {
        let i32t = m.int(32);
        let (zero, one, eight) = (m.i32(0), m.i32(1), m.i32(8));
        let (head, exit) = (m.new_block(), m.new_block());
        m.terminate(b, Term::Br(head));
        let count = m.phi(head, i32t);
        let next = m.bin(head, Bin::Add, count, one);
        let more = m.cmp(head, pred::IULT, next, eight);
        m.terminate(head, Term::CondBr(more, head, exit));
        m.set_phi(count, vec![(zero, b), (next, head)]);
        m.terminate(exit, Term::Ret);
        (head, count)
    }

    fn select_operands(m: &Module, v: V) -> Option<(V, V, V)> {
        let V::Inst(i) = v else { return None };
        match m.insts.get(i as usize)?.op {
            Op::Select(c, t, f) => Some((c, t, f)),
            _ => None,
        }
    }

    fn inst_id(v: V) -> u32 {
        let V::Inst(i) = v else {
            unreachable!()
        };
        i
    }

    fn in_block(m: &Module, b: usize, v: V) -> bool {
        m.blocks[b].body.contains(&inst_id(v))
    }

    #[test]
    fn micro_diamond_uses_edge_order_and_rejects_unsafe_arms() {
        for hazard in [
            None,
            Some("read"),
            Some("write"),
            Some("waveReadLaneFirst.i32"),
            Some("unary.f32"),
            Some("barrier"),
            Some("discard"),
            Some("divide"),
            Some("shift"),
        ] {
            let Diamond {
                k:
                    Kit {
                        mut m,
                        b,
                        reads,
                        writes,
                    },
                x,
                y,
                then,
                other,
            } = diamond();
            let Some(Term::Br(join)) = m.blocks[then].term else {
                unreachable!()
            };
            let Some(Term::CondBr(cond, ..)) = m.blocks[b].term else {
                unreachable!()
            };
            let t = m.bin(then, Bin::Add, x, y);
            let f = m.bin(other, Bin::Sub, x, y);
            let ty = m.int(32);
            match hazard {
                None => {}
                Some("read") => {
                    m.call(then, reads, vec![x, y]);
                }
                Some("write") => {
                    m.call(other, writes, vec![x, y]);
                }
                Some("divide") => {
                    m.bin(then, Bin::UDiv, x, y);
                }
                Some("shift") => {
                    m.bin(other, Bin::Shl, x, y);
                }
                Some(name) => {
                    let attr = if name == "unary.f32" {
                        Attr::ReadNone
                    } else {
                        Attr::NoUnwind
                    };
                    let ft = m.func_ty(ty, vec![ty, ty]);
                    let fun = m.function(&format!("dx.op.{name}"), ft, Some(attr), false);
                    let op = m.i32(83);
                    m.call(other, fun, vec![op, x]);
                }
            }
            let p = m.phi(join, ty);
            m.set_phi(p, vec![(f, other), (t, then)]);
            m.call(join, writes, vec![p, x]);
            m.optimise(DIAMONDS);
            if let Some(name) = hazard {
                assert!(matches!(m.blocks[b].term, Some(Term::CondBr(..))), "{name}");
                assert_eq!(m.blocks[join].phis, [inst_id(p)], "{name}");
            } else {
                assert_eq!(
                    select_operands(&m, stores(&m, join)[0][0]),
                    Some((cond, t, f))
                );
                assert_eq!(m.reached().iter().filter(|&&live| live).count(), 2);
                assert!(m.blocks[join].phis.is_empty());
                assert!(in_block(&m, b, t) && in_block(&m, b, f));
            }
        }
    }

    #[test]
    fn micro_sink_tracks_final_users_and_phi_edges() {
        let Diamond {
            k: Kit {
                mut m, b, writes, ..
            },
            x,
            y,
            then,
            other,
        } = diamond();
        let Some(Term::Br(join)) = m.blocks[then].term else {
            unreachable!()
        };
        let start = m.bin(b, Bin::Add, x, y);
        let both = m.bin(b, Bin::Xor, start, x);
        let edge = m.bin(b, Bin::Sub, x, y);
        let fork = m.new_block();
        m.blocks[fork].term = m.blocks[b].term;
        m.blocks[b].term = Some(Term::Br(fork));
        m.call(then, writes, vec![x, both]);
        m.call(other, writes, vec![y, both]);
        let ty = m.int(32);
        let p = m.phi(join, ty);
        m.set_phi(p, vec![(edge, then), (x, other)]);
        m.call(join, writes, vec![p, y]);
        m.optimise(SINK);
        let Some(Term::CondBr(cond, ..)) = m.blocks[fork].term else {
            unreachable!()
        };
        assert_eq!(
            m.blocks[fork].body,
            [inst_id(cond), inst_id(start), inst_id(both)]
        );
        assert_eq!(home(&m, edge), Some(then));
        assert_eq!(m.blocks[then].body[0], inst_id(edge));
        m.write();
    }

    #[test]
    fn micro_sink_stops_at_loops_and_lane_or_memory_operations() {
        let Kit {
            mut m,
            b,
            reads,
            writes,
        } = kit();
        let one = m.i32(1);
        let x = m.call(b, reads, vec![one, one]);
        let before = m.bin(b, Bin::Add, x, one);
        let read = m.call(b, reads, vec![x, one]);
        let middle = m.new_block();
        let dest = m.new_block();
        m.terminate(b, Term::Br(middle));
        m.terminate(middle, Term::Br(dest));
        let ty = m.int(32);
        let ft = m.func_ty(ty, vec![ty, ty]);
        let wave = m.function(
            "dx.op.waveReadLaneFirst.i32",
            ft,
            Some(Attr::NoUnwind),
            false,
        );
        let deriv = m.function("dx.op.unary.f32", ft, Some(Attr::ReadNone), false);
        let op = m.i32(83);
        let across_wave = m.bin(b, Bin::Xor, read, one);
        let lane = m.call(middle, wave, vec![one, x]);
        let across_deriv = m.bin(middle, Bin::Add, lane, one);
        let dx = m.call(middle, deriv, vec![op, x]);
        let safe = m.bin(middle, Bin::Sub, x, one);
        let (head, count) = counted(&mut m, dest);
        for v in [before, read, across_wave, lane, across_deriv, dx, safe] {
            m.call(dest, writes, vec![v, one]);
        }
        let invariant = m.bin(dest, Bin::Or, x, one);
        m.call(head, writes, vec![count, invariant]);
        m.optimise(SINK);
        for v in [before, read, across_wave] {
            assert_eq!(home(&m, v), Some(b));
        }
        for v in [lane, across_deriv, dx] {
            assert_eq!(home(&m, v), Some(middle));
        }
        assert_eq!(home(&m, safe), Some(dest));
        assert_eq!(home(&m, invariant), Some(dest));
    }

    #[test]
    fn micro_pass_bits_are_independent() {
        use crate::emit::parse_shader_opt;

        assert_eq!(parse_shader_opt(Some("1024")), NATIVE_F16);
        assert_eq!(parse_shader_opt(Some("1024")) & MODULE, 0);
        assert_eq!(parse_shader_opt(Some("2048")), DIAMONDS);
        assert_eq!(parse_shader_opt(Some("4096")), SINK);
        assert_eq!(parse_shader_opt(Some("0x1c00")) & MODULE, DIAMONDS | SINK);
        assert_eq!(parse_shader_opt(Some("7167")), ALL & !NATIVE_F16);
        assert_eq!(parse_shader_opt(Some("8191")), ALL);
    }
}

#[cfg(test)]
mod legacy_mul_fold_tests {
    use super::*;
    use crate::emit::shader::Shader;

    fn emit_legacy_mul(s: &mut Shader, b: usize, a: V, b_val: V) -> V {
        let zero = s.m.f32(0);
        let m = s.m.bin(b, Bin::Mul, a, b_val);
        let az = s.m.cmp(b, pred::OEQ, a, zero);
        let bz = s.m.cmp(b, pred::OEQ, b_val, zero);
        let z = s.m.bin(b, Bin::Or, az, bz);
        s.m.select(b, z, zero, m)
    }

    fn emit_legacy_mul_fmin(s: &mut Shader, b: usize, a: V, b_val: V) -> V {
        let f32t = s.t.f32;
        let zero = s.m.f32(0);
        let m = s.m.bin(b, Bin::Mul, a, b_val);
        let fa = s.op(b, "unary.f32", Attr::ReadNone, f32t, 6, &[a]);
        let fb = s.op(b, "unary.f32", Attr::ReadNone, f32t, 6, &[b_val]);
        let mn = s.op(b, "binary.f32", Attr::ReadNone, f32t, 36, &[fa, fb]);
        let z = s.m.cmp(b, pred::OEQ, mn, zero);
        s.m.select(b, z, zero, m)
    }

    fn raw_buffer_load_i32(
        s: &mut Shader,
        block: usize,
        handle: V,
        byte_offset: V,
        mask: u8,
        align: u32,
    ) -> V {
        let i32t = s.t.i32;
        let undef = s.m.undef(i32t);
        let m = s.m.i8(mask);
        let a = s.m.i32(align);
        let ret = s.m.named_struct("dx.types.ResRet.i32", vec![i32t; 5]);
        s.op(
            block,
            "rawBufferLoad.i32",
            Attr::ReadOnly,
            ret,
            139,
            &[handle, byte_offset, undef, m, a],
        )
    }

    fn count_selects(m: &Module) -> usize {
        m.blocks
            .iter()
            .flat_map(|b| &b.body)
            .filter(|&&i| matches!(m.insts[i as usize].op, Op::Select(..)))
            .count()
    }

    fn sink_f32(s: &mut Shader, b: usize, val: V) {
        let i32t = s.t.i32;
        let zero = s.m.i32(0);
        let h = s.root_uav_handle(1);
        let bits = s.m.cast(b, Cast::Bitcast, val, i32t);
        let undef = s.m.undef(i32t);
        let mask = s.m.i8(1);
        let four = s.m.i32(4);
        s.op(
            b,
            "rawBufferStore.i32",
            Attr::NoUnwind,
            s.t.void,
            140,
            &[h, zero, undef, bits, undef, undef, undef, mask, four],
        );
    }

    fn load_two_u32s(s: &mut Shader, b: usize) -> (V, V) {
        let i32t = s.t.i32;
        let zero = s.m.i32(0);
        let four = s.m.i32(4);
        let h = s.root_srv_handle(0);
        let undef = s.m.undef(i32t);
        let mask = s.m.i8(3);
        let res_i32 = s.m.named_struct("dx.types.ResRet.i32", vec![i32t; 5]);
        let r = s.op(
            b,
            "rawBufferLoad.i32",
            Attr::ReadOnly,
            res_i32,
            139,
            &[h, zero, undef, mask, four],
        );
        (s.m.extract(b, r, 0), s.m.extract(b, r, 1))
    }

    #[test]
    fn bit_exact_oracle_under_ftz0_and_ftz1() {
        let flush = |bits: u32, ftz: bool| -> u32 {
            if ftz && (bits & 0x7f80_0000) == 0 && (bits & 0x007f_ffff) != 0 {
                bits & 0x8000_0000
            } else {
                bits
            }
        };
        let eval_mul = |a_bits: u32, b_bits: u32, ftz: bool| -> u32 {
            let a = f32::from_bits(flush(a_bits, ftz));
            let b = f32::from_bits(flush(b_bits, ftz));
            flush((a * b).to_bits(), ftz)
        };
        let eval_mleg = |a_bits: u32, b_bits: u32, single: bool, ftz: bool| -> u32 {
            let a = f32::from_bits(flush(a_bits, ftz));
            let b = f32::from_bits(flush(b_bits, ftz));
            let zero = if single { a == 0.0 } else { a == 0.0 || b == 0.0 };
            if zero { 0u32 } else { eval_mul(a_bits, b_bits, ftz) }
        };
        let sample_bits: &[u32] = &[
            0x0000_0000, // +0.0
            0x8000_0000, // -0.0
            0x0000_0001, // +min subnormal
            0x8000_0001, // -min subnormal
            0x007f_ffff, // +max subnormal
            0x807f_ffff, // -max subnormal
            0x0080_0000, // +MIN_POSITIVE
            0x8080_0000, // -MIN_POSITIVE
            0x3f00_0000, // +0.5
            0xbf00_0000, // -0.5
            0x3f80_0000, // +1.0
            0xbf80_0000, // -1.0
            0x4000_0000, // +2.0
            0x7f7f_ffff, // +MAX
            0xff7f_ffff, // -MAX
            0x7f80_0000, // +Inf
            0xff80_0000, // -Inf
            0x7fc0_0000, // qNaN
            0x7f80_0001, // sNaN
        ];
        let is_nonneg_finite = |bits: u32| (bits >> 31) == 0 && (bits & 0x7f80_0000) < 0x7f80_0000;
        let is_pos_normal = |bits: u32| (0x0080_0000..0x7f80_0000).contains(&bits);
        let is_nonneg_or_nan = |bits: u32| {
            let f = f32::from_bits(bits);
            f.is_nan() || (bits >> 31) == 0
        };

        for ftz in [false, true] {
            for &a in sample_bits {
                // Rule 0: squaring (`a == b`), both single and two-factor guard.
                for single in [false, true] {
                    assert_eq!(
                        eval_mleg(a, a, single, ftz),
                        eval_mul(a, a, ftz),
                        "square a={a:#010x} single={single} ftz={ftz}"
                    );
                }
                for &b in sample_bits {
                    // Rule 1: both finite and nonneg_zero.
                    if is_nonneg_finite(a) && is_nonneg_finite(b) {
                        assert_eq!(
                            eval_mleg(a, b, false, ftz),
                            eval_mul(a, b, ftz),
                            "both_nonneg_finite a={a:#010x} b={b:#010x} ftz={ftz}"
                        );
                    }
                    // Rule 2: one strictly positive normal constant, other nonneg_zero (may be +Inf/NaN).
                    if is_pos_normal(a) && is_nonneg_or_nan(b) {
                        assert_eq!(
                            eval_mleg(a, b, false, ftz),
                            eval_mul(a, b, ftz),
                            "pos_const_nonneg a={a:#010x} b={b:#010x} ftz={ftz}"
                        );
                    }
                    // Rule 3: single-factor guard on `a` (nonneg_zero, may be +Inf/NaN) and `b` finite nonneg_zero.
                    if is_nonneg_or_nan(a) && is_nonneg_finite(b) {
                        assert_eq!(
                            eval_mleg(a, b, true, ftz),
                            eval_mul(a, b, ftz),
                            "single_guard a={a:#010x} b={b:#010x} ftz={ftz}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn undef_uses_do_not_prove_a_square() {
        let mut s = Shader::new(false);
        let b = s.entry;
        let undef = s.m.undef(s.t.f32);
        let product = s.m.bin(b, Bin::Mul, undef, undef);
        let half = s.m.f32(0.5f32.to_bits());
        assert!(!s.m.legacy_product_is_exact(undef, undef, None));
        assert!(!s.m.legacy_product_is_exact(product, half, Some(product)));

        let (xi, _) = load_two_u32s(&mut s, b);
        let x = s.m.cast(b, Cast::Bitcast, xi, s.t.f32);
        assert!(s.m.legacy_product_is_exact(x, x, None));
    }

    #[test]
    fn undef_select_keeps_the_legacy_square_guard() {
        let mut s = Shader::new(false);
        let b = s.entry;
        let cond = s.m.undef(s.t.i1);
        let pos = s.m.f32(0);
        let neg = s.m.f32(0x8000_0000);
        let x = s.m.select(b, cond, pos, neg);
        let square = s.m.bin(b, Bin::Mul, x, x);
        let half = s.m.f32(0.5f32.to_bits());
        assert!(!s.m.legacy_product_is_exact(square, half, Some(square)));
        let sat = s.op(b, "unary.f32", Attr::ReadNone, s.t.f32, 7, &[x]);
        assert!(!s.m.legacy_product_is_exact(sat, sat, None));
        let out = emit_legacy_mul(&mut s, b, x, x);
        sink_f32(&mut s, b, out);
        s.m.terminate(b, Term::Ret);

        // Independent choices of +0 and -0 multiply to -0, but both compare equal to zero.
        s.m.optimise(FOLD | DEAD);
        assert_eq!(count_selects(&s.m), 2, "both the sign choice and zero guard must survive");
    }

    #[test]
    fn only_defined_raw_load_lanes_prove_a_square() {
        let mut s = Shader::new(false);
        let b = s.entry;
        let h = s.root_srv_handle(0);
        let zero = s.m.i32(0);
        let undef = s.m.undef(s.t.i32);
        for (addr, lane, expected) in [(zero, 0, true), (zero, 1, false), (undef, 0, false)] {
            let load = raw_buffer_load_i32(&mut s, b, h, addr, 1, 4);
            let word = s.m.extract(b, load, lane);
            let x = s.m.cast(b, Cast::Bitcast, word, s.t.f32);
            assert_eq!(s.m.legacy_product_is_exact(x, x, None), expected, "{addr:?} lane {lane}");
        }
    }

    #[test]
    fn float_loads_and_arithmetic_require_defined_inputs_to_prove_a_square() {
        let mut s = Shader::new(false);
        let b = s.entry;
        let h = s.root_srv_handle(0);
        let zero = s.m.i32(0);
        let undef = s.m.undef(s.t.i32);
        let mask = s.m.i8(1);
        let align = s.m.i32(4);
        let load = s.op(
            b,
            "rawBufferLoad.f32",
            Attr::ReadOnly,
            s.t.res_ret,
            139,
            &[h, zero, undef, mask, align],
        );
        let denominator = s.m.f32(2f32.to_bits());
        let signed = s.m.cast(b, Cast::SiToFp, zero, s.t.f32);
        for lane in [0, 1] {
            let value = s.m.extract(b, load, lane);
            let diff = s.m.bin(b, Bin::Sub, signed, value);
            let product = s.m.bin(b, Bin::Mul, diff, value);
            let div = s.m.bin(b, Bin::SDiv, product, denominator);
            assert_eq!(s.m.is_legacy_square(div, div), lane == 0);
        }
        let int_div = s.m.bin(b, Bin::SDiv, align, zero);
        assert!(!s.m.is_legacy_square(int_div, int_div));
    }

    #[test]
    fn shared_inputs_consume_one_proof_slot_per_instruction() {
        let mut s = Shader::new(false);
        let b = s.entry;
        let (xi, _) = load_two_u32s(&mut s, b);
        let mut x = s.m.cast(s.entry, Cast::UiToFp, xi, s.t.f32);
        for _ in 0..5 {
            x = s.m.bin(s.entry, Bin::Add, x, x);
        }
        assert!(s.m.float_nonneg_info(x).nonneg_zero);
        let wider = s.m.bin(s.entry, Bin::Add, x, x);
        assert!(s.m.float_nonneg_info(wider).nonneg_zero);
        assert!(s.m.is_legacy_square(wider, wider));
        let mut memo = ProofMemo::new();
        assert!(s.m.float_nonneg_rec(wider, 8, &mut memo).nonneg_zero);
        assert_eq!(memo.len, 7, "one conversion and six additions");
        let mut deep = wider;
        for _ in 0..32 {
            deep = s.m.bin(b, Bin::Add, deep, deep);
        }
        assert!(!s.m.float_nonneg_info(deep).nonneg_zero);
        assert!(!s.m.is_legacy_square(deep, deep));
    }

    #[test]
    fn phi_and_select_require_every_arm_and_cycles_do_not_prove_a_square() {
        let mut s = Shader::new(false);
        let b = s.entry;
        let ty = s.t.f32;
        let one = s.m.f32(1f32.to_bits());
        let minus_zero = s.m.f32((-0f32).to_bits());
        let (x, y) = load_two_u32s(&mut s, b);
        let cond = s.m.cmp(b, pred::EQ, x, y);
        let positive = s.m.cast(b, Cast::UiToFp, x, ty);
        let select = s.m.select(b, cond, one, positive);
        assert!(s.m.float_nonneg_info(select).nonneg_zero);
        assert!(s.m.is_legacy_square(select, select));
        let signed = s.m.select(b, cond, one, minus_zero);
        assert!(!s.m.float_nonneg_info(signed).nonneg_zero);
        let phi = s.m.phi(b, ty);
        s.m.set_phi(phi, vec![(one, 0), (positive, 1)]);
        assert!(s.m.float_nonneg_info(phi).nonneg_zero);
        assert!(s.m.is_legacy_square(phi, phi));
        let undef = s.m.undef(ty);
        let tainted = s.m.phi(b, ty);
        s.m.set_phi(tainted, vec![(one, 0), (undef, 1)]);
        assert!(!s.m.is_legacy_square(tainted, tainted));
        let cycle = s.m.phi(b, ty);
        s.m.set_phi(cycle, vec![(one, 0), (cycle, 1)]);
        assert!(!s.m.float_nonneg_info(cycle).nonneg_zero);
        assert!(!s.m.is_legacy_square(cycle, cycle));
        for n in [8, 9] {
            let many = s.m.phi(b, ty);
            s.m.set_phi(many, (0..n).map(|i| (one, i)).collect());
            assert_eq!(s.m.float_nonneg_info(many).nonneg_zero, n == 8);
            assert_eq!(s.m.is_legacy_square(many, many), n == 8);
        }
    }

    #[test]
    fn clamp_needs_a_strictly_positive_lower_limit_to_exclude_negative_zero() {
        let mut s = Shader::new(false);
        let b = s.entry;
        let ty = s.t.f32;
        let (bits, _) = load_two_u32s(&mut s, b);
        let x = s.m.cast(b, Cast::Bitcast, bits, ty);
        let one = s.m.f32(1f32.to_bits());
        for lo in [0.0f32, 0.25] {
            let lower = s.m.f32(lo.to_bits());
            let high = s.op(b, "binary.f32", Attr::ReadNone, ty, 36, &[x, one]);
            let low = s.op(b, "binary.f32", Attr::ReadNone, ty, 35, &[x, lower]);
            for clamp in [
                s.op(b, "binary.f32", Attr::ReadNone, ty, 35, &[lower, high]),
                s.op(b, "binary.f32", Attr::ReadNone, ty, 36, &[low, one]),
            ] {
                let proof = s.m.float_nonneg_info(clamp);
                assert_eq!(proof.bound, Some(0.0));
                assert_eq!(proof.nonneg_zero, lo > 0.0);
                assert_eq!(proof.unit_interval, lo > 0.0);
            }
        }
    }

    #[test]
    fn trig_mad_and_bitcasts_keep_sign_and_range_proofs_separate() {
        let mut s = Shader::new(false);
        let b = s.entry;
        let ty = s.t.f32;
        let (bits, _) = load_two_u32s(&mut s, b);
        let f = s.m.cast(b, Cast::UiToFp, bits, ty);
        let word = s.m.cast(b, Cast::Bitcast, f, s.t.i32);
        let round_trip = s.m.cast(b, Cast::Bitcast, word, ty);
        assert!(s.m.float_nonneg_info(round_trip).nonneg_zero);
        let unknown = s.m.cast(b, Cast::Bitcast, bits, ty);
        assert!(!s.m.float_nonneg_info(unknown).nonneg_zero);
        let neg = s.m.f32((-1f32).to_bits());
        for op in [12, 13] {
            let trig = s.op(b, "unary.f32", Attr::ReadNone, ty, op, &[f]);
            let proof = s.m.float_nonneg_info(trig);
            assert_eq!(proof.bound, Some(0.0));
            assert!(!proof.nonneg_zero);
            let unbounded = s.op(b, "unary.f32", Attr::ReadNone, ty, op, &[unknown]);
            assert!(s.m.float_nonneg_info(unbounded).bound.is_none());
            for addend in [f, neg] {
                let mad = s.op(b, "tertiary.f32", Attr::ReadNone, ty, 46, &[trig, trig, addend]);
                let result = s.m.float_nonneg_info(mad);
                assert!(result.bound.is_some());
                assert_eq!(result.nonneg_zero, addend == f);
            }
        }
    }

    #[test]
    fn shifts_need_an_in_range_constant_count_for_a_stable_square() {
        let mut s = Shader::new(false);
        let b = s.entry;
        let (bits, _) = load_two_u32s(&mut s, b);
        for n in [0, 31, 32, 33] {
            let count = s.m.i32(n);
            for op in [Bin::Shl, Bin::LShr] {
                let shifted = s.m.bin(b, op, bits, count);
                let value = s.m.cast(b, Cast::Bitcast, shifted, s.t.f32);
                assert_eq!(s.m.is_legacy_square(value, value), n < 32);
            }
        }
    }

    #[test]
    fn saturate_literal_zero_keeps_its_sign_through_a_single_guard() {
        for (bits, expected_guards) in [(0x8000_0000, 1), (0, 0)] {
            let mut s = Shader::new(false);
            let b = s.entry;
            let x = s.m.f32(bits);
            let sat = s.op(b, "unary.f32", Attr::ReadNone, s.t.f32, 7, &[x]);
            let zero = s.m.f32(0);
            let half = s.m.f32(0.5f32.to_bits());
            let product = s.m.bin(b, Bin::Mul, half, sat);
            let cond = s.m.cmp(b, pred::OEQ, zero, sat);
            let out = s.m.select(b, cond, zero, product);
            sink_f32(&mut s, b, out);
            s.m.terminate(b, Term::Ret);
            s.m.optimise(FOLD | DEAD);
            assert_eq!(count_selects(&s.m), expected_guards, "Saturate({bits:#010x})");
        }
    }

    #[test]
    fn saturate_keeps_signed_zero_guards() {
        // DXC's min(x, 1) then max(result, 0) may keep the first operand
        // on a tie. The guard compares equal but the product has bit 31 set.
        let x = f32::from_bits(0x8000_0000);
        let product = x * 0.5;
        assert_eq!(product.to_bits(), 0x8000_0000);
        assert_eq!((if x == 0.0 { 0.0 } else { product }).to_bits(), 0);

        for case in ["half", "both", "inverse", "exp", "abs", "square"] {
            let mut s = Shader::new(false);
            let b = s.entry;
            let ty = s.t.f32;
            let (xi, yi) = load_two_u32s(&mut s, b);
            let x = s.m.cast(b, Cast::Bitcast, xi, ty);
            let y = s.m.cast(b, Cast::Bitcast, yi, ty);
            let sx = s.op(b, "unary.f32", Attr::ReadNone, ty, 7, &[x]);
            let sy = s.op(b, "unary.f32", Attr::ReadNone, ty, 7, &[y]);
            let half = s.m.f32(0.5f32.to_bits());
            let one = s.m.f32(1.0f32.to_bits());
            let (a, other, guards) = match case {
                "half" => (sx, half, 1),
                "both" => (sx, sy, 1),
                "inverse" => (s.m.bin(b, Bin::Sub, one, sx), sy, 1),
                "exp" => (s.op(b, "unary.f32", Attr::ReadNone, ty, 21, &[sx]), sy, 1),
                "abs" => (s.op(b, "unary.f32", Attr::ReadNone, ty, 6, &[sx]), half, 0),
                _ => (sx, sx, 0),
            };
            let out = emit_legacy_mul(&mut s, b, a, other);
            sink_f32(&mut s, b, out);
            s.m.terminate(b, Term::Ret);
            s.m.optimise(FOLD | DEAD);
            assert_eq!(count_selects(&s.m), guards, "{case}");
        }
    }

    #[test]
    fn saturate_proves_range_separately_from_zero_sign() {
        let mut s = Shader::new(false);
        let b = s.entry;
        let ty = s.t.f32;
        for (bits, clear_sign) in [
            (0x8000_0000, false), // -0
            (0x8000_0001, false), // can flush to -0
            (0x0000_0000, true),
            (0x3f00_0000, true),
            (0x7f80_0000, true), // +Inf clamps to 1
            (0xff80_0000, false), // no sign proof required
            (0x7fc0_0000, false), // no sign proof required
        ] {
            let x = s.m.f32(bits);
            let sat = s.op(b, "unary.f32", Attr::ReadNone, ty, 7, &[x]);
            let p = s.m.float_nonneg_info(sat);
            assert_eq!(p.bound, Some(0.0), "{bits:#x}");
            assert!(p.unit_interval, "{bits:#x}");
            assert_eq!(p.nonneg_zero, clear_sign, "{bits:#x}");
        }
    }

    #[test]
    fn folds_all_bit_exact_positive_cases() {
        let run_case = |kind: u8| -> usize {
            let mut s = Shader::new(false);
            let b = s.entry;
            let f32t = s.t.f32;
            let (xi, yi) = load_two_u32s(&mut s, b);
            let xf = s.m.cast(b, Cast::Bitcast, xi, f32t);
            let yf = s.m.cast(b, Cast::Bitcast, yi, f32t);
            let sat_x = s.op(b, "unary.f32", Attr::ReadNone, f32t, 7, &[xf]);
            let abs_y = s.op(b, "unary.f32", Attr::ReadNone, f32t, 6, &[yf]);
            let sat_y = s.op(b, "unary.f32", Attr::ReadNone, f32t, 7, &[abs_y]);
            let abs_x = s.op(b, "unary.f32", Attr::ReadNone, f32t, 6, &[xf]);
            let half = s.m.f32(0.5f32.to_bits());
            let one = s.m.f32(1.0f32.to_bits());
            let two = s.m.f32(2.0f32.to_bits());

            let out = match kind {
                // 0: Both saturates have an independent sign proof.
                0 => {
                    let sx = s.op(b, "unary.f32", Attr::ReadNone, f32t, 7, &[abs_x]);
                    emit_legacy_mul(&mut s, b, sx, sat_y)
                }
                // 1: (1.0 - saturate(x)) * saturate(abs(y))
                1 => {
                    let inv = s.m.bin(b, Bin::Sub, one, sat_x);
                    emit_legacy_mul(&mut s, b, inv, sat_y)
                }
                // 2: FAbs(x) * 0.5 (single-factor guard after const-fold of 0.5 == 0.0)
                2 => emit_legacy_mul(&mut s, b, abs_x, half),
                // 3: UiToFp(u32) * 2.0
                3 => {
                    let u = s.m.cast(b, Cast::UiToFp, xi, f32t);
                    emit_legacy_mul(&mut s, b, u, two)
                }
                // 4: Sqrt(FAbs(x)) * 0.5
                4 => {
                    let sq = s.op(b, "unary.f32", Attr::ReadNone, f32t, 24, &[abs_x]);
                    emit_legacy_mul(&mut s, b, sq, half)
                }
                // 5: Exp(saturate(x)) * saturate(abs(y))
                5 => {
                    let ex = s.op(b, "unary.f32", Attr::ReadNone, f32t, 21, &[sat_x]);
                    emit_legacy_mul(&mut s, b, ex, sat_y)
                }
                // 6: FMax(x, 0.001) * 0.5
                6 => {
                    let eps = s.m.f32(0.001f32.to_bits());
                    let mx = s.op(b, "binary.f32", Attr::ReadNone, f32t, 35, &[xf, eps]);
                    emit_legacy_mul(&mut s, b, mx, half)
                }
                // 7: (x * x) * 2.0
                7 => {
                    let sq = s.m.bin(b, Bin::Mul, xf, xf);
                    emit_legacy_mul(&mut s, b, sq, two)
                }
                // 8: divide two converted unsigned inputs' first factor by 255.
                8 => {
                    let numerator = s.m.cast(b, Cast::UiToFp, xi, f32t);
                    let factor = s.m.cast(b, Cast::UiToFp, yi, f32t);
                    let k255 = s.m.f32(255.0f32.to_bits());
                    let q = s.m.bin(b, Bin::SDiv, numerator, k255);
                    emit_legacy_mul(&mut s, b, q, factor)
                }
                // 9: squaring `mleg(xf, xf)` (e.g. equal factors after CSE)
                9 => emit_legacy_mul(&mut s, b, xf, xf),
                // 10: Rsqrt(FAbs(x)) * 0.5 (unbounded nonneg_zero with positive normal const)
                _ => {
                    let rsq = s.op(b, "unary.f32", Attr::ReadNone, f32t, 25, &[abs_x]);
                    emit_legacy_mul(&mut s, b, rsq, half)
                }
            };
            sink_f32(&mut s, b, out);
            s.m.terminate(b, Term::Ret);
            s.m.optimise(FOLD | DEAD);
            count_selects(&s.m)
        };

        for kind in 0..=10u8 {
            assert_eq!(run_case(kind), 0, "positive case {kind} must fold away select");
        }
    }

    #[test]
    fn refuses_all_unsafe_neg_zero_subnormal_inf_nan_traps() {
        let run_trap = |trap: u8| -> usize {
            let mut s = Shader::new(false);
            let b = s.entry;
            let f32t = s.t.f32;
            let (xi, yi) = load_two_u32s(&mut s, b);
            let xf = s.m.cast(b, Cast::Bitcast, xi, f32t);
            let yf = s.m.cast(b, Cast::Bitcast, yi, f32t);
            let abs_x = s.op(b, "unary.f32", Attr::ReadNone, f32t, 6, &[xf]);
            // Do not let a missing sign proof mask the trap under test.
            let sat_x = s.op(b, "unary.f32", Attr::ReadNone, f32t, 7, &[abs_x]);
            let abs_y = s.op(b, "unary.f32", Attr::ReadNone, f32t, 6, &[yf]);
            let sat_y = s.op(b, "unary.f32", Attr::ReadNone, f32t, 7, &[abs_y]);
            let half = s.m.f32(0.5f32.to_bits());
            let neg_half = s.m.f32((-0.5f32).to_bits());
            let zero = s.m.f32(0);

            let out = match trap {
                // 0: FMax(x, +0.0) can preserve -0.0 under IEEE-754-2008 maxNum
                0 => {
                    let mx = s.op(b, "binary.f32", Attr::ReadNone, f32t, 35, &[xf, zero]);
                    emit_legacy_mul(&mut s, b, mx, half)
                }
                // 1: SiToFp can be negative -> (-1.0) * (+0.0) = -0.0
                1 => {
                    let si = s.m.cast(b, Cast::SiToFp, xi, f32t);
                    emit_legacy_mul(&mut s, b, si, sat_y)
                }
                // 2: negative constant factor (-0.5) * (+0.0) = -0.0
                2 => emit_legacy_mul(&mut s, b, sat_x, neg_half),
                // 3: dynamic value capped by a positive subnormal can be +0.0/subnormal -> (+0.0) * (+Inf) = NaN
                3 => {
                    let sub = s.m.f32(0x0000_0001);
                    let small = s.op(b, "binary.f32", Attr::ReadNone, f32t, 36, &[sat_y, sub]);
                    emit_legacy_mul(&mut s, b, abs_x, small)
                }
                // 4: Sqrt(unknown) can return -0.0 for x = -0.0
                4 => {
                    let sq = s.op(b, "unary.f32", Attr::ReadNone, f32t, 24, &[xf]);
                    emit_legacy_mul(&mut s, b, sq, half)
                }
                // 5: Rsqrt(unknown) can return -Inf for x = -0.0
                5 => {
                    let rsq = s.op(b, "unary.f32", Attr::ReadNone, f32t, 25, &[xf]);
                    emit_legacy_mul(&mut s, b, rsq, half)
                }
                // 6: Exp(unknown) can be +Inf -> (+Inf) * (+0.0) = NaN
                6 => {
                    let ex = s.op(b, "unary.f32", Attr::ReadNone, f32t, 21, &[xf]);
                    emit_legacy_mul(&mut s, b, ex, sat_y)
                }
                // 7: FDiv by tiny normal constant (1e-35) can overflow UiToFp to +Inf
                7 => {
                    let ui = s.m.cast(b, Cast::UiToFp, xi, f32t);
                    let tiny = s.m.f32(1e-35f32.to_bits());
                    let q = s.m.bin(b, Bin::SDiv, ui, tiny);
                    emit_legacy_mul(&mut s, b, q, sat_y)
                }
                // 8: FDiv sat_x / f32::MIN_POSITIVE hits bound 0 - (-126) = 126 (must stay unbounded)
                8 => {
                    let min_pos = s.m.f32(f32::MIN_POSITIVE.to_bits());
                    let q = s.m.bin(b, Bin::SDiv, sat_x, min_pos);
                    emit_legacy_mul(&mut s, b, q, sat_y)
                }
                // 9: FAbs(x) * saturate(abs(y)): FAbs(x) can be +Inf, and +Inf * +0.0 = NaN
                9 => emit_legacy_mul(&mut s, b, abs_x, sat_y),
                // 10: arbitrary unknown floats
                10 => emit_legacy_mul(&mut s, b, xf, yf),
                // 11: Round(unknown) can return -0.0 for x = -0.1
                11 => {
                    let rn = s.op(b, "unary.f32", Attr::ReadNone, f32t, 26, &[xf]);
                    emit_legacy_mul(&mut s, b, rn, half)
                }
                // 12: Frc(unknown) can be NaN for x = ±Inf
                _ => {
                    let fr = s.op(b, "unary.f32", Attr::ReadNone, f32t, 22, &[xf]);
                    emit_legacy_mul(&mut s, b, fr, sat_y)
                }
            };
            sink_f32(&mut s, b, out);
            s.m.terminate(b, Term::Ret);
            s.m.optimise(FOLD | DEAD);
            count_selects(&s.m)
        };

        for trap in 0..=12u8 {
            assert_eq!(run_trap(trap), 1, "unsafe trap {trap} MUST NOT fold");
        }

        // Direct two-factor check: positive subnormal constant is NOT treated as
        // `is_pos_normal_f32_const`, so `mleg(FAbs(x), +min_subnormal)` must not fold.
        let mut s = Shader::new(false);
        let b = s.entry;
        let f32t = s.t.f32;
        let (xi, _) = load_two_u32s(&mut s, b);
        let xf = s.m.cast(b, Cast::Bitcast, xi, f32t);
        let abs_x = s.op(b, "unary.f32", Attr::ReadNone, f32t, 6, &[xf]);
        let sub = s.m.f32(0x0000_0001);
        assert!(!s.m.legacy_product_is_exact(abs_x, sub, None));

        // `FMin(FAbs(a), FAbs(b)) == 0.0` guard must NOT fold even for non-negative
        // finite factors (DXIL allows FMin to flush subnormals such as 0x0000_0001
        // while fmul(0x0000_0001, f32::MAX) may stay non-zero).
        let mut s_fmin = Shader::new(false);
        let bf = s_fmin.entry;
        let f32t = s_fmin.t.f32;
        let (xi, yi) = load_two_u32s(&mut s_fmin, bf);
        let xf = s_fmin.m.cast(bf, Cast::Bitcast, xi, f32t);
        let yf = s_fmin.m.cast(bf, Cast::Bitcast, yi, f32t);
        let abs_x = s_fmin.op(bf, "unary.f32", Attr::ReadNone, f32t, 6, &[xf]);
        let abs_y = s_fmin.op(bf, "unary.f32", Attr::ReadNone, f32t, 6, &[yf]);
        let sat_x = s_fmin.op(bf, "unary.f32", Attr::ReadNone, f32t, 7, &[abs_x]);
        let sat_y = s_fmin.op(bf, "unary.f32", Attr::ReadNone, f32t, 7, &[abs_y]);
        let out_fmin = emit_legacy_mul_fmin(&mut s_fmin, bf, sat_x, sat_y);
        sink_f32(&mut s_fmin, bf, out_fmin);
        let min_sub = s_fmin.m.f32(0x0000_0001);
        let fmax = s_fmin.m.f32(f32::MAX.to_bits());
        let out_sub = emit_legacy_mul_fmin(&mut s_fmin, bf, min_sub, fmax);
        sink_f32(&mut s_fmin, bf, out_sub);
        s_fmin.m.terminate(bf, Term::Ret);
        s_fmin.m.optimise(FOLD | DEAD);
        assert_eq!(
            count_selects(&s_fmin.m),
            2,
            "FMin(FAbs(a), FAbs(b)) == 0 guard must keep select (including 0x0000_0001 * f32::MAX)"
        );
    }

    #[test]
    fn legacy_fdiv_bounds_straddle_powers_of_two() {
        let mut s = Shader::new(false);
        let one = s.m.f32(1.0_f32.to_bits());
        for exp in [-20, -1, 0, 1, 4, 23, 60] {
            let power = 2.0_f32.powi(exp).to_bits();
            for (bits, top, inverse) in [
                (power - 1, exp, 1 - exp),
                (power, exp, -exp),
                (power + 1, exp + 1, -exp),
            ] {
                let k = s.m.f32(bits);
                let quotient = s.m.bin(s.entry, Bin::SDiv, one, k);
                assert_eq!(s.m.float_nonneg_info(k).bound, Some(top as f32), "{bits:#x}");
                assert_eq!(s.m.float_nonneg_info(quotient).bound, Some(inverse as f32), "1 / {bits:#x}");
            }
        }
    }

    #[test]
    fn legacy_fdiv_keeps_signed_overflow_and_underflow_guards() {
        for d in [-255.0_f32, 0.0, -0.0, f32::MIN_POSITIVE, f32::MAX, f32::INFINITY, f32::NAN] {
            let mut s = Shader::new(false);
            let b = s.entry;
            let (x, y) = load_two_u32s(&mut s, b);
            let x = s.m.cast(b, Cast::UiToFp, x, s.t.f32);
            let y = s.m.cast(b, Cast::UiToFp, y, s.t.f32);
            let k = s.m.f32(d.to_bits());
            let q = s.m.bin(b, Bin::SDiv, x, k);
            let out = emit_legacy_mul(&mut s, b, q, y);
            sink_f32(&mut s, b, out);
            s.m.terminate(b, Term::Ret);
            s.m.optimise(FOLD | DEAD);
            assert_eq!(count_selects(&s.m), 1, "guard lost for divisor {d:?}");
        }
    }
}
