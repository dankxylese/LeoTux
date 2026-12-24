//! Scripted route playback (`LARP_SCRIPT_ROUTE_PLAY=<absolute csv path>`):
//! replays a recording made by the route recorder — pad steering plus the
//! reference's velocity/heading/angular writes on foot and in a vehicle,
//! entering an existing vehicle near the recorded pose or spawning one at
//! each recorded `in_vehicle` 0 -> 1 transition, a waiting state at recorded
//! jumps over 50 m (the title's own transition owns the player; freeze the
//! route time, write nothing to the player, keep replaying the recorded
//! buttons, adopt a matching recorded pose within 30 m and 30 s of the jump
//! or fall back to the recorded teleport after 10 s wall), teleports at the
//! other recorded jumps,
//! the recorded pad buttons replayed on top of the follower's pad (the
//! recording's prompt presses, e.g. the mission start), traffic clearing by
//! `LARP_SCRIPT_ROUTE_TRAFFIC` (off | density | moving, default moving:
//! density 0 each tick plus the lane deferral only for moving ambient cars
//! ahead while in a vehicle), a route pad channel on gameinput slot 0,
//! divergence logging and bounded re-sync. A vehicle segment that cannot get
//! a car stops the route cleanly (one warning, the route pad cleared, the end
//! summary) rather than continuing on foot.
//!
//! Ticks on its own detour on `script_interpret` (`0x3de_2550`, the
//! reference's route hook site) with the reference's inner-call gate
//! (`larp_game::script_play::decide_inner`: the TLS current script thread is
//! this thread and `thread_calls == 1`), where the title's live VM frame and
//! program exist for the vehicle-create task token (`current_program`,
//! `find_token`). The probe and the recorder keep ticking on the shared
//! `script_call` detour, unchanged.
//!
//! Off by default: with the variable unset or empty nothing is read and
//! (unless the probe or recorder is on) nothing is installed. On, the path
//! must be absolute and outside every source tree (`check_input_path`, the
//! same rule `LARP_SCRIPT_ROUTE_RECORD` follows); a bad path or an unparsable
//! CSV warns once with the reason and installs nothing. All writes go through
//! verified natives in `SCRIPT_HOOK_NATIVES` with the reference's argument
//! layouts: `SET_ENTITY_COORDS_NO_OFFSET` (the reference's `put`),
//! `SET_ENTITY_VELOCITY`, `SET_ENTITY_ANGULAR_VELOCITY`,
//! `SET_ENTITY_HEADING`, `SET_ENTITY_INVINCIBLE`, `SET_MAX_WANTED_LEVEL`
//! (0 each tick, the reference's `SetMaxWantedLevel`),
//! `CLEAR_PLAYER_WANTED_LEVEL` (once at start), the five density natives,
//! `VI_CREATE_VEHICLE_ASYNC` + `SET_PED_INTO_VEHICLE`, the move-blend natives
//! and `CLEAR_PED_TASKS_IMMEDIATELY`. No entity-deleting or street-clearing
//! native: the route starts from a save whose car and mission cars survive,
//! and the per-tick clearing is the reference's `no_population` (by the
//! traffic switch) only.
//!
//! Camera: the title's follow camera is left alone (the reference's
//! `rush_hour` only holds a view mode; the camera does not take part in the
//! timing comparison).
//!
//! Log lines at `larp::script_route` INFO under the `script play:` prefix: a
//! `route loaded` line (rows, duration, vehicle segments, teleports, the
//! traffic mode), a
//! `start` line, one `ticks` line every 600 script ticks (t, recorded vs
//! actual position, error, cleared vehicles, teleports, adoptions, fallbacks,
//! re-syncs), a line per teleport / existing-vehicle entry / spawn / entry /
//! exit / re-sync / adopted teleport / exit release / re-checked exit
//! placement, one warning per occurrence of an in-vehicle tick whose car
//! handle no longer resolves (the ped's position is tracked instead), and
//! `end` at the last sample, when a vehicle segment cannot get a car, or at
//! exit.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use larp_game::hooks::{
    NATIVE_CLEAR_PED_DESIRED_MOVE_BLEND_RATIO, NATIVE_CLEAR_PED_MIN_MOVE_BLEND_RATIO,
    NATIVE_CLEAR_PED_TASKS_IMMEDIATELY, NATIVE_CLEAR_PLAYER_WANTED_LEVEL,
    NATIVE_DOES_ENTITY_EXIST, NATIVE_GET_DRIVER_OF_VEHICLE,
    NATIVE_GET_ENTITY_COORDS, NATIVE_GET_ENTITY_HEADING, NATIVE_GET_ENTITY_POPULATION_TYPE,
    NATIVE_GET_ENTITY_VELOCITY, NATIVE_GET_PED_IN_VEHICLE_SEAT, NATIVE_GET_PED_NEARBY_VEHICLES,
    NATIVE_GET_PLAYERS_LAST_VEHICLE, NATIVE_GET_VEHICLE_MAX_PASSENGERS,
    NATIVE_GET_VEHICLE_PED_IS_USING, NATIVE_IS_PED_A_PLAYER,
    NATIVE_PLAYER_PED_ID, NATIVE_REQUEST_COLLISION_AT_COORD,
    NATIVE_SET_ENTITY_ANGULAR_VELOCITY, NATIVE_SET_ENTITY_AS_NO_LONGER_NEEDED,
    NATIVE_SET_ENTITY_COORDS_NO_OFFSET, NATIVE_SET_ENTITY_COORDS_NO_OFFSET_DEFERRED,
    NATIVE_SET_ENTITY_HEADING, NATIVE_SET_ENTITY_INVINCIBLE, NATIVE_SET_ENTITY_VELOCITY,
    NATIVE_SET_MAX_WANTED_LEVEL,
    NATIVE_SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
    NATIVE_SET_PED_DENSITY_MULTIPLIER_THIS_FRAME, NATIVE_SET_PED_DESIRED_MOVE_BLEND_RATIO,
    NATIVE_SET_PED_INTO_VEHICLE, NATIVE_SET_PED_MIN_MOVE_BLEND_RATIO,
    NATIVE_SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
    NATIVE_SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME,
    NATIVE_SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME, NATIVE_SET_VEHICLE_DOORS_LOCKED,
    NATIVE_SET_VEHICLE_NEEDS_KEYS, NATIVE_SET_VEHICLE_NEVER_UNLOCKS,
    NATIVE_VI_CREATE_VEHICLE_ASYNC, ScriptHook,
};
use larp_game::script_play::{
    CorridorPoint, Cursor, DRIVE_LOOKAHEAD_S, ENTER_RADIUS_M, EXIT_HOLD_LIMIT, EXIT_HOLD_M,
    EXIT_RELEASE_LIMIT, EventKind, ExitRelease, ExitStep, InnerGate, LANE_SAMPLES, LANE_STEP_S,
    LOG_TICKS, PIN_RVA, Pose, RESYNC_LIMIT, Resync, SEAT_RETRIES,
    SPAWN_TASK_HASH, SPAWN_WAIT_S, Seat, TEMPESTA, TRAFFIC_WORDS, Track, Traffic, UNPIN_RVA,
    WALK_LOOKAHEAD_S, Waiting, WaitStep, adopt_teleport, choose_vehicle, corridor_ahead,
    decide_inner, distance3, drive_command, exit_hold_again, foot_command, intercepts,
    lane_may_defer, next_event_after, next_wait_jump, resync_threshold, scout_goal, seat_plan,
    spawn_cells, tracked_position, wait_step,
};
use larp_game::script_probe::{Cells, call, unpack};
use larp_game::script_route::check_input_path;

/// Log target: the route recorder's target, so one log filter carries both.
const LOG_TARGET: &str = "larp::script_route";
/// The environment variable that asks for a playback and names its CSV.
const SWITCH: &str = "LARP_SCRIPT_ROUTE_PLAY";
/// The environment variable that chooses what the playback clears of the
/// world's traffic.
const SWITCH_TRAFFIC: &str = "LARP_SCRIPT_ROUTE_TRAFFIC";

/// The traffic-clearing mode from a value already read: one of
/// [`TRAFFIC_WORDS`] (case and surrounding space ignored); unset, empty or a
/// word the switch does not know keeps the default (`moving`), an unknown
/// word with one warning (the house word-switch rule).
pub fn traffic_from(value: Option<&OsStr>) -> Traffic {
    larp_core::switch::word_in(SWITCH_TRAFFIC, value, &TRAFFIC_WORDS)
        .and_then(Traffic::from_word)
        .unwrap_or_default()
}

/// The playback's path from a value already read: unset, empty or all
/// whitespace is off; otherwise the path with one pair of surrounding double
/// quotes and surrounding whitespace stripped, refused with one warning when
/// it is relative or inside a source tree.
pub fn route_play_path_from(value: Option<&OsStr>) -> Option<PathBuf> {
    let raw = value?;
    let Some(text) = raw.to_str() else {
        tracing::warn!(target: LOG_TARGET, "script play: {SWITCH}: the value is not Unicode text; playing nothing");
        return None;
    };
    let text = larp_core::switch::unquoted(text);
    if text.is_empty() {
        return None;
    }
    let path = PathBuf::from(text);
    match check_input_path(&path) {
        Ok(()) => Some(path),
        Err(refusal) => {
            tracing::warn!(target: LOG_TARGET, "script play: {SWITCH}: {}: {refusal}; playing nothing", path.display());
            None
        }
    }
}

/// A validated playback request: the path, the parsed track and the traffic
/// mode (`LARP_SCRIPT_ROUTE_TRAFFIC`).
pub struct Loaded {
    pub path: PathBuf,
    pub track: Track,
    pub traffic: Traffic,
}

/// Reads and parses the CSV the switch names. Unset/empty is `None` with no
/// warning; a path the policy refuses, an unreadable file or an unparsable
/// CSV warns once with the reason and yields `None` (nothing is installed).
pub fn asked() -> Option<Loaded> {
    let path = route_play_path_from(std::env::var_os(SWITCH).as_deref())?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => {
            tracing::warn!(target: LOG_TARGET, "script play: cannot read {}: {error}; playing nothing", path.display());
            return None;
        }
    };
    match Track::parse(&text) {
        Ok(track) => Some(Loaded {
            path,
            track,
            traffic: traffic_from(std::env::var_os(SWITCH_TRAFFIC).as_deref()),
        }),
        Err(reason) => {
            tracing::warn!(target: LOG_TARGET, "script play: {} is not a route CSV: {reason}; playing nothing", path.display());
            None
        }
    }
}

