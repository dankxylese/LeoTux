//! `LARP_MESH_EXACT`: mesh programs tell the host their own vertex and
//! primitive counts instead of the declared maxima.
//!
//! The console program sends its counts from thread 0 in one allocation
//! request (`s_sendmsg` 9, `m0 = vertices | primitives << 12`), inside a
//! branch only thread 0 takes; DXIL wants one `setMeshOutputCounts` that
//! dominates every output write, with the same values in every thread. The
//! two count values are made in the block before that branch, which every
//! lane runs ([`plan`]): the call goes at that block's exit.
//!
//! Modes (unset, `0`, `off`, `""`: off; `report`: report only; `verify`:
//! report plus must-be-zero counters and the exact form lowered and compared
//! at translation; `1`, `on` (upstream's exact form): live exact counts, no
//! report buffer). Upstream larp-amd 4.7 (`5414ec2`, `LARP_MESH_EXACT`)
//! defaults to the exact form; this tree defaults to off. `live` is not one
//! of upstream's words either (`parse` takes `1`/`on` for it; `live` is
//! named as unsupported and stays off). Any other value is off and named
//! once on standard error by [`mesh_exact_setting`]; it keys as off because
//! the cache key hashes the effective mode, not the raw value.
//! - `report`: the maxima stay live; thread 0 of each group adds its counts
//!   to the host's report buffer (`shader::mesh_report_slot`), and each mesh
//!   program lowered writes one `MESH-COUNTS <hash>: ...` line to standard
//!   error (this crate has no tracing) with the declared maxima it was
//!   lowered with and whether its own counts hold a plan (`exact`, with the
//!   block the count call would go at and the two IR values) or why not
//!   ([`plan`]'s reason). A translation served from the shader cache is not
//!   lowered and not counted.
//! - `verify`: `report` plus must-be-zero counters (`cut_*`, `over_max`,
//!   `unequal`), still with the maxima live, and at translation the exact
//!   form is lowered as well and compared with the live one
//!   (`shape_mismatch`).
//! - `1`/`on`: live exact counts, no report buffer. A program without a
//!   plan keeps the maxima, counted by reason. The plan requires the two
//!   count values to be provably the same number in every lane of the group
//!   ([`counts_uniform`]): `setMeshOutputCounts` takes the same values in
//!   every thread and the exact culls are gated by them. A count cone that
//!   touches a per-lane value (a `v_readfirstlane_b32` of `flat`-derived
//!   data, say) is not group-uniform on the host, since a mesh program never
//!   exchanges host waves here, and keeps the maxima (`counts not uniform`).
//!
//! A program's counts clamped to the declared maxima, and the culls that
//! keep vertices and primitives past the counts out of the host's view, are
//! the lowering's side (`emit::lower`'s `meshcounts` child module). The
//! host-side report buffer is bound by this tree's `larp-gpu` (`meshreport`):
//! a buffer of `MESH_REPORT_BUCKETS * MESH_REPORT_DWORDS` dwords shown at
//! [`super::shader::mesh_report_slot`] in the view heap, read and cleared
//! every report period (`emit::meshreport` is the layout and reader). A host
//! that cannot bind it says so ([`set_mesh_report_binder`]) and every
//! mesh-exact mode acts as off ([`mesh_exact`]): a translation never runs
//! the lowering without the host's side of the switch (the fail-safe; never
//! silent black textures).
//!
//! The plan's conditions are conservative: a program whose counts it cannot
//! prove must keep the maxima, since a wrong count is missing geometry.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};

use super::container::SigElement;
use crate::gfx10::{Fields, NULL, Operand};
use crate::io::Input;
use crate::ir::{EXEC, Exit, M0, PARKED, Program, Reg, VCC, Value};
use crate::structure::{Atom, Bool, Bools};

/// The mode of [`mesh_exact`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshExact {
    Off,
    Report,
    Verify,
    Live,
}

