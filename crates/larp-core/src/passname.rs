//! What a heavy draw pass is, from its numbers: the body of the
//! `LARP_PASS_NAME` line.
//!
//! The layer's card-times line names a draw by its programs
//! (`draws: vertex <hash> + pixel <hash> <ms>`), and a program hash is all
//! it is: nothing on disk says what the pass draws, into what, or how. This
//! module turns the numbers the layer does hold — a draw's counts as it was
//! recorded, and the pipeline's formats — into one readable line, so a
//! reader can say what the pass is: a fullscreen triangle or geometry,
//! alpha-tested or opaque, multisampled or not.
//!
//! Nothing here touches a device: [`Drawn`] is what the draw asked for,
//! [`Formats`] is what the pipeline writes into, [`Pass`] sums the draws of
//! one program pair, and [`heaviest`] prints the most expensive of them.
//! `crates/larp-gpu` feeds it; the tests below are the line's contract.

/// The pipeline's formats were not recorded for its draws (the switch was
/// off when it was made): part of a pair's line where [`Formats`] would be.
pub const NOT_RECORDED: &str = "the pipeline's formats were not recorded";

/// One draw as the layer recorded it: the title's primitive topology and
/// what the record asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drawn {
    /// The title's primitive topology, by its `D3D12_PRIMITIVE_TOPOLOGY`
    /// number, as the title set it (the console's own topologies included:
    /// rectangles, quads, a line loop).
    pub topology: u32,
    /// What one record of the draw asks for.
    pub shape: Shape,
}

/// What one record of a draw asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Vertices, and instances (`DrawInstanced`).
    Vertices { count: u64, instances: u32 },
    /// Indices, and instances (`DrawIndexedInstanced`).
    Indices { count: u64, instances: u32 },
    /// `ExecuteIndirect`: the counts are in arguments on the card, which the
    /// layer does not read; `records` is how many records the execution was
    /// given (`None`: as many as the arguments' counter buffer says).
    Indirect { records: Option<u32> },
    /// A mesh dispatch (`DispatchMesh`): there are no vertices to count —
    /// the geometry is made on the card from the groups asked for.
    Mesh { groups: u32 },
}

/// The draws of one program pair since the last report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    /// Draws, over every kind.
    pub draws: u32,
    /// Indexed draws, and the indices they drew.
    pub indexed_draws: u32,
    pub indices: u64,
    /// Draws that were not indexed, and the vertices they drew.
    pub vertex_draws: u32,
    pub vertices: u64,
    /// Instances, over all draws.
    pub instances: u64,
    /// Indirect draws, and the most records one of them asked for (0: the
    /// arguments' own count, on the card).
    pub indirect_draws: u32,
    pub records: u32,
    /// Mesh dispatches, and the groups they asked for.
    pub mesh_dispatches: u32,
    pub groups: u64,
    /// The first topology seen, and whether another one came after it.
    pub topology: u32,
    pub other_topologies: bool,
}

impl Pass {
    /// Adds one draw of the pair.
    pub fn add(&mut self, drawn: Drawn) {
        if self.draws == 0 {
            self.topology = drawn.topology;
        } else if drawn.topology != self.topology {
            self.other_topologies = true;
        }
        self.draws = self.draws.saturating_add(1);
        match drawn.shape {
            Shape::Vertices { count, instances } => {
                self.vertex_draws = self.vertex_draws.saturating_add(1);
                self.vertices = self.vertices.saturating_add(count);
                self.instances = self.instances.saturating_add(u64::from(instances));
            }
            Shape::Indices { count, instances } => {
                self.indexed_draws = self.indexed_draws.saturating_add(1);
                self.indices = self.indices.saturating_add(count);
                self.instances = self.instances.saturating_add(u64::from(instances));
            }
            Shape::Indirect { records } => {
                self.indirect_draws = self.indirect_draws.saturating_add(1);
                self.records = self.records.max(records.unwrap_or(0));
            }
            Shape::Mesh { groups } => {
                self.mesh_dispatches = self.mesh_dispatches.saturating_add(1);
                self.groups = self.groups.saturating_add(u64::from(groups));
            }
        }
    }

    /// Adds another pass of the same pair to this one: its draws, its kinds
    /// and its topology (kept as the first of them, and noted if they differ).
    pub fn merge(&mut self, other: &Pass) {
        if other.draws == 0 {
            return;
        }
        if self.draws == 0 {
            self.topology = other.topology;
        } else if other.topology != self.topology {
            self.other_topologies = true;
        }
        self.draws = self.draws.saturating_add(other.draws);
        self.indexed_draws = self.indexed_draws.saturating_add(other.indexed_draws);
        self.indices = self.indices.saturating_add(other.indices);
        self.vertex_draws = self.vertex_draws.saturating_add(other.vertex_draws);
        self.vertices = self.vertices.saturating_add(other.vertices);
        self.instances = self.instances.saturating_add(other.instances);
        self.indirect_draws = self.indirect_draws.saturating_add(other.indirect_draws);
        self.records = self.records.max(other.records);
        self.mesh_dispatches = self.mesh_dispatches.saturating_add(other.mesh_dispatches);
        self.groups = self.groups.saturating_add(other.groups);
        self.other_topologies |= other.other_topologies;
    }
}

/// What a list's marks do with a draw's work, `LARP_PASS_NAME`'s decision
/// apart from the marks themselves, so that it can be tested without a device
/// and a command list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A mark of its own: the draw's counts start its tally.
    Take,
    /// The mark already open is this pipeline's: the draw's counts join that
    /// tally. One pipeline drawn many times on is one mark and many draws.
    Again,
    /// Nowhere: the list's marks are full, so no mark is taken and the key
    /// goes with it. The next draw of that pipeline must come back here
    /// rather than joining the last mark's tally, which is another
    /// pipeline's.
    Full,
    /// The key is the last mark's, but no tally of it is open any more (other
    /// work came between): there is nothing to add to, and no mark to take
    /// either.
    Nothing,
}

/// Where work of `key` goes among a list's marks, and the key the marks are
/// left holding. `last` is the key the marks hold (0: none), `room` whether
/// the list can take another mark, and `open` whether the last mark's tally
/// is this work's own. The key left is 0 whenever no mark stands for the
/// work, so that a key without a mark behind it cannot be matched again.
///
/// The rule under [`Ledger`], which is what keeps it true: a key is only ever
/// written by a mark being opened, or here to 0.
fn place(key: u64, last: u64, room: bool, open: bool) -> (Place, u64) {
    let place = if last != key {
        if room { Place::Take } else { Place::Full }
    } else if open {
        Place::Again
    } else {
        Place::Nothing
    };
    let holding = match place {
        Place::Full => 0,
        _ => key,
    };
    (place, holding)
}

/// The draws one mark holds (`LARP_PASS_NAME`): the pipeline's formats and the
/// counts of every draw the mark's stretch holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tally {
    /// The mark's place among the list's marks.
    pub mark: usize,
    /// The pipeline's formats ([`pipeline_text`]), made once for the pipeline
    /// and kept: two draws are one tally only when their formats are the same
    /// allocation.
    pub formats: &'static str,
    pub pass: Pass,
}

/// A list's marks, as the instrument's bookkeeping keeps them: the key the
/// marks end on, the marks themselves (the caller's own data for each), and
/// the draws each holds. `crates/larp-gpu`'s `cardzones` drives it — [`arrive`]
/// for the work as it is recorded, [`open`] for the mark that work needs — so
/// that the rule the counts rest on is here, in one place, and tested without
/// a device: **a key only ever names a mark that exists**, written when a mark
/// is opened and nowhere else ([`Self::arrive`] writes only 0, for work it
/// takes no mark for).
///
/// [`arrive`]: Self::arrive
/// [`open`]: Self::open
pub struct Ledger<M> {
    /// The key of the mark the list's marks end on (0: none).
    key: u64,
    /// How many marks the list can take.
    limit: u32,
    marks: Vec<M>,
    tallies: Vec<Tally>,
}