/// The resolved handler addresses by native id (verified at install).
#[derive(Clone, Debug)]
pub struct Handlers(Vec<(u64, usize)>);

impl Handlers {
    pub fn new(resolved: Vec<(u64, usize)>) -> Self {
        Self(resolved)
    }

    fn addr(&self, id: u64) -> usize {
        self.0
            .iter()
            .find(|&&(known, _)| known == id)
            .map(|&(_, address)| address)
            .expect("every playback native was verified at install")
    }

    /// Calls a verified native with the reference's argument layout.
    ///
    /// # Safety
    /// Called on the title's script thread with handlers verified against
    /// the loaded image and the arguments the native's body reads.
    unsafe fn call(&self, id: u64, args: &[u64], retc: usize) -> Cells {
        // SAFETY: the caller's contract.
        unsafe { call(self.addr(id), args, retc) }
    }
}

const fn bits(value: f32) -> u64 {
    value.to_bits() as u64
}

fn vector(at: [f32; 3]) -> [u64; 2] {
    [bits(at[0]) | bits(at[1]) << 32, bits(at[2])]
}

fn manhattan_coords(cells: Cells) -> [f32; 3] {
    unpack([cells.0[0], cells.0[1]])
}

/// Reads live title memory through `ReadProcessMemory` so a bad address
/// returns false rather than faulting.
#[cfg(windows)]
fn read_bytes(at: u64, out: &mut [u8]) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    if at < 0x1_0000 {
        return false;
    }
    if out.is_empty() {
        return true;
    }
    let mut got = 0usize;
    // SAFETY: our own process and a live buffer of `out.len()` bytes.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            at as *const core::ffi::c_void,
            out.as_mut_ptr().cast(),
            out.len(),
            &mut got,
        )
    };
    ok != 0 && got == out.len()
}

#[cfg(not(windows))]
fn read_bytes(_at: u64, _out: &mut [u8]) -> bool {
    false
}

fn read_block<T: Copy>(at: u64, out: &mut T) -> bool {
    let bytes =
        // SAFETY: a live local of ours; the byte view is exactly its size.
        unsafe { std::slice::from_raw_parts_mut((out as *mut T).cast::<u8>(), size_of::<T>()) };
    read_bytes(at, bytes)
}

fn read_u64(at: u64) -> Option<u64> {
    let mut value = 0u64;
    read_block(at, &mut value).then_some(value)
}

fn read_u32(at: u64) -> Option<u32> {
    let mut value = 0u32;
    read_block(at, &mut value).then_some(value)
}

/// Where a strong handle points now (the reference's `resolve_strong`).
fn resolve_strong(handle: u32) -> Option<u64> {
    let block = larp_loader::title_tls_block()? as u64;
    let context = read_u64(block + 0x1470)?;
    let slots = read_u64(context + 0x1610)?;
    let stride = u64::from(read_u32(context + 0x161c)?);
    let slot = u64::from((handle >> 4) & 0xff_ffff);
    let value = read_u64(slots + slot * stride)?;
    Some(value & 0x00ff_ffff_ffff_ffff)
}

/// The live script program on `thread` (the reference's `current_program`).
fn current_program(thread: usize) -> Option<u64> {
    let frame = read_u64(thread as u64 + 0x48)?;
    if frame == 0 {
        return None;
    }
    let program = read_u64(frame + 8)?;
    (program != 0).then_some(program)
}

/// The program's token for the vehicle-create task type (the reference's
/// `find_token`): 24-byte entries at program+0x148 (count at +0x144), a
/// module's 136-byte type records at [module+0x30] with the hash at +0x10.
fn find_token(program: u64, type_hash: u64) -> Option<u32> {
    let table = read_u64(program + 0x148)?;
    let count = read_u32(program + 0x144)?;
    let mut records = vec![0u8; 136 * 512];
    for i in 0..count.min(64) {
        let entry = table + u64::from(i) * 24;
        let (Some(module), Some(first), Some(end)) = (
            read_u64(entry),
            read_u32(entry + 16),
            read_u32(entry + 20),
        ) else {
            continue;
        };
        let Some(recs) = read_u64(module + 0x30) else {
            continue;
        };
        let mut at = first;
        while at < end {
            let n = (end - at).min(512);
            let buf = &mut records[..n as usize * 136];
            if !read_bytes(recs + u64::from(at - first) * 136, buf) {
                break;
            }
            if let Some(k) = buf
                .as_chunks::<136>()
                .0
                .iter()
                .position(|r| r[0x10..0x18] == type_hash.to_le_bytes())
            {
                return Some(at + k as u32);
            }
            at += n;
        }
    }
    None
}

/// The round trip of a state clock: route time is the first recorded second
/// plus active elapsed time; during a vehicle spawn the clock pauses at the
/// transition's recorded time, and an adopted teleport skips it forward by
/// the recorded time the title's own teleport gained.
#[derive(Debug, Default)]
struct Clock {
    started: Option<Instant>,
    paused_at: Option<Instant>,
    paused_total: Duration,
    skipped: f64,
}

impl Clock {
    fn started(&self) -> bool {
        self.started.is_some()
    }

    fn start(&mut self) {
        if self.started.is_none() {
            self.started = Some(Instant::now());
        }
    }

    fn t(&self, first: f64) -> f64 {
        let Some(started) = self.started else {
            return first;
        };
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(started);
        let extra = self
            .paused_at
            .map(|at| now.saturating_duration_since(at))
            .unwrap_or(Duration::ZERO);
        let active = elapsed.saturating_sub(self.paused_total).saturating_sub(extra);
        first + active.as_secs_f64() + self.skipped
    }

    /// Wall seconds since the playback clock started (0 before it starts):
    /// the monotonic base the waiting state's timeout is measured on.
    fn wall_s(&self) -> f64 {
        self.started
            .map(|started| started.elapsed().as_secs_f64())
            .unwrap_or(0.0)
    }

    /// Moves the route clock forward by `seconds` (an adopted teleport: the
    /// cursor and the clock carry on from the matched recorded time).
    fn skip(&mut self, seconds: f64) {
        if seconds.is_finite() && seconds > 0.0 {
            self.skipped += seconds;
        }
    }

    /// Pauses the clock at recorded time `at`, absorbing any overrun.
    fn pause_at(&mut self, first: f64, at: f64) {
        let now = Instant::now();
        let now_t = self.t(first);
        if now_t > at {
            self.paused_total += Duration::from_secs_f64(now_t - at);
        }
        if self.paused_at.is_none() {
            self.paused_at = Some(now);
        }
    }

    fn resume(&mut self) {
        if let Some(at) = self.paused_at.take() {
            self.paused_total += Instant::now().saturating_duration_since(at);
        }
    }
}

/// A vehicle-create task: the pinned holder of the async task and its pose.
/// `heading_radians` is the recorded CSV/`GET_ENTITY_HEADING` value in
/// radians, passed straight into the create block.
struct SpawnState {
    held: Option<Box<[u64; 4]>>,
    released: bool,
    since: Instant,
    pose: [f32; 3],
    heading_radians: f32,
    waiting_logged: bool,
}

impl SpawnState {
    fn new(pose: [f32; 3], heading_radians: f32) -> Self {
        Self {
            held: None,
            released: false,
            since: Instant::now(),
            pose,
            heading_radians,
            waiting_logged: false,
        }
    }
}

impl Drop for SpawnState {
    fn drop(&mut self) {
        // A task still running stays held: releasing it corrupts the heap
        // and the helper may still refer to the holder (the reference leaks
        // it too).
        if !self.released && let Some(holder) = self.held.take() {
            Box::leak(holder);
        }
    }
}

struct Pending {
    car: [u64; 2],
    height: f32,
    gap: f32,
}

/// The reference's `lane::Lane`: ambient vehicles crossing the corridor
/// ahead are deferred 65 m underground and counted as cleared once gone.
struct Lane {
    original: Option<[u64; 2]>,
    next: f64,
    cars: Vec<([u64; 2], [f32; 3])>,
    pending: Vec<Pending>,
    cleared: HashSet<[u64; 2]>,
}

