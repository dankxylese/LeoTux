//! Host pipelines are made by workers, from the start on: every pipeline
//! the list of an earlier run names ([`listed`], `super::created`) and
//! every one the title creates is queued at once, and the title is kept at
//! its menu until the queue is empty ([`holding_input`]), with the count
//! across the top of the picture ([`progress`]). Translating a shader and
//! the host driver's compile take from milliseconds to seconds each, and
//! the title draws with any of its 84,000 pipelines with no word before:
//! made at the first draw, each held the title's thread for its making
//! (one run: 1,050 first uses in 19 minutes of driving, 809 made by
//! title threads).
//!
//! A draw or dispatch whose pipeline is still not made (a first run has no
//! list, and the title creates its second batch 23 s before its world)
//! asks for it ahead of the queue and waits ([`ready`]).
//!
//! By default, a graphics pipeline made before any draw asked for it is released as
//! soon as it is made ([`Pending::make`]): what its making leaves is its
//! cached blob on disk (`super::blobs`), compiled if the host had none or
//! refused the one it had, and the first draw with it makes it again from
//! that blob, in milliseconds, on the thread that asks ([`claim`]) — unless a
//! load window marked it ([`load_marks`]: the title created it inside one,
//! warmed and released, so it is made and kept during the load instead). Kept
//! alive, each of the 95,000 held its own cache of the driver's code and
//! its SPIR-V in the host's memory for the whole run (11.7 GB resident in
//! one run, the size of the blobs on disk), for the few thousand a
//! session draws with. Set `keep_graphics_pipelines = on` or
//! `LARP_KEEP_GRAPHICS_PIPELINES=1` to retain those pipelines through first use.
//!
//! A compute pipeline is kept from its making on, as the title holds its
//! own: it creates each of its few thousand before its world. They are the
//! slowest to make again from a blob, a thread that dispatches with one not
//! made makes it itself, and a dispatch dropped meanwhile loses what later
//! passes and frames read ([`Pending::lasting`]).

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::Shader;
use super::host::{GraphicsState, HostPipeline};

/// What a host pipeline is made from, and the host pipeline once made.
pub(crate) struct Pending {
    shaders: Vec<Arc<Shader>>,
    pub(crate) graphics: Option<Arc<GraphicsState>>,
    queue_state: AtomicU8,
    /// The worker making it now, as its index plus one; 0 while no worker
    /// is ([`Queue::pop`] sets it, the worker clears it when done): whose
    /// priority a thread that waits for it raises ([`boost_maker`]).
    maker: AtomicU32,
    made: OnceLock<Option<HostPipeline>>,
    /// What identifies it across runs (shader containers and state).
    key: String,
    /// The frame a draw or dispatch first asked for it in ([`first_ask`]).
    asked: AtomicU64,
    /// It was made with nothing asking for it and released
    /// ([`Pending::make`]): the title's creation of it queues it no more
    /// ([`queue`]), the first draw or dispatch with it does.
    warmed: AtomicBool,
    /// Created by the title inside a load window (after the menu's hold,
    /// before the render phases): made and kept, since its draws arrive
    /// within seconds ([`created`], [`load_marks`]) — every creation with
    /// `LARP_KEEP_WORLD_LOAD` on (the default), and a warmed-and-released one
    /// with it off.
    world: AtomicBool,
    /// Draws and dispatches dropped while it was being made: how many, the
    /// first and the last frame ([`note_dropped`]).
    #[cfg(feature = "diagnostics")]
    dropped: Mutex<Option<(u64, u64, u64)>>,
    /// The quad mask variant of this one's pipeline ([`Pending::quad_of`]),
    /// made with its graphics state.
    base: Option<Arc<Pending>>,
}

// SAFETY: D3D12 objects are free-threaded; the graphics state (whose input
// elements point into its own names) is only read after creation.
unsafe impl Send for Pending {}
// SAFETY: as above.
unsafe impl Sync for Pending {}

impl Pending {
    pub(crate) fn new(shaders: Vec<Arc<Shader>>, graphics: Option<Arc<GraphicsState>>) -> Pending {
        let described = graphics.as_deref().map(GraphicsState::describe);
        Self::new_described(shaders, graphics, described.as_deref().unwrap_or(""))
    }

    pub(crate) fn new_described(
        shaders: Vec<Arc<Shader>>,
        graphics: Option<Arc<GraphicsState>>,
        described: &str,
    ) -> Pending {
        let key = key_of_described(shaders.iter().map(|s| (s.stage, s.hash.as_str())), described);
        Pending {
            shaders,
            graphics,
            queue_state: AtomicU8::new(NOT_QUEUED),
            maker: AtomicU32::new(0),
            made: OnceLock::new(),
            key,
            asked: AtomicU64::new(u64::MAX),
            warmed: AtomicBool::new(false),
            world: AtomicBool::new(false),
            #[cfg(feature = "diagnostics")]
            dropped: Mutex::new(None),
            base: None,
        }
    }

    /// What the quad mask variant of `base`'s host pipeline is made from
    /// (`super::quad_pipeline`): the same shaders and graphics state, and a key
    /// of its own.
    pub(crate) fn quad_of(base: &Arc<Pending>) -> Pending {
        Pending {
            shaders: base.shaders.clone(),
            graphics: None,
            queue_state: AtomicU8::new(NOT_QUEUED),
            maker: AtomicU32::new(0),
            made: OnceLock::new(),
            key: quad_key(&base.key),
            asked: AtomicU64::new(u64::MAX),
            warmed: AtomicBool::new(false),
            world: AtomicBool::new(false),
            #[cfg(feature = "diagnostics")]
            dropped: Mutex::new(None),
            base: Some(base.clone()),
        }
    }

    /// What identifies it across runs ([`key_of`]).
    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    /// Makes the host pipeline, and keeps it if it is a compute pipeline,
    /// if a draw has asked for it or if it cannot be made (which is kept
    /// as the answer); a graphics pipeline nothing has asked for is
    /// released, its blob on disk, and stands as not queued again. That
    /// choice is made under the queue's lock, where a first ask queues it
    /// ([`start`]): an ask before the choice is seen by it, and one after
    /// finds the pipeline not queued.
    fn make(&self) {
        let _clock = Took::new(self);
        if self.made.get().is_some() {
            return;
        }
        if let Some(why) = left_out(&self.shaders) {
            tracing::info!(pipeline = %self.key, reason = why, "pipeline: left out");
            let _ = self.made.set(None);
            let (lock, done) = &DONE;
            let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
            done.notify_all();
            return;
        }
        let host = || match &self.base {
            None => HostPipeline::new(&self.shaders, self.graphics.as_deref(), false),
            Some(base) => {
                let made = HostPipeline::new(&self.shaders, base.graphics.as_deref(), true);
                if let Some(p) = &made {
                    tracing::debug!(shaders = ?self.shaders, pixel_stage_added = p.quad_stage, "quad mask variant: made");
                    #[cfg(feature = "diagnostics")]
                    crate::draw::quad_variant_made(p.quad_stage);
                }
                made
            }
        };
        // A graphics pipeline nothing has asked for is made only for its
        // blob (released below), so not at all when its blob is there
        // already (`super::blobs::unless_on_disk`): at a start after the
        // first, the listed ones were all read and created from their blobs
        // and released again, 102,687 in 43 to 47 s of the menu's hold
        // (two runs: 17 GB of blobs read). A draw asking for it
        // since makes it now; one asking later finds it released.
        // In resident mode an existing blob must still become a live D3D12
        // object during warmup, including for a quad-mask variant. Graphics
        // pipelines that draws asked for in earlier runs (`drawn-pipelines.txt`)
        // are also kept resident unless opted out or Windows commit headroom is low.
        let compute = self.computes();
        let keep_drawn = !compute && keep_drawn_pipeline(&self.key);
        // A quad mask variant is kept once made, under the same commit
        // guard as the drawn ones: the runs list a few hundred
        // (`super::created::note_quad`) and make them while the title is
        // held; released there, each was made again at its first draw, and
        // drawn whole with its base pipeline until then ([`ready`]), which
        // shows (dithered clouds flickering).
        let keep_quad = !compute && keeps_quad_variant(self.base.is_some(), DRAWN_COMMIT_LOW.load(Ordering::Relaxed));
        // One a load window marked ([`load_marks`]: the title created it inside
        // one — every such creation with `LARP_KEEP_WORLD_LOAD`, the warmed and
        // released ones without it) is made and kept too, as if a draw had
        // asked for it, under the same commit guard as the drawn ones and the
        // quad mask variants.
        let world = !compute
            && kept_under_commit_guard(self.world.load(Ordering::Relaxed), DRAWN_COMMIT_LOW.load(Ordering::Relaxed));
        // A compute pipeline is kept, and so made, by default: a dispatch is
        // synchronous and what it writes lasts ([`Pending::lasting`]), and the
        // path that would leave a graphics one to its first draw
        // ([`queue_skips_warmed`]) has no compute arm at all. With
        // `LARP_KEEP_COMPUTE=dispatched` only those dispatches of earlier runs
        // asked for are kept, plus a key once a dispatch has asked for it this
        // run and every compute pipeline made once the title is in play: a
        // compute dispatch waits for its pipeline synchronously, so a released
        // one would put its remake on the title thread at its first dispatch
        // ([`keep_compute`]).
        let keep_resident =
            (compute && keep_compute(&self.key)) || keep_quad || keep_graphics_pipelines() || keep_drawn || world;
        let warming = self.needs_blob_only(keep_resident);
        // A pipeline made only for its blob, whose blob the warm manifest
        // names and is on disk, is passed over without being described
        // (`super::manifest`): no translation, no root signature.
        let expected = if warming { super::manifest::expected(&self.key) } else { None };
        let decision = super::manifest::warm_decision(
            super::manifest::mode(),
            warming,
            expected.is_some(),
            expected.as_deref().is_some_and(super::blobs::on_disk),
        );
        let skip = decision == super::manifest::Warm::Skip;
        let warmed = warm_or_make(
            skip,
            || {
                forget_described();
                let (made, passed) = super::blobs::unless_on_disk(warming, host);
                let name = super::blobs::take_last_name();
                let checked = match (decision, expected.as_deref()) {
                    (super::manifest::Warm::Verify, Some(expected)) => {
                        super::manifest::verified(&self.key, expected, name.as_deref())
                    }
                    _ => true,
                };
                if made.is_some() || passed {
                    super::manifest::note(&self.key, name, super::samplers::take_run_own());
                } else if !checked {
                    super::manifest::forget(&self.key);
                }
                (made, passed)
            },
            || self.release_if_unasked(keep_resident),
            || {
                forget_described();
                let made = host();
                if made.is_some() {
                    let name = super::blobs::take_last_name();
                    super::manifest::note(&self.key, name, super::samplers::take_run_own());
                }
                made
            },
        );
        // Passed over and released: only now is it not made.
        let (passed_over, skipped) = passed_over_counted(skip, warmed.is_none());
        if passed_over {
            super::blobs::PASSED_OVER.fetch_add(1, Ordering::Relaxed);
        }
        if skipped {
            super::manifest::SKIPPED.fetch_add(1, Ordering::Relaxed);
        }
        let Some(made) = warmed else {
            let (lock, done) = &DONE;
            let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
            done.notify_all();
            return;
        };
        if made.is_none() || !self.release_if_unasked(keep_resident) {
            if world && made.is_some() {
                WORLD_LOAD_KEPT.fetch_add(1, Ordering::Relaxed);
            }
            // Where the making happened, not where the mark was taken: a mark
            // whose making was passed over (its blob already on disk), left out
            // (`LARP_SKIP_PIPELINES`, `left_out`) or dropped by the commit guard
            // read again here made nothing ([`made_at_load`]).
            if made_at_load(made.is_some(), world, self.warmed.load(Ordering::Relaxed)) {
                WARMED_AT_LOAD.fetch_add(1, Ordering::Relaxed);
            }
            let kept = if compute { &KEPT_COMPUTE } else { &KEPT_FOR_DRAWS };
            let prev = kept.fetch_add(u64::from(made.is_some()), Ordering::Relaxed);
            if (keep_drawn || keep_quad || world) && made.is_some() && (prev + 1).is_multiple_of(DRAWN_COMMIT_CHECK_STRIDE) {
                refresh_drawn_commit_guard();
            }
            let _ = self.made.set(made);
        } else {
            RELEASED.fetch_add(1, Ordering::Relaxed);
            drop(made);
        }
        {
            let (lock, done) = &DONE;
            let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
            done.notify_all();
        }
        #[cfg(feature = "diagnostics")]
        if let Some((count, first, last)) = self.dropped.lock().unwrap_or_else(|e| e.into_inner()).take() {
            tracing::debug!(
                count,
                first,
                last,
                shaders = %self.named(),
                "pipeline: made after draws or dispatches with it were dropped while it was being made"
            );
        }
    }

    /// Leaves a disk-warmed pipeline available to be queued by its first
    /// draw. An ask racing the warmup observes this change under QUEUE.
    pub(super) fn release_if_unasked(&self, keep_resident: bool) -> bool {
        if keep_resident {
            return false;
        }
        let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        if self.asked.load(Ordering::Relaxed) != u64::MAX {
            return false;
        }
        self.warmed.store(true, Ordering::Relaxed);
        self.queue_state.store(NOT_QUEUED, Ordering::Relaxed);
        true
    }

    pub(super) fn needs_blob_only(&self, keep_resident: bool) -> bool {
        !keep_resident && self.asked.load(Ordering::Relaxed) == u64::MAX
    }

    /// Whether it is a compute pipeline.
    fn computes(&self) -> bool {
        matches!(self.shaders.as_slice(), [only] if only.stage == "compute")
    }


    /// Whether what a draw or dispatch with it would have written can be
    /// lost for good when it is dropped ([`wait_lasting`]): a dispatch's
    /// results are read by later passes and frames, the title's decoration
    /// bake draws its characters' skin once, while it loads, a draw whose
    /// programs can store memory beside their render targets — stores to
    /// buffers, raw addresses or images, or a replacement's unknown stores
    /// (`Shader::stores_memory`; upstream larp-amd 4.7.4 PR 1126's finding
    /// that a draw that writes memory must last) — and a draw into a depth
    /// target alone is a shadow caster: the title draws the cascades of its
    /// static shadow cache once and keeps them, and one drawn without a
    /// caster stays without its shadow (vodka 08aa0a4: "the shadow cache
    /// never commits with dropped casters for the first 15-30 s of play";
    /// `LARP_DEPTH_ONLY_WAIT=0` drops such a draw as before).
    fn lasting(&self) -> bool {
        self.computes()
            || self.shaders.iter().any(|s| {
                crate::draw::BAKE_PIXEL_SHADERS.contains(&s.hash.as_str()) || s.stores_memory()
            })
            || (depth_only_waits() && self.graphics.as_ref().is_some_and(|g| g.depth_only()))
    }

    /// Its shaders with the title's names for them, from their containers
    /// (diagnostics).
    #[cfg(feature = "diagnostics")]
    fn named(&self) -> String {
        let named: Vec<String> = self
            .shaders
            .iter()
            .map(|s| format!("{} {} {}", s.stage, s.hash, entry_name(&s.container).unwrap_or("?")))
            .collect();
        named.join(", ")
    }
}

/// `LARP_DEPTH_ONLY_WAIT` (on; `=0` off): a draw into a depth target alone waits for its
/// pipeline as a dispatch does ([`Pending::lasting`]).
fn depth_only_waits() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_DEPTH_ONLY_WAIT")
            .map_or(true, |v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"));
        tracing::info!(on, "depth-only draws wait for their pipeline as dispatches do (LARP_DEPTH_ONLY_WAIT)");
        on
    })
}

/// What identifies a title pipeline across runs: its shaders, by stage and
/// container hash, and a preformatted `GraphicsState::describe()` string.
pub(crate) fn key_of_described<'a>(
    shaders: impl Iterator<Item = (&'a str, &'a str)>,
    described: &str,
) -> String {
    let mut key = blake3::Hasher::new();
    for (stage, hash) in shaders {
        key.update(stage.as_bytes());
        key.update(hash.as_bytes());
    }
    key.update(described.as_bytes());
    key.finalize().to_hex()[..32].to_owned()
}

/// What identifies a title pipeline across runs: its shaders, by stage and
/// container hash, and all its graphics state holds.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn key_of<'a>(shaders: impl Iterator<Item = (&'a str, &'a str)>, graphics: Option<&GraphicsState>) -> String {
    let described = graphics.map(GraphicsState::describe);
    key_of_described(shaders, described.as_deref().unwrap_or(""))
}

/// The title's name of a shader (`PS_<name>_<hash>_Wrapped`), as its
/// container holds it (diagnostics).
#[cfg(feature = "diagnostics")]
fn entry_name(container: &[u8]) -> Option<&str> {
    const END: &[u8] = b"_Wrapped";
    let end = container.windows(END.len()).position(|w| w == END)? + END.len();
    let start = container[..end]
        .iter()
        .rposition(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
        .map_or(0, |i| i + 1);
    std::str::from_utf8(&container[start..end]).ok()
}

/// A draw or dispatch with `p` was dropped while it was being made
/// (diagnostics): its first such drop is said at once, with the shaders'
/// names; how many there were, and in which frames, when it is made. (The
/// frame lines' counts of drops by reason cover one second in five.)
#[cfg(feature = "diagnostics")]
pub(crate) fn note_dropped(p: &Pending) {
    let frame = crate::frame::current();
    let mut dropped = p.dropped.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((count, _, last)) = dropped.as_mut() {
        *count += 1;
        *last = frame;
        return;
    }
    *dropped = Some((1, frame, frame));
    drop(dropped);
    tracing::debug!(
        frame,
        lasting = p.lasting(),
        shaders = %p.named(),
        "pipeline: a draw or dispatch dropped while it is being made (the first with this pipeline)"
    );
}

/// Why a pipeline has no host pipeline (diagnostics): its shaders that do
/// not translate, else "refused" or "being made"; `None` if it has one.
#[cfg(feature = "diagnostics")]
pub(crate) fn missing(p: &Pending) -> Option<String> {
    match p.made.get() {
        Some(Some(_)) => None,
        None => Some("being made".into()),
        Some(None) => {
            let failed: Vec<String> = p
                .shaders
                .iter()
                .filter(|s| matches!(s.translated.get(), Some(None)))
                .map(|s| format!("{} {}", s.stage, s.hash))
                .collect();
            Some(if failed.is_empty() {
                format!("refused {:?}", p.shaders)
            } else {
                failed.join(" + ")
            })
        }
    }
}

static KEEP_GRAPHICS_PIPELINES: OnceLock<bool> = OnceLock::new();

// The resident gameplay run reached about 65 GiB of process private commit.
// Warn about comparable workloads at startup without imposing a hard limit.
const STARTUP_COMMIT_HEADROOM_BYTES: u64 = 64 << 30;
const LOW_COMMIT_HEADROOM_BYTES: u64 = 8 << 30;
/// Stop retaining additional previously-drawn graphics pipelines once Windows
/// commit headroom drops below 4 GiB so 16-32 GiB PCs cannot OOM.
const DRAWN_LOW_COMMIT_HEADROOM_BYTES: u64 = 4 << 30;
const DRAWN_COMMIT_CHECK_STRIDE: u64 = 64;
const COMMIT_SAMPLE_INTERVAL: Duration = Duration::from_secs(30);

static DRAWN_COMMIT_LOW: AtomicBool = AtomicBool::new(false);
static DRAWN_COMMIT_WARNED: AtomicBool = AtomicBool::new(false);

fn parse_keep_drawn_pipelines(value: Option<&str>) -> bool {
    !value.is_some_and(|v| {
        matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
    })
}

fn keep_drawn_pipelines_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        // The same reading as the preload run's own check (`preload_asked`),
        // so `LARP_PRELOAD=0 ` (cmd keeps the space) is a normal run here too.
        let preload = preload_asked(std::env::var("LARP_PRELOAD").ok().as_deref());
        !preload && parse_keep_drawn_pipelines(std::env::var("LARP_KEEP_DRAWN_PIPELINES").ok().as_deref())
    })
}

fn drawn_commit_headroom_low(headroom_bytes: u64) -> bool {
    headroom_bytes < DRAWN_LOW_COMMIT_HEADROOM_BYTES
}

fn refresh_drawn_commit_guard() {
    if DRAWN_COMMIT_LOW.load(Ordering::Relaxed) {
        return;
    }
    if let Some(commit) = SystemCommit::sample()
        && drawn_commit_headroom_low(commit.headroom())
    {
        DRAWN_COMMIT_LOW.store(true, Ordering::Relaxed);
        if !DRAWN_COMMIT_WARNED.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                used_mib = commit.used >> 20,
                limit_mib = commit.limit >> 20,
                headroom_mib = commit.headroom() >> 20,
                floor_mib = DRAWN_LOW_COMMIT_HEADROOM_BYTES >> 20,
                "pipelines: Windows commit headroom fell below 4 GiB; pausing drawn-pipeline and quad mask variant retention to avoid OOM"
            );
        }
    }
}

/// The keys of the graphics pipelines draws of earlier runs asked for
/// (`super::created::drawn`), read once, the commit guard sampled first.
fn drawn_set() -> &'static std::collections::HashSet<String> {
    static DRAWN: OnceLock<std::collections::HashSet<String>> = OnceLock::new();
    DRAWN.get_or_init(|| {
        refresh_drawn_commit_guard();
        let drawn = super::created::drawn();
        tracing::info!(
            count = drawn.len(),
            paused_by_commit_guard = DRAWN_COMMIT_LOW.load(Ordering::Relaxed),
            "pipelines: graphics pipelines draws asked for in earlier runs are kept resident (LARP_KEEP_DRAWN_PIPELINES=0 to disable)"
        );
        drawn
    })
}

fn drawn_before(key: &str) -> bool {
    drawn_set().contains(key)
}

/// The host pipeline [`Pending::make`] ends with for a pipeline, or `None`
/// if it was passed over for its blob and released ([`Pending::release_if_unasked`]).
///
/// `skip`: the warm manifest passes it over (`super::manifest::Warm::Skip`)
/// without describing it; otherwise `describe` makes it, loads it or passes
/// it over for its blob on disk (`super::blobs::unless_on_disk`), returning
/// what it made and whether it passed it over. Passed over either way, it is
/// released only if nothing asked for it meanwhile: the warming decision was
/// taken before (`Pending::needs_blob_only`), and a draw that asked since
/// then, under the queue's lock, makes `release` refuse, so the pipeline is
/// made here (`host`) rather than left unmade for a draw waiting for it.
fn warm_or_make<T>(
    skip: bool,
    describe: impl FnOnce() -> (Option<T>, bool),
    release: impl FnOnce() -> bool,
    host: impl FnOnce() -> Option<T>,
) -> Option<Option<T>> {
    let (made, passed) = if skip { (None, true) } else { describe() };
    if !passed {
        return Some(made);
    }
    if release() {
        return None;
    }
    Some(host())
}

/// Which counters a pipeline [`warm_or_make`] passed over adds to:
/// `super::blobs::PASSED_OVER`, and `super::manifest::SKIPPED` when the warm
/// manifest passed it over (`skip`). Neither unless it was `released`: one a
/// draw asked for meanwhile is made after all, and is counted as made.
fn passed_over_counted(skip: bool, released: bool) -> (bool, bool) {
    (released, released && skip)
}

/// Forgets what this thread's last description left for the warm manifest
/// (`super::blobs::take_last_name`, `super::samplers::take_run_own`), before
/// [`Pending::make`] describes a pipeline: what it notes is that pipeline's.
fn forget_described() {
    let _ = super::blobs::take_last_name();
    let _ = super::samplers::take_run_own();
}

/// Whether a quad mask variant is kept resident once made: yes, unless the
/// Windows commit headroom fell below the drawn-pipeline floor
/// ([`refresh_drawn_commit_guard`]), which pauses this retention as it does
/// the drawn pipelines'.
fn keeps_quad_variant(is_quad_variant: bool, commit_low: bool) -> bool {
    kept_under_commit_guard(is_quad_variant, commit_low)
}

/// Whether a pipeline `wanted` resident is kept: not while the Windows
/// commit headroom is below the drawn-pipeline floor
/// ([`refresh_drawn_commit_guard`]). The one guard of the quad mask variants
/// ([`keeps_quad_variant`]) and of the world's load (`LARP_KEEP_WORLD_LOAD`,
/// [`world_load_may_mark`]).
fn kept_under_commit_guard(wanted: bool, commit_low: bool) -> bool {
    wanted && !commit_low
}

fn keep_drawn_pipeline(key: &str) -> bool {
    keep_drawn_pipelines_enabled() && !DRAWN_COMMIT_LOW.load(Ordering::Relaxed) && drawn_before(key)
}

/// Sets the startup policy before any host pipelines are created.
pub fn configure_graphics_pipeline_residency(keep: bool) {
    if KEEP_GRAPHICS_PIPELINES.set(keep).is_ok() {
        tracing::info!(keep_graphics_pipelines = keep, "pipelines: graphics pipeline residency");
        if keep {
            if let Some(commit) = SystemCommit::sample() {
                commit.report(STARTUP_COMMIT_HEADROOM_BYTES, "startup");
            } else {
                tracing::warn!("resident graphics pipelines: could not read Windows system commit");
            }
        }
    }
}

fn keep_graphics_pipelines() -> bool {
    KEEP_GRAPHICS_PIPELINES.get().copied().unwrap_or(false)
}

struct SystemCommit {
    used: u64,
    limit: u64,
}

impl SystemCommit {
    /// The system's commit charge and its limit, in bytes: the commit of every
    /// process together, and what the physical memory and the page files can
    /// back. `None` when the system does not answer.
    ///
    /// Not `K32GetPerformanceInfo`: it gives the same two but also counts every
    /// process, thread and handle, 4 ms a call with 380 processes, and pipeline
    /// creations read this. `GlobalMemoryStatusEx` gives the same commit total
    /// and limit (outside a job that caps commit) in about a microsecond.
    fn sample() -> Option<Self> {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..unsafe { std::mem::zeroed() }
        };
        // SAFETY: `dwLength` is initialized to the struct's exact size.
        if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 || m.ullTotalPageFile == 0 {
            return None;
        }
        Some(Self {
            used: m.ullTotalPageFile.saturating_sub(m.ullAvailPageFile),
            limit: m.ullTotalPageFile,
        })
    }

    fn headroom(&self) -> u64 {
        self.limit.saturating_sub(self.used)
    }

    fn report(&self, threshold: u64, phase: &str) {
        let used_mib = self.used >> 20;
        let limit_mib = self.limit >> 20;
        let headroom_mib = self.headroom() >> 20;
        if self.headroom() < threshold {
            tracing::warn!(
                phase, used_mib, limit_mib, headroom_mib,
                warning_below_mib = threshold >> 20,
                "resident graphics pipelines: Windows commit headroom is low. Close other apps, check the Windows page file, or disable pipeline retention and restart."
            );
        } else {
            tracing::info!(phase, used_mib, limit_mib, headroom_mib, "resident graphics pipelines: Windows system commit");
        }
    }
}

/// Graphics pipelines kept for draws, including those retained at warmup, compute
/// pipelines (all kept), and the graphics pipelines released as soon as
/// made because nothing had asked ([`Pending::make`]).
static KEPT_FOR_DRAWS: AtomicU64 = AtomicU64::new(0);
static KEPT_COMPUTE: AtomicU64 = AtomicU64::new(0);
static RELEASED: AtomicU64 = AtomicU64::new(0);

/// Signalled whenever a worker has made a pipeline.
static DONE: (Mutex<()>, Condvar) = (Mutex::new(()), Condvar::new());

/// Waiting allowed per title frame, over all threads.
const WAIT_BUDGET: Duration = Duration::from_millis(500);

/// Pipelines queued and not made yet.
static WAITING: AtomicU64 = AtomicU64::new(0);

/// Pipelines queued and not made yet (for the frame line).
pub(crate) fn waiting() -> u64 {
    WAITING.load(Ordering::Relaxed)
}

/// The host pipeline if it is made (or is made within the frame's budget);
/// queues it on first use.
pub(crate) fn ready(p: &Arc<Pending>) -> Option<&HostPipeline> {
    let frame = crate::frame::current();
    if p.asked.load(Ordering::Relaxed) == u64::MAX
        && p.asked.compare_exchange(u64::MAX, frame, Ordering::Relaxed, Ordering::Relaxed).is_ok()
    {
        if let Some(base) = &p.base {
            // The next start makes the variant with its pipeline ([`listed`]).
            super::created::note_quad(&base.key);
        }
        if !p.computes() {
            // The next start keeps it resident once made ([`drawn_before`]).
            super::created::note_drawn(&p.key);
        } else {
            // The next start keeps it resident under `LARP_KEEP_COMPUTE=dispatched` ([`keep_compute`]).
            super::created::note_dispatched(&p.key);
        }
    }
    let made = made_of(p.made.get());
    if made != Made::Yes {
        // Every ask is decided the same way, whatever a draw before it did:
        // the budget bounds the second ask as it bounded the first
        // (`ask_of`; it was lifted after one dropped draw, and a 690 ms
        // driver compile then became a 1,637 ms frame stop).
        match ask_of(
            made,
            p.lasting(),
            p.base.is_some(),
            pipeline_wait_budget(),
            quad_variant_waits(),
        ) {
            Ask::Draw | Ask::Failed => {}
            Ask::Skip => start(p, REQUESTED),
            Ask::Budget(budget) => {
                start(p, REQUESTED);
                wait_budgeted(p, frame, budget);
            }
            Ask::Full => {
                start(p, REQUESTED);
                if waits_for_all() {
                    wait_for(p, frame);
                } else {
                    wait(p, frame);
                    if p.made.get().is_none() && p.lasting() && p.asked.load(Ordering::Relaxed) == frame {
                        wait_lasting(p, frame);
                    }
                }
            }
        }
    }
    p.made.get()?.as_ref()
}

/// Where a pipeline stands when a draw or dispatch asks for it: what
/// [`Pending::made`] holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Made {
    /// Not made, and being made (a worker has it, or it is queued).
    Making,
    /// Made: the draw or dispatch runs.
    Yes,
    /// The make failed (a shader that does not translate, the host's
    /// refusal): the answer is kept as it is, and no ask waits for it.
    No,
}

/// Where [`Pending::made`] leaves a pipeline.
fn made_of(made: Option<&Option<HostPipeline>>) -> Made {
    match made {
        None => Made::Making,
        Some(Some(_)) => Made::Yes,
        Some(None) => Made::No,
    }
}

/// What an ask for a pipeline does: the whole policy, from where the
/// pipeline stands and the switches, with no clock in it. The budget is
/// decided per ask and nothing remembers an earlier drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    /// Made already: nothing to wait for.
    Draw,
    /// Its make failed: this draw or dispatch is dropped in place, counted
    /// apart ([`Missing::Failed`]), never waited for, and never drawn with
    /// another pipeline's objects.
    Failed,
    /// A quad mask variant whose base pipeline draws the frame instead: no
    /// wait, and no count, since a draw happens either way. Two routes reach
    /// it — the variant's own wait switch is off (`!quad_variant_waits`), or
    /// a budget is set, in which case that switch does not apply to it and it
    /// does not spend the budget the other pipelines' draws need.
    Skip,
    /// Not made: wait up to this, and drop the draw or dispatch if it is
    /// still not made then.
    Budget(Duration),
    /// Not made and no budget: wait until it is made. The A/B of
    /// `LARP_PIPELINE_WAIT_MS=off` (`0`), and lasting work
    /// ([`Pending::lasting`]).
    Full,
}