impl<M> Ledger<M> {
    /// A ledger for a list that can take `limit` marks.
    pub fn new(limit: u32) -> Self {
        Ledger { key: 0, limit: limit.max(1), marks: Vec::new(), tallies: Vec::new() }
    }

    /// The key the marks end on (0: none): what the next work is compared
    /// against.
    pub fn key(&self) -> u64 {
        self.key
    }

    /// The marks, in the order they were opened.
    pub fn marks(&self) -> &[M] {
        &self.marks
    }

    /// The marks taken.
    pub fn taken(&self) -> u32 {
        self.marks.len() as u32
    }

    /// The marks the list can take.
    pub fn limit(&self) -> u32 {
        self.limit
    }

    /// The draws of the marks that are a draw's, in the order of their marks.
    pub fn tallies(&self) -> &[Tally] {
        &self.tallies
    }

    /// Work of `key` arrived, with the formats and the counts it draws when it
    /// is a draw's. A draw of the mark already open adds its counts to that
    /// mark's tally — the mark's stretch holds it too — and a list that is
    /// full is answered [`Place::Full`], with the key dropped so that the next
    /// draw of that pipeline comes back here rather than into the tally of a
    /// mark which is another pipeline's. A mark of its own is left to
    /// [`Self::open`]: the key is not written until that mark exists.
    pub fn arrive(&mut self, key: u64, formats: Option<&'static str>, drawn: Option<Drawn>) -> Place {
        let last = self.marks.len().wrapping_sub(1);
        let mut open = false;
        if let (Some(formats), Some(drawn)) = (formats, drawn)
            && let Some(tally) = self
                .tallies
                .last_mut()
                .filter(|tally| tally.mark == last && tally.formats.as_ptr() == formats.as_ptr())
        {
            tally.pass.add(drawn);
            open = true;
        }
        let (place, holding) = place(key, self.key, self.taken() < self.limit, open);
        if place != Place::Take {
            self.key = holding;
        }
        place
    }

    /// Opens a mark for work of `key`: the caller's data for it, the key the
    /// marks now end on, and — for a draw's mark — the tally the draw that
    /// opened it starts.
    pub fn open(&mut self, key: u64, mark: M, formats: Option<&'static str>, drawn: Option<Drawn>) {
        let at = self.marks.len();
        self.marks.push(mark);
        self.key = key;
        if let (Some(formats), Some(drawn)) = (formats, drawn) {
            let mut pass = Pass::default();
            pass.add(drawn);
            self.tallies.push(Tally { mark: at, formats, pass });
        }
    }

    /// For a list taken into use again: its marks, their tallies and the key
    /// are dropped.
    pub fn reset(&mut self) {
        self.marks.clear();
        self.tallies.clear();
        self.key = 0;
    }
}

/// A render target of a pipeline, as [`Formats`] takes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// The target's format, by its `DXGI_FORMAT` number.
    pub format: u32,
    /// The write mask the pipeline gives it.
    pub write_mask: u8,
    /// Blending, if the pipeline enables it for this target.
    pub blend: Option<Blend>,
}

/// A target's blending: the factors and operations, by their
/// `D3D12_BLEND`/`D3D12_BLEND_OP` numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Blend {
    pub src: u32,
    pub dst: u32,
    pub op: u32,
    pub op_alpha: u32,
}

/// A pipeline's depth and rasteriser state, as the layer parsed it from the
/// title's stream: the depth test and write, depth bounds, culling, and the
/// depth bias and clip (`D3D12_DEPTH_STENCIL_DESC`,
/// `D3D12_DEPTH_STENCIL_DESC1` and `D3D12_RASTERIZER_DESC` numbers). The
/// default is the layer's (`GraphicsState::default`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthState {
    /// `DepthEnable`.
    pub depth_enable: bool,
    /// `DepthWriteMask`: 0 zero, 1 all.
    pub depth_write_mask: u32,
    /// `DepthFunc`: a `D3D12_COMPARISON_FUNC` number.
    pub depth_func: u32,
    /// `DepthBoundsTestEnable`.
    pub depth_bounds: bool,
    /// `CullMode`: 1 none, 2 front, 3 back.
    pub cull_mode: u32,
    /// `DepthBias`, an integer.
    pub depth_bias: i32,
    /// `DepthBiasClamp`.
    pub depth_bias_clamp: f32,
    /// `SlopeScaledDepthBias`.
    pub slope_scaled_depth_bias: f32,
    /// `DepthClipEnable`.
    pub depth_clip: bool,
}

impl Default for DepthState {
    fn default() -> Self {
        DepthState {
            depth_enable: true,
            depth_write_mask: 1,
            depth_func: 2,
            depth_bounds: false,
            cull_mode: 3,
            depth_bias: 0,
            depth_bias_clamp: 0.0,
            slope_scaled_depth_bias: 0.0,
            depth_clip: true,
        }
    }
}

/// What a pipeline writes into and how: the formats half of a pair's line.
#[derive(Clone, Debug)]
pub struct Formats<'a> {
    /// The pipeline's `D3D12_PRIMITIVE_TOPOLOGY_TYPE`, by number.
    pub topology_type: u32,
    /// Every render target, in the pipeline's order.
    pub targets: &'a [Target],
    /// The depth (and stencil) format, by its `DXGI_FORMAT` number; 0 for
    /// none.
    pub depth: u32,
    /// The sample count.
    pub samples: u32,
    /// The depth and rasteriser state (`LARP_PASS_NAME`'s shadow-state
    /// clause).
    pub state: DepthState,
    /// The pipeline's key: the name its created state is filed under.
    pub key: &'a str,
}

/// One program pair's line input: what it is, what it draws, and what it
/// costs.
#[derive(Clone, Debug)]
pub struct Pair<'a> {
    /// The pair's name: the draws, their programs ([`crate::passname`]'s
    /// caller names them).
    pub name: &'a str,
    /// The pipeline's formats ([`pipeline_text`]), or [`NOT_RECORDED`].
    pub formats: &'a str,
    pub pass: Pass,
    /// The card's time in the pair's draws, in milliseconds a frame.
    pub ms: f64,
}

/// A format's name, or `None` for one this does not name.
pub fn format_name(format: u32) -> Option<&'static str> {
    Some(match format {
        0 => return None,
        2 => "R32G32B32A32_FLOAT",
        3 => "R32G32B32A32_UINT",
        10 => "R16G16B16A16_FLOAT",
        11 => "R16G16B16A16_UNORM",
        16 => "R32G32_FLOAT",
        20 => "D32_FLOAT_S8X24_UINT",
        24 => "R10G10B10A2_UNORM",
        26 => "R11G11B10_FLOAT",
        28 => "R8G8B8A8_UNORM",
        29 => "R8G8B8A8_UNORM_SRGB",
        30 => "R8G8B8A8_UINT",
        34 => "R16G16_FLOAT",
        35 => "R16G16_UNORM",
        40 => "D32_FLOAT",
        41 => "R32_FLOAT",
        42 => "R32_UINT",
        45 => "D24_UNORM_S8_UINT",
        55 => "D16_UNORM",
        61 => "R8_UNORM",
        62 => "R8_UINT",
        87 => "B8G8R8A8_UNORM",
        _ => return None,
    })
}

/// A primitive topology's name, or `None` for one this does not name. The
/// console's own topologies are named as the layer reads them.
pub fn topology_name(topology: u32) -> Option<&'static str> {
    Some(match topology {
        1 => "point list",
        2 => "line list",
        3 => "line strip",
        4 => "triangle list",
        5 => "triangle strip",
        6 => "triangle fan",
        10 => "line list with adjacency",
        11 => "line strip with adjacency",
        12 => "triangle list with adjacency",
        13 => "triangle strip with adjacency",
        17 => "rectangles",
        18 => "line loop",
        19 => "quads",
        20 => "quad strip",
        _ => return None,
    })
}

/// A pipeline's topology type's name, or `None` for one this does not name.
pub fn topology_type_name(topology: u32) -> Option<&'static str> {
    Some(match topology {
        1 => "point",
        2 => "line",
        3 => "triangle",
        4 => "patch",
        _ => return None,
    })
}