impl Lane {
    fn new() -> Self {
        Self {
            original: None,
            next: f64::NEG_INFINITY,
            cars: Vec::with_capacity(48),
            pending: Vec::new(),
            cleared: HashSet::new(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Mode {
    OnFoot,
    Spawning,
    InVehicle([u64; 2]),
    /// A recorded exit whose ped the title still reports in a vehicle: the
    /// clear repeats (bounded by `ExitRelease`) and the ped is placed on the
    /// exit pose only once it is out.
    Exiting { car: [u64; 2], pose: Pose, release: ExitRelease },
}

struct State {
    clock: Clock,
    cursor: Cursor,
    next_event: usize,
    mode: Mode,
    resync: Resync,
    running: bool,
    lane: Lane,
    ticks: u64,
    teleports: u32,
    adoptions: u32,
    failed_spawns: u32,
    ended: bool,
    limit_warned: bool,
    /// The car of the vehicle segment just left (`ExitVehicle`): the next
    /// `in_vehicle` 0 -> 1 transition neither enters it nor lets the lane
    /// defer it.
    previous_car: Option<[u64; 2]>,
    /// The pose an exit placed the ped on and the repeats made since: a ped
    /// out of any vehicle that is not there is placed again, bounded.
    exit_hold: Option<([f32; 3], u32)>,
    /// Ticks the in-vehicle seat has been re-asserted for this segment
    /// (bounded by `SEAT_RETRIES`), and whether the give-up line was logged.
    seat_tries: u32,
    seat_gave_up: bool,
    /// Occurrences of the tracked-position fallback (an in-vehicle tick whose
    /// car handle no longer resolves, tracked by the ped's position instead),
    /// and whether the current occurrence has been logged.
    fallbacks: u32,
    fallback_open: bool,
    /// The waiting state at a recorded jump over 50 m: the title's own
    /// transition owns the player; route time is frozen at the pre-jump row
    /// and no write to the player is made until the adoption or timeout.
    waiting: Option<Waiting>,
    /// Row index after which the next wait site is searched: a jump already
    /// waited at (adopted or timed out) is never waited at twice.
    wait_after: usize,
    /// Wait sites entered, transition adoptions made and waiting timeouts.
    waits: u32,
    wait_adopted: u32,
    wait_timeouts: u32,
    last_error_m: f32,
    last_actual: [f32; 3],
    last_recorded: [f32; 3],
}

impl State {
    fn new() -> Self {
        Self {
            clock: Clock::default(),
            cursor: Cursor::new(),
            next_event: 0,
            mode: Mode::OnFoot,
            resync: Resync::new(RESYNC_LIMIT),
            running: false,
            lane: Lane::new(),
            ticks: 0,
            teleports: 0,
            adoptions: 0,
            failed_spawns: 0,
            ended: false,
            limit_warned: false,
            previous_car: None,
            exit_hold: None,
            seat_tries: 0,
            seat_gave_up: false,
            fallbacks: 0,
            fallback_open: false,
            waiting: None,
            wait_after: 0,
            waits: 0,
            wait_adopted: 0,
            wait_timeouts: 0,
            last_error_m: 0.0,
            last_actual: [0.0; 3],
            last_recorded: [0.0; 3],
        }
    }
}

struct Play {
    path: PathBuf,
    track: Track,
    handlers: Handlers,
    base: usize,
    hook: ScriptHook,
    /// `LARP_SCRIPT_ROUTE_TRAFFIC`: what each tick clears of the world's
    /// traffic (`Traffic`, default `moving`).
    traffic: Traffic,
    spawn: Mutex<Option<SpawnState>>,
    state: Mutex<State>,
}

static PLAY: OnceLock<Play> = OnceLock::new();
/// What `script_interpret` was before the playback's detour stored the moved
/// prologue here.
static ORIGINAL_INTERPRET: AtomicUsize = AtomicUsize::new(0);
/// One playback tick at a time: a title call from inside a native's handler
/// must not start a second tick on this thread.
static TICKING: AtomicBool = AtomicBool::new(false);
static PANICKED: AtomicBool = AtomicBool::new(false);
/// `FRAME_NUMBER` of the last frame the playback ticked (`u32::MAX`: none yet).
static LAST_TICK_FRAME: AtomicU32 = AtomicU32::new(u32::MAX);

/// Installs the playback: places its own detour on `script_interpret` with
/// the reference's inner-call gate (where the title's live VM frame and
/// program exist), logs the loaded route and stores it; the first script tick
/// starts it. Returns false when a playback is already running or the
/// `script_interpret` detour is not placed.
pub fn start(loaded: Loaded, handlers: Handlers, base: usize, hook: ScriptHook) -> bool {
    let rows = loaded.track.len();
    let duration = loaded.track.duration();
    let segments = loaded.track.vehicle_segments();
    let teleports = loaded.track.teleport_count();
    let traffic = loaded.traffic.name();
    let f = &hook.script_interpret;
    // SAFETY: the table is for this exact image (its hash), mapped at
    // `base`; the prologue is whole instructions with no RIP-relative
    // operand and no branch into them, and no title code runs yet.
    match unsafe {
        larp_loader::detour(
            base + f.rva,
            f.entry,
            f.rip_relative,
            script_interpret_hook as *const () as usize,
            &ORIGINAL_INTERPRET,
        )
    } {
        Ok(()) => {}
        Err(e) => {
            tracing::warn!(
                target: LOG_TARGET,
                "script play: script_interpret at title+{:#x} not placed: {e}; playing nothing",
                f.rva
            );
            return false;
        }
    }
    let play = Play {
        path: loaded.path.clone(),
        track: loaded.track,
        handlers,
        base,
        hook,
        traffic: loaded.traffic,
        spawn: Mutex::new(None),
        state: Mutex::new(State::new()),
    };
    if PLAY.set(play).is_err() {
        tracing::warn!(target: LOG_TARGET, "script play: already loaded; the new route is not used");
        return false;
    }
    tracing::info!(
        target: LOG_TARGET,
        path = %loaded.path.display(),
        rows,
        duration_s = format_args!("{duration:.1}"),
        vehicle_segments = segments,
        teleports,
        traffic,
        site = format_args!("{:#x}", f.rva),
        "script play: route loaded"
    );
    true
}

/// Logs the playback's counters at exit (if it had started and not ended)
/// and hands host slot 0 back to the host/input script.
pub fn report() {
    let Some(play) = PLAY.get() else { return };
    larp_hle::modules::gameinput::set_route_pad(None);
    let state = play.state.lock().unwrap_or_else(|e| e.into_inner());
    if !state.clock.started() || state.ended {
        return;
    }
    tracing::info!(
        target: LOG_TARGET,
        ticks = state.ticks,
        cleared = state.lane.cleared.len(),
        teleports = state.teleports,
        adoptions = state.adoptions,
        fallbacks = state.fallbacks,
        waits = state.waits,
        wait_adopted = state.wait_adopted,
        wait_timeouts = state.wait_timeouts,
        resyncs = state.resync.count(),
        failed_spawns = state.failed_spawns,
        path = %play.path.display(),
        "script play: end at exit"
    );
}

fn snap_to(handlers: &Handlers, entity: [u64; 2], at: [f32; 3], heading_radians: f32) {
    let [xy, z] = vector(at);
    // SAFETY: verified handlers on the script thread; the reference's `put`
    // and `turn_to` layouts (heading in radians, as GET_ENTITY_HEADING).
    unsafe {
        handlers.call(
            NATIVE_SET_ENTITY_COORDS_NO_OFFSET,
            &[entity[0], entity[1], xy, z, 0, 0, 0, 0],
            0,
        );
        handlers.call(
            NATIVE_SET_ENTITY_HEADING,
            &[entity[0], entity[1], bits(heading_radians)],
            0,
        );
        handlers.call(NATIVE_REQUEST_COLLISION_AT_COORD, &[xy, z], 0);
    }
}

fn set_velocity_xy(handlers: &Handlers, entity: [u64; 2], x: f32, y: f32) {
    // The reference's `velocity`: keep the entity's current z, write the new
    // x/y as the packed vector cell.
    // SAFETY: verified handlers on the script thread.
    unsafe {
        let current = handlers.call(
            NATIVE_GET_ENTITY_VELOCITY,
            &[entity[0], entity[1], u32::MAX as u64],
            2,
        );
        let z = current.0[1];
        let xy = bits(x) | bits(y) << 32;
        handlers.call(
            NATIVE_SET_ENTITY_VELOCITY,
            &[entity[0], entity[1], xy, z],
            0,
        );
    }
}

fn reset_movement(handlers: &Handlers, ped: [u64; 2]) {
    // SAFETY: verified handlers on the script thread; the reference's
    // `reset_movement` layouts.
    unsafe {
        handlers.call(
            NATIVE_CLEAR_PED_DESIRED_MOVE_BLEND_RATIO,
            &[ped[0], ped[1]],
            0,
        );
        handlers.call(NATIVE_CLEAR_PED_MIN_MOVE_BLEND_RATIO, &[ped[0], ped[1]], 0);
    }
}

fn entity_exists(handlers: &Handlers, entity: [u64; 2]) -> bool {
    // SAFETY: verified HANDLER; no arguments beyond the entity.
    unsafe { handlers.call(NATIVE_DOES_ENTITY_EXIST, &entity, 1).0[0] & 0xff != 0 }
}

fn coords_of(handlers: &Handlers, entity: [u64; 2]) -> [f32; 3] {
    // SAFETY: verified getter on the script thread.
    unsafe {
        manhattan_coords(handlers.call(
            NATIVE_GET_ENTITY_COORDS,
            &[entity[0], entity[1], 1],
            2,
        ))
    }
}

fn heading_of(handlers: &Handlers, entity: [u64; 2]) -> f32 {
    // SAFETY: verified getter on the script thread.
    unsafe {
        f32::from_bits(
            handlers
                .call(NATIVE_GET_ENTITY_HEADING, &[entity[0], entity[1]], 1)
                .0[0] as u32,
        )
    }
}

/// The vehicle the title reports the ped in (`GET_VEHICLE_PED_IS_USING`, the
/// reference's `vehicle_of` layout `(ped, 0)`), or `[0, 0]` for none. A ped
/// the playback wrote its own coordinates for is reported as out of the car
/// (s36 play-3: `in_vehicle` 1 -> 0 at every recorded teleport).
fn vehicle_of(handlers: &Handlers, ped: [u64; 2]) -> [u64; 2] {
    // SAFETY: verified getter on the script thread, the reference's layout.
    let cells = unsafe {
        handlers.call(NATIVE_GET_VEHICLE_PED_IS_USING, &[ped[0], ped[1], 0], 2)
    };
    [cells.0[0], cells.0[1]]
}

/// Whether the tracked car handle still resolves: not `[0, 0]` and
/// `DOES_ENTITY_EXIST`. A car handle the title took away reads `(0, 0, 0)`
/// from `GET_ENTITY_COORDS` and must not be used as a seat target.
fn car_resolves(handlers: &Handlers, car: [u64; 2]) -> bool {
    car != [0, 0] && entity_exists(handlers, car)
}

/// Puts the ped in the car the playback is driving, by the pure `seat_plan`
/// over the title's own vehicle read: an unresolved car handle (the title took
/// it away; the read is `(0, 0, 0)`) takes no seat step and no write at all
/// (`Seat::Unresolved`), a ped already in the car is not written either (its
/// own coordinate write ejects it from the seat), a ped at the car is seated
/// with the reference's `seat` layout, and a ped further than `SEAT_RADIUS_M`
/// is first placed at the car's pose and heading, then seated
/// (`SET_PED_INTO_VEHICLE` from the door's radius only — the reference's
/// `board` refuses beyond 4 m). Returns the plan taken.
fn seat_at(
    handlers: &Handlers,
    ped: [u64; 2],
    car: [u64; 2],
    car_at: [f32; 3],
    car_heading: f32,
) -> Seat {
    let resolved = car_resolves(handlers, car);
    let in_car = resolved && vehicle_of(handlers, ped) == car;
    let ped_at = if resolved { coords_of(handlers, ped) } else { [0.0; 3] };
    let plan = seat_plan(in_car, resolved, ped_at, car_at);
    if plan == Seat::PlaceAndSeat {
        snap_to(handlers, ped, car_at, car_heading);
    }
    if plan == Seat::Seat || plan == Seat::PlaceAndSeat {
        // SAFETY: verified native on the script thread; the reference's
        // `seat` layout (driver's seat, u32::MAX).
        unsafe {
            handlers.call(
                NATIVE_SET_PED_INTO_VEHICLE,
                &[ped[0], ped[1], car[0], car[1], u64::from(u32::MAX)],
                0,
            );
        }
    }
    plan
}

/// The tracked-position check for an in-vehicle tick: the car's position while
/// the car handle resolves (`[0, 0]` or `DOES_ENTITY_EXIST` false means the
/// title took it away and the read is `(0, 0, 0)` — the bogus 7,152-7,225 m
/// errors of s36 play-3), the ped's own position otherwise (`tracked_position`).
/// An unresolved occurrence is counted once and logged once (`warn`, with the
/// tick's t, the dead car handle and the ped position read).
fn tracked_in_vehicle(
    state: &mut State,
    handlers: &Handlers,
    ped: [u64; 2],
    car: [u64; 2],
    t: f64,
) -> [f32; 3] {
    let car_at = coords_of(handlers, car);
    if car_resolves(handlers, car) {
        state.fallback_open = false;
        return tracked_position(true, true, car_at, car_at);
    }
    let ped_at = coords_of(handlers, ped);
    if !state.fallback_open {
        state.fallback_open = true;
        state.fallbacks += 1;
        tracing::warn!(
            target: LOG_TARGET,
            t = format_args!("{t:.2}"),
            car = format_args!("{:#x}:{:#x}", car[0], car[1]),
            ped_at = format_args!("({:.2}, {:.2}, {:.2})", ped_at[0], ped_at[1], ped_at[2]),
            fallbacks = state.fallbacks,
            "script play: the tracked car no longer resolves; tracking the ped's position"
        );
    }
    tracked_position(true, false, car_at, ped_at)
}

fn nearby_vehicles(handlers: &Handlers, ped: [u64; 2], mut visit: impl FnMut([u64; 2])) {
    let mut result = Cells::zeros();
    let address = result.0.as_mut_ptr() as u64;
    // The reference's `nearby`: the entity, a writable result object and
    // u32::MAX (three cells for vehicles).
    // SAFETY: verified getter; the result object is 16 cells on our stack.
    unsafe {
        handlers.call(
            NATIVE_GET_PED_NEARBY_VEHICLES,
            &[ped[0], ped[1], address],
            0,
        );
    }
    let array = result.0[0];
    if array == 0 {
        return;
    }
    let mut header = [0u8; 40];
    if !read_bytes(array, &mut header) {
        return;
    }
    let count = u64::from_le_bytes(header[16..24].try_into().unwrap_or_default());
    if !(1..=512).contains(&count) {
        return;
    }
    let n = count.min(48) as usize;
    let mut buf = [0u8; 16 * 48];
    if !read_bytes(array.saturating_add(40), &mut buf[..16 * n]) {
        return;
    }
    for item in buf[..16 * n].as_chunks::<16>().0 {
        let entity = [
            u64::from_le_bytes(item[..8].try_into().unwrap_or_default()),
            u64::from_le_bytes(item[8..].try_into().unwrap_or_default()),
        ];
        if entity != ped && entity != [0, 0] && entity_exists(handlers, entity) {
            visit(entity);
        }
    }
}

fn ambient(handlers: &Handlers, ped: [u64; 2], car: [u64; 2]) -> bool {
    let mission = |entity: [u64; 2]| {
        // SAFETY: verified getter on the script thread.
        unsafe {
            handlers
                .call(NATIVE_GET_ENTITY_POPULATION_TYPE, &entity, 1)
                .0[0] as u32
                == 7
        }
    };
    if mission(car) {
        return false;
    }
    // SAFETY: verified getter on the script thread.
    let seats = unsafe {
        handlers
            .call(NATIVE_GET_VEHICLE_MAX_PASSENGERS, &car, 1)
            .0[0] as i32
    };
    if !(0..=48).contains(&seats) {
        return false;
    }
    for seat in -1..seats {
        // SAFETY: verified getter on the script thread.
        let person = unsafe {
            let cells = handlers.call(
                NATIVE_GET_PED_IN_VEHICLE_SEAT,
                &[car[0], car[1], seat as u64],
                2,
            );
            [cells.0[0], cells.0[1]]
        };
        if person == [0, 0] || !entity_exists(handlers, person) {
            continue;
        }
        let player = unsafe {
            handlers.call(NATIVE_IS_PED_A_PLAYER, &person, 1).0[0] & 0xff != 0
        };
        if person == ped || player || mission(person) {
            return false;
        }
    }
    true
}

fn corridor(track: &Track, t: f64) -> Vec<CorridorPoint> {
    (0..LANE_SAMPLES)
        .map(|i| {
            let tt = t + i as f64 * f64::from(LANE_STEP_S);
            let pose = track.pose_at(tt);
            let next = track.pose_at(tt + 0.05);
            let ahead = 0.05_f64;
            if pose.in_vehicle {
                CorridorPoint {
                    at: pose.vehicle,
                    velocity: [pose.vehicle_velocity[0], pose.vehicle_velocity[1]],
                }
            } else {
                let at = pose.ped;
                let d = [
                    (next.ped[0] - at[0]) as f64 / ahead,
                    (next.ped[1] - at[1]) as f64 / ahead,
                ];
                CorridorPoint {
                    at,
                    velocity: [d[0] as f32, d[1] as f32],
                }
            }
        })
        .collect()
}

fn lane_reserve(
    handlers: &Handlers,
    lane: &mut Lane,
    track: &Track,
    ped: [u64; 2],
    t: f64,
    current_car: Option<[u64; 2]>,
    previous_car: Option<[u64; 2]>,
    mode: Traffic,
    in_vehicle: bool,
) {
    for Pending { car, height, gap } in lane.pending.drain(..) {
        let removed = !entity_exists(handlers, car) || coords_of(handlers, car)[2] < height - 30.0;
        if removed {
            lane.cleared.insert(car);
        }
        tracing::info!(target: LOG_TARGET, t = format_args!("{t:.2}"), gap = format_args!("{gap:.1}"), removed, "script play: lane");
    }
    if !mode.clears_lane() {
        return;
    }
    if lane.original.is_none() {
        // SAFETY: verified getter on the script thread.
        let cells = unsafe { handlers.call(NATIVE_GET_PLAYERS_LAST_VEHICLE, &[], 2) };
        lane.original = Some([cells.0[0], cells.0[1]]);
    }
    if !in_vehicle {
        return;
    }
    if t < lane.next {
        return;
    }
    lane.next = t + f64::from(LANE_STEP_S);
    // The `moving` mode's small corridor ahead: the reference's corridor
    // truncated to `LANE_AHEAD_M` of the route from the current point. The
    // reference's scouting steps (`LANE_SAMPLES / 2`, `LANE_SAMPLES - 1`) go
    // through `scout_goal`, which clamps to the kept length: a fast stretch
    // keeps fewer than 26 points, and indexing 13 or 25 directly would panic
    // (verifier F1: the len-13 corridor at t≈110.4 s on route-ourpath-2.csv).
    let route = corridor_ahead(&corridor(track, t));
    if route.is_empty() {
        return;
    }
    lane.cars.clear();
    let mut scout = ped;
    for ahead in [Some(LANE_SAMPLES / 2), Some(LANE_SAMPLES - 1), None] {
        nearby_vehicles(handlers, scout, |other| {
            if Some(other) != current_car
                && Some(other) != previous_car
                && Some(other) != lane.original
                && !lane.cars.iter().any(|&(id, _)| id == other)
            {
                lane.cars.push((other, coords_of(handlers, other)));
            }
        });
        let Some(point) = ahead.and_then(|step| scout_goal(&route, step)) else {
            break;
        };
        let goal = point.at;
        let mut best = distance3(coords_of(handlers, scout), goal);
        let mut driver = None;
        for &(car, pos) in &lane.cars {
            let d = distance3(pos, goal);
            if d < best {
                // SAFETY: verified getter on the script thread.
                let cells = unsafe { handlers.call(NATIVE_GET_DRIVER_OF_VEHICLE, &car, 2) };
                let next = [cells.0[0], cells.0[1]];
                if next != [0, 0] && next != scout && entity_exists(handlers, next) {
                    best = d;
                    driver = Some(next);
                }
            }
        }
        let Some(next) = driver else {
            break;
        };
        scout = next;
    }
    let mut deferred = Vec::new();
    for &(other, pos) in &lane.cars {
        if !entity_exists(handlers, other) {
            continue;
        }
        let velocity = unsafe {
            manhattan_coords(handlers.call(
                NATIVE_GET_ENTITY_VELOCITY,
                &[other[0], other[1], u32::MAX as u64],
                2,
            ))
        };
        if intercepts(&route, pos, velocity)
            && ambient(handlers, ped, other)
            && lane_may_defer(mode, in_vehicle, velocity, distance3(route[0].at, pos))
        {
            let [x, y, z] = pos;
            let [xy, below] = vector([x, y, z - 65.0]);
            // SAFETY: verified writer on the script thread; the reference's
            // lane deferral layout.
            unsafe {
                handlers.call(
                    NATIVE_SET_ENTITY_COORDS_NO_OFFSET_DEFERRED,
                    &[other[0], other[1], xy, below, 1, 1, 0, bits(-1.0)],
                    0,
                );
            }
            deferred.push(Pending {
                car: other,
                height: z,
                gap: distance3(route[0].at, pos),
            });
        }
    }
    for pending in deferred {
        lane.pending.push(pending);
    }
}

/// Each tick's deterministic world clearing, by the `LARP_SCRIPT_ROUTE_TRAFFIC`
/// mode (`Traffic`, default `moving`):
///
/// - `off`: no clearing natives at all — no density write, no lane read or
///   deferral; the world's traffic is the player's.
/// - `density`: the reference's per-tick `no_population` only — the five
///   density multipliers at 0.0 (no new ambient traffic spawns), no lane.
/// - `moving` (**default**): the five density multipliers at 0.0 plus the
///   lane corridor deferral, restricted by the pure `lane_may_defer`: only
///   while the playback is in a vehicle (`Mode::InVehicle`), only for moving
///   ambient vehicles (velocity magnitude above `MOVING_MPS`; parked or
///   stationary cars are never deferred) and only within `LANE_AHEAD_M`
///   (20 m: the corridor is truncated to `corridor_ahead`). The reference's
///   ambient exclusions still apply: no mission-population car, no
///   ped/player/mission occupant, and never the player's last vehicle
///   (`GET_PLAYERS_LAST_VEHICLE`, the save's own car), the car being driven
///   or the previous segment's car.
///
/// No entity-deleting native is called (a `CLEAR_AREA` over 300 m deleted
/// entities the title still held and faulted a worker thread) and no one-time
/// street clear either: the reference clears 300 m because its routes lay the
/// world out themselves, while this route starts from a save whose car and
/// mission cars must survive.
fn clear_world(play: &Play, state: &mut State, ped: [u64; 2], t: f64) {
    let handlers = &play.handlers;
    let mode = play.traffic;
    if mode.clears_density() {
        // SAFETY: verified writers on the script thread; one cell per call.
        unsafe {
            for id in [
                NATIVE_SET_PED_DENSITY_MULTIPLIER_THIS_FRAME,
                NATIVE_SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME,
                NATIVE_SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
                NATIVE_SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
                NATIVE_SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
            ] {
                handlers.call(id, &[bits(0.0)], 0);
            }
        }
    }
    let current_car = match state.mode {
        Mode::InVehicle(car) | Mode::Exiting { car, .. } => Some(car),
        _ => None,
    };
    if state.waiting.is_some() {
        // While waiting at a recorded transition the title owns the player:
        // the density write stays, the lane is not touched at all.
        return;
    }
    let in_vehicle = matches!(state.mode, Mode::InVehicle(_));
    lane_reserve(
        handlers,
        &mut state.lane,
        &play.track,
        ped,
        t,
        current_car,
        state.previous_car,
        mode,
        in_vehicle,
    );
}

/// The nearest existing vehicle to the recorded vehicle pose within
/// [`ENTER_RADIUS_M`], from the nearby-vehicle list around the ped (verified
/// getters only: `GET_PED_NEARBY_VEHICLES`, `DOES_ENTITY_EXIST`,
/// `GET_ENTITY_COORDS`), skipping the previous segment's car.
fn existing_vehicle(
    handlers: &Handlers,
    ped: [u64; 2],
    pose: [f32; 3],
    previous: Option<[u64; 2]>,
) -> Option<([u64; 2], f32)> {
    let mut candidates: Vec<([u64; 2], [f32; 3])> = Vec::new();
    nearby_vehicles(handlers, ped, |car| {
        if Some(car) != previous {
            candidates.push((car, coords_of(handlers, car)));
        }
    });
    choose_vehicle(&candidates, pose, ENTER_RADIUS_M, previous)
}

fn create_vehicle(
    handlers: &Handlers,
    base: usize,
    pose: [f32; 3],
    heading_radians: f32,
    token: u32,
) -> Result<Box<[u64; 4]>, String> {
    // The reference's `spawn_vehicle` create block (larp_game::script_play
    // `spawn_cells`): the heading is the recorded radian value unchanged.
    let cells = spawn_cells(TEMPESTA, pose, heading_radians, token);
    // SAFETY: verified create native on the script thread; one result cell.
    let task = unsafe { handlers.call(NATIVE_VI_CREATE_VEHICLE_ASYNC, &cells, 1).0[0] };
    if task == 0 || !read_bytes(task, &mut [0u8; 0x40]) {
        return Err("the vehicle create native gave no task".into());
    }
    let mut holder = Box::new([0u64; 4]);
    let pin: extern "win64" fn(*mut u64, u64) =
        // SAFETY: the table's verified pin helper at its .pdata function start.
        unsafe { std::mem::transmute(base + PIN_RVA) };
    // SAFETY: live task and a holder of ours, the reference's layout.
    pin(holder.as_mut_ptr(), task);
    if holder[0] as u32 == 0 {
        return Err("the vehicle create task could not be held".into());
    }
    Ok(holder)
}

fn poll_task(base: usize, spawn: &mut SpawnState) -> Result<Option<[u64; 2]>, String> {
    let Some(holder) = spawn.held.as_mut() else {
        return Ok(None);
    };
    let handle = holder[0] as u32;
    let Some(at) = resolve_strong(handle) else {
        return Ok(None);
    };
    let mut q = [0u64; 8];
    if !read_block(at, &mut q) {
        return Ok(None);
    }
    // Task layout: status byte +0x12 (5 done), +0x20 error, +0x28 entity.
    if (q[2] >> 16) & 0xff != 5 {
        return Ok(None);
    }
    let unpin: extern "win64" fn(*mut u64, u64) =
        // SAFETY: verified helper at its .pdata function start.
        unsafe { std::mem::transmute(base + UNPIN_RVA) };
    // SAFETY: live holder and the task's status is done.
    unpin(holder.as_mut_ptr(), 0);
    spawn.released = true;
    spawn.held = None;
    if q[4] != 0 {
        return Err("the title refused the vehicle".into());
    }
    let vehicle = [q[5], q[6]];
    if vehicle == [0, 0] {
        return Err("the vehicle create gave none".into());
    }
    Ok(Some(vehicle))
}

fn progress_spawn(
    play: &Play,
    thread: usize,
    spawn: &mut SpawnState,
) -> Result<Option<[u64; 2]>, String> {
    if spawn.held.is_none() && !spawn.released {
        // The reference's `SpawnTokenWait`: the calling program's task token
        // is looked up on the tick that calls the create, and its absence is
        // waited out (the token is local to its program). On the inner
        // interpreter tick the program is live, so the wait is normally none.
        let reason = match current_program(thread) {
            Some(program) => match find_token(program, SPAWN_TASK_HASH) {
                Some(token) => {
                    let holder = create_vehicle(
                        &play.handlers,
                        play.base,
                        spawn.pose,
                        spawn.heading_radians,
                        token,
                    )?;
                    spawn.held = Some(holder);
                    spawn.since = Instant::now();
                    tracing::info!(
                        target: LOG_TARGET,
                        pose = format_args!("({:.2}, {:.2}, {:.2})", spawn.pose[0], spawn.pose[1], spawn.pose[2]),
                        heading_rad = format_args!("{:.3}", spawn.heading_radians),
                        model = format_args!("{:#x}", TEMPESTA),
                        program = format_args!("{program:#x}"),
                        token,
                        "script play: spawning the vehicle"
                    );
                    None
                }
                None => Some("the live script program has no vehicle task token".to_owned()),
            },
            None => Some("the script thread has no live program".to_owned()),
        };
        if let Some(reason) = reason {
            if spawn.since.elapsed().as_secs_f64() > SPAWN_WAIT_S {
                return Err(format!("{reason} after {SPAWN_WAIT_S} s"));
            }
            if !spawn.waiting_logged {
                spawn.waiting_logged = true;
                tracing::info!(target: LOG_TARGET, reason = %reason, "script play: waiting for the vehicle task token");
            }
            return Ok(None);
        }
    }
    if spawn.since.elapsed().as_secs_f64() > SPAWN_WAIT_S {
        return Err(format!("the vehicle was not made in {SPAWN_WAIT_S} s"));
    }
    poll_task(play.base, spawn)
}

/// One playback tick: the state machine.
///
/// # Safety
/// Called on the title's script thread from [`tick_inner`]'s gate, with the
/// handlers verified at install; the writes are the playback itself.
unsafe fn tick(play: &Play, thread: usize, frame: u32, ped: [u64; 2]) {
    let mut state = play.state.lock().unwrap_or_else(|e| e.into_inner());
    if state.ended {
        return;
    }
    let first = play.track.first_seconds();
    if !state.clock.started() {
        state.clock.start();
        tracing::info!(
            target: LOG_TARGET,
            frame,
            t = format_args!("{:.3}", first),
            path = %play.path.display(),
            "script play: start"
        );
    }
    // The invincible player and the wanted level, once at start (the
    // reference's `Run::prepare` / `benchmark_conditions` with
    // `BENCHMARK_MAX_WANTED_LEVEL` 0, and its `restore`'
    // `CLEAR_PLAYER_WANTED_LEVEL` so no stars the save carried survive).
    if state.ticks == 0 {
        // SAFETY: verified writers on the script thread; the reference's
        // layouts (invincible: ped + flag; clear wanted: the ped's two cells).
        unsafe {
            play.handlers
                .call(NATIVE_SET_ENTITY_INVINCIBLE, &[ped[0], ped[1], 1], 0);
            play.handlers
                .call(NATIVE_CLEAR_PLAYER_WANTED_LEVEL, &[ped[0], ped[1]], 0);
        }
    }
    // The reference's `SetMaxWantedLevel(0)` every tick: a bump or a contact
    // with the title's traffic gives no stars.
    // SAFETY: verified writer on the script thread, one cell: level 0.
    unsafe {
        play.handlers.call(NATIVE_SET_MAX_WANTED_LEVEL, &[0], 0);
    }
    let mut t = state.clock.t(first);
    let now_s = state.clock.wall_s();

    // Yield at the next recorded jump over 50 m: when the cursor reaches the
    // row before it, freeze route time there before the jump's teleport or
    // transition can fire. The title's own transition owns the player until
    // the actual position matches a recorded pose at/after the jump (adopt)
    // or the wait times out (the recorded teleport is the fallback). A spawn
    // in progress has its own clock pause and is never interrupted.
    if state.waiting.is_none() && !matches!(state.mode, Mode::Spawning) {
        let from = state.wait_after.max(state.cursor.index() + 1);
        if let Some(jump) = next_wait_jump(&play.track, from)
            && t >= jump.from_time
        {
            state.cursor.seek(&play.track, jump.from_time);
            state.clock.pause_at(first, jump.from_time);
            state.waiting = Some(Waiting::begin(jump, now_s));
            state.waits += 1;
            state.running = false;
            state.resync.reset();
            t = jump.from_time;
            tracing::info!(
                target: LOG_TARGET,
                t = format_args!("{t:.2}"),
                row = jump.jump_row,
                before_row = jump.before_row,
                jump_m = format_args!("{:.1}", jump.jump_m),
                jump_t = format_args!("{:.2}", jump.jump_time),
                waits = state.waits,
                "script play: waiting at the recorded jump"
            );
        }
    }

    clear_world(play, &mut state, ped, t);

    // The waiting state: no write to the player at all (no teleport,
    // re-sync, seat/re-seat, exit placement or lane); the recorded pad
    // buttons keep replaying so the title's own prompts and cutscene skips
    // still reach it. Each tick checks the actual position for a recorded
    // pose at/after the jump.
    if let Some(wait) = state.waiting {
        let handlers = &play.handlers;
        let in_vehicle = matches!(state.mode, Mode::InVehicle(_));
        let tracked_car = match state.mode {
            Mode::InVehicle(car) if car_resolves(handlers, car) => Some(car),
            _ => None,
        };
        let actual = match tracked_car {
            Some(car) => coords_of(handlers, car),
            None => coords_of(handlers, ped),
        };
        match wait_step(&play.track, &wait, actual, in_vehicle, now_s) {
            WaitStep::KeepWaiting => {
                let mut pad = larp_hle::modules::gameinput::RoutePad::default();
                pad.buttons |= play.track.buttons_at(t);
                larp_hle::modules::gameinput::set_route_pad(Some(pad));
                let pose = play.track.row_pose(wait.jump.before_row);
                let recorded = if pose.in_vehicle { pose.vehicle } else { pose.ped };
                let error_m = distance3(actual, recorded);
                state.last_error_m = error_m;
                state.last_actual = actual;
                state.last_recorded = recorded;
                state.ticks += 1;
                if state.ticks.is_multiple_of(LOG_TICKS) {
                    tracing::info!(
                        target: LOG_TARGET,
                        frame,
                        t = format_args!("{t:.2}"),
                        recorded = format_args!("({:.2}, {:.2}, {:.2})", recorded[0], recorded[1], recorded[2]),
                        actual = format_args!("({:.2}, {:.2}, {:.2})", actual[0], actual[1], actual[2]),
                        error_m = format_args!("{error_m:.2}"),
                        cleared = state.lane.cleared.len(),
                        teleports = state.teleports,
                        adoptions = state.adoptions,
                        fallbacks = state.fallbacks,
                        waits = state.waits,
                        wait_adopted = state.wait_adopted,
                        wait_timeouts = state.wait_timeouts,
                        resyncs = state.resync.count(),
                        waiting = true,
                        "script play: ticks"
                    );
                }
                return;
            }
            WaitStep::Adopt { time, error_m } => {
                state.waiting = None;
                state.wait_after = wait.jump.jump_row + 1;
                state.clock.resume();
                state.clock.skip(time - wait.jump.from_time);
                state.cursor.seek(&play.track, time);
                state.next_event = next_event_after(&play.track, time);
                let pose = play.track.row_pose(state.cursor.index());
                match state.mode {
                    Mode::InVehicle(car) if !pose.in_vehicle => {
                        state.mode = Mode::OnFoot;
                        state.previous_car = Some(car);
                        state.seat_tries = 0;
                        state.seat_gave_up = false;
                        state.running = false;
                        state.fallback_open = false;
                    }
                    Mode::Exiting { car, .. } if !pose.in_vehicle => {
                        state.mode = Mode::OnFoot;
                        state.previous_car = Some(car);
                        state.running = false;
                        state.fallback_open = false;
                    }
                    Mode::Exiting { car, .. } => {
                        state.mode = Mode::InVehicle(car);
                        state.seat_tries = 0;
                        state.seat_gave_up = false;
                    }
                    _ => {}
                }
                state.exit_hold = None;
                state.resync.reset();
                state.wait_adopted += 1;
                tracing::info!(
                    target: LOG_TARGET,
                    from = format_args!("{:.2}", wait.jump.from_time),
                    t = format_args!("{time:.2}"),
                    row = wait.jump.jump_row,
                    jump_m = format_args!("{:.1}", wait.jump.jump_m),
                    matched_m = format_args!("{error_m:.1}"),
                    in_vehicle = pose.in_vehicle,
                    waits = state.waits,
                    wait_adopted = state.wait_adopted,
                    "script play: adopted the title's transition"
                );
                t = state.clock.t(first);
            }
            WaitStep::Timeout => {
                state.waiting = None;
                state.wait_after = wait.jump.jump_row + 1;
                state.clock.resume();
                state.wait_timeouts += 1;
                tracing::warn!(
                    target: LOG_TARGET,
                    t = format_args!("{:.2}", wait.jump.from_time),
                    row = wait.jump.jump_row,
                    jump_m = format_args!("{:.1}", wait.jump.jump_m),
                    waited_s = format_args!("{:.1}", wait.waited_s(now_s)),
                    wait_timeouts = state.wait_timeouts,
                    "script play: waiting timed out; falling back to the recorded teleport"
                );
                t = state.clock.t(first);
            }
        }
    }

    // Events crossed up to t, in row order.
    while state.next_event < play.track.events().len()
        && play.track.events()[state.next_event].time <= t
    {
        let event = play.track.events()[state.next_event];
        state.next_event += 1;
        let pose = play.track.row_pose(event.row);
        match event.kind {
            EventKind::Teleport => {
                let handlers = &play.handlers;
                match state.mode {
                    Mode::InVehicle(car) => {
                        snap_to(handlers, car, pose.vehicle, pose.vehicle_heading);
                        // A ped seated in the car rides with it and is not
                        // written: its own coordinate write ejects it from the
                        // seat (measured at every recorded teleport in s36
                        // play-3, in_vehicle 1 -> 0 in the same frame), after
                        // which the exit cannot release it. A ped out of the
                        // car is placed at the car and seated.
                        let plan =
                            seat_at(handlers, ped, car, pose.vehicle, pose.vehicle_heading);
                        if plan != Seat::Seated && plan != Seat::Unresolved {
                            tracing::info!(
                                target: LOG_TARGET,
                                t = format_args!("{:.2}", event.time),
                                row = event.row,
                                car = format_args!("{:#x}:{:#x}", car[0], car[1]),
                                plan = ?plan,
                                "script play: the teleport re-seated the ped in the car"
                            );
                        }
                        state.seat_tries = 0;
                        state.seat_gave_up = false;
                    }
                    Mode::Exiting { car, .. } => {
                        snap_to(handlers, car, pose.vehicle, pose.vehicle_heading);
                    }
                    _ => snap_to(handlers, ped, pose.ped, pose.ped_heading),
                }
                state.teleports += 1;
                state.resync.reset();
                tracing::info!(
                    target: LOG_TARGET,
                    t = format_args!("{:.2}", event.time),
                    row = event.row,
                    in_vehicle = pose.in_vehicle,
                    at = format_args!("({:.2}, {:.2}, {:.2})", pose.ped[0], pose.ped[1], pose.ped[2]),
                    "script play: teleport"
                );
            }
            EventKind::EnterVehicle => {
                let handlers = &play.handlers;
                // An existing vehicle near the recorded vehicle pose (the
                // save's own car at the first segment): seat the ped in it and
                // drive it, no spawn. The reference's `seat` and invincible
                // layouts; the clock is not paused.
                if let Some((car, distance)) =
                    existing_vehicle(handlers, ped, pose.vehicle, state.previous_car)
                {
                    // SAFETY: verified natives on the script thread; the
                    // reference's `invincible` layout.
                    unsafe {
                        handlers.call(NATIVE_SET_ENTITY_INVINCIBLE, &[car[0], car[1], 1], 0);
                    }
                    // The ped is seated through the seat plan: at the car it
                    // is seated in place, further away it is placed at the
                    // car first (a seat from 9.73 m did not take in play-3,
                    // t=420.02).
                    let plan =
                        seat_at(handlers, ped, car, coords_of(handlers, car), heading_of(handlers, car));
                    state.mode = Mode::InVehicle(car);
                    state.running = false;
                    state.resync.reset();
                    state.seat_tries = 0;
                    state.seat_gave_up = false;
                    tracing::info!(
                        target: LOG_TARGET,
                        t = format_args!("{:.2}", event.time),
                        row = event.row,
                        car = format_args!("{:#x}:{:#x}", car[0], car[1]),
                        distance_m = format_args!("{distance:.2}"),
                        plan = ?plan,
                        at = format_args!("({:.2}, {:.2}, {:.2})", pose.vehicle[0], pose.vehicle[1], pose.vehicle[2]),
                        heading_rad = format_args!("{:.3}", pose.vehicle_heading),
                        "script play: entering an existing vehicle"
                    );
                    continue;
                }
                state.clock.pause_at(first, event.time);
                t = event.time;
                state.cursor.at(&play.track, t);
                state.running = false;
                let mut spawn = SpawnState::new(pose.vehicle, pose.vehicle_heading);
                spawn.since = Instant::now();
                state.mode = Mode::Spawning;
                *play.spawn.lock().unwrap_or_else(|e| e.into_inner()) = Some(spawn);
                tracing::info!(
                    target: LOG_TARGET,
                    t = format_args!("{:.2}", event.time),
                    row = event.row,
                    at = format_args!("({:.2}, {:.2}, {:.2})", pose.vehicle[0], pose.vehicle[1], pose.vehicle[2]),
                    heading_rad = format_args!("{:.3}", pose.vehicle_heading),
                    "script play: enter vehicle"
                );
                break;
            }
            EventKind::ExitVehicle => {
                if let Mode::InVehicle(car) = state.mode {
                    let handlers = &play.handlers;
                    // SAFETY: verified natives on the script thread; the
                    // reference's release layouts.
                    unsafe {
                        handlers.call(
                            NATIVE_CLEAR_PED_TASKS_IMMEDIATELY,
                            &[ped[0], ped[1], 0, 0],
                            0,
                        );
                        handlers.call(NATIVE_SET_ENTITY_INVINCIBLE, &[car[0], car[1], 0], 0);
                        let mut handle = car;
                        let ptr = (&mut handle as *mut [u64; 2]) as u64;
                        handlers.call(NATIVE_SET_ENTITY_AS_NO_LONGER_NEEDED, &[ptr], 0);
                    }
                    state.previous_car = Some(car);
                    state.running = false;
                    state.resync.reset();
                    state.seat_tries = 0;
                    state.seat_gave_up = false;
                    // The ped is placed on the recorded pose only once the
                    // title reports it out of every vehicle: the Exiting block
                    // below makes the first clear + read this tick, and while a
                    // vehicle is named the clear repeats (bounded, logged) and
                    // the clock and events carry on.
                    let in_vehicle = vehicle_of(handlers, ped) != [0, 0];
                    tracing::info!(
                        target: LOG_TARGET,
                        t = format_args!("{:.2}", event.time),
                        row = event.row,
                        at = format_args!("({:.2}, {:.2}, {:.2})", pose.ped[0], pose.ped[1], pose.ped[2]),
                        heading_rad = format_args!("{:.3}", pose.ped_heading),
                        in_vehicle,
                        "script play: exit vehicle"
                    );
                    state.mode = Mode::Exiting { car, pose, release: ExitRelease::new(EXIT_RELEASE_LIMIT) };
                }
            }
        }
    }

    // An exit whose ped the title still holds in a vehicle: repeat the clear
    // and read the title's own vehicle handle until it is null, then place
    // the ped on the exit pose (the reference's `release` / `board` shape).
    if let Mode::Exiting { car, pose, mut release } = state.mode {
        let handlers = &play.handlers;
        // SAFETY: verified native on the script thread; the reference's
        // release layout.
        unsafe {
            handlers.call(NATIVE_CLEAR_PED_TASKS_IMMEDIATELY, &[ped[0], ped[1], 0, 0], 0);
        }
        let in_vehicle = vehicle_of(handlers, ped) != [0, 0];
        match release.step(in_vehicle) {
            ExitStep::Retry => {
                state.mode = Mode::Exiting { car, pose, release };
                larp_hle::modules::gameinput::set_route_pad(Some(
                    larp_hle::modules::gameinput::RoutePad {
                        buttons: play.track.buttons_at(t),
                        ..Default::default()
                    },
                ));
                return;
            }
            step => {
                if step == ExitStep::GiveUp {
                    tracing::warn!(
                        target: LOG_TARGET,
                        t = format_args!("{t:.2}"),
                        car = format_args!("{:#x}:{:#x}", car[0], car[1]),
                        tries = release.tries(),
                        "script play: the ped is still in a vehicle at the exit limit; placing it anyway"
                    );
                }
                snap_to(handlers, ped, pose.ped, pose.ped_heading);
                state.mode = Mode::OnFoot;
                state.previous_car = Some(car);
                state.exit_hold = Some((pose.ped, 0));
                state.resync.reset();
                tracing::info!(
                    target: LOG_TARGET,
                    t = format_args!("{t:.2}"),
                    car = format_args!("{:#x}:{:#x}", car[0], car[1]),
                    tries = release.tries(),
                    in_vehicle,
                    "script play: the exit released the ped and placed it"
                );
            }
        }
    }

    // A spawn in progress: poll the task; once the car exists and the ped is
    // seated, resume the route clock.
    if let Mode::Spawning = state.mode {
        let mut slot = play.spawn.lock().unwrap_or_else(|e| e.into_inner());
        let done = match slot.as_mut() {
            Some(spawn) => progress_spawn(play, thread, spawn),
            None => Err("no vehicle spawn state".to_owned()),
        };
        match done {
            Ok(Some(car)) => {
                let handlers = &play.handlers;
                // The reference's `spawn_car` post-create setup.
                // SAFETY: verified natives on the script thread; reference layouts.
                unsafe {
                    handlers.call(NATIVE_SET_VEHICLE_DOORS_LOCKED, &[car[0], car[1], 1], 0);
                    handlers.call(NATIVE_SET_VEHICLE_NEEDS_KEYS, &[car[0], car[1], 0], 0);
                    handlers.call(NATIVE_SET_VEHICLE_NEVER_UNLOCKS, &[car[0], car[1], 0], 0);
                    handlers.call(NATIVE_SET_ENTITY_INVINCIBLE, &[car[0], car[1], 1], 0);
                    handlers.call(
                        NATIVE_SET_PED_INTO_VEHICLE,
                        &[ped[0], ped[1], car[0], car[1], u64::from(u32::MAX)],
                        0,
                    );
                }
                *slot = None;
                drop(slot);
                state.mode = Mode::InVehicle(car);
                state.resync.reset();
                state.clock.resume();
                t = state.clock.t(first);
                tracing::info!(
                    target: LOG_TARGET,
                    t = format_args!("{t:.2}"),
                    car = format_args!("{:#x}:{:#x}", car[0], car[1]),
                    "script play: vehicle ready, ped seated"
                );
            }
            Ok(None) => {
                larp_hle::modules::gameinput::set_route_pad(Some(
                    larp_hle::modules::gameinput::RoutePad {
                        buttons: play.track.buttons_at(t),
                        ..Default::default()
                    },
                ));
                return;
            }
            Err(error) => {
                *slot = None;
                drop(slot);
                state.failed_spawns += 1;
                tracing::warn!(
                    target: LOG_TARGET,
                    t = format_args!("{t:.2}"),
                    error = %error,
                    "script play: no vehicle for the segment; stopping the route"
                );
                finish(&mut state, t, "no vehicle for the segment");
                return;
            }
        }
    }

    if play.track.finished(t) {
        finish(&mut state, t, "the last sample");
        return;
    }

    let pose = state.cursor.at(&play.track, t);
    let handlers = &play.handlers;
    let mut pad = larp_hle::modules::gameinput::RoutePad::default();
    // The position the adoption, re-sync and divergence checks use: in a
    // vehicle the car while its handle resolves, the ped's own position when
    // it no longer does (`tracked_position`).
    let mut actual = match state.mode {
        Mode::InVehicle(car) => tracked_in_vehicle(&mut state, handlers, ped, car, t),
        _ => {
            // Out of a vehicle: the next in-vehicle unresolved car is a new
            // occurrence.
            state.fallback_open = false;
            coords_of(handlers, ped)
        }
    };
    match state.mode {
        Mode::OnFoot => {
            let heading_radians = heading_of(handlers, ped);
            let target = play.track.pose_at(t + WALK_LOOKAHEAD_S).ped;
            let command = foot_command(actual, heading_radians, target, pose.ped_speed);
            if state.running != command.running {
                reset_movement(handlers, ped);
                state.running = command.running;
            }
            if command.running {
                // SAFETY: verified writers on the script thread; the
                // reference's `walk` min/desired move-blend layouts.
                unsafe {
                    handlers.call(
                        NATIVE_SET_PED_MIN_MOVE_BLEND_RATIO,
                        &[ped[0], ped[1], bits(2.1)],
                        0,
                    );
                    handlers.call(
                        NATIVE_SET_PED_DESIRED_MOVE_BLEND_RATIO,
                        &[ped[0], ped[1], bits(2.2)],
                        0,
                    );
                }
            }
            set_velocity_xy(handlers, ped, command.velocity[0], command.velocity[1]);
            pad.left_x = command.stick_x;
            pad.left_y = command.stick_y;
            actual = coords_of(handlers, ped);
        }
        Mode::InVehicle(car) => {
            // The ped rides in the car being driven: a ped the title reports
            // out of it (a teleport's own coordinate write, an existing-car
            // seat from a distance) is placed at the car and seated, at most
            // `SEAT_RETRIES` ticks per episode; then the car is driven anyway.
            // A car handle that no longer resolves (the title took it away)
            // takes no seat step and no write at all — the ped-position
            // fallback (`tracked_in_vehicle`) is what the tick tracks.
            if !car_resolves(handlers, car) {
                state.seat_tries = 0;
                state.seat_gave_up = false;
            } else if vehicle_of(handlers, ped) != car {
                if state.seat_tries < SEAT_RETRIES {
                    state.seat_tries += 1;
                    let plan = seat_at(
                        handlers,
                        ped,
                        car,
                        coords_of(handlers, car),
                        heading_of(handlers, car),
                    );
                    if state.seat_tries == 1 {
                        tracing::info!(
                            target: LOG_TARGET,
                            t = format_args!("{t:.2}"),
                            car = format_args!("{:#x}:{:#x}", car[0], car[1]),
                            plan = ?plan,
                            "script play: the ped is not in the car; seating it"
                        );
                    }
                } else if !state.seat_gave_up {
                    state.seat_gave_up = true;
                    tracing::warn!(
                        target: LOG_TARGET,
                        t = format_args!("{t:.2}"),
                        car = format_args!("{:#x}:{:#x}", car[0], car[1]),
                        tries = state.seat_tries,
                        "script play: the ped is still not in the car; driving it anyway"
                    );
                }
            } else if state.seat_tries > 0 {
                state.seat_tries = 0;
                state.seat_gave_up = false;
            }
            let heading_radians = heading_of(handlers, car);
            let look = play.track.pose_at(t + DRIVE_LOOKAHEAD_S).vehicle_velocity;
            let command = drive_command(
                actual,
                heading_radians,
                pose.vehicle,
                [pose.vehicle_velocity[0], pose.vehicle_velocity[1]],
                [look[0], look[1]],
            );
            // SAFETY: verified writers on the script thread; the reference's
            // `drive` angular-velocity and velocity layouts.
            unsafe {
                handlers.call(
                    NATIVE_SET_ENTITY_ANGULAR_VELOCITY,
                    &[car[0], car[1], 0, bits(command.angular_z)],
                    0,
                );
            }
            set_velocity_xy(handlers, car, command.velocity[0], command.velocity[1]);
            pad.left_x = command.stick_x;
            pad.left_trigger = command.left_trigger;
            pad.right_trigger = command.right_trigger;
            actual = tracked_in_vehicle(&mut state, handlers, ped, car, t);
        }
        Mode::Spawning | Mode::Exiting { .. } => {}
    }
    // The recorded pad buttons are replayed on top of the follower's pad: a
    // prompt press the recording made (mission start, a confirmation) reaches
    // the title at the recorded moment; sticks and triggers stay the
    // follower's.
    pad.buttons |= play.track.buttons_at(t);
    larp_hle::modules::gameinput::set_route_pad(Some(pad));

    // Divergence, the adopted teleport and the bounded re-sync.
    let mut recorded = if pose.in_vehicle { pose.vehicle } else { pose.ped };
    let mut error_m = distance3(actual, recorded);
    state.last_error_m = error_m;
    state.last_actual = actual;
    state.last_recorded = recorded;
    let in_vehicle_mode = matches!(state.mode, Mode::InVehicle(_));
    if let Some(adopted) = adopt_teleport(&play.track, t, error_m, actual, pose.in_vehicle) {
        // The title moved the player itself: move the cursor and the clock to
        // the recorded time it landed on, skip the events jumped over and
        // write nothing.
        let skipped_events =
            next_event_after(&play.track, adopted.time).saturating_sub(state.next_event);
        state.cursor.seek(&play.track, adopted.time);
        state.next_event = next_event_after(&play.track, adopted.time);
        state.clock.skip(adopted.time - t);
        state.adoptions += 1;
        state.resync.reset();
        tracing::info!(
            target: LOG_TARGET,
            from = format_args!("{t:.2}"),
            t = format_args!("{:.2}", adopted.time),
            error_m = format_args!("{:.1}", adopted.error_m),
            was_error_m = format_args!("{error_m:.1}"),
            events_skipped = skipped_events,
            adoptions = state.adoptions,
            "script play: adopted the title's teleport"
        );
        t = state.clock.t(first);
        let pose = state.cursor.at(&play.track, t);
        recorded = if pose.in_vehicle { pose.vehicle } else { pose.ped };
        error_m = distance3(actual, recorded);
    } else if state.resync.update_for(t, error_m, in_vehicle_mode) {
        match state.mode {
            Mode::InVehicle(car) => {
                snap_to(handlers, car, pose.vehicle, pose.vehicle_heading);
                // The car carries a seated ped; a ped out of the car is
                // placed at it and seated, never written while seated.
                seat_at(handlers, ped, car, pose.vehicle, pose.vehicle_heading);
            }
            _ => snap_to(handlers, ped, pose.ped, pose.ped_heading),
        }
        tracing::info!(
            target: LOG_TARGET,
            t = format_args!("{t:.2}"),
            error_m = format_args!("{error_m:.1}"),
            resyncs = state.resync.count(),
            "script play: re-sync to the recorded pose"
        );
    } else if error_m > resync_threshold(in_vehicle_mode)
        && state.resync.count() >= state.resync.limit()
        && !state.limit_warned
    {
        state.limit_warned = true;
        tracing::warn!(
            target: LOG_TARGET,
            t = format_args!("{t:.2}"),
            error_m = format_args!("{error_m:.1}"),
            resyncs = state.resync.count(),
            "script play: re-sync limit reached; staying divergent"
        );
    }

    // The exit's placement, re-checked: a ped out of any vehicle that is not
    // at the recorded pose it was placed on is placed again, bounded.
    if let Some((placed, repeats)) = state.exit_hold
        && matches!(state.mode, Mode::OnFoot)
    {
        let in_vehicle = vehicle_of(handlers, ped) != [0, 0];
        let placed_error = distance3(actual, placed);
        if exit_hold_again(placed_error, in_vehicle, repeats) {
            let now = state.cursor.at(&play.track, t);
            snap_to(handlers, ped, now.ped, now.ped_heading);
            state.exit_hold = Some((now.ped, repeats + 1));
            tracing::info!(
                target: LOG_TARGET,
                t = format_args!("{t:.2}"),
                error_m = format_args!("{placed_error:.1}"),
                repeats = repeats + 1,
                limit = EXIT_HOLD_LIMIT,
                "script play: the exit placement did not hold; placing the ped again"
            );
        } else if placed_error <= EXIT_HOLD_M || in_vehicle || repeats >= EXIT_HOLD_LIMIT {
            state.exit_hold = None;
        }
    }

    state.ticks += 1;
    if state.ticks.is_multiple_of(LOG_TICKS) {
        tracing::info!(
            target: LOG_TARGET,
            frame,
            t = format_args!("{t:.2}"),
            recorded = format_args!("({:.2}, {:.2}, {:.2})", recorded[0], recorded[1], recorded[2]),
            actual = format_args!("({:.2}, {:.2}, {:.2})", actual[0], actual[1], actual[2]),
            error_m = format_args!("{error_m:.2}"),
            cleared = state.lane.cleared.len(),
            teleports = state.teleports,
            adoptions = state.adoptions,
            fallbacks = state.fallbacks,
            waits = state.waits,
            wait_adopted = state.wait_adopted,
            wait_timeouts = state.wait_timeouts,
            resyncs = state.resync.count(),
            "script play: ticks"
        );
    }
}

/// Stops the route: marks it ended, hands host slot 0 back to the host/input
/// script and logs the end summary with the reason.
fn finish(state: &mut State, t: f64, reason: &str) {
    state.ended = true;
    larp_hle::modules::gameinput::set_route_pad(None);
    tracing::info!(
        target: LOG_TARGET,
        ticks = state.ticks,
        t = format_args!("{t:.2}"),
        cleared = state.lane.cleared.len(),
        teleports = state.teleports,
        adoptions = state.adoptions,
        fallbacks = state.fallbacks,
        waits = state.waits,
        wait_adopted = state.wait_adopted,
        wait_timeouts = state.wait_timeouts,
        resyncs = state.resync.count(),
        failed_spawns = state.failed_spawns,
        reason,
        "script play: end"
    );
}

/// Restores the title's TLS current script thread and script id, as the
/// reference's `ScriptContext` does, when the tick returns or unwinds.
struct InterpretContext {
    current: *mut usize,
    was: usize,
    id: *mut u32,
    id_was: u32,
}

impl Drop for InterpretContext {
    fn drop(&mut self) {
        // SAFETY: pointers into this call's live title TLS block.
        unsafe {
            self.id.write_volatile(self.id_was);
            self.current.write_volatile(self.was);
        }
    }
}

/// Clears `TICKING` when the playback tick returns or unwinds.
struct Ticking;

impl Drop for Ticking {
    fn drop(&mut self) {
        TICKING.store(false, Ordering::Release);
    }
}

/// In place of `script_interpret`'s displaced prologue: ticks the playback at
/// the inner interpreter call, then runs the function as it was with the
/// argument the title passed (`rcx`: the script thread; the body reads no
/// other argument and returns nothing).
unsafe extern "system" fn script_interpret_hook(thread: usize) {
    if let Some(play) = PLAY.get() {
        // A panic must not cross into the title's frames: the interpreter
        // still runs.
        // SAFETY: called from the title's `script_interpret` on the script
        // thread.
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            tick_inner(play, thread)
        }));
        if run.is_err() && !PANICKED.swap(true, Ordering::Relaxed) {
            tracing::error!(target: LOG_TARGET, "script play: the tick panicked; later ticks still run");
        }
    }
    let original = ORIGINAL_INTERPRET.load(Ordering::Acquire);
    if original == 0 {
        return;
    }
    // SAFETY: the address the detour stored, of the function's moved start;
    // the title's calling convention and argument.
    let interpreter: unsafe extern "system" fn(usize) = unsafe { std::mem::transmute(original) };
    // SAFETY: forwarded from the caller.
    unsafe { interpreter(thread) };
}

/// One `script_interpret` entry: the inner-call gate, the TLS context, the
/// player's ped, then the playback tick.
///
/// # Safety
/// Called on the script thread from the live title's `script_interpret`; the
/// mapped image and its globals are populated as the title keeps them.
unsafe fn tick_inner(play: &Play, thread: usize) {
    // SAFETY: the title's globals, this thread's TLS block and the script
    // thread's fields are readable once non-null, as the reference reads
    // them; the mapped image is live.
    unsafe {
        let hook = &play.hook;
        let frame = ((play.base + hook.frame_number) as *const u32).read_volatile();
        let Some(block) = larp_loader::title_tls_block() else { return };
        let was = ((block + hook.tls_script_thread) as *const usize).read_volatile();
        let vm_ready = ((block + hook.tls_vm_ready) as *const u8).read_volatile() != 0;
        let thread_calls = if thread == 0 {
            0
        } else {
            ((thread + hook.thread_calls) as *const u32).read_volatile()
        };
        let instance = if thread == 0 {
            0
        } else {
            ((thread + hook.thread_instance) as *const usize).read_volatile()
        };
        let script_id = if instance == 0 {
            0
        } else {
            ((instance + hook.instance_id) as *const u32).read_volatile()
        };
        let last_frame = LAST_TICK_FRAME.load(Ordering::Relaxed);
        let gate = InnerGate {
            thread,
            tls_block: true,
            vm_ready,
            thread_calls,
            tls_thread: was,
            instance,
            script_id,
            frame,
            last_frame,
        };
        if decide_inner(&gate).is_err() {
            return;
        }
        if TICKING.swap(true, Ordering::Acquire) {
            return;
        }
        let _ticking = Ticking;
        // The reference's `ScriptContext`: the current script thread and id
        // live in TLS and the natives and THIS_SCRIPT read them.
        let current = (block + hook.tls_script_thread) as *mut usize;
        let id = (block + hook.tls_script_id) as *mut u32;
        let id_was = id.read_volatile();
        let _context = InterpretContext { current, was, id, id_was };
        current.write_volatile(thread);
        id.write_volatile(script_id);
        let this_script: extern "win64" fn(*mut u32) =
            std::mem::transmute(play.base + hook.this_script.rva);
        let mut found = 0u32;
        this_script(&mut found);
        if found == 0 {
            return;
        }
        if LAST_TICK_FRAME
            .compare_exchange(last_frame, frame, Ordering::AcqRel, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        // SAFETY: the verified PLAYER_PED_ID handler; no arguments, two
        // result cells (the reference's `Ped`).
        let cells = play.handlers.call(NATIVE_PLAYER_PED_ID, &[], 2);
        let ped = [cells.0[0], cells.0[1]];
        if ped == [0, 0] {
            return;
        }
        tick(play, thread, frame, ped);
    }
}

#[cfg(test)]
mod tests {
    use super::{Traffic, route_play_path_from, traffic_from};
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

    #[test]
    fn the_traffic_switch_takes_its_three_words_and_keeps_moving_as_the_default() {
        assert_eq!(traffic_from(None), Traffic::Moving, "unset keeps the default");
        assert_eq!(traffic_from(Some(OsStr::new(""))), Traffic::Moving);
        assert_eq!(traffic_from(Some(OsStr::new("   "))), Traffic::Moving);
        assert_eq!(traffic_from(Some(OsStr::new("off"))), Traffic::Off);
        assert_eq!(traffic_from(Some(OsStr::new(" OFF "))), Traffic::Off);
        assert_eq!(traffic_from(Some(OsStr::new("density"))), Traffic::Density);
        assert_eq!(traffic_from(Some(OsStr::new("Moving"))), Traffic::Moving);
        // A word the switch does not know warns and keeps the default (the
        // house word-switch rule; `larp_core::switch::word_in`).
        assert_eq!(traffic_from(Some(OsStr::new("parked"))), Traffic::Moving);
    }

    #[test]
    fn the_route_play_path_is_unset_by_default() {
        assert_eq!(route_play_path_from(None), None);
        assert_eq!(route_play_path_from(Some(OsStr::new(""))), None);
        assert_eq!(route_play_path_from(Some(OsStr::new("   "))), None);
        assert_eq!(route_play_path_from(Some(OsStr::new("\"\""))), None);
    }

    #[test]
    fn the_route_play_path_is_the_value_given() {
        assert_eq!(
            route_play_path_from(Some(OsStr::new("C:\\runs\\route.csv"))),
            Some(PathBuf::from("C:\\runs\\route.csv"))
        );
        assert_eq!(
            route_play_path_from(Some(OsStr::new(" \"C:\\runs\\route.csv\" "))),
            Some(PathBuf::from("C:\\runs\\route.csv"))
        );
    }

    #[test]
    fn the_route_play_refuses_a_relative_or_in_repo_path() {
        assert_eq!(route_play_path_from(Some(OsStr::new("route.csv"))), None);
        assert_eq!(route_play_path_from(Some(OsStr::new("..\\route.csv"))), None);
        let inside = Path::new(env!("CARGO_MANIFEST_DIR")).join("route.csv");
        assert_eq!(route_play_path_from(Some(inside.as_os_str())), None);
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("route.csv");
        assert_eq!(route_play_path_from(Some(root.as_os_str())), None);
    }
}