impl MeshExact {
    /// The switch's value for this mode.
    pub fn name(self) -> &'static str {
        match self {
            MeshExact::Off => "0",
            MeshExact::Report => "report",
            MeshExact::Verify => "verify",
            MeshExact::Live => "1",
        }
    }

    /// Whether translations add to the report buffer.
    pub fn counts(self) -> bool {
        matches!(self, MeshExact::Report | MeshExact::Verify)
    }
}

/// The mode of a switch value (`None`: unset -> OFF in this tree; upstream
/// defaults to its exact form); the second is the value when it is none of
/// the known ones (then off).
fn parse(v: Option<&str>) -> (MeshExact, Option<String>) {
    let Some(v) = v else {
        return (MeshExact::Off, None);
    };
    let v = v.trim().to_ascii_lowercase();
    match v.as_str() {
        "" | "0" | "off" => (MeshExact::Off, None),
        "report" => (MeshExact::Report, None),
        "verify" => (MeshExact::Verify, None),
        // Upstream's exact form. (Upstream takes `1`/`on`; `live` is not one
        // of its words and stays unknown here too.)
        "1" | "on" => (MeshExact::Live, None),
        _ => (MeshExact::Off, Some(v)),
    }
}

/// The switch as set (`LARP_MESH_EXACT`), and the value it was set to when
/// that is none of the known ones (then off). An unsupported value is said
/// once on standard error when the switch is first read.
pub fn mesh_exact_setting() -> (MeshExact, Option<&'static str>) {
    static SET: std::sync::OnceLock<(MeshExact, Option<&'static str>)> = std::sync::OnceLock::new();
    *SET.get_or_init(|| {
        let v = std::env::var_os("LARP_MESH_EXACT");
        let (mode, unknown) = parse(v.as_ref().map(|v| v.to_string_lossy()).as_deref());
        if let Some(ref u) = unknown {
            eprintln!(
                "MESH-COUNTS: LARP_MESH_EXACT={u} is not supported here (unset, 0, off is off; report, verify, 1, on); off"
            );
        }
        (mode, unknown.map(|u| &*Box::leak(u.into_boxed_str())))
    })
}

/// Whether the host can show the mesh count report's buffer at
/// [`super::shader::mesh_report_slot`] (`larp-gpu`'s `meshreport` says once,
/// when its device is made and before any translation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshReportBinder {
    /// No host has said: the mode stands, as the crate's own tests and an
    /// offline translation have it.
    Unknown,
    /// The host made the buffer and shows it in its view heap.
    Bound,
    /// The host could not bind the buffer: every mesh-exact mode acts as
    /// off ([`mesh_exact`]), so a translation never runs the lowering with
    /// report atomics into a null slot or without the host's side of the
    /// switch (the fail-safe: off, named once by the host, never silent).
    Missing,
}

const BINDER_UNKNOWN: u8 = 0;
const BINDER_BOUND: u8 = 1;
const BINDER_MISSING: u8 = 2;
/// The host's binder state (`set_mesh_report_binder`).
static BINDER: AtomicU8 = AtomicU8::new(BINDER_UNKNOWN);

/// The host's binder state.
pub fn mesh_report_binder() -> MeshReportBinder {
    match BINDER.load(Relaxed) {
        BINDER_BOUND => MeshReportBinder::Bound,
        BINDER_MISSING => MeshReportBinder::Missing,
        _ => MeshReportBinder::Unknown,
    }
}

/// Says whether the host can bind the mesh count report's buffer
/// (`LARP_MESH_EXACT=report|verify|1`: `larp-gpu`'s `meshreport::attach`).
/// Called once, when the device is made and before any translation.
pub fn set_mesh_report_binder(binder: MeshReportBinder) {
    BINDER.store(
        match binder {
            MeshReportBinder::Unknown => BINDER_UNKNOWN,
            MeshReportBinder::Bound => BINDER_BOUND,
            MeshReportBinder::Missing => BINDER_MISSING,
        },
        Relaxed,
    );
}