/// A blend operation's name, or `None` for one this does not name.
pub fn blend_op_name(op: u32) -> Option<&'static str> {
    Some(match op {
        1 => "add",
        2 => "subtract",
        3 => "reverse subtract",
        4 => "min",
        5 => "max",
        _ => return None,
    })
}

/// A depth comparison function's name, or `None` for one this does not name.
pub fn depth_func_name(func: u32) -> Option<&'static str> {
    Some(match func {
        1 => "never",
        2 => "less",
        3 => "equal",
        4 => "less_equal",
        5 => "greater",
        6 => "not_equal",
        7 => "greater_equal",
        8 => "always",
        _ => return None,
    })
}

/// A depth write mask's name, or `None` for one this does not name.
pub fn depth_write_mask_name(mask: u32) -> Option<&'static str> {
    Some(match mask {
        0 => "zero",
        1 => "all",
        _ => return None,
    })
}

/// A cull mode's name, or `None` for one this does not name.
pub fn cull_mode_name(cull: u32) -> Option<&'static str> {
    Some(match cull {
        1 => "none",
        2 => "front",
        3 => "back",
        _ => return None,
    })
}

/// A float as the line gives it: its shortest exact decimal, and zero
/// without a sign.
fn decimal(value: f32) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    format!("{value}")
}

/// A depth comparison function's name, or its number where this does not
/// name it.
fn depth_func_named(func: u32) -> String {
    depth_func_name(func).map_or_else(|| format!("{func}"), str::to_owned)
}

/// A depth write mask's name, or its number where this does not name it.
fn depth_write_mask_named(mask: u32) -> String {
    depth_write_mask_name(mask).map_or_else(|| format!("{mask}"), str::to_owned)
}

/// A cull mode's name, or its number where this does not name it.
fn cull_mode_named(cull: u32) -> String {
    cull_mode_name(cull).map_or_else(|| format!("{cull}"), str::to_owned)
}

/// A pipeline's depth and rasteriser state as a pair's line gives it: the
/// fixed short form of depth enable, write mask, comparison function and
/// cull mode, then — only where they are not the defaults — the depth bias
/// and slope, depth clip off, and depth bounds on.
pub fn depth_state_text(state: &DepthState) -> String {
    let mut text = format!(
        "depth {} write {} func {}, cull {}",
        if state.depth_enable { "on" } else { "off" },
        depth_write_mask_named(state.depth_write_mask),
        depth_func_named(state.depth_func),
        cull_mode_named(state.cull_mode)
    );
    if state.depth_bias != 0 || state.depth_bias_clamp != 0.0 || state.slope_scaled_depth_bias != 0.0 {
        text.push_str(&format!(
            ", bias {} clamp {} slope {}",
            state.depth_bias,
            decimal(state.depth_bias_clamp),
            decimal(state.slope_scaled_depth_bias)
        ));
    }
    if !state.depth_clip {
        text.push_str(", clip off");
    }
    if state.depth_bounds {
        text.push_str(", depth bounds on");
    }
    text
}

/// A format's name, or its number where this does not name it.
fn named(format: u32) -> String {
    format_name(format).map_or_else(|| format!("format {format}"), str::to_owned)
}

/// A blend operation's name, or its number where this does not name it
/// (blending off is `None`).
fn op_named(op: u32) -> String {
    blend_op_name(op).map_or_else(|| format!("{op}"), str::to_owned)
}

/// A topology's name, or its number where this does not name it.
fn topology_named(topology: u32) -> String {
    topology_name(topology).map_or_else(|| format!("{topology}"), str::to_owned)
}

/// A pipeline's formats as a pair's line gives them: every target with its
/// blend and write mask, the depth format, the sample count, the depth and
/// rasteriser state, and the key.
pub fn pipeline_text(formats: &Formats<'_>) -> String {
    let targets = if formats.targets.is_empty() {
        "targets none".to_owned()
    } else {
        let each: Vec<String> = formats
            .targets
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let blend = match &t.blend {
                    None => "blend off".to_owned(),
                    Some(b) => format!(
                        "blend on src {} dst {} op {} alpha-op {}",
                        b.src,
                        b.dst,
                        op_named(b.op),
                        op_named(b.op_alpha)
                    ),
                };
                format!("{i} {} {blend} mask {:#x}", named(t.format), t.write_mask)
            })
            .collect();
        format!("targets {}: {}", formats.targets.len(), each.join(", "))
    };
    let depth = match formats.depth {
        0 => "depth none".to_owned(),
        depth => format!("depth {}", named(depth)),
    };
    let kind = topology_type_name(formats.topology_type)
        .map_or_else(|| format!("type {}", formats.topology_type), |kind| format!("type {kind}"));
    format!(
        "{targets}; {depth}; {kind}; samples {}; {}; key {}",
        formats.samples.max(1),
        depth_state_text(&formats.state),
        formats.key
    )
}

/// A count a frame, rounded to a whole number: a draw's indices are whole.
fn a_frame(count: u64, frames: f64) -> u64 {
    (count as f64 / frames).round() as u64
}

/// A count a draw: the average over the draws that drew that kind of thing.
fn a_draw(count: u64, draws: u32) -> u64 {
    (count as f64 / f64::from(draws.max(1))).round() as u64
}

/// What a pair draws, a frame: its indices, its vertices, and plainly that
/// an indirect draw's counts are not knowable here rather than a zero.
fn counts(pass: &Pass, frames: f64) -> String {
    let mut clauses: Vec<String> = Vec::new();
    if pass.indexed_draws > 0 {
        clauses.push(format!(
            "{} indices a frame in {:.1} indexed draws ({} a draw)",
            a_frame(pass.indices, frames),
            f64::from(pass.indexed_draws) / frames,
            a_draw(pass.indices, pass.indexed_draws)
        ));
    }
    if pass.vertex_draws > 0 {
        clauses.push(format!(
            "{} vertices a frame in {:.1} draws ({} a draw)",
            a_frame(pass.vertices, frames),
            f64::from(pass.vertex_draws) / frames,
            a_draw(pass.vertices, pass.vertex_draws)
        ));
    }
    if pass.indirect_draws > 0 {
        let records = match pass.records {
            0 => "as many records as its arguments' counter there says".to_owned(),
            n => format!("up to {n} records each"),
        };
        clauses.push(format!(
            "counts not knowable for {:.1} indirect draws a frame (the arguments are on the card, {records})",
            f64::from(pass.indirect_draws) / frames
        ));
    }
    if pass.mesh_dispatches > 0 {
        clauses.push(format!(
            "{} groups a frame in {:.1} mesh dispatches ({} a dispatch)",
            a_frame(pass.groups, frames),
            f64::from(pass.mesh_dispatches) / frames,
            a_draw(pass.groups, pass.mesh_dispatches)
        ));
    }
    clauses.join(" and ")
}

/// One pair's line: its name, what it costs and draws, its topology, and
/// its pipeline's formats.
pub fn pair_text(pair: &Pair<'_>, frames: f64) -> String {
    let frames = if frames < 1.0 { 1.0 } else { frames };
    let pass = &pair.pass;
    let mut text = format!(
        "{} {:.3} ms a frame, {:.1} draws a frame",
        pair.name,
        pair.ms,
        f64::from(pass.draws) / frames
    );
    let counts = counts(pass, frames);
    if !counts.is_empty() {
        text.push_str(", ");
        text.push_str(&counts);
    }
    // A frame's instances are worth saying only where they are not the
    // draws themselves, and only where the draws said how many (an
    // indirect record's are on the card).
    if pass.instances != 0 && pass.instances != u64::from(pass.draws) {
        text.push_str(&format!(", {} instances a frame", a_frame(pass.instances, frames)));
    }
    text.push_str("; topology ");
    text.push_str(&topology_named(pass.topology));
    if pass.other_topologies {
        text.push_str(" (and others)");
    }
    text.push_str("; ");
    text.push_str(pair.formats);
    text
}

