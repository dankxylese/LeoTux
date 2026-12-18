//! `LARP_MESH_EXACT`: a mesh program's own vertex and primitive counts instead
//! of the declared maxima — report mode only in this tree.
//!
//! The console program sends its counts from thread 0 in one allocation
//! request (`s_sendmsg` 9, `m0 = vertices | primitives << 12`), inside a
//! branch only thread 0 takes; DXIL wants one `setMeshOutputCounts` that
//! dominates every output write, with the same values in every thread. The
//! two count values are made in the block before that branch, which every
//! lane runs ([`plan`]): the exact form's call would go at that block's exit.
//! Upstream larp-amd 4.7 (`5414ec2`, `LARP_MESH_EXACT`) lowers that call and
//! the culls it needs; this tree keeps the declared maxima (lower.rs's
//! `mesh_prologue`) and only reports.
//!
//! Modes (unset, `0`, `off`: off; `report`: on, report only; any other value
//! — upstream's `1`/`on`/`live` and `verify` — is not supported here: off,
//! named once on standard error by [`mesh_exact_setting`], and it keys as off
//! because the cache key hashes the effective mode, not the raw value):
//! - `report`: the maxima stay live and no emitted code changes. Each mesh
//!   program lowered writes one `MESH-COUNTS <hash>: ...` line to standard
//!   error (this crate has no tracing) with the declared maxima it was
//!   lowered with and whether its own counts hold a plan (`exact`, with the
//!   block the count call would go at and the two IR values) or why not
//!   ([`plan`]'s reason, the class the fallbacks are tallied by). A
//!   translation served from the shader cache is not lowered and not counted.
//!
//! The plan's conditions are conservative: a program whose counts it cannot
//! prove must keep the maxima, since a wrong count is missing geometry.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex;

use crate::gfx10::{Fields, Operand};
use crate::ir::{Exit, M0, Program, Reg, Value};

/// The mode of [`mesh_exact`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshExact {
    Off,
    Report,
}

impl MeshExact {
    /// The switch's value for this mode.
    pub fn name(self) -> &'static str {
        match self {
            MeshExact::Off => "0",
            MeshExact::Report => "report",
        }
    }
}

/// The mode of a switch value (`None`: unset -> OFF in this tree; upstream
/// defaults to its exact form, which this tree does not lower yet); the
/// second is the value when it is none of the known ones (then off).
fn parse(v: Option<&str>) -> (MeshExact, Option<String>) {
    let Some(v) = v else {
        return (MeshExact::Off, None);
    };
    let v = v.trim().to_ascii_lowercase();
    match v.as_str() {
        "" | "0" | "off" => (MeshExact::Off, None),
        "report" => (MeshExact::Report, None),
        // The exact form (`1`/`on`/`live`) and verify are upstream's; this
        // tree reports only, so they stay off (named as unsupported).
        _ => (MeshExact::Off, Some(v)),
    }
}

/// The switch as set (`LARP_MESH_EXACT`), and the value it was set to when
/// that is none of the known ones (then off). An unsupported value is said
/// once on standard error when the switch is first read (`LARP_MESH_EXACT=1`
/// is upstream's exact form, which this tree does not lower).
pub fn mesh_exact_setting() -> (MeshExact, Option<&'static str>) {
    static SET: std::sync::OnceLock<(MeshExact, Option<&'static str>)> = std::sync::OnceLock::new();
    *SET.get_or_init(|| {
        let v = std::env::var_os("LARP_MESH_EXACT");
        let (mode, unknown) = parse(v.as_ref().map(|v| v.to_string_lossy()).as_deref());
        if let Some(ref u) = unknown {
            eprintln!(
                "MESH-COUNTS: LARP_MESH_EXACT={u} is not supported in this tree (only `report`; unset, 0, off is off); off"
            );
        }
        (mode, unknown.map(|u| &*Box::leak(u.into_boxed_str())))
    })
}

/// The mode translations run in: `LARP_MESH_EXACT` (part of the shader
/// cache's key, `crate::SWITCHES`, as the effective mode this returns: the
/// raw value does not key).
pub fn mesh_exact() -> MeshExact {
    mesh_exact_setting().0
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

/// The count plan of mesh program `p` whose exports lie in `export_blocks`,
/// or why there is none (the fallback class the maxima form is tallied by).
pub(super) fn plan(p: &Program, export_blocks: &HashSet<usize>, alloc_req: u16) -> Result<Plan, &'static str> {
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

/// Mesh programs lowered under the switch, by class: `exact` or the reason
/// the plan failed.
static CLASSES: Mutex<BTreeMap<&'static str, u64>> = Mutex::new(BTreeMap::new());

/// Counts one mesh program in `class`, and says its report line. This crate
/// logs to standard error (as `emit::sites::note`'s `RT-HOST` lines do):
/// a line per mesh program lowered with the switch on.
pub(super) fn reported(hash: u64, class: &'static str, max: (u32, u32), plan: Option<(usize, u32, u32)>) {
    *CLASSES.lock().unwrap_or_else(|e| e.into_inner()).entry(class).or_insert(0) += 1;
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

/// The translation-time tally as one line (`None` with the switch off): mesh
/// programs lowered this run (a translation served from the shader cache is
/// not lowered and not counted) by class, the declared maxima form either way.
/// Upstream's export as well; **no caller in this tree prints it** (no caller
/// there either): the log carries the per-program `MESH-COUNTS` lines, and a
/// caller of this helper gets the tally.
pub fn summary() -> Option<String> {
    let mode = mesh_exact_setting().0;
    if mode == MeshExact::Off {
        return None;
    }
    let classes = CLASSES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let total: u64 = classes.values().sum();
    let exact = classes.get("exact").copied().unwrap_or(0);
    let pct = if total == 0 { 0.0 } else { 100.0 * exact as f64 / total as f64 };
    let fallback: Vec<String> =
        classes.iter().filter(|(k, _)| **k != "exact").map(|(k, n)| format!("{k}={n}")).collect();
    Some(format!(
        "mesh exact (LARP_MESH_EXACT={}, report only): mesh programs lowered this run {total}: exact {exact} ({pct:.1} %), \
         fallback {} [{}]",
        mode.name(),
        total - exact,
        fallback.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::{MeshExact, parse};

    #[test]
    fn the_switch_parses_report_only_with_off_default() {
        assert_eq!(parse(None).0, MeshExact::Off);
        assert_eq!(parse(Some("")).0, MeshExact::Off);
        assert_eq!(parse(Some("0")).0, MeshExact::Off);
        assert_eq!(parse(Some("off")).0, MeshExact::Off);
        assert_eq!(parse(Some(" Report ")).0, MeshExact::Report);
        // Upstream's exact and verify modes are not lowered here: off, named.
        for unsupported in ["1", "on", "live", "verify", "yes"] {
            let (mode, unknown) = parse(Some(unsupported));
            assert_eq!(mode, MeshExact::Off, "{unsupported:?}");
            assert_eq!(unknown.as_deref(), Some(unsupported), "{unsupported:?}");
        }
    }
}
