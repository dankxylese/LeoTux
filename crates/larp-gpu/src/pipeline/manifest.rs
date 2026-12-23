//! The warm manifest: for each title pipeline made in an earlier run of the
//! same build, the name of its blob on disk (`super::blobs::name`), so that a
//! start after the first passes over a pipeline made only for its blob
//! (`super::make`, `Pending::make`) without translating its shaders or
//! describing its host pipeline (`HostPipeline::new`) to learn that name.
//!
//! A blob's name is a hash of the host description, which follows from the
//! title pipeline's key only for one build of everything between them: the
//! executable (translator, root signatures, the host's description of the
//! state), the translation's settings ([`translation_settings`]), the
//! shader replacements, the driver, the static samplers' places
//! (`super::samplers`), the host's D3D12 runtime and the environment's
//! switches. The file holds a hash of all of them ([`Parts`]); a file of
//! another identity is not read, and the next save writes it anew. A name
//! with this run's own sampler places is never kept ([`note`]). A pipeline
//! passed over by the manifest still has its blob checked on disk
//! (`super::blobs::on_disk`), so a missing or deleted blob is made as before.
//!
//! Of the environment's switches, the ones a blob's name provably cannot
//! follow from are [`RUNTIME_ONLY`] and its prefixes — the list the switches
//! our launchers export and the switches the crates read are curated into, so
//! that an A/B arm of one of them does not start over. Everything else named
//! `LARP_` or `VKD3D_` is in the identity.
//!
//! Per-identity files, `warm-manifest-v1-<id>.bin` beside the blobs (with read
//! fallback from legacy `warm-manifest-v1.bin`): [`MAGIC`], the identity
//! (32 bytes), then records of 32 bytes: the title pipeline's key and its
//! blob's name, 16 bytes each (both are 32 hex digits). A torn last record is
//! ignored; of two records of one key the later wins. Each manifest is written
//! whole, to a temporary name renamed over it, by whoever saves the list of
//! creations (`super::blobs::save_created`), when something changed, retaining
//! up to the [`MAX_MANIFESTS`] most recently used identities on disk; toggling
//! a setting that changes the identity keeps the other identity's manifest
//! instead of overwriting one shared file.
//!
//! `LARP_WARM_MANIFEST` (read as `larp_core::switch::word_in` reads a word):
//! unset, empty, `1`, `on`, `true` or `yes` on; `0`, `off`, `false` or `no`
//! off; `verify` makes each pipeline the manifest would pass over anyway and
//! warns of an entry whose name differs. Any other value warns and is on. Off
//! with the blobs off (`LARP_PIPELINE_BLOBS=0`) or kept in process.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

const FILE: &str = "warm-manifest-v1.bin";
const IDENTITY_FILE_PREFIX: &str = "warm-manifest-v1-";
const IDENTITY_FILE_SUFFIX: &str = ".bin";
const IDENTITY_FILE_HEX_BYTES: usize = 8;
/// Maximum number of per-identity warm manifests retained on disk
/// (including the active run's manifest).
const MAX_MANIFESTS: usize = 16;
const MAGIC: &[u8; 8] = b"VICMAN01";
/// The first of the identity's parts: a change of the format or of what a
/// name follows from changes it.
const VERSION: &[u8] = b"warm-manifest-v1";
const IDENTITY: usize = 32;
const HEADER: usize = MAGIC.len() + IDENTITY;
const RECORD: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DiskSource {
    Identity,
    Legacy,
    None,
    Stale,
    Unreadable,
}

impl DiskSource {
    fn label(self) -> &'static str {
        match self {
            Self::Identity => "this build's",
            Self::Legacy => "legacy",
            Self::None => "none",
            Self::Stale => "another build's, kept alongside the new one",
            Self::Unreadable => "unreadable",
        }
    }
}

struct DiskManifest {
    entries: Entries,
    source: DiskSource,
}

fn empty_disk(source: DiskSource) -> DiskManifest {
    DiskManifest { entries: Entries::new(), source }
}

/// Per-identity manifest path under `dir` using the 64-bit prefix of `identity`.
/// [`decode`] still verifies all [`IDENTITY`] bytes in the file header.
fn identity_path(dir: &Path, identity: &[u8; IDENTITY]) -> PathBuf {
    use std::fmt::Write;
    let mut name = String::with_capacity(
        IDENTITY_FILE_PREFIX.len() + IDENTITY_FILE_HEX_BYTES * 2 + IDENTITY_FILE_SUFFIX.len(),
    );
    name.push_str(IDENTITY_FILE_PREFIX);
    for b in &identity[..IDENTITY_FILE_HEX_BYTES] {
        let _ = write!(name, "{b:02x}");
    }
    name.push_str(IDENTITY_FILE_SUFFIX);
    dir.join(name)
}

fn is_identity_manifest_name(name: &str) -> bool {
    let Some(hex) = name
        .strip_prefix(IDENTITY_FILE_PREFIX)
        .and_then(|rest| rest.strip_suffix(IDENTITY_FILE_SUFFIX))
    else {
        return false;
    };
    hex.len() == IDENTITY_FILE_HEX_BYTES * 2 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn touch_modified(path: &Path) {
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(std::time::SystemTime::now());
    }
}

fn other_identity_manifest_meta(
    entry: &std::fs::DirEntry,
    own_name: Option<&OsStr>,
) -> Option<std::fs::Metadata> {
    let file_name = entry.file_name();
    if Some(file_name.as_os_str()) == own_name || !file_name.to_str().is_some_and(is_identity_manifest_name) {
        return None;
    }
    let meta = entry.metadata().ok()?;
    meta.is_file().then_some(meta)
}

fn has_other_identity_manifest(dir: &Path, own: &Path) -> bool {
    let own_name = own.file_name();
    let Ok(read) = std::fs::read_dir(dir) else {
        return false;
    };
    read.filter_map(Result::ok)
        .any(|entry| other_identity_manifest_meta(&entry, own_name).is_some())
}

fn load_from_dir(dir: &Path, identity: &[u8; IDENTITY]) -> DiskManifest {
    let path = identity_path(dir, identity);
    match std::fs::read(&path) {
        Ok(bytes) => match decode(&bytes, identity) {
            Some(entries) => {
                touch_modified(&path);
                DiskManifest { entries, source: DiskSource::Identity }
            }
            None => empty_disk(DiskSource::Stale),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let legacy = dir.join(FILE);
            match std::fs::read(&legacy) {
                Ok(bytes) => match decode(&bytes, identity) {
                    Some(entries) => DiskManifest { entries, source: DiskSource::Legacy },
                    None => empty_disk(DiskSource::Stale),
                },
                Err(le) if le.kind() == io::ErrorKind::NotFound => {
                    let source = if has_other_identity_manifest(dir, &path) {
                        DiskSource::Stale
                    } else {
                        DiskSource::None
                    };
                    empty_disk(source)
                }
                Err(le) => {
                    tracing::warn!(error = %le, path = %legacy.display(), "pipeline warm manifest: not read, written anew");
                    empty_disk(DiskSource::Unreadable)
                }
            }
        }
        Err(e) => {
            tracing::warn!(error = %e, path = %path.display(), "pipeline warm manifest: not read, written anew");
            empty_disk(DiskSource::Unreadable)
        }
    }
}

/// Removes the oldest per-identity manifests past `max_kept` (including `own`).
fn prune_manifests(dir: &Path, own: &Path, max_kept: usize) {
    let keep_others = max_kept.saturating_sub(1);
    let own_name = own.file_name();
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut others: Vec<(std::time::SystemTime, OsString, PathBuf)> = read
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let meta = other_identity_manifest_meta(&entry, own_name)?;
            let modified = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            Some((modified, entry.file_name(), entry.path()))
        })
        .collect();
    if others.len() <= keep_others {
        return;
    }
    others.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, _, path) in others.into_iter().skip(keep_others) {
        let _ = std::fs::remove_file(path);
    }
}