/// The heaviest `top` pairs' lines, heaviest first.
pub fn heaviest(mut pairs: Vec<Pair<'_>>, frames: f64, top: usize) -> Vec<String> {
    pairs.sort_by(|a, b| b.ms.total_cmp(&a.ms));
    pairs.iter().take(top).map(|pair| pair_text(pair, frames)).collect()
}

/// The indirect argument types of D3D12's `D3D12_INDIRECT_ARGUMENT_TYPE`
/// whose records this reads counts from: a draw, an indexed draw, and a
/// mesh dispatch (the title's indirect draws use these).
pub const INDIRECT_DRAW: u32 = 0;
pub const INDIRECT_INDEXED_DRAW: u32 = 1;
pub const INDIRECT_MESH_DISPATCH: u32 = 10;

/// What one indirect execution's argument records ask for, read from the
/// bytes at its arguments range (`LARP_PASS_COUNTS`). The counts are per
/// record, as D3D12's argument structures hold them: an index or vertex
/// count and an instance count, not multiplied together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IndirectCounts {
    /// Records that were read.
    pub records: u64,
    /// Indexed-draw records, and the indices they ask for (the sum of their
    /// index counts a record).
    pub indexed_records: u64,
    pub indices: u64,
    /// Draw records, and the vertices they ask for.
    pub vertex_records: u64,
    pub vertices: u64,
    /// Mesh-dispatch records, and the groups they ask for (their first
    /// group count: the title's mesh programs take x only).
    pub mesh_records: u64,
    pub groups: u64,
    /// Instances, over the draw and indexed-draw records (the sum of their
    /// instance counts).
    pub instances: u64,
}

impl IndirectCounts {
    /// Adds `other`'s counts `times` times (one argument range executed
    /// several times).
    pub fn add_scaled(&mut self, other: &IndirectCounts, times: u64) {
        let add = |to: &mut u64, from: u64| {
            *to = to.saturating_add(from.saturating_mul(times));
        };
        add(&mut self.records, other.records);
        add(&mut self.indexed_records, other.indexed_records);
        add(&mut self.indices, other.indices);
        add(&mut self.vertex_records, other.vertex_records);
        add(&mut self.vertices, other.vertices);
        add(&mut self.mesh_records, other.mesh_records);
        add(&mut self.groups, other.groups);
        add(&mut self.instances, other.instances);
    }
}

/// What the indirect draws of one program pair asked for, read back from
/// their argument records (`LARP_PASS_COUNTS`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IndirectTotals {
    /// Executions recorded for the pair.
    pub executions: u64,
    /// Executions whose arguments (and count, where the title gave one) were
    /// read from a CPU-readable host copy.
    pub read: u64,
    /// Executions whose arguments were in no CPU-readable host copy.
    pub unread: u64,
    /// Records the executions named, summed: the title's max where it gave
    /// no count buffer, else its counter clamped to max.
    pub named: u64,
    /// The most records one execution named.
    pub most_named: u64,
    /// What the records read ask for.
    pub counts: IndirectCounts,
}

impl IndirectTotals {
    /// Adds `executions` executions that each named `named` records and read
    /// as `counts`.
    pub fn add(&mut self, executions: u64, named: u64, counts: &IndirectCounts) {
        self.executions = self.executions.saturating_add(executions);
        self.read = self.read.saturating_add(executions);
        self.named = self.named.saturating_add(named.saturating_mul(executions));
        self.most_named = self.most_named.max(named);
        self.counts.add_scaled(counts, executions);
    }

    /// Adds `executions` executions that each named `named` records whose
    /// arguments could not be read: counted apart, never as zero records.
    pub fn unreadable(&mut self, executions: u64, named: u64) {
        self.executions = self.executions.saturating_add(executions);
        self.unread = self.unread.saturating_add(executions);
        self.named = self.named.saturating_add(named.saturating_mul(executions));
        self.most_named = self.most_named.max(named);
    }
}

/// Reads `records` indirect argument records of `kind`, `stride` bytes
/// apart, from `bytes` (the arguments range as the GPU reads it). Only
/// records that fit in `bytes` are counted; a stride below the record's size
/// and a kind this does not read count none. The layouts are D3D12's: draw
/// `{vertices, instances, ..}` (16 bytes), indexed draw `{indices,
/// instances, ..}` (20 bytes), mesh dispatch `{groups, ..}` (12 bytes).
pub fn indirect_counts(kind: u32, stride: u32, records: u64, bytes: &[u8]) -> IndirectCounts {
    let least = match kind {
        INDIRECT_DRAW => 16u64,
        INDIRECT_INDEXED_DRAW => 20,
        INDIRECT_MESH_DISPATCH => 12,
        _ => return IndirectCounts::default(),
    };
    let stride = u64::from(stride);
    if stride < least {
        return IndirectCounts::default();
    }
    let mut out = IndirectCounts::default();
    let word = |rec: &[u8], k: usize| u32::from_le_bytes([rec[k * 4], rec[k * 4 + 1], rec[k * 4 + 2], rec[k * 4 + 3]]);
    for i in 0..records {
        let Some(at) = i.checked_mul(stride) else {
            break;
        };
        let Some(end) = at.checked_add(least) else {
            break;
        };
        if end > bytes.len() as u64 {
            break;
        }
        let rec = &bytes[at as usize..end as usize];
        match kind {
            INDIRECT_DRAW => {
                out.vertex_records = out.vertex_records.saturating_add(1);
                out.vertices = out.vertices.saturating_add(u64::from(word(rec, 0)));
                out.instances = out.instances.saturating_add(u64::from(word(rec, 1)));
            }
            INDIRECT_INDEXED_DRAW => {
                out.indexed_records = out.indexed_records.saturating_add(1);
                out.indices = out.indices.saturating_add(u64::from(word(rec, 0)));
                out.instances = out.instances.saturating_add(u64::from(word(rec, 1)));
            }
            INDIRECT_MESH_DISPATCH => {
                out.mesh_records = out.mesh_records.saturating_add(1);
                out.groups = out.groups.saturating_add(u64::from(word(rec, 0)));
            }
            _ => {}
        }
        out.records = out.records.saturating_add(1);
    }
    out
}

/// A count a record: the average over the records that named it.
fn a_record(count: u64, records: u64) -> u64 {
    (count as f64 / records.max(1) as f64).round() as u64
}

/// One program pair's read-back line (`LARP_PASS_COUNTS`): its indirect
/// executions a frame, the argument records read and named, what the records
/// ask for, and what could not be read.
pub fn indirect_pair_text(name: &str, totals: &IndirectTotals, frames: f64) -> String {
    let frames = if frames < 1.0 { 1.0 } else { frames };
    let exec = totals.executions as f64 / frames;
    let counts = &totals.counts;
    let mut text = format!(
        "{name} {exec:.1} indirect executions a frame, {:.1} argument records a frame (of {:.1} named, up to {} an \
         execution)",
        counts.records as f64 / frames,
        totals.named as f64 / frames,
        totals.most_named
    );
    if counts.indexed_records > 0 {
        text.push_str(&format!(
            ", {} indices a frame in {:.1} indexed records ({} a record)",
            a_frame(counts.indices, frames),
            counts.indexed_records as f64 / frames,
            a_record(counts.indices, counts.indexed_records)
        ));
    }
    if counts.vertex_records > 0 {
        text.push_str(&format!(
            ", {} vertices a frame in {:.1} draw records ({} a record)",
            a_frame(counts.vertices, frames),
            counts.vertex_records as f64 / frames,
            a_record(counts.vertices, counts.vertex_records)
        ));
    }
    if counts.mesh_records > 0 {
        text.push_str(&format!(
            ", {} groups a frame in {:.1} mesh records ({} a record)",
            a_frame(counts.groups, frames),
            counts.mesh_records as f64 / frames,
            a_record(counts.groups, counts.mesh_records)
        ));
    }
    if counts.instances != 0 && counts.instances != counts.records {
        text.push_str(&format!(", {} instances a frame", a_frame(counts.instances, frames)));
    }
    if totals.unread > 0 {
        text.push_str(&format!(
            ", {:.1} of {exec:.1} executions a frame not read (their arguments are in no CPU-readable host copy)",
            totals.unread as f64 / frames
        ));
    }
    text
}