/// The mode a lowering runs in for switch `mode` with `binder`: a missing
/// binder makes any mode off.
fn effective(mode: MeshExact, binder: MeshReportBinder) -> MeshExact {
    if binder == MeshReportBinder::Missing {
        MeshExact::Off
    } else {
        mode
    }
}

thread_local! {
    /// The mode a lowering on this thread runs in, over the switch ([`with_mode`]).
    static FORCE: Cell<Option<MeshExact>> = const { Cell::new(None) };
}

/// The mode translations run in: `LARP_MESH_EXACT` (part of the shader
/// cache's key, `crate::SWITCHES`, as the effective mode this returns: the
/// raw value does not key), the host's binder (`set_mesh_report_binder`: a
/// missing binder makes any mode off), or the one [`with_mode`] sets.
pub fn mesh_exact() -> MeshExact {
    FORCE.get().unwrap_or_else(|| effective(mesh_exact_setting().0, mesh_report_binder()))
}

/// Whether a lowering on this thread runs under [`with_mode`].
pub(super) fn forced() -> bool {
    FORCE.get().is_some()
}

/// Runs `f` with lowerings on this thread in mode `m` (verify's second,
/// exact lowering).
pub(super) fn with_mode<R>(m: MeshExact, f: impl FnOnce() -> R) -> R {
    let was = FORCE.replace(Some(m));
    let r = f();
    FORCE.set(was);
    r
}

/// Where the counts are and where the exact form's call would go.
#[derive(Debug, Clone, Copy)]
pub(super) struct Plan {
    /// IR block D: the request block's immediate dominator; the call goes at its exit.
    pub block: usize,
    pub vertices: Value,
    pub primitives: Value,
}

const SHAPE: &str = "m0 shape";
/// The plan's fallback class for count values the lowering cannot prove the
/// same in every lane of the group.
const NOT_UNIFORM: &str = "counts not uniform";

/// What the group-uniformity check of a count plan reads from the rest of the
/// translation: the user-data parameters, the hardware inputs, and the
/// structured form's mask and lane-guard tables.
///
/// See [`counts_uniform`].
pub(super) struct Uniformity<'a> {
    /// User-data (root constant) values: the same number in every lane.
    pub params: &'a HashMap<Value, (usize, u32)>,
    /// The hardware-loaded inputs, by the value that holds them.
    pub inputs: &'a [(Value, Input)],
    /// The lane bit of each lane-mask value (`Structured::masks`).
    pub masks: &'a HashMap<Value, Bool>,
    /// The high dwords of wave64 masks (`Structured::highs`).
    pub highs: &'a HashMap<Value, Value>,
    /// The Bool DAG those bits are nodes of.
    pub bools: &'a Bools,
    /// Per block and instruction: the lane guard a vector instruction runs
    /// under (`Structured::guards`).
    pub guards: &'a [Vec<Option<Bool>>],
}