/// Variables of these names change nothing a blob's name follows from: a name
/// is a hash of the title pipeline's kind, its root signature, the translated
/// code and the state's text ([`super::blobs`]'s `name`), and none of these is
/// in any of the four.
///
/// The list is curated against both what our launchers export
/// (`every_switch_our_launchers_export_is_classified`) and the switches the
/// crates read (`CODE_READS`, `every_switch_the_crates_read_is_classified`): a
/// switch `play.sh` or `linux/run.sh` sets, or a crate reads and no launcher
/// sets, and this list omits makes every A/B arm of it start over — measured,
/// 62,335 pipelines described again and the entry frame 506 ms -> 4,594 ms
/// between two runs differing only in runtime knobs (register S20); the
/// launcher-less `LARP_PASS_NAME` and `LARP_ALIAS_SHARE` were found the same
/// way (S28). A name that can reach one of the four stays out; the names that
/// do are in [`DESCRIPTION_INPUTS`].
const RUNTIME_ONLY: &[&str] = &[
    // The pipeline cache's own behaviour — what is waited for, held resident
    // and kept, and this manifest's own switch.
    "LARP_PRELOAD",
    // Only sizes the host's own indirect clamp and command sequence.
    "LARP_INDIRECT_PARTS",
    "LARP_KEEP_GRAPHICS_PIPELINES",
    "LARP_KEEP_DRAWN_PIPELINES",
    "LARP_KEEP_WORLD_LOAD",
    "LARP_KEEP_COMPUTE",
    "LARP_QUAD_PREWARM",
    "LARP_QUAD_VARIANT_WAIT",
    "LARP_PIPELINE_WAIT_MS",
    "LARP_PIPELINE_HOLD_PRIORITY",
    "LARP_PIPELINE_BLOBS_MEMORY_MB",
    // A draw into a depth target alone waits for its pipeline as a dispatch
    // does (`make.rs`, `Pending::lasting`); no pipeline is described
    // differently.
    "LARP_DEPTH_ONLY_WAIT",
    "LARP_WORKER_STACK_MB",
    "LARP_WARM_MANIFEST",
    // Logging and instrumentation: every one of these prints or counts, and a
    // line is not a description.
    "LARP_LOG",
    "LARP_CARD_TIMES",
    "LARP_HITCH_MS",
    "LARP_TRACY_FINE",
    "LARP_TRACY_WAIT",
    "LARP_STORE_STATS",
    "LARP_READ_COST",
    "LARP_UNDECLARED",
    "LARP_FEED_CHECK",
    "LARP_STALL_S",
    "LARP_STALL_STACKS",
    "LARP_SAFECOPY_SPLIT",
    // The read-only script probe (`apps/larp` `script_probe`): detours
    // `script_call` to call three getter natives and log them; no pipeline
    // is described differently.
    "LARP_SCRIPT_PROBE",
    // The read-only route recorder (`apps/larp` `script_route`): writes one
    // CSV sample per world frame through the probe's detour; no pipeline is
    // described differently.
    "LARP_SCRIPT_ROUTE_RECORD",
    // The scripted route playback (`apps/larp` `script_play`): replays a
    // recorded route on the same detour through the verified native set;
    // no pipeline is described differently.
    "LARP_SCRIPT_ROUTE_PLAY",
    // What the scripted route playback clears of the world's traffic each
    // tick (off | density | moving): clears the title's traffic through
    // natives only; no pipeline is described differently.
    "LARP_SCRIPT_ROUTE_TRAFFIC",
    // Shader dump output only; the saved containers are not inputs to a pipeline.
    "LARP_SHADER_SAVE",
    // Storage and streaming: threads, priorities, the device's answer, read
    // merging and its bounds, the decoded store, the mip cache and the
    // inflater. These decide how bytes are read and kept, not what is
    // described.
    "LARP_DSTORAGE_WORKERS",
    "LARP_DSTORAGE_PRIORITY",
    "LARP_DSTORAGE_STAGING_MB",
    "LARP_DSTORAGE_CACHE_GB",
    "LARP_DSTORAGE_DEVICE",
    "LARP_DSTORAGE_SEEK_PENALTY",
    "LARP_DSTORAGE_COALESCE",
    "LARP_DSTORAGE_COALESCE_KB",
    "LARP_DSTORAGE_COALESCE_WAIT_US",
    "LARP_KEPT_MIPS_MB",
    "LARP_TEX_DEDUPE",
    "LARP_TEXEVENT_THREADS",
    "LARP_INFLATE",
    // The memory gates: the cgroup's ceiling and used figure, which the
    // launcher exports and which move between runs, and the RAM floor. They
    // choose when a copy is made, not how a pipeline is described.
    "LARP_MEMORY_LIMIT_MB",
    "LARP_MEMORY_USED_MB",
    "LARP_MEMORY_CGROUP_DIR",
    "LARP_HOST_RAM_FLOOR_MB",
    // Where an owned copy's bytes live: a range in a heap that stays or a
    // committed allocation of its own. The copy's bytes are the same either
    // way, and no description holds an address (`crate::ownedslab`).
    "LARP_COPY_SLAB",
    // How long an idle command allocator is kept before it is released
    // (`crate::allocators`): the memory a driver keeps for a pool, not what
    // any pipeline is described as.
    "LARP_ALLOCATOR_RESETS",
    // Where the fed graphics heap's card buffer lives and how the CPU fills
    // it: mapped GPU_UPLOAD memory written in place, or staged through upload
    // arenas and copied up the copy queue (`crate::heapfeed`). The heap's
    // bytes are the same either way; no pipeline is described differently.
    "LARP_FED_GPU_UPLOAD",
    // Submission splitting (`crate::host::sendprep`): plans cuts of a large
    // immediate title submission and, upstream, sends each group as it is
    // prepared. Here report mode only: no pipeline is described differently.
    "LARP_SEND_AS_PREPARED",
    "LARP_SEND_AS_PREPARED_MIN_WEIGHT",
    "LARP_SEND_AS_PREPARED_PARTS",
    // Where buffer objects' and taken buffers' copies live and how the CPU
    // fills them: mapped GPU_UPLOAD memory written in place, or staged
    // through upload memory and copied up the copy queue (`crate::inplace`).
    // The copies' bytes are the same either way; no pipeline is described
    // differently.
    "LARP_INPLACE_OBJECTS",
    // Presentation: the frame interval, generated frames, the upscaler and its
    // render scale, the output size and the panel. A name holds no size and no
    // interval (viewport and scissor are dynamic state, and the formats are
    // the title's own), and these are the launcher's A/B arms.
    "LARP_FRAME_RATE",
    "LARP_FRAME_GENERATION",
    "LARP_FRAME_GENERATOR",
    "LARP_UPSCALER",
    "LARP_UPSCALER_SCALE",
    "LARP_RESOLUTION",
    "LARP_PERF_OVERLAY",
    "LARP_REFLEX",
    // Start options of the settings menu that `larp run` sets from the menu's
    // file (`crates/larp-hle/src/settings/extra.rs`'s `STARTS`): the
    // performance panel and its look (`overlay`), the advisor, the picture's
    // stretch (`planes`), the window's display mode (the presenter; Alt+Enter
    // keeps it for the next start), the DualSense options and the input and
    // camera rows (`larp_hle`'s input module and `controls.ini`). The overlay
    // and the planes make their own pipelines on the device, apart from the
    // title's pipelines and their blobs, so none of these reaches a title
    // pipeline's description or a translation's settings. In the identity,
    // each change of one of them in the menu threw the warm manifest away at
    // the next start. The menu's frame-generation options stay in it.
    "LARP_PANEL_SCALE",
    "LARP_PANEL_CORNER",
    "LARP_PANEL_OPACITY",
    "LARP_PANEL_COLOR",
    "LARP_PANEL_SMALL_DETAIL",
    "LARP_NO_ADVISOR",
    "LARP_STRETCH",
    "LARP_DISPLAY_MODE",
    "LARP_DS_TRIGGERS",
    "LARP_DS_TRIGGER_STRENGTH",
    "LARP_DS_LIGHTBAR",
    // The controls and camera rows of the same menu (`controls.ini` and the
    // input module): what the layer feeds the title's input, never a pipeline.
    // Upstream's own list names `LARP_CONTROLS`, `LARP_PROMPTS` and
    // `LARP_MOUSE_CAMERA`; this tree's menu spells the camera rows out and
    // carries the pad takeover row, so all of ours are named here.
    "LARP_CONTROLS",
    "LARP_PROMPTS",
    "LARP_MOUSE_SENS",
    "LARP_MOUSE_INVERT_Y",
    "LARP_WHEEL_SCROLL_INVERT",
    "LARP_VEHICLE_AUTO_CENTER",
    // What is recorded for the title's barriers: an entry merged is a barrier
    // recorded differently, not a pipeline described differently
    // (`crates/larp-gpu/src/barriers.rs`, `LARP_BARRIER_MERGE`).
    "LARP_BARRIER_MERGE",
    // A UAV barrier after each dispatch of the title's window cull is a
    // barrier recorded, not a pipeline described differently (`barriers.rs`).
    "LARP_EXP_WINDOW_CULL_ORDER",
    // Host-runtime knobs, none reaching a pipeline's description or a
    // translation's settings: `LARP_DESCRIPTOR_STRIPES` picks the descriptor
    // slot locks (`descriptor::host`), `LARP_COPY_MEMO` memoizes a list's
    // shadow lookups (`descriptor::host`),
    // `LARP_OPT_SKIP_UNTOUCHED_LISTS` skips submitting a title list given
    // back with nothing recorded (`host`), `LARP_SUBMIT_AHEAD` moves the
    // title's queue calls to a layer thread (`submitahead`), and
    // `LARP_ASYNC_CLOSE` hands a title list's native `Close` to a closer
    // thread (`host::closing`). An A/B of any of them keeps the warm manifest.
    "LARP_DESCRIPTOR_STRIPES",
    "LARP_COPY_MEMO",
    "LARP_OPT_SKIP_UNTOUCHED_LISTS",
    "LARP_SUBMIT_AHEAD",
    "LARP_ASYNC_CLOSE",
    // Audio: the APU heap's lock and the titles' own audio counters and haptics
    // routing. Nothing here is described.
    "LARP_AUDIO_LOCK",
    // The pass-name line and the alias pool: what is printed, and where host
    // memory for it is shared. Neither is in a blob's kind, root signature, code
    // or state text.
    "LARP_PASS_COUNTS",
    "LARP_PASS_NAME",
    "LARP_ALIAS_SHARE",
    "LARP_AUDIO_DEADLINE",
    "LARP_DS_HAPTICS",
    "LARP_HAPTICS_GAIN_DB",
    "LARP_HAPTICS_LOG",
    "LARP_PAD_EFFECTS_LOG",
    // Paths and names the launcher owns: where the cache, the data and NGX's
    // models are, and what the run's log is called. The blobs' own folder is
    // already the identity's first part ([`Parts::dir`]).
    "LARP_CACHE_DIR",
    "LARP_DATA_DIR",
    "LARP_DLSS_PATH",
    "LARP_RUN_NAME",
    // Diagnostics, capture, recording and the checks: crash and Aftermath
    // dumps, the frame and target captures, the pass recorder, the oracle
    // checks, thread stacks, the audio logs, PIX and the debug layer's
    // switches. Every one prints, counts, dumps or names; none describes a
    // pipeline.
    "LARP_AFTERMATH",
    "LARP_AFTERMATH_PATH",
    "LARP_ALIAS_POOL_DUMP",
    "LARP_ASK_WHY",
    "LARP_CAPTURE",
    "LARP_CAPTURE_FRAMES",
    "LARP_CAPTURE_WORLD",
    "LARP_CAPTURE_WORLD_EVERY",
    "LARP_D3D12_DEBUG",
    "LARP_D3D12_DRED",
    "LARP_D3D12_GBV",
    "LARP_DSTORAGE_CACHE_CHECK",
    "LARP_DUMP_DRAW_BYTES",
    "LARP_DUMP_TARGETS",
    "LARP_DXIL",
    "LARP_FEED_DROP",
    "LARP_GPU_TIMING",
    "LARP_GUARD_HOT",
    "LARP_HEAP_CHECK",
    "LARP_KEPT_CHECK",
    "LARP_NAME_OBJECTS",
    "LARP_NOTE_BUFFERS",
    "LARP_PIX",
    "LARP_PIX_MARKERS",
    "LARP_RECORD",
    "LARP_RECORD_BACKLOG_MB",
    "LARP_RECORD_CHUNK_MB",
    "LARP_RECORD_CONSTANTS",
    "LARP_RECORD_COPIES",
    "LARP_RECORD_CROP",
    "LARP_RECORD_DEPTH",
    "LARP_RECORD_FIRST",
    "LARP_RECORD_FLASH",
    "LARP_RECORD_POOL_MB",
    "LARP_RECORD_RING_MB",
    "LARP_RECORD_TOGGLE_GB",
    "LARP_SHADER_NAMES",
    "LARP_STACKS",
    "LARP_STACKS_AT_KILL",
    "LARP_STREAMED_FINAL_CHECK",
    "LARP_VOICE_LOG",
    "LARP_WARP",
    "LARP_WATCH_PICKS",
    "LARP_WCHEAP_FINAL_CHECK",
    "LARP_WRITERS",
    "LARP_XMA_DUMP",
    "LARP_XMA_PRIORITY",
    // Host-runtime knobs of the allocator, descriptor tables, queues, view
    // creation, ray tracing's buffers, texture decode and the device's
    // capability refusal: they choose where bytes and handles live, how they
    // are decoded or whether a path runs, never what a pipeline is described
    // as.
    "LARP_ALIAS_DIRECT",
    "LARP_ALLOW_NO_RT",
    "LARP_BCPACK_OLD_BC7",
    "LARP_BYTE_VIEWS",
    "LARP_CARD_BUFFERS_PLACED",
    "LARP_CARD_SPLIT",
    "LARP_COPY_WAIT_SMART",
    "LARP_DENORMALS",
    "LARP_EVEN_PACING",
    "LARP_FAST_HEAP_TABLES",
    "LARP_FRAME_SPIN_US",
    "LARP_HEAP_COALESCE",
    "LARP_HEAP_LINE",
    "LARP_HEAP_SMALL_MAX",
    "LARP_MEMORY_ORPHANS",
    "LARP_ONE_QUEUE",
    "LARP_TITLE_PRIORITY_MAX",
    "LARP_OPT_COPY_BATCH",
    "LARP_OPT_LIST_REUSE",
    "LARP_OPT_RELEASE_HELD",
    "LARP_OPT_VIEW_MIRROR",
    "LARP_OWNERLESS_VIEWS",
    "LARP_REFLEX_SLEEP",
    "LARP_RESIDENCY_PRIORITY",
    "LARP_RT_POSITIONS_MB",
    "LARP_RT_WHOLE",
    // Barrier scoping changes command recording, not a pipeline description.
    "LARP_SCOPED_COPY_BARRIER",
    "LARP_TEXTURE_AT_CACHE",
    "LARP_WINE_NO_SPARSE",
    "LARP_ZEROED_HEAPS",
    "LARP_ZEROED_HEAP_MB",
    // Presentation's other names: HDR10 output, the window's borderless and
    // tearing modes, the theme and the overlay's parts, the upscalers' and
    // frame generation's own settings (the launcher's A/B arms, like
    // `LARP_UPSCALER`), and the settings menu's picture rows (`larp-game`'s
    // `SETTINGS`, `larp-hle`'s settings).
    "LARP_BORDERLESS_COMPOSED",
    "LARP_BORDERLESS_EXACT",
    "LARP_CVV",
    "LARP_DARK_TITLE",
    "LARP_DLSS_JITTER",
    "LARP_DLSS_LOG",
    "LARP_DLSS_PRESET",
    "LARP_EXPERIMENTAL_VIRTUAL_HUD",
    "LARP_EXPOSURE",
    "LARP_FG_HUDLESS",
    "LARP_FG_PACE_MADE",
    "LARP_FIRST_PERSON",
    "LARP_FSR_AUTO_EXPOSURE",
    "LARP_FSR_PRE_EXPOSURE",
    "LARP_HDR",
    "LARP_HDR_MAX_NITS",
    "LARP_HDR_PAPER_WHITE",
    "LARP_HUD_PLACEMENT",
    "LARP_HUD_SCALE",
    "LARP_LANGUAGE",
    "LARP_MVFG_OFF",
    "LARP_NATIVE_OUTPUT",
    "LARP_NATIVE_SIZE",
    "LARP_NO_TEARING",
    "LARP_SHARPENING",
    "LARP_SL_BUFFERS",
    "LARP_STREAMLINE_LOG",
    "LARP_STREAMLINE_VERIFY",
    "LARP_TEXTURE_DETAIL",
    // The layer's emulation of the console's software: input (`controls.ini`'s
    // rows, the DualSense options, mouse and camera modes), movie skipping,
    // audio priority, the relaunch handle, thread placement, waits, the
    // trainer's page and what the title is told its own memory is.
    "LARP_ADS_SENS",
    "LARP_CORES",
    "LARP_DS_TOUCHPAD",
    "LARP_DS_TRIGGER_RUMBLE",
    "LARP_DUALSENSE",
    "LARP_FLIGHT_MOUSE",
    "LARP_IME_DETACH",
    "LARP_KEYBOARD_DRIVING",
    "LARP_LMB_MELEE",
    "LARP_MAP_DRAG_INVERT",
    "LARP_MAP_DRAG_SENS",
    "LARP_MAP_MOUSE",
    "LARP_MAP_WHEEL_INVERT",
    "LARP_MOUSE_CAMERA",
    "LARP_MOUSE_CAMERA_SENS",
    "LARP_RELAUNCHED_FROM",
    "LARP_SKIP_BINK",
    "LARP_SKIP_INTRO",
    "LARP_SKIP_NULL_CHAIN",
    "LARP_SKIP_NULL_VTABLE",
    "LARP_SKIP_SMALL_WRITE",
    "LARP_STICK_DRAG_RANGE",
    "LARP_TITLE_MEMORY",
    "LARP_TRAINER",
    "LARP_WAIT_SPIN_US",
    "LARP_WALK_KEY",
    "LARP_WALK_SCALE",
    // Paths: the title's dump, the upscalers' and Streamline's folders, the
    // input library and script, and the controls' file.
    "LARP_CONTROLS_INI",
    "LARP_DITTOSR_PATH",
    "LARP_FSR_PATH",
    "LARP_GAME_DIR",
    "LARP_INPUT_SCRIPT",
    "LARP_SDL_PATH",
    "LARP_STREAMLINE_DIR",
    // Which creations are passed over, not how a creation is described: the
    // AMD glass prepass workaround, the leave-out list and the skip list.
    "LARP_AMD_GLASS_PREPASS",
    "LARP_LEAVE_OUT",
    "LARP_SKIP_PIPELINES",
    // Scoped per program by the translated code and the rules digest
    // (`larp_shader::emit::rules_for`), not a description input of every pipeline.
    "LARP_WIDE_JOINS_ANY_GROUP",
    // Inert in this tree (`shader_d2()` is constant false): the translation
    // settings hash the effective state, which is always off, so the raw value
    // changes nothing and the identity stays the off state's identity.
    "LARP_SHADER_D2",
    // Effective state (`mesh_exact()`): each mode (`report`, `verify`, `1`) is
    // its own translation key; an unsupported value (`live`, anything else)
    // keys as off, so the raw value changes nothing.
    "LARP_MESH_EXACT",
];
/// Nor do those with these prefixes: the preload run's own knobs, the log's,
/// and the launcher's host-side configuration — `LARP_LINUX_*` is read by
/// `linux/run.sh` before the layer starts and never reaches it.
const RUNTIME_ONLY_PREFIXES: &[&str] = &["LARP_PRELOAD_", "LARP_LOG_", "LARP_LINUX_"];