/// What an ask does: where it stands, and how long it may wait.
///
/// A failed make is decided before anything else and waits for nothing: the
/// frame draws without it and the next ask finds the same answer, which is
/// the fail-closed half of the policy (a pipeline is never drawn with the
/// wrong objects, and a failed one never costs a frame twice).
fn ask_of(
    made: Made,
    lasting: bool,
    is_quad_variant: bool,
    budget: Option<Duration>,
    quad_variant_waits: bool,
) -> Ask {
    match made {
        Made::Yes => Ask::Draw,
        Made::No => Ask::Failed,
        Made::Making => wait_of(lasting, is_quad_variant, budget, quad_variant_waits),
    }
}

/// How long an ask for a pipeline that is not made waits ([`ask_of`]).
///
/// The budget bounds every ask, not only the first: a draw it drops is one
/// frame of a missing effect, and the next frame asks again — where waiting
/// out a make is a frame the player sees stop. Lasting work keeps its
/// unbounded wait, because a drop there is not a missing effect but a wrong
/// one that outlives the frame (the title's decoration bake writes its
/// characters' skin once, in a target kept across frames), and `off`/`0`
/// restores the unbounded wait for everything as the A/B.
fn wait_of(
    lasting: bool,
    is_quad_variant: bool,
    budget: Option<Duration>,
    quad_variant_waits: bool,
) -> Ask {
    if lasting {
        return Ask::Full;
    }
    if is_quad_variant && !quad_variant_waits {
        return Ask::Skip;
    }
    match budget {
        Some(_) if is_quad_variant => Ask::Skip,
        Some(d) => Ask::Budget(d),
        None => Ask::Full,
    }
}

/// Which of the frame line's two counts a draw or dispatch that found no
/// host pipeline goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Missing {
    /// Its pipeline is still being made: this frame's draw is dropped, and
    /// the next frame's ask draws it.
    Unmade = 0,
    /// Its make failed: this draw is dropped, and no later one is drawn
    /// with the pipeline either.
    Failed = 1,
}

/// The count a draw or dispatch that found no host pipeline goes to
/// (`None`: the pipeline is there, and the draw ran).
fn missing_of(made: Made) -> Option<Missing> {
    match made {
        Made::Making => Some(Missing::Unmade),
        Made::No => Some(Missing::Failed),
        Made::Yes => None,
    }
}

/// The count a drop goes to when the pipeline is looked at a second time, in
/// [`note_missing`], after the ask was decided.
///
/// That read can land nanoseconds after the make did, so it is not
/// [`missing_of`]: a pipeline that was not there when the draw was dropped
/// belongs in a count even if it arrived since, or the counters would not add
/// up to the drops the frame line prints. Only which figure it lands in can
/// move, and only in the two directions a single `OnceLock` write allows: a
/// make that landed in that gap books `Unmade` (what was true when the ask was
/// decided), and one that failed there books `Failed`. One drop's split, never
/// a total.
fn counted_as(made: Made) -> Missing {
    missing_of(made).unwrap_or(Missing::Unmade)
}

/// Draws and dispatches dropped with their pipeline still being made, and
/// those dropped because its make failed: the two figures beside the frame
/// line's dropped count ([`take_waits`]), counted in release builds.
static DROPPED_UNMADE: AtomicU64 = AtomicU64::new(0);
static DROPPED_FAILED: AtomicU64 = AtomicU64::new(0);

/// The longest a budgeted ask actually waited for a pipeline since the last
/// [`take_waits`], in microseconds: what `LARP_PIPELINE_WAIT_MS` bounded in
/// the window, so a run can read the budget holding (or not) beside the
/// drops it caused.
static LONGEST_WAIT_US: AtomicU64 = AtomicU64::new(0);

/// Counts a draw or dispatch that found no host pipeline: with its pipeline
/// still being made, or its make failed ([`counted_as`]), apart from each
/// other. Two relaxed additions and a look at [`Pending::made`] — no lock, no
/// allocation, on the path a dropped draw takes.
pub(crate) fn note_missing(p: &Pending) {
    match counted_as(made_of(p.made.get())) {
        Missing::Unmade => DROPPED_UNMADE.fetch_add(1, Ordering::Relaxed),
        Missing::Failed => DROPPED_FAILED.fetch_add(1, Ordering::Relaxed),
    };
}

/// The figures since the last call: draws and dispatches dropped with their
/// pipeline still being made, those dropped because its make failed, and
/// the longest wait a budgeted ask spent (µs).
///
/// Read by the frame line every second and printed over every frame since
/// the last line, beside its dropped count: a run says "the freeze became N
/// dropped draws" with the first, and "F whose make failed" with the second.
pub(crate) fn take_waits() -> (u64, u64, u64) {
    (
        DROPPED_UNMADE.swap(0, Ordering::Relaxed),
        DROPPED_FAILED.swap(0, Ordering::Relaxed),
        LONGEST_WAIT_US.swap(0, Ordering::Relaxed),
    )
}

/// Whether a draw waits for its quad mask variant (`Pending::quad_of`)
/// being made, `LARP_QUAD_VARIANT_WAIT=1` (the earlier behaviour). By
/// default it does not: a variant not made yet is made on the thread that
/// waits for it, the title's, a graphics compile of up to 2.7 s in one run
/// at sea with the whole frame held. Drawn with its base pipeline meanwhile,
/// the draw covers the pixels the mask would leave out, for the frames until
/// the workers have made the variant.
fn quad_variant_waits() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("LARP_QUAD_VARIANT_WAIT").as_deref() == Ok("1");
        if on {
            tracing::info!("pipelines: draws wait for their quad mask variant being made (LARP_QUAD_VARIANT_WAIT)");
        }
        on
    })
}

fn parse_wait_budget(raw: Option<&str>) -> Option<Duration> {
    let ms = raw?.trim().parse::<u64>().ok()?;
    (ms > 0).then(|| Duration::from_millis(ms))
}

/// Opt-in wait budget (`LARP_PIPELINE_WAIT_MS=<ms>`) for graphics pipelines
/// that are not lasting, spent on **every** ask for one (`wait_of`), not
/// only its first. Unset or `0` (`off` in the launcher) keeps the unbounded
/// wait: the A/B of the budget, and of the frames it stops.
fn pipeline_wait_budget() -> Option<Duration> {
    static BUDGET: OnceLock<Option<Duration>> = OnceLock::new();
    *BUDGET.get_or_init(|| {
        let budget = parse_wait_budget(std::env::var("LARP_PIPELINE_WAIT_MS").ok().as_deref());
        if let Some(d) = budget {
            tracing::info!(
                budget_ms = d.as_millis() as u64,
                "pipelines: every ask for a graphics pipeline is budgeted, and its draw dropped past it \
                 (LARP_PIPELINE_WAIT_MS)"
            );
        }
        budget
    })
}

/// Whether a draw or dispatch whose pipeline is being made waits for it,
/// however long that takes: nothing is dropped for a pipeline that is
/// being made. On where the title's watchdog can be fed
/// ([`feed_watchdog_at`]: this build of the title); otherwise the frame's
/// budget ([`wait`]) and the waits past it ([`wait_lasting`]).
///
/// Two cold runs dropped the first frames of work the title
/// sets up once and then carries from frame to frame (hair strands, the
/// sky's and the lights' caches), and stayed wrong minutes after every
/// pipeline was made (hair broken, the scene darker); a warm run,
/// same build, dropped almost nothing and was right. A warm run's late
/// pipeline is rare (18 first drops in all of it) and costs one load or
/// compile (a tenth of a second mostly; graphics ones are made on the
/// waiting thread), so it is waited for too.
fn waits_for_all() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = HEARTBEAT.load(Ordering::Relaxed) != 0;
        tracing::info!(
            on,
            "pipelines: draws and dispatches wait for every pipeline being made, however long (where the title's \
             watchdog is fed)"
        );
        on
    })
}

/// How compute pipelines are retained after being made (`LARP_KEEP_COMPUTE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeepCompute {
    /// Keep every compute pipeline resident once made (the default).
    All,
    /// Keep only compute pipelines dispatched in earlier runs (`created::dispatched`).
    Dispatched,
}

/// The words `LARP_KEEP_COMPUTE` takes.
const KEEP_COMPUTE_WORDS: [&str; 2] = ["all", "dispatched"];

/// Parses `LARP_KEEP_COMPUTE`: `dispatched` selects selective retention;
/// unset, empty, `all`, or any unknown value (with a warning via
/// `larp_core::switch::word_in`) keeps every compute pipeline.
fn parse_keep_compute(value: Option<&std::ffi::OsStr>) -> KeepCompute {
    match larp_core::switch::word_in("LARP_KEEP_COMPUTE", value, &KEEP_COMPUTE_WORDS) {
        Some("dispatched") => KeepCompute::Dispatched,
        _ => KeepCompute::All,
    }
}

/// Whether a compute pipeline with `key` is kept resident once made, given the
/// parsed `LARP_KEEP_COMPUTE` mode, whether dispatches wait in full
/// ([`waits_for_all`]), the keys of compute pipelines dispatched in earlier
/// runs (`listed`), whether a dispatch has asked for this key in this run
/// (`dispatched`), whether the title is still held at its menu (`holding`,
/// [`holding_input`]), and the key.
///
/// Falls back to keeping every compute pipeline when `mode` is `All`, when
/// full waits are disabled, or when `listed` is empty (first run, or missing,
/// unreadable, or corrupt history). Keeps `key` from the making on once a
/// dispatch has asked for it this run (`dispatched`), and keeps every compute
/// pipeline made once the title is in play (`!holding`): a compute dispatch is
/// synchronous ([`Pending::lasting`]), so a pipeline released then would be
/// made again on the title thread at its first dispatch.
fn keep_compute_for(
    mode: KeepCompute,
    waits_for_all: bool,
    listed: &std::collections::HashSet<String>,
    dispatched: bool,
    holding: bool,
    key: &str,
) -> bool {
    match mode {
        KeepCompute::All => true,
        KeepCompute::Dispatched => {
            !waits_for_all || listed.is_empty() || dispatched || !holding || listed.contains(key)
        }
    }
}

/// Whether a compute pipeline is kept from its making on. Every one, unless
/// `LARP_KEEP_COMPUTE=dispatched`: then only the ones dispatches of earlier
/// runs asked for (`created::dispatched`), every one while none is listed,
/// only while a dispatch waits for a pipeline being made ([`waits_for_all`]),
/// every key a dispatch has asked for this run (`created::dispatched_now`),
/// and every one made once the hold is over ([`holding_input`] cleared).
/// The rest are made for their blob and released, or passed over where the blob
/// is on disk; a dispatch that asks for one waits while it is made again from
/// its blob (dispatches are [`Pending::lasting`]) and lists it for the next
/// start — once, and kept from then on.
fn keep_compute(key: &str) -> bool {
    static MODE: OnceLock<KeepCompute> = OnceLock::new();
    static LISTED: OnceLock<std::collections::HashSet<String>> = OnceLock::new();
    let mode = *MODE.get_or_init(|| {
        let mode = parse_keep_compute(std::env::var_os("LARP_KEEP_COMPUTE").as_deref());
        if mode == KeepCompute::Dispatched {
            tracing::info!(
                waits = waits_for_all(),
                "pipelines: only compute pipelines dispatched in earlier runs are kept once made, while dispatches wait \
                 for theirs (LARP_KEEP_COMPUTE=dispatched)"
            );
        }
        mode
    });
    if mode == KeepCompute::All || !waits_for_all() {
        return true;
    }
    let listed = LISTED.get_or_init(|| {
        let listed = super::created::dispatched();
        tracing::info!(
            count = listed.len(),
            "pipelines: compute pipelines dispatched in earlier runs (LARP_KEEP_COMPUTE)"
        );
        listed
    });
    keep_compute_for(mode, true, listed, super::created::dispatched_now(key), holding_input(), key)
}

/// The title's watchdog heartbeat (0: not known for this build).
static HEARTBEAT: AtomicUsize = AtomicUsize::new(0);

/// The title's watchdog heartbeat is at `at` (`larp_loader::watchdog_heartbeat`).
pub(crate) fn feed_watchdog_at(at: usize) {
    HEARTBEAT.store(at, Ordering::Relaxed);
    feeder();
}

/// Whether the watchdog is fed for the whole run and not only while a title
/// thread waits for a pipeline: with GPU-based validation on
/// (`LARP_D3D12_GBV` with the debug layer; [`crate::host::d3d12_gbv_on`]). Validation
/// patches every shader, a pipeline's first use then takes a third of a
/// second to a second with no title thread in [`wait_for`], and the
/// world's first frame outlasts the watchdog's 30 seconds (one run
/// was ended by the watchdog). A frame's time under validation
/// says nothing the watchdog should judge.
fn feeds_always() -> bool {
    crate::host::d3d12_gbv_on()
}

/// Title threads waiting in [`wait_for`] now.
static IN_WAIT: AtomicU64 = AtomicU64::new(0);

/// A stretch of time in which title threads waited for pipelines
/// ([`wait_for`]), from the first wait to the last one's end with less
/// than a second between waits.
struct Episode {
    began: Instant,
    frame: u64,
    /// Library loads and compiles so far when it began, and those made by
    /// title threads ([`MADE_HERE`]).
    made: u64,
    here: u64,
    waits: u64,
    longest: Duration,
    /// When the last wait ended (`None` while one is under way).
    ended: Option<Instant>,
    /// When it was last said while under way ([`tell_episode`]).
    told: Option<Instant>,
}

static EPISODE: Mutex<Option<Episode>> = Mutex::new(None);

/// Library loads and compiles so far.
fn made_so_far() -> u64 {
    super::blobs::MADE.load(Ordering::Relaxed) + super::blobs::LOADED.load(Ordering::Relaxed)
}

/// Episodes under a second, and their milliseconds (said in the
/// "host pipelines: all made" line).
static SHORT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Every microsecond a title thread spent in a pipeline wait scope, sampled
/// or not, including time in a compile past the frame's budget. Sequential
/// waits for one draw add up; the scopes do not nest.
static BLOCKED_US: AtomicU64 = AtomicU64::new(0);

/// [`BLOCKED_US`] in ms, for the log.
fn blocked_ms() -> f64 {
    BLOCKED_US.load(Ordering::Relaxed) as f64 / 1e3
}

/// Waits for `p` until it is made: on this thread if no worker has taken
/// it, else until the worker is done. The watchdog is fed meanwhile
/// ([`feeder`]).
///
/// A compute pipeline is made here too, not put at the front of the queue
/// for a worker: in one cold run a thread that waited hid the title's next
/// dispatch, so one pipeline was made at a time (240 compute
/// pipelines, one or two in flight, 7 of the 8 workers idle). With every
/// pipeline queued at creation ([`created`]) the workers are all busy, and
/// a pipeline put at the front waited for one of them to come free; made
/// here, the title's next need is a compiler of its own beside the
/// workers. (The budgeted waits leave compute to the workers: a compile
/// can take many seconds, and those waits can end.)
fn wait_for(p: &Arc<Pending>, frame: u64) {
    let _zone = larp_tracy::zone!("pipeline: wait until made");
    feeder();
    if IN_WAIT.fetch_add(1, Ordering::Relaxed) == 0 {
        let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
        match episode.as_mut() {
            Some(e) => e.ended = None,
            None => {
                *episode = Some(Episode {
                    began: Instant::now(),
                    frame,
                    made: made_so_far(),
                    here: MADE_HERE.load(Ordering::Relaxed),
                    waits: 0,
                    longest: Duration::ZERO,
                    ended: None,
                    told: None,
                })
            }
        }
    }
    let started = Instant::now();
    let here = claim(p);
    if here {
        let _noted = crate::stall::doing(crate::stall::Doing::PipelineMake, frame);
        make_here(p);
    } else {
        let _noted = crate::stall::doing(crate::stall::Doing::PipelineWait, frame);
        // A worker took it ([`claim`] saw it taken, and [`Queue::pop`] set
        // its maker under the same lock): it runs below normal, this thread
        // does not, so it is raised for as long as it makes it.
        boost_maker(p);
        let (lock, done) = &DONE;
        let mut held = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut said = Duration::from_secs(60);
        while p.made.get().is_none() {
            held = done.wait_timeout(held, Duration::from_secs(1)).unwrap_or_else(|e| e.into_inner()).0;
            if started.elapsed() >= said {
                said *= 2;
                tracing::warn!(
                    s = started.elapsed().as_secs(),
                    being_made = waiting(),
                    shaders = ?p.shaders,
                    "pipeline: a draw or dispatch is still waiting for it"
                );
            }
        }
    }
    let waited = started.elapsed();
    BLOCKED_US.fetch_add(waited.as_micros() as u64, Ordering::Relaxed);
    if long_in_play(waited, holding_input()) {
        // Said for the first 16 and then at each power of two: which pipeline
        // a frame of the world stood for, and whether this thread made it.
        static SAID: AtomicU64 = AtomicU64::new(0);
        let nth = SAID.fetch_add(1, Ordering::Relaxed) + 1;
        if nth <= 16 || nth.is_power_of_two() {
            let (from_blob, compiled) = super::blobs::in_play_counts();
            tracing::info!(
                ms = waited.as_millis() as u64,
                made_by_this_thread = here,
                compute = p.computes(),
                lasting = p.lasting(),
                shaders = ?p.shaders,
                nth,
                frame,
                pso = %p.key(),
                quad = p.base.is_some(),
                base_pso = p.base.as_ref().map(|base| base.key()),
                created_in_play = from_blob.n + compiled.n,
                created_in_play_from_blob = from_blob.n,
                from_blob_driver_ms = format_args!("{:.1}", from_blob.total_ms),
                from_blob_longest_ms = format_args!("{:.1}", from_blob.longest_ms),
                created_in_play_compiled = compiled.n,
                compiled_driver_ms = format_args!("{:.1}", compiled.total_ms),
                compiled_longest_ms = format_args!("{:.1}", compiled.longest_ms),
                blocked_ms_total = format_args!("{:.3}", blocked_ms()),
                "pipeline: a draw or dispatch waited for its pipeline in play"
            );
        }
    }
    let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = episode.as_mut() {
        e.waits += 1;
        e.longest = e.longest.max(waited);
        if IN_WAIT.fetch_sub(1, Ordering::Relaxed) == 1 {
            e.ended = Some(Instant::now());
        }
    } else {
        IN_WAIT.fetch_sub(1, Ordering::Relaxed);
    }
}

/// A wait for a pipeline long enough to be seen as a hitch.
const LONG_WAIT: Duration = Duration::from_millis(250);

/// Whether a wait of `waited` is said in the log ([`wait_for`]): a long one
/// once the title has its input (while it is held at its menu every draw
/// waits for the pipelines being made, and the count across the top says so).
fn long_in_play(waited: Duration, holding: bool) -> bool {
    !holding && waited >= LONG_WAIT
}

/// Ends the episode if no wait is under way and the last ended a second
/// ago or more: said in a line if it took a second or more.
fn end_episode() {
    let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(e) = episode.as_ref() else { return };
    let Some(ended) = e.ended else { return };
    if IN_WAIT.load(Ordering::Relaxed) != 0 || ended.elapsed() < Duration::from_secs(1) {
        return;
    }
    let took = ended.duration_since(e.began);
    if took >= Duration::from_secs(1) {
        let (from_blob, compiled) = super::blobs::in_play_counts();
        tracing::debug!(
            frames_begun_meanwhile = crate::frame::current().saturating_sub(e.frame),
            first_frame = e.frame,
            s = format_args!("{:.1}", took.as_secs_f64()),
            pipelines_made_meanwhile = made_so_far().saturating_sub(e.made),
            made_by_title_threads = MADE_HERE.load(Ordering::Relaxed).saturating_sub(e.here),
            created_in_play = from_blob.n + compiled.n,
            created_in_play_from_blob = from_blob.n,
            from_blob_driver_ms = format_args!("{:.1}", from_blob.total_ms),
            from_blob_longest_ms = format_args!("{:.1}", from_blob.longest_ms),
            created_in_play_compiled = compiled.n,
            compiled_driver_ms = format_args!("{:.1}", compiled.total_ms),
            compiled_longest_ms = format_args!("{:.1}", compiled.longest_ms),
            blocked_ms_total = format_args!("{:.3}", blocked_ms()),
            waits = e.waits,
            longest_s = format_args!("{:.1}", e.longest.as_secs_f64()),
            still_being_made = waiting(),
            "pipelines: title threads waited for pipelines being made"
        );
    } else {
        SHORT[0].fetch_add(1, Ordering::Relaxed);
        SHORT[1].fetch_add(took.as_millis() as u64, Ordering::Relaxed);
    }
    *episode = None;
}

/// Says an episode under way every 30 s (its end is said by
/// [`end_episode`]; in one run it never ended, and no single wait reached
/// the minute that [`wait_for`] warns at): how long so far, the pipelines
/// made meanwhile (by anyone: loaded or compiled), and who is making what.
fn tell_episode() {
    const EVERY: Duration = Duration::from_secs(30);
    let mut episode = EPISODE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(e) = episode.as_mut() else { return };
    if e.told.unwrap_or(e.began).elapsed() < EVERY {
        return;
    }
    e.told = Some(Instant::now());
    let workers = WORKERS.load(Ordering::Relaxed);
    let busy = BUSY.load(Ordering::Relaxed);
    tracing::debug!(
        s = e.began.elapsed().as_secs(),
        first_frame = e.frame,
        frames_begun_meanwhile = crate::frame::current().saturating_sub(e.frame),
        pipelines_made_meanwhile = made_so_far().saturating_sub(e.made),
        made_by_title_threads = MADE_HERE.load(Ordering::Relaxed).saturating_sub(e.here),
        waits_ended = e.waits,
        title_threads_waiting = IN_WAIT.load(Ordering::Relaxed),
        title_threads_making = HERE_NOW.load(Ordering::Relaxed),
        workers_making = busy,
        workers_idle = workers.saturating_sub(busy),
        being_made = waiting(),
        "pipelines: title threads are waiting for pipelines being made (every 30 s while it lasts)"
    );
}

/// Starts, once, the thread that feeds the title's watchdog twice a second
/// while pipelines are queued or being made ([`WAITING`]) or a title thread
/// waits for one, or all the time ([`feeds_always`]) (its heartbeat changes,
/// as when the title advances: the watchdog ends the title after 30 seconds
/// without a change), and ends the wait episodes ([`end_episode`]).
///
/// While the queue is not empty, and not only while a title thread waits
/// in here: at its start the title maps its memory pool for some hundred
/// frames' worth of time without ending a frame, in no call of ours, and
/// that stretch grows with what the workers compile beside it (2.3 s with
/// every pipeline loaded from its blob in one run; with the blobs refused
/// and compiled anew, 88 s in another, and three more were ended by
/// the watchdog 30 s into it with no wait of ours under way).
fn feeder() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new().name("larp-watchdog-feed".into()).spawn(|| {
            let mut fed = false;
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let at = HEARTBEAT.load(Ordering::Relaxed);
                if at != 0
                    && (WAITING.load(Ordering::Relaxed) != 0
                        || IN_WAIT.load(Ordering::Relaxed) != 0
                        || AT_PHASES.load(Ordering::Relaxed)
                        || feeds_always())
                {
                    // SAFETY: the heartbeat of this build of the title
                    // (`larp_loader::watchdog_heartbeat`), an aligned
                    // 8-byte value in its mapped data; the title only
                    // stores times there and compares them.
                    unsafe { (*(at as *const AtomicU64)).fetch_add(1, Ordering::Relaxed) };
                    FEEDS.fetch_add(1, Ordering::Relaxed);
                    if !fed {
                        fed = true;
                        if feeds_always() {
                            tracing::info!("title's watchdog: fed for the whole run (GPU-based validation is on)");
                        } else {
                            tracing::info!("title's watchdog: fed while pipelines are being made");
                        }
                    }
                }
                end_episode();
                tell_episode();
            }
        });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "title's watchdog: no thread to feed it");
        }
    });
}

/// Times the watchdog was fed ([`feeder`]).
static FEEDS: AtomicU64 = AtomicU64::new(0);

/// The waits past the frame's budget ([`wait_lasting`]) go only to work
/// the title asks for once (as first made they did not):
///
/// - Only in the frame a pipeline is first asked for. A program the title
///   runs every frame asks again in the next one and loses one frame's
///   output; one it runs once has no next frame. At world entry in one cold run
///   753 pipelines' lasting work and 562 others
///   were dropped in one frame; "made after drops" showed most of them
///   running every frame (CS_ComputeImposterTransform: 16,294 dispatches
///   dropped over 54 frames), and 15 of the 17 waits were lost, at
///   4 s a frame, until the 60 s the run had were gone.
/// - The pipeline waited for goes to the front of the queue: it waited
///   behind the 1,145 asked for before it, which a 4 s wait cannot outlast.
/// - In place of 60 s per run: waits bank a quarter of the time that
///   passes, up to this, so later once-work (a character baked as it
///   streams in) still finds some, and frames are held for no more than a
///   quarter of any long stretch.
const LASTING_BANK: Duration = Duration::from_secs(8);

/// Puts `p`, asked for and not taken by a worker yet, at the front of the queue.
fn bump(p: &Arc<Pending>) {
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if p.queue_state.load(Ordering::Relaxed) == REQUESTED {
        // The entry further back is passed over once a worker has taken it.
        queue.requested.push_front(p.clone());
    }
}

/// A draw or dispatch keeps what it would write when its pipeline is still
/// being made:
///
/// - A graphics pipeline no worker has taken yet is made by the title's
///   thread that waits for it, within the frame's wait ([`wait`]), not
///   behind the queued ones. In one run the workers were
///   at the compute programs a change had made new (1,757 queued), and the
///   decoration bake's first draw (`PS_BakeDecorations`) waited
///   its 500 ms for one of them to come free and was dropped: its pipeline
///   was made 0.8 s after its first bind, the driver's part in 11 ms.
///   Graphics pipelines took a driver at most 2.1 s in those runs
///   (90% under 0.45 s); compute pipelines up to 14 s (90% under 2.6 s),
///   and are left to the workers.
/// - A draw or dispatch whose loss lasts ([`Pending::lasting`]) waits on
///   past the frame's wait ([`wait_lasting`]).
///
/// Takes `p` from the queue for the calling thread to make, if it is queued
/// and no worker has taken it ([`Queue::pop`] passes it over then); whether
/// it did.
fn claim(p: &Pending) -> bool {
    let _queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let state = p.queue_state.load(Ordering::Relaxed);
    if state != QUEUED && state != REQUESTED {
        return false;
    }
    p.queue_state.store(MAKING, Ordering::Relaxed);
    // This thread's take, as a worker's is at its pop ([`took`]).
    took(true);
    true
}

/// Makes `p` on this thread ([`claim`]ed): counted as a worker counts it,
/// and the last one made says the queue ran out as a worker would (in one run
/// title threads made the last ones of world entry, and the "all
/// made" line after it never came).
///
/// Its creation is counted towards the in-play split
/// ([`super::blobs::in_play`]).
fn make_here(p: &Pending) {
    HERE_NOW.fetch_add(1, Ordering::Relaxed);
    super::blobs::in_play(|| p.make());
    HERE_NOW.fetch_sub(1, Ordering::Relaxed);
    MADE_HERE.fetch_add(1, Ordering::Relaxed);
    finished();
}

/// Pipelines made by the title's threads that waited for them ([`claim`]).
static MADE_HERE: AtomicU64 = AtomicU64::new(0);
/// Title threads making a pipeline now ([`make_here`]), workers making one
/// now, and workers started ([`workers`]).
static HERE_NOW: AtomicU64 = AtomicU64::new(0);
static BUSY: AtomicU64 = AtomicU64::new(0);
static WORKERS: AtomicU64 = AtomicU64::new(0);

/// Pipelines being made now, by workers and by title threads.
pub(crate) fn making_now() -> u64 {
    BUSY.load(Ordering::Relaxed) + HERE_NOW.load(Ordering::Relaxed)
}

/// What all of a frame's waits past its budget may take ([`wait_lasting`]).
const LASTING_FRAME: Duration = Duration::from_secs(4);

/// Waits on for `p` after the frame's budget ([`wait`]) when what its draw
/// or dispatch writes would be lost for good: up to [`LASTING_FRAME`] for
/// all of a frame's such waits together, and what is banked
/// ([`LASTING_BANK`]), so no frame is held anywhere near the title's watchdog (about 30 s
/// without its main thread advancing, `larp-loader` `hooks`). A compute
/// pipeline is waited for, not made here: one can take a driver many
/// seconds, and a wait can end.
fn wait_lasting(p: &Arc<Pending>, frame: u64) {
    let _zone = larp_tracy::zone!("pipeline: wait past the frame's budget");
    /// The frame `frame_spent` is of; what was taken of it; what is
    /// banked ([`LASTING_BANK`]) and when that was last counted.
    struct Spent {
        frame: u64,
        frame_spent: Duration,
        bank: Option<(Duration, Instant)>,
    }
    static SPENT: Mutex<Spent> = Mutex::new(Spent {
        frame: u64::MAX,
        frame_spent: Duration::ZERO,
        bank: None,
    });
    let left = {
        let mut spent = SPENT.lock().unwrap_or_else(|e| e.into_inner());
        if spent.frame != frame {
            (spent.frame, spent.frame_spent) = (frame, Duration::ZERO);
        }
        let now = Instant::now();
        let (banked, at) = spent.bank.unwrap_or((LASTING_BANK, now));
        let room = (banked + now.duration_since(at) / 4).min(LASTING_BANK);
        spent.bank = Some((room, now));
        let left = LASTING_FRAME.saturating_sub(spent.frame_spent).min(room);
        spent.frame_spent += left;
        if let Some((banked, _)) = spent.bank.as_mut() {
            *banked = banked.saturating_sub(left);
        }
        left
    };
    if left.is_zero() {
        return;
    }
    let started = Instant::now();
    if !p.computes() && claim(p) {
        make_here(p);
    } else {
        bump(p);
        until_made(p, left);
    }
    let whole = started.elapsed();
    BLOCKED_US.fetch_add(whole.as_micros() as u64, Ordering::Relaxed);
    let waited = whole.min(left);
    {
        let mut spent = SPENT.lock().unwrap_or_else(|e| e.into_inner());
        if spent.frame == frame {
            spent.frame_spent = spent.frame_spent.saturating_sub(left - waited);
        }
        if let Some((banked, _)) = spent.bank.as_mut() {
            *banked = (*banked + (left - waited)).min(LASTING_BANK);
        }
    }
    let kept = p.made.get().is_some();
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        tracing::debug!(
            frame,
            ms = waited.as_millis() as u64,
            kept,
            "pipeline: a draw or dispatch whose loss would last waited for it past the frame's budget (the first)"
        );
    });
    KEPT[usize::from(!kept)].fetch_add(1, Ordering::Relaxed);
    KEPT_MS.fetch_add(waited.as_millis() as u64, Ordering::Relaxed);
}