/// The count plan of mesh program `p` whose exports lie in `export_blocks`,
/// or why there is none (the fallback class the maxima form is tallied by).
pub(super) fn plan(
    p: &Program,
    export_blocks: &HashSet<usize>,
    alloc_req: u16,
    uniformity: &Uniformity,
) -> Result<Plan, &'static str> {
    let requests: Vec<(usize, usize)> = p
        .blocks
        .iter()
        .enumerate()
        .flat_map(|(b, blk)| blk.insts.iter().enumerate().map(move |(i, inst)| (b, i, inst)))
        .filter(|(_, _, inst)| {
            inst.name() == "s_sendmsg" && matches!(inst.fields, Fields::Sopp { imm } if imm & 0xF == alloc_req)
        })
        .map(|(b, i, _)| (b, i))
        .collect();
    let &[(a, ri)] = &requests[..] else {
        return Err("requests");
    };
    let mut def: HashMap<Value, (usize, usize)> = HashMap::new();
    for (b, blk) in p.blocks.iter().enumerate() {
        for (i, inst) in blk.insts.iter().enumerate() {
            for &(_, w) in &inst.writes {
                def.insert(w, (b, i));
            }
        }
    }
    let inst_at = |(b, i): (usize, usize)| &p.blocks[b].insts[i];
    let scalar_src = |inst: &crate::ir::Inst, k: usize| -> Option<Value> {
        let Fields::Sop { src, .. } = &inst.fields else { return None };
        match src.get(k)? {
            &Operand::Scalar { code, dwords: 1 } => inst.read(Reg::S(code)),
            _ => None,
        }
    };
    // a value through its plain copies
    let moves = |mut v: Value| -> Value {
        for _ in 0..64 {
            match def.get(&v).map(|&s| inst_at(s)) {
                Some(inst) if inst.name() == "s_mov_b32" => match scalar_src(inst, 0) {
                    Some(w) => v = w,
                    None => break,
                },
                _ => break,
            }
        }
        v
    };
    let m0 = inst_at((a, ri)).read(Reg::S(M0)).ok_or(SHAPE)?;
    let or = def.get(&moves(m0)).map(|&s| inst_at(s)).ok_or(SHAPE)?;
    if or.name() != "s_or_b32" {
        return Err(SHAPE);
    }
    let sides = [scalar_src(or, 0).ok_or(SHAPE)?, scalar_src(or, 1).ok_or(SHAPE)?].map(|w| moves(w));
    let shifted = |v: Value| -> Option<Value> {
        let inst = def.get(&v).map(|&s| inst_at(s))?;
        let Fields::Sop { src, .. } = &inst.fields else { return None };
        let by_12 = matches!(src.get(1), Some(Operand::Const(140)) | Some(Operand::Literal(12)));
        (inst.name() == "s_lshl_b32" && by_12).then(|| scalar_src(inst, 0)).flatten().map(|w| moves(w))
    };
    let (vertices, primitives) = match (shifted(sides[0]), shifted(sides[1])) {
        (None, Some(pr)) => (sides[0], pr),
        (Some(pr), None) => (sides[1], pr),
        _ => return Err(SHAPE),
    };
    // V and P: made outside the request block (not by its instructions, not by its joins)
    let phis_a: HashSet<Value> = p.blocks[a].phis.iter().map(|phi| phi.value).collect();
    for v in [vertices, primitives] {
        if def.get(&v).is_some_and(|d| d.0 == a) || phis_a.contains(&v) {
            return Err(SHAPE);
        }
    }
    let order = crate::ir::reverse_postorder(&p.blocks);
    let mut index = vec![usize::MAX; p.blocks.len()];
    for (n, &b) in order.iter().enumerate() {
        index[b] = n;
    }
    let idom = crate::ir::idoms(&p.blocks, &order, &index);
    let d = idom[a];
    if d == usize::MAX || d == a {
        return Err("request in the entry");
    }
    // every block reached from the entry without passing D
    let without_d = reached(p, 0, d);
    if export_blocks.contains(&d) || export_blocks.iter().any(|&e| without_d[e]) {
        return Err("export not behind");
    }
    let ends = |b: usize| matches!(p.blocks[b].exit, Exit::End | Exit::Indirect);
    if d != 0 && (0..p.blocks.len()).any(|b| without_d[b] && ends(b)) {
        return Err("not every lane");
    }
    // D again from its own successors: a loop
    let mut again = vec![false; p.blocks.len()];
    let mut stack: Vec<usize> = p.blocks[d].exit.successors().to_vec();
    while let Some(b) = stack.pop() {
        if b == d {
            return Err("in a loop");
        }
        if !std::mem::replace(&mut again[b], true) {
            stack.extend(p.blocks[b].exit.successors());
        }
    }
    // The exact path calls `setMeshOutputCounts` with these two values in every
    // lane and gates its vertex and primitive culls with them: they must be the
    // same number in every lane of the group. What cannot be proven so keeps
    // the maxima form.
    if !counts_uniform(p, &def, [vertices, primitives], uniformity) {
        return Err(NOT_UNIFORM);
    }
    Ok(Plan { block: d, vertices, primitives })
}