/// The line that maps the program pair `pair` (as `LARP_PASS_NAME` shows it)
/// to the shader files `LARP_SHADER_SAVE` writes: each stage's hash in the
/// pair is the same 16-hex-digit hash the saved files are named by, so
/// `<hash>.<stage>.cdxil` is the title's container and `<hash>.<stage>.dxil`
/// the translated code.
pub fn shader_files_line(pair: &str, stages: &[(&str, &str)]) -> String {
    if stages.is_empty() {
        return format!("the pass program's shader files (LARP_PASS_NAME): {pair} -> no stages");
    }
    let files: Vec<String> = stages
        .iter()
        .map(|&(stage, hash)| format!("{stage} {hash} = {hash}.{stage}.cdxil and {hash}.{stage}.dxil"))
        .collect();
    format!(
        "the pass program's shader files (LARP_PASS_NAME): {pair} -> {}",
        files.join("; ")
    )
}

/// Whether `key` is new among `seen`, inserting it: one line a program pair
/// (`LARP_PASS_NAME`'s shader files).
pub fn first_sighting(seen: &mut std::collections::HashSet<String>, key: &str) -> bool {
    seen.insert(key.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{
        Blend, DepthState, Drawn, Formats, Ledger, Pair, Pass, Place, Shape, Target, blend_op_name, counts,
        cull_mode_name, depth_func_name, depth_write_mask_name, format_name, heaviest, pair_text, pipeline_text,
        place, topology_name, topology_type_name,
    };

    /// A draw of `count` indices, one instance, of one topology.
    fn drawn(count: u64) -> Drawn {
        Drawn { topology: 4, shape: Shape::Indices { count, instances: 1 } }
    }

    /// A pass of indexed draws of one topology.
    fn indexed(indices: u64, instances: u32, draws: u32) -> Pass {
        let mut pass = Pass::default();
        for _ in 0..draws {
            pass.add(Drawn {
                topology: 4,
                shape: Shape::Indices { count: indices, instances },
            });
        }
        pass
    }

    fn opaque_rgba8() -> String {
        pipeline_text(&Formats {
            topology_type: 3,
            targets: &[Target {
                format: 28,
                write_mask: 0xf,
                blend: None,
            }],
            depth: 40,
            samples: 1,
            state: DepthState::default(),
            key: "9c3d2f1e",
        })
    }

    /// The dense case the line exists for: an indexed pass, opaque, with
    /// depth, one sample — names, counts and every format it writes.
    #[test]
    fn a_pair_is_its_ms_draws_counts_topology_and_every_format() {
        let text = pair_text(
            &Pair {
                name: "draws: vertex 1f0c + pixel 4a39",
                formats: &opaque_rgba8(),
                pass: indexed(71302, 1, 22),
                ms: 15.523,
            },
            1.0,
        );
        assert_eq!(
            text,
            "draws: vertex 1f0c + pixel 4a39 15.523 ms a frame, 22.0 draws a frame, 1568644 indices a frame in \
             22.0 indexed draws (71302 a draw); topology triangle list; targets 1: 0 R8G8B8A8_UNORM blend off mask \
             0xf; depth D32_FLOAT; type triangle; samples 1; depth on write all func less, cull back; key 9c3d2f1e"
        );
    }

    /// Two targets, the second blending, four samples, no depth: every
    /// target's blend is said, and a second topology is not hidden.
    #[test]
    fn every_target_says_its_own_blend_and_a_second_topology_is_named() {
        let mut pass = indexed(3, 1, 2);
        pass.add(Drawn {
            topology: 17,
            shape: Shape::Vertices { count: 3, instances: 1 },
        });
        let formats = pipeline_text(&Formats {
            topology_type: 3,
            targets: &[
                Target {
                    format: 10,
                    write_mask: 0xf,
                    blend: None,
                },
                Target {
                    format: 26,
                    write_mask: 0x7,
                    blend: Some(Blend {
                        src: 5,
                        dst: 1,
                        op: 1,
                        op_alpha: 1,
                    }),
                },
            ],
            depth: 0,
            samples: 4,
            state: DepthState::default(),
            key: "abc",
        });
        let text = pair_text(
            &Pair {
                name: "draws: vertex a + pixel b",
                formats: &formats,
                pass,
                ms: 3.5,
            },
            1.0,
        );
        assert_eq!(
            text,
            "draws: vertex a + pixel b 3.500 ms a frame, 3.0 draws a frame, 6 indices a frame in 2.0 indexed draws (3 \
             a draw) and 3 vertices a frame in 1.0 draws (3 a draw); topology triangle list (and others); targets 2: 0 \
             R16G16B16A16_FLOAT blend off mask 0xf, 1 R11G11B10_FLOAT blend on src 5 dst 1 op add alpha-op add mask \
             0x7; depth none; type triangle; samples 4; depth on write all func less, cull back; key abc"
        );
    }

    /// An indirect draw's count is on the card: the line says it is not
    /// knowable rather than printing a zero, and names how many records the
    /// execution was given.
    #[test]
    fn an_indirect_count_is_said_not_knowable_not_zero() {
        let mut pass = Pass::default();
        for _ in 0..4 {
            pass.add(Drawn {
                topology: 4,
                shape: Shape::Indirect { records: Some(304) },
            });
        }
        let text = pair_text(
            &Pair {
                name: "draws: vertex 77 + pixel 88",
                formats: "targets none; depth none; type triangle; samples 1; key k",
                pass,
                ms: 0.4,
            },
            1.0,
        );
        assert_eq!(
            text,
            "draws: vertex 77 + pixel 88 0.400 ms a frame, 4.0 draws a frame, counts not knowable for 4.0 indirect \
             draws a frame (the arguments are on the card, up to 304 records each); topology triangle list; targets \
             none; depth none; type triangle; samples 1; key k"
        );
        // Without a record count the arguments' own counter is the bound.
        let mut counted = Pass::default();
        counted.add(Drawn {
            topology: 4,
            shape: Shape::Indirect { records: None },
        });
        let text = pair_text(
            &Pair {
                name: "n",
                formats: "f",
                pass: counted,
                ms: 0.0,
            },
            1.0,
        );
        assert!(
            text.contains("as many records as its arguments' counter there says"),
            "{text}"
        );
    }

    /// Counts and draws are per frame, and instances are said only where
    /// they are not the draws themselves.
    #[test]
    fn the_counts_are_a_frame_and_instances_are_said_when_they_are_not_one_a_draw() {
        let text = pair_text(
            &Pair {
                name: "d",
                formats: "f",
                pass: indexed(1000, 2, 11),
                ms: 1.0,
            },
            5.0,
        );
        assert!(
            text.starts_with(
                "d 1.000 ms a frame, 2.2 draws a frame, 2200 indices a frame in 2.2 indexed draws (1000 a draw), \
                 4 instances a frame;"
            ),
            "{text}"
        );
        // One instance a draw: nothing to add.
        let text = pair_text(
            &Pair {
                name: "d",
                formats: "f",
                pass: indexed(3, 1, 2),
                ms: 1.0,
            },
            1.0,
        );
        assert!(!text.contains("instances"), "{text}");
    }

    /// The line prints the heaviest pairs first and only as many as asked.
    #[test]
    fn the_heaviest_pairs_come_first_and_the_rest_are_left_out() {
        let pair = |name: &'static str, ms: f64| Pair {
            name,
            formats: "f",
            pass: indexed(3, 1, 1),
            ms,
        };
        let lines = heaviest(vec![pair("a", 0.5), pair("b", 15.5), pair("c", 2.0)], 1.0, 2);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("b "), "{}", lines[0]);
        assert!(lines[1].starts_with("c "), "{}", lines[1]);
    }

    /// A format, a topology and a blend operation are named by their
    /// numbers, and one this does not name is said by its number.
    #[test]
    fn formats_topologies_and_ops_are_named_by_their_numbers() {
        assert_eq!(format_name(28), Some("R8G8B8A8_UNORM"));
        assert_eq!(format_name(10), Some("R16G16B16A16_FLOAT"));
        assert_eq!(format_name(40), Some("D32_FLOAT"));
        assert_eq!(format_name(0), None, "no format is not a format");
        assert_eq!(format_name(999), None);
        assert_eq!(topology_name(4), Some("triangle list"));
        assert_eq!(topology_name(17), Some("rectangles"));
        assert_eq!(topology_name(999), None);
        assert_eq!(topology_type_name(3), Some("triangle"));
        assert_eq!(blend_op_name(1), Some("add"));
        assert_eq!(blend_op_name(9), None);
        // An unknown one is printed, not hidden.
        let formats = pipeline_text(&Formats {
            topology_type: 3,
            targets: &[Target {
                format: 999,
                write_mask: 0xf,
                blend: Some(Blend {
                    src: 1,
                    dst: 2,
                    op: 9,
                    op_alpha: 1,
                }),
            }],
            depth: 999,
            samples: 1,
            state: DepthState::default(),
            key: "k",
        });
        assert_eq!(
            formats,
            "targets 1: 0 format 999 blend on src 1 dst 2 op 9 alpha-op add mask 0xf; depth format 999; type \
             triangle; samples 1; depth on write all func less, cull back; key k"
        );
    }

    /// The depth comparison, write mask and cull names are D3D12's own
    /// numbers; an unknown one is `None` so that the line prints its number.
    #[test]
    fn depth_cull_and_write_mask_names_are_named_by_their_numbers() {
        for (func, name) in [
            (1, "never"),
            (2, "less"),
            (3, "equal"),
            (4, "less_equal"),
            (5, "greater"),
            (6, "not_equal"),
            (7, "greater_equal"),
            (8, "always"),
        ] {
            assert_eq!(depth_func_name(func), Some(name), "func {func}");
        }
        assert_eq!(depth_func_name(0), None);
        assert_eq!(depth_func_name(9), None);
        assert_eq!(depth_write_mask_name(0), Some("zero"));
        assert_eq!(depth_write_mask_name(1), Some("all"));
        assert_eq!(depth_write_mask_name(2), None);
        assert_eq!(cull_mode_name(1), Some("none"));
        assert_eq!(cull_mode_name(2), Some("front"));
        assert_eq!(cull_mode_name(3), Some("back"));
        assert_eq!(cull_mode_name(0), None);
        assert_eq!(cull_mode_name(4), None);
    }

    /// The pipeline's depth and rasteriser state as the shadow variants read:
    /// cull none, depth write all, func less with its bias/slope and clip off,
    /// and the no-bias variant with less_equal, no bias clause and no clip.
    #[test]
    fn the_shadow_state_is_named_cull_none_write_all_bias_and_clip_off() {
        let depth_formats = |state: DepthState| {
            pipeline_text(&Formats {
                topology_type: 3,
                targets: &[],
                depth: 55,
                samples: 1,
                state,
                key: "k",
            })
        };
        let shadow = DepthState {
            depth_enable: true,
            depth_write_mask: 1,
            depth_func: 2,
            depth_bounds: false,
            cull_mode: 1,
            depth_bias: 0,
            depth_bias_clamp: 0.001125,
            slope_scaled_depth_bias: 2.265625,
            depth_clip: false,
        };
        assert_eq!(
            depth_formats(shadow),
            "targets none; depth D16_UNORM; type triangle; samples 1; depth on write all func less, cull \
             none, bias 0 clamp 0.001125 slope 2.265625, clip off; key k"
        );
        let plain = DepthState {
            depth_func: 4,
            depth_bias_clamp: 0.0,
            slope_scaled_depth_bias: 0.0,
            depth_clip: true,
            ..shadow
        };
        assert_eq!(
            depth_formats(plain),
            "targets none; depth D16_UNORM; type triangle; samples 1; depth on write all func less_equal, \
             cull none; key k"
        );
    }

    /// Only non-default bias, clip and bounds facts are added: the fixed
    /// short form is depth on/off, write mask, func and cull; an unknown
    /// number is printed rather than hidden.
    #[test]
    fn a_default_depth_state_adds_no_bias_clip_or_bounds_clause() {
        let depth_formats = |state: DepthState| {
            pipeline_text(&Formats {
                topology_type: 3,
                targets: &[],
                depth: 55,
                samples: 1,
                state,
                key: "k",
            })
        };
        assert_eq!(
            depth_formats(DepthState::default()),
            "targets none; depth D16_UNORM; type triangle; samples 1; depth on write all func less, cull back; \
             key k"
        );
        let bounds = DepthState {
            depth_bounds: true,
            ..DepthState::default()
        };
        assert!(depth_formats(bounds).contains("cull back, depth bounds on; key k"));
        let clip = DepthState {
            depth_clip: false,
            ..DepthState::default()
        };
        assert!(depth_formats(clip).contains("cull back, clip off; key k"));
        let off = DepthState {
            depth_enable: false,
            depth_write_mask: 0,
            ..DepthState::default()
        };
        assert!(depth_formats(off).contains("depth off write zero func less, cull back; key k"));
        let unknown = DepthState {
            depth_write_mask: 2,
            depth_func: 9,
            cull_mode: 0,
            ..DepthState::default()
        };
        assert!(depth_formats(unknown).contains("depth on write 2 func 9, cull 0; key k"));
        let decimal = DepthState {
            depth_bias: -4,
            depth_bias_clamp: -0.0,
            slope_scaled_depth_bias: 1.0,
            ..DepthState::default()
        };
        assert!(depth_formats(decimal).contains(", bias -4 clamp 0 slope 1; key k"));
    }

    /// A pass sums its draws by kind, keeps the first topology and notes
    /// another, and takes the most records one indirect draw asked for.
    #[test]
    fn a_pass_sums_by_kind_and_keeps_the_first_topology() {
        let mut pass = Pass::default();
        pass.add(Drawn {
            topology: 4,
            shape: Shape::Indices {
                count: 36,
                instances: 1,
            },
        });
        pass.add(Drawn {
            topology: 4,
            shape: Shape::Indices {
                count: 12,
                instances: 3,
            },
        });
        pass.add(Drawn {
            topology: 5,
            shape: Shape::Vertices {
                count: 6,
                instances: 1,
            },
        });
        pass.add(Drawn {
            topology: 5,
            shape: Shape::Indirect { records: Some(7) },
        });
        pass.add(Drawn {
            topology: 5,
            shape: Shape::Indirect { records: Some(3) },
        });
        assert_eq!(
            (pass.draws, pass.indexed_draws, pass.indices),
            (5, 2, 48)
        );
        assert_eq!((pass.vertex_draws, pass.vertices), (1, 6));
        assert_eq!(pass.instances, 5);
        assert_eq!((pass.indirect_draws, pass.records), (2, 7));
        assert_eq!(pass.topology, 4, "the first topology is the one named");
        assert!(pass.other_topologies);
    }

    /// Two lists' draws of one pair are one pair: their counts add, the
    /// first topology seen is named, and merging nothing is nothing.
    #[test]
    fn merging_two_passes_of_one_pair_adds_their_counts() {
        let mut first = indexed(36, 1, 2);
        let mut second = Pass::default();
        second.add(Drawn {
            topology: 5,
            shape: Shape::Vertices { count: 4, instances: 2 },
        });
        let empty = Pass::default();
        first.merge(&empty);
        assert_eq!((first.draws, first.indices, first.topology), (2, 72, 4), "nothing added nothing");
        first.merge(&second);
        assert_eq!((first.draws, first.indexed_draws, first.vertex_draws), (3, 2, 1));
        assert_eq!((first.indices, first.vertices, first.instances), (72, 4, 4));
        assert_eq!(first.topology, 4);
        assert!(first.other_topologies, "5 came after 4");
    }

    /// A mesh dispatch has no vertices to count — its geometry is made on the
    /// card from the groups asked for — so its line says the groups.
    #[test]
    fn a_mesh_dispatch_counts_its_groups() {
        let mut pass = Pass::default();
        pass.add(Drawn {
            topology: 4,
            shape: Shape::Mesh { groups: 304 },
        });
        pass.add(Drawn {
            topology: 4,
            shape: Shape::Mesh { groups: 1 },
        });
        assert_eq!((pass.draws, pass.mesh_dispatches, pass.groups), (2, 2, 305));
        assert_eq!(
            counts(&pass, 1.0),
            "305 groups a frame in 2.0 mesh dispatches (153 a dispatch)"
        );
        // Merged with another list's, the same way.
        let mut other = Pass::default();
        other.add(Drawn {
            topology: 4,
            shape: Shape::Mesh { groups: 3 },
        });
        pass.merge(&other);
        assert_eq!((pass.mesh_dispatches, pass.groups), (3, 308));
    }

    /// A draw of the pipeline whose mark is already open joins that mark's
    /// tally: one pipeline drawn many times in a row is one mark, and every
    /// draw is counted in it.
    #[test]
    fn a_draw_of_the_pipeline_already_open_joins_its_tally() {
        assert_eq!(place(0x11, 0x11, true, true), (Place::Again, 0x11));
        // Its mark is the last one but no tally of it is open any more:
        // there is nothing to add to, and no mark to take either.
        assert_eq!(place(0x11, 0x11, true, false), (Place::Nothing, 0x11));
    }

    /// A draw after another pipeline's, or after a mark that is no draw's
    /// (the layer's own work), takes a mark of its own.
    #[test]
    fn a_draw_after_other_work_takes_a_mark_of_its_own() {
        const LAYER: u64 = 0xdead;
        assert_eq!(place(0x11, 0x22, true, true), (Place::Take, 0x11), "after another draw");
        assert_eq!(place(0x11, LAYER, true, false), (Place::Take, 0x11), "after the layer's work");
    }

    /// A full list takes no mark for a draw, and leaves no key behind: the
    /// next draw of that pipeline comes back here rather than joining the
    /// last mark's tally, which is another pipeline's. (Keeping the key is
    /// the wrong-counts defect this pins: the third assertion is what it read
    /// as.)
    #[test]
    fn a_full_list_takes_no_mark_and_leaves_no_key() {
        assert_eq!(place(0x33, 0x22, false, false), (Place::Full, 0), "no room: no mark, no key");
        assert_eq!(place(0x33, 0, false, false), (Place::Full, 0), "the next draw of it comes back here");
        assert_eq!(place(0x33, 0x33, false, true), (Place::Again, 0x33), "the key kept would join 0x22's tally");
    }

    /// The recording of one list, in the order its marks come, through the
    /// ledger `crates/larp-gpu`'s `cardzones` drives: a draw, the same
    /// pipeline again, a mark of the layer's own between them, the list
    /// filling, and a draw with no room for a mark. The key only ever names a
    /// mark that exists, which is what keeps one pipeline's counts out of
    /// another's line.
    #[test]
    fn the_recording_of_a_list_takes_again_and_full_in_turn() {
        const LAYER: u64 = 0xdead;
        let mut ledger: Ledger<&'static str> = Ledger::new(3);

        assert_eq!(ledger.arrive(0x11, Some("a"), Some(drawn(36))), Place::Take);
        ledger.open(0x11, "a draw", Some("a"), Some(drawn(36)));
        assert_eq!((ledger.taken(), ledger.key()), (1, 0x11));

        // The same pipeline again: its counts join the mark's tally, and no
        // mark is taken.
        assert_eq!(ledger.arrive(0x11, Some("a"), Some(drawn(12))), Place::Again);
        assert_eq!((ledger.tallies()[0].pass.draws, ledger.tallies()[0].pass.indices), (2, 48));
        assert_eq!(ledger.taken(), 1);

        // A mark of the layer's own comes between two of its draws: it is no
        // draw's, so it holds no tally, and the pipeline's next draw takes a
        // mark of its own again.
        assert_eq!(ledger.arrive(LAYER, None, None), Place::Take);
        ledger.open(LAYER, "the layer's work", None, None);
        assert_eq!((ledger.taken(), ledger.tallies().len()), (2, 1));
        assert_eq!(ledger.arrive(0x11, Some("a"), Some(drawn(36))), Place::Take);
        ledger.open(0x11, "a draw", Some("a"), Some(drawn(36)));
        assert_eq!(ledger.taken(), 3);

        // The list is full: no mark is taken, and no key stands for the draw,
        // so the next draw of it comes back here rather than into the last
        // mark's tally — which is another pipeline's.
        assert_eq!(ledger.arrive(0x22, Some("b"), Some(drawn(6))), Place::Full);
        assert_eq!(ledger.key(), 0, "a full list leaves no key");
        assert_eq!(ledger.arrive(0x22, Some("b"), Some(drawn(6))), Place::Full);
        assert_eq!(ledger.tallies().len(), 2, "no counts went into anyone's line");
        assert_eq!(ledger.tallies()[1].pass.draws, 1, "the last mark's tally is its own draw's");
    }

    /// A tally's counts are only ever a pipeline's own: work whose formats
    /// are another allocation's (a key that outlived its mark) adds nothing,
    /// so the counts can be dropped but never mis-filed.
    #[test]
    fn a_tally_of_another_pipelines_formats_takes_no_counts() {
        let mut ledger: Ledger<&'static str> = Ledger::new(4);
        assert_eq!(ledger.arrive(0x11, Some("a"), Some(drawn(3))), Place::Take);
        ledger.open(0x11, "m", Some("a"), Some(drawn(3)));
        assert_eq!(ledger.arrive(0x11, Some("b"), Some(drawn(3))), Place::Nothing);
        assert_eq!(ledger.tallies()[0].pass.draws, 1, "still the one draw that opened it");
    }

    /// The key the marks end on names a mark that exists, or nothing: work
    /// that is only *going to* open a mark leaves the key alone, so a key
    /// cannot outlive the mark it stood for.
    #[test]
    fn the_key_names_a_mark_that_exists_or_nothing() {
        let mut ledger: Ledger<&'static str> = Ledger::new(1);
        assert_eq!(ledger.key(), 0, "a new ledger holds no key");
        assert_eq!(ledger.arrive(0x11, None, None), Place::Take);
        assert_eq!(ledger.key(), 0, "the key waits for the mark to be opened");
        ledger.open(0x11, "m", None, None);
        assert_eq!(ledger.key(), 0x11);
        assert_eq!(ledger.arrive(0x22, None, None), Place::Full);
        assert_eq!(ledger.key(), 0, "full: nothing names the work");
        ledger.reset();
        assert_eq!((ledger.key(), ledger.taken(), ledger.tallies().len()), (0, 0, 0));
    }
}