/// Waits past the frames' budgets ([`wait_lasting`]) that ended with the
/// pipeline made, and those that did not; and their milliseconds.
static KEPT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static KEPT_MS: AtomicU64 = AtomicU64::new(0);

/// Waits until `p` is made or `left` has passed. At each wake the worker
/// making it, once one has taken it, is raised to normal priority
/// ([`boost_maker`]), outside `DONE`'s lock; `made` is looked at under the
/// lock before each wait, and set before the lock is taken to notify, so no
/// notification is missed. A pipeline still queued when the wait begins has
/// no maker to raise, and the next wake may be its own completion: the
/// worker that takes it raises itself then, the ask being made before
/// ([`boost_on_pop`]).
fn until_made(p: &Pending, left: Duration) {
    let started = Instant::now();
    let (lock, done) = &DONE;
    loop {
        boost_maker(p);
        let held = lock.lock().unwrap_or_else(|e| e.into_inner());
        if p.made.get().is_some() {
            break;
        }
        let rest = left.saturating_sub(started.elapsed());
        if rest.is_zero() {
            break;
        }
        let _ = done.wait_timeout(held, rest).unwrap_or_else(|e| e.into_inner());
    }
}

/// The key of the quad mask variant of the pipeline with `key`.
fn quad_key(key: &str) -> String {
    blake3::hash(format!("{key} quad mask").as_bytes()).to_hex()[..32].to_owned()
}

/// Title pipelines by key: the title's creation of one the list named
/// gets the one queued or made already, and so does a second creation of
/// the same.
static SHARED: Mutex<Option<HashMap<String, Arc<Pending>>>> = Mutex::new(None);

/// The one pipeline with `p`'s key.
pub(crate) fn shared(p: Pending) -> Arc<Pending> {
    let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    shared.get_or_insert_with(HashMap::new).entry(p.key.clone()).or_insert_with(|| Arc::new(p)).clone()
}

/// What a creation is, as the preload-on-creation policy sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Its one stage is a compute shader: a dispatch is synchronous, so the
    /// create it waits for is paid inside the title's own frame.
    Compute,
    /// A graphics pipeline a draw asked for in an earlier run
    /// (`drawn-pipelines.txt`, [`drawn_before`]).
    GraphicsDrawn,
    /// Any other graphics pipeline.
    GraphicsOther,
}

/// `kind`'s creation kind: `computes` from its stages, and `drawn` asked only
/// once it is a graphics pipeline (a compute pipeline is never in the drawn
/// list — only draws are noted).
fn kind_of(computes: bool, drawn: impl FnOnce() -> bool) -> Kind {
    if computes {
        Kind::Compute
    } else if drawn() {
        Kind::GraphicsDrawn
    } else {
        Kind::GraphicsOther
    }
}

/// [`kind_of`] for the title's creation of `p`.
fn creation_kind(p: &Pending) -> Kind {
    kind_of(p.computes(), || drawn_before(&p.key))
}

/// Whether a creation [`queue_skips_warmed`] would leave to its first use is
/// queued at its creation instead: a compute one, and only with
/// `LARP_PRELOAD_ON_CREATION` on (off by default).
///
/// Compute dispatches are synchronous: a compute pipeline deferred to its
/// first dispatch can cost seconds of the opening sequence while the title's
/// clock runs. Graphics keeps [`queue_skips_warmed`]'s answer here — the drawn
/// ones and the rest are left to their first draw, which a load window queues
/// instead for the warmed ones ([`load_marks`]), not this.
///
/// `kind` is not asked when the switch is off, so a normal run pays nothing
/// for it.
fn preload_on_creation(on: bool, kind: impl FnOnce() -> Kind) -> bool {
    on && kind() == Kind::Compute
}

/// `LARP_PRELOAD_ON_CREATION`: on for `1`, `on`, `true` or `yes`, case and
/// surrounding whitespace ignored. Anything else, unset and `0 ` (cmd keeps
/// the space in `set LARP_PRELOAD_ON_CREATION=0 && ...`) among them, is off.
fn parse_preload_on_creation(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

fn preload_on_creation_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_preload_on_creation(std::env::var("LARP_PRELOAD_ON_CREATION").ok().as_deref());
        if on {
            tracing::info!(
                "pipelines (LARP_PRELOAD_ON_CREATION): a compute pipeline the lazy path would leave to its \
                 first dispatch is made at its creation"
            );
        }
        on
    })
}

/// Hands `p` to the workers unless it is queued or made, or one of its
/// shaders is skipped (`LARP_SKIP_PIPELINES`).
fn queue(p: &Arc<Pending>) {
    // One made and released already has its blob: its first draw makes it,
    // unless a load window marked it ([`load_marks`]): a blob on disk is not
    // a live pipeline, so that one is made and kept now — every creation in
    // the world's load with `LARP_KEEP_WORLD_LOAD` on (the default), and any
    // load window's warmed ones with it off (row 3 of the register: the draw
    // that would make it is the frame's stop). A compute one is made and kept
    // now once the hold is over ([`queue_skips_warmed`]): a dispatch waits for
    // its pipeline synchronously, so it is never left to its first dispatch.
    let computes_in_play = p.computes() && !holding_input();
    let preloaded = if queue_skips_warmed(
        p.warmed.load(Ordering::Relaxed),
        p.world.load(Ordering::Relaxed),
        computes_in_play,
    ) {
        // A compute one is made now instead with `LARP_PRELOAD_ON_CREATION`
        // ([`preload_on_creation`]): a dispatch is synchronous, and its create
        // on the dispatch thread is a frame's stop, not a missing effect.
        if !preload_on_creation(preload_on_creation_enabled(), || creation_kind(p)) {
            SKIPPED_WARMED.fetch_add(1, Ordering::Relaxed);
            return;
        }
        true
    } else {
        false
    };
    if super::skipped_shader(&p.shaders).is_none() && !p.shaders.is_empty() {
        start(p, QUEUED);
        // Counted where it is queued, not where the decision is taken: a
        // creation `LARP_SKIP_PIPELINES` then passes over was not queued.
        if preloaded {
            PRELOADED_ON_CREATION.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Creations [`queue`] left to their first draw ([`queue_skips_warmed`]), the
/// hole `LARP_PRELOAD_ON_CREATION` narrows.
static SKIPPED_WARMED: AtomicU64 = AtomicU64::new(0);

/// Creations `LARP_PRELOAD_ON_CREATION` queued at their creation instead.
static PRELOADED_ON_CREATION: AtomicU64 = AtomicU64::new(0);

/// Whether [`queue`] leaves a pipeline to its first draw: one warmed from
/// its blob and released, unless a load window marked it ([`load_marks`]) or
/// it is a compute pipeline the title creates once the hold is over
/// (`computes_in_play`).
///
/// A compute pipeline is never left to its first dispatch: a dispatch waits
/// for its pipeline synchronously and for as long as it takes
/// ([`Pending::lasting`], `Ask::Full` → `wait_for`), where a draw is dropped
/// for one frame by the budget. `LARP_KEEP_COMPUTE=dispatched` releases the
/// compute pipelines the history does not name while the title is held at its
/// menu; one the title creates again in play is made now by a worker and kept
/// ([`keep_compute_for`]'s `!holding`), not left warm-and-released for the
/// dispatch that would remake it on the title thread. With the default
/// (`all`) a compute pipeline is never released unasked, so its `warmed` is
/// never set and nothing here changes.
fn queue_skips_warmed(warmed: bool, marked: bool, computes_in_play: bool) -> bool {
    warmed && !marked && !computes_in_play
}

/// At the title's creation of a pipeline: the one with its key, queued for
/// the workers. The first creation starts the listed ones ([`listed`]).
pub(crate) fn created(p: Pending) -> Arc<Pending> {
    static LISTED: std::sync::Once = std::sync::Once::new();
    LISTED.call_once(listed);
    CREATED[usize::from(p.computes())].fetch_add(1, Ordering::Relaxed);
    let p = shared(p);
    // A load window (after the menu's hold, before the render phases): marked
    // to be made and kept at once ([`marks_at_creation`]) — every creation in
    // the world's load with `LARP_KEEP_WORLD_LOAD` (on unless `0`), and the
    // warmed-and-released ones without it, whose making is a read of the blob
    // they left on disk. Otherwise these are made and let go with nothing
    // asking, and the world's first frames make them again at their draws
    // (139 in the first second of one run, a 1.6 s frame).
    let keep = keep_world_load();
    mark_at_creation(p.computes(), &p.warmed, &p.world, keep, in_load_window, || world_load_admits(&p));
    queue(&p);
    // `LARP_QUAD_PREWARM`: a creation before the render phases (the menu's
    // set, the world's load) has its quad mask variant queued with it, so
    // that the hold and the load make both, and keep it (`keeps_quad_variant`,
    // under the commit guard). Without it, on a start with no list of
    // variants (a new install) each variant's first draw finds none: drawn
    // whole with its base pipeline until the workers have made it
    // (`Ask::Skip`, the dithered fade-in flickering), or
    // made on the draw thread with `LARP_QUAD_VARIANT_WAIT=1`. `shared` and
    // the queue hand back the one already queued or made, so a variant is
    // never queued twice.
    if quad_prewarm()
        && !PHASES_DONE.load(Ordering::Relaxed)
        && let Some(g) = p.graphics.as_deref()
        && g.takes_quad_mask()
    {
        let q = shared(Pending::quad_of(&p));
        if q.made.get().is_none() {
            queue(&q);
            QUAD_AT_CREATION.fetch_add(1, Ordering::Relaxed);
        }
    }
    p
}

/// Pipelines made and kept because the title created them inside a load
/// window ([`Pending::world`], [`load_marks`]).
static WORLD_LOAD_KEPT: AtomicU64 = AtomicU64::new(0);

/// Creations inside a load window that were warmed from a blob and released
/// before, and that this path then **made and kept** ([`load_marks`]'s `warmed`
/// arm, row 3 of the register). Counted in [`Pending::make`], where the making
/// happens, and only where it produced a host pipeline the load keeps
/// ([`made_at_load`]): a mark whose make was passed over, left out or dropped by
/// the commit guard **at that moment** is not counted then — the mark and
/// `warmed` are both latched, so a later make of the same pipeline (a draw's,
/// after the guard cleared) can still count it, after the line has printed.
/// The printed number is a lower bound on this path's makes, then, and never a
/// count of marks that made nothing. It counts a warmed creation the switch
/// marked as well (a count of makes, not of arms), and it does not say how long
/// any of them took or whether a draw found it made: [`WORLD_LOAD_MARKED`] is
/// the marks this path was admitted for and [`WORLD_LOAD_KEPT`] the kept total
/// of both arms, printed beside it.
static WARMED_AT_LOAD: AtomicU64 = AtomicU64::new(0);

/// Whether a [`Pending::make`] counts as one a load window made: a host
/// pipeline came out of it (`made`), the load keeps it (`kept`, which is
/// `Pending::world` with the commit guard applied *at the make*), and it was
/// warmed from a blob and released before (`warmed`).
fn made_at_load(made: bool, kept: bool, warmed: bool) -> bool {
    made && kept && warmed
}

/// The fewest creations the world's load marks to keep, and the most when
/// the Windows commit headroom is under every one of [`WORLD_LOAD_TIERS`] or
/// unknown: the world's first second made 139 at their draws in one run, so
/// this covers the entry burst while bounding what an 8-12 GB card or a
/// 16-32 GB PC holds extra.
const WORLD_LOAD_FLOOR: usize = 256;

/// The larger caps, the highest first: from this much Windows commit
/// headroom (bytes), at most this many creations.
const WORLD_LOAD_TIERS: [(u64, usize); 2] = [(16 << 30, 1024), (8 << 30, 512)];

/// The most creations the world's load marks to keep, for the Windows commit
/// headroom when the menu's hold ended: the cap of the first of
/// [`WORLD_LOAD_TIERS`] it reaches, else (or unread) [`WORLD_LOAD_FLOOR`].
fn world_load_cap(headroom_bytes: Option<u64>) -> usize {
    headroom_bytes
        .and_then(|headroom| WORLD_LOAD_TIERS.iter().find(|(from, _)| headroom >= *from))
        .map_or(WORLD_LOAD_FLOOR, |(_, cap)| *cap)
}

/// [`world_load_cap`] as read when the hold ended ([`note_hold_ended`]); the
/// floor until then, so a creation that sees the window open before it sees
/// this store is bounded by the floor.
static WORLD_LOAD_CAP: AtomicUsize = AtomicUsize::new(WORLD_LOAD_FLOOR);

/// Creations the world's load has marked ([`world_load_admits`]).
static WORLD_LOAD_MARKED: AtomicU64 = AtomicU64::new(0);

/// Whether one more creation in the world's load may be marked to keep: not
/// past [`WORLD_LOAD_CAP`], and not once Windows commit headroom is low (the
/// same 4 GiB floor that pauses drawn-pipeline retention). The cap is shared
/// by the switch's marks and the window's warmed ones ([`load_marks`]): both
/// are said by `WORLD_LOAD_MARKED`.
fn world_load_admits(p: &Pending) -> bool {
    if p.world.load(Ordering::Relaxed) {
        return true;
    }
    let cap = WORLD_LOAD_CAP.load(Ordering::Relaxed);
    let marked = WORLD_LOAD_MARKED.load(Ordering::Relaxed);
    if world_load_reads_commit(marked, cap) {
        refresh_drawn_commit_guard();
    }
    if !world_load_may_mark(marked, cap, DRAWN_COMMIT_LOW.load(Ordering::Relaxed)) {
        return false;
    }
    take_world_load_place(&WORLD_LOAD_MARKED, cap)
}

/// Counts one more creation in `marked` if that leaves it within `cap`,
/// and says whether it did. Threads that ask at once for the last place
/// get it once: the count never passes the cap, so the end-of-load line's
/// `world_load_marked` is the number marked.
fn take_world_load_place(marked: &AtomicU64, cap: usize) -> bool {
    marked
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| under_world_load_cap(n, cap).then_some(n + 1))
        .is_ok()
}

/// Whether [`world_load_admits`] reads the commit guard first: at every
/// [`DRAWN_COMMIT_CHECK_STRIDE`]th place, and not once the cap is reached,
/// where the count stands still and every creation would read it.
fn world_load_reads_commit(marked: u64, cap: usize) -> bool {
    under_world_load_cap(marked, cap) && marked.is_multiple_of(DRAWN_COMMIT_CHECK_STRIDE)
}

/// [`world_load_admits`] for `marked` creations so far, the cap and the
/// commit guard.
fn world_load_may_mark(marked: u64, cap: usize, commit_low: bool) -> bool {
    kept_under_commit_guard(under_world_load_cap(marked, cap), commit_low)
}

/// Whether `marked` creations so far leave room for one more under `cap`.
fn under_world_load_cap(marked: u64, cap: usize) -> bool {
    usize::try_from(marked).is_ok_and(|marked| marked < cap)
}

/// Whether `LARP_KEEP_WORLD_LOAD` keeps the pipelines made for the world's
/// load: on unless an off word (`larp_core::switch`'s off words). Unset and
/// blanked read as on, as upstream's tri-state `switch::asked` does.
fn parse_keep_world_load(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn keep_world_load() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| parse_keep_world_load(std::env::var("LARP_KEEP_WORLD_LOAD").ok().as_deref()))
}

/// The detour of the title's render-phase build is placed
/// ([`render_phases_hooked`]): only then does [`wait_until_all_made`] run,
/// so only then can [`PHASES_DONE`] close the world-load window.
static PHASES_HOOKED: AtomicBool = AtomicBool::new(false);

/// When (host ms) the menu's hold ended; 0 while it has not.
static HOLD_ENDED_MS: AtomicU64 = AtomicU64::new(0);

/// The longest the world-load window stays open after the hold, in case the
/// render phases are never built (a title left at its menu).
const WORLD_LOAD_WINDOW_MS: u64 = 600_000;

/// The menu's hold ended: sets the world load's cap for the commit headroom
/// now ([`world_load_cap`]) and opens the world-load window
/// ([`in_load_window`]). The cap is set only with `LARP_KEEP_WORLD_LOAD` on.
///
/// The clock is kept in every run, not only with `LARP_KEEP_WORLD_LOAD=1`: a
/// load window marks a warmed-and-released creation without that switch
/// ([`load_marks`]), so a run with it off needs to know when the hold ended
/// too. One clock read, here — not one per creation.
fn note_hold_ended() {
    if keep_world_load() {
        let cap = world_load_cap(SystemCommit::sample().map(|c| c.headroom()));
        WORLD_LOAD_CAP.store(cap, Ordering::Relaxed);
    }
    HOLD_ENDED_MS.store(crate::host::now_ms().max(1), Ordering::Relaxed);
}

/// Called when the detour of the title's render-phase build is placed.
pub(crate) fn render_phases_hooked() {
    PHASES_HOOKED.store(true, Ordering::Relaxed);
}

/// Whether a creation now falls in the world's load: the render-phase
/// detour is placed, the hold is over, the phases are not built yet, and
/// the hold ended less than [`WORLD_LOAD_WINDOW_MS`] ago. Without the
/// detour nothing would close the window, so it never opens.
fn in_world_load(hooked: bool, hold: bool, phases_done: bool, hold_ended_ms: u64, now_ms: u64) -> bool {
    hooked && !hold && !phases_done && hold_ended_ms != 0 && now_ms.saturating_sub(hold_ended_ms) < WORLD_LOAD_WINDOW_MS
}

/// Whether a creation now falls in a load window ([`in_world_load`]), the
/// clock read only while the window can be open: the menu's hold keeps it
/// shut until the hold ends, and the render phases close it for the rest of
/// the run. Asked only for a creation that is warmed or with the switch on
/// ([`marks_at_creation`]), so a cold creation never pays for the clock read,
/// and `hooked` is tested first so that a build without the render-phase
/// detour does not read it either — without the detour the window can never
/// open, whatever the clock says.
fn in_load_window() -> bool {
    let hooked = PHASES_HOOKED.load(Ordering::Relaxed);
    let hold = HOLD.load(Ordering::Relaxed);
    let phases_done = PHASES_DONE.load(Ordering::Relaxed);
    let ended = HOLD_ENDED_MS.load(Ordering::Relaxed);
    hooked
        && !hold
        && !phases_done
        && ended != 0
        && in_world_load(hooked, hold, phases_done, ended, crate::host::now_ms())
}

/// Whether a creation is marked to be made and kept at once
/// ([`Pending::world`]): inside a load window ([`in_load_window`]), either
/// because `LARP_KEEP_WORLD_LOAD` (on unless `0`) marks every creation in it
/// ([`keep_world_load`]), or — with that switch off — because it was warmed
/// from a blob and released before (`warmed`), so the draw that would have
/// made it finds it made (row 3 of the register).
///
/// The window's answer is asked for apart from the switch's, so a run with no
/// load in it takes this function's `false` as it always did. The warmed arm
/// is the cheap one: its blob is on disk, so its making inside the load is a
/// read of that blob and the driver's create (45.3 ms measured for one such
/// pipeline), not a translation and not the draw thread's frame. Marked, it is
/// kept as the switch keeps its own, and [`world_load_admits`] bounds both to
/// the same cap and the same commit guard.
fn load_marks(warmed: bool, keep_world_load: bool, in_load_window: bool) -> bool {
    in_load_window && (keep_world_load || warmed)
}

/// Whether the title's creation of a pipeline is marked to be made and kept at
/// once ([`Pending::world`]): a graphics one (`computes` false), inside a load
/// window, warmed from a blob and released before (`warmed`, [`load_marks`]'s
/// warmed arm, row 3 of the register) or with `LARP_KEEP_WORLD_LOAD` on, and
/// admitted by the cap and the commit guard ([`world_load_admits`]).
///
/// The two that cost are closures, asked last and only once the cheap answers
/// say yes. `in_load_window` reads the clock, and `created` is the title's
/// creation path: a creation that is neither warmed nor switched — the ordinary
/// creation of a run with no load in it — reads one atomic (`warmed ||
/// keep_world_load`) and stops, so the clock is not read for it. `admits`
/// samples Windows commit as well, once every 64 marks.
fn marks_at_creation(
    computes: bool,
    warmed: &AtomicBool,
    keep_world_load: bool,
    in_load_window: impl FnOnce() -> bool,
    admits: impl FnOnce() -> bool,
) -> bool {
    let warmed = warmed.load(Ordering::Relaxed);
    !computes
        && (warmed || keep_world_load)
        && load_marks(warmed, keep_world_load, in_load_window())
        && admits()
}

/// Stores the mark on the creation's own `world` if [`marks_at_creation`] takes
/// it: [`created`]'s one line, here so that "the mark is taken" can be asked of
/// a creation without a device (`the_mark_is_stored_on_the_creation_it_was_taken_for`).
/// The atomics are the creation's (`Pending::warmed`, `Pending::world`), not a
/// decoded pair, and only a store this call makes is here: `created` does not
/// write `world` anywhere else.
fn mark_at_creation(
    computes: bool,
    warmed: &AtomicBool,
    world: &AtomicBool,
    keep_world_load: bool,
    in_load_window: impl FnOnce() -> bool,
    admits: impl FnOnce() -> bool,
) {
    if marks_at_creation(computes, warmed, keep_world_load, in_load_window, admits) {
        world.store(true, Ordering::Relaxed);
    }
}

/// Queues every pipeline the list of earlier runs names
/// (`super::created`), on a thread of its own, and starts the progress
/// ([`progress`]). The title creates its first pipelines in its first
/// seconds, before its menu; from then the workers have the whole set, the
/// second batch included, which the title itself creates only when its
/// world loads.
///
/// Prewarm quad mask variants ([`Pending::quad_of`]) only for pipeline
/// keys a previous draw requested. Many pipelines share render targets
/// with fading draws but never use the mask. A first request for a new
/// variant is handled by [`ready`], including its usual cache lookup.
/// `LARP_QUAD_PREWARM=1` ([`quad_prewarm`]) adds the variant of every
/// pipeline that can take the mask.
fn listed() {
    HOLD.store(true, Ordering::Relaxed);
    let spawned = std::thread::Builder::new().name("larp-pipelines-listed".into()).spawn(|| {
        let began = Instant::now();
        // Before any listed pipeline is queued: those it names are then
        // passed over undescribed (`Pending::make`).
        super::manifest::load();
        let with_variant = super::created::quads();
        // Drawn keys among the listed ones, only when that retention is on
        // (otherwise its list is never read).
        let count_drawn = keep_drawn_pipelines_enabled();
        let [mut queued, mut variants, mut listed_drawn] = [0u64; 3];
        // What is read here is also what the first save of the list needs
        // of the files (`super::created::seed`), so that the blobs' writer
        // does not read and key them again; only when both read whole.
        let read = super::blobs::dir().map(|dir| super::created::read_listed(dir, |pending| {
            let p = shared(pending);
            queue(&p);
            queued += 1;
            listed_drawn += u64::from(count_drawn && drawn_before(p.key()));
            // `LARP_QUAD_PREWARM=1`: also every pipeline that can take the
            // quad sample mask (the title's dithered fade-in), not only those
            // an earlier run's draw asked a variant of. An unseen variant is
            // not ready at its first fade-in draw: since v1.2.1 that draw is
            // drawn whole with the base pipeline until the workers have made
            // it (by default), or waits for it to be compiled on the draw
            // thread, 0.3-1.8 s each (83 of one run's 93 in-play compiles),
            // with `LARP_QUAD_VARIANT_WAIT=1`. Prewarmed, it is made here and
            // kept (`keeps_quad_variant`), so it is ready. Guessing is why it
            // is opt-in: #109 narrowed the startup prewarm to the variants
            // used before, as guessed ones caused real creations on warm
            // starts. `takes_quad_mask` keeps the guess to pipelines that can
            // take the mask at all.
            if let Some(g) = p.graphics.as_deref()
                && (with_variant.contains(p.key()) || (quad_prewarm() && g.takes_quad_mask()))
            {
                queue(&shared(Pending::quad_of(&p)));
                variants += 1;
            }
            p
        }));
        let without_shader = match read {
            Some(Ok(read)) => {
                let n = read.without_shader;
                super::created::seed(read);
                n
            }
            Some(Err(e)) => {
                tracing::warn!(error = %e, "pipelines: the listed creations could not be read");
                0
            }
            None => 0,
        };
        tracing::info!(
            listed = queued + without_shader,
            queued,
            quad_mask_variants = variants,
            without_a_stored_shader = without_shader,
            ms = began.elapsed().as_millis() as u64,
            "pipelines: those of the title's creations in earlier runs are queued"
        );
        if count_drawn {
            // Of the keys draws of earlier runs left: those the list names
            // are made by the hold, the others only if the title creates
            // them again. Whether each is then kept is the commit guard's
            // call when it is made, so this says the guard's state now, not
            // a count of kept ones.
            let drawn = u64::try_from(drawn_set().len()).unwrap_or(u64::MAX);
            tracing::info!(
                drawn,
                listed = listed_drawn,
                not_listed = drawn.saturating_sub(listed_drawn),
                paused_by_commit_guard = DRAWN_COMMIT_LOW.load(Ordering::Relaxed),
                "pipelines: of the graphics pipelines draws asked for in earlier runs, those the queued list names"
            );
        }
        LISTED_QUEUED.store(true, Ordering::Relaxed);
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "pipelines: no thread to queue the listed ones");
        LISTED_QUEUED.store(true, Ordering::Relaxed);
    }
    progress();
}

/// `LARP_QUAD_PREWARM=1`: [`listed`] and [`created`] also prewarm the quad
/// mask variant of every pipeline that can take the mask
/// (`GraphicsState::takes_quad_mask`), not only those a draw asked for in an
/// earlier run. Opt-in: upstream's #109 narrowed the startup prewarm to
/// previously used variants because guessing caused real creations on warm
/// starts. Since v1.2.1 every quad mask variant made is kept resident while
/// the commit headroom holds (`keeps_quad_variant`), so the guessed ones cost
/// memory too; the drawn-pipeline commit guard pauses that.
fn quad_prewarm() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_quad_prewarm(std::env::var("LARP_QUAD_PREWARM").ok().as_deref());
        if on {
            tracing::info!("pipelines (LARP_QUAD_PREWARM): quad mask variants of every depth-tested triangle pipeline are prewarmed");
        }
        on
    })
}

/// The value of `LARP_QUAD_PREWARM`: on only for `1`.
fn parse_quad_prewarm(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

/// Quad mask variants queued with their pipeline's creation before the
/// render phases (`LARP_QUAD_PREWARM`).
static QUAD_AT_CREATION: AtomicU64 = AtomicU64::new(0);

/// Whether [`listed`] has queued all it had.
static LISTED_QUEUED: AtomicBool = AtomicBool::new(false);

/// Whether the title is kept at its menu ([`holding_input`]).
static HOLD: AtomicBool = AtomicBool::new(false);

/// Whether the title gets no input yet: from its first creation of a
/// pipeline until the workers' queue has been empty for [`HOLD_EMPTY`]
/// with the listed pipelines queued. The title's menu shows and its world
/// does not start; the menu's own first batch is created within 4 s of
/// the first creation (58,003 graphics pipelines), far
/// faster than the workers make it, so a queue that long empty has no
/// more coming before a button is pressed. Held once: the pipelines the title creates
/// later (the second batch of a first run, with no list; tens in play)
/// are made beside the title.
pub fn holding_input() -> bool {
    HOLD.load(Ordering::Relaxed)
}

const HOLD_EMPTY: Duration = Duration::from_secs(3);

/// With pipelines waiting and none made for this long, [`wait_until_all_made`] gives up on them
/// ([`StuckWatch`]) and the title goes on.
///
/// The hold had no limit of its own, so anything that keeps a pipeline from being made — a
/// worker that does not come back from a driver's compile, a queue with no worker left to take
/// it — kept the title on its loading screen for good, the count short of its end, with nothing
/// in the log. Three minutes is far past what a batch of compiles takes between two of them,
/// and short of a run given up on.
///
/// What the giving up does not cover: a **lasting** ask ([`Pending::lasting`] — a compute or a
/// bake dispatch) still takes [`wait_for`], which waits until the pipeline is made whatever the
/// switches say, so the stall can reappear at the first of those; and a graphics draw of one not
/// made is left out ([`ready`]'s budget path) until a worker makes it. Nothing here expects a
/// frame per second from a stuck run: the bound ends the hold and says what it left waiting.
const HOLD_STUCK: Duration = Duration::from_secs(180);

/// What a hold that is making nothing says when it gives up ([`StuckWatch::look`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StuckHold {
    /// Pipelines still waiting, as they stood at the look that gave up.
    waiting: u64,
    /// How long nothing was made: since the last making, or since this wait began when nothing
    /// has been made since it began.
    waited: Duration,
}

/// The watch [`wait_until_all_made`] keeps over a hold ([`HOLD_STUCK`]): what was made when one
/// was last made, when that was, and whether this hold has been given up on.
#[derive(Clone, Copy, Debug)]
struct StuckWatch {
    /// Pipelines made when one was last made ([`FINISHED`]).
    made: u64,
    /// Something was waiting at the last look. Today's caller never looks while nothing waits
    /// ([`wait_until_all_made`] breaks first, so a queue that empties ends the wait there), so
    /// this re-arm guards a caller that does look across an empty queue: it begins the hold
    /// where the queue fills again, and a batch queued long after the last making is not given
    /// up on at its first look.
    waiting: bool,
    /// When that was, or when the watch began.
    since: Instant,
    /// This hold has been given up on: said once, not at every look after it.
    said: bool,
}

impl StuckWatch {
    /// A watch whose hold began at `now`, with `made` as [`FINISHED`] stood then. The hold is
    /// under way: the caller breaks on a queue that runs empty before it looks
    /// ([`wait_until_all_made`]), and a look that finds nothing waiting begins a new hold.
    fn new(made: u64, now: Instant) -> Self {
        Self {
            made,
            waiting: true,
            since: now,
            said: false,
        }
    }

    /// One look, with `made` (pipelines finished) and `waiting` (pipelines queued) as they stand
    /// now: `Some` on the one look that finds nothing made for [`HOLD_STUCK`] with some still
    /// waiting — the giving up — and `None` before it and after it, once per hold. A making, or
    /// none waiting at all, begins the hold again.
    fn look(&mut self, made: u64, waiting: u64, now: Instant) -> Option<StuckHold> {
        if made != self.made || waiting == 0 || !self.waiting {
            *self = Self {
                made,
                waiting: waiting > 0,
                since: now,
                said: false,
            };
            return None;
        }
        if self.said {
            return None;
        }
        let waited = now.saturating_duration_since(self.since);
        if waited < HOLD_STUCK {
            return None;
        }
        self.said = true;
        Some(StuckHold { waiting, waited })
    }
}

/// What the menu hold does on one [`progress`] tick ([`MenuHold::tick`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuHoldTick {
    /// The hold goes on.
    Keep,
    /// The queue has been empty for [`HOLD_EMPTY`] with the listed pipelines queued: the hold
    /// ends and the title gets its input.
    Release,
    /// Nothing was made for [`HOLD_STUCK`] with some still waiting: the hold ends anyway, and
    /// what waits is said once ([`say_menu_stuck`]).
    GiveUp(StuckHold),
}