/// The blocks reached from `from` without entering `avoid` (`from` itself
/// counts unless it is `avoid`).
fn reached(p: &Program, from: usize, avoid: usize) -> Vec<bool> {
    let mut seen = vec![false; p.blocks.len()];
    if from == avoid {
        return seen;
    }
    let mut stack = vec![from];
    seen[from] = true;
    while let Some(b) = stack.pop() {
        for s in p.blocks[b].exit.successors() {
            if s != avoid && !seen[s] {
                seen[s] = true;
                stack.push(s);
            }
        }
    }
    seen
}

/// Whether `values` are the same number in every lane of the group: the exact
/// path passes them to `setMeshOutputCounts` in every lane (DXIL wants one
/// call with the same arguments in every thread of the group) and gates its
/// vertex and primitive culls with them.
///
/// The proof is conservative; anything not proven group-uniform keeps the
/// maxima form (the fail-safe: a wrong count is missing or stray geometry).
/// Proven group-uniform:
///
/// - constants, user-data (`params`) values, and the hardware inputs
///   `GroupId`/`MeshGroup` (never `MergedWaveInfo`, which differs per console
///   wave, nor any other live-in);
/// - an unguarded scalar ALU instruction whose scalar reads are all uniform
///   (a lane mask read as a number is not);
/// - `v_readfirstlane_b32`/`v_readlane_b32` of a uniform value (any lane holds
///   it, so the read is the value);
/// - `v_cndmask_b32` over two uniform values whose mask operand is a lane mask
///   whose bit is the same in every lane (`Structured::masks` + `Bools` over
///   `Atom::Uniform` atoms only: the Xbox DXC count idiom's mask);
/// - `v_mov_b32` of a uniform value.
///
/// Never: a lane mask or its high dword as a number, a join, a guarded write,
/// a value derived from a lane (a per-lane compare, `v_mbcnt`, a VALU
/// arithmetic op, a masked load), or a memory load (conservative: the title's
/// count cone is user data + `MeshGroup`).
fn counts_uniform(
    p: &Program,
    def: &HashMap<Value, (usize, usize)>,
    values: [Value; 2],
    u: &Uniformity,
) -> bool {
    let mut check = UniformityCheck {
        p,
        def,
        u,
        live_in: p.inputs.iter().map(|&(_, v)| v).collect(),
        inputs: u.inputs.iter().copied().collect(),
        memo: HashMap::new(),
        visiting: HashSet::new(),
    };
    values.iter().all(|&v| check.value(v))
}

struct UniformityCheck<'a, 'b> {
    p: &'a Program,
    def: &'a HashMap<Value, (usize, usize)>,
    u: &'a Uniformity<'b>,
    /// Every value the program reads before writing (hardware inputs,
    /// parameters, undefined registers).
    live_in: HashSet<Value>,
    inputs: HashMap<Value, Input>,
    memo: HashMap<Value, bool>,
    visiting: HashSet<Value>,
}

impl UniformityCheck<'_, '_> {
    fn value(&mut self, v: Value) -> bool {
        if let Some(&ok) = self.memo.get(&v) {
            return ok;
        }
        if !self.visiting.insert(v) {
            return false;
        }
        let ok = self.value_inner(v);
        self.visiting.remove(&v);
        self.memo.insert(v, ok);
        ok
    }