#[cfg(test)]
mod indirect_tests {
    use std::collections::HashSet;

    use super::{
        INDIRECT_DRAW, INDIRECT_INDEXED_DRAW, INDIRECT_MESH_DISPATCH, IndirectCounts, IndirectTotals,
        first_sighting, indirect_counts, indirect_pair_text, shader_files_line,
    };

    /// A little-endian D3D12 indexed-draw argument record: index count,
    /// instance count, start index, base vertex, start instance.
    fn indexed_record(indices: u32, instances: u32) -> [u8; 20] {
        let mut out = [0u8; 20];
        out[0..4].copy_from_slice(&indices.to_le_bytes());
        out[4..8].copy_from_slice(&instances.to_le_bytes());
        out
    }

    /// A little-endian D3D12 draw argument record: vertex count, instance
    /// count, start vertex, start instance.
    fn draw_record(vertices: u32, instances: u32) -> [u8; 16] {
        let mut out = [0u8; 16];
        out[0..4].copy_from_slice(&vertices.to_le_bytes());
        out[4..8].copy_from_slice(&instances.to_le_bytes());
        out
    }

    /// A little-endian D3D12 mesh-dispatch argument record: the three group
    /// counts.
    fn mesh_record(x: u32, y: u32, z: u32) -> [u8; 12] {
        let mut out = [0u8; 12];
        out[0..4].copy_from_slice(&x.to_le_bytes());
        out[4..8].copy_from_slice(&y.to_le_bytes());
        out[8..12].copy_from_slice(&z.to_le_bytes());
        out
    }