/// The names our launchers export or the crates read that DO change what a
/// pipeline is described as, each with the reason it does: they stay in the
/// identity, and this is the only way one may
/// (`every_switch_our_launchers_export_is_classified`,
/// `every_switch_the_crates_read_is_classified`).
const DESCRIPTION_INPUTS: &[(&str, &str)] = &[
    (
        "LARP_SHADER_REPLACE",
        "the folder of replacement shaders a translation takes; a replacement's bytes are a name's `code` part",
    ),
    (
        "LARP_NVIDIA_SHADOW_REPLACE",
        "which replacement variant a shadow shader takes (`1`/`o3`/`od`/`skip`); the replacement is a name's `code` part",
    ),
    (
        "LARP_SHADOW_PS_PROBE",
        "whether the measurement-only replacement for pixel `4a399c417a239bc8` is selected; the replacement is a name's `code` part",
    ),
    (
        "LARP_RETIRED_RAY_WALKS",
        "whether the seven ray-walking replacements upstream larp-amd 4.7.4 retired are left out (the translator's own code runs instead); the code is a name's `code` part",
    ),
    (
        "LARP_RQ_GUARDS",
        "whether the guarded variants of the two ray-walking replacements (`3592426e3e9142d8`, `b58eb3ca6ee46427`, `rq-guards/`) are selected; the replacement is a name's `code` part",
    ),
    (
        "LARP_PIPELINE_BLOBS",
        "the blobs' own switch: off, no pipeline is read by or written to its blob, so a run with it off cannot share a manifest made with it on",
    ),
    (
        "LARP_AMD_SPLIT_JOINS",
        "the translator's form for a join after a per-lane skip on a Windows AMD host; in `larp_shader::SWITCHES`, and the two forms are different code",
    ),
    (
        "LARP_LOOP_REPORT",
        "the translator's store of a loop stopped by the limit; it changes the translation and is in `larp_shader::SWITCHES`",
    ),
    (
        "LARP_MESH_EDGE_FLAGS",
        "how the translator reads a mesh primitive's corner index (with its edge flag or not); in `larp_shader::SWITCHES`, and the code differs",
    ),
    (
        "LARP_NO_LIVE_QUADS",
        "whether the translator lets a killed lane leave at the kill; in `larp_shader::SWITCHES`, and the code differs",
    ),
    (
        "LARP_SHADER_LOOP_LIMIT",
        "the translated loop's iteration limit, part of the translation; hashed by the translation settings (`larp_shader::SWITCHES`)",
    ),
    (
        "LARP_SHADER_OPT",
        "the clean-up passes over a translated program, part of the translation; hashed by the translation settings (`larp_shader::SWITCHES`)",
    ),
    (
        "LARP_COHERENT_VIEWS",
        "the translator's globally coherent UAV handles across `s_barrier`, part of the translation; in `larp_shader::SWITCHES`, and the two forms are different code",
    ),
    (
        "LARP_HOST_FLOAT",
        "the translator's host float fast-paths (bit 0 FMax/FMin, bit 1 legacy_mul with one never-zero factor, bit 2 med3 clamp, bit 3 plain-product legacy_mul, bit 4 drops the f16 NaN arm), part of the translation; in `larp_shader::SWITCHES`, and the resolved bits are hashed by the translation settings and the shader cache",
    ),
    (
        "LARP_HOST_NATIVE16",
        "whether native SM 6.2 16-bit float lowering is in use (`larp_shader::emit::native_f16()`: `LARP_SHADER_OPT` bit 1024 and the host device passed the startup check); in `larp_shader::SWITCHES`, and the resolved state is hashed by the translation settings and the shader cache",
    ),
    (
        "LARP_REFUSED_WRITE_REPORT",
        "a diagnostics build's counter for heap stores and atomics a refusal guard would drop; it adds the counting atomic to the emitted program, so the translated code differs",
    ),
    (
        "LARP_FG_BACKEND",
        "which frame-generation backend's pipelines are made: a settings-menu start option a pipeline of the layer's depends on (`larp-hle`'s `STARTS` and its `IN_THE_IDENTITY`)",
    ),
    (
        "LARP_MFG_UNLOCKER",
        "whether the frame-generation unlocker's pipelines are made: a settings-menu start option a pipeline of the layer's depends on (`larp-hle`'s `STARTS` and its `IN_THE_IDENTITY`)",
    ),
];

/// `LARP_WARM_MANIFEST`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Off,
    On,
    Verify,
}

/// The words `LARP_WARM_MANIFEST` takes.
const WORDS: [&str; 9] = ["0", "off", "false", "no", "1", "on", "true", "yes", "verify"];

/// `LARP_WARM_MANIFEST`'s mode: on unless an off word or `verify`; a value
/// that is none of [`WORDS`] warns (`larp_core::switch::word_in`) and is on.
fn parse_mode(value: Option<&OsStr>) -> Mode {
    match larp_core::switch::word_in("LARP_WARM_MANIFEST", value, &WORDS) {
        Some("0" | "off" | "false" | "no") => Mode::Off,
        Some("verify") => Mode::Verify,
        _ => Mode::On,
    }
}

/// What `Pending::make` does with a pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Warm {
    /// Describes and makes it as without a manifest (`blobs::unless_on_disk`).
    Normal,
    /// Passes it over: its blob is on disk under the name the manifest has.
    Skip,
    /// Describes it as without a manifest and checks the name against it.
    Verify,
}

/// What `Pending::make` does with a pipeline made only for its blob
/// (`warming`), given whether the manifest has a name for it (`listed`) and
/// whether a blob of that name is on disk.
pub(crate) fn warm_decision(mode: Mode, warming: bool, listed: bool, on_disk: bool) -> Warm {
    if !warming || !listed || !on_disk {
        return Warm::Normal;
    }
    match mode {
        Mode::Off => Warm::Normal,
        Mode::On => Warm::Skip,
        Mode::Verify => Warm::Verify,
    }
}

/// Pipelines passed over by the manifest, and entries `verify` found wrong.
pub(crate) static SKIPPED: AtomicU64 = AtomicU64::new(0);
pub(crate) static MISMATCHED: AtomicU64 = AtomicU64::new(0);

type Entries = HashMap<[u8; 16], [u8; 16]>;

struct Loaded {
    mode: Mode,
    path: PathBuf,
    identity: [u8; IDENTITY],
    state: Mutex<State>,
}

struct State {
    entries: Entries,
    /// Changed since the file was read or written.
    dirty: bool,
}

static MANIFEST: OnceLock<Loaded> = OnceLock::new();
/// One save at a time, in the order their contents were taken.
static FLUSHING: Mutex<()> = Mutex::new(());

fn state(loaded: &Loaded) -> std::sync::MutexGuard<'_, State> {
    loaded.state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the manifest of this build, if it is on (`make::listed`, before
/// the listed pipelines are queued; until then every pipeline is made as
/// without one). Hashes the executable, on the calling thread.
pub(crate) fn load() {
    if MANIFEST.get().is_some() {
        return;
    }
    let mode = parse_mode(std::env::var_os("LARP_WARM_MANIFEST").as_deref());
    if mode == Mode::Off {
        tracing::info!("pipeline warm manifest: off (LARP_WARM_MANIFEST)");
        return;
    }
    let Some(dir) = super::blobs::entries_dir() else {
        tracing::debug!("pipeline warm manifest: off, the pipelines' blobs are not kept on disk");
        return;
    };
    let began = std::time::Instant::now();
    let Some(identity) = identity_now(dir) else { return };
    let path = identity_path(dir, &identity);
    let disk = load_from_dir(dir, &identity);
    let entries = disk.entries;
    let source = disk.source;
    let count = entries.len();
    // Migrate non-empty legacy single-file manifests into their per-identity
    // file on the next flush, without clobbering the legacy file.
    let dirty = source == DiskSource::Legacy && count > 0;
    let loaded = Loaded { mode, path, identity, state: Mutex::new(State { entries, dirty }) };
    if MANIFEST.set(loaded).is_err() {
        return;
    }
    let ms = began.elapsed().as_millis() as u64;
    let word = identity_word(&identity);
    if count > 0 {
        tracing::info!(entries = count, identity = %word, ?mode, ms, "pipeline warm manifest: loaded, pipelines with a blob on disk are passed over undescribed");
    } else if source == DiskSource::Stale {
        // Every pipeline is then described again (a minute or more): say
        // so where a release build's log shows it.
        tracing::info!(
            ?mode,
            ms,
            "pipeline warm manifest: none for this build, driver or settings; other identities' manifests kept, writing a new one"
        );
    } else {
        tracing::debug!(file = source.label(), ?mode, ms, "pipeline warm manifest: no entries");
    }
}

/// The identity's first 16 hex digits: enough for two runs' lines to be held
/// against each other, and short enough to read out of a log.
fn identity_word(identity: &[u8; IDENTITY]) -> String {
    identity[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The mode of a loaded manifest; [`Mode::Off`] without one.
pub(crate) fn mode() -> Mode {
    MANIFEST.get().map_or(Mode::Off, |loaded| loaded.mode)
}

/// The blob's name the manifest has for the title pipeline with `key`.
pub(crate) fn expected(key: &str) -> Option<String> {
    let loaded = MANIFEST.get()?;
    let key = hex16(key)?;
    let name = *state(loaded).entries.get(&key)?;
    Some(to_hex(&name))
}

/// The title pipeline with `key` was made, loaded or passed over under the
/// blob's name `name` (`blobs::take_last_name`). A key or name that is not
/// 32 lower-case hex digits is not kept. A name that holds this run's own
/// static sampler places (`run_own`, `super::samplers::take_run_own`) is not
/// kept either, and drops the key's entry: a later run never reads that blob,
/// and would pass the pipeline over for an older one of another name.
pub(crate) fn note(key: &str, name: Option<String>, run_own: bool) {
    let Some(loaded) = MANIFEST.get() else { return };
    let mut state = state(loaded);
    if described_into(&mut state.entries, key, name.as_deref(), run_own) {
        state.dirty = true;
    }
}

/// [`note`] in `entries`; whether that changed them.
fn described_into(entries: &mut Entries, key: &str, name: Option<&str>, run_own: bool) -> bool {
    if run_own {
        return hex16(key).is_some_and(|key| entries.remove(&key).is_some());
    }
    name.is_some_and(|name| note_into(entries, key, name))
}

/// Puts `key`'s `name` in `entries`; whether that changed them.
fn note_into(entries: &mut Entries, key: &str, name: &str) -> bool {
    let (Some(key), Some(name)) = (hex16(key), hex16(name)) else { return false };
    entries.insert(key, name) != Some(name)
}

/// Drops the entry of the title pipeline with `key`.
pub(crate) fn forget(key: &str) {
    let (Some(loaded), Some(key)) = (MANIFEST.get(), hex16(key)) else { return };
    let mut state = state(loaded);
    if state.entries.remove(&key).is_some() {
        state.dirty = true;
    }
}

/// `verify`: whether the name the pipeline with `key` was described under
/// (`actual`) is the one the manifest has; a mismatch is counted and said.
pub(crate) fn verified(key: &str, expected: &str, actual: Option<&str>) -> bool {
    if actual == Some(expected) {
        return true;
    }
    let n = MISMATCHED.fetch_add(1, Ordering::Relaxed);
    if n < 16 {
        tracing::warn!(
            pipeline = key,
            expected,
            actual = actual.unwrap_or("none"),
            "pipeline warm manifest: an entry names another blob than the pipeline's (LARP_WARM_MANIFEST=verify), it is replaced"
        );
    }
    false
}

/// Writes the manifest if it changed (`blobs::save_created`): the number of
/// entries written, `None` without a manifest or a change. A failed write
/// is tried again at the next save.
pub(crate) fn flush() -> Option<io::Result<usize>> {
    flush_loaded(MANIFEST.get()?, MAX_MANIFESTS)
}

fn save_to_path(
    path: &Path,
    identity: &[u8; IDENTITY],
    entries: Vec<([u8; 16], [u8; 16])>,
    max_kept: usize,
) -> io::Result<()> {
    let bytes = encode(identity, entries);
    write_whole(path, &bytes)?;
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        prune_manifests(dir, path, max_kept);
    }
    Ok(())
}

fn flush_loaded(loaded: &Loaded, max_kept: usize) -> Option<io::Result<usize>> {
    let _one = FLUSHING.lock().unwrap_or_else(|e| e.into_inner());
    let entries: Vec<([u8; 16], [u8; 16])> = {
        let mut state = state(loaded);
        if !state.dirty {
            return None;
        }
        state.dirty = false;
        state.entries.iter().map(|(k, v)| (*k, *v)).collect()
    };
    let count = entries.len();
    match save_to_path(&loaded.path, &loaded.identity, entries, max_kept) {
        Ok(()) => {
            tracing::debug!(
                entries = count,
                skipped = SKIPPED.load(Ordering::Relaxed),
                mismatched = MISMATCHED.load(Ordering::Relaxed),
                "pipeline warm manifest: written"
            );
            Some(Ok(count))
        }
        Err(e) => {
            state(loaded).dirty = true;
            Some(Err(e))
        }
    }
}

/// The file's entries, if it is a manifest of `identity`.
fn decode(bytes: &[u8], identity: &[u8; IDENTITY]) -> Option<Entries> {
    if bytes.len() < HEADER || &bytes[..MAGIC.len()] != MAGIC || bytes[MAGIC.len()..HEADER] != identity[..] {
        return None;
    }
    let mut entries = Entries::new();
    // `chunks_exact` leaves a torn last record out.
    for record in bytes[HEADER..].chunks_exact(RECORD) {
        let (key, name) = record.split_at(16);
        if let (Ok(key), Ok(name)) = (key.try_into(), name.try_into()) {
            entries.insert(key, name);
        }
    }
    Some(entries)
}

/// The file of `entries` (in sorted order, so that one content is one file).
fn encode(identity: &[u8; IDENTITY], mut entries: Vec<([u8; 16], [u8; 16])>) -> Vec<u8> {
    entries.sort_unstable();
    let mut bytes = Vec::with_capacity(HEADER + entries.len() * RECORD);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(identity);
    for (key, name) in entries {
        bytes.extend_from_slice(&key);
        bytes.extend_from_slice(&name);
    }
    bytes
}

/// Writes `bytes` to a temporary name beside `path`, renamed over it when
/// whole: the file under `path` is always a whole one.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let base = path.file_name().and_then(|n| n.to_str()).unwrap_or(FILE);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!("{base}.{}.{seq}.tmp", std::process::id()));
    let written = File::create(&tmp)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_data()
        })
        .and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// 32 lower-case hex digits as 16 bytes; `None` for anything else.
fn hex16(text: &str) -> Option<[u8; 16]> {
    let digits = text.as_bytes();
    if digits.len() != 32 {
        return None;
    }
    let nibble = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let mut bytes = [0u8; 16];
    for (byte, pair) in bytes.iter_mut().zip(digits.chunks_exact(2)) {
        *byte = (nibble(pair[0])? << 4) | nibble(pair[1])?;
    }
    Some(bytes)
}

fn to_hex(bytes: &[u8; 16]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(32), |mut text, b| {
        let _ = write!(text, "{b:02x}");
        text
    })
}

