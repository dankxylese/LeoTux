//! Mesh memory fence pruning (the mesh half of upstream d77e3a67, #222).
//!
//! The same-block widening of read-only raw SRV loads from that commit is
//! not ported here: it is built on the `coalesce_raw_loads` pass
//! (`CoalesceHandle`, `coalesce_handle_kind`, `decompose_raw_offset`,
//! `cuts_segment`, `known_align`, `srv_load`) which this tree does not
//! have (base 645cc19 plus delta). Only `pass_barrier` runs.

use super::*;

const BARRIER_SYNC: u32 = 1;
const UAV: u32 = 2 | 4;
const TGSM: u32 = 8;

impl Module {
    fn is_tgsm(&self, ptr: V) -> bool {
        matches!(self.types[self.type_of(ptr).0 as usize], TypeDef::Ptr(_, 3))
    }

    // Include reads too: a write following a sync must not race an earlier
    // read. Unknown effects conservatively keep both classes of fence.
    fn mesh_access(&self, id: u32, effects: &[Effect]) -> u32 {
        match &self.insts[id as usize].op {
            Op::Load(p) | Op::Store(p, _) | Op::AtomicRmw(_, p, _) | Op::CmpXchg(p, _, _) => {
                if self.is_tgsm(*p) {
                    TGSM
                } else if self.class(effects, id) == Effect::Pure {
                    0
                } else {
                    UAV | TGSM
                }
            }
            Op::Call(f, args) => {
                let name = self.funcs[*f as usize].name.as_str();
                match name {
                    "dx.op.barrier"
                    | "dx.op.setMeshOutputCounts"
                    | "dx.op.emitIndices"
                    | "dx.op.storeVertexOutput.f32"
                    | "dx.op.storeVertexOutput.i32"
                    | "dx.op.storePrimitiveOutput.f32"
                    | "dx.op.storePrimitiveOutput.i32" => 0,
                    _ if name.starts_with("dx.op.atomic")
                        || name.starts_with("dx.op.rawBufferStore.")
                        || name.starts_with("dx.op.bufferStore.")
                        || name.starts_with("dx.op.textureStore.") =>
                    {
                        UAV
                    }
                    _ => match effects[*f as usize] {
                        Effect::Pure | Effect::Lanes => 0,
                        Effect::Reads if args.get(1).is_some_and(|&h| self.read_only_handle(h)) => {
                            0
                        }
                        Effect::Reads => UAV,
                        Effect::Writes => UAV | TGSM,
                    },
                }
            }
            _ => 0,
        }
    }