    /// The indexed arguments are laid out as D3D12 holds them: each record's
    /// index count and instance count are read at its stride, and a padded
    /// stride does not add a record's padding to its counts.
    #[test]
    fn indexed_indirect_records_are_read_at_their_stride() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&indexed_record(36, 2));
        bytes.extend_from_slice(&indexed_record(12, 1));
        let counts = indirect_counts(INDIRECT_INDEXED_DRAW, 20, 2, &bytes);
        assert_eq!(
            (counts.records, counts.indexed_records, counts.indices, counts.instances),
            (2, 2, 48, 3)
        );
        // Padded records (stride 24, 20 bytes used and 4 of padding): the
        // second record starts at byte 24, not at byte 20.
        let mut padded = Vec::new();
        padded.extend_from_slice(&indexed_record(36, 2));
        padded.extend_from_slice(&[0xff; 4]);
        padded.extend_from_slice(&indexed_record(12, 1));
        padded.extend_from_slice(&[0xff; 4]);
        let counts = indirect_counts(INDIRECT_INDEXED_DRAW, 24, 2, &padded);
        assert_eq!(
            (counts.records, counts.indexed_records, counts.indices, counts.instances),
            (2, 2, 48, 3)
        );
    }

    /// Draw records give vertices and instances; mesh records give groups
    /// (the title's mesh programs take the first group count).
    #[test]
    fn draw_and_mesh_records_read_their_counts() {
        let bytes = draw_record(6, 3);
        let counts = indirect_counts(INDIRECT_DRAW, 16, 1, &bytes);
        assert_eq!(
            (counts.records, counts.vertex_records, counts.vertices, counts.instances),
            (1, 1, 6, 3)
        );
        let bytes = mesh_record(4, 1, 1);
        let counts = indirect_counts(INDIRECT_MESH_DISPATCH, 12, 1, &bytes);
        assert_eq!((counts.records, counts.mesh_records, counts.groups), (1, 1, 4));
    }

    /// A record that does not fit in the bytes read, a stride below the
    /// record's size, and a kind this does not read count nothing; the rest
    /// that fit are still read.
    #[test]
    fn a_short_read_or_a_stride_too_small_counts_no_records() {
        let mut bytes = indexed_record(36, 2).to_vec();
        bytes.extend_from_slice(&[0u8; 19]);
        let counts = indirect_counts(INDIRECT_INDEXED_DRAW, 20, 2, &bytes);
        assert_eq!((counts.records, counts.indices), (1, 36), "the second record is 19 bytes, not 20");
        let counts = indirect_counts(INDIRECT_INDEXED_DRAW, 20, 1, &bytes[..19]);
        assert_eq!(counts.records, 0, "a read shorter than one record");
        let counts = indirect_counts(INDIRECT_INDEXED_DRAW, 16, 1, &bytes);
        assert_eq!(counts.records, 0, "a stride smaller than the record");
        let counts = indirect_counts(2, 12, 1, &[0xff; 12]);
        assert_eq!(counts.records, 0, "a dispatch record is no draw's count");
        let counts = indirect_counts(INDIRECT_INDEXED_DRAW, 20, 5, &indexed_record(36, 2));
        assert_eq!(counts.records, 1, "five asked, one fits");
    }

    /// Executions of one program pair add their counts; what could not be
    /// read is counted apart, never as a zero record.
    #[test]
    fn totals_add_executions_and_keep_what_could_not_be_read() {
        let one = IndirectCounts { records: 2, indexed_records: 2, indices: 48, instances: 3, ..Default::default() };
        let mut totals = IndirectTotals::default();
        totals.add(3, 2, &one);
        assert_eq!(
            (totals.executions, totals.read, totals.unread, totals.named, totals.most_named),
            (3, 3, 0, 6, 2)
        );
        assert_eq!(totals.counts.records, 6);
        assert_eq!(totals.counts.indices, 144);
        assert_eq!(totals.counts.instances, 9);
        totals.unreadable(2, 4);
        assert_eq!(
            (totals.executions, totals.read, totals.unread, totals.named, totals.most_named),
            (5, 3, 2, 14, 4)
        );
        assert_eq!(totals.counts.records, 6, "unread executions add no records");
    }

    /// The pair's line: its executions a frame, the records read and named,
    /// what the records ask for, and instances only where they are not one a
    /// record.
    #[test]
    fn an_indirect_pair_is_its_executions_records_and_what_they_ask_for() {
        let counts = IndirectCounts {
            records: 2,
            indexed_records: 2,
            indices: 20,
            instances: 3,
            ..Default::default()
        };
        let mut totals = IndirectTotals::default();
        totals.add(2, 2, &counts);
        assert_eq!(
            indirect_pair_text("draws: vertex 1f0c + pixel 4a39", &totals, 1.0),
            "draws: vertex 1f0c + pixel 4a39 2.0 indirect executions a frame, 4.0 argument records a frame (of \
             4.0 named, up to 2 an execution), 40 indices a frame in 4.0 indexed records (10 a record), 6 \
             instances a frame"
        );
        // One instance a record: nothing to add.
        let mut one = IndirectTotals::default();
        one.add(2, 2, &IndirectCounts { records: 2, indexed_records: 2, indices: 20, instances: 2, ..Default::default() });
        assert!(!indirect_pair_text("d", &one, 1.0).contains("instances"));
    }

    /// Draw and mesh records, per frame over several frames, and executions
    /// whose arguments could not be read.
    #[test]
    fn a_pairs_line_names_vertices_mesh_groups_and_unreadable_executions() {
        let mut totals = IndirectTotals::default();
        totals.add(
            2,
            3,
            &IndirectCounts { records: 3, vertex_records: 3, vertices: 30, instances: 12, ..Default::default() },
        );
        totals.add(
            1,
            3,
            &IndirectCounts { records: 3, mesh_records: 3, groups: 30, ..Default::default() },
        );
        totals.unreadable(1, 3);
        let text = indirect_pair_text("d", &totals, 5.0);
        assert!(text.starts_with(
            "d 0.8 indirect executions a frame, 1.8 argument records a frame (of 2.4 named, up to 3 an execution), \
             12 vertices a frame in 1.2 draw records (10 a record), 6 groups a frame in 0.6 mesh records (10 a \
             record), 5 instances a frame, 0.2 of 0.8 executions a frame not read (their arguments are in no \
             CPU-readable host copy)"
        ), "{text}");
    }

    /// The program pair shown by `LARP_PASS_NAME` maps to the shader files
    /// `LARP_SHADER_SAVE` writes: the hash in the pair is the hash in the
    /// file name, and the stage names the file's stage.
    #[test]
    fn the_shader_files_line_maps_each_program_to_the_files_larp_shader_save_writes() {
        let line = shader_files_line(
            "draws: vertex 5d627391703fcb4c + pixel 4a399c417a239bc8",
            &[("vertex", "5d627391703fcb4c"), ("pixel", "4a399c417a239bc8")],
        );
        assert_eq!(
            line,
            "the pass program's shader files (LARP_PASS_NAME): draws: vertex 5d627391703fcb4c + pixel \
             4a399c417a239bc8 -> vertex 5d627391703fcb4c = 5d627391703fcb4c.vertex.cdxil and \
             5d627391703fcb4c.vertex.dxil; pixel 4a399c417a239bc8 = 4a399c417a239bc8.pixel.cdxil and \
             4a399c417a239bc8.pixel.dxil"
        );
    }

    /// A program pair is said once: a second pipeline with the same pair is
    /// no second line, and another pair is.
    #[test]
    fn a_program_pair_is_said_once() {
        let mut seen = HashSet::new();
        assert!(first_sighting(&mut seen, "draws: vertex a + pixel b"));
        assert!(!first_sighting(&mut seen, "draws: vertex a + pixel b"));
        assert!(first_sighting(&mut seen, "draws: vertex a + pixel c"));
        assert!(!first_sighting(&mut seen, "draws: vertex a + pixel c"));
    }
}