/// What a blob's name follows from, beyond the title pipeline's key.
#[derive(Clone)]
struct Parts {
    /// The blobs' folder (adapter, driver and PIX mode, or vkd3d-proton's host).
    dir: Vec<u8>,
    /// The executable's hash: the translator, the host's description of a
    /// pipeline and every other compiled part.
    exe: [u8; 32],
    /// The translation's settings ([`translation_settings`]); its sources
    /// and the package version are in [`Parts::exe`].
    translation: [u8; 32],
    diagnostics: bool,
    /// The shader replacements (`crate::shader_replace::identity`).
    replacements: [u8; 32],
    /// The NVIDIA driver's version and whether the GPU is a Blackwell
    /// (they choose a replacement's variant).
    driver: Option<u32>,
    blackwell: bool,
    /// What the static samplers' places in a name are this run
    /// (`super::samplers::identity`): the list's, none, or this run's own.
    samplers: &'static [u8],
    /// The loaded D3D12 runtime's modules: path, size and time.
    modules: [Vec<u8>; 2],
    /// The `LARP_` and `VKD3D_` variables that may change a description.
    env: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Parts {
    fn identity(&self) -> [u8; IDENTITY] {
        let mut hash = blake3::Hasher::new();
        let mut part = |bytes: &[u8]| {
            hash.update(&(bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        };
        part(VERSION);
        part(&self.dir);
        part(&self.exe);
        part(&self.translation);
        part(&[u8::from(self.diagnostics)]);
        part(&self.replacements);
        let mut driver = vec![u8::from(self.driver.is_some())];
        driver.extend_from_slice(&self.driver.unwrap_or(0).to_le_bytes());
        driver.push(u8::from(self.blackwell));
        part(&driver);
        part(self.samplers);
        for module in &self.modules {
            part(module);
        }
        part(&(self.env.len() as u64).to_le_bytes());
        for (key, value) in &self.env {
            part(key);
            part(value);
        }
        *hash.finalize().as_bytes()
    }
}

/// This run's identity, `None` (no manifest) if the executable cannot be read.
fn identity_now(dir: &Path) -> Option<[u8; IDENTITY]> {
    // The ledger's other side, said once per load: a name asserted a
    // description input must not be one the identity leaves out. The test says
    // so too; this is the same claim checked in a real run — and it is what
    // reads `DESCRIPTION_INPUTS` outside the tests, where the list would
    // otherwise be data no code consults.
    debug_assert!(
        DESCRIPTION_INPUTS.iter().all(|(input, _)| affects_blobs(OsStr::new(input))),
        "DESCRIPTION_INPUTS names a switch the identity leaves out"
    );
    let exe = match exe_hash() {
        Ok(exe) => exe,
        Err(e) => {
            tracing::warn!(error = %e, "pipeline warm manifest: off, the executable cannot be read");
            return None;
        }
    };
    let host = crate::host::host();
    let parts = Parts {
        dir: dir.as_os_str().as_encoded_bytes().to_vec(),
        exe,
        translation: translation_settings(),
        diagnostics: cfg!(feature = "diagnostics"),
        replacements: crate::shader_replace::identity(),
        driver: host.and_then(|h| h.nvidia_driver_version()),
        blackwell: host.is_some_and(|h| h.is_nvidia_blackwell()),
        // After the host is made: its device primes the samplers.
        samplers: super::samplers::identity(),
        modules: [module("d3d12.dll"), module("D3D12Core.dll")],
        env: blob_env(std::env::vars_os()),
    };
    Some(parts.identity())
}

/// The settings a translation runs with, as the shader cache's identity
/// takes them in: `build` in `crate::shader_cache` hashes the translator's
/// sources (`larp_shader::sources`), its own source, the package version,
/// the loop limit (`larp_shader::emit::loop_limit`), the view heap's null
/// slot (`view_heap_limit`) and the end of the title's slots there
/// (`view_title_limit`), whether the host runs waves of 32 (`host_uses_wave32`),
/// whether a descriptor joined after a per-lane skip is kept per lane
/// (`split_joins_per_lane`), the host's float lowering mode
/// (`host_float_bits`), every switch a translation reads
/// (`larp_shader::SWITCHES`) and the clean-up passes (`shader_opt`). This
/// hashes the same settings, by the same accessors, the switches by name
/// whatever their prefix, so none is left to [`blob_env`]; the sources, that
/// file and the package version are in the executable's hash
/// ([`Parts::exe`]). Not `build`'s hash itself: that file is left as it is.
/// An input added to `build` is to be added here.
fn translation_settings() -> [u8; 32] {
    translation_settings_for(larp_shader::emit::host_float_bits())
}

/// [`translation_settings`], with the host's float bits given so a test can
/// prove they change the identity.
fn translation_settings_for(float_bits: u32) -> [u8; 32] {
    let mut hash = blake3::Hasher::new();
    hash.update(&larp_shader::emit::loop_limit().to_le_bytes());
    // The view heap's limits follow from the host's regions, known once
    // they are probed (as the shader cache's identity probes them).
    crate::descriptor::host::probe_view_limit();
    hash.update(&larp_shader::emit::view_heap_limit().to_le_bytes());
    hash.update(&larp_shader::emit::view_title_limit().to_le_bytes());
    hash.update(&[u8::from(larp_shader::emit::host_uses_wave32())]);
    // (the host's join form: the Windows AMD bit is no switch, so it is named here)
    hash.update(&[u8::from(larp_shader::emit::split_joins_per_lane())]);
    // `LARP_HOST_FLOAT`: the shader cache hashes it too, so a warm entry made
    // under another mode must not be reused.
    hash.update(&float_bits.to_le_bytes());
    // Whether native SM 6.2 16-bit float code is in use: the device probe's
    // answer is no environment variable, so it is named here.
    hash.update(&[u8::from(larp_shader::emit::native_f16())]);
    // Whether the opt-in D2 mesh fence pruning is in use: `shader_d2()` is
    // constant false in this tree (the ported half cannot fire on the title's
    // mesh barriers and the widening half is not ported), hashed as the
    // effective state so the off state's identity is kept and `LARP_SHADER_D2`
    // does not re-key the warm manifest.
    hash.update(&[u8::from(larp_shader::emit::shader_d2())]);
    // The effective `LARP_MESH_EXACT` mode (`0`, `report`, `verify`, `1`),
    // hashed by name: an unsupported value (`live`, anything else) keys as off.
    let mesh = larp_shader::emit::mesh_exact();
    hash.update(mesh.name().as_bytes());
    hash.update(&[0]);
    hash.update(&larp_shader::emit::shader_opt().to_le_bytes());
    hash.update(&(larp_shader::SWITCHES.len() as u64).to_le_bytes());
    for name in larp_shader::SWITCHES {
        hash.update(&(name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        if matches!(
            *name,
            "LARP_WIDE_JOINS_ANY_GROUP" | "LARP_SHADER_D2" | "LARP_HOST_NATIVE16" | "LARP_MESH_EXACT"
        ) {
            // Scoped per program by the translated code and the rules digest
            // (`emit::rules_for`), or hashed above as the effective state
            // (`native_f16()`, `shader_d2()`, `mesh_exact()`): the raw value
            // is left out here.
            hash.update(&[0]);
            continue;
        }
        match std::env::var_os(name) {
            Some(value) => {
                let value = value.as_encoded_bytes();
                hash.update(&[1]);
                hash.update(&(value.len() as u64).to_le_bytes());
                hash.update(value);
            }
            None => {
                hash.update(&[0]);
            }
        }
    }
    *hash.finalize().as_bytes()
}

fn exe_hash() -> io::Result<[u8; 32]> {
    let file = File::open(std::env::current_exe()?)?;
    let mut hash = blake3::Hasher::new();
    hash.update_reader(file)?;
    Ok(*hash.finalize().as_bytes())
}

/// The loaded module `name`: its path, size and modification time, or that
/// it is not loaded.
fn module(name: &str) -> Vec<u8> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
    const ROOM: usize = 32_768;
    let mut out = name.as_bytes().to_vec();
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a terminated name; no reference is taken.
    let handle = unsafe { GetModuleHandleW(wide.as_ptr()) };
    if handle.is_null() {
        out.extend_from_slice(b": not loaded");
        return out;
    }
    let mut path = vec![0u16; ROOM];
    // SAFETY: a module's handle and a buffer of the length given.
    let length = unsafe { GetModuleFileNameW(handle, path.as_mut_ptr(), ROOM as u32) } as usize;
    // The whole buffer: a path cut short.
    let Some(path) = path.get(..length).filter(|p| !p.is_empty() && p.len() < ROOM) else {
        out.extend_from_slice(b": no path");
        return out;
    };
    let path = PathBuf::from(OsString::from_wide(path));
    out.extend_from_slice(b": ");
    out.extend_from_slice(path.as_os_str().as_encoded_bytes());
    match std::fs::metadata(&path) {
        Ok(meta) => {
            out.extend_from_slice(&meta.len().to_le_bytes());
            let time = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            out.extend_from_slice(&time.map_or(0, |t| t.as_nanos()).to_le_bytes());
        }
        Err(e) => out.extend_from_slice(format!(" unreadable {:?}", e.kind()).as_bytes()),
    }
    out
}

/// Whether the (upper-case) variable `key` changes nothing a blob's name
/// follows from.
fn runtime_only(key: &str) -> bool {
    RUNTIME_ONLY.contains(&key) || RUNTIME_ONLY_PREFIXES.iter().any(|prefix| key.starts_with(prefix))
}

/// Whether the variable `key` may change what a pipeline is described as.
pub(super) fn affects_blobs(key: &OsStr) -> bool {
    let key = key.to_string_lossy().to_ascii_uppercase();
    (key.starts_with("LARP_") || key.starts_with("VKD3D_")) && !runtime_only(&key)
}

/// Those of `vars` that [`affects_blobs`], sorted by name and value.
fn blob_env(vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut env: Vec<_> = vars
        .filter(|(key, _)| affects_blobs(key))
        .map(|(key, value)| (key.as_encoded_bytes().to_vec(), value.as_encoded_bytes().to_vec()))
        .collect();
    env.sort();
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts() -> Parts {
        Parts {
            dir: b"C:/cache/pipelines/blobs-windows-v1-x".to_vec(),
            exe: [1; 32],
            translation: [2; 32],
            diagnostics: false,
            replacements: [3; 32],
            driver: Some(61664),
            blackwell: false,
            samplers: b"title places",
            modules: [b"d3d12.dll: C:/w/d3d12.dll".to_vec(), b"D3D12Core.dll: not loaded".to_vec()],
            env: vec![(b"LARP_X".to_vec(), b"1".to_vec())],
        }
    }

    #[test]
    fn every_part_changes_the_identity() {
        type Flip = fn(&mut Parts);
        let flips: [(&str, Flip); 15] = [
            ("dir", |p| p.dir.push(b'2')),
            ("exe", |p| p.exe[31] ^= 1),
            ("translation settings", |p| p.translation[0] ^= 1),
            ("diagnostics", |p| p.diagnostics = true),
            ("replacements", |p| p.replacements[5] ^= 1),
            ("driver version", |p| p.driver = Some(61665)),
            ("driver unknown", |p| p.driver = None),
            ("blackwell", |p| p.blackwell = true),
            // The static samplers' places: a refused list, or no order kept.
            ("samplers refused", |p| p.samplers = b"this run's places"),
            ("samplers unordered", |p| p.samplers = b"unordered"),
            ("d3d12", |p| p.modules[0].push(b'!')),
            ("d3d12core", |p| p.modules[1] = b"D3D12Core.dll: C:/w/D3D12Core.dll".to_vec()),
            ("env value", |p| p.env[0].1 = b"2".to_vec()),
            ("env added", |p| p.env.push((b"VKD3D_CONFIG".to_vec(), b"fault".to_vec()))),
            // Length prefixes: moving a byte between parts is a change.
            ("env split", |p| p.env[0] = (b"LARP_X1".to_vec(), Vec::new())),
        ];
        let base = parts().identity();
        assert_eq!(base, parts().identity(), "deterministic");
        let mut seen = std::collections::HashSet::from([base]);
        for (name, flip) in flips {
            let mut p = parts();
            flip(&mut p);
            assert!(seen.insert(p.identity()), "{name} did not change the identity");
        }
    }

    const IDENTITY_PROBE: &str = "TEST_LARP_IDENTITY_PROBE";

    /// Child process probe for [`typed_identity_inputs_change_the_digest`]: prints
    /// the translation settings' digest for the environment it was started with.
    #[test]
    #[ignore = "started by typed_identity_inputs_change_the_digest in a fresh process"]
    fn translation_identity_probe() {
        if std::env::var_os(IDENTITY_PROBE).is_none() {
            return;
        }
        // No device in the probe: the view limits take their defaults in every run.
        assert!(crate::host::host_cell().set(None).is_ok());
        let native16 = std::env::var("TEST_LARP_PROBE_NATIVE16").unwrap_or_default() == "1";
        larp_shader::emit::set_host_native16(native16);
        let digest = translation_settings();
        println!("DIGEST:{}", digest.iter().map(|b| format!("{b:02x}")).collect::<String>());
    }

    fn identity_digest(switches: &[(&str, &str)], native16: bool) -> String {
        let mut cmd = std::process::Command::new(std::env::current_exe().expect("test binary"));
        cmd.args([
            "--exact",
            "pipeline::manifest::tests::translation_identity_probe",
            "--ignored",
            "--nocapture",
        ])
        .env(IDENTITY_PROBE, "1")
        .env("TEST_LARP_PROBE_NATIVE16", if native16 { "1" } else { "0" });
        for name in larp_shader::SWITCHES {
            cmd.env_remove(name);
        }
        for (name, value) in switches {
            cmd.env(name, value);
        }
        let out = cmd.output().expect("run the identity probe");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "identity probe failed: {stdout}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        stdout
            .lines()
            .find_map(|l| l.trim().strip_prefix("DIGEST:"))
            .unwrap_or_else(|| panic!("no digest in the probe's output: {stdout}"))
            .to_owned()
    }

    /// The typed cache states (`native_f16()`, `mesh_exact()`) and the opt mask enter
    /// the translation identity; deleting any of those inputs must fail this test.
    /// `shader_d2()` is constant false here (inert switch), so `LARP_SHADER_D2` must
    /// leave the identity unchanged: no re-key.
    #[test]
    fn typed_identity_inputs_change_the_digest() {
        let native16_off = identity_digest(&[("LARP_SHADER_OPT", "1151")], false);
        let native16_on = identity_digest(&[("LARP_SHADER_OPT", "1151")], true);
        assert_ne!(
            native16_off, native16_on,
            "native_f16() must enter the translation settings digest"
        );
        let default_mask = identity_digest(&[], false);
        assert_ne!(default_mask, native16_off, "LARP_SHADER_OPT is part of the digest");
        let d2_off = identity_digest(&[("LARP_SHADER_OPT", "127")], false);
        let d2_on = identity_digest(&[("LARP_SHADER_OPT", "127"), ("LARP_SHADER_D2", "1")], false);
        assert_eq!(
            d2_off, d2_on,
            "LARP_SHADER_D2 is inert here and must not re-key the translation settings digest"
        );
        let no_loads_off = identity_digest(&[("LARP_SHADER_OPT", "0")], false);
        let no_loads_on = identity_digest(&[("LARP_SHADER_OPT", "0"), ("LARP_SHADER_D2", "1")], false);
        assert_eq!(no_loads_off, no_loads_on, "D2 without LOADS has no effect on the identity");
        // `LARP_MESH_EXACT`: every effective mode (`report`, `verify`, `1`)
        // enters the identity as its own key; an unsupported value (`live`,
        // `yes`) keys as off (as unset), and the raw value is not in the
        // environment part either (RUNTIME_ONLY).
        let mesh_off = identity_digest(&[], false);
        let mesh_report = identity_digest(&[("LARP_MESH_EXACT", "report")], false);
        let mesh_verify = identity_digest(&[("LARP_MESH_EXACT", "verify")], false);
        let mesh_live = identity_digest(&[("LARP_MESH_EXACT", "1")], false);
        let mesh_on = identity_digest(&[("LARP_MESH_EXACT", "on")], false);
        assert_ne!(mesh_off, mesh_report, "mesh_exact() `report` must enter the translation settings digest");
        assert_ne!(mesh_report, mesh_verify, "mesh_exact() `verify` must be its own key");
        assert_ne!(mesh_off, mesh_live, "mesh_exact() `1` must enter the translation settings digest");
        assert_eq!(mesh_live, mesh_on, "`on` and `1` are the same mesh_exact mode");
        for unsupported in ["live", "yes"] {
            let value = identity_digest(&[("LARP_MESH_EXACT", unsupported)], false);
            assert_eq!(value, mesh_off, "LARP_MESH_EXACT={unsupported} keys as off in the identity");
        }
    }

    #[test]
    fn a_host_float_mode_changes_the_translation_identity() {
        // `shader_cache::build` hashes the same bits; a warm entry made under
        // one mode must not be reused under another.
        assert_ne!(translation_settings_for(0), translation_settings_for(1));
        assert_ne!(translation_settings_for(1), translation_settings_for(0b111));
        assert_ne!(translation_settings_for(0), translation_settings_for(0b1000));
        assert_ne!(translation_settings_for(0b111), translation_settings_for(0b1111));
        assert_ne!(translation_settings_for(0), translation_settings_for(0b1_0000));
        assert_ne!(translation_settings_for(0b1_0000), translation_settings_for(0b1_0111));
        assert_ne!(translation_settings_for(0b0_1111), translation_settings_for(0b1_1111));
        assert_ne!(translation_settings_for(0b1_0000), translation_settings_for(0b1_1000));
        assert_eq!(translation_settings_for(0b101), translation_settings_for(0b101));
        assert_eq!(translation_settings_for(0b1_1111), translation_settings_for(0b1_1111));
    }

    #[test]
    fn the_environment_leaves_out_runtime_knobs() {
        let vars = [
            "LARP_PRELOAD", "LARP_PRELOAD_FLUSH_S", "LARP_PRELOAD_THREADS", "LARP_KEEP_GRAPHICS_PIPELINES",
            "LARP_KEEP_DRAWN_PIPELINES", "LARP_KEEP_WORLD_LOAD", "LARP_KEEP_COMPUTE", "LARP_QUAD_PREWARM",
            "LARP_QUAD_VARIANT_WAIT",
            "LARP_PIPELINE_BLOBS_MEMORY_MB", "LARP_PIPELINE_WAIT_MS", "LARP_PIPELINE_HOLD_PRIORITY",
            "LARP_WORKER_STACK_MB", "LARP_LOG", "LARP_LOG_FILE", "LARP_CARD_TIMES", "LARP_HITCH_MS",
            "LARP_LOG_HITCH_DETAIL", "LARP_WARM_MANIFEST",
            "LARP_DSTORAGE_WORKERS", "LARP_DSTORAGE_PRIORITY", "LARP_DSTORAGE_COALESCE", "LARP_KEPT_MIPS_MB",
            "LARP_TEX_DEDUPE", "LARP_MEMORY_USED_MB", "LARP_MEMORY_LIMIT_MB", "LARP_FRAME_RATE",
            "LARP_COPY_SLAB", "LARP_FED_GPU_UPLOAD", "LARP_INPLACE_OBJECTS", "LARP_SCOPED_COPY_BARRIER",
            "LARP_UPSCALER", "LARP_RESOLUTION", "LARP_RUN_NAME", "LARP_LINUX_LOG", "larp_log", "PATH", "LARPX",
            "LARP_SHADER_REPLACE", "LARP_SHADER_SAVE", "VKD3D_CONFIG", "LARP_PRELOADX", "Larp_Pipeline_Blobs",
            "LARP_DESCRIPTOR_STRIPES", "LARP_COPY_MEMO", "LARP_OPT_SKIP_UNTOUCHED_LISTS", "LARP_INDIRECT_PARTS",
        ];
        let env = blob_env(vars.iter().rev().map(|k| (OsString::from(k), OsString::from("v"))));
        let names: Vec<&[u8]> = env.iter().map(|(k, _)| k.as_slice()).collect();
        assert_eq!(names, [&b"LARP_PRELOADX"[..], b"LARP_SHADER_REPLACE", b"Larp_Pipeline_Blobs", b"VKD3D_CONFIG"]);
    }

    #[test]
    fn changing_tracy_settings_reuses_the_warm_manifest() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for (key, value) in [
            ("LARP_TRACY_FINE", "1"),
            ("LARP_TRACY_WAIT", "10"),
            ("LARP_INPLACE_OBJECTS", "0"),
            ("LARP_INPLACE_OBJECTS", "1"),
            ("LARP_SCOPED_COPY_BARRIER", "0"),
            ("LARP_SCOPED_COPY_BARRIER", "1"),
            // The host-runtime knobs upstream covers in its own analogue of this
            // test: neither side of an A/B of them may invalidate the manifest.
            ("LARP_DESCRIPTOR_STRIPES", "0"),
            ("LARP_DESCRIPTOR_STRIPES", "1"),
            ("LARP_COPY_MEMO", "0"),
            ("LARP_COPY_MEMO", "1"),
            ("LARP_OPT_SKIP_UNTOUCHED_LISTS", "0"),
            ("LARP_OPT_SKIP_UNTOUCHED_LISTS", "1"),
            ("LARP_INDIRECT_PARTS", "4"),
            ("LARP_INDIRECT_PARTS", "6"),
        ] {
            let mut recording = base.clone();
            recording.env.extend(blob_env([(OsString::from(key), OsString::from(value))].into_iter()));
            let entries = decode(&bytes, &recording.identity())
                .unwrap_or_else(|| panic!("{key} invalidated the manifest"));
            assert_eq!(entries.get(&name(1)), Some(&name(2)));
        }
    }

    /// The settings menu's start options (the values `larp run` sets from
    /// the menu's file, `crates/larp-hle/src/settings/extra.rs`'s `STARTS`)
    /// change only the overlay, the presenter's window and input, so changing
    /// one in the menu keeps the warm manifest at the next start. A
    /// description input still changes the identity.
    #[test]
    fn settings_menu_start_options_keep_the_warm_manifest() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for (key, value) in [
            ("LARP_PERF_OVERLAY", "mini"),
            ("LARP_PERF_OVERLAY", "medium"),
            ("LARP_PANEL_SCALE", "150"),
            ("LARP_PANEL_CORNER", "bottom-right"),
            ("LARP_PANEL_OPACITY", "0"),
            ("LARP_PANEL_COLOR", "navy"),
            ("LARP_PANEL_SMALL_DETAIL", "0"),
            ("LARP_NO_ADVISOR", "1"),
            ("LARP_STRETCH", "1"),
            ("LARP_DISPLAY_MODE", "borderless"),
            ("LARP_DS_TRIGGERS", "0"),
            ("LARP_DS_TRIGGER_STRENGTH", "weak"),
            ("LARP_DS_LIGHTBAR", "red"),
            ("LARP_DS_HAPTICS", "0"),
            ("LARP_HAPTICS_GAIN_DB", "10"),
            ("LARP_CONTROLS", "pad"),
            ("LARP_PROMPTS", "playstation"),
            ("LARP_MOUSE_SENS", "2"),
            ("LARP_MOUSE_INVERT_Y", "1"),
            ("LARP_WHEEL_SCROLL_INVERT", "1"),
            ("LARP_VEHICLE_AUTO_CENTER", "auto"),
        ] {
            let mut recording = base.clone();
            recording.env.extend(blob_env([(OsString::from(key), OsString::from(value))].into_iter()));
            assert_eq!(recording.identity(), base.identity(), "{key}={value} changed the identity");
            let entries = decode(&bytes, &recording.identity())
                .unwrap_or_else(|| panic!("{key}={value} invalidated the manifest"));
            assert_eq!(entries.get(&name(1)), Some(&name(2)));
        }
        let mut changed = base.clone();
        changed.env.extend(blob_env(
            [("LARP_SHADER_REPLACE", "1")].into_iter().map(|(k, v)| (OsString::from(k), OsString::from(v))),
        ));
        assert!(decode(&bytes, &changed.identity()).is_none());
    }

    /// No runtime knob, by name or prefix, leaves out of the identity a
    /// variable a blob's name follows from: the translator's switches, the
    /// shader replacements, or the blobs' own switch. A name written in
    /// another case matches nothing at all (`affects_blobs` upper-cases the
    /// variable and compares it to these), and a prefix may not sit over one.
    #[test]
    fn runtime_knobs_never_name_a_description_input() {
        let inputs = description_inputs();
        for input in inputs.iter().copied() {
            assert!(affects_blobs(OsStr::new(input)), "{input} is left out of the identity");
            assert!(!RUNTIME_ONLY.contains(&input), "{input} is listed as runtime-only");
            assert!(!RUNTIME_ONLY_PREFIXES.iter().any(|prefix| input.starts_with(prefix)), "{input} is under a runtime-only prefix");
        }
        for knob in RUNTIME_ONLY.iter().copied() {
            assert_eq!(knob, knob.to_ascii_uppercase(), "{knob} is not upper case, so no variable matches it");
            assert!(!affects_blobs(OsStr::new(knob)), "{knob}");
        }
        for prefix in RUNTIME_ONLY_PREFIXES.iter().copied() {
            assert_eq!(prefix, prefix.to_ascii_uppercase(), "{prefix} is not upper case, so no variable matches it");
            assert!(prefix.ends_with('_'), "{prefix} does not end at a name's own end");
        }
    }

    /// What a blob's name (`blobs::name`) is a hash of, as the names of the
    /// switches that feed it: the four parts are the kind, the root signature,
    /// the translated code and the state's text.
    fn description_inputs() -> Vec<&'static str> {
        // A translator switch listed as runtime-only is described by its typed
        // state in `translation_settings` or keyed per program by the rules
        // digest, never by its raw value in the identity.
        let mut inputs: Vec<&'static str> = larp_shader::SWITCHES
            .iter()
            .copied()
            .filter(|&name| !runtime_only(name))
            .collect();
        inputs.extend(["LARP_SHADER_REPLACE", "LARP_PIPELINE_BLOBS", "LARP_NVIDIA_SHADOW_REPLACE"]);
        inputs.extend(DESCRIPTION_INPUTS.iter().map(|(input, _)| *input));
        inputs.sort_unstable();
        inputs.dedup();
        inputs
    }

    /// Those of `names` that are neither runtime-only nor named in
    /// [`DESCRIPTION_INPUTS`] (the launcher exports that do change a
    /// description, each with its reason): what a reader has to classify
    /// before the identity can be trusted across a change of the launcher's
    /// settings.
    fn unclassified<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
        let mut left = Vec::new();
        for name in names {
            if !runtime_only(name) && !DESCRIPTION_INPUTS.iter().any(|(input, _)| *input == name) {
                left.push(name);
            }
        }
        left
    }