/// The menu hold as [`progress`] sees it tick by tick: [`HOLD_EMPTY`] on an empty queue, and
/// [`HOLD_STUCK`] on a queue that makes nothing ([`StuckWatch`]).
#[derive(Clone, Copy, Debug)]
struct MenuHold {
    /// Since when the queue has been empty, while it is.
    empty_since: Option<Instant>,
    /// The watch over a queue that waits and makes nothing.
    watch: StuckWatch,
}

impl MenuHold {
    /// A hold beginning at `now`, with `made` as [`FINISHED`] stood then.
    fn new(made: u64, now: Instant) -> Self {
        Self {
            empty_since: None,
            watch: StuckWatch::new(made, now),
        }
    }

    /// One tick: `listed` says the list has queued all it had, `made` and `waiting` are the
    /// counters as they stand, and `now` the clock. An empty queue ends the hold after
    /// [`HOLD_EMPTY`]; one that waits with nothing made gives up after [`HOLD_STUCK`], once
    /// per hold, and a making or an empty queue begins the hold anew.
    fn tick(&mut self, listed: bool, made: u64, waiting: u64, now: Instant) -> MenuHoldTick {
        if waiting == 0 {
            let since = *self.empty_since.get_or_insert(now);
            // An empty queue begins the watch's hold anew.
            let _ = self.watch.look(made, 0, now);
            if listed && now.saturating_duration_since(since) >= HOLD_EMPTY {
                return MenuHoldTick::Release;
            }
            return MenuHoldTick::Keep;
        }
        self.empty_since = None;
        match self.watch.look(made, waiting, now) {
            Some(report) => MenuHoldTick::GiveUp(report),
            None => MenuHoldTick::Keep,
        }
    }
}

/// The title's render phases are built ([`wait_until_all_made`] returned):
/// its creations from then are in play.
static PHASES_DONE: AtomicBool = AtomicBool::new(false);

/// Whether the title stands in [`wait_until_all_made`] (its watchdog is
/// fed meanwhile, [`feeder`]).
static AT_PHASES: AtomicBool = AtomicBool::new(false);

/// Returns when no pipeline is queued or being made, or when none has been made for
/// [`HOLD_STUCK`] with some still waiting ([`StuckWatch`]): called on the
/// title's thread where the title itself waits for all its pipeline jobs,
/// at the end of the routine that builds its render phases
/// (`frame_render_phases_create`).
/// That routine's constructors create the
/// title's second batch, some 23,500 pipelines, after the start is
/// pressed, and then wait with no limit for the console's compiles; here
/// a creation returns at once, so that wait is over at once and the world
/// started 23 s later with the batch still being made. In a run whose
/// list named the batch ([`listed`]) the queue is empty by then, and this
/// returns at once; in a first run the title stands on its loading screen
/// until the batch is made, the count at the top ([`progress`]).
pub fn wait_until_all_made() {
    let began = Instant::now();
    let waiting = WAITING.load(Ordering::Relaxed);
    feeder();
    AT_PHASES.store(true, Ordering::Relaxed);
    let mut watch = StuckWatch::new(FINISHED.load(Ordering::Relaxed), began);
    let mut gave_up = None;
    loop {
        let left = WAITING.load(Ordering::Relaxed);
        if left == 0 {
            break;
        }
        match watch.look(FINISHED.load(Ordering::Relaxed), left, Instant::now()) {
            Some(report) => {
                say_stuck(report);
                gave_up = Some(report);
                break;
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    AT_PHASES.store(false, Ordering::Relaxed);
    PHASES_DONE.store(true, Ordering::Relaxed);
    match gave_up {
        None => tracing::info!(
            queued_at_its_start = waiting,
            skipped_warmed = SKIPPED_WARMED.load(Ordering::Relaxed),
            preloaded_on_creation = PRELOADED_ON_CREATION.load(Ordering::Relaxed),
            warmed_at_load = WARMED_AT_LOAD.load(Ordering::Relaxed),
            world_load_marked = WORLD_LOAD_MARKED.load(Ordering::Relaxed),
            world_load_kept = WORLD_LOAD_KEPT.load(Ordering::Relaxed),
            loaded_with_blob = super::blobs::LOADED.load(Ordering::Relaxed),
            created_without_blob = super::blobs::MADE.load(Ordering::Relaxed),
            ms = began.elapsed().as_millis() as u64,
            "pipelines: the title's render phases are built, it was held until every queued pipeline was made"
        ),
        Some(report) => tracing::info!(
            queued_at_its_start = waiting,
            still_waiting = report.waiting,
            skipped_warmed = SKIPPED_WARMED.load(Ordering::Relaxed),
            preloaded_on_creation = PRELOADED_ON_CREATION.load(Ordering::Relaxed),
            warmed_at_load = WARMED_AT_LOAD.load(Ordering::Relaxed),
            world_load_marked = WORLD_LOAD_MARKED.load(Ordering::Relaxed),
            world_load_kept = WORLD_LOAD_KEPT.load(Ordering::Relaxed),
            loaded_with_blob = super::blobs::LOADED.load(Ordering::Relaxed),
            created_without_blob = super::blobs::MADE.load(Ordering::Relaxed),
            ms = began.elapsed().as_millis() as u64,
            "pipelines: the title's render phases are built with pipelines still waiting, it went on without them"
        ),
    }
    if keep_world_load() {
        tracing::info!(
            world_load_kept = WORLD_LOAD_KEPT.load(Ordering::Relaxed),
            world_load_marked = WORLD_LOAD_MARKED.load(Ordering::Relaxed),
            world_load_cap = WORLD_LOAD_CAP.load(Ordering::Relaxed),
            "pipelines: the world's load is over, no more of its pipelines are marked to keep (LARP_KEEP_WORLD_LOAD=0 to disable)"
        );
    }
}

/// Says a hold that gave up ([`HOLD_STUCK`]) once: what is still waiting, what the workers are
/// at, and which lane holds what — the counts, the key at each lane's front, and how long each
/// lane has been filled. INFO, because it has to read in a release build; a run that is not
/// stuck never says it.
fn say_stuck_with(report: StuckHold, message: &str) {
    let lanes = stuck_lanes(Instant::now());
    tracing::info!(
        waiting = report.waiting,
        waited_s = report.waited.as_secs(),
        workers = WORKERS.load(Ordering::Relaxed),
        workers_making = BUSY.load(Ordering::Relaxed),
        title_threads_making = HERE_NOW.load(Ordering::Relaxed),
        lanes = ?lanes,
        "{}",
        message
    );
}

/// Says the render-phase hold giving up ([`HOLD_STUCK`]) once.
fn say_stuck(report: StuckHold) {
    say_stuck_with(
        report,
        "pipelines: none was made for three minutes with some still waiting; the render phases go on without them (a graphics draw of one not made is left out, a compute or bake dispatch still waits for it)",
    );
}

/// Says the menu hold giving up ([`HOLD_STUCK`]) once: the same fields as [`say_stuck`].
fn say_menu_stuck(report: StuckHold) {
    say_stuck_with(
        report,
        "pipelines: none was made for three minutes while the title is held at its menu; the title gets its input and goes on without them (a graphics draw of one not made is left out, a compute or bake dispatch still waits for it)",
    );
}

/// The queue's lanes as they stand, for [`say_stuck`].
fn stuck_lanes(now: Instant) -> Lanes {
    let queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    queue.lanes(now)
}

/// Pipelines made of those ever queued (by workers and by title threads).
static FINISHED: AtomicU64 = AtomicU64::new(0);

/// One left the queue made.
fn finished() {
    FINISHED.fetch_add(1, Ordering::Relaxed);
    if WAITING.fetch_sub(1, Ordering::Relaxed) == 1 {
        say_drained();
    }
}

/// Says the menu hold ended ([`progress`]): every queued pipeline made, or the hold giving up
/// with some still waiting ([`HOLD_STUCK`]).
fn say_hold_ended(made: u64, gave_up: Option<StuckHold>) {
    let (shader_cache_hits, shader_cache_misses) = crate::shader_cache::counts();
    // The `_s` times are thread-seconds summed over every
    // thread since the start, as in the "host pipelines: all
    // made" line: they run past the wall time with workers
    // side by side.
    let secs = |ns: &AtomicU64| ns.load(Ordering::Relaxed) as f64 / 1e9;
    match gave_up {
        None => tracing::info!(
            made,
            resident_graphics = KEPT_FOR_DRAWS.load(Ordering::Relaxed),
            loaded_with_blob = super::blobs::LOADED.load(Ordering::Relaxed),
            skipped_with_blob = super::blobs::PASSED_OVER.load(Ordering::Relaxed),
            created_without_blob = super::blobs::MADE.load(Ordering::Relaxed),
            manifest_skipped = super::manifest::SKIPPED.load(Ordering::Relaxed),
            translating_s = format_args!("{:.1}", secs(&super::TRANSLATION_NS[0])),
            waiting_for_translations_s = format_args!("{:.1}", secs(&super::TRANSLATION_NS[1])),
            workers_making_s = format_args!("{:.1}", secs(&WORKER_NS[1])),
            pipeline_queue_peak = HOLD_PEAK.load(Ordering::Relaxed),
            blob_writer_queue_peak = super::blobs::queue_peak(),
            shader_cache_hits,
            shader_cache_misses,
            worker_priority_boosts = BOOSTS.load(Ordering::Relaxed),
            "pipelines: every queued one is made, the title gets its input"
        ),
        Some(report) => tracing::info!(
            made,
            still_waiting = report.waiting,
            resident_graphics = KEPT_FOR_DRAWS.load(Ordering::Relaxed),
            loaded_with_blob = super::blobs::LOADED.load(Ordering::Relaxed),
            skipped_with_blob = super::blobs::PASSED_OVER.load(Ordering::Relaxed),
            created_without_blob = super::blobs::MADE.load(Ordering::Relaxed),
            manifest_skipped = super::manifest::SKIPPED.load(Ordering::Relaxed),
            translating_s = format_args!("{:.1}", secs(&super::TRANSLATION_NS[0])),
            waiting_for_translations_s = format_args!("{:.1}", secs(&super::TRANSLATION_NS[1])),
            workers_making_s = format_args!("{:.1}", secs(&WORKER_NS[1])),
            pipeline_queue_peak = HOLD_PEAK.load(Ordering::Relaxed),
            blob_writer_queue_peak = super::blobs::queue_peak(),
            shader_cache_hits,
            shader_cache_misses,
            worker_priority_boosts = BOOSTS.load(Ordering::Relaxed),
            "pipelines: the title gets its input with pipelines still waiting, it goes on without them"
        ),
    }
}

/// Starts the thread that shows the queue's progress across the top of
/// the picture while pipelines are being made, a bar and "made / of" for
/// the batch since the queue was last empty (while the title is held, and
/// later for a batch of [`SHOWN_FROM`] or more), and that ends the hold.
fn progress() {
    /// A batch smaller than this after the hold is not shown: a handful
    /// made in play would flash the bar.
    const SHOWN_FROM: u64 = 10;
    let spawned = std::thread::Builder::new().name("larp-pipelines-progress".into()).spawn(|| {
        // What was finished when the batch began, and the menu hold's watch.
        let mut batch_from = FINISHED.load(Ordering::Relaxed);
        let mut batch_made_from = super::blobs::MADE.load(Ordering::Relaxed);
        let mut batch_loaded_from = super::blobs::LOADED.load(Ordering::Relaxed);
        let mut menu_hold = MenuHold::new(FINISHED.load(Ordering::Relaxed), Instant::now());
        let mut shown: Option<(u64, u64, bool)> = None;
        let mut last_commit_sample = Instant::now();
        let mut commit_warning_active = false;
        loop {
            std::thread::sleep(Duration::from_millis(250));
            if (keep_graphics_pipelines() || keep_drawn_pipelines_enabled())
                && last_commit_sample.elapsed() >= COMMIT_SAMPLE_INTERVAL
            {
                last_commit_sample = Instant::now();
                if let Some(commit) = SystemCommit::sample() {
                    if keep_graphics_pipelines() {
                        let low = commit.headroom() < LOW_COMMIT_HEADROOM_BYTES;
                        if low && !commit_warning_active {
                            commit.report(LOW_COMMIT_HEADROOM_BYTES, "running");
                        }
                        commit_warning_active = low;
                    }
                    if keep_drawn_pipelines_enabled() && drawn_commit_headroom_low(commit.headroom()) {
                        refresh_drawn_commit_guard();
                    }
                }
            }
            let waiting = WAITING.load(Ordering::Relaxed);
            let made = FINISHED.load(Ordering::Relaxed).saturating_sub(batch_from);
            let of = made + waiting;
            let compiled = super::blobs::MADE.load(Ordering::Relaxed).saturating_sub(batch_made_from);
            let loaded = super::blobs::LOADED.load(Ordering::Relaxed).saturating_sub(batch_loaded_from);
            let loading_cache = loaded > 0 && loaded >= compiled;
            let hold = HOLD.load(Ordering::Relaxed);
            if hold {
                let tick = menu_hold.tick(
                    LISTED_QUEUED.load(Ordering::Relaxed),
                    FINISHED.load(Ordering::Relaxed),
                    waiting,
                    Instant::now(),
                );
                match tick {
                    MenuHoldTick::Keep => {}
                    MenuHoldTick::Release => {
                        note_hold_ended();
                        HOLD.store(false, Ordering::Relaxed);
                        say_hold_ended(made, None);
                        if quad_prewarm() {
                            tracing::info!(
                                quad_variants_at_creation = QUAD_AT_CREATION.load(Ordering::Relaxed),
                                "pipelines (LARP_QUAD_PREWARM): quad mask variants queued with their pipeline's creation"
                            );
                        }
                        if preload_asked(std::env::var("LARP_PRELOAD").ok().as_deref()) {
                            preload_done(made);
                        }
                    }
                    MenuHoldTick::GiveUp(report) => {
                        say_menu_stuck(report);
                        note_hold_ended();
                        HOLD.store(false, Ordering::Relaxed);
                        say_hold_ended(made, Some(report));
                    }
                }
            }
            if !HOLD.load(Ordering::Relaxed) && (hold || waiting == 0) {
                batch_from = FINISHED.load(Ordering::Relaxed);
                batch_made_from = super::blobs::MADE.load(Ordering::Relaxed);
                batch_loaded_from = super::blobs::LOADED.load(Ordering::Relaxed);
                if shown.take().is_some() {
                    crate::overlay::hide_top();
                }
                continue;
            }
            if (hold || of >= SHOWN_FROM) && shown != Some((made, of, loading_cache)) {
                shown = Some((made, of, loading_cache));
                crate::overlay::show_at_top(progress_panel(made, of, loading_cache));
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "pipelines: no thread for their progress, the title is not held at its menu");
        note_hold_ended();
        HOLD.store(false, Ordering::Relaxed);
    }
}

/// The progress panel: the count, and a bar under it, the panel widened
/// for a title longer than the English one ([`crate::overlay::Panel::fit`]).
fn progress_panel(made: u64, of: u64, loading_cache: bool) -> crate::overlay::Panel {
    use crate::overlay::{Band, Panel, Row, Span, Tone};
    const COLUMNS: u16 = 40;
    let key = if loading_cache { "overlay.loading_pipelines" } else { "overlay.compiling_pipelines" };
    let title = larp_core::i18n::text(key);
    let count = format!("{made} / {of}");
    let count_w = larp_core::i18n::display_width(&count) as u16;
    let filled = if of == 0 { u16::MAX } else { (made * u64::from(u16::MAX) / of) as u16 };
    Panel {
        columns: COLUMNS,
        rows: vec![
            Row {
                band: Band::Plain,
                spans: vec![
                    Span { column: 0, text: title.into(), tone: Tone::Text },
                    Span { column: COLUMNS.saturating_sub(count_w), text: count, tone: Tone::Value },
                ],
            },
            Row { band: Band::Meter { parts: vec![(filled, [120, 170, 255])], mark: None, thick: 4 }, spans: Vec::new() },
        ],
    }
    .fit(COLUMNS)
}

/// Title pipelines created (with shaders): graphics and mesh, compute.
static CREATED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Waits for `p` while frame `frame` has budget left ([`WAIT_BUDGET`]).
///
/// The frame's budget is one for all threads together: a thread that
/// waits takes what is left of it and gives back what it did not use.
/// Counted only when a wait had ended, the budget was one per thread: each
/// of the title's five recording threads began its first wait of a frame
/// with nothing counted yet and waited the whole half second, 2.5 s of
/// waiting in every frame in which pipelines were being made (several runs:
/// "2504 ms waiting for pipelines" in each such frame).
fn run_with_frame_budget(
    spent_lock: &Mutex<(u64, Duration)>,
    budget: Duration,
    frame: u64,
    f: impl FnOnce(Duration),
) -> Duration {
    let left = {
        let mut spent = spent_lock.lock().unwrap_or_else(|e| e.into_inner());
        if spent.0 != frame {
            *spent = (frame, Duration::ZERO);
        }
        let left = budget.saturating_sub(spent.1);
        spent.1 += left;
        left
    };
    if left.is_zero() {
        return Duration::ZERO;
    }
    let started = Instant::now();
    f(left);
    let whole = started.elapsed();
    BLOCKED_US.fetch_add(whole.as_micros() as u64, Ordering::Relaxed);
    let waited = whole.min(left);
    {
        let mut spent = spent_lock.lock().unwrap_or_else(|e| e.into_inner());
        // A frame that began meanwhile has its own budget.
        if spent.0 == frame {
            spent.1 = spent.1.saturating_sub(left - waited);
        }
    }
    #[cfg(feature = "diagnostics")]
    crate::copystat::add(crate::copystat::C::PipelineWaitUs, whole.as_micros() as u64);
    whole
}

fn wait(p: &Pending, frame: u64) {
    let _zone = larp_tracy::zone!("pipeline: wait in the frame's budget");
    // The frame the budget belongs to, and what was waited of it (or is
    // taken by a thread waiting now).
    static SPENT: Mutex<(u64, Duration)> = Mutex::new((u64::MAX, Duration::ZERO));
    // What it took is not this wait's figure: the longest budgeted ask's is
    // kept in `wait_budgeted` (`LONGEST_WAIT_US`).
    let _ = run_with_frame_budget(&SPENT, WAIT_BUDGET, frame, |left| {
        // (A graphics pipeline takes a driver well under the budget mostly;
        // one made here can take longer, and the frame's budget is spent then.)
        if !p.computes() && claim(p) {
            make_here(p);
        } else {
            until_made(p, left);
        }
    });
}

/// Waits up to `budget` per title frame (shared across all threads) for a
/// worker to finish `p`, never calling `make_here()` on the title thread.
///
/// What the wait actually took is kept as the window's longest
/// ([`LONGEST_WAIT_US`]): the figure beside the frame line's dropped count
/// that says whether the budget held.
fn wait_budgeted(p: &Pending, frame: u64, budget: Duration) {
    let _zone = larp_tracy::zone!("pipeline: budgeted worker wait");
    static SPENT: Mutex<(u64, Duration)> = Mutex::new((u64::MAX, Duration::ZERO));
    let whole = run_with_frame_budget(&SPENT, budget, frame, |left| {
        until_made(p, left);
    });
    LONGEST_WAIT_US.fetch_max(whole.as_micros() as u64, Ordering::Relaxed);
}

/// Where a pipeline stands with the makers.
const NOT_QUEUED: u8 = 0;
/// Listed, or created by the title, and asked for by nothing yet.
const QUEUED: u8 = 1;
/// A draw or dispatch asks for it now ([`ready`]): ahead of the queued.
const REQUESTED: u8 = 2;
const MAKING: u8 = 3;

/// What the queue's lanes hold, for [`say_stuck`]: in lane order `requested` (a draw asks for
/// it now), `compute_queued`, `queued`.
#[derive(Debug, Default)]
struct Lanes {
    /// Pipelines each lane holds.
    waiting: [u64; 3],
    /// How long each lane has been filled, `None` for an empty one: the front of a lane has
    /// waited at most that long.
    filled_for: [Option<Duration>; 3],
    /// The key at each lane's front ([`Pending::key`]).
    front: [Option<String>; 3],
}

struct Queue {
    /// Compute pipelines, made ahead of the graphics variants: the slowest
    /// to make start with every worker free, not as the last few. (Each
    /// lane in the order queued: largest shaders first took a quarter
    /// longer, 2,164 s against 1,731 s for the whole set made anew.)
    compute_queued: VecDeque<Arc<Pending>>,
    queued: VecDeque<Arc<Pending>>,
    requested: VecDeque<Arc<Pending>>,
    /// When each lane was last empty, while it is not, in [`Lanes`]' order: a lane that has
    /// held something for minutes says how long its front has waited, at most ([`Queue::pop`],
    /// [`Queue::push`]).
    filled: [Option<Instant>; 3],
}

impl Queue {
    const fn new() -> Self {
        Self {
            compute_queued: VecDeque::new(),
            queued: VecDeque::new(),
            requested: VecDeque::new(),
            filled: [None; 3],
        }
    }

    /// Marks each lane with the time it was last empty, and forgets the time of one that is
    /// empty again ([`Lanes::filled_for`]).
    fn note_filled(&mut self) {
        let filled = [
            !self.requested.is_empty(),
            !self.compute_queued.is_empty(),
            !self.queued.is_empty(),
        ];
        for (since, filled) in self.filled.iter_mut().zip(filled) {
            if filled {
                since.get_or_insert_with(Instant::now);
            } else {
                *since = None;
            }
        }
    }

    /// What the lanes hold at `now`, and how long each has been filled: only a look, for a
    /// hold that is giving up ([`say_stuck`]).
    fn lanes(&self, now: Instant) -> Lanes {
        let lanes = [&self.requested, &self.compute_queued, &self.queued];
        let mut out = Lanes::default();
        for (i, lane) in lanes.into_iter().enumerate() {
            out.waiting[i] = lane.len() as u64;
            out.filled_for[i] = self.filled[i].map(|since| now.saturating_duration_since(since));
            out.front[i] = lane.front().map(|p| p.key().to_owned());
        }
        out
    }

    /// Queues a pipeline, or puts a queued one among those asked for.
    /// Returns whether it is new to the queue, or `None` if nothing changed.
    fn push(&mut self, p: &Arc<Pending>, priority: u8) -> Option<bool> {
        let prev = p.queue_state.load(Ordering::Relaxed);
        if prev >= priority {
            return None;
        }
        p.queue_state.store(priority, Ordering::Relaxed);
        if priority == REQUESTED {
            self.requested.push_back(p.clone());
        } else if p.computes() {
            self.compute_queued.push_back(p.clone());
        } else {
            self.queued.push_back(p.clone());
        }
        self.note_filled();
        Some(prev == NOT_QUEUED)
    }

    /// The next pipeline for worker `worker` to make, marked as being made
    /// by it ([`Pending::maker`]) under the queue's lock.
    fn pop(&mut self, worker: usize) -> Option<Arc<Pending>> {
        let taken = self.take(worker);
        self.note_filled();
        taken
    }

    /// The take [`Queue::pop`] makes, under the same lock: the lanes' times are marked after it.
    fn take(&mut self, worker: usize) -> Option<Arc<Pending>> {
        // A requested entry can have been claimed by a title thread ([`claim`]).
        let requested = std::iter::from_fn(|| self.requested.pop_front())
            .find(|p| p.queue_state.load(Ordering::Relaxed) == REQUESTED);
        // A queued entry can have been asked for since, and claimed.
        let p = requested
            .or_else(|| {
                std::iter::from_fn(|| self.compute_queued.pop_front())
                    .find(|p| p.queue_state.load(Ordering::Relaxed) == QUEUED)
            })
            .or_else(|| {
                std::iter::from_fn(|| self.queued.pop_front())
                    .find(|p| p.queue_state.load(Ordering::Relaxed) == QUEUED)
            })?;
        p.queue_state.store(MAKING, Ordering::Relaxed);
        p.maker.store(worker_id(worker), Ordering::Release);
        Some(p)
    }
}
static QUEUE: Mutex<Queue> = Mutex::new(Queue::new());
static AVAILABLE: Condvar = Condvar::new();

/// Queues `p`, or puts it ahead of the queued for a draw that asks. Queue
/// changes and worker claims happen under the same lock.
fn start(p: &Arc<Pending>, priority: u8) {
    // An ask looks under the lock ([`Queue::push`]): a worker may be about
    // to release the pipeline it is making ([`Pending::make`]).
    if priority != REQUESTED && p.queue_state.load(Ordering::Relaxed) >= priority {
        return;
    }
    if !workers() {
        if p.queue_state.swap(MAKING, Ordering::Relaxed) == NOT_QUEUED {
            p.make();
        }
        return;
    }
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(new) = queue.push(p, priority) {
        if new {
            let waiting = WAITING.fetch_add(1, Ordering::Relaxed) + 1;
            PEAK.fetch_max(waiting, Ordering::Relaxed);
            HOLD_PEAK.fetch_max(waiting, Ordering::Relaxed);
        }
        AVAILABLE.notify_one();
    }
}

fn next(worker: usize) -> Arc<Pending> {
    let mut queue = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        if let Some(p) = queue.pop(worker) {
            return p;
        }
        queue = AVAILABLE.wait(queue).unwrap_or_else(|e| e.into_inner());
    }
}

// ---------------------------------------------------------------------------
// What a take costs: from a worker taking a pipeline to the driver's create

/// `LARP_CARD_TIMES`: the split is taken, and its line printed with the
/// frame's ([`maker_line`]). Off, a take costs one branch; on, seven clock
/// reads and a score of atomic adds a pipeline — no lock, and nothing
/// allocated (the slowest take's key is kept as one number, not a string).
fn armed() -> bool {
    crate::cardzones::times()
}

// The marks of a take, each the moment an interval of `POP` to `TAIL`
// ends: the make's first line, the host's pipeline begun, the entry's read
// begun, the driver asked, and the driver's answer.
//
// A pipeline sits between "a worker took it" and "the driver is asked" in
// places none of which was timed: the worker's own work after its pop
// (raising itself, its priority call, the counters), what `Pending::make`
// looks at before the host's pipeline (what the pipeline is, whether
// anything keeps it, the warm manifest's decision), `HostPipeline::new`'s
// own work up to the entry (the stages, the translations' lookups, the root
// signature, the name's hash over the DXIL), the entry's read (the store's
// lock, the file, its check), the driver's create, and what the make does
// after it (the manifest's note, the release's judgement, the waiters'
// telling).
//
// A second in one of them is a different fault in each, which is what the
// line is read against:
//
// - in `POP` or `PROLOGUE` while the window's other takes are fast: the
//   thread was not running — a worker at below normal priority behind the
//   title's own threads and the pool's, or one the scheduler took away for
//   a second, and the interval it is in is whichever it was in;
// - one interval long and the rest fast, on two takes at once: a lock, or a
//   wait both of them shared (the store's, the manifest's, a translation
//   another thread was in);
// - in `CREATE` on the first take of the run and on no later one: the
//   driver's first call for that kind of pipeline (its compiler's own
//   start), which the eight-thousandth pipeline of a run cannot be;
// - in `TAIL`, or with the waiter's `ms=` in the "waited in play" line far
//   above the take to made here: the make was done and the waiting thread
//   was not woken — the title's own wait, not ours.
const MAKER: usize = 0;
const HOST: usize = 1;
const ENTRY: usize = 2;
const DRIVEN: usize = 3;
const ANSWERED: usize = 4;
const MARKS: usize = 5;

/// The intervals the marks make, in the order they run: the worker's pop to
/// the make's first line, the make's look, the host's pipeline, the entry's
/// read, the driver, and after the driver.
const POP: usize = 0;
const PROLOGUE: usize = 1;
const BUILD: usize = 2;
const READ: usize = 3;
const CREATE: usize = 4;
const TAIL: usize = 5;
const INTERVALS: usize = 6;

/// A mark not taken.
const UNSEEN: u32 = u32::MAX;

thread_local! {
    /// When this thread took the pipeline it is making ([`took`]).
    static TAKEN_AT: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The take's marks, in microseconds since it ([`mark`]).
    static MARKS_NOW: Cell<[u32; MARKS]> = const { Cell::new([UNSEEN; MARKS]) };
    /// The translations this thread made or waited for since its take
    /// ([`noted`]): the part of [`BUILD`] that `translation` already counts
    /// for the run as a whole, here said of one take.
    static TRANSLATED_NS: Cell<u64> = const { Cell::new(0) };
}

/// A worker has just taken a pipeline ([`Queue::pop`]), or a title thread
/// has ([`claim`], and makes it itself): the take starts here, and what
/// follows is attributed to this thread until its make ends.
pub(super) fn took(title_thread: bool) {
    if !armed() {
        return;
    }
    TAKEN_AT.with(|at| at.set(Some(Instant::now())));
    MARKS_NOW.with(|marks| marks.set([UNSEEN; MARKS]));
    TRANSLATED_NS.with(|ns| ns.set(0));
    TAKES_STARTED.fetch_add(1, Ordering::Relaxed);
    TAKEN.fetch_add(1, Ordering::Relaxed);
    if title_thread {
        TAKEN_HERE.fetch_add(1, Ordering::Relaxed);
    }
}

/// Marks `stage` at now for the take this thread has in hand: the first mark
/// of a stage stands, [`ANSWERED`]'s the last (the driver may be asked
/// twice, its blob refused and the pipeline made again without it, and both
/// calls are the driver's time).
fn mark(stage: usize) {
    if !armed() {
        return;
    }
    let Some(us) = since_take() else { return };
    MARKS_NOW.with(|marks| {
        let mut all = marks.get();
        if all[stage] == UNSEEN || stage == ANSWERED {
            all[stage] = us;
            marks.set(all);
        }
    });
}

/// How long ago this thread took the pipeline it has in hand.
fn since_take() -> Option<u32> {
    TAKEN_AT
        .with(Cell::get)
        .map(|at| u32::try_from(at.elapsed().as_micros()).unwrap_or(u32::MAX))
}

/// The make of the take in hand begins (`Pending::make`'s first look).
pub(super) fn making() {
    mark(MAKER);
}

/// `HostPipeline::new` begins: the stages, the translations, the root
/// signature, the DXIL's hash into the entry's name.
pub(super) fn building() {
    mark(HOST);
}

/// The entry's read begins (`super::blobs::pipeline_in`): the store's lock,
/// the file, its check.
pub(super) fn reading_entry() {
    mark(ENTRY);
}

/// The driver is asked for the pipeline (its create, from an entry or
/// compiled).
pub(super) fn calling_driver() {
    mark(DRIVEN);
}

/// The driver answered: its create's own time ends here. What a created
/// pipeline's answer leaves (its blob taken back off it and queued for the
/// writer) is the interval after.
pub(super) fn driver_returned() {
    mark(ANSWERED);
}

/// One shader's translation, made or waited for, in ns: what [`BUILD`]'s
/// part is that is not the host pipeline's own work.
pub(super) fn noted(ns: u64) {
    if !armed() || TAKEN_AT.with(Cell::get).is_none() {
        return;
    }
    TRANSLATED_NS.with(|all| all.set(all.get().saturating_add(ns)));
}

/// A make, timed from the take on this thread and counted when it ends,
/// however it ends ([`finish`]): nothing at all with no take in hand.
struct Took<'a> {
    p: &'a Pending,
    on: bool,
}

impl<'a> Took<'a> {
    fn new(p: &'a Pending) -> Took<'a> {
        let on = armed() && TAKEN_AT.with(Cell::get).is_some();
        if on {
            making();
        }
        Took { p, on }
    }
}

impl Drop for Took<'_> {
    fn drop(&mut self) {
        if self.on {
            finish(self.p);
        }
    }
}

/// Takes so far and takes ended: what is between is in flight now, and a
/// line that says so every report is what a take that never comes back
/// looks like while it is happening.
static TAKES_STARTED: AtomicU64 = AtomicU64::new(0);
static TAKES_ENDED: AtomicU64 = AtomicU64::new(0);

/// Takes since the last line, and how many of those a title thread took.
static TAKEN: AtomicU64 = AtomicU64::new(0);
static TAKEN_HERE: AtomicU64 = AtomicU64::new(0);

/// Takes that ended with the driver asked and answered, and takes that
/// ended without the driver's answer (left out, its blob passed over, no
/// host pipeline, its create refused).
static BACK: AtomicU64 = AtomicU64::new(0);
static NO_CREATE: AtomicU64 = AtomicU64::new(0);

/// Each interval over the takes that ended with the driver, summed and
/// longest, in µs.
static SUM_US: [AtomicU64; INTERVALS] = [const { AtomicU64::new(0) }; INTERVALS];
static LONGEST_US: [AtomicU64; INTERVALS] = [const { AtomicU64::new(0) }; INTERVALS];

/// The take to made time by bucket ([`bucket_of`]), and its shortest and
/// longest.
static TOTALS: [AtomicU64; BUCKETS] = [const { AtomicU64::new(0) }; BUCKETS];
static SHORTEST_US: AtomicU64 = AtomicU64::new(u64::MAX);
static LONGEST_TOTAL_US: AtomicU64 = AtomicU64::new(0);

/// The translations inside [`BUILD`], summed and longest, in µs.
static TRANSLATED_SUM_US: AtomicU64 = AtomicU64::new(0);
static TRANSLATED_LONGEST_US: AtomicU64 = AtomicU64::new(0);

/// The slowest take of the window: its total, its split, its translations,
/// its pipeline's key's first 16 hex digits and the frame it was asked in.
/// A take writes them and then its total, and a line reads the total and
/// then them, so what it prints is the split of some take of the window:
/// two takes that each break the other's record in the same microsecond can
/// mix them, which is why the total is printed beside the split, and why a
/// window with one take in flight — the case this line exists for — cannot.
static WORST_US: AtomicU64 = AtomicU64::new(0);
static WORST_SPLIT: [AtomicU64; INTERVALS] = [const { AtomicU64::new(0) }; INTERVALS];
static WORST_TRANSLATED_US: AtomicU64 = AtomicU64::new(0);
static WORST_KEY: AtomicU64 = AtomicU64::new(0);
static WORST_FRAME: AtomicU64 = AtomicU64::new(0);

/// The upper bound of each bucket of the take to made time, in µs: a quarter
/// of a millisecond, then doubling, and all longer than eight seconds in the
/// last.
const BUCKETS: usize = 16;
const BUCKET_EDGES: [u64; BUCKETS] = [
    250,
    500,
    1_000,
    2_000,
    4_000,
    8_000,
    16_000,
    32_000,
    64_000,
    128_000,
    256_000,
    512_000,
    1_000_000,
    2_000_000,
    4_000_000,
    u64::MAX,
];

/// The bucket `us` falls in.
fn bucket_of(us: u64) -> usize {
    BUCKET_EDGES
        .iter()
        .position(|&edge| us <= edge)
        .unwrap_or(BUCKETS - 1)
}

/// The upper bound of the bucket that first holds half of `hist`'s takes:
/// the median to the bucket's own resolution, from a fixed array, with no
/// sort and nothing kept per take. `None` with no takes in it.
fn median_upper_us(hist: &[u64; BUCKETS]) -> Option<u64> {
    let total: u64 = hist.iter().sum();
    if total == 0 {
        return None;
    }
    let mut seen = 0;
    for (bucket, count) in hist.iter().enumerate() {
        seen += count;
        if seen * 2 >= total {
            return Some(BUCKET_EDGES[bucket]);
        }
    }
    Some(BUCKET_EDGES[BUCKETS - 1])
}

/// The number a pipeline key's first 16 hex digits make: what the worst take
/// is named by, kept as one atomic and not as a string.
fn key_prefix(key: &str) -> u64 {
    key.get(..16).and_then(|hex| u64::from_str_radix(hex, 16).ok()).unwrap_or(0)
}

/// `key` as the line prints it.
fn hex16(key: u64) -> String {
    format!("{key:016x}")
}

/// The intervals of the take `marks` describe, against its end `done`;
/// `None` unless the driver was asked and answered, which is the only case
/// with a split to attribute.
fn intervals(marks: &[u32; MARKS], done: u32) -> Option<[u32; INTERVALS]> {
    let [maker, host, entry, driven, answered] = *marks;
    if driven == UNSEEN || answered == UNSEEN {
        return None;
    }
    Some([
        maker,
        host.saturating_sub(maker),
        entry.saturating_sub(host),
        driven.saturating_sub(entry),
        answered.saturating_sub(driven),
        done.saturating_sub(answered),
    ])
}

/// Counts a take that has just ended: its split, its translations, its
/// total's bucket, and the window's slowest.
fn finish(p: &Pending) {
    let Some(done) = since_take() else { return };
    let marks = MARKS_NOW.with(Cell::get);
    let translated = TRANSLATED_NS.with(Cell::get) / 1_000;
    TAKEN_AT.with(|at| at.set(None));
    MARKS_NOW.with(|marks| marks.set([UNSEEN; MARKS]));
    TRANSLATED_NS.with(|ns| ns.set(0));
    TAKES_ENDED.fetch_add(1, Ordering::Relaxed);
    let Some(split) = intervals(&marks, done) else {
        NO_CREATE.fetch_add(1, Ordering::Relaxed);
        return;
    };
    BACK.fetch_add(1, Ordering::Relaxed);
    let total = u64::from(done);
    TOTALS[bucket_of(total)].fetch_add(1, Ordering::Relaxed);
    SHORTEST_US.fetch_min(total, Ordering::Relaxed);
    LONGEST_TOTAL_US.fetch_max(total, Ordering::Relaxed);
    for (i, us) in split.iter().enumerate() {
        SUM_US[i].fetch_add(u64::from(*us), Ordering::Relaxed);
        LONGEST_US[i].fetch_max(u64::from(*us), Ordering::Relaxed);
    }
    TRANSLATED_SUM_US.fetch_add(translated, Ordering::Relaxed);
    TRANSLATED_LONGEST_US.fetch_max(translated, Ordering::Relaxed);
    if total > WORST_US.load(Ordering::Relaxed) {
        for (i, us) in split.iter().enumerate() {
            WORST_SPLIT[i].store(u64::from(*us), Ordering::Relaxed);
        }
        WORST_TRANSLATED_US.store(translated, Ordering::Relaxed);
        WORST_KEY.store(key_prefix(p.key()), Ordering::Relaxed);
        WORST_FRAME.store(frame_asked(p), Ordering::Relaxed);
        WORST_US.store(total, Ordering::Release);
    }
}

/// The frame `p` was first asked for in: the figure the stall line prints
/// as `0x…` beside a `PipelineWait` (hex there, decimal here, so the two
/// are read as the same frame).
fn frame_asked(p: &Pending) -> u64 {
    match p.asked.load(Ordering::Relaxed) {
        u64::MAX => crate::frame::current(),
        asked => asked,
    }
}

/// One report's takes, as [`line`] prints them: the counts, the take to made
/// time's shortest, median and longest, each interval's mean and longest,
/// the translations inside the build, and the slowest take's own split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Window {
    taken: u64,
    taken_here: u64,
    back: u64,
    no_create: u64,
    in_flight: u64,
    shortest_us: u64,
    median_us: Option<u64>,
    longest_us: u64,
    stages: [[u64; 2]; INTERVALS],
    translated: [u64; 2],
    worst: Option<Worst>,
}

/// The slowest take of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Worst {
    key: u64,
    frame: u64,
    total_us: u64,
    split: [u64; INTERVALS],
    translated_us: u64,
}

/// Each interval's mean and longest, from the window's sums.
fn means(sums: &[u64; INTERVALS], longest: &[u64; INTERVALS], back: u64) -> [[u64; 2]; INTERVALS] {
    let n = back.max(1);
    std::array::from_fn(|i| [sums[i] / n, longest[i]])
}

/// Milliseconds as the lines print them.
fn ms(us: u64) -> String {
    format!("{:.1}", us as f64 / 1e3)
}

/// The median, whose last bucket's bound is not a time: `8000.0+` for every
/// take longer than eight seconds.
fn median_text(median: Option<u64>) -> String {
    match median {
        None => "none".to_owned(),
        Some(u64::MAX) => "8000.0+".to_owned(),
        Some(us) => ms(us),
    }
}

/// The window's line, or `None` when it has nothing to say (no take since
/// the last one and none in flight).
fn line(w: &Window) -> Option<String> {
    if w.taken == 0 && w.back == 0 && w.no_create == 0 && w.in_flight == 0 {
        return None;
    }
    let mut text = format!(
        "pipelines: a take, from a worker taking one to the driver's create (LARP_CARD_TIMES), since the \
         last line: {} taken ({} by a title thread), {} back, {} without a create, {} in flight",
        w.taken, w.taken_here, w.back, w.no_create, w.in_flight
    );
    if w.back == 0 {
        text.push_str("; no take reached the driver's create in it");
    } else {
        let mean = |i: usize| ms(w.stages[i][0]);
        let longest = |i: usize| ms(w.stages[i][1]);
        text.push_str(&format!(
            "; take to made shortest {}, median up to {}, longest {} ms; stages mean/longest ms: take to \
             make {}/{}, make to the host {}/{}, the host to the entry {}/{} (translations {}/{}), the \
             entry's read {}/{}, the driver {}/{}, after the driver {}/{}",
            ms(w.shortest_us),
            median_text(w.median_us),
            ms(w.longest_us),
            mean(POP),
            longest(POP),
            mean(PROLOGUE),
            longest(PROLOGUE),
            mean(BUILD),
            longest(BUILD),
            ms(w.translated[0]),
            ms(w.translated[1]),
            mean(READ),
            longest(READ),
            mean(CREATE),
            longest(CREATE),
            mean(TAIL),
            longest(TAIL),
        ));
    }
    if let Some(worst) = &w.worst {
        let split: Vec<String> = worst.split.iter().map(|us| ms(*us)).collect();
        text.push_str(&format!(
            "; the slowest pso={} in frame {}: {} ms = {} (translations {})",
            hex16(worst.key),
            worst.frame,
            ms(worst.total_us),
            split.join(" + "),
            ms(worst.translated_us),
        ));
    }
    Some(text)
}

/// Says one report's takes ([`line`]) and starts the next window: behind the
/// frame line, with the card's sums and the mip store's, where a second long
/// take is read against the frame it stood in.
pub(crate) fn maker_line() {
    if !armed() {
        return;
    }
    let back = BACK.swap(0, Ordering::Relaxed);
    let window = Window {
        taken: TAKEN.swap(0, Ordering::Relaxed),
        taken_here: TAKEN_HERE.swap(0, Ordering::Relaxed),
        back,
        no_create: NO_CREATE.swap(0, Ordering::Relaxed),
        in_flight: TAKES_STARTED
            .load(Ordering::Relaxed)
            .saturating_sub(TAKES_ENDED.load(Ordering::Relaxed)),
        shortest_us: SHORTEST_US.swap(u64::MAX, Ordering::Relaxed),
        median_us: median_upper_us(&drained_totals()),
        longest_us: LONGEST_TOTAL_US.swap(0, Ordering::Relaxed),
        stages: means(&drained(&SUM_US), &drained(&LONGEST_US), back),
        translated: [
            TRANSLATED_SUM_US.swap(0, Ordering::Relaxed) / back.max(1),
            TRANSLATED_LONGEST_US.swap(0, Ordering::Relaxed),
        ],
        worst: drained_worst(),
    };
    if let Some(text) = line(&window) {
        tracing::info!("{text}");
    }
}

/// A window's counts of each interval, and of the take to made time's
/// buckets, taken out of the statics.
fn drained<const N: usize>(counts: &[AtomicU64; N]) -> [u64; N] {
    std::array::from_fn(|i| counts[i].swap(0, Ordering::Relaxed))
}

fn drained_totals() -> [u64; BUCKETS] {
    drained(&TOTALS)
}

fn drained_worst() -> Option<Worst> {
    let total_us = WORST_US.swap(0, Ordering::Relaxed);
    if total_us == 0 {
        return None;
    }
    Some(Worst {
        key: WORST_KEY.load(Ordering::Relaxed),
        frame: WORST_FRAME.load(Ordering::Relaxed),
        total_us,
        split: drained(&WORST_SPLIT),
        translated_us: WORST_TRANSLATED_US.load(Ordering::Relaxed),
    })
}

/// How many workers make pipelines: three quarters of the logical
/// processors, 2 to 24. A worker is busy for the whole of a compile (the
/// driver's compiler runs on the calling thread), and the whole set is
/// made while the title stands at its menu ([`holding_input`]), where it
/// has little to do itself. On a 32-thread PC (16 cores) the
/// driver's compiles run side by side, at a cost each: the 176 compute
/// pipelines over 0.2 s that one run made one or two at a time took 344 s
/// there, 427 s with eight in flight (1.24 times as long each)
/// and 710 s with 24 (an offline warm of that time on an empty cache, our
/// translation on the same threads, 2.06 times): 8 / 1.24 = 6.5 and
/// 24 / 2.06 = 11.7 compiles' worth at once. Offline, 32 threads made the
/// 83,579 listed pipelines anew in 253 s.
///
/// Fewer on a PC with less memory ([`default_workers_for`]), and more
/// while the title is held at its menu ([`hold_workers_for`]): the second
/// count, of which those past the first leave when the hold ends.
/// `LARP_PRELOAD_THREADS` (or `LARP_PRELOAD_CPU`) sets one count for both:
/// `low`, `medium`, `high`, `max` or a number.
fn worker_count() -> (usize, usize) {
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get());
    let ram_gib = total_ram_gib();
    let default = default_workers_for(logical, ram_gib);
    let env_val = std::env::var("LARP_PRELOAD_THREADS")
        .or_else(|_| std::env::var("LARP_PRELOAD_CPU"))
        .ok();
    let asked = match env_val.as_deref().map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("low") => Some((logical / 4).max(1)),
        Some("medium" | "med") => Some((logical / 2).max(2)),
        Some("high") => Some((logical * 3 / 4).clamp(2, 24)),
        Some("max" | "full") => Some(logical.clamp(2, 32)),
        Some(n) => n.parse::<usize>().ok().map(|v| v.clamp(1, 32)),
        None => None,
    };
    let (workers, while_held) = match asked {
        Some(n) => (n, n),
        None => (default, hold_workers_for(logical, ram_gib)),
    };
    tracing::info!(workers, while_held, logical, ram_gib = ?ram_gib, "host pipeline workers: started");
    (workers, while_held)
}