    /// Keep mesh rendezvous (including those around setMeshOutputCounts).
    /// A fence is redundant only when no path to it accesses that memory.
    pub(super) fn pass_barrier(&mut self) -> bool {
        let Some(&barrier) = self.func_ids.get("dx.op.barrier") else {
            return false;
        };
        let effects = self.effects();
        let reached = self.reached();
        let mut incoming = vec![0; self.blocks.len()];
        let mut outgoing = vec![0; self.blocks.len()];
        let mut work = Vec::new();
        for (b, block) in self.blocks.iter().enumerate() {
            if reached[b] {
                for &id in &block.body {
                    outgoing[b] |= self.mesh_access(id, &effects);
                }
                if outgoing[b] != 0 {
                    work.push(b);
                }
            }
        }
        // A back edge can bring a later access to the first barrier in
        // a loop. Each outgoing bit can enter the worklist only once.
        while let Some(b) = work.pop() {
            for &next in successors(self.blocks[b].term).iter() {
                incoming[next] |= outgoing[b];
                if incoming[next] & !outgoing[next] != 0 {
                    outgoing[next] |= incoming[next];
                    work.push(next);
                }
            }
        }
        let mut changed = false;
        for (b, mut seen) in incoming.into_iter().enumerate() {
            if !reached[b] {
                continue;
            }
            let mut remove = Vec::new();
            for pos in 0..self.blocks[b].body.len() {
                let id = self.blocks[b].body[pos];
                let op = &self.insts[id as usize].op;
                if let Op::Call(f, args) = op
                    && *f == barrier
                    && args.len() == 2
                    && self.int_k(args[0]) == Some((32, 80))
                    && let Some((32, mode @ 1..=15)) = self.int_k(args[1])
                {
                    let mode = mode as u32;
                    let keep = mode & (BARRIER_SYNC | seen);
                    // DXIL requires a memory fence with execution sync.
                    if keep == mode || keep == BARRIER_SYNC {
                        continue;
                    }
                    if keep == 0 {
                        remove.push(id);
                    } else {
                        let flags = self.i32(keep);
                        if let Op::Call(_, args) = &mut self.insts[id as usize].op {
                            args[1] = flags;
                        }
                    }
                    changed = true;
                } else {
                    seen |= self.mesh_access(id, &effects);
                }
            }
            if !remove.is_empty() {
                self.blocks[b].body.retain(|id| !remove.contains(id));
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emit::shader::Shader;

    fn shared(s: &mut Shader) -> V {
        s.lds_dwords = 16;
        let lds = s.lds();
        let zero = s.m.i32(0);
        s.m.element(s.entry, lds, zero)
    }

    fn barrier(s: &mut Shader, mode: u32) -> V {
        let flags = s.m.i32(mode);
        s.op(
            s.entry,
            "barrier",
            Attr::NoDuplicate,
            s.t.void,
            80,
            &[flags],
        )
    }

    fn store_uav(s: &mut Shader, b: usize, v: V) {
        let h = s.root_uav_handle(0);
        let zero = s.m.i32(0);
        let undef = s.m.undef(s.t.i32);
        let mask = s.m.i8(1);
        let align = s.m.i32(4);
        s.op(
            b,
            "rawBufferStore.i32",
            Attr::NoUnwind,
            s.t.void,
            140,
            &[h, zero, undef, v, undef, undef, undef, mask, align],
        );
    }

    fn args(m: &Module, v: V) -> &[V] {
        let V::Inst(i) = v else {
            panic!("expected instruction, got {v:?}")
        };
        let Op::Call(_, args) = &m.insts[i as usize].op else {
            panic!("expected call {i}")
        };
        args
    }

    #[test]
    fn mesh_keeps_sync_and_fences_only_the_memory_in_use() {
        for (lds, uav, expected) in [(true, false, 9), (false, true, 3), (true, true, 11)] {
            let mut s = Shader::new(false);
            let b = s.entry;
            let one = s.m.i32(1);
            if lds {
                let ptr = shared(&mut s);
                s.m.store(b, ptr, one);
            }
            if uav {
                store_uav(&mut s, b, one);
            }
            let bar = barrier(&mut s, 11);
            store_uav(&mut s, b, one);
            s.m.terminate(b, Term::Ret);
            s.m.pass_barrier();
            assert_eq!(s.m.int_k(args(&s.m, bar)[1]), Some((32, expected)));
            assert_eq!(s.m.blocks.len(), 1);
        }
    }

    #[test]
    fn mesh_retains_loop_carried_writes_and_never_emits_sync_alone() {
        for back_edge in [false, true] {
            let mut s = Shader::new(false);
            let b = s.entry;
            let ptr = shared(&mut s);
            let one = s.m.i32(1);
            s.m.store(b, ptr, one);
            let bar = barrier(&mut s, 11);
            let tail = s.m.new_block();
            s.m.terminate(b, Term::Br(tail));
            store_uav(&mut s, tail, one);
            s.m.terminate(tail, if back_edge { Term::Br(b) } else { Term::Ret });
            s.m.pass_barrier();
            assert_eq!(
                s.m.int_k(args(&s.m, bar)[1]),
                Some((32, if back_edge { 11 } else { 9 }))
            );
            assert_eq!(s.m.blocks.len(), 2);
        }
        let mut s = Shader::new(false);
        let bar = barrier(&mut s, 9);
        let redundant = barrier(&mut s, 2);
        s.m.terminate(s.entry, Term::Ret);
        s.m.pass_barrier();
        assert_eq!(s.m.int_k(args(&s.m, bar)[1]), Some((32, 9)));
        assert!(
            s.m.blocks[s.entry]
                .body
                .iter()
                .all(|&id| V::Inst(id) != redundant)
        );
    }

    #[test]
    fn shader_d2_is_read_and_always_acts_as_off() {
        // The words are still parsed (`shader_d2_requested` names the ignored
        // request for the host's one-shot warning)...
        assert!(crate::emit::parse_shader_d2(Some("1")));
        assert!(crate::emit::parse_shader_d2(Some(" ON ")));
        assert!(crate::emit::parse_shader_d2(Some("true")));
        assert!(!crate::emit::parse_shader_d2(Some("0")));
        assert!(!crate::emit::parse_shader_d2(Some("")));
        assert!(!crate::emit::parse_shader_d2(Some("maybe")));
        assert!(!crate::emit::parse_shader_d2(None));
        // ...but the effective state is off whatever LOADS or the switch say:
        // the ported mesh half cannot fire on this tree's mesh barriers (mode
        // 9) and the raw-SRV widening half is not ported.
        crate::emit::with_shader_opt(crate::emit::bitcode::opt::LOADS, || {
            assert!(!crate::emit::shader_d2(), "D2 stays off under LOADS");
        });
        crate::emit::with_shader_opt(crate::emit::bitcode::opt::ALL, || {
            assert!(!crate::emit::shader_d2(), "D2 stays off under every pass");
        });
        assert!(!crate::emit::shader_d2(), "D2 is off by default and inert");
        if std::env::var_os("LARP_SHADER_D2").is_none() {
            assert!(!crate::emit::shader_d2_requested());
        }
    }

    /// The shape every title mesh program's barrier has: mode 9 (`1 | 8`).
    /// `pass_barrier` must leave it exactly as it is — with TGSM accesses
    /// before it, with none at all, and with a UAV access before it.
    #[test]
    fn mode_nine_mesh_barriers_are_never_changed() {
        for (lds, uav) in [(true, false), (false, false), (false, true), (true, true)] {
            let mut s = Shader::new(false);
            let b = s.entry;
            let one = s.m.i32(1);
            if lds {
                let ptr = shared(&mut s);
                s.m.store(b, ptr, one);
            }
            if uav {
                store_uav(&mut s, b, one);
            }
            let bar = barrier(&mut s, 9);
            s.m.terminate(b, Term::Ret);
            s.m.pass_barrier();
            assert_eq!(
                s.m.int_k(args(&s.m, bar)[1]),
                Some((32, 9)),
                "lds={lds} uav={uav}: a mode-9 barrier must keep its mode"
            );
            assert!(
                s.m.blocks[b].body.iter().any(|&id| V::Inst(id) == bar),
                "lds={lds} uav={uav}: a mode-9 barrier must not be removed"
            );
        }
    }

    /// `optimise_shader`'s `d2` argument still gates `pass_barrier` on mesh
    /// programs; production passes [`crate::emit::shader_d2`], which is
    /// constant false here, so this exercises the pass itself.
    #[test]
    fn optimise_shader_prunes_mesh_barriers_only_for_mesh_and_d2() {
        for (mesh, d2, pruned) in [(true, true, true), (true, false, false), (false, true, false)] {
            let mut s = Shader::new(false);
            let b = s.entry;
            let ptr = shared(&mut s);
            let one = s.m.i32(1);
            s.m.store(b, ptr, one);
            let bar = barrier(&mut s, 11);
            s.m.terminate(b, Term::Ret);
            s.m.optimise_shader(crate::emit::bitcode::opt::LOADS, mesh, d2);
            let kept = s.m.int_k(args(&s.m, bar)[1]) == Some((32, 11));
            assert_eq!(!kept, pruned, "mesh={mesh} d2={d2}");
        }
    }
}