    /// `play.sh`, whose `compose()` is the environment a run is started in.
    const PLAY_SH: &str = include_str!("../../../../play.sh");
    /// `linux/run.sh`, which adds the host's own facts to it.
    const RUN_SH: &str = include_str!("../../../../linux/run.sh");

    /// The `LARP_…` names in `text` that the byte `after` follows (a `=` for a
    /// `compose()`'s `NAME=value` words), sorted and without repeats.
    fn names_in(text: &'static str, after: u8) -> Vec<&'static str> {
        let bytes = text.as_bytes();
        let mut names = Vec::new();
        let mut i = 0;
        while let Some(at) = text[i..].find("LARP_") {
            let start = i + at;
            let mut end = start + "LARP_".len();
            while end < bytes.len() && (bytes[end].is_ascii_uppercase() || bytes[end].is_ascii_digit() || bytes[end] == b'_') {
                end += 1;
            }
            if bytes.get(end) == Some(&after) {
                names.push(&text[start..end]);
            }
            i = end;
        }
        names.sort_unstable();
        names.dedup();
        names
    }

    /// The `LARP_…` names an `export` in `text` puts in the environment, with or
    /// without a value on the line: an `export` anywhere in a script enters the
    /// run's environment, so both scripts are read whole.
    fn exported_names(text: &'static str) -> Vec<&'static str> {
        let mut names = Vec::new();
        let mut i = 0;
        while let Some(at) = text[i..].find("export LARP_") {
            let start = i + at + "export ".len();
            let bytes = text.as_bytes();
            let mut end = start + "LARP_".len();
            while end < bytes.len() && (bytes[end].is_ascii_uppercase() || bytes[end].is_ascii_digit() || bytes[end] == b'_') {
                end += 1;
            }
            names.push(&text[start..end]);
            i = end;
        }
        names.sort_unstable();
        names.dedup();
        names
    }

    /// `play.sh`'s `compose()`, which is where the array its `exec env` hands
    /// the run is built: its `{` up to the function after it.
    fn compose_body() -> std::ops::Range<usize> {
        let open = "compose() {";
        let start = PLAY_SH.find(open).expect("play.sh's compose()") + open.len();
        let end = start + PLAY_SH[start..].find("\nprint_cmd() {").expect("the function after compose()");
        start..end
    }

    /// The switches `play.sh` exports: the `NAME=` words of its `compose()` and
    /// any `export LARP_…` anywhere in the script — an `export` outside
    /// `compose()` reaches the run too, and the scan must not depend on where
    /// the next setting is written.
    fn play_sh_exports() -> Vec<&'static str> {
        let mut names = names_in(&PLAY_SH[compose_body()], b'=');
        names.extend(exported_names(PLAY_SH));
        names.sort_unstable();
        names.dedup();
        names
    }

    /// The switches `linux/run.sh` exports.
    fn run_sh_exports() -> Vec<&'static str> {
        exported_names(RUN_SH)
    }

    /// How many times a script writes to `ENVV`.
    fn envv_writes(text: &str) -> usize {
        text.matches("ENVV+=(").count() + text.matches("ENVV=(").count()
    }