/// Installed physical RAM in GiB (rounded down), or `None` if unavailable.
fn total_ram_gib() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut mem = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: `dwLength` is initialized to the struct's exact size.
    if unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 && mem.ullTotalPhys > 0 {
        Some(mem.ullTotalPhys >> 30)
    } else {
        None
    }
}

/// Default pipeline compiler worker count: scaled to CPU threads AND capped by
/// physical RAM so concurrent D3D12 driver compiles (~400–600 MB working set each)
/// do not exhaust system memory or thrash the pagefile on 16–32 GiB PCs.
///
/// Measured on 12 threads with 32 GiB, the whole set made anew (83,961
/// pipelines, the driver's own cache empty): 8 workers 2,104 s and 9.9 GB
/// private at most, 9 workers 1,854 s and 9.5 GB, 12 workers 1,723 s and
/// 11.5 GB with 13 GB of the PC's memory still free.
fn default_workers_for(logical: usize, ram_gib: Option<u64>) -> usize {
    let cpu_target = (logical * 3 / 4).clamp(2, 24);
    cpu_target.min(memory_cap(ram_gib)).max(2)
}

/// The most workers a PC's memory lets compile at once.
fn memory_cap(ram_gib: Option<u64>) -> usize {
    // (A PC sold with n GiB reports a little under it: 31 for 32.)
    match ram_gib {
        Some(gb) if gb <= 16 => 4,
        Some(gb) if gb <= 24 => 6,
        Some(gb) if gb <= 32 => 12,
        Some(gb) if gb <= 64 => 16,
        Some(_) => 24,
        None => 8,
    }
}

/// How many workers make pipelines while the title is held at its menu
/// ([`holding_input`]): one for each logical processor, up to 24 and to what
/// the memory lets ([`memory_cap`]). The title draws its menu and nothing
/// else then, and the workers stay below its threads' priority.
fn hold_workers_for(logical: usize, ram_gib: Option<u64>) -> usize {
    logical.clamp(2, 24).min(memory_cap(ram_gib)).max(default_workers_for(logical, ram_gib))
}

/// Whether worker `index` leaves: one of those only the hold has
/// ([`hold_workers_for`]), once the hold is over.
fn leaves(index: usize, steady: usize, holding: bool) -> bool {
    index >= steady && !holding
}

/// The pipeline workers' stack size, if not the default (2 MiB).
///
/// The host driver compiles on these threads: under Wine, vkd3d-proton's
/// DXIL to SPIR-V translation recurses deep enough to pass 2 MiB on some of
/// the title's programs (taken from the Darner fork, `0a7cc751e`).
/// `LARP_WORKER_STACK_MB=<n>` sets it (`0`: the default); unset, 64 MiB
/// under Wine, the default elsewhere. Reserved, not committed: it costs
/// address space, not memory.
fn worker_stack() -> Option<usize> {
    let mb = std::env::var("LARP_WORKER_STACK_MB").ok().and_then(|v| v.trim().parse::<usize>().ok());
    match mb {
        Some(0) => None,
        Some(mb) => Some(mb.min(1024) << 20),
        None => crate::host::on_wine().then_some(64 << 20),
    }
}

/// Starts the workers ([`worker_count`]) on first use.
fn workers() -> bool {
    static RUNNING: OnceLock<bool> = OnceLock::new();
    *RUNNING.get_or_init(|| {
        let mut running = false;
        let (steady, while_held) = worker_count();
        for i in 0..while_held {
            let mut builder = std::thread::Builder::new().name(format!("larp-pipelines-{i}"));
            if let Some(stack) = worker_stack() {
                builder = builder.stack_size(stack);
            }
            let spawned = builder.spawn(move || {
                    register_worker(i);
                    // Its lock and mark ([`PRIORITY_LOCKS`], [`BOOSTED`]); a
                    // worker past them has its own, which no waiter raises by.
                    let spare = (Mutex::new(()), AtomicU8::new(BOOST_NONE));
                    let (lock, mark) = match (PRIORITY_LOCKS.get(i), BOOSTED.get(i)) {
                        (Some(lock), Some(mark)) => (lock, mark),
                        _ => (&spare.0, &spare.1),
                    };
                    let mut raised: Option<bool> = None;
                    loop {
                        if leaves(i, steady, holding_input()) {
                            WORKERS.fetch_sub(1, Ordering::Relaxed);
                            return;
                        }
                        let asked = Instant::now();
                        let p = next(i);
                        // The take: from here to its make's end, what this
                        // pipeline cost is attributed to this thread
                        // ([`took`], `LARP_CARD_TIMES`).
                        took(false);
                        // A draw asked for it before this worker took it: a
                        // title thread may be waiting for it since it was
                        // queued, and found no maker to raise then
                        // ([`until_made`] raises at each wake, and the next
                        // wake may be this pipeline made). Raised from the
                        // start, and set back after it ([`after_made`]).
                        if boost_on_pop(lock, mark, &p, || set_own_thread_priority(true)) {
                            BOOSTS.fetch_add(1, Ordering::Relaxed);
                        }
                        // Below the title's own threads (loading, recording),
                        // but not while it is held at its menu, where it has
                        // little to do ([`raise_in_hold`]); not over a raise
                        // a waiter made meanwhile ([`set_own_priority`]).
                        let want = raised_now(holding_input(), raise_in_hold());
                        raised = set_own_priority(lock, mark, raised, want, |normal| {
                            set_own_thread_priority(normal);
                        });
                        let began = Instant::now();
                        BUSY.fetch_add(1, Ordering::Relaxed);
                        {
                            // Cleared however `make` ends: no stale maker
                            // for a waiter to raise.
                            let _making = Making::new(&p.maker, worker_id(i));
                            p.make();
                        }
                        BUSY.fetch_sub(1, Ordering::Relaxed);
                        // Raised by a waiter: only the worker sets itself
                        // back, at its next pipeline ([`after_made`]).
                        raised = after_made(lock, mark, raised);
                        let ns = |d: Duration| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX);
                        WORKER_NS[0].fetch_add(ns(began - asked), Ordering::Relaxed);
                        WORKER_NS[1].fetch_add(ns(began.elapsed()), Ordering::Relaxed);
                        finished();
                    }
                });
            if let Err(e) = spawned {
                tracing::warn!(error = %e, "host pipeline workers: one not started");
            } else {
                WORKERS.fetch_add(1, Ordering::Relaxed);
                running = true;
            }
        }
        running
    })
}

/// Whether the workers run at normal priority while the title is held at
/// its menu ([`holding_input`]), and below normal only from then on.
/// `LARP_PIPELINE_HOLD_PRIORITY=normal|below`.
fn raise_in_hold() -> bool {
    static RAISE: OnceLock<bool> = OnceLock::new();
    *RAISE.get_or_init(|| parse_raise_in_hold(std::env::var("LARP_PIPELINE_HOLD_PRIORITY").ok().as_deref()))
}

fn parse_raise_in_hold(value: Option<&str>) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("normal" | "1") => true,
        Some("below" | "below_normal" | "0") => false,
        _ => RAISE_IN_HOLD_DEFAULT,
    }
}

const RAISE_IN_HOLD_DEFAULT: bool = false;

/// Whether a worker runs at normal priority for the pipeline it makes next.
fn raised_now(holding: bool, raise_in_hold: bool) -> bool {
    holding && raise_in_hold
}

/// Workers a waiting thread can raise ([`boost_maker`]); any past these
/// keep their own priority throughout.
const BOOSTABLE: usize = 64;

/// Each worker's thread, duplicated with only the rights to set and read
/// its priority ([`register_worker`]); 0 before it starts or if that
/// failed. Never closed: a waiter may hold one it just read, and a closed
/// handle's value can be reused for another object; a thread that left
/// keeps a valid handle its priority calls fail on.
static WORKER_HANDLES: [AtomicUsize; BOOSTABLE] = [const { AtomicUsize::new(0) }; BOOSTABLE];

/// Boost state per worker in [`BOOSTED`]: unboosted, provisionally
/// checking ownership under [`PRIORITY_LOCKS`], or raised to normal priority.
/// Separating `BOOST_CHECKING` from `BOOST_RAISED` keeps `after_made`
/// lock-free when unboosted without letting a stale waiter's provisional
/// check make a live waiter (or `boost_on_pop`) skip raising on its
/// lock-free fast path.
const BOOST_NONE: u8 = 0;
const BOOST_CHECKING: u8 = 1;
const BOOST_RAISED: u8 = 2;

/// Workers raised to normal priority by a thread waiting for the pipeline
/// they make ([`boost_maker`]), until they set themselves back
/// ([`after_made`]). Set and cleared only under the worker's lock
/// ([`PRIORITY_LOCKS`]); read without it only to skip taking it.
static BOOSTED: [AtomicU8; BOOSTABLE] = [const { AtomicU8::new(BOOST_NONE) }; BOOSTABLE];

/// Taken around each change of worker `i`'s priority and of its mark in
/// [`BOOSTED`], by the worker and by the threads that raise it: every
/// priority call on one worker is ordered by it, so a worker never sets
/// itself back over a raise it has not seen, and a raise never lands after
/// the worker is done with the pipeline it was for. Not taken by a worker
/// whose priority stays as it knows it, nor by a waiter that finds it marked.
static PRIORITY_LOCKS: [Mutex<()>; BOOSTABLE] = [const { Mutex::new(()) }; BOOSTABLE];

/// Worker `i`'s id in [`Pending::maker`]: its index plus one.
fn worker_id(i: usize) -> u32 {
    u32::try_from(i + 1).unwrap_or(u32::MAX)
}

/// Sets the calling worker's own priority: normal, or below normal.
/// Whether it was set.
fn set_own_thread_priority(normal: bool) -> bool {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL, THREAD_PRIORITY_NORMAL,
    };
    let priority = if normal { THREAD_PRIORITY_NORMAL } else { THREAD_PRIORITY_BELOW_NORMAL };
    // SAFETY: a plain call on our own thread's pseudo handle.
    unsafe { SetThreadPriority(GetCurrentThread(), priority) != 0 }
}

/// Keeps worker `i`'s thread handle for [`boost_maker`] (on the worker's own thread).
fn register_worker(i: usize) {
    use windows_sys::Win32::Foundation::{DuplicateHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThread, THREAD_QUERY_LIMITED_INFORMATION, THREAD_SET_LIMITED_INFORMATION,
    };
    let Some(slot) = WORKER_HANDLES.get(i) else { return };
    let mut handle: HANDLE = std::ptr::null_mut();
    // SAFETY: duplicates this thread's pseudo handle into a real one, for
    // this process, with no options.
    let duplicated = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            GetCurrentThread(),
            GetCurrentProcess(),
            &mut handle,
            THREAD_SET_LIMITED_INFORMATION | THREAD_QUERY_LIMITED_INFORMATION,
            0,
            0,
        )
    } != 0;
    if duplicated {
        slot.store(handle as usize, Ordering::Release);
    } else {
        tracing::debug!(worker = i, "host pipeline workers: no handle to raise one by, waits on it are not boosted");
    }
}

/// The worker a thread waiting for a pipeline raises: the one making it
/// (`maker`, its index plus one, [`Pending::maker`]), unless it is made or
/// past [`BOOSTABLE`].
fn boost_target(maker: u32, made: bool) -> Option<usize> {
    let i = usize::try_from(maker).ok()?.checked_sub(1)?;
    (!made && i < BOOSTABLE).then_some(i)
}

/// Raises a worker (`raise`) and marks it raised (`mark`), under its lock
/// (`lock`), if it is not marked yet and still makes the pipeline the raise
/// is for (`still_making`): whether it raised it. A `raise` that fails
/// (false) leaves it unmarked. Once at most, never retried: the worker
/// clears the mark and sets itself back only under the same lock
/// ([`after_made`], [`set_own_priority`]), so no raise lands unmarked after
/// it set itself back, and none outlasts the pipeline it was for.
///
/// `BOOST_CHECKING` is stored before `still_making` looks, as the worker
/// gives the pipeline up ([`Making`]) before it looks at the mark
/// ([`after_made`]), all sequentially consistent: either the worker sees
/// `!= BOOST_NONE` and waits for the lock to clear it, or `still_making`
/// sees the pipeline given up and the mark returns to `BOOST_NONE` with no
/// raise. Because the lock-free fast path only skips on `BOOST_RAISED`, a
/// stale waiter checking an already-finished pipeline never causes a
/// concurrent live waiter or `boost_on_pop` to skip raising.
fn raise_marked(
    lock: &Mutex<()>,
    mark: &AtomicU8,
    still_making: impl FnOnce() -> bool,
    raise: impl FnOnce() -> bool,
) -> bool {
    if mark.load(Ordering::Acquire) == BOOST_RAISED {
        return false;
    }
    let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
    if mark.load(Ordering::Relaxed) == BOOST_RAISED {
        return false;
    }
    mark.store(BOOST_CHECKING, Ordering::SeqCst);
    if still_making() && raise() {
        mark.store(BOOST_RAISED, Ordering::SeqCst);
        return true;
    }
    mark.store(BOOST_NONE, Ordering::SeqCst);
    false
}

/// A worker's priority as it knows it (`raised`, [`raised_now`]) after a
/// pipeline: forgotten if a waiter raised it meanwhile (`mark`), so the
/// worker sets it again before its next pipeline. Waiters only raise; only
/// the worker lowers itself. Its lock (`lock`) is taken only when
/// `mark != BOOST_NONE`.
fn after_made(lock: &Mutex<()>, mark: &AtomicU8, raised: Option<bool>) -> Option<bool> {
    if mark.load(Ordering::SeqCst) == BOOST_NONE {
        return raised;
    }
    let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
    if mark.swap(BOOST_NONE, Ordering::SeqCst) == BOOST_RAISED { None } else { raised }
}

/// Sets a worker's own priority (`set`, normal if true) to `want` for its
/// next pipeline, unless it has it already as it knows it (`raised`), or a
/// waiter raised it (`mark`): raised, it stays so until [`after_made`].
/// The priority it knows then. Under its lock (`lock`) only to change it,
/// so no waiter's raise falls between the look at the mark and the change.
fn set_own_priority(
    lock: &Mutex<()>,
    mark: &AtomicU8,
    raised: Option<bool>,
    want: bool,
    set: impl FnOnce(bool),
) -> Option<bool> {
    if raised == Some(want) {
        return raised;
    }
    let _held = lock.lock().unwrap_or_else(|e| e.into_inner());
    if mark.load(Ordering::Relaxed) == BOOST_RAISED {
        return raised;
    }
    set(want);
    Some(want)
}

/// Raises a worker that just took `p` ([`Queue::pop`]) itself (`raise`), if
/// a draw asked for `p` before ([`ready`] marks the ask before it queues it,
/// under the queue's lock): whether it did ([`raise_marked`]). A thread that
/// waits for `p` and looks at its maker later ([`boost_maker`]) finds it
/// marked and leaves it.
fn boost_on_pop(lock: &Mutex<()>, mark: &AtomicU8, p: &Pending, raise: impl FnOnce() -> bool) -> bool {
    p.asked.load(Ordering::Relaxed) != u64::MAX && raise_marked(lock, mark, || true, raise)
}

/// Raises the worker making `p` (`raise`, given its index), through its
/// lock and mark in `locks` and `marks` ([`raise_marked`]): whether it did.
/// Its maker is looked at again under the lock, so a worker that finished
/// `p` or gave it up to another meanwhile is left as it is.
fn boost_maker_in(p: &Pending, locks: &[Mutex<()>], marks: &[AtomicU8], raise: impl FnOnce(usize) -> bool) -> bool {
    let target = || boost_target(p.maker.load(Ordering::SeqCst), p.made.get().is_some());
    let Some(i) = target() else { return false };
    let (Some(lock), Some(mark)) = (locks.get(i), marks.get(i)) else { return false };
    raise_marked(lock, mark, || target() == Some(i), || raise(i))
}