    fn value_inner(&mut self, v: Value) -> bool {
        let u = self.u;
        // a lane mask (or a high dword of one) read as a number
        if u.masks.contains_key(&v) || u.highs.contains_key(&v) {
            return false;
        }
        if u.params.contains_key(&v) {
            return true;
        }
        if let Some(&input) = self.inputs.get(&v) {
            // the group id and MeshGroup (v5) are the same in every lane; the
            // merged-wave info (s3) and every other input are not
            return matches!(input, Input::GroupId(_) | Input::MeshGroup);
        }
        // any other live-in: an input this check does not know (MergedWaveInfo,
        // an undefined register, EXEC...)
        if self.live_in.contains(&v) {
            return false;
        }
        // a join: either arm can arrive with another number
        let Some(&(b, i)) = self.def.get(&v) else { return false };
        let p = self.p;
        let Some(inst) = p.blocks.get(b).and_then(|blk| blk.insts.get(i)) else {
            return false;
        };
        // a guarded write runs in some lanes only: the others keep their old value
        if u.guards.get(b).and_then(|g| g.get(i)).is_some_and(|g| g.is_some()) {
            return false;
        }
        match &inst.fields {
            Fields::Sop { src, .. } => {
                if matches!(inst.name(), "s_getreg_b32" | "s_memtime" | "s_memrealtime" | "s_getpc_b64") {
                    return false;
                }
                if src.iter().any(|o| matches!(*o, Operand::Const(251 | 252))) {
                    // vccz / execz as numbers
                    return false;
                }
                let reads = &inst.reads;
                for &(reg, rv) in reads {
                    let lane = match reg {
                        Reg::V(_) => true,
                        Reg::S(c) => c == EXEC || c == EXEC + 1 || c == VCC || c == VCC + 1 || c >= PARKED,
                        _ => false,
                    };
                    if lane || !self.value(rv) {
                        return false;
                    }
                }
                true
            }
            Fields::Valu(valu) => {
                if valu.dpp.is_some() || valu.sdwa.is_some() {
                    return false;
                }
                match inst.name() {
                    // the first lane's (a constant lane's) value of a uniform value
                    "v_readfirstlane_b32" | "v_readlane_b32" => {
                        valu.src.first().is_some_and(|op| self.operand(inst, op))
                    }
                    // two uniform values picked by a mask whose bit is the same
                    // in every lane
                    "v_cndmask_b32" => {
                        valu.src.len() >= 3
                            && self.operand(inst, &valu.src[0])
                            && self.operand(inst, &valu.src[1])
                            && self.mask(inst, &valu.src[2])
                    }
                    "v_mov_b32" => valu.src.first().is_some_and(|op| self.operand(inst, op)),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Whether the value `op` reads is group-uniform.
    fn operand(&mut self, inst: &crate::ir::Inst, op: &Operand) -> bool {
        match *op {
            // VCCZ / EXECZ as numbers
            Operand::Const(251 | 252) => false,
            // SCC: uniform when its compare was
            Operand::Const(253) => inst.read(Reg::Scc).is_some_and(|scc| self.value(scc)),
            Operand::Const(_) | Operand::Literal(_) => true,
            Operand::Scalar { code: NULL, .. } => true,
            Operand::Scalar { code, dwords } => {
                if code == EXEC || code == EXEC + 1 || code == VCC || code == VCC + 1 || code >= PARKED {
                    return false;
                }
                (0..dwords).all(|k| inst.read(Reg::S(code + k)).is_some_and(|x| self.value(x)))
            }
            Operand::Vector { reg, dwords } => {
                (0..dwords).all(|k| inst.read(Reg::V(reg + k)).is_some_and(|x| self.value(x)))
            }
            _ => false,
        }
    }

    /// Whether the mask operand `op` of a select has the same bit in every lane
    /// of the group.
    fn mask(&mut self, inst: &crate::ir::Inst, op: &Operand) -> bool {
        match *op {
            Operand::Scalar { code: NULL, .. } => true,
            Operand::Scalar { code, .. } => {
                let Some(mv) = inst.read(Reg::S(code)) else { return false };
                let Some(&mb) = self.u.masks.get(&mv) else { return false };
                self.bool_uniform(mb)
            }
            _ => false,
        }
    }

    /// Whether the lane bit `b` is the same in every lane: only `Atom::Uniform`
    /// atoms (a scalar compare of uniform values) and whole-mask constants.
    fn bool_uniform(&mut self, b: Bool) -> bool {
        self.u.bools.support(b).into_iter().all(|atom| match atom {
            Atom::Uniform(v) => self.value(v),
            Atom::Constant(k) => k == 0 || k == u64::MAX,
            _ => false,
        })
    }
}

/// Whether host block `dom` dominates every block of `blocks` in the graph
/// `succ` from `entry`.
pub(super) fn dominates_all(succ: &[Vec<usize>], entry: usize, dom: usize, blocks: &[usize]) -> bool {
    if dom == entry {
        return true;
    }
    let mut seen = vec![false; succ.len()];
    let mut stack = vec![entry];
    seen[entry] = true;
    while let Some(b) = stack.pop() {
        for &s in &succ[b] {
            if s != dom && !seen[s] {
                seen[s] = true;
                stack.push(s);
            }
        }
    }
    blocks.iter().all(|&b| b == dom || !seen.get(b).copied().unwrap_or(false))
}

/// What verify compares between the live (maxima) lowering and the exact
/// one of a program: the outputs' signatures and declared maxima, the
/// count calls and output writes, the wave size; and, of the exact one,
/// whether its count call dominates every output write in the host's own
/// block graph.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Shape {
    pub count_calls: u32,
    pub vertex_stores: u32,
    pub primitive_stores: u32,
    pub index_writes: u32,
    pub outputs: Vec<SigElement>,
    pub prims: Vec<SigElement>,
    pub max: (u32, u32),
    pub wave: Option<u32>,
    /// Exact form: the call dominates every write (`true` for the maxima form, whose call is
    /// in the entry block).
    pub dominated: bool,
}

/// Mesh programs lowered under the switch, by class: `exact` or the reason
/// the plan failed.
static CLASSES: Mutex<BTreeMap<&'static str, u64>> = Mutex::new(BTreeMap::new());
/// Verify: programs whose two forms were compared, and those that differed.
static SHAPES: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// Verify: the first programs that differed (hashes), for the summary.
static MISMATCHED: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// Counts one lowered mesh program in `class`.
pub(super) fn tally(class: &'static str) {
    *CLASSES.lock().unwrap_or_else(|e| e.into_inner()).entry(class).or_insert(0) += 1;
}

/// Counts one comparison of verify's two forms.
pub(super) fn tally_shape(same: bool, hash: u64) {
    SHAPES[0].fetch_add(1, Relaxed);
    if !same {
        SHAPES[1].fetch_add(1, Relaxed);
        let mut m = MISMATCHED.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() < 8 {
            m.push(hash);
        }
    }
}

/// Counts one mesh program in `class`, and says its report line. This crate
/// logs to standard error (as `emit::sites::note`'s `RT-HOST` lines do):
/// a line per mesh program lowered with the switch on.
pub(super) fn reported(hash: u64, class: &'static str, max: (u32, u32), plan: Option<(usize, u32, u32)>) {
    match plan {
        Some((block, vertices, primitives)) => eprintln!(
            "MESH-COUNTS {hash:016x}: class=exact call_block={block} plan_vertices=v{vertices} \
             plan_primitives=v{primitives} declared={}x{} (LARP_MESH_EXACT=report; the maxima stay live)",
            max.0, max.1
        ),
        None => eprintln!(
            "MESH-COUNTS {hash:016x}: class={class} declared={}x{} (LARP_MESH_EXACT=report; the maxima stay live, no count plan)",
            max.0, max.1
        ),
    }
}

/// The translation-time tally as one line (`None` with the effective mode
/// off: the switch unset, or its binder missing), mesh programs lowered this
/// run (a translation served from the shader cache is not lowered and not
/// counted) by class, and in verify the comparisons of the two forms. The
/// host prints it at INFO when it changes (`larp-gpu`'s `meshreport`); the
/// log also carries the per-program `MESH-COUNTS` lines in report mode.
pub fn summary() -> Option<String> {
    let mode = mesh_exact();
    if mode == MeshExact::Off {
        return None;
    }
    let classes = CLASSES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let total: u64 = classes.values().sum();
    let exact = classes.get("exact").copied().unwrap_or(0);
    let pct = if total == 0 { 0.0 } else { 100.0 * exact as f64 / total as f64 };
    let fallback: Vec<String> =
        classes.iter().filter(|(k, _)| **k != "exact").map(|(k, n)| format!("{k}={n}")).collect();
    let mut line = format!(
        "mesh exact (LARP_MESH_EXACT={}): mesh programs lowered this run {total}: exact {exact} ({pct:.1} %), \
         fallback {} [{}]",
        mode.name(),
        total - exact,
        fallback.join(", ")
    );
    if mode == MeshExact::Verify {
        let mismatched = MISMATCHED.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let list: Vec<String> = mismatched.iter().map(|h| format!("{h:016x}")).collect();
        line.push_str(&format!(
            "; forms compared {}, shape_mismatch {} (must be 0){}",
            SHAPES[0].load(Relaxed),
            SHAPES[1].load(Relaxed),
            if list.is_empty() { String::new() } else { format!(" e.g. {}", list.join(" ")) }
        ));
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::{MeshExact, parse};

    #[test]
    fn the_switch_parses_with_off_default() {
        assert_eq!(parse(None).0, MeshExact::Off);
        assert_eq!(parse(Some("")).0, MeshExact::Off);
        assert_eq!(parse(Some("0")).0, MeshExact::Off);
        assert_eq!(parse(Some("off")).0, MeshExact::Off);
        assert_eq!(parse(Some(" Report ")).0, MeshExact::Report);
        assert_eq!(parse(Some("verify")).0, MeshExact::Verify);
        assert_eq!(parse(Some("1")).0, MeshExact::Live);
        assert_eq!(parse(Some(" on ")).0, MeshExact::Live);
        // `live` is not one of upstream's words either; unknown values are
        // named and stay off.
        for unsupported in ["live", "yes"] {
            let (mode, unknown) = parse(Some(unsupported));
            assert_eq!(mode, MeshExact::Off, "{unsupported:?}");
            assert_eq!(unknown.as_deref(), Some(unsupported), "{unsupported:?}");
        }
    }

    #[test]
    fn the_report_buffer_slot_is_past_the_refused_write_counter() {
        use super::super::shader::{heap_view_slot, loop_report_slot, mesh_report_slot, refused_write_slot};
        assert_eq!(loop_report_slot(), heap_view_slot() + 1);
        assert_eq!(refused_write_slot(), loop_report_slot() + 1);
        assert_eq!(mesh_report_slot(), refused_write_slot() + 1);
        assert_ne!(mesh_report_slot(), refused_write_slot());
    }

    /// A missing binder fails the switch closed: every mode reads as off
    /// (the fail-safe), while a bound binder or no host having said keeps
    /// the mode as the switch set it.
    #[test]
    fn a_missing_binder_fails_the_switch_closed() {
        use super::{MeshExact, MeshReportBinder, effective};
        for mode in [MeshExact::Off, MeshExact::Report, MeshExact::Verify, MeshExact::Live] {
            assert_eq!(effective(mode, MeshReportBinder::Missing), MeshExact::Off, "{mode:?} with a missing binder");
            assert_eq!(effective(mode, MeshReportBinder::Bound), mode, "{mode:?} with the binder bound");
            assert_eq!(effective(mode, MeshReportBinder::Unknown), mode, "{mode:?} with no host having said");
        }
    }

    #[test]
    fn the_binder_state_round_trips() {
        use super::{MeshReportBinder, mesh_report_binder, set_mesh_report_binder};
        set_mesh_report_binder(MeshReportBinder::Missing);
        assert_eq!(mesh_report_binder(), MeshReportBinder::Missing);
        set_mesh_report_binder(MeshReportBinder::Bound);
        assert_eq!(mesh_report_binder(), MeshReportBinder::Bound);
        set_mesh_report_binder(MeshReportBinder::Unknown);
        assert_eq!(mesh_report_binder(), MeshReportBinder::Unknown);
    }
}