    /// Both launchers' exports, one name each.
    fn launcher_exports() -> Vec<&'static str> {
        let mut names = play_sh_exports();
        names.extend(run_sh_exports());
        names.sort_unstable();
        names.dedup();
        names
    }

    /// The `LARP_` names the crates read from the environment: an exact
    /// `"LARP_…"` literal in the non-test code of `crates/*/src` that names a
    /// variable read — by `std::env::var*`, `larp_core::switch`, a helper
    /// that reads the named variable, a settings table's `env` or `first`
    /// (`larp-game`'s `SETTINGS`, `larp-hle`'s `STARTS`), or a module's own
    /// env-name constant. Derived by grepping `crates/*/src` for `LARP_`
    /// outside `#[cfg(test)]` and test modules; sorted, without repeats.
    /// Left out: the prefixes (`RUNTIME_ONLY_PREFIXES`), the launcher's own
    /// names the crates never read (`LARP_KEEP_GRAPHICS_PIPELINES`,
    /// `LARP_RUN_NAME`), and the compile-time `option_env!("LARP_BUILD")`.
    /// One added here is classified like a launcher's export
    /// (`every_switch_the_crates_read_is_classified`).
    const CODE_READS: &[&str] = &[
        "LARP_ADS_SENS",
        "LARP_AFTERMATH",
        "LARP_AFTERMATH_PATH",
        "LARP_ALIAS_DIRECT",
        "LARP_ALIAS_POOL_DUMP",
        "LARP_ALIAS_SHARE",
        "LARP_ALLOCATOR_RESETS",
        "LARP_ALLOW_NO_RT",
        "LARP_AMD_GLASS_PREPASS",
        "LARP_AMD_SPLIT_JOINS",
        "LARP_ASK_WHY",
        "LARP_ASYNC_CLOSE",
        "LARP_AUDIO_DEADLINE",
        "LARP_AUDIO_LOCK",
        "LARP_BARRIER_MERGE",
        "LARP_BCPACK_OLD_BC7",
        "LARP_BORDERLESS_COMPOSED",
        "LARP_BORDERLESS_EXACT",
        "LARP_BYTE_VIEWS",
        "LARP_CACHE_DIR",
        "LARP_CAPTURE",
        "LARP_CAPTURE_FRAMES",
        "LARP_CAPTURE_WORLD",
        "LARP_CAPTURE_WORLD_EVERY",
        "LARP_CARD_BUFFERS_PLACED",
        "LARP_CARD_SPLIT",
        "LARP_CARD_TIMES",
        "LARP_COHERENT_VIEWS",
        "LARP_CONTROLS",
        "LARP_CONTROLS_INI",
        "LARP_COPY_MEMO",
        "LARP_COPY_SLAB",
        "LARP_COPY_WAIT_SMART",
        "LARP_CORES",
        "LARP_CVV",
        "LARP_D3D12_DEBUG",
        "LARP_D3D12_DRED",
        "LARP_D3D12_GBV",
        "LARP_DARK_TITLE",
        "LARP_DATA_DIR",
        "LARP_DENORMALS",
        "LARP_DEPTH_ONLY_WAIT",
        "LARP_DESCRIPTOR_STRIPES",
        "LARP_DISPLAY_MODE",
        "LARP_DITTOSR_PATH",
        "LARP_DLSS_JITTER",
        "LARP_DLSS_LOG",
        "LARP_DLSS_PATH",
        "LARP_DLSS_PRESET",
        "LARP_DSTORAGE_CACHE_CHECK",
        "LARP_DSTORAGE_CACHE_GB",
        "LARP_DSTORAGE_COALESCE",
        "LARP_DSTORAGE_COALESCE_KB",
        "LARP_DSTORAGE_COALESCE_WAIT_US",
        "LARP_DSTORAGE_DEVICE",
        "LARP_DSTORAGE_PRIORITY",
        "LARP_DSTORAGE_SEEK_PENALTY",
        "LARP_DSTORAGE_STAGING_MB",
        "LARP_DSTORAGE_WORKERS",
        "LARP_DS_HAPTICS",
        "LARP_DS_LIGHTBAR",
        "LARP_DS_TOUCHPAD",
        "LARP_DS_TRIGGERS",
        "LARP_DS_TRIGGER_RUMBLE",
        "LARP_DS_TRIGGER_STRENGTH",
        "LARP_DUALSENSE",
        "LARP_DUMP_DRAW_BYTES",
        "LARP_DUMP_TARGETS",
        "LARP_DXIL",
        "LARP_EVEN_PACING",
        "LARP_EXPERIMENTAL_VIRTUAL_HUD",
        "LARP_EXPOSURE",
        "LARP_EXP_WINDOW_CULL_ORDER",
        "LARP_FAST_HEAP_TABLES",
        "LARP_FED_GPU_UPLOAD",
        "LARP_FEED_CHECK",
        "LARP_FEED_DROP",
        "LARP_FG_BACKEND",
        "LARP_FG_HUDLESS",
        "LARP_FG_PACE_MADE",
        "LARP_FIRST_PERSON",
        "LARP_FLIGHT_MOUSE",
        "LARP_FRAME_GENERATION",
        "LARP_FRAME_GENERATOR",
        "LARP_FRAME_RATE",
        "LARP_FRAME_SPIN_US",
        "LARP_FSR_AUTO_EXPOSURE",
        "LARP_FSR_PATH",
        "LARP_FSR_PRE_EXPOSURE",
        "LARP_GAME_DIR",
        "LARP_GPU_TIMING",
        "LARP_GUARD_HOT",
        "LARP_HAPTICS_GAIN_DB",
        "LARP_HAPTICS_LOG",
        "LARP_HDR",
        "LARP_HDR_MAX_NITS",
        "LARP_HDR_PAPER_WHITE",
        "LARP_HEAP_CHECK",
        "LARP_HEAP_COALESCE",
        "LARP_HEAP_LINE",
        "LARP_HEAP_SMALL_MAX",
        "LARP_HITCH_MS",
        "LARP_HOST_FLOAT",
        "LARP_HOST_NATIVE16",
        "LARP_HOST_RAM_FLOOR_MB",
        "LARP_HUD_PLACEMENT",
        "LARP_HUD_SCALE",
        "LARP_IME_DETACH",
        "LARP_INDIRECT_PARTS",
        "LARP_INFLATE",
        "LARP_INPLACE_OBJECTS",
        "LARP_INPUT_SCRIPT",
        "LARP_KEEP_COMPUTE",
        "LARP_KEEP_DRAWN_PIPELINES",
        "LARP_KEEP_WORLD_LOAD",
        "LARP_KEPT_CHECK",
        "LARP_KEPT_MIPS_MB",
        "LARP_KEYBOARD_DRIVING",
        "LARP_LANGUAGE",
        "LARP_LEAVE_OUT",
        "LARP_LMB_MELEE",
        "LARP_LOG",
        "LARP_LOG_FILE",
        "LARP_LOG_HITCH_DETAIL",
        "LARP_LOOP_REPORT",
        "LARP_MAP_DRAG_INVERT",
        "LARP_MAP_DRAG_SENS",
        "LARP_MAP_MOUSE",
        "LARP_MAP_WHEEL_INVERT",
        "LARP_MEMORY_CGROUP_DIR",
        "LARP_MEMORY_LIMIT_MB",
        "LARP_MEMORY_ORPHANS",
        "LARP_MEMORY_USED_MB",
        "LARP_MESH_EDGE_FLAGS",
        "LARP_MESH_EXACT",
        "LARP_MFG_UNLOCKER",
        "LARP_MOUSE_CAMERA",
        "LARP_MOUSE_CAMERA_SENS",
        "LARP_MOUSE_INVERT_Y",
        "LARP_MOUSE_SENS",
        "LARP_MVFG_OFF",
        "LARP_NAME_OBJECTS",
        "LARP_NATIVE_OUTPUT",
        "LARP_NATIVE_SIZE",
        "LARP_NOTE_BUFFERS",
        "LARP_NO_ADVISOR",
        "LARP_NO_LIVE_QUADS",
        "LARP_NO_TEARING",
        "LARP_NVIDIA_SHADOW_REPLACE",
        "LARP_ONE_QUEUE",
        "LARP_OPT_COPY_BATCH",
        "LARP_OPT_LIST_REUSE",
        "LARP_OPT_RELEASE_HELD",
        "LARP_OPT_SKIP_UNTOUCHED_LISTS",
        "LARP_OPT_VIEW_MIRROR",
        "LARP_OWNERLESS_VIEWS",
        "LARP_PAD_EFFECTS_LOG",
        "LARP_PANEL_COLOR",
        "LARP_PANEL_CORNER",
        "LARP_PANEL_OPACITY",
        "LARP_PANEL_SCALE",
        "LARP_PANEL_SMALL_DETAIL",
        "LARP_PASS_COUNTS",
        "LARP_PASS_NAME",
        "LARP_PERF_OVERLAY",
        "LARP_PIPELINE_BLOBS",
        "LARP_PIPELINE_BLOBS_MEMORY_MB",
        "LARP_PIPELINE_HOLD_PRIORITY",
        "LARP_PIPELINE_WAIT_MS",
        "LARP_PIX",
        "LARP_PIX_MARKERS",
        "LARP_PRELOAD",
        "LARP_PRELOAD_CPU",
        "LARP_PRELOAD_FLUSH_S",
        "LARP_PRELOAD_ON_CREATION",
        "LARP_PRELOAD_THREADS",
        "LARP_PROMPTS",
        "LARP_QUAD_PREWARM",
        "LARP_QUAD_VARIANT_WAIT",
        "LARP_READ_COST",
        "LARP_RECORD",
        "LARP_RECORD_BACKLOG_MB",
        "LARP_RECORD_CHUNK_MB",
        "LARP_RECORD_CONSTANTS",
        "LARP_RECORD_COPIES",
        "LARP_RECORD_CROP",
        "LARP_RECORD_DEPTH",
        "LARP_RECORD_FIRST",
        "LARP_RECORD_FLASH",
        "LARP_RECORD_POOL_MB",
        "LARP_RECORD_RING_MB",
        "LARP_RECORD_TOGGLE_GB",
        "LARP_REFLEX",
        "LARP_REFLEX_SLEEP",
        "LARP_REFUSED_WRITE_REPORT",
        "LARP_RELAUNCHED_FROM",
        "LARP_RESIDENCY_PRIORITY",
        "LARP_RESOLUTION",
        "LARP_RETIRED_RAY_WALKS",
        "LARP_RQ_GUARDS",
        "LARP_RT_POSITIONS_MB",
        "LARP_RT_WHOLE",
        "LARP_SAFECOPY_SPLIT",
        "LARP_SCOPED_COPY_BARRIER",
        "LARP_SDL_PATH",
        "LARP_SEND_AS_PREPARED",
        "LARP_SEND_AS_PREPARED_MIN_WEIGHT",
        "LARP_SEND_AS_PREPARED_PARTS",
        "LARP_SHADER_D2",
        "LARP_SHADER_LOOP_LIMIT",
        "LARP_SHADER_NAMES",
        "LARP_SHADER_OPT",
        "LARP_SHADER_REPLACE",
        "LARP_SHADER_SAVE",
        "LARP_SHADOW_PS_PROBE",
        "LARP_SHARPENING",
        "LARP_SKIP_BINK",
        "LARP_SKIP_INTRO",
        "LARP_SKIP_NULL_CHAIN",
        "LARP_SKIP_NULL_VTABLE",
        "LARP_SKIP_PIPELINES",
        "LARP_SKIP_SMALL_WRITE",
        "LARP_SL_BUFFERS",
        "LARP_STACKS",
        "LARP_STACKS_AT_KILL",
        "LARP_STALL_S",
        "LARP_STALL_STACKS",
        "LARP_STICK_DRAG_RANGE",
        "LARP_STORE_STATS",
        "LARP_STREAMED_FINAL_CHECK",
        "LARP_STREAMLINE_DIR",
        "LARP_STREAMLINE_LOG",
        "LARP_STREAMLINE_VERIFY",
        "LARP_STRETCH",
        "LARP_SUBMIT_AHEAD",
        "LARP_TEXEVENT_THREADS",
        "LARP_TEXTURE_AT_CACHE",
        "LARP_TEXTURE_DETAIL",
        "LARP_TEX_DEDUPE",
        "LARP_TITLE_MEMORY",
        "LARP_TITLE_PRIORITY_MAX",
        "LARP_TRACY_FINE",
        "LARP_TRACY_WAIT",
        "LARP_TRAINER",
        "LARP_UNDECLARED",
        "LARP_UPSCALER",
        "LARP_UPSCALER_SCALE",
        "LARP_VEHICLE_AUTO_CENTER",
        "LARP_VOICE_LOG",
        "LARP_WAIT_SPIN_US",
        "LARP_WALK_KEY",
        "LARP_WALK_SCALE",
        "LARP_WARM_MANIFEST",
        "LARP_WARP",
        "LARP_WATCH_PICKS",
        "LARP_WCHEAP_FINAL_CHECK",
        "LARP_WHEEL_SCROLL_INVERT",
        "LARP_WIDE_JOINS_ANY_GROUP",
        "LARP_WINE_NO_SPARSE",
        "LARP_WORKER_STACK_MB",
        "LARP_WRITERS",
        "LARP_XMA_DUMP",
        "LARP_XMA_PRIORITY",
        "LARP_ZEROED_HEAPS",
        "LARP_ZEROED_HEAP_MB",
    ];

    /// What `Parts::identity` feeds its hasher as the environment's part: the
    /// count, then each name and value with its length.
    fn env_part(env: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(env.len() as u64).to_le_bytes());
        for (key, value) in env {
            for part in [key, value] {
                bytes.extend_from_slice(&(part.len() as u64).to_le_bytes());
                bytes.extend_from_slice(part);
            }
        }
        bytes
    }

    fn env_of(vars: &[(&str, &str)]) -> Vec<(Vec<u8>, Vec<u8>)> {
        blob_env(vars.iter().map(|(key, value)| (OsString::from(key), OsString::from(value))))
    }

    /// Every switch a launcher exports is either runtime-only — its value
    /// cannot reach what a pipeline is described as — or named in
    /// [`DESCRIPTION_INPUTS`] with the reason it is an input. One that is
    /// neither fails here, instead of invalidating the manifest silently at the
    /// next A/B arm (register S20: 62,335 pipelines described again because a
    /// run's `LARP_DSTORAGE_WORKERS` was in the identity).
    #[test]
    fn every_switch_our_launchers_export_is_classified() {
        let (play, run) = (play_sh_exports(), run_sh_exports());
        // The scans must find the composed environment: a rename in either
        // script would otherwise leave this test passing on nothing.
        assert!(play.len() >= 12, "play.sh's compose() exports {} names: {play:?}", play.len());
        assert!(run.len() >= 12, "run.sh exports {} LARP_ names: {run:?}", run.len());
        for anchor in ["LARP_DSTORAGE_WORKERS", "LARP_KEPT_MIPS_MB", "LARP_RUN_NAME", "LARP_TEX_DEDUPE"] {
            assert!(play.contains(&anchor), "play.sh exports {anchor}, but the scan of its compose() did not find it: {play:?}");
        }
        for anchor in ["LARP_LINUX_LOG", "LARP_MEMORY_USED_MB", "LARP_SHADER_REPLACE"] {
            assert!(run.contains(&anchor), "run.sh exports {anchor}, but the scan did not find it: {run:?}");
        }
        // The play.sh scan's scope is the whole environment, not just
        // `compose()`: a name added to `ENVV` anywhere else reaches the run and
        // the scan would not see it.
        let body = compose_body();
        assert_eq!(envv_writes(PLAY_SH), envv_writes(&PLAY_SH[body]), "play.sh adds a name to ENVV outside compose()");
        assert!(envv_writes(PLAY_SH) > 0, "play.sh writes ENVV nowhere: the scan found no exports");
        let left = unclassified(launcher_exports());
        assert!(
            left.is_empty(),
            "exported by play.sh or run.sh and neither runtime-only nor asserted a description input — add it to \
             RUNTIME_ONLY, or to DESCRIPTION_INPUTS with the reason it changes what a pipeline is described as: {left:?}"
        );
        // The net itself: a switch no one classified is caught, so this test
        // cannot pass because `DESCRIPTION_INPUTS` is short.
        assert_eq!(unclassified(["LARP_NOT_CLASSIFIED"]), ["LARP_NOT_CLASSIFIED"]);
        for &(input, reason) in DESCRIPTION_INPUTS {
            assert!(!reason.is_empty(), "{input} is asserted an input with no reason");
            assert!(!runtime_only(input), "{input} is listed runtime-only and asserted a description input");
            assert!(affects_blobs(OsStr::new(input)), "{input} is asserted a description input, but the identity leaves it out");
        }
    }

    /// Every switch the crates read from the environment is either
    /// runtime-only — its value cannot reach what a pipeline is described as —
    /// or named in [`DESCRIPTION_INPUTS`] with the reason it is an input, as
    /// every launcher export is. The launcher scans see only what `play.sh`
    /// and `run.sh` export: `LARP_PASS_NAME` and `LARP_ALIAS_SHARE` were read
    /// by the crates, set by no launcher, and in the identity with neither
    /// classification, so an A/B arm of either re-described the manifest
    /// (register S20, S28). A code-side read that is neither fails here until
    /// classified, through the same [`unclassified`] net.
    #[test]
    fn every_switch_the_crates_read_is_classified() {
        let left = unclassified(CODE_READS.iter().copied());
        assert!(
            left.is_empty(),
            "read by the crates and neither runtime-only nor asserted a description input — add it to \
             RUNTIME_ONLY, or to DESCRIPTION_INPUTS with the reason it changes what a pipeline is described as: {left:?}"
        );
        // The net itself: a name no one classified is caught, so this test
        // cannot pass because `DESCRIPTION_INPUTS` is short.
        assert_eq!(unclassified(["LARP_NOT_CLASSIFIED"]), ["LARP_NOT_CLASSIFIED"]);
    }

    /// The code-side list holds the reads the cross-lane review found (register
    /// S28) and the shape the net needs of it: sorted, without repeats, every
    /// entry a `LARP_` name, and not emptied — deleting one of the known
    /// names, or the list, must fail here.
    #[test]
    fn the_code_side_list_names_the_known_reads() {
        for known in [
            "LARP_PASS_NAME",
            "LARP_ALIAS_SHARE",
            "LARP_SHADER_OPT",
            "LARP_SHADER_REPLACE",
            "LARP_NVIDIA_SHADOW_REPLACE",
        ] {
            assert!(CODE_READS.contains(&known), "CODE_READS does not name {known}, which the crates read");
        }
        assert!(CODE_READS.len() >= 200, "CODE_READS has {} names: the tree reads more", CODE_READS.len());
        assert!(
            CODE_READS.iter().all(|name| name.starts_with("LARP_") && name.len() > "LARP_".len()),
            "a CODE_READS entry is not a LARP_ name"
        );
        let mut sorted = CODE_READS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted, CODE_READS, "CODE_READS is not sorted and without repeats");
    }

    /// The `LARP_MIP_SEND_MAX` cap was removed after its first run showed a
    /// deferred change exposes stale/null textures to the title's draws
    /// (`dense-mipcap-1`, kept as a negative finding in the lane record):
    /// its name must not stay in either runtime switch list.
    #[test]
    fn the_removed_mip_send_cap_is_not_classified() {
        assert!(!RUNTIME_ONLY.contains(&"LARP_MIP_SEND_MAX"), "LARP_MIP_SEND_MAX is removed");
        assert!(!CODE_READS.contains(&"LARP_MIP_SEND_MAX"), "LARP_MIP_SEND_MAX is removed");
    }

    /// Two runs of one build whose environments differ only in what the
    /// launchers export, or in another name the list holds, are one identity:
    /// the manifest one writes is read by the other, entries and all.
    #[test]
    fn two_configs_differing_only_by_a_launcher_knob_share_the_identity() {
        let base: &[(&str, &str)] = &[("LARP_SHADER_OPT", "31"), ("LARP_FRAME_RATE", "60"), ("LARP_LOG", "info")];
        let mut one = parts();
        one.env = env_of(base);
        let file = encode(&one.identity(), vec![(name(1), name(2))]);

        let mut knobs: Vec<&str> = launcher_exports()
            .into_iter()
            .filter(|name| !DESCRIPTION_INPUTS.iter().any(|(input, _)| *input == *name))
            .collect();
        knobs.extend(RUNTIME_ONLY.iter().copied());
        knobs.sort_unstable();
        knobs.dedup();

        for knob in knobs {
            let mut changed = base.to_vec();
            match changed.iter().position(|(key, _)| *key == knob) {
                Some(at) => changed[at].1 = "9",
                None => changed.push((knob, "1")),
            }
            let mut other = parts();
            other.env = env_of(&changed);
            assert_eq!(env_part(&other.env), env_part(&one.env), "{knob} reaches the identity");
            assert_eq!(other.identity(), one.identity(), "{knob} changed the identity");
            let entries = decode(&file, &other.identity()).unwrap_or_else(|| panic!("{knob} invalidated the manifest"));
            assert_eq!(entries.get(&name(1)), Some(&name(2)), "{knob} lost the entry");
        }
        // The sweep read both scripts, not an empty list of knobs.
        assert!(launcher_exports().len() >= 24, "{:?}", launcher_exports());
    }

    /// `LARP_FRAME_SPIN_US` chooses how a frame wait blocks and no pipeline's
    /// description: a run with it set reads the warm manifest written without
    /// it, entries and all, and the sweep above classifies it as runtime-only.
    #[test]
    fn frame_spin_switch_preserves_the_warm_manifest() {
        let base: &[(&str, &str)] = &[("LARP_SHADER_OPT", "31"), ("LARP_FRAME_RATE", "60")];
        let mut one = parts();
        one.env = env_of(base);
        let file = encode(&one.identity(), vec![(name(1), name(2))]);
        for value in ["0", "1500"] {
            let mut tuned = parts();
            tuned.env = env_of(&[
                ("LARP_SHADER_OPT", "31"),
                ("LARP_FRAME_RATE", "60"),
                ("LARP_FRAME_SPIN_US", value),
            ]);
            let entries = decode(&file, &tuned.identity())
                .unwrap_or_else(|| panic!("LARP_FRAME_SPIN_US={value} invalidated the manifest"));
            assert_eq!(entries.get(&name(1)), Some(&name(2)), "{value} lost the entry");
        }
    }

    /// `LARP_DENORMALS` and `LARP_TITLE_PRIORITY_MAX` choose a title thread's
    /// float mode and priorities and no pipeline's description: a run with
    /// either set reads the warm manifest written without it, entries and all.
    #[test]
    fn title_scheduler_and_denormal_switches_preserve_the_warm_manifest() {
        let base: &[(&str, &str)] = &[("LARP_SHADER_OPT", "31"), ("LARP_FRAME_RATE", "60")];
        let mut one = parts();
        one.env = env_of(base);
        let file = encode(&one.identity(), vec![(name(1), name(2))]);
        for (denormals, prio_max) in [("flush", "0"), ("keep", "off")] {
            let mut tuned = parts();
            tuned.env = env_of(&[
                ("LARP_SHADER_OPT", "31"),
                ("LARP_FRAME_RATE", "60"),
                ("LARP_DENORMALS", denormals),
                ("LARP_TITLE_PRIORITY_MAX", prio_max),
            ]);
            let entries = decode(&file, &tuned.identity())
                .expect("scheduler/denormal switch invalidated the manifest");
            assert_eq!(entries.get(&name(1)), Some(&name(2)));
        }
    }

    /// `LARP_ASYNC_CLOSE` chooses which thread makes a title list's native
    /// `Close` call and no pipeline's description: a run with it set reads the
    /// warm manifest written without it, entries and all.
    #[test]
    fn async_close_switch_preserves_the_warm_manifest() {
        let base: &[(&str, &str)] = &[("LARP_SHADER_OPT", "31"), ("LARP_FRAME_RATE", "60")];
        let mut one = parts();
        one.env = env_of(base);
        let file = encode(&one.identity(), vec![(name(1), name(2))]);
        for value in ["0", "1"] {
            let mut tuned = parts();
            tuned.env = env_of(&[
                ("LARP_SHADER_OPT", "31"),
                ("LARP_FRAME_RATE", "60"),
                ("LARP_ASYNC_CLOSE", value),
            ]);
            let entries = decode(&file, &tuned.identity())
                .unwrap_or_else(|| panic!("LARP_ASYNC_CLOSE={value} invalidated the manifest"));
            assert_eq!(entries.get(&name(1)), Some(&name(2)), "{value} lost the entry");
        }
    }

    /// The converse: a config differing only by a description input is another
    /// identity, so a blob made under one is never read under the other.
    #[test]
    fn a_config_differing_only_by_a_description_input_gets_another_identity() {
        let base: &[(&str, &str)] = &[("LARP_SHADER_OPT", "31"), ("LARP_FRAME_RATE", "60")];
        let mut one = parts();
        one.env = env_of(base);
        let file = encode(&one.identity(), vec![(name(1), name(2))]);
        for input in description_inputs() {
            let mut changed = base.to_vec();
            match changed.iter().position(|(key, _)| *key == input) {
                Some(at) => changed[at].1 = "1",
                None => changed.push((input, "1")),
            }
            let mut other = parts();
            other.env = env_of(&changed);
            assert_ne!(other.identity(), one.identity(), "{input} left the identity alone");
            assert_eq!(decode(&file, &other.identity()), None, "{input} read another config's manifest");
        }
    }

    fn name(n: u8) -> [u8; 16] {
        [n; 16]
    }

    #[test]
    fn the_file_round_trips_and_reads_safely() {
        let identity = [7u8; IDENTITY];
        let entries = vec![(name(1), name(2)), (name(3), name(4)), (name(5), name(6))];
        let bytes = encode(&identity, entries.clone());
        assert_eq!(bytes.len(), HEADER + 3 * RECORD);
        let expected: Entries = entries.iter().copied().collect();
        assert_eq!(decode(&bytes, &identity), Some(expected.clone()));
        // Sorted: one content is one file.
        assert_eq!(bytes, encode(&identity, entries.iter().rev().copied().collect()));

        // A torn last record is left out.
        let mut torn = bytes.clone();
        torn.extend_from_slice(&[9; RECORD - 1]);
        assert_eq!(decode(&torn, &identity), Some(expected.clone()));

        // Another build's, another format's, or no manifest at all.
        assert_eq!(decode(&bytes, &[8u8; IDENTITY]), None);
        let mut magic = bytes.clone();
        magic[0] ^= 1;
        assert_eq!(decode(&magic, &identity), None);
        assert_eq!(decode(&bytes[..HEADER - 1], &identity), None);
        assert_eq!(decode(&bytes[..HEADER], &identity), Some(Entries::new()));

        // Of two records of one key, the later wins.
        let mut twice = bytes.clone();
        twice.extend_from_slice(&name(3));
        twice.extend_from_slice(&name(9));
        assert_eq!(decode(&twice, &identity).unwrap().get(&name(3)), Some(&name(9)));

        // Written whole and read back.
        let nonce = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_nanos();
        let dir = std::env::temp_dir().join(format!("larp-manifest-test-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        write_whole(&path, &bytes).unwrap();
        write_whole(&path, &twice).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), twice);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temporary file left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_32_hex_digit_keys_and_names_are_kept() {
        let key = "0123456789abcdef0123456789abcdef";
        let name = "fedcba9876543210fedcba9876543210";
        assert_eq!(hex16(key).map(|b| to_hex(&b)).as_deref(), Some(key));
        let mut entries = Entries::new();
        assert!(note_into(&mut entries, key, name));
        assert!(!note_into(&mut entries, key, name), "the same entry is no change");
        for bad in [
            "",
            "abc",
            "0123456789abcdef0123456789abcde",
            "0123456789abcdef0123456789abcdef0",
            "0123456789ABCDEF0123456789abcdef",
            "0123456789abcdef0123456789abcdeg",
            "0123456789abcdef0123456789abcdé",
        ] {
            assert_eq!(hex16(bad), None, "{bad:?}");
            assert!(!note_into(&mut entries, bad, name));
            assert!(!note_into(&mut entries, key, bad));
        }
        assert_eq!(entries.len(), 1);
        assert_eq!(entries.get(&hex16(key).unwrap()).map(to_hex).as_deref(), Some(name));
    }

    /// A name with this run's own static sampler places (`super::samplers`)
    /// is never kept: the next run would find this run's blob on disk under
    /// it and pass over a pipeline whose name by then is another.
    #[test]
    fn a_name_of_this_runs_own_is_never_kept_and_drops_the_entry() {
        let key = "0123456789abcdef0123456789abcdef";
        let name = "fedcba9876543210fedcba9876543210";
        let later = "00112233445566778899aabbccddeeff";
        let mut entries = Entries::new();
        assert!(!described_into(&mut entries, key, Some(name), true), "nothing to drop");
        assert!(entries.is_empty());
        assert!(described_into(&mut entries, key, Some(name), false));
        assert!(!described_into(&mut entries, key, None, false), "no name leaves the entry");
        assert_eq!(entries.get(&hex16(key).unwrap()).map(to_hex).as_deref(), Some(name));
        // Described again under this run's own name: the older entry goes.
        assert!(described_into(&mut entries, key, Some(later), true));
        assert!(entries.is_empty());
        assert!(!described_into(&mut entries, key, None, true));
        assert!(!described_into(&mut entries, "not a key", Some(name), true));
    }

    #[test]
    fn the_decision_passes_over_only_a_listed_blob_only_pipeline_on_disk() {
        for mode in [Mode::Off, Mode::On, Mode::Verify] {
            for warming in [false, true] {
                for listed in [false, true] {
                    for on_disk in [false, true] {
                        let expected = match (mode, warming && listed && on_disk) {
                            (Mode::On, true) => Warm::Skip,
                            (Mode::Verify, true) => Warm::Verify,
                            _ => Warm::Normal,
                        };
                        assert_eq!(
                            warm_decision(mode, warming, listed, on_disk),
                            expected,
                            "{mode:?} warming={warming} listed={listed} on_disk={on_disk}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_switch_reads_off_verify_and_on() {
        let mode = |value: Option<&str>| parse_mode(value.map(OsStr::new));
        for off in ["0", "off", "OFF", " false ", "no", "No", "0\r"] {
            assert_eq!(mode(Some(off)), Mode::Off, "{off:?}");
        }
        assert_eq!(mode(Some("verify")), Mode::Verify);
        assert_eq!(mode(Some(" Verify")), Mode::Verify);
        for on in [None, Some("1"), Some(""), Some(" "), Some("on"), Some("TRUE"), Some("yes")] {
            assert_eq!(mode(on), Mode::On, "{on:?}");
        }
        // Not one of the words: warned of, and on.
        for bogus in ["2", "disabled", "verify-all", "\"0\""] {
            assert_eq!(mode(Some(bogus)), Mode::On, "{bogus:?}");
        }
    }

    fn temp_manifest_dir(label: &str) -> PathBuf {
        static NEXT_DIR: AtomicU64 = AtomicU64::new(0);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seq = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "larp-manifest-{label}-{}-{nonce}-{seq}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn save_to_dir(
        dir: &Path,
        identity: &[u8; IDENTITY],
        entries: Vec<([u8; 16], [u8; 16])>,
        max_kept: usize,
    ) -> io::Result<()> {
        save_to_path(&identity_path(dir, identity), identity, entries, max_kept)
    }

    #[test]
    fn per_identity_manifests_survive_config_toggle_round_trip() {
        let dir = temp_manifest_dir("toggle");
        // A description input, not a runtime-only switch: `blob_env` filters
        // runtime-only names out of the identity (LARP_RESOLUTION, upstream's
        // example, is runtime-only in this tree and would give one identity).
        let mut parts_a = parts();
        parts_a.env = blob_env([(OsString::from("LARP_SHADER_REPLACE"), OsString::from("C:/replace-a"))].into_iter());
        let mut parts_b = parts();
        parts_b.env = blob_env([(OsString::from("LARP_SHADER_REPLACE"), OsString::from("C:/replace-b"))].into_iter());
        assert_ne!(parts_a.env, parts_b.env, "the toggle must reach the identity");
        let id_a = parts_a.identity();
        let id_b = parts_b.identity();
        assert_ne!(id_a, id_b);

        let entries_a = vec![(name(1), name(2)), (name(3), name(4))];
        let entries_b = vec![(name(1), name(7))];

        save_to_dir(&dir, &id_a, entries_a.clone(), MAX_MANIFESTS).unwrap();
        save_to_dir(&dir, &id_b, entries_b.clone(), MAX_MANIFESTS).unwrap();

        let loaded_a = load_from_dir(&dir, &id_a);
        assert_eq!(loaded_a.source, DiskSource::Identity);
        assert_eq!(loaded_a.entries, entries_a.iter().copied().collect::<Entries>());

        let loaded_b = load_from_dir(&dir, &id_b);
        assert_eq!(loaded_b.source, DiskSource::Identity);
        assert_eq!(loaded_b.entries, entries_b.iter().copied().collect::<Entries>());

        let has_tmp = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"));
        assert!(!has_tmp, "no temporary file left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn per_identity_manifest_pruning_enforces_cap_and_preserves_recently_used() {
        let dir = temp_manifest_dir("prune");
        let make_id = |tag: u8| {
            let mut id = [tag; IDENTITY];
            id[0] = tag;
            id[31] = tag.wrapping_add(1);
            id
        };
        let id_1 = make_id(0x10);
        let id_2 = make_id(0x20);
        let id_3 = make_id(0x30);
        let id_4 = make_id(0x40);
        let id_5 = make_id(0x50);

        // Decoys that must never be pruned.
        let legacy_file = dir.join(FILE);
        let notes_file = dir.join("notes.txt");
        let tmp_decoy = dir.join("warm-manifest-v1-0123456789abcdef.bin.123.0.tmp");
        let short_decoy = dir.join("warm-manifest-v1-short.bin");
        let upper_decoy = dir.join("warm-manifest-v1-0123456789ABCDEF.bin");
        let sub_dir = dir.join("ab");
        let sub_file = sub_dir.join("0123456789abcdef0123456789abcdef");
        std::fs::write(&legacy_file, b"legacy-decoy").unwrap();
        std::fs::write(&notes_file, b"keep-me").unwrap();
        std::fs::write(&tmp_decoy, b"tmp-decoy").unwrap();
        std::fs::write(&short_decoy, b"short-decoy").unwrap();
        std::fs::write(&upper_decoy, b"upper-decoy").unwrap();
        std::fs::create_dir_all(&sub_dir).unwrap();
        std::fs::write(&sub_file, b"blob-decoy").unwrap();

        let entry_for = |tag: u8| vec![(name(tag), name(tag + 1))];

        save_to_dir(&dir, &id_1, entry_for(1), 3).unwrap();
        save_to_dir(&dir, &id_2, entry_for(2), 3).unwrap();
        save_to_dir(&dir, &id_3, entry_for(3), 3).unwrap();

        let set_mtime = |id: &[u8; IDENTITY], t: std::time::SystemTime| {
            let p = identity_path(&dir, id);
            std::fs::OpenOptions::new().write(true).open(&p).unwrap().set_modified(t).unwrap();
        };
        let base = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        set_mtime(&id_1, base + std::time::Duration::from_secs(10));
        set_mtime(&id_2, base + std::time::Duration::from_secs(20));
        set_mtime(&id_3, base + std::time::Duration::from_secs(30));

        // Loading id_1 refreshes its mtime so id_2 becomes the oldest.
        let bytes_1_before = std::fs::read(identity_path(&dir, &id_1)).unwrap();
        let hit_1 = load_from_dir(&dir, &id_1);
        assert_eq!(hit_1.source, DiskSource::Identity);
        assert_eq!(std::fs::read(identity_path(&dir, &id_1)).unwrap(), bytes_1_before);

        save_to_dir(&dir, &id_4, entry_for(4), 3).unwrap();

        let count_identity_files = || {
            std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|e| e.file_name().to_str().is_some_and(is_identity_manifest_name))
                .count()
        };
        assert_eq!(count_identity_files(), 3);
        assert!(!identity_path(&dir, &id_2).exists());
        let miss_2 = load_from_dir(&dir, &id_2);
        assert_eq!(miss_2.source, DiskSource::Stale);
        assert!(miss_2.entries.is_empty());

        for (id, tag) in [(&id_1, 1u8), (&id_3, 3u8), (&id_4, 4u8)] {
            let loaded = load_from_dir(&dir, id);
            assert_eq!(loaded.source, DiskSource::Identity);
            assert_eq!(loaded.entries.get(&name(tag)), Some(&name(tag + 1)));
        }

        // All non-manifest decoys remain untouched.
        for decoy in [&legacy_file, &notes_file, &tmp_decoy, &short_decoy, &upper_decoy, &sub_file] {
            assert!(decoy.is_file(), "decoy was unexpectedly removed: {}", decoy.display());
        }

        // Explicit ordering before saving id_5 evicts id_3 (oldest of 1, 3, 4).
        set_mtime(&id_3, base + std::time::Duration::from_secs(30));
        set_mtime(&id_1, base + std::time::Duration::from_secs(40));
        set_mtime(&id_4, base + std::time::Duration::from_secs(50));
        save_to_dir(&dir, &id_5, entry_for(5), 3).unwrap();

        assert_eq!(count_identity_files(), 3);
        assert!(!identity_path(&dir, &id_3).exists());
        for (id, tag) in [(&id_1, 1u8), (&id_4, 4u8), (&id_5, 5u8)] {
            let loaded = load_from_dir(&dir, id);
            assert_eq!(loaded.source, DiskSource::Identity);
            assert_eq!(loaded.entries.get(&name(tag)), Some(&name(tag + 1)));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn per_identity_manifest_rejects_corrupt_and_prefix_colliding_files() {
        assert!(is_identity_manifest_name("warm-manifest-v1-0123456789abcdef.bin"));
        for bad in [
            FILE,
            "warm-manifest-v1-0123456789ABCDEF.bin",
            "warm-manifest-v1-0123456789abcde.bin",
            "warm-manifest-v1-0123456789abcdef0.bin",
            "warm-manifest-v1-0123456789abcdeg.bin",
            "warm-manifest-v1-0123456789abcdef.bin.1.0.tmp",
            "warm-manifest-v2-0123456789abcdef.bin",
        ] {
            assert!(!is_identity_manifest_name(bad), "unexpected match for {bad}");
        }

        let dir = temp_manifest_dir("corrupt");
        let id_good = [0x11u8; IDENTITY];
        let id_corrupt = [0x22u8; IDENTITY];
        assert_ne!(identity_path(&dir, &id_good), identity_path(&dir, &id_corrupt));
        save_to_dir(&dir, &id_good, vec![(name(1), name(3))], MAX_MANIFESTS).unwrap();
        assert_eq!(load_from_dir(&dir, &id_good).source, DiskSource::Identity);

        std::fs::write(identity_path(&dir, &id_corrupt), b"VICMAN01corrupt").unwrap();
        let corrupt = load_from_dir(&dir, &id_corrupt);
        assert_eq!(corrupt.source, DiskSource::Stale);
        assert!(corrupt.entries.is_empty());

        // Atomic rewrite heals the corrupt file and leaves no .tmp files.
        save_to_dir(&dir, &id_corrupt, vec![(name(4), name(6))], MAX_MANIFESTS).unwrap();
        let healed = load_from_dir(&dir, &id_corrupt);
        assert_eq!(healed.source, DiskSource::Identity);
        assert_eq!(healed.entries.get(&name(4)), Some(&name(6)));

        // 64-bit filename prefix collision: full 32-byte header mismatch is rejected.
        let mut id_x = [0x33u8; IDENTITY];
        id_x[..8].copy_from_slice(&[0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF, 0x00, 0x11]);
        let mut id_y = id_x;
        id_y[8] ^= 0xFF;
        assert_eq!(identity_path(&dir, &id_x), identity_path(&dir, &id_y));
        save_to_dir(&dir, &id_x, vec![(name(7), name(9))], MAX_MANIFESTS).unwrap();
        let miss_y = load_from_dir(&dir, &id_y);
        assert_eq!(miss_y.source, DiskSource::Stale);
        assert!(miss_y.entries.is_empty());
        assert_eq!(load_from_dir(&dir, &id_x).source, DiskSource::Identity);

        // Flush failure keeps dirty=true, leaves 0 .tmp files, and does not prune existing manifests.
        let bad_target = dir.join("blocked-dir");
        std::fs::create_dir_all(&bad_target).unwrap();
        let mut failing_entries = Entries::new();
        failing_entries.insert(name(10), name(11));
        let failing = Loaded {
            mode: Mode::On,
            path: bad_target,
            identity: [0x99u8; IDENTITY],
            state: Mutex::new(State { entries: failing_entries, dirty: true }),
        };
        assert!(flush_loaded(&failing, 2).expect("dirty flush attempted").is_err());
        assert!(state(&failing).dirty, "failed flush must keep dirty=true");
        assert!(identity_path(&dir, &id_good).is_file());
        assert!(identity_path(&dir, &id_corrupt).is_file());
        assert!(identity_path(&dir, &id_x).is_file());
        let has_tmp = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"));
        assert!(!has_tmp, "no temporary file left after failed flush");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_single_file_manifest_loads_as_fallback_without_clobbering() {
        let dir = temp_manifest_dir("legacy");
        let id_a = [0x44u8; IDENTITY];
        let id_b = [0x55u8; IDENTITY];
        let entries_a = vec![(name(1), name(3))];
        let legacy_path = dir.join(FILE);
        let legacy_bytes = encode(&id_a, entries_a);
        std::fs::write(&legacy_path, &legacy_bytes).unwrap();

        let hit_a = load_from_dir(&dir, &id_a);
        assert_eq!(hit_a.source, DiskSource::Legacy);
        assert_eq!(hit_a.entries.get(&name(1)), Some(&name(3)));

        let miss_b = load_from_dir(&dir, &id_b);
        assert_eq!(miss_b.source, DiskSource::Stale);
        assert!(miss_b.entries.is_empty());

        // Saving id_b writes its per-identity file and leaves legacy warm-manifest-v1.bin intact.
        save_to_dir(&dir, &id_b, vec![(name(4), name(6))], MAX_MANIFESTS).unwrap();
        assert_eq!(std::fs::read(&legacy_path).unwrap(), legacy_bytes);
        let still_a = load_from_dir(&dir, &id_a);
        assert_eq!(still_a.source, DiskSource::Legacy);
        assert_eq!(still_a.entries.get(&name(1)), Some(&name(3)));

        // Migrating id_a via flush_loaded writes its per-identity file and prefers it over legacy.
        let mut migrated_entries = still_a.entries;
        migrated_entries.insert(name(7), name(9));
        let loaded_a = Loaded {
            mode: Mode::On,
            path: identity_path(&dir, &id_a),
            identity: id_a,
            state: Mutex::new(State { entries: migrated_entries, dirty: true }),
        };
        assert_eq!(flush_loaded(&loaded_a, MAX_MANIFESTS).unwrap().unwrap(), 2);
        assert!(!state(&loaded_a).dirty);
        assert_eq!(std::fs::read(&legacy_path).unwrap(), legacy_bytes);

        let preferred_a = load_from_dir(&dir, &id_a);
        assert_eq!(preferred_a.source, DiskSource::Identity);
        assert_eq!(preferred_a.entries.get(&name(7)), Some(&name(9)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