/// Raises the worker making `p` to normal priority, for a thread that waits
/// for it: a below-normal worker is otherwise preempted by the title's own
/// threads while the title's render thread waits on it (priority
/// inversion). Once per worker until it sets itself back ([`after_made`]);
/// never one that is done with `p` ([`boost_maker_in`]).
fn boost_maker(p: &Pending) {
    let raised = boost_maker_in(p, &PRIORITY_LOCKS, &BOOSTED, |i| {
        let handle = WORKER_HANDLES[i].load(Ordering::Acquire);
        // SAFETY: a handle of ours with the right to set the priority, never closed.
        handle != 0
            && unsafe {
                use windows_sys::Win32::System::Threading::{SetThreadPriority, THREAD_PRIORITY_NORMAL};
                SetThreadPriority(handle as windows_sys::Win32::Foundation::HANDLE, THREAD_PRIORITY_NORMAL) != 0
            }
    });
    if raised {
        BOOSTS.fetch_add(1, Ordering::Relaxed);
    }
}

/// Workers raised by a waiting thread ([`boost_maker`]), since the start.
static BOOSTS: AtomicU64 = AtomicU64::new(0);

/// Gives up a pipeline's maker (`slot`, [`Pending::maker`]) when the worker
/// whose id it holds (`id`, [`worker_id`]) is done with it, however
/// [`Pending::make`] ends. Left to another worker that took it since: one
/// released unasked ([`Pending::release_if_unasked`]) can be asked for,
/// queued and taken again before the worker that released it gets here.
struct Making<'a> {
    slot: &'a AtomicU32,
    id: u32,
}

impl<'a> Making<'a> {
    fn new(slot: &'a AtomicU32, id: u32) -> Self {
        Self { slot, id }
    }
}

impl Drop for Making<'_> {
    fn drop(&mut self) {
        // Sequentially consistent, before the worker looks at its mark
        // ([`raise_marked`]).
        let _ = self.slot.compare_exchange(self.id, 0, Ordering::SeqCst, Ordering::SeqCst);
    }
}

/// The workers' time since the start, in ns: waiting for a pipeline to
/// make, and making them (of which the translations' and the host's are
/// `TRANSLATION_NS` and the blobs' counts). Read by [`say_drained`].
static WORKER_NS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The most pipelines waiting at once since the workers last ran out.
static PEAK: AtomicU64 = AtomicU64::new(0);

/// The most pipelines waiting at once since the start: never reset, unlike
/// [`PEAK`] ([`say_drained`]); said when the hold ends ([`progress`]).
static HOLD_PEAK: AtomicU64 = AtomicU64::new(0);

/// The workers ran out of work: the "host pipelines: all made" line, after
/// a batch of 10 or more.
fn say_drained() {
    use super::blobs::{LOADED, MADE};
    if PEAK.swap(0, Ordering::Relaxed) >= 10 {
        let (from_blob, compiled) = super::blobs::in_play_counts();
        tracing::debug!(
            made = MADE.load(Ordering::Relaxed),
            loaded = LOADED.load(Ordering::Relaxed),
            made_by_title_threads = MADE_HERE.load(Ordering::Relaxed),
            created_in_play = from_blob.n + compiled.n,
            created_in_play_from_blob = from_blob.n,
            from_blob_driver_ms = format_args!("{:.1}", from_blob.total_ms),
            from_blob_longest_ms = format_args!("{:.1}", from_blob.longest_ms),
            created_in_play_compiled = compiled.n,
            compiled_driver_ms = format_args!("{:.1}", compiled.total_ms),
            compiled_longest_ms = format_args!("{:.1}", compiled.longest_ms),
            blocked_ms_total = format_args!("{:.3}", blocked_ms()),
            kept_for_draws = KEPT_FOR_DRAWS.load(Ordering::Relaxed),
            kept_compute = KEPT_COMPUTE.load(Ordering::Relaxed),
            released_unasked = RELEASED.load(Ordering::Relaxed),
            not_made_blob_on_disk = super::blobs::PASSED_OVER.load(Ordering::Relaxed),
            lasting_waits_kept = KEPT[0].load(Ordering::Relaxed),
            lasting_waits_lost = KEPT[1].load(Ordering::Relaxed),
            lasting_wait_ms = KEPT_MS.load(Ordering::Relaxed),
            created_graphics = CREATED[0].load(Ordering::Relaxed),
            created_compute = CREATED[1].load(Ordering::Relaxed),
            short_wait_episodes = SHORT[0].load(Ordering::Relaxed),
            short_wait_episode_ms = SHORT[1].load(Ordering::Relaxed),
            watchdog_feeds = FEEDS.load(Ordering::Relaxed),
            resident_gb = format_args!("{:.1}", crate::host::private_resident() as f64 / 1e9),
            workers_waiting_s = WORKER_NS[0].load(Ordering::Relaxed) / 1_000_000_000,
            workers_making_s = WORKER_NS[1].load(Ordering::Relaxed) / 1_000_000_000,
            translating_s = super::TRANSLATION_NS[0].load(Ordering::Relaxed) / 1_000_000_000,
            waiting_for_translations_s =
                super::TRANSLATION_NS[1].load(Ordering::Relaxed) / 1_000_000_000,
            "host pipelines: all made"
        );
    }
}

/// Breakable-glass alpha prepass pixel shader that crashes AMD's `amdxc64`
/// shader compiler on RX 9060 XT / 9070 XT (RDNA 3/4). Skipped automatically
/// on AMD GPUs unless `LARP_AMD_GLASS_PREPASS=1`.
const AMD_GLASS_PREPASS: &str = "cad3ecfdcdcf2a7d";

/// Parses `LARP_LEAVE_OUT` hashes (with an optional `0x` prefix) and invalid entries.
fn parse_leave_out(value: Option<&str>) -> (Vec<String>, Vec<String>) {
    let mut hashes = Vec::new();
    let mut invalid = Vec::new();
    for raw in value.unwrap_or_default().split(',') {
        let token = raw.trim();
        if token.is_empty() {
            continue;
        }
        let hash = token
            .strip_prefix("0x")
            .or_else(|| token.strip_prefix("0X"))
            .unwrap_or(token)
            .to_ascii_lowercase();
        if hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            if !hashes.contains(&hash) {
                hashes.push(hash);
            }
        } else {
            invalid.push(token.to_owned());
        }
    }
    (hashes, invalid)
}

/// Shader hashes whose pipelines are skipped via `LARP_LEAVE_OUT=<hash>[,...]`.
fn leave_out() -> &'static [String] {
    static HASHES: OnceLock<Vec<String>> = OnceLock::new();
    HASHES.get_or_init(|| {
        let value = std::env::var("LARP_LEAVE_OUT").ok();
        let (hashes, invalid) = parse_leave_out(value.as_deref());
        if !invalid.is_empty() {
            tracing::warn!(
                invalid = ?invalid,
                valid = hashes.len(),
                "LARP_LEAVE_OUT ignored invalid shader hash entries"
            );
        }
        hashes
    })
}

fn amd_glass_left_out(shaders: &[Arc<Shader>]) -> bool {
    static KEEP: OnceLock<bool> = OnceLock::new();
    if *KEEP.get_or_init(|| std::env::var_os("LARP_AMD_GLASS_PREPASS").is_some_and(|v| v == "1")) {
        return false;
    }
    static IS_AMD: OnceLock<bool> = OnceLock::new();
    let is_amd = *IS_AMD.get_or_init(|| crate::host::host().is_some_and(|h| h.is_amd()));
    is_amd && shaders.iter().any(|s| s.hash.eq_ignore_ascii_case(AMD_GLASS_PREPASS))
}

fn left_out(shaders: &[Arc<Shader>]) -> Option<&'static str> {
    if !leave_out().is_empty() && shaders.iter().any(|s| leave_out().contains(&s.hash)) {
        return Some("named in LARP_LEAVE_OUT");
    }
    if amd_glass_left_out(shaders) {
        return Some("AMD amdxc64 breakable-glass prepass crash workaround (LARP_AMD_GLASS_PREPASS=1 keeps it)");
    }
    None
}

/// `LARP_PRELOAD=1` (off unless set): the run only makes the pipelines the
/// list of earlier runs names, then leaves before any input, once the
/// list and the blobs are on disk; the next start finds them all and its
/// hold at the menu is short. `LARP_PRELOAD_FLUSH_S` (default 120): how long
/// it waits at most for the blob writer before leaving.
fn preload_done(made: u64) {
    super::blobs::save_created();
    // The blobs are written by their own thread: until it has none left.
    let limit = Duration::from_secs(flush_limit_s(
        std::env::var("LARP_PRELOAD_FLUSH_S").ok().as_deref(),
    ));
    let began = Instant::now();
    loop {
        let queued = super::blobs::queued_writes();
        if let Some(code) = preload_exit_code(queued, began.elapsed(), limit) {
            tracing::info!(
                made,
                blobs_not_written = queued,
                exit_code = code,
                "pipelines: preload done, leaving"
            );
            std::process::exit(code);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

const PRELOAD_FLUSH_S: u64 = 120;

/// Whether `LARP_PRELOAD`'s value asks for a preload run, which leaves
/// before any input: only `1` (or `on`, `true`, `yes`), case and
/// surrounding whitespace ignored. Anything else, empty and `0 ` (cmd
/// keeps the space in `set LARP_PRELOAD=0 && ...`) among them, is a
/// normal run.
fn preload_asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

/// `LARP_PRELOAD_FLUSH_S`'s value in seconds, [`PRELOAD_FLUSH_S`] when unset or not a number.
fn flush_limit_s(value: Option<&str>) -> u64 {
    value.and_then(|s| s.trim().parse().ok()).unwrap_or(PRELOAD_FLUSH_S)
}

/// The preload exit code once the writer has drained or the deadline has
/// passed: `None` while the wait goes on, `Some(0)` when the writer has none
/// queued (a moment after the start, so the last jobs may be handed over),
/// and `Some(1)` when `limit` passed with writes still queued. With a fixed
/// wait of 10 s a run of 12 workers left 5,722 of 74,632 blobs unwritten, and
/// the run said it had succeeded.
fn preload_exit_code(queued: u64, waited: Duration, limit: Duration) -> Option<i32> {
    if waited >= limit {
        return Some(i32::from(queued != 0));
    }
    (queued == 0 && waited >= Duration::from_secs(1)).then_some(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn a_full_world_load_stops_reading_the_commit() {
        assert!(world_load_reads_commit(0, 1024));
        assert!(world_load_reads_commit(64, 1024));
        assert!(!world_load_reads_commit(65, 1024));
        assert!(!world_load_reads_commit(1024, 1024));
    }

    #[test]
    fn the_world_load_marks_at_most_its_cap_and_none_when_commit_is_low() {
        for cap in [256, 512, 1024] {
            let last = u64::try_from(cap).unwrap() - 1;
            assert!(world_load_may_mark(0, cap, false), "cap {cap}");
            assert!(world_load_may_mark(last, cap, false), "cap {cap}: the last one");
            assert!(!world_load_may_mark(last + 1, cap, false), "cap {cap}: past it");
            assert!(!world_load_may_mark(0, cap, true), "cap {cap}: commit low");
        }
        // A larger cap admits what a smaller one refuses.
        assert!(!world_load_may_mark(256, 256, false));
        assert!(world_load_may_mark(256, 512, false));
    }

    #[test]
    fn world_load_places_taken_at_once_never_pass_the_cap() {
        // Eight threads ask for a place at the same moment, with fewer
        // places than threads: as many get one as there are places, and
        // the count ends at the cap, whichever thread is first.
        const THREADS: usize = 8;
        for cap in [1usize, 3, 7] {
            for _ in 0..200 {
                let marked = AtomicU64::new(0);
                let start = std::sync::Barrier::new(THREADS);
                let got: usize = std::thread::scope(|s| {
                    let asking: Vec<_> = (0..THREADS)
                        .map(|_| {
                            s.spawn(|| {
                                start.wait();
                                usize::from(take_world_load_place(&marked, cap))
                            })
                        })
                        .collect();
                    asking.into_iter().map(|t| t.join().expect("a thread that asks for a place")).sum()
                });
                assert_eq!(got, cap, "cap {cap}: places given");
                assert_eq!(marked.load(Ordering::Relaxed), cap as u64, "cap {cap}: the count");
            }
        }
        // One thread: a place while one is left, none after, and the count stays.
        let marked = AtomicU64::new(0);
        assert!(take_world_load_place(&marked, 2));
        assert!(take_world_load_place(&marked, 2));
        assert!(!take_world_load_place(&marked, 2));
        assert!(!take_world_load_place(&marked, 2));
        assert_eq!(marked.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn world_load_cap_scales_with_commit_headroom() {
        const GIB: u64 = 1 << 30;
        assert_eq!(world_load_cap(None), 256, "unread: the floor");
        assert_eq!(world_load_cap(Some(0)), 256);
        assert_eq!(world_load_cap(Some(8 * GIB - 1)), 256);
        assert_eq!(world_load_cap(Some(8 * GIB)), 512);
        assert_eq!(world_load_cap(Some(16 * GIB - 1)), 512);
        assert_eq!(world_load_cap(Some(16 * GIB)), 1024);
        assert_eq!(world_load_cap(Some(u64::MAX)), 1024);
    }

    #[test]
    fn a_creation_is_classified_compute_drawn_or_other() {
        // A compute pipeline is never in the drawn list: only draws are noted,
        // and reading it there would be a file read and a commit sample on a
        // creation that has nothing to ask it.
        let mut read = false;
        assert_eq!(
            kind_of(true, || {
                read = true;
                true
            }),
            Kind::Compute
        );
        assert!(!read, "a compute creation read the drawn list");
        assert_eq!(kind_of(false, || true), Kind::GraphicsDrawn);
        assert_eq!(kind_of(false, || false), Kind::GraphicsOther);
    }

    #[test]
    fn only_a_compute_creation_is_queued_where_the_lazy_path_would_leave_it() {
        assert!(preload_on_creation(true, || Kind::Compute));
        // Graphics keeps `queue_skips_warmed`'s answer: drawn or not, it is
        // left to its first draw.
        assert!(!preload_on_creation(true, || Kind::GraphicsDrawn));
        assert!(!preload_on_creation(true, || Kind::GraphicsOther));
        for kind in [Kind::Compute, Kind::GraphicsDrawn, Kind::GraphicsOther] {
            assert!(!preload_on_creation(false, || kind), "{kind:?}");
        }
    }

    #[test]
    fn preload_on_creation_is_off_unless_asked() {
        assert!(!parse_preload_on_creation(None));
        for off in ["", " ", "0", "0 ", "off", "OFF", "false", "no", "junk"] {
            assert!(!parse_preload_on_creation(Some(off)), "{off:?}");
        }
        for on in ["1", " 1 ", "on", "True", "yes"] {
            assert!(parse_preload_on_creation(Some(on)), "{on:?}");
        }
    }

    #[test]
    fn the_kind_is_not_read_when_the_switch_is_off() {
        let mut read = false;
        assert!(!preload_on_creation(false, || {
            read = true;
            Kind::Compute
        }));
        assert!(!read);
    }

    #[test]
    fn a_load_window_marks_a_warmed_creation_without_its_switch() {
        // Inside a load window a warmed-and-released creation is marked to be
        // made and kept now, with the switch or without it: its blob is on
        // disk, so the making is a read of that blob inside the load, and the
        // draw that would have made it is the frame's stop (row 3 of the
        // register).
        assert!(load_marks(true, false, true));
        assert!(load_marks(true, true, true));
        // The switch keeps marking every creation in the window, warmed or not.
        assert!(load_marks(false, true, true));
        // One neither warmed nor switched is left to its first draw.
        assert!(!load_marks(false, false, true));
        // Outside a window nothing is marked, the switch or not: a run with no
        // load in it is the run it was.
        for warmed in [false, true] {
            for keep in [false, true] {
                assert!(!load_marks(warmed, keep, false), "warmed={warmed} keep={keep}");
            }
        }
    }

    #[test]
    fn a_creation_is_marked_only_where_a_load_window_marks_it() {
        // The decision `created` takes, over the two inputs it reads from the
        // creation itself: a compute one is never marked, and one that is
        // neither warmed nor switched is the ordinary creation of a run with no
        // load in it.
        let warm = AtomicBool::new(true);
        let cold = AtomicBool::new(false);
        assert!(marks_at_creation(false, &warm, false, || true, || true));
        assert!(!marks_at_creation(true, &warm, true, || true, || true), "a compute creation was marked");
        for (keep, warmed) in [(false, &warm), (false, &cold), (true, &warm), (true, &cold)] {
            assert!(
                !marks_at_creation(false, warmed, keep, || false, || true),
                "outside the window, keep={keep}"
            );
        }
        assert!(!marks_at_creation(false, &cold, false, || true, || true), "a cold creation was marked");
        assert!(marks_at_creation(false, &cold, true, || true, || true), "the switch marks a cold one");
        // The cap and the commit guard can refuse a mark they were asked about.
        assert!(!marks_at_creation(false, &warm, false, || true, || false), "a refused mark was taken");
        // A creation that is neither warmed nor switched reaches neither probe:
        // `in_load_window` reads the clock and `world_load_admits` samples
        // Windows commit, and both are on the creation path (`created`).
        assert!(
            !marks_at_creation(
                false,
                &cold,
                false,
                || -> bool { panic!("the window probe ran for a creation that is neither warmed nor switched") },
                || -> bool { panic!("the admission probe ran for a creation that is neither warmed nor switched") }
            )
        );
    }

    #[test]
    fn the_mark_is_stored_on_the_creation_it_was_taken_for() {
        // The branch's load-bearing line: `created` stores the mark, and only a
        // marked creation is queued to be made (`queue_skips_warmed`). Asked of
        // the two atomics a creation carries, so that it needs no device — a
        // suite that stays green with the store deleted is a suite that has not
        // read this line at all.
        let warmed = AtomicBool::new(false);
        let world = AtomicBool::new(false);
        mark_at_creation(false, &warmed, &world, false, || true, || true);
        assert!(!world.load(Ordering::Relaxed), "a cold creation was marked");

        let warmed = AtomicBool::new(true);
        let world = AtomicBool::new(false);
        mark_at_creation(false, &warmed, &world, false, || true, || true);
        assert!(world.load(Ordering::Relaxed), "the mark was not stored: its first draw would make it");

        let warmed = AtomicBool::new(true);
        let world = AtomicBool::new(false);
        mark_at_creation(false, &warmed, &world, false, || true, || false);
        assert!(!world.load(Ordering::Relaxed), "a refused mark was stored");

        let warmed = AtomicBool::new(true);
        let world = AtomicBool::new(false);
        mark_at_creation(true, &warmed, &world, true, || true, || true);
        assert!(!world.load(Ordering::Relaxed), "a compute creation was marked");
    }

    #[test]
    fn a_make_counts_at_load_only_when_it_made_one_the_load_keeps() {
        // `WARMED_AT_LOAD` is counted in `Pending::make`, where the making
        // happens, so that a mark whose making came to nothing is not in it: a
        // mark passed over (its blob already on disk), one `LARP_SKIP_PIPELINES`
        // never started, one the commit guard re-read at the make dropped.
        assert!(made_at_load(true, true, true));
        assert!(!made_at_load(false, true, true), "nothing was made");
        assert!(!made_at_load(true, false, true), "made and let go: not the load's");
        assert!(!made_at_load(true, true, false), "not warmed and released before: not this count");
    }

    #[test]
    fn the_hold_ends_the_window_in_every_run_not_only_with_the_switch() {
        // The one line that makes a load window open at all: the hold's end is
        // stored whatever `keep_world_load()` reads (on unless `0` now, and a
        // load window still marks warmed-and-released creations with it off,
        // row 3). A `note_hold_ended` that stored the clock only inside
        // `if keep_world_load()` would leave this at 0 with the switch off and
        // row 3 would never fire.
        HOLD_ENDED_MS.store(0, Ordering::Relaxed);
        note_hold_ended();
        let ended = HOLD_ENDED_MS.swap(0, Ordering::Relaxed);
        assert!(ended != 0, "the hold's end was not kept, so no window opens without the switch");
    }

    #[test]
    fn a_warmed_pipeline_is_queued_again_only_when_a_load_marks_it() {
        assert!(!queue_skips_warmed(false, false, false));
        assert!(!queue_skips_warmed(false, true, false));
        assert!(queue_skips_warmed(true, false, false));
        assert!(!queue_skips_warmed(true, true, false));
        // A compute pipeline the title creates again in play is made now rather
        // than left to its first dispatch: a dispatch waits for it on the title
        // thread, a draw is dropped for one frame by the budget.
        assert!(!queue_skips_warmed(true, false, true));
        assert!(!queue_skips_warmed(true, true, true));
    }

    #[test]
    fn world_load_window_needs_the_detour_and_closes() {
        let ended = 10_000;
        // Open: detour placed, hold over, phases not built, within the window.
        assert!(in_world_load(true, false, false, ended, ended + 5_000));
        // No detour (no hook for this build, or not placed): never opens.
        assert!(!in_world_load(false, false, false, ended, ended + 5_000));
        // Still at the menu's hold, or the hold never ended.
        assert!(!in_world_load(true, true, false, ended, ended + 5_000));
        assert!(!in_world_load(true, false, false, 0, 5_000));
        // The render phases are built: closed.
        assert!(!in_world_load(true, false, true, ended, ended + 5_000));
        // Past the time limit: closed.
        assert!(in_world_load(true, false, false, ended, ended + WORLD_LOAD_WINDOW_MS - 1));
        assert!(!in_world_load(true, false, false, ended, ended + WORLD_LOAD_WINDOW_MS));
    }

    #[test]
    fn keep_world_load_is_on_unless_zero() {
        assert!(parse_keep_world_load(None), "unset is on");
        assert!(parse_keep_world_load(Some("")), "blanked is on");
        assert!(parse_keep_world_load(Some("1")));
        assert!(parse_keep_world_load(Some(" 1 ")));
        assert!(parse_keep_world_load(Some("junk")), "an unknown word is not an off word");
        for off in ["0", " 0 ", "off", "OFF", "false", "no"] {
            assert!(!parse_keep_world_load(Some(off)), "{off}");
        }
    }

    #[test]
    fn commit_headroom_saturates_at_zero() {
        let commit = SystemCommit { used: 60 << 30, limit: 64 << 30 };
        assert_eq!(commit.headroom(), 4 << 30);
        let over_limit = SystemCommit { used: 65 << 30, ..commit };
        assert_eq!(over_limit.headroom(), 0);
    }

    #[test]
    fn only_disk_warmed_unasked_pipelines_become_eligible_for_recreation() {
        let base = Arc::new(Pending::new(Vec::new(), None));
        let quad = Pending::quad_of(&base);
        for pipeline in [&*base, &quad] {
            pipeline.queue_state.store(MAKING, Ordering::Relaxed);
            assert!(!pipeline.release_if_unasked(true));
            assert!(!pipeline.warmed.load(Ordering::Relaxed));
            assert_eq!(pipeline.queue_state.load(Ordering::Relaxed), MAKING);

            pipeline.asked.store(0, Ordering::Relaxed);
            assert!(!pipeline.release_if_unasked(false));
            assert_eq!(pipeline.queue_state.load(Ordering::Relaxed), MAKING);

            pipeline.asked.store(u64::MAX, Ordering::Relaxed);
            assert!(pipeline.release_if_unasked(false));
            assert!(pipeline.warmed.load(Ordering::Relaxed));
            assert_eq!(pipeline.queue_state.load(Ordering::Relaxed), NOT_QUEUED);
        }
    }

    #[test]
    fn preload_runs_only_when_asked_for() {
        assert!(!preload_asked(None));
        // `set LARP_PRELOAD=0 && larp ...` in cmd keeps the space before `&&`.
        for off in ["0", "0 ", " 0", "", " ", "off", "OFF", "false", "no"] {
            assert!(!preload_asked(Some(off)), "{off:?}");
        }
        for on in ["1", " 1 ", "on", "True", "yes"] {
            assert!(preload_asked(Some(on)), "{on:?}");
        }
    }

    #[test]
    fn flush_limit_reads_a_padded_number() {
        assert_eq!(flush_limit_s(None), PRELOAD_FLUSH_S);
        assert_eq!(flush_limit_s(Some("30")), 30);
        assert_eq!(flush_limit_s(Some("30 ")), 30);
        assert_eq!(flush_limit_s(Some("soon")), PRELOAD_FLUSH_S);
    }

    #[test]
    fn parse_wait_budget_handles_opt_in_values() {
        assert_eq!(parse_wait_budget(None), None);
        assert_eq!(parse_wait_budget(Some("")), None);
        assert_eq!(parse_wait_budget(Some("0")), None);
        assert_eq!(parse_wait_budget(Some(" 0 ")), None);
        assert_eq!(parse_wait_budget(Some("-5")), None);
        assert_eq!(parse_wait_budget(Some("invalid")), None);
        assert_eq!(parse_wait_budget(Some("8")), Some(Duration::from_millis(8)));
        assert_eq!(parse_wait_budget(Some(" 12 ")), Some(Duration::from_millis(12)));
    }

    #[test]
    fn parse_quad_prewarm_is_on_only_for_one() {
        assert!(!parse_quad_prewarm(None));
        assert!(!parse_quad_prewarm(Some("")));
        assert!(!parse_quad_prewarm(Some("0")));
        assert!(!parse_quad_prewarm(Some("true")));
        assert!(!parse_quad_prewarm(Some("11")));
        assert!(parse_quad_prewarm(Some("1")));
        assert!(parse_quad_prewarm(Some(" 1 ")));
    }

    #[test]
    fn default_workers_are_capped_by_memory_and_never_exceed_the_processors_share() {
        // 12 threads: 9 by the processors, 8 with 32 GiB (reported as 31).
        assert_eq!(default_workers_for(12, Some(31)), 9);
        assert_eq!(default_workers_for(12, Some(32)), 9);
        assert_eq!(default_workers_for(24, Some(31)), 12);
        assert_eq!(default_workers_for(12, Some(15)), 4);
        assert_eq!(default_workers_for(12, Some(23)), 6);
        assert_eq!(default_workers_for(12, Some(63)), 9);
        assert_eq!(default_workers_for(12, None), 8);
        // A large PC keeps what it had without the cap.
        assert_eq!(default_workers_for(32, Some(63)), 16);
        assert_eq!(default_workers_for(32, Some(127)), 24);
        assert_eq!(default_workers_for(64, Some(255)), 24);
        // Never fewer than 2, and memory never raises the count.
        assert_eq!(default_workers_for(1, Some(7)), 2);
        assert_eq!(default_workers_for(4, Some(127)), 3);
    }

    fn pending(stage: &'static str, name: &str) -> Arc<Pending> {
        let shader = Arc::new(Shader {
            stage,
            hash: name.to_owned(),
            container: Default::default(),
            translated: OnceLock::new(),
            quad: OnceLock::new(),
        });
        Arc::new(Pending::new(vec![shader], None))
    }

    /// A draw whose program stores memory is lasting: any one of the three
    /// store classes or a replacement's unknown stores answers so, and a
    /// translation that answers no to all four does not; a program not
    /// translated yet leaves the old answer (not lasting because of stores).
    #[test]
    fn a_draw_that_stores_memory_is_lasting() {
        for replaced in [false, true] {
            for stores in [false, true] {
                for by_address in [false, true] {
                    for images in [false, true] {
                        assert_eq!(
                            super::super::stores_memory_flags(replaced, stores, by_address, images),
                            replaced || stores || by_address || images,
                            "replaced={replaced} stores={stores} by_address={by_address} images={images}"
                        );
                    }
                }
            }
        }
        // No translation yet: `stores_memory` is false and `lasting` keeps the
        // old answer for a plain graphics pipeline.
        let p = pending("pixel", "0123456789abcdef");
        assert!(!p.lasting(), "an untranslated graphics pipeline is not lasting for want of stores");
    }

    fn drained(queue: &mut Queue) -> Vec<String> {
        std::iter::from_fn(|| queue.pop(0)).map(|p| p.shaders[0].hash.clone()).collect()
    }

    #[test]
    fn queue_makes_asked_first_then_compute_then_graphics() {
        let mut queue = Queue::new();
        let [v1, c1, v2, c2] =
            [pending("vertex", "v1"), pending("compute", "c1"), pending("vertex", "v2"), pending("compute", "c2")];
        for p in [&v1, &c1, &v2, &c2] {
            assert_eq!(queue.push(p, QUEUED), Some(true));
        }
        // Queued again changes nothing; asked for, it goes ahead of all.
        assert_eq!(queue.push(&v1, QUEUED), None);
        assert_eq!(queue.push(&v2, REQUESTED), Some(false));
        assert_eq!(drained(&mut queue), ["v2", "c1", "c2", "v1"]);
        assert_eq!(v1.queue_state.load(Ordering::Relaxed), MAKING);
    }

    #[test]
    fn queue_passes_over_one_a_title_thread_claimed() {
        let mut queue = Queue::new();
        let [a, b] = [pending("compute", "a"), pending("compute", "b")];
        queue.push(&a, QUEUED);
        queue.push(&b, QUEUED);
        a.queue_state.store(MAKING, Ordering::Relaxed);
        assert_eq!(drained(&mut queue), ["b"]);
    }

    #[test]
    fn hold_priority_switch_parses() {
        assert!(parse_raise_in_hold(Some("normal")));
        assert!(parse_raise_in_hold(Some(" 1 ")));
        assert!(!parse_raise_in_hold(Some("Below")));
        assert!(!parse_raise_in_hold(Some(" 0 ")));
        // The default is below normal on every host: `normal` is opt-in only.
        // Literals, not `RAISE_IN_HOLD_DEFAULT`, so flipping the default fails.
        assert!(!parse_raise_in_hold(None));
        assert!(!parse_raise_in_hold(Some("")));
        assert!(!parse_raise_in_hold(Some("other")));
        assert!(!raised_now(true, parse_raise_in_hold(None)));
    }

    #[test]
    fn the_hold_has_a_worker_for_each_processor_within_the_memory_and_the_extra_leave_after() {
        assert_eq!(hold_workers_for(12, Some(31)), 12);
        assert_eq!(hold_workers_for(12, Some(15)), 4);
        assert_eq!(hold_workers_for(12, Some(23)), 6);
        assert_eq!(hold_workers_for(16, Some(31)), 12);
        assert_eq!(hold_workers_for(32, Some(63)), 16);
        assert_eq!(hold_workers_for(64, Some(255)), 24);
        assert_eq!(hold_workers_for(1, None), 2);
        for (logical, ram) in [(1, None), (4, Some(7)), (12, Some(31)), (32, Some(127)), (128, Some(15))] {
            assert!(hold_workers_for(logical, ram) >= default_workers_for(logical, ram), "{logical} {ram:?}");
        }
        // Workers 0..9 stay; 9..12 leave once the hold is over, not before.
        assert!(!leaves(8, 9, false));
        assert!(!leaves(9, 9, true));
        assert!(leaves(9, 9, false));
        assert!(leaves(11, 9, false));
    }

    #[test]
    fn preload_succeeds_when_the_queue_drains_and_fails_if_it_times_out_with_writes_pending() {
        let s = Duration::from_secs;
        assert_eq!(preload_exit_code(5, s(0), s(120)), None);
        assert_eq!(preload_exit_code(5, s(119), s(120)), None);
        assert_eq!(preload_exit_code(5, s(120), s(120)), Some(1));
        // Not in its first second: the last blobs may not be queued yet.
        assert_eq!(preload_exit_code(0, Duration::from_millis(500), s(120)), None);
        assert_eq!(preload_exit_code(0, s(1), s(120)), Some(0));
        assert_eq!(preload_exit_code(0, s(0), s(0)), Some(0));
        assert_eq!(preload_exit_code(5, s(0), s(0)), Some(1));
    }

    #[test]
    fn a_wait_is_said_only_when_long_and_in_play() {
        assert!(long_in_play(LONG_WAIT, false));
        assert!(long_in_play(Duration::from_secs(5), false));
        assert!(!long_in_play(LONG_WAIT - Duration::from_millis(1), false));
        assert!(!long_in_play(Duration::from_secs(5), true));
    }

    #[test]
    fn workers_are_raised_only_while_the_title_is_held_and_only_if_asked() {
        assert!(raised_now(true, true));
        assert!(!raised_now(false, true));
        assert!(!raised_now(true, false));
        assert!(!raised_now(false, false));
    }

    #[test]
    fn drawn_pipeline_residency_defaults_on_with_opt_out_and_commit_guard() {
        assert!(parse_keep_drawn_pipelines(None));
        assert!(parse_keep_drawn_pipelines(Some("")));
        assert!(parse_keep_drawn_pipelines(Some("1")));
        assert!(parse_keep_drawn_pipelines(Some("on")));
        assert!(!parse_keep_drawn_pipelines(Some("0")));
        assert!(!parse_keep_drawn_pipelines(Some("off")));
        assert!(!parse_keep_drawn_pipelines(Some("FALSE")));
        assert!(!parse_keep_drawn_pipelines(Some(" no ")));

        assert!(drawn_commit_headroom_low(DRAWN_LOW_COMMIT_HEADROOM_BYTES - 1));
        assert!(!drawn_commit_headroom_low(DRAWN_LOW_COMMIT_HEADROOM_BYTES));
        assert!(!drawn_commit_headroom_low(16 << 30));
    }

    #[test]
    fn quad_mask_variants_skip_wait_budget_while_normal_pipelines_spend_it() {
        let b = Some(Duration::from_millis(8));
        // With LARP_QUAD_VARIANT_WAIT=1, an unset budget keeps the unbounded wait.
        for lasting in [false, true] {
            for is_quad in [false, true] {
                assert_eq!(wait_of(lasting, is_quad, None, true), Ask::Full);
            }
        }
        // Lasting pipelines keep the unbounded wait.
        assert_eq!(wait_of(true, false, b, true), Ask::Full);
        assert_eq!(wait_of(true, true, b, true), Ask::Full);
        // Non-lasting quad_mask variants skip spending wait budget (base fallback).
        assert_eq!(wait_of(false, true, b, true), Ask::Skip);
        // Normal non-lasting pipelines spend the budget on every ask.
        assert_eq!(
            wait_of(false, false, b, true),
            Ask::Budget(Duration::from_millis(8))
        );
    }

    #[test]
    fn quad_mask_variants_stay_resident_only_while_commit_headroom_holds() {
        assert!(keeps_quad_variant(true, false));
        // Low Windows commit headroom pauses their retention, as the drawn pipelines'.
        assert!(!keeps_quad_variant(true, true));
        assert!(!keeps_quad_variant(false, false));
        assert!(!keeps_quad_variant(false, true));
    }

    #[test]
    fn quad_mask_variants_are_not_waited_for_by_default() {
        let b = Some(Duration::from_millis(8));
        for budget in [None, b] {
            assert_eq!(wait_of(false, true, budget, false), Ask::Skip);
            // A lasting variant (a bake target) keeps the unbounded wait.
            assert_eq!(wait_of(true, true, budget, false), Ask::Full);
        }
        // Other pipelines are unchanged by it.
        assert_eq!(wait_of(false, false, None, false), Ask::Full);
        assert_eq!(wait_of(true, false, None, false), Ask::Full);
        assert_eq!(
            wait_of(false, false, b, false),
            Ask::Budget(Duration::from_millis(8))
        );
    }

    #[test]
    fn blocked_time_counts_the_whole_wait_past_the_frame_budget() {
        // A title thread making a pipeline itself does not stop at `left`:
        // the counter keeps the compile past the budget, which the clamped
        // value used for the give-back would drop.
        static SPENT: Mutex<(u64, Duration)> = Mutex::new((u64::MAX, Duration::ZERO));
        let before = BLOCKED_US.load(Ordering::Relaxed);
        let _ = run_with_frame_budget(&SPENT, Duration::from_millis(2), 42, |left| {
            assert!(left <= Duration::from_millis(2));
            std::thread::sleep(Duration::from_millis(20));
        });
        let added = BLOCKED_US.load(Ordering::Relaxed).saturating_sub(before);
        assert!(added >= 10_000, "only {added} us of a >=20 ms wait counted");
    }

    #[test]
    fn boost_targets_only_a_worker_making_a_pipeline_not_yet_made() {
        // No worker (queued, or a title thread makes it).
        assert_eq!(boost_target(0, false), None);
        assert_eq!(boost_target(1, false), Some(0));
        assert_eq!(boost_target(BOOSTABLE as u32, false), Some(BOOSTABLE - 1));
        // Made already: nothing to wait for.
        assert_eq!(boost_target(3, true), None);
        // Past the handles kept: left at its own priority.
        assert_eq!(boost_target(BOOSTABLE as u32 + 1, false), None);
        assert_eq!(boost_target(u32::MAX, false), None);
    }

    /// One worker's lock and mark ([`PRIORITY_LOCKS`], [`BOOSTED`]).
    fn priority_slot() -> (Mutex<()>, AtomicU8) {
        (Mutex::new(()), AtomicU8::new(BOOST_NONE))
    }

    /// Runs `f` on another thread while `lock` is held here: what it
    /// returned, or `None` if it waited for the lock (5 s).
    fn without_lock<T: Send>(lock: &Mutex<()>, f: impl FnOnce() -> T + Send) -> Option<T> {
        let held = lock.lock().unwrap();
        std::thread::scope(|s| {
            let (sent, got) = std::sync::mpsc::channel();
            s.spawn(move || {
                let _ = sent.send(f());
            });
            let got = got.recv_timeout(Duration::from_secs(5)).ok();
            drop(held);
            got
        })
    }

    #[test]
    fn boost_is_raised_once_and_only_the_worker_sets_itself_back() {
        let (lock, mark) = priority_slot();
        // Not raised, and at the priority it knows: the worker keeps it,
        // without taking its lock.
        assert_eq!(without_lock(&lock, || after_made(&lock, &mark, Some(false))), Some(Some(false)));
        let kept = without_lock(&lock, || set_own_priority(&lock, &mark, Some(false), false, |_| panic!("kept")));
        assert_eq!(kept, Some(Some(false)));
        // The first waiter raises it; later ones find it marked, and leave
        // it without taking the lock.
        let mut raises = 0;
        assert!(raise_marked(&lock, &mark, || true, || {
            raises += 1;
            true
        }));
        assert_eq!(raises, 1);
        let later = without_lock(&lock, || raise_marked(&lock, &mark, || true, || panic!("raised already")));
        assert_eq!(later, Some(false));
        // Raised: the worker does not set itself back over it...
        assert_eq!(set_own_priority(&lock, &mark, None, false, |_| panic!("raised by a waiter")), None);
        // ...until done with the pipeline: forgotten, so set again before
        // the next, and only once.
        assert_eq!(after_made(&lock, &mark, Some(false)), None);
        assert_eq!(mark.load(Ordering::SeqCst), BOOST_NONE);
        assert_eq!(after_made(&lock, &mark, Some(false)), Some(false));
        let mut set = Vec::new();
        assert_eq!(set_own_priority(&lock, &mark, None, false, |normal| set.push(normal)), Some(false));
        assert_eq!(set, [false]);
        // A raise that fails (the thread is gone) leaves it unmarked.
        assert!(!raise_marked(&lock, &mark, || true, || false));
        assert_eq!(mark.load(Ordering::SeqCst), BOOST_NONE);
    }

    /// Each place the worker's finishing can fall around a waiter's raise:
    /// the raise is made at most once (`raise` is `FnOnce`), never retried,
    /// and never left on a worker that no longer knows it is raised.
    #[test]
    fn a_raise_never_retries_or_outlasts_the_pipeline_it_was_for() {
        let id = worker_id(0);
        let still = |maker: &AtomicU32| boost_target(maker.load(Ordering::SeqCst), false) == Some(0);

        // Finished before the waiter took the lock: no raise, no mark.
        let (lock, mark) = priority_slot();
        let maker = AtomicU32::new(id);
        drop(Making::new(&maker, id));
        assert!(!raise_marked(&lock, &mark, || still(&maker), || panic!("no raise for a pipeline given up")));
        assert_eq!(mark.load(Ordering::SeqCst), BOOST_NONE);

        // Finished between the waiter's mark and its look: the worker sees
        // the mark and waits for the lock; the look sees the pipeline given
        // up, so no raise, and the mark is taken back before the worker
        // gets the lock. The worker keeps the priority it knows.
        let (lock, mark) = priority_slot();
        let maker = AtomicU32::new(id);
        let (did, after) = std::thread::scope(|s| {
            let mut worker = None;
            let did = raise_marked(
                &lock,
                &mark,
                || {
                    assert_eq!(mark.load(Ordering::SeqCst), BOOST_CHECKING, "checking before the look");
                    assert!(lock.try_lock().is_err(), "looked at under the lock");
                    drop(Making::new(&maker, id));
                    worker = Some(s.spawn(|| after_made(&lock, &mark, Some(false))));
                    still(&maker)
                },
                || panic!("no raise for a pipeline given up"),
            );
            (did, worker.unwrap().join().unwrap())
        });
        assert_eq!((did, after), (false, Some(false)));
        assert_eq!(mark.load(Ordering::SeqCst), BOOST_NONE);

        // Finished during the raise: the worker waits for the lock, then
        // clears the mark and forgets its priority, so it sets itself back
        // before its next pipeline. Raised once.
        let (lock, mark) = priority_slot();
        let maker = AtomicU32::new(id);
        let mut raises = 0;
        let (did, after) = std::thread::scope(|s| {
            let mut worker = None;
            let did = raise_marked(&lock, &mark, || still(&maker), || {
                raises += 1;
                drop(Making::new(&maker, id));
                worker = Some(s.spawn(|| after_made(&lock, &mark, Some(false))));
                true
            });
            (did, worker.unwrap().join().unwrap())
        });
        assert_eq!((did, after, raises), (true, None, 1));
        assert_eq!(mark.load(Ordering::SeqCst), BOOST_NONE);

        // The worker setting itself below normal for a pipeline while a
        // waiter raises it for that pipeline: whichever takes the lock
        // first, it ends raised and marked.
        for worker_first in [true, false] {
            let (lock, mark) = priority_slot();
            let normal = AtomicBool::new(true);
            let set = |n: bool| normal.store(n, Ordering::SeqCst);
            let raise = || {
                normal.store(true, Ordering::SeqCst);
                true
            };
            let raised = if worker_first {
                let raised = set_own_priority(&lock, &mark, None, false, set);
                assert!(raise_marked(&lock, &mark, || true, raise));
                raised
            } else {
                assert!(raise_marked(&lock, &mark, || true, raise));
                set_own_priority(&lock, &mark, None, false, set)
            };
            assert!(
                normal.load(Ordering::SeqCst) && mark.load(Ordering::SeqCst) == BOOST_RAISED,
                "worker_first={worker_first}"
            );
            // Set back after that pipeline.
            assert_eq!(after_made(&lock, &mark, raised), None);
            assert_eq!(set_own_priority(&lock, &mark, None, false, set), Some(false));
            assert!(!normal.load(Ordering::SeqCst));
        }
    }

    /// A stale waiter provisionally checking a finished pipeline must not make
    /// a concurrent live waiter (or `boost_on_pop`) skip raising the worker for
    /// its new pipeline on the lock-free fast path.
    #[test]
    fn a_stale_waiter_checking_does_not_skip_a_live_waiter() {
        let (lock, mark) = priority_slot();
        let raises = AtomicU64::new(0);
        let (in_check_tx, in_check_rx) = std::sync::mpsc::channel();
        let (live_entered_tx, live_entered_rx) = std::sync::mpsc::channel();
        let (live_done_tx, live_done_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let (stale_did, live_did) = std::thread::scope(|s| {
            let (lock, mark, raises) = (&lock, &mark, &raises);
            let stale = s.spawn(move || {
                raise_marked(
                    lock,
                    mark,
                    || {
                        in_check_tx.send(()).unwrap();
                        let _ = release_rx.recv_timeout(Duration::from_secs(5));
                        false
                    },
                    || panic!("stale waiter must not raise"),
                )
            });
            in_check_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(mark.load(Ordering::SeqCst), BOOST_CHECKING);
            let live = s.spawn(move || {
                live_entered_tx.send(()).unwrap();
                let did = raise_marked(
                    lock,
                    mark,
                    || true,
                    || {
                        raises.fetch_add(1, Ordering::SeqCst);
                        true
                    },
                );
                let _ = live_done_tx.send(did);
                did
            });
            live_entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            // While `stale` holds `lock` with `mark == BOOST_CHECKING`, `live` must wait on
            // `lock` rather than returning `false` on the lock-free fast path.
            assert_eq!(
                live_done_rx.recv_timeout(Duration::from_millis(30)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout),
                "live waiter returned early while stale waiter held BOOST_CHECKING"
            );
            release_tx.send(()).unwrap();
            let live_did = live_done_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(live.join().unwrap(), live_did);
            (stale.join().unwrap(), live_did)
        });
        assert!(!stale_did);
        assert!(live_did, "live waiter must raise once stale waiter rolls back");
        assert_eq!(raises.load(Ordering::SeqCst), 1);
    }

    /// A worker making pipelines one after another against a waiter that
    /// raises it all the time: while it makes one, it is marked or at the
    /// priority it knows (a raise it does not know of would be kept for
    /// good); and once nothing raises it, it is back below normal.
    #[test]
    fn raises_and_set_backs_on_one_worker_never_leave_it_raised() {
        let (lock, mark) = priority_slot();
        let maker = AtomicU32::new(0);
        let normal = AtomicBool::new(false);
        let stop = AtomicBool::new(false);
        let raises = AtomicU64::new(0);
        let started = std::sync::Barrier::new(2);
        let id = worker_id(0);
        let raised = std::thread::scope(|s| {
            let waiter = s.spawn(|| {
                started.wait();
                while !stop.load(Ordering::SeqCst) {
                    let target = || boost_target(maker.load(Ordering::SeqCst), false);
                    if target() == Some(0)
                        && raise_marked(&lock, &mark, || target() == Some(0), || {
                            normal.store(true, Ordering::SeqCst);
                            true
                        })
                    {
                        raises.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
            started.wait();
            let mut raised = None;
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut iter = 0u32;
            while iter < 20_000 || (raises.load(Ordering::Relaxed) == 0 && Instant::now() < deadline) {
                maker.store(id, Ordering::Release);
                raised = set_own_priority(&lock, &mark, raised, false, |n| normal.store(n, Ordering::SeqCst));
                {
                    let _making = Making::new(&maker, id);
                    if iter >= 20_000 && raises.load(Ordering::Relaxed) == 0 {
                        std::thread::yield_now();
                    }
                    let _held = lock.lock().unwrap();
                    assert!(
                        mark.load(Ordering::SeqCst) == BOOST_RAISED || raised == Some(normal.load(Ordering::SeqCst)),
                        "raised without the worker knowing it"
                    );
                }
                raised = after_made(&lock, &mark, raised);
                iter += 1;
            }
            stop.store(true, Ordering::SeqCst);
            waiter.join().unwrap();
            assert!(raises.load(Ordering::Relaxed) > 0, "the waiter raised it at least once");
            raised
        });
        assert_eq!(mark.load(Ordering::SeqCst), BOOST_NONE, "no mark outlasts the last pipeline");
        set_own_priority(&lock, &mark, raised, false, |n| normal.store(n, Ordering::SeqCst));
        assert!(!normal.load(Ordering::SeqCst), "back below normal");
    }

    /// A waiter that looked at the maker of the pipeline it waits for, but
    /// takes the worker's lock only after that worker finished it or gave
    /// it up to another: it leaves the worker as it is.
    #[test]
    fn a_waiter_leaves_a_worker_that_finished_or_gave_up_its_pipeline() {
        let locks = [const { Mutex::new(()) }; 4];
        let marks = [const { AtomicU8::new(BOOST_NONE) }; 4];
        for switched in [false, true] {
            let p = pending("pixel", "awaited");
            p.maker.store(worker_id(2), Ordering::Release);
            let raised = Mutex::new(Vec::new());
            let did = std::thread::scope(|s| {
                let held = locks[2].lock().unwrap();
                let waiter = s.spawn(|| {
                    boost_maker_in(&p, &locks, &marks, |i| {
                        raised.lock().unwrap().push(i);
                        true
                    })
                });
                // Time for the waiter to look and wait for the lock; one that
                // looks later finds the same and leaves worker 2 as well.
                std::thread::sleep(Duration::from_millis(20));
                if switched {
                    // Released unasked, asked for and taken by worker 3
                    // before worker 2's guard drops.
                    let _making = Making::new(&p.maker, worker_id(2));
                    p.maker.store(worker_id(3), Ordering::Release);
                } else {
                    let _ = p.made.set(None);
                    drop(Making::new(&p.maker, worker_id(2)));
                }
                drop(held);
                waiter.join().unwrap()
            });
            let raised = raised.into_inner().unwrap();
            assert_eq!(marks[2].load(Ordering::SeqCst), BOOST_NONE, "switched={switched}: worker 2 not raised");
            // A waiter that looked after the switch raises worker 3, which makes `p` now.
            assert!(raised.iter().all(|&i| switched && i == 3), "switched={switched}: {raised:?}");
            assert_eq!(did, !raised.is_empty());
            assert_eq!(p.maker.load(Ordering::Acquire), if switched { worker_id(3) } else { 0 });
            marks.iter().for_each(|m| m.store(BOOST_NONE, Ordering::SeqCst));
        }
        // Made before the first look: nothing to raise.
        let p = pending("pixel", "made");
        p.maker.store(worker_id(1), Ordering::Release);
        let _ = p.made.set(None);
        assert!(!boost_maker_in(&p, &locks, &marks, |_| panic!("made already")));
        // Past the slots: never raised.
        let past = pending("pixel", "past the slots");
        past.maker.store(worker_id(9), Ordering::Release);
        assert!(!boost_maker_in(&past, &locks, &marks, |_| panic!("no slot, no raise")));
    }

    /// A pipeline a draw asked for while it was still queued: a thread that
    /// waited for it from then (`wait_budgeted`, [`until_made`]) found no
    /// maker to raise, and might not wake again before it is made. The
    /// worker that takes it raises itself, once; the waiter then leaves it.
    #[test]
    fn a_worker_raises_itself_for_a_pipeline_asked_for_before_it_took_it() {
        let locks = [const { Mutex::new(()) }; 4];
        let boosted = [const { AtomicU8::new(BOOST_NONE) }; 4];
        let mut queue = Queue::new();
        let [asked, unasked] = [pending("pixel", "asked"), pending("vertex", "unasked")];
        // As `ready` does: the ask is marked, then the pipeline queued.
        asked.asked.store(7, Ordering::Relaxed);
        assert_eq!(queue.push(&unasked, QUEUED), Some(true));
        assert_eq!(queue.push(&asked, REQUESTED), Some(true));
        // A waiter now finds no maker.
        assert_eq!(boost_target(asked.maker.load(Ordering::Acquire), false), None);

        let first = queue.pop(2).unwrap();
        assert!(Arc::ptr_eq(&first, &asked));
        let mut raises = 0;
        assert!(
            boost_on_pop(&locks[2], &boosted[2], &first, || {
                raises += 1;
                true
            }),
            "raised at the pop"
        );
        assert_eq!(raises, 1);
        assert_eq!(boosted[2].load(Ordering::SeqCst), BOOST_RAISED);
        // The waiter's next look finds it raised already, and leaves it.
        assert_eq!(boost_target(first.maker.load(Ordering::Acquire), false), Some(2));
        assert!(!boost_maker_in(&first, &locks, &boosted, |_| panic!("raised already")));
        // Set back after it, as after a waiter's raise.
        assert_eq!(after_made(&locks[2], &boosted[2], Some(false)), None);
        assert_eq!(boosted[2].load(Ordering::SeqCst), BOOST_NONE);

        // One nothing asked for keeps the worker where it is.
        let second = queue.pop(1).unwrap();
        assert!(Arc::ptr_eq(&second, &unasked));
        assert!(!boost_on_pop(&locks[1], &boosted[1], &second, || panic!("not asked for")));
        assert_eq!(boosted[1].load(Ordering::SeqCst), BOOST_NONE);
    }

    /// The warm manifest passes a pipeline over for its blob (`warming`
    /// decided while nothing had asked for it); a draw that asks before it is
    /// released makes the release refuse, and the pipeline is made, not left
    /// unmade for the draw waiting for it.
    #[test]
    fn a_pipeline_the_manifest_passes_over_is_made_if_a_draw_asks_meanwhile() {
        let p = pending("pixel", "warm");
        let warming = p.needs_blob_only(false);
        assert!(warming);
        let skip = super::super::manifest::warm_decision(super::super::manifest::Mode::On, warming, true, true)
            == super::super::manifest::Warm::Skip;
        assert!(skip);
        // A draw asks after the decision ([`ready`]).
        p.asked.store(3, Ordering::Relaxed);
        let made = warm_or_make(
            skip,
            || panic!("passed over undescribed"),
            || p.release_if_unasked(false),
            || Some("host pipeline"),
        );
        assert_eq!(made, Some(Some("host pipeline")));
        assert!(!p.warmed.load(Ordering::Relaxed), "not released");

        // Nothing asked: released, nothing made.
        let q = pending("pixel", "warm unasked");
        let made = warm_or_make(true, || panic!("undescribed"), || q.release_if_unasked(false), || -> Option<&str> {
            panic!("not made")
        });
        assert_eq!(made, None);
        assert!(q.warmed.load(Ordering::Relaxed));
        assert_eq!(q.queue_state.load(Ordering::Relaxed), NOT_QUEUED);

        // Passed over for its blob on disk without the manifest: the same.
        let r = pending("pixel", "on disk");
        let made = warm_or_make(
            false,
            || {
                r.asked.store(4, Ordering::Relaxed);
                (None, true)
            },
            || r.release_if_unasked(false),
            || Some("host pipeline"),
        );
        assert_eq!(made, Some(Some("host pipeline")));
        // Made or refused without being passed over: as described.
        assert_eq!(warm_or_make(false, || (Some(1), false), || panic!("no release"), || panic!("no remake")), Some(Some(1)));
        assert_eq!(warm_or_make(false, || (None::<u8>, false), || panic!("no release"), || panic!("no remake")), Some(None));
    }

    /// A pipeline passed over counts as passed over (and as skipped by the
    /// manifest, if it was) only once released: refused because a draw asked
    /// meanwhile, it is made after all and counted by neither.
    #[test]
    fn a_pipeline_passed_over_is_counted_only_once_released() {
        for (skip, released, expected) in [
            (true, true, (true, true)),
            (false, true, (true, false)),
            (true, false, (false, false)),
            (false, false, (false, false)),
        ] {
            assert_eq!(passed_over_counted(skip, released), expected, "skip={skip} released={released}");
        }
        // Refused, then made: `warm_or_make` returns what it made, so
        // `Pending::make` never reaches the count.
        let p = pending("pixel", "refused then made");
        p.asked.store(1, Ordering::Relaxed);
        assert_eq!(warm_or_make(true, || panic!("undescribed"), || p.release_if_unasked(false), || Some(1)), Some(Some(1)));
    }

    /// One kept resident (the world's load, `LARP_KEEP_WORLD_LOAD`, or any
    /// other reason) is not made only for its blob, so the manifest never
    /// passes it over unless the commit guard clears retention.
    #[test]
    fn a_kept_pipeline_is_never_passed_over_by_the_manifest() {
        use super::super::manifest::{Mode, Warm, warm_decision};
        let p = pending("pixel", "world load");
        p.world.store(true, Ordering::Relaxed);
        let kept = kept_under_commit_guard(p.world.load(Ordering::Relaxed), false);
        assert!(!p.needs_blob_only(kept));
        for mode in [Mode::Off, Mode::On, Mode::Verify] {
            assert_eq!(warm_decision(mode, p.needs_blob_only(kept), true, true), Warm::Normal, "{mode:?}");
        }
        let under_pressure = kept_under_commit_guard(p.world.load(Ordering::Relaxed), true);
        assert!(p.needs_blob_only(under_pressure));
        assert_eq!(warm_decision(Mode::On, p.needs_blob_only(under_pressure), true, true), Warm::Skip);
    }

    #[test]
    fn a_popped_pipeline_names_its_worker_until_it_is_done() {
        let mut queue = Queue::new();
        let [v, c] = [pending("vertex", "v"), pending("compute", "c")];
        for p in [&v, &c] {
            assert_eq!(queue.push(p, QUEUED), Some(true));
        }
        assert_eq!(v.maker.load(Ordering::Acquire), 0);
        let first = queue.pop(3).unwrap();
        assert!(Arc::ptr_eq(&first, &c));
        assert_eq!(c.maker.load(Ordering::Acquire), 4);
        assert_eq!(boost_target(c.maker.load(Ordering::Acquire), false), Some(3));
        {
            let _making = Making::new(&c.maker, worker_id(3));
        }
        assert_eq!(c.maker.load(Ordering::Acquire), 0);
        // Cleared on a panic out of `make` too.
        let second = queue.pop(0).unwrap();
        assert_eq!(second.maker.load(Ordering::Acquire), worker_id(0));
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _making = Making::new(&second.maker, worker_id(0));
            panic!("make failed");
        }));
        assert!(unwound.is_err());
        assert_eq!(v.maker.load(Ordering::Acquire), 0);
    }

    /// A worker that released its pipeline unasked ([`Pending::release_if_unasked`])
    /// can see it asked for, queued and taken by another worker before its
    /// own guard drops: the guard leaves the new worker's id, so a thread
    /// waiting for the pipeline raises the worker that makes it.
    #[test]
    fn a_departing_worker_clears_only_its_own_maker() {
        let mut queue = Queue::new();
        let p = pending("pixel", "released and taken again");
        assert_eq!(queue.push(&p, QUEUED), Some(true));
        let taken = queue.pop(2).unwrap();
        {
            let _making = Making::new(&taken.maker, worker_id(2));
            assert!(taken.release_if_unasked(false));
            taken.asked.store(5, Ordering::Relaxed);
            assert_eq!(queue.push(&taken, REQUESTED), Some(true));
            let again = queue.pop(5).unwrap();
            assert!(Arc::ptr_eq(&again, &taken));
        }
        assert_eq!(taken.maker.load(Ordering::Acquire), worker_id(5), "the successor's id is kept");
        assert_eq!(boost_target(taken.maker.load(Ordering::Acquire), false), Some(5));
        // The successor's own guard clears it.
        drop(Making::new(&taken.maker, worker_id(5)));
        assert_eq!(taken.maker.load(Ordering::Acquire), 0);
    }

    #[test]
    fn a_lane_says_how_many_it_holds_and_how_long_it_has_been_filled() {
        // The three lanes the line names ([`Lanes`]) and the age it gives each: a lane counts
        // what it holds, names the key at its front, and says how long it has been filled — so
        // its front has waited at most that long. A lane that drains forgets its time; one
        // that keeps something keeps its time.
        let before = Instant::now();
        let mut queue = Queue::new();
        let [v, c, r] = [
            pending("vertex", "v"),
            pending("compute", "c"),
            pending("pixel", "r"),
        ];
        // Queued: the graphics ones in `queued`, the compute one in `compute_queued`; and one a
        // draw has asked for, ahead of the queued.
        let v2 = pending("vertex", "v2");
        assert_eq!(queue.push(&v, QUEUED), Some(true));
        assert_eq!(queue.push(&v2, QUEUED), Some(true));
        assert_eq!(queue.push(&c, QUEUED), Some(true));
        assert_eq!(queue.push(&r, REQUESTED), Some(true));
        let lanes = queue.lanes(before);
        assert_eq!(lanes.waiting, [1, 1, 2]);
        assert_eq!(lanes.front[0].as_deref(), Some(r.key()));
        assert_eq!(lanes.front[1].as_deref(), Some(c.key()));
        // The first queued, not the last: the front is what has waited longest.
        assert_eq!(lanes.front[2].as_deref(), Some(v.key()));
        assert_ne!(v.key(), v2.key());
        let later = before + Duration::from_secs(90);
        for (i, age) in queue.lanes(later).filled_for.into_iter().enumerate() {
            let age = age.unwrap_or_else(|| panic!("lane {i} was filled"));
            assert!(
                age > Duration::from_secs(89) && age <= later - before,
                "lane {i}: {age:?}"
            );
        }
        // Two lanes drain: their time is forgotten, and the one that keeps something keeps its.
        assert!(queue.pop(0).is_some());
        assert!(queue.pop(0).is_some());
        let lanes = queue.lanes(before + Duration::from_secs(120));
        assert_eq!(lanes.waiting, [0, 0, 2]);
        assert_eq!(lanes.front[0], None);
        assert_eq!(lanes.front[1], None);
        assert_eq!(lanes.front[2].as_deref(), Some(v.key()));
        assert_eq!(lanes.filled_for[0], None);
        assert_eq!(lanes.filled_for[1], None);
        assert!(lanes.filled_for[2].is_some_and(|age| age > Duration::from_secs(119)));
    }

    #[test]
    fn keep_compute_switch_parsing_defaults_to_all_and_accepts_dispatched() {
        use std::ffi::OsStr;
        let parse = |v: Option<&str>| parse_keep_compute(v.map(OsStr::new));

        for all in [None, Some(""), Some("  "), Some("all"), Some(" ALL "), Some("0"), Some("1"), Some("bogus")] {
            assert_eq!(parse(all), KeepCompute::All, "{all:?} must keep all compute pipelines");
        }
        for dispatched in ["dispatched", "DISPATCHED", " dispatched ", "Dispatched\r"] {
            assert_eq!(
                parse(Some(dispatched)),
                KeepCompute::Dispatched,
                "{dispatched:?} must enable selective compute retention"
            );
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            let non_utf16 = std::ffi::OsString::from_wide(&[0x64, 0xD800]);
            assert_eq!(parse_keep_compute(Some(&non_utf16)), KeepCompute::All);
        }
    }

    #[test]
    fn keep_compute_falls_back_to_all_when_history_empty_or_full_wait_disabled() {
        let empty = HashSet::new();
        let populated = HashSet::from(["aa11".to_owned()]);
        let (held, play) = (true, false);

        // Default `All` always keeps every compute pipeline.
        assert!(keep_compute_for(KeepCompute::All, true, &populated, false, held, "aa11"));
        assert!(keep_compute_for(KeepCompute::All, true, &populated, false, held, "unseen"));
        assert!(keep_compute_for(KeepCompute::All, false, &populated, false, held, "unseen"));

        // `Dispatched` falls back to keeping all when history is empty (missing/empty/corrupt).
        assert!(keep_compute_for(KeepCompute::Dispatched, true, &empty, false, held, "unseen"));

        // `Dispatched` falls back to keeping all when full wait (`waits_for_all`) is disabled.
        assert!(keep_compute_for(KeepCompute::Dispatched, false, &populated, false, held, "aa11"));
        assert!(keep_compute_for(KeepCompute::Dispatched, false, &populated, false, held, "unseen"));

        // `Dispatched` with full wait and populated history retains only previously dispatched keys.
        assert!(keep_compute_for(KeepCompute::Dispatched, true, &populated, false, held, "aa11"));
        assert!(!keep_compute_for(KeepCompute::Dispatched, true, &populated, false, held, "unseen"));
        // ... unless a dispatch has asked for the key in this run, or the title is in play.
        assert!(keep_compute_for(KeepCompute::Dispatched, true, &populated, true, held, "unseen"));
        assert!(keep_compute_for(KeepCompute::Dispatched, true, &populated, false, play, "unseen"));
    }

    /// A compute dispatch key used again is not released between uses.
    ///
    /// Under `LARP_KEEP_COMPUTE=dispatched` an unseen compute pipeline was
    /// warmed for its blob, released, and then made a second time from its
    /// blob on the title thread at its first dispatch (`Ask::Full` →
    /// `wait_for` → `make_here`, unbudgeted). A key a dispatch has asked for
    /// in this run, and any compute pipeline the title makes once the hold is
    /// over, is kept from its making on; a one-shot pipeline the history does
    /// not name is still warmed and released while the title is held.
    #[test]
    fn keep_compute_dispatched_keeps_a_key_used_again_and_releases_a_one_shot() {
        use super::super::manifest::{Mode, Warm, warm_decision};

        let history = HashSet::from(["aa11".to_owned()]);
        let (held, play) = (true, false);

        // A key a dispatch has asked for in this run: kept from the making on,
        // even while the title is still held, never blob-only, never released.
        let again = pending("compute", "compute-used-twice");
        let keep_again = keep_compute_for(KeepCompute::Dispatched, true, &history, true, held, again.key());
        assert!(keep_again, "a key a dispatch has used in this run is not released between uses");
        assert!(!again.needs_blob_only(keep_again));
        assert_eq!(warm_decision(Mode::On, again.needs_blob_only(keep_again), true, true), Warm::Normal);
        again.queue_state.store(MAKING, Ordering::Relaxed);
        assert!(!again.release_if_unasked(keep_again), "a key dispatched this run stays resident");
        assert!(!again.warmed.load(Ordering::Relaxed));
        assert!(!queue_skips_warmed(
            again.warmed.load(Ordering::Relaxed),
            again.world.load(Ordering::Relaxed),
            true,
        ));

        // A compute pipeline the title makes once the hold is over: kept,
        // whatever the history says, so its dispatch does not remake it.
        let scene = pending("compute", "compute-new-in-play");
        let keep_scene = keep_compute_for(KeepCompute::Dispatched, true, &history, false, play, scene.key());
        assert!(keep_scene, "a compute pipeline made in play is kept, not warmed and released for a remake");
        assert!(!scene.needs_blob_only(keep_scene));
        scene.queue_state.store(MAKING, Ordering::Relaxed);
        assert!(!scene.release_if_unasked(keep_scene));

        // A one-shot pipeline: while the title is held, not in the history and
        // not dispatched this run, warmed for its blob and released.
        let one_shot = pending("compute", "compute-one-shot");
        let keep_one_shot = keep_compute_for(KeepCompute::Dispatched, true, &history, false, held, one_shot.key());
        assert!(!keep_one_shot);
        assert!(one_shot.needs_blob_only(keep_one_shot));
        one_shot.queue_state.store(MAKING, Ordering::Relaxed);
        assert!(one_shot.release_if_unasked(keep_one_shot), "an unasked one-shot compute pipeline is released");
        assert!(one_shot.warmed.load(Ordering::Relaxed));
        assert_eq!(one_shot.queue_state.load(Ordering::Relaxed), NOT_QUEUED);
        // Recreated after the hold, it is made and kept, not left to its first dispatch.
        assert!(!queue_skips_warmed(
            one_shot.warmed.load(Ordering::Relaxed),
            one_shot.world.load(Ordering::Relaxed),
            true,
        ));
        let keep_recreated = keep_compute_for(KeepCompute::Dispatched, true, &history, false, play, one_shot.key());
        assert!(keep_recreated);
        assert!(!one_shot.release_if_unasked(keep_recreated), "recreated in play, it is kept once made");
    }

    #[test]
    fn keep_compute_dispatched_warms_drops_unseen_and_reloads_on_demand() {
        use super::super::manifest::{Mode, Warm, warm_decision};

        let dispatched_pso = pending("compute", "compute-dispatched");
        let unseen_cold = pending("compute", "compute-unseen-cold");
        let unseen_warm = pending("compute", "compute-unseen-warm");
        let unseen_raced = pending("compute", "compute-unseen-raced");
        let history = HashSet::from([dispatched_pso.key().to_owned()]);

        // 1. Previously dispatched compute PSO stays resident (never blob-only or skipped).
        let keep_dispatched = keep_compute_for(KeepCompute::Dispatched, true, &history, false, true, dispatched_pso.key());
        assert!(keep_dispatched);
        assert!(!dispatched_pso.needs_blob_only(keep_dispatched));
        assert_eq!(warm_decision(Mode::On, dispatched_pso.needs_blob_only(keep_dispatched), true, true), Warm::Normal);
        dispatched_pso.queue_state.store(MAKING, Ordering::Relaxed);
        assert!(!dispatched_pso.release_if_unasked(keep_dispatched));

        // 2. Unseen compute PSO without blob on disk compiles for its blob and is then released.
        let keep_cold = keep_compute_for(KeepCompute::Dispatched, true, &history, false, true, unseen_cold.key());
        assert!(!keep_cold);
        assert!(unseen_cold.needs_blob_only(keep_cold));
        unseen_cold.queue_state.store(MAKING, Ordering::Relaxed);
        let warmed = warm_or_make(
            false,
            || (Some("compiled-for-blob"), false),
            || panic!("compiled path releases after warm_or_make"),
            || panic!("no remake"),
        );
        assert_eq!(warmed, Some(Some("compiled-for-blob")));
        assert!(unseen_cold.release_if_unasked(keep_cold), "unseen compute PSO must drop after blob warmup");
        assert!(unseen_cold.warmed.load(Ordering::Relaxed));
        assert_eq!(unseen_cold.queue_state.load(Ordering::Relaxed), NOT_QUEUED);
        assert!(queue_skips_warmed(
            unseen_cold.warmed.load(Ordering::Relaxed),
            unseen_cold.world.load(Ordering::Relaxed),
            false,
        ));

        // 3. Unseen compute PSO on a warm run with blob on disk is passed over and dropped without compiling.
        let keep_warm = keep_compute_for(KeepCompute::Dispatched, true, &history, false, true, unseen_warm.key());
        assert!(!keep_warm);
        let warming = unseen_warm.needs_blob_only(keep_warm);
        assert!(warming);
        let skip = warm_decision(Mode::On, warming, true, true) == Warm::Skip;
        assert!(skip);
        unseen_warm.queue_state.store(MAKING, Ordering::Relaxed);
        let skipped = warm_or_make(
            skip,
            || panic!("warm manifest hit must not compile or describe"),
            || unseen_warm.release_if_unasked(keep_warm),
            || -> Option<&str> { panic!("unasked compute PSO must not remake") },
        );
        assert_eq!(skipped, None);
        assert!(unseen_warm.warmed.load(Ordering::Relaxed));
        assert_eq!(unseen_warm.queue_state.load(Ordering::Relaxed), NOT_QUEUED);

        // 4. Runtime dispatch of a released unseen compute PSO re-queues, never drops on budget,
        //    and reloads cleanly from its warm blob without releasing again.
        unseen_warm.asked.store(42, Ordering::Relaxed);
        assert!(unseen_warm.lasting(), "compute dispatches are lasting and never dropped on budget");
        let mut queue = Queue::new();
        assert_eq!(queue.push(&unseen_warm, REQUESTED), Some(true));
        let popped = queue.pop(0).expect("requested compute PSO must pop");
        assert!(Arc::ptr_eq(&popped, &unseen_warm));
        assert!(!unseen_warm.needs_blob_only(keep_warm), "asked compute PSO is no longer blob-only");
        assert_eq!(warm_decision(Mode::On, unseen_warm.needs_blob_only(keep_warm), true, true), Warm::Normal);
        assert!(!unseen_warm.release_if_unasked(keep_warm), "asked compute PSO must stay resident after reload");

        // 5. Runtime dispatch racing a manifest skip refuses release and reloads immediately.
        let keep_raced = keep_compute_for(KeepCompute::Dispatched, true, &history, false, true, unseen_raced.key());
        assert!(!keep_raced);
        unseen_raced.queue_state.store(MAKING, Ordering::Relaxed);
        unseen_raced.asked.store(43, Ordering::Relaxed);
        let reloaded = warm_or_make(
            true,
            || panic!("skipped before ask"),
            || unseen_raced.release_if_unasked(keep_raced),
            || Some("reloaded-from-blob"),
        );
        assert_eq!(reloaded, Some(Some("reloaded-from-blob")));
        assert!(!unseen_raced.warmed.load(Ordering::Relaxed));
    }
}

#[cfg(test)]
mod leave_out_tests {
    use super::parse_leave_out;

    #[test]
    fn parses_prefixed_and_unprefixed_hashes_case_insensitively() {
        let (hashes, invalid) = parse_leave_out(Some(
            " 0xC10E7D95D8266D2A, 0X43FC2AF1F70920F1, c10e7d95d8266d2a, ",
        ));
        assert_eq!(hashes, [
            "c10e7d95d8266d2a",
            "43fc2af1f70920f1",
        ]);
        assert!(invalid.is_empty());
    }

    #[test]
    fn reports_non_hash_tokens_and_ignores_empty_entries() {
        let (hashes, invalid) = parse_leave_out(Some(" , all,not-a-hash,0x,1234, "));
        assert!(hashes.is_empty());
        assert_eq!(invalid, ["all", "not-a-hash", "0x", "1234"]);
        assert_eq!(parse_leave_out(None), (Vec::new(), Vec::new()));
        assert_eq!(parse_leave_out(Some(" , ")), (Vec::new(), Vec::new()));
    }
}

#[cfg(test)]
mod take_tests {
    use super::*;

    /// The brief's event, as marks: a take, the make's own look (0.1 ms),
    /// the host's pipeline (0.2), the entry's read (0.9), the driver called
    /// at 1.3 ms and back at 46.3, and the make ending 1,053 ms after the
    /// take — the 45.3 ms create is 4 % of it and the second is elsewhere.
    const EVENT: ([u32; MARKS], u32) = ([100, 300, 1_200, 1_300, 46_300], 1_053_000);

    #[test]
    fn a_takes_intervals_tile_it_from_the_take_to_the_make_ending() {
        let (marks, done) = EVENT;
        let split = intervals(&marks, done).expect("the driver was asked and returned");
        assert_eq!(split, [100, 200, 900, 100, 45_000, 1_006_700]);
        assert_eq!(split.iter().sum::<u32>(), done, "the intervals tile the take");
        // One the driver never returned from has no split to attribute: a
        // left-out or passed-over pipeline is counted, not timed.
        assert_eq!(intervals(&[100, 300, 1_200, 1_300, UNSEEN], 1_053_000), None);
        assert_eq!(intervals(&[UNSEEN; MARKS], 1_053_000), None);
        // A refused blob's second create is the one the interval ends at
        // (`mark` keeps the last `RETURNED`), so a fallback is not lost.
        assert_eq!(intervals(&[0, 0, 0, 5, 70_000], 80_000), Some([0, 0, 0, 5, 69_995, 10_000]));
    }

    #[test]
    fn the_medians_bucket_is_the_first_that_holds_half_of_them() {
        let mut totals = [0u64; BUCKETS];
        for us in [40, 60, 300, 700, 5_000] {
            totals[bucket_of(us)] += 1;
        }
        assert_eq!(bucket_of(0), 0);
        assert_eq!(bucket_of(250), 0);
        assert_eq!(bucket_of(251), 1);
        assert_eq!(bucket_of(9_000_000), BUCKETS - 1);
        // Sorted they are 40, 60, 300, 700, 5,000 µs: the third is 300, and
        // the bucket that first holds half of them ends at 500.
        assert_eq!(median_upper_us(&totals), Some(500));
        assert_eq!(median_upper_us(&[0; BUCKETS]), None);
        let mut one = [0u64; BUCKETS];
        one[bucket_of(45_300)] += 1;
        assert_eq!(median_upper_us(&one), Some(64_000));
    }

    #[test]
    fn the_worst_take_is_named_by_its_keys_first_16_hex_digits_and_its_frame() {
        assert_eq!(key_prefix("1725a2d58e416a99a811b90aed1c2b58"), 0x1725_a2d5_8e41_6a99);
        assert_eq!(hex16(0x1725_a2d5_8e41_6a99), "1725a2d58e416a99");
        // 32 hex digits is what a key is; a shorter or foreign one is not
        // the line's subject.
        assert_eq!(key_prefix("e0e4eaabf0cfc33aefb39d658d705a6e"), 0xe0e4_eaab_f0cf_c33a);
        assert_eq!(key_prefix("not a key"), 0);
        assert_eq!(key_prefix(""), 0);
    }

    /// Whether `text` carries a `0x…` word. The stall line prints the frame
    /// it notes that way (`0x10dd7`), a word that is not an object; the
    /// takes' line names the pipeline by its key and prints the frame in
    /// decimal, so no word of it may begin `0x`.
    fn hex_word(text: &str) -> bool {
        text.split_whitespace().any(|word| word.starts_with("0x"))
    }

    #[test]
    fn the_line_says_the_split_and_never_the_hex_word_the_stall_carries() {
        let stage = |mean: u64, longest: u64| [mean, longest];
        let worst = Worst {
            key: 0x1725_a2d5_8e41_6a99,
            frame: 69_079,
            total_us: 1_053_000,
            split: [100, 200, 900, 100, 45_000, 1_006_700],
            translated_us: 0,
        };
        let window = Window {
            taken: 2,
            taken_here: 0,
            back: 2,
            no_create: 0,
            in_flight: 0,
            shortest_us: 1_045_000,
            // The bucket that holds half of a 1,045.0–1,053.0 ms window ends
            // at 2,000 (the edges double above a millisecond), so the line
            // says a bound and not a time.
            median_us: Some(2_000_000),
            longest_us: 1_053_000,
            stages: [
                stage(100, 200),
                stage(200, 300),
                stage(900, 1_400),
                stage(100, 500),
                stage(45_000, 47_000),
                stage(1_006_700, 1_006_800),
            ],
            translated: [0, 0],
            worst: Some(worst),
        };
        let text = line(&window).expect("two takes to say");
        assert!(
            text.contains("2 taken (0 by a title thread), 2 back, 0 without a create, 0 in flight"),
            "{text}"
        );
        assert!(
            text.contains("shortest 1045.0, median up to 2000.0, longest 1053.0 ms"),
            "{text}"
        );
        assert!(text.contains("the driver 45.0/47.0"), "{text}");
        assert!(text.contains("pso=1725a2d58e416a99 in frame 69079"), "{text}");
        assert!(
            text.contains("1053.0 ms = 0.1 + 0.2 + 0.9 + 0.1 + 45.0 + 1006.7"),
            "{text}"
        );
        // The stall line's `0x10dd7` is the frame in hex, not an object: this
        // one names the pipeline by its key and says the frame in decimal.
        // The predicate is proved on the form it forbids before it is
        // trusted to be quiet here.
        assert!(hex_word("thread 740 \"\": PipelineWait at 0x10dd7 for 1101 ms"));
        assert!(!hex_word(&text), "{text}");
        assert!(text.contains("in frame 69079"), "{text}");
        // Nothing taken and nothing in flight: no line.
        let quiet = Window {
            taken: 0,
            back: 0,
            no_create: 0,
            in_flight: 0,
            ..window
        };
        assert_eq!(line(&quiet), None);
        // Takes that are still in flight, or ended without the driver, are
        // said: the seconds with no completion are the ones this line exists
        // for.
        let in_flight = Window {
            taken: 1,
            back: 0,
            no_create: 0,
            in_flight: 1,
            ..quiet
        };
        let said = line(&in_flight).expect("one in flight");
        assert!(
            said.contains("1 taken (0 by a title thread), 0 back, 0 without a create, 1 in flight"),
            "{said}"
        );
        assert!(said.contains("no take reached the driver's create"), "{said}");
        let without = Window {
            taken: 1,
            no_create: 1,
            in_flight: 0,
            ..quiet
        };
        assert!(line(&without).is_some());
    }

    #[test]
    fn the_windows_means_are_over_the_takes_that_reached_the_driver() {
        let sums = [200, 400, 1_800, 200, 90_000, 2_013_400];
        let longest = [100, 300, 1_400, 500, 47_000, 1_006_800];
        let stages = means(&sums, &longest, 2);
        assert_eq!(stages[CREATE], [45_000, 47_000]);
        assert_eq!(stages[TAIL], [1_006_700, 1_006_800]);
        // No take reached the driver: no division by nothing.
        assert_eq!(means(&sums, &longest, 0)[POP], [200, 100]);
    }
}

/// The wait policy as a table (`ask_of`, `missing_of`): no device, no clock,
/// no pipeline. Every row of it, and the one this lane exists for — that the
/// budget is spent on the second and third ask as it was on the first.
#[cfg(test)]
mod ask_tests {
    use super::*;

    /// `LARP_PIPELINE_WAIT_MS=8`, the launcher's own value.
    const BUDGET: Option<Duration> = Some(BUDGET_EIGHT);

    const BUDGET_EIGHT: Duration = Duration::from_millis(8);

    #[test]
    fn the_decision_table() {
        let [ready, waited, expired, failed] = [Made::Yes, Made::Yes, Made::Making, Made::No];
        // (row, where it stands when asked, where it stands when the ask is
        // over, what the ask does, the count its drop goes to)
        let rows = [
            ("ready", Made::Yes, ready, Ask::Draw, None),
            (
                "inside the budget",
                Made::Making,
                waited,
                Ask::Budget(BUDGET_EIGHT),
                None,
            ),
            (
                "past the budget",
                Made::Making,
                expired,
                Ask::Budget(BUDGET_EIGHT),
                Some(Missing::Unmade),
            ),
            ("failed", failed, failed, Ask::Failed, Some(Missing::Failed)),
        ];
        for (row, asked, after, ask, drop) in rows {
            assert_eq!(ask_of(asked, false, false, BUDGET, false), ask, "{row}");
            assert_eq!(missing_of(after), drop, "{row}");
        }
        // The two counts are apart: one is a frame of a missing effect, the
        // other is a pipeline that will never be made.
        assert_ne!(missing_of(Made::Making), missing_of(Made::No));
    }

    #[test]
    fn the_budget_bounds_every_ask_not_only_the_first() {
        // The regression this lane exists for: a pipeline in flight past its
        // budget used to lift the budget after the first dropped draw
        // (`dropped_once`), and the next ask waited for the whole make — a
        // 690 ms driver compile, a 1,637 ms frame. Now each ask is decided
        // alone, and each one past the budget drops its own draw.
        let mut made = Made::Making;
        let mut dropped = [0u64; 2];
        for nth in 1..=3 {
            assert_eq!(
                ask_of(made, false, false, BUDGET, false),
                Ask::Budget(Duration::from_millis(8)),
                "ask {nth} is budgeted as the first was"
            );
            // The make did not finish inside it: the draw is dropped and
            // counted against the pipeline.
            if let Some(which) = missing_of(made) {
                dropped[which as usize] += 1;
            }
        }
        assert_eq!(
            dropped,
            [3, 0],
            "three asks past the budget are three dropped draws, counted"
        );
        // The make lands: the next ask draws, and nothing is counted.
        made = Made::Yes;
        assert_eq!(ask_of(made, false, false, BUDGET, false), Ask::Draw);
        assert_eq!(missing_of(made), None);
    }

    #[test]
    fn a_failed_make_fails_its_draw_and_is_never_waited_for() {
        // Fail-closed, and decided before the budget, the quad mask variant
        // and lasting work: no switch can turn a failed pipeline into a wait
        // or a draw with another pipeline's objects.
        for budget in [None, BUDGET] {
            for lasting in [false, true] {
                for is_quad in [false, true] {
                    for quad_waits in [false, true] {
                        assert_eq!(
                            ask_of(Made::No, lasting, is_quad, budget, quad_waits),
                            Ask::Failed
                        );
                    }
                }
            }
        }
        assert_eq!(missing_of(Made::No), Some(Missing::Failed));
    }

    #[test]
    fn no_budget_is_the_unbounded_wait_the_ab_restores() {
        // `LARP_PIPELINE_WAIT_MS=off` (`0`) exports nothing, which is this:
        // an ask for a pipeline that is not made waits for the make, however
        // long (today's behaviour, and the A/B of the budget).
        for lasting in [false, true] {
            assert_eq!(ask_of(Made::Making, lasting, false, None, false), Ask::Full);
        }
        // The quad mask variant is the one ask that never waits: its base
        // pipeline draws the frame either way.
        assert_eq!(ask_of(Made::Making, false, true, None, false), Ask::Skip);
        assert_eq!(ask_of(Made::Making, true, true, None, false), Ask::Full);
    }

    #[test]
    fn a_made_pipeline_leaves_nothing_to_wait_for_or_count() {
        for budget in [None, BUDGET] {
            for lasting in [false, true] {
                for is_quad in [false, true] {
                    for quad_waits in [false, true] {
                        assert_eq!(
                            ask_of(Made::Yes, lasting, is_quad, budget, quad_waits),
                            Ask::Draw
                        );
                    }
                }
            }
        }
        assert_eq!(missing_of(Made::Yes), None);
    }

    #[test]
    fn a_hold_that_makes_nothing_gives_up_after_three_minutes() {
        // The bound itself: one constant, three minutes, and nothing so short that a
        // first-start build — minutes long — would trip it.
        assert_eq!(HOLD_STUCK, Duration::from_secs(180));
        let now = Instant::now();
        let mut watch = StuckWatch::new(1_000, now);
        // A look a tick short of the bound is a hold still going on.
        assert_eq!(
            watch.look(1_000, 5, now + HOLD_STUCK - Duration::from_millis(1)),
            None
        );
        // The look at it gives up, and says the count it saw and the time nothing was made.
        let expected = StuckHold {
            waiting: 5,
            waited: HOLD_STUCK,
        };
        assert_eq!(watch.look(1_000, 5, now + HOLD_STUCK), Some(expected));
    }

    #[test]
    fn the_given_up_hold_says_what_is_still_waiting_and_for_how_long() {
        // Ticks of twelve seconds with the title still queuing: the report is the count at
        // the giving up, not the count the hold began with, and the time since the last
        // making — not the time since the hold began.
        let now = Instant::now();
        let mut watch = StuckWatch::new(60_000, now);
        let mut said = None;
        for tick in 1..=16u32 {
            let at = now + Duration::from_secs(12) * tick;
            if let Some(report) = watch.look(60_000, 40_000 + u64::from(tick), at) {
                said = Some(report);
            }
        }
        let expected = StuckHold {
            waiting: 40_015,
            waited: Duration::from_secs(180),
        };
        assert_eq!(said, Some(expected));
    }

    #[test]
    fn a_given_up_hold_is_said_once_and_a_making_begins_another() {
        let now = Instant::now();
        let mut watch = StuckWatch::new(10, now);
        let at_bound = watch.look(10, 3, now + HOLD_STUCK).map(|r| r.waiting);
        assert_eq!(at_bound, Some(3));
        // The same hold, looked at again and again: nothing more is said.
        assert_eq!(watch.look(10, 3, now + HOLD_STUCK * 4), None);
        assert_eq!(watch.look(10, 7, now + HOLD_STUCK * 5), None);
        // One made: the hold begins again, from that making.
        let made_at = now + HOLD_STUCK * 5;
        assert_eq!(watch.look(11, 7, made_at), None);
        assert_eq!(
            watch.look(11, 7, made_at + HOLD_STUCK - Duration::from_millis(1)),
            None
        );
        let expected = StuckHold {
            waiting: 7,
            waited: HOLD_STUCK,
        };
        assert_eq!(watch.look(11, 7, made_at + HOLD_STUCK), Some(expected));
        // Nothing waiting: no hold to end, and the next one begins with its first look.
        let emptied = made_at + HOLD_STUCK * 2;
        assert_eq!(watch.look(11, 0, emptied), None);
        assert_eq!(watch.look(11, 4, emptied + Duration::from_secs(1)), None);
        let expected = StuckHold {
            waiting: 4,
            waited: HOLD_STUCK,
        };
        let at_bound = watch.look(11, 4, emptied + Duration::from_secs(1) + HOLD_STUCK);
        assert_eq!(at_bound, Some(expected));
    }

    #[test]
    fn the_menu_hold_is_bounded_when_nothing_is_made() {
        // The menu hold's own bound: with pipelines still waiting and none made,
        // it gives up after HOLD_STUCK exactly as the render-phase hold does.
        let now = Instant::now();
        let mut hold = MenuHold::new(1_000, now);
        assert_eq!(
            hold.tick(true, 1_000, 5, now + Duration::from_secs(1)),
            MenuHoldTick::Keep
        );
        assert_eq!(
            hold.tick(true, 1_000, 5, now + HOLD_STUCK - Duration::from_millis(1)),
            MenuHoldTick::Keep
        );
        let expected = StuckHold {
            waiting: 5,
            waited: HOLD_STUCK,
        };
        assert_eq!(
            hold.tick(true, 1_000, 5, now + HOLD_STUCK),
            MenuHoldTick::GiveUp(expected)
        );
    }

    #[test]
    fn the_menu_hold_still_ends_when_the_queue_has_been_empty_for_three_seconds() {
        // The bound does not replace the release: an empty queue still ends the
        // hold after HOLD_EMPTY, and only once the listed pipelines are queued.
        let now = Instant::now();
        let mut hold = MenuHold::new(1_000, now);
        assert_eq!(hold.tick(false, 1_000, 0, now), MenuHoldTick::Keep);
        // The hold does not end while the list is still queueing, however long
        // the queue has been empty.
        assert_eq!(
            hold.tick(false, 1_000, 0, now + HOLD_EMPTY),
            MenuHoldTick::Keep
        );
        assert_eq!(
            hold.tick(true, 1_000, 0, now + HOLD_EMPTY),
            MenuHoldTick::Release
        );
        // A tick a millisecond short of three seconds is still the hold.
        let mut hold = MenuHold::new(1_000, now);
        assert_eq!(hold.tick(true, 1_000, 0, now), MenuHoldTick::Keep);
        assert_eq!(
            hold.tick(
                true,
                1_000,
                0,
                now + HOLD_EMPTY - Duration::from_millis(1)
            ),
            MenuHoldTick::Keep
        );
        // A queue that fills again before the three seconds starts them anew,
        // and nothing is given up while it is being made.
        let mut hold = MenuHold::new(1_000, now);
        assert_eq!(
            hold.tick(true, 1_000, 0, now + Duration::from_secs(2)),
            MenuHoldTick::Keep
        );
        assert_eq!(
            hold.tick(true, 1_001, 4, now + Duration::from_secs(2)),
            MenuHoldTick::Keep
        );
        assert_eq!(
            hold.tick(
                true,
                1_001,
                4,
                now + Duration::from_secs(2) + HOLD_STUCK - Duration::from_millis(1)
            ),
            MenuHoldTick::Keep
        );
        let expected = StuckHold {
            waiting: 4,
            waited: HOLD_STUCK,
        };
        assert_eq!(
            hold.tick(
                true,
                1_001,
                4,
                now + Duration::from_secs(2) + HOLD_STUCK
            ),
            MenuHoldTick::GiveUp(expected)
        );
        // The same hold, looked at again: nothing more is said.
        assert_eq!(
            hold.tick(
                true,
                1_001,
                4,
                now + Duration::from_secs(2) + HOLD_STUCK + Duration::from_secs(10)
            ),
            MenuHoldTick::Keep
        );
    }

    #[test]
    fn the_menu_hold_gives_up_once_and_a_making_begins_another() {
        let now = Instant::now();
        let mut hold = MenuHold::new(10, now);
        let expected = StuckHold {
            waiting: 3,
            waited: HOLD_STUCK,
        };
        assert_eq!(
            hold.tick(true, 10, 3, now + HOLD_STUCK),
            MenuHoldTick::GiveUp(expected)
        );
        // Once the hold has given up, looking again says nothing more.
        assert_eq!(
            hold.tick(true, 10, 3, now + HOLD_STUCK * 4),
            MenuHoldTick::Keep
        );
        // One made: the hold begins again, from that making.
        let made_at = now + HOLD_STUCK * 4;
        assert_eq!(hold.tick(true, 11, 3, made_at), MenuHoldTick::Keep);
        assert_eq!(
            hold.tick(true, 11, 3, made_at + HOLD_STUCK - Duration::from_millis(1)),
            MenuHoldTick::Keep
        );
        let expected = StuckHold {
            waiting: 3,
            waited: HOLD_STUCK,
        };
        assert_eq!(
            hold.tick(true, 11, 3, made_at + HOLD_STUCK),
            MenuHoldTick::GiveUp(expected)
        );
        // A queue that runs empty and fills again begins another too: 179 s of
        // waiting does not fire.
        let emptied = made_at + HOLD_STUCK * 2;
        assert_eq!(hold.tick(true, 11, 0, emptied), MenuHoldTick::Keep);
        assert_eq!(
            hold.tick(true, 11, 4, emptied + Duration::from_secs(1)),
            MenuHoldTick::Keep
        );
        let expected = StuckHold {
            waiting: 4,
            waited: HOLD_STUCK,
        };
        assert_eq!(
            hold.tick(
                true,
                11,
                4,
                emptied + Duration::from_secs(1) + HOLD_STUCK
            ),
            MenuHoldTick::GiveUp(expected)
        );
    }

    #[test]
    fn a_drop_reaches_the_figures_and_the_read_clears_them() {
        // How a drop reaches the two figures the frame line prints, and that
        // the read empties them so the next window starts from nothing. The
        // once-per-drop property belongs to the three call sites (draw.rs's
        // prepare_for, dispatch and execute_indirect), which no unit test can
        // reach without a device; see the record's gate section.
        let p = Pending::new_described(Vec::new(), None, "");
        let _ = take_waits();
        note_missing(&p);
        let (unmade, failed, _) = take_waits();
        assert_eq!(
            (unmade, failed),
            (1, 0),
            "a drop with its pipeline in flight"
        );
        let (unmade, failed, _) = take_waits();
        assert_eq!((unmade, failed), (0, 0), "the read took it");
        // A make that failed is counted apart, and once.
        assert!(p.made.set(None).is_ok(), "the first answer");
        note_missing(&p);
        let (unmade, failed, _) = take_waits();
        assert_eq!((unmade, failed), (0, 1), "a drop whose make failed");
        assert_eq!(counted_as(Made::No), Missing::Failed);
        // A make that landed between the drop and the note still counts as
        // the drop it was: the counters add up to the frame line's own.
        assert_eq!(counted_as(Made::Yes), Missing::Unmade);
        assert_eq!(counted_as(Made::Making), Missing::Unmade);
    }

}
