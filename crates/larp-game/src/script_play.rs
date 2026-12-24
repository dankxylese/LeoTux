//! The route playback's pure pieces (s36 L4b, L4c, L4e, L4f): the recorded
//! CSV track, its cursor and interpolation, teleport and vehicle-transition
//! detection, the recorded pad buttons replayed at the nearest row, the
//! waiting state at recorded jumps over 50 m (match/adopt within 30 m and
//! 30 s of recorded time, 10 s wall timeout), the in-vehicle re-sync
//! threshold (100 m, one re-sync per divergence episode; 15 m on foot), the
//! steering geometry the reference's `walk`/`drive` use, the lane corridor
//! test and the traffic switch's rules (`Traffic`: off, density, the default
//! moving-only in-car 20 m corridor), the inner interpreter-call tick gate and
//! the existing-vehicle choice.
//!
//! Nothing here touches title memory or the file system: `apps/larp`'s
//! `script_play` module reads the CSV into [`Track`], ticks the state machine
//! on its own `script_interpret` detour and calls the verified natives.
//!
//! Times are the recorded `seconds` column. The playback starts at the first
//! recorded row's time and advances monotonically; positions interpolate
//! linearly, headings by the shortest angle, and a row's timestamp lands
//! exactly on that row's pose.

use std::f32::consts::{PI, TAU};

use crate::hooks::*;
use crate::script_route::{CSV_HEADER, LEGACY_CSV_HEADER};

/// A recorded jump further than this between consecutive samples (same
/// in-vehicle state) is a teleport point.
pub const TELEPORT_JUMP_M: f32 = 50.0;
/// Re-sync to the recorded pose after this much position error ...
pub const RESYNC_ERROR_M: f32 = 15.0;
/// ... held for longer than this many seconds ...
pub const RESYNC_HOLD_S: f64 = 1.0;
/// ... at most this many times per run (bounded, logged).
pub const RESYNC_LIMIT: u32 = 50;
/// A playback line every this many script ticks.
pub const LOG_TICKS: u64 = 600;
/// Seconds the walk looks ahead on the recorded path (the reference's `walk`
/// uses `t + 0.35`).
pub const WALK_LOOKAHEAD_S: f64 = 0.35;
/// Seconds the drive looks ahead for the direction (the reference's `drive`
/// reads the road at `t + 0.12`).
pub const DRIVE_LOOKAHEAD_S: f64 = 0.12;
/// Above this recorded speed the ped is running (move-blend natives).
pub const RUN_SPEED_MPS: f32 = 4.0;
/// The on-foot velocity is capped here.
pub const MAX_FOOT_SPEED_MPS: f32 = 6.5;
/// The lane corridor: samples ahead, step in seconds (the reference's
/// `lane.rs`).
pub const LANE_STEP_S: f32 = 0.08;
pub const LANE_SAMPLES: usize = 26;
/// How near the recorded vehicle pose an existing vehicle must be to be
/// entered instead of spawning one (the save's own car at the first segment;
/// the reference has no entry radius of its own).
pub const ENTER_RADIUS_M: f32 = 10.0;
/// The title's vehicle-create task type hash (`route/downtown.rs`).
pub const SPAWN_TASK_HASH: u64 = 0xB160_382E_3F59_FF92;
/// The title's task pin/unpin helpers (`route/downtown.rs`), verified as
/// `.pdata` function starts in the retail image.
pub const PIN_RVA: usize = 0x381_A110;
pub const UNPIN_RVA: usize = 0x205_D410;
/// The fixed vehicle model the playback spawns at a recorded `in_vehicle`
/// transition: the reference's rush-hour car.
pub const TEMPESTA: u64 = 0xC5DF_EB18_0225_A12A;
/// A spawned vehicle that has not appeared after this many seconds is given
/// up on (the reference's `SPAWN_WAIT`).
pub const SPAWN_WAIT_S: f64 = 30.0;
/// The title's own teleport (the mission playing itself): an error beyond
/// this asks whether the title moved the player onto a recorded pose further
/// along the track ...
pub const ADOPT_ERROR_M: f32 = 100.0;
/// ... a recorded pose ahead within this radius of the actual position is
/// that place ...
pub const ADOPT_RADIUS_M: f32 = 25.0;
/// ... searched this far ahead in the recorded track (seconds).
pub const ADOPT_WINDOW_S: f64 = 120.0;
/// A recorded step whose ped moved further than this between consecutive
/// rows is a mission transition the playback yields to: the title's own
/// transition owns the player until it lands on the track again (s36 L4f;
/// the brief's jumps > 50 m, state changes included — play-5's 440.3 m
/// veh 1 -> 0 jump at t=439.53 and 878.3 m at t=517.24 are wait sites,
/// while the 44.8 m and 42.4 m steps are not).
pub const WAIT_JUMP_M: f32 = 50.0;
/// While waiting, a recorded pose at or after the jump row within this
/// distance of the actual position is where the title's transition landed.
pub const WAIT_MATCH_RADIUS_M: f32 = 30.0;
/// While waiting, search this far forward from the jump row (recorded
/// seconds) for the pose the title's transition landed on.
pub const WAIT_WINDOW_S: f64 = 30.0;
/// Waiting this long (wall seconds) with no match falls back to the recorded
/// teleport.
pub const WAIT_TIMEOUT_S: f64 = 10.0;
/// In a vehicle the follower's systematic 20-40 m lag at speed is not a
/// divergence to snap away: re-sync only above this error. On foot the
/// threshold stays [`RESYNC_ERROR_M`].
pub const VEHICLE_RESYNC_ERROR_M: f32 = 100.0;
/// How near the car the ped must be for the title's seat to hold (the
/// reference's `board`: "Missed the driver's door" beyond 4 m).
pub const SEAT_RADIUS_M: f32 = 4.0;
/// A ped out of the car being driven is re-seated at most this many ticks
/// per segment (logged once), then the car is driven anyway.
pub const SEAT_RETRIES: u32 = 60;
/// An exit's ped that the title still reports in a vehicle gets this many
/// release ticks before the playback places it anyway (bounded, logged).
pub const EXIT_RELEASE_LIMIT: u32 = 20;
/// After an exit's placement, a ped out of any vehicle further than this
/// from the pose it was placed on is placed again ...
pub const EXIT_HOLD_M: f32 = 2.0;
/// ... at most this many times.
pub const EXIT_HOLD_LIMIT: u32 = 3;
/// The `LARP_SCRIPT_ROUTE_TRAFFIC` words, in the order the docs list them.
pub const TRAFFIC_WORDS: [&str; 3] = ["off", "density", "moving"];
/// A lane-deferral candidate is moving when its velocity magnitude is above
/// this (m/s): a parked or stationary vehicle (0 m/s, or drifting below it)
/// is never deferred by the `moving` traffic mode.
pub const MOVING_MPS: f32 = 1.0;
/// The small corridor ahead the `moving` traffic mode clears: the route
/// points within this many metres of the route at the current time (the
/// reference's 26-sample corridor truncated, straight-line 3-D from its first
/// point).
pub const LANE_AHEAD_M: f32 = 20.0;

/// The traffic-clearing switch `LARP_SCRIPT_ROUTE_TRAFFIC`: what the playback
/// clears of the world's traffic each tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Traffic {
    /// No clearing natives at all (no density, no lane): the world's traffic
    /// is the player's.
    Off,
    /// The five density multipliers to 0 each tick only (no new ambient
    /// traffic spawns); no lane deferral.
    Density,
    /// **The default**: the five density multipliers to 0 each tick plus the
    /// lane deferral, restricted to moving ambient vehicles (above
    /// [`MOVING_MPS`]), only while the playback is in a vehicle, and only
    /// within [`LANE_AHEAD_M`] of the route ahead. Parked cars are never
    /// touched.
    #[default]
    Moving,
}

impl Traffic {
    /// The word of `TRAFFIC_WORDS` this is.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Density => "density",
            Self::Moving => "moving",
        }
    }

    /// The mode a word names: trimmed, case-insensitive; `None` for any other
    /// word (the caller warns and keeps the default).
    pub fn from_word(word: &str) -> Option<Self> {
        let said = word.trim();
        TRAFFIC_WORDS
            .iter()
            .position(|w| w.eq_ignore_ascii_case(said))
            .map(|index| match index {
                0 => Self::Off,
                1 => Self::Density,
                _ => Self::Moving,
            })
    }

    /// Whether the per-tick density multipliers are written.
    pub fn clears_density(self) -> bool {
        matches!(self, Self::Density | Self::Moving)
    }

    /// Whether the lane corridor deferral runs.
    pub fn clears_lane(self) -> bool {
        matches!(self, Self::Moving)
    }
}

/// Whether a vehicle with this velocity counts as moving: its magnitude is
/// above [`MOVING_MPS`].
pub fn is_moving(velocity: [f32; 3]) -> bool {
    velocity.iter().map(|v| v * v).sum::<f32>().sqrt() > MOVING_MPS
}

/// Whether the lane may defer a candidate this tick under `mode`: the mode
/// clears the lane, the playback is in a vehicle, the candidate is moving,
/// and it lies within [`LANE_AHEAD_M`] (3-D) of the route at the current
/// point (`gap_m`). The reference's ambient-population exclusions are applied
/// separately, as before.
pub fn lane_may_defer(
    mode: Traffic,
    in_vehicle: bool,
    velocity: [f32; 3],
    gap_m: f32,
) -> bool {
    mode.clears_lane() && in_vehicle && is_moving(velocity) && gap_m <= LANE_AHEAD_M
}

/// The `moving` traffic mode's small corridor ahead: the corridor's points
/// within [`LANE_AHEAD_M`] (3-D, straight-line) of its first point; the
/// first point is always kept, and an empty corridor stays empty.
pub fn corridor_ahead(points: &[CorridorPoint]) -> Vec<CorridorPoint> {
    let Some(first) = points.first() else {
        return Vec::new();
    };
    points
        .iter()
        .enumerate()
        .filter(|(i, point)| *i == 0 || distance3(first.at, point.at) <= LANE_AHEAD_M)
        .map(|(_, point)| *point)
        .collect()
}

/// The goal point of one corridor scouting step: the reference's scouting
/// steps look `LANE_SAMPLES / 2` and `LANE_SAMPLES - 1` samples ahead of the
/// current point on its fixed 26-point corridor; on a corridor truncated by
/// [`corridor_ahead`] (the `moving` traffic mode's 20 m: a fast stretch keeps
/// fewer than 26 points) a step at or past the kept end clamps to the
/// corridor's last kept point — the scouting aims at what is kept and never
/// indexes past the end. `None` only for an empty corridor (the caller stops
/// scouting).
pub fn scout_goal(route: &[CorridorPoint], step: usize) -> Option<CorridorPoint> {
    let last = route.len().checked_sub(1)?;
    Some(route[step.min(last)])
}

/// Every native the playback calls, as `SCRIPT_HOOK_NATIVES` ids: the
/// install verifies them all through `find_handlers` before installing. No
/// entity-deleting or street-clearing native: the route starts from a save
/// whose car and mission cars must survive, so the per-tick clearing is the
/// reference's density-only `no_population` (`CLEAR_AREA` over 300 m also
/// deleted entities the title still held and faulted a worker thread).
pub const PLAY_NATIVES: [u64; 38] = [
    NATIVE_PLAYER_PED_ID,
    NATIVE_GET_ENTITY_COORDS,
    NATIVE_GET_VEHICLE_PED_IS_USING,
    NATIVE_GET_ENTITY_HEADING,
    NATIVE_GET_ENTITY_VELOCITY,
    NATIVE_SET_ENTITY_HEADING,
    NATIVE_SET_ENTITY_VELOCITY,
    NATIVE_SET_ENTITY_ANGULAR_VELOCITY,
    NATIVE_SET_ENTITY_COORDS_NO_OFFSET,
    NATIVE_SET_ENTITY_COORDS_NO_OFFSET_DEFERRED,
    NATIVE_SET_ENTITY_INVINCIBLE,
    NATIVE_SET_MAX_WANTED_LEVEL,
    NATIVE_CLEAR_PLAYER_WANTED_LEVEL,
    NATIVE_REQUEST_COLLISION_AT_COORD,
    NATIVE_SET_PED_DENSITY_MULTIPLIER_THIS_FRAME,
    NATIVE_SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME,
    NATIVE_SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
    NATIVE_SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
    NATIVE_SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME,
    NATIVE_VI_CREATE_VEHICLE_ASYNC,
    NATIVE_SET_PED_INTO_VEHICLE,
    NATIVE_SET_PED_MIN_MOVE_BLEND_RATIO,
    NATIVE_CLEAR_PED_MIN_MOVE_BLEND_RATIO,
    NATIVE_CLEAR_PED_DESIRED_MOVE_BLEND_RATIO,
    NATIVE_SET_PED_DESIRED_MOVE_BLEND_RATIO,
    NATIVE_SET_VEHICLE_DOORS_LOCKED,
    NATIVE_SET_VEHICLE_NEEDS_KEYS,
    NATIVE_SET_VEHICLE_NEVER_UNLOCKS,
    NATIVE_DOES_ENTITY_EXIST,
    NATIVE_GET_PLAYERS_LAST_VEHICLE,
    NATIVE_GET_ENTITY_POPULATION_TYPE,
    NATIVE_GET_VEHICLE_MAX_PASSENGERS,
    NATIVE_GET_PED_IN_VEHICLE_SEAT,
    NATIVE_IS_PED_A_PLAYER,
    NATIVE_GET_DRIVER_OF_VEHICLE,
    NATIVE_GET_PED_NEARBY_VEHICLES,
    NATIVE_SET_ENTITY_AS_NO_LONGER_NEEDED,
    NATIVE_CLEAR_PED_TASKS_IMMEDIATELY,
];

/// Why a `script_interpret` entry does not tick the playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InnerSkip {
    /// `script_interpret` was entered with `rcx == 0` (no script thread).
    NullThread,
    /// The calling thread has no title TLS block.
    NoTlsBlock,
    /// The title's TLS VM-ready byte (`TLS_VM_READY`) is zero.
    VmNotReady,
    /// Not the inner interpreter call of the title's current script thread:
    /// the TLS current thread is another thread or `thread_calls` is not 1
    /// (`script_call` increments it before calling the interpreter, so 0 is
    /// a `script_call` entry and 2 a nested re-entry).
    NotInnerCall,
    /// The script thread's instance pointer (`thread + thread_instance`) is
    /// null.
    NoInstance,
    /// The instance's script id (`instance + instance_id`) is zero.
    NoScript,
    /// `FRAME_NUMBER` is the frame last ticked: one tick per world frame.
    SameFrame,
}

/// The inputs of the playback's tick gate at a `script_interpret` entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InnerGate {
    /// `rcx` of `script_interpret`: the script thread.
    pub thread: usize,
    /// Whether the calling thread has a title TLS block.
    pub tls_block: bool,
    /// `*(block + TLS_VM_READY) != 0`.
    pub vm_ready: bool,
    /// `*(thread + thread_calls)`: calls under way on this thread.
    pub thread_calls: u32,
    /// `*(block + TLS_SCRIPT_THREAD)`: the title's current script thread.
    pub tls_thread: usize,
    /// `*(thread + thread_instance)`.
    pub instance: usize,
    /// `*(instance + instance_id)`: the script's id.
    pub script_id: u32,
    /// `FRAME_NUMBER` (raw, the title's world frame counter).
    pub frame: u32,
    /// The frame last ticked (`u32::MAX` before the first).
    pub last_frame: u32,
}

/// The playback's tick gate, the reference's inner-call form at its
/// `script_interpret` site (`route/downtown.rs` `current_program`'s comment:
/// the VM frame is populated before this hook at the outermost interpreter
/// entry): the title's current script thread is `thread` and its
/// `thread_calls` is 1 — the outermost interpreter call, which `script_call`
/// made with its `incl 0x60(%rsi)` before the frame builder stored the frame
/// at `thread+0x48` and its program at `frame+8`. A hook on `script_call`
/// sees that frame null (the builder has not run yet), which is where the
/// probe's gate ticks; a nested re-entry through a native's `script_call`
/// reads `thread_calls == 2` and is skipped, as the reference's comment
/// says ("do not enter from recursive interpreter calls").
pub fn decide_inner(g: &InnerGate) -> Result<(), InnerSkip> {
    if g.thread == 0 {
        return Err(InnerSkip::NullThread);
    }
    if !g.tls_block {
        return Err(InnerSkip::NoTlsBlock);
    }
    if !g.vm_ready {
        return Err(InnerSkip::VmNotReady);
    }
    if g.tls_thread != g.thread || g.thread_calls != 1 {
        return Err(InnerSkip::NotInnerCall);
    }
    if g.instance == 0 {
        return Err(InnerSkip::NoInstance);
    }
    if g.script_id == 0 {
        return Err(InnerSkip::NoScript);
    }
    if g.frame == g.last_frame {
        return Err(InnerSkip::SameFrame);
    }
    Ok(())
}

/// One recorded route sample, the columns playback reads out of
/// [`CSV_HEADER`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    pub seconds: f64,
    pub ped: [f32; 3],
    pub ped_heading: f32,
    pub in_vehicle: bool,
    pub vehicle: [f32; 3],
    pub vehicle_heading: f32,
    pub vehicle_velocity: [f32; 3],
    pub vehicle_speed: f32,
    /// The recorded host pad's buttons at the sample (the title's pad bits);
    /// zero for a recording without the pad columns.
    pub pad_buttons: u32,
    /// Left trigger at the sample, 0..1.
    pub pad_lt: f32,
    /// Right trigger at the sample, 0..1.
    pub pad_rt: f32,
}

/// What the recorded path does at a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    /// `in_vehicle` 0 -> 1: spawn a vehicle and put the ped in it.
    EnterVehicle,
    /// `in_vehicle` 1 -> 0: leave the vehicle at the recorded ped pose.
    ExitVehicle,
    /// A recorded jump: place the entity (and vehicle) at the recorded pose.
    Teleport,
}

/// An event at a recorded row's timestamp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Event {
    pub time: f64,
    /// Row index the event lands on.
    pub row: usize,
    pub kind: EventKind,
}

/// A pose interpolated from the tracked rows. Headings are radians
/// (0..2pi, the recorded `ped_heading`/`vehicle_heading` columns and the
/// title's `GET_ENTITY_HEADING` result).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub ped: [f32; 3],
    pub ped_heading: f32,
    /// Recorded ped ground speed (m/s) over the segment.
    pub ped_speed: f32,
    pub in_vehicle: bool,
    pub vehicle: [f32; 3],
    pub vehicle_heading: f32,
    pub vehicle_velocity: [f32; 3],
    pub vehicle_speed: f32,
}

impl Pose {
    fn of(row: &Row) -> Self {
        Self {
            ped: row.ped,
            ped_heading: row.ped_heading,
            ped_speed: 0.0,
            in_vehicle: row.in_vehicle,
            vehicle: row.vehicle,
            vehicle_heading: row.vehicle_heading,
            vehicle_velocity: row.vehicle_velocity,
            vehicle_speed: row.vehicle_speed,
        }
    }
}

/// A parsed route recording: its rows and the events between them.
#[derive(Debug, Clone)]
pub struct Track {
    rows: Vec<Row>,
    events: Vec<Event>,
    vehicle_segments: usize,
    teleports: usize,
}

fn number(column: &str, line: usize, value: &str) -> Result<f32, String> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("row {line}: `{column}` `{value}` is not a number"))
}

fn button_bits(column: &str, line: usize, value: &str) -> Result<u32, String> {
    value
        .trim()
        .parse::<u32>()
        .ok()
        .ok_or_else(|| format!("row {line}: `{column}` `{value}` is not a 32-bit button mask"))
}

fn seconds(column: &str, line: usize, value: &str) -> Result<f64, String> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .ok_or_else(|| format!("row {line}: `{column}` `{value}` is not a non-negative number"))
}

impl Track {
    /// Parses a recorder CSV. The header must be [`CSV_HEADER`] or the
    /// 23-column [`LEGACY_CSV_HEADER`] (a recording made before the pad
    /// columns: its rows have no recorded buttons); every non-empty row must
    /// have the header's column count, finite numbers, an `in_vehicle` of 0
    /// or 1, and non-decreasing `seconds`. At least two rows are needed.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim_start_matches('\u{FEFF}');
        let mut lines = text.lines().map(|line| line.trim_end_matches('\r'));
        let header = lines.next().ok_or_else(|| "the file is empty".to_owned())?;
        let columns = if header == CSV_HEADER {
            26
        } else if header == LEGACY_CSV_HEADER {
            23
        } else {
            return Err(format!(
                "the header is not the route CSV header ({} columns)",
                CSV_HEADER.split(',').count()
            ));
        };
        let mut rows: Vec<Row> = Vec::new();
        for (offset, line) in lines.enumerate() {
            let line_number = offset + 2;
            if line.trim().is_empty() {
                continue;
            }
            let cells: Vec<&str> = line.split(',').collect();
            if cells.len() != columns {
                return Err(format!(
                    "row {line_number}: {} columns, not {columns}",
                    cells.len()
                ));
            }
            let in_vehicle = match cells[8].trim() {
                "0" => false,
                "1" => true,
                other => {
                    return Err(format!(
                        "row {line_number}: `in_vehicle` `{other}` is not 0 or 1"
                    ));
                }
            };
            let (pad_buttons, pad_lt, pad_rt) = if columns == 26 {
                (
                    button_bits("pad_buttons", line_number, cells[23])?,
                    number("pad_lt", line_number, cells[24])?,
                    number("pad_rt", line_number, cells[25])?,
                )
            } else {
                (0, 0.0, 0.0)
            };
            let row = Row {
                seconds: seconds("seconds", line_number, cells[1])?,
                ped: [
                    number("ped_x", line_number, cells[4])?,
                    number("ped_y", line_number, cells[5])?,
                    number("ped_z", line_number, cells[6])?,
                ],
                ped_heading: number("ped_heading", line_number, cells[7])?,
                in_vehicle,
                vehicle: [
                    number("vehicle_x", line_number, cells[10])?,
                    number("vehicle_y", line_number, cells[11])?,
                    number("vehicle_z", line_number, cells[12])?,
                ],
                vehicle_heading: number("vehicle_heading", line_number, cells[13])?,
                vehicle_velocity: [
                    number("vehicle_vx", line_number, cells[14])?,
                    number("vehicle_vy", line_number, cells[15])?,
                    number("vehicle_vz", line_number, cells[16])?,
                ],
                vehicle_speed: number("vehicle_speed", line_number, cells[17])?,
                pad_buttons,
                pad_lt,
                pad_rt,
            };
            if let Some(previous) = rows.last()
                && row.seconds < previous.seconds
            {
                return Err(format!(
                    "row {line_number}: `seconds` {} goes back from {}",
                    row.seconds, previous.seconds
                ));
            }
            rows.push(row);
        }
        if rows.is_empty() {
            return Err("no route rows".to_owned());
        }
        if rows.len() < 2 {
            return Err("a route needs at least two rows".to_owned());
        }
        let mut events = Vec::new();
        let mut vehicle_segments = 0;
        let mut teleports = 0;
        for index in 1..rows.len() {
            let (a, b) = (rows[index - 1], rows[index]);
            let kind = if a.in_vehicle != b.in_vehicle {
                if b.in_vehicle {
                    vehicle_segments += 1;
                    EventKind::EnterVehicle
                } else {
                    EventKind::ExitVehicle
                }
            } else if is_jump(&a, &b) {
                teleports += 1;
                EventKind::Teleport
            } else {
                continue;
            };
            events.push(Event { time: b.seconds, row: index, kind });
        }
        Ok(Self { rows, events, vehicle_segments, teleports })
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn events(&self) -> &[Event] {
        &self.events
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn first_seconds(&self) -> f64 {
        self.rows[0].seconds
    }

    pub fn last_seconds(&self) -> f64 {
        self.rows[self.rows.len() - 1].seconds
    }

    pub fn duration(&self) -> f64 {
        self.last_seconds() - self.first_seconds()
    }

    pub fn vehicle_segments(&self) -> usize {
        self.vehicle_segments
    }

    pub fn teleport_count(&self) -> usize {
        self.teleports
    }

    /// Whether time `t` has reached (or passed) the last sample.
    pub fn finished(&self, t: f64) -> bool {
        t >= self.last_seconds()
    }

    /// The recorded pad buttons replayed at route time `t`: the row nearest
    /// `t` (a tie lands on the earlier row; before the first row the first
    /// row's, after the last the last row's). A recording without the pad
    /// columns has no buttons: zero.
    pub fn buttons_at(&self, t: f64) -> u32 {
        let last = self.rows.len() - 1;
        if t <= self.rows[0].seconds {
            return self.rows[0].pad_buttons;
        }
        if t >= self.rows[last].seconds {
            return self.rows[last].pad_buttons;
        }
        let next = self.rows.partition_point(|row| row.seconds <= t);
        let earlier = next.saturating_sub(1).min(last);
        let later = next.min(last);
        let before = t - self.rows[earlier].seconds;
        let after = self.rows[later].seconds - t;
        if after < before {
            self.rows[later].pad_buttons
        } else {
            self.rows[earlier].pad_buttons
        }
    }

    /// The recorded pose at row `index`.
    pub fn row_pose(&self, index: usize) -> Pose {
        Pose::of(&self.rows[index.min(self.rows.len() - 1)])
    }

    /// The interpolated pose at `t` (clamped to the first and last rows),
    /// without a cursor: for lookahead points.
    pub fn pose_at(&self, t: f64) -> Pose {
        let last = self.rows.len() - 1;
        if t <= self.rows[0].seconds {
            return Pose::of(&self.rows[0]);
        }
        if t >= self.rows[last].seconds {
            return Pose::of(&self.rows[last]);
        }
        let index = self.rows.partition_point(|row| row.seconds <= t);
        let index = index.saturating_sub(1).min(last);
        if index >= last {
            return Pose::of(&self.rows[last]);
        }
        let (a, b) = (&self.rows[index], &self.rows[index + 1]);
        let alpha = if b.seconds > a.seconds {
            ((t - a.seconds) / (b.seconds - a.seconds)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        between(a, b, alpha)
    }
}

/// Whether `b` is a recorded teleport from `a`: same in-vehicle state, and
/// either further than [`TELEPORT_JUMP_M`], or more than the recorded speed
/// could cover in the elapsed time (with a 4 m floor).
pub fn is_jump(a: &Row, b: &Row) -> bool {
    if a.in_vehicle != b.in_vehicle {
        return false;
    }
    let distance = if a.in_vehicle {
        distance3(a.vehicle, b.vehicle)
    } else {
        distance3(a.ped, b.ped)
    };
    if distance > TELEPORT_JUMP_M {
        return true;
    }
    if a.in_vehicle {
        let dt = (b.seconds - a.seconds) as f32;
        if dt > 0.0 {
            let covered = a.vehicle_speed * dt;
            return distance > covered + covered.max(4.0);
        }
    }
    false
}

pub fn distance3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn between(a: &Row, b: &Row, alpha: f32) -> Pose {
    // A state transition holds the previous row's pose until the event's
    // timestamp: the vehicle or ped is placed on the transition row itself.
    if a.in_vehicle != b.in_vehicle {
        return Pose::of(a);
    }
    let lerp = |x: f32, y: f32| x + (y - x) * alpha;
    let dt = b.seconds - a.seconds;
    let ped_speed = if !a.in_vehicle && dt > 0.0 {
        (distance3(a.ped, b.ped) as f64 / dt) as f32
    } else {
        0.0
    };
    Pose {
        ped: [
            lerp(a.ped[0], b.ped[0]),
            lerp(a.ped[1], b.ped[1]),
            lerp(a.ped[2], b.ped[2]),
        ],
        ped_heading: lerp_angle(a.ped_heading, b.ped_heading, alpha),
        ped_speed,
        in_vehicle: a.in_vehicle,
        vehicle: [
            lerp(a.vehicle[0], b.vehicle[0]),
            lerp(a.vehicle[1], b.vehicle[1]),
            lerp(a.vehicle[2], b.vehicle[2]),
        ],
        vehicle_heading: lerp_angle(a.vehicle_heading, b.vehicle_heading, alpha),
        vehicle_velocity: [
            lerp(a.vehicle_velocity[0], b.vehicle_velocity[0]),
            lerp(a.vehicle_velocity[1], b.vehicle_velocity[1]),
            lerp(a.vehicle_velocity[2], b.vehicle_velocity[2]),
        ],
        vehicle_speed: lerp(a.vehicle_speed, b.vehicle_speed),
    }
}

/// The monotone playback cursor: advances through the rows as time
/// advances and never goes back.
#[derive(Debug, Default)]
pub struct Cursor {
    index: usize,
}

impl Cursor {
    pub fn new() -> Self {
        Self { index: 0 }
    }

    /// The row index the cursor last reached.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Advances to `t` and returns the interpolated pose. A query for a time
    /// before the cursor's row returns that row's pose (the cursor is
    /// monotonic); a time at or past the last row returns the last row.
    pub fn at(&mut self, track: &Track, t: f64) -> Pose {
        let last = track.rows.len() - 1;
        while self.index < last && track.rows[self.index + 1].seconds <= t {
            self.index += 1;
        }
        if self.index >= last {
            return Pose::of(&track.rows[last]);
        }
        let a = &track.rows[self.index];
        if t <= a.seconds {
            return Pose::of(a);
        }
        let b = &track.rows[self.index + 1];
        let alpha = if b.seconds > a.seconds {
            ((t - a.seconds) / (b.seconds - a.seconds)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        between(a, b, alpha)
    }

    /// Moves the cursor forward to `time` and never back: it lands on the
    /// last row whose timestamp is at or before `time` (clamped at the last
    /// row). An adopted teleport seeks the cursor to the recorded time the
    /// title's own teleport landed on.
    pub fn seek(&mut self, track: &Track, time: f64) {
        let last = track.rows.len() - 1;
        while self.index < last && track.rows[self.index + 1].seconds <= time {
            self.index += 1;
        }
    }
}

/// The index of the first recorded event strictly after `time`: the events an
/// adopted teleport jumped over do not fire.
pub fn next_event_after(track: &Track, time: f64) -> usize {
    track
        .events()
        .iter()
        .position(|event| event.time > time)
        .unwrap_or(track.events().len())
}

/// A recorded pose ahead whose place the title's own teleport landed on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Adopted {
    /// The recorded time of the matched row.
    pub time: f64,
    /// 3-D distance from the actual position to the recorded pose (m).
    pub error_m: f32,
}

/// The adoption rule for the title's own teleport: when the playback is
/// further than [`ADOPT_ERROR_M`] from the recorded pose, a recorded row of
/// the same in-vehicle state between `t` and `t + ADOPT_WINDOW_S` within
/// [`ADOPT_RADIUS_M`] of `actual` is where the title already moved the
/// player. The nearest such row (the earliest on a tie) is returned: the
/// caller moves the cursor and the clock to its time and writes nothing.
/// No match leaves the re-sync snap as the fallback.
pub fn adopt_teleport(
    track: &Track,
    t: f64,
    error_m: f32,
    actual: [f32; 3],
    in_vehicle: bool,
) -> Option<Adopted> {
    if !(error_m > ADOPT_ERROR_M) {
        return None;
    }
    let mut best: Option<Adopted> = None;
    for row in track.rows() {
        if row.seconds <= t || row.seconds > t + ADOPT_WINDOW_S || row.in_vehicle != in_vehicle {
            continue;
        }
        let pose = if in_vehicle { row.vehicle } else { row.ped };
        let distance = distance3(pose, actual);
        if !distance.is_finite() || distance > ADOPT_RADIUS_M {
            continue;
        }
        if best.is_none_or(|found| distance < found.error_m) {
            best = Some(Adopted { time: row.seconds, error_m: distance });
        }
    }
    best
}

/// A recorded jump the playback yields to: the pre-jump row (the cursor's
/// frozen row), the first row after the jump, their recorded times and the
/// ped's displacement between them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JumpSite {
    /// Row index of the pre-jump sample.
    pub before_row: usize,
    /// Row index of the first sample after the jump.
    pub jump_row: usize,
    /// Recorded time of the pre-jump row (the frozen route time).
    pub from_time: f64,
    /// Recorded time of the jump row.
    pub jump_time: f64,
    /// Ped displacement between the two rows (m).
    pub jump_m: f32,
}

/// The first recorded jump over [`WAIT_JUMP_M`] whose jump row is at or
/// after `from_row`: the next mission transition the playback waits at. The
/// distance is the **ped** position between consecutive rows, so a state
/// transition that moved the ped is a wait site too (play-5's veh 1 -> 0
/// jump at t=439.53) and a transition in place is not; the small (< 50 m)
/// speed-coverage teleports are not wait sites (they stay teleports).
pub fn next_wait_jump(track: &Track, from_row: usize) -> Option<JumpSite> {
    let rows = track.rows();
    for jump_row in from_row.max(1)..rows.len() {
        let (a, b) = (rows[jump_row - 1], rows[jump_row]);
        let jump_m = distance3(a.ped, b.ped);
        if jump_m > WAIT_JUMP_M {
            return Some(JumpSite {
                before_row: jump_row - 1,
                jump_row,
                from_time: a.seconds,
                jump_time: b.seconds,
                jump_m,
            });
        }
    }
    None
}

/// The waiting state at a recorded jump: the route time is frozen at the
/// pre-jump row, every write to the player stops and the recorded pad
/// buttons keep replaying, while the title's own transition owns the player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Waiting {
    pub jump: JumpSite,
    /// Wall time (seconds, any monotonic base) the wait began.
    pub since_s: f64,
}

impl Waiting {
    pub fn begin(jump: JumpSite, now_s: f64) -> Self {
        Self { jump, since_s: now_s }
    }

    /// Wall seconds spent waiting at `now_s` (never negative).
    pub fn waited_s(&self, now_s: f64) -> f64 {
        (now_s - self.since_s).max(0.0)
    }
}

/// What one tick in the waiting state decides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WaitStep {
    /// No recorded pose matched yet and the timeout has not passed: stay
    /// waiting, write nothing, keep replaying the recorded buttons.
    KeepWaiting,
    /// The title's own transition landed on the recorded row at `time`:
    /// move the cursor and clock there and resume following.
    Adopt { time: f64, error_m: f32 },
    /// No match within [`WAIT_TIMEOUT_S`] wall seconds: fall back to the
    /// recorded teleport.
    Timeout,
}

/// The recorded pose at or after `jump_row` that the title's own transition
/// landed on: rows from the jump row forward while `seconds <= jump_time +
/// WAIT_WINDOW_S` whose pose is within [`WAIT_MATCH_RADIUS_M`] of `actual`;
/// the nearest row (the earliest on a tie) wins. In a vehicle
/// (`in_vehicle`) an in-vehicle row is its vehicle column and a post-exit
/// on-foot row the ped column (the exit transition the title did itself);
/// on foot only on-foot rows are candidates and the pose is the ped's.
pub fn match_transition_pose(
    track: &Track,
    jump_row: usize,
    actual: [f32; 3],
    in_vehicle: bool,
) -> Option<Adopted> {
    let rows = track.rows();
    let first = rows.get(jump_row)?;
    let until = first.seconds + WAIT_WINDOW_S;
    let mut best: Option<Adopted> = None;
    for row in rows.iter().skip(jump_row) {
        if row.seconds > until {
            break;
        }
        if !in_vehicle && row.in_vehicle {
            continue;
        }
        let pose = if row.in_vehicle { row.vehicle } else { row.ped };
        let distance = distance3(pose, actual);
        if !distance.is_finite() || distance > WAIT_MATCH_RADIUS_M {
            continue;
        }
        if best.is_none_or(|found| distance < found.error_m) {
            best = Some(Adopted { time: row.seconds, error_m: distance });
        }
    }
    best
}

/// One tick of the waiting state's pure rule: `Adopt` when the actual
/// position matches a recorded pose at/after the jump (a match wins over
/// the timeout on the same tick), `Timeout` after [`WAIT_TIMEOUT_S`] wall
/// seconds with no match, `KeepWaiting` otherwise.
pub fn wait_step(
    track: &Track,
    waiting: &Waiting,
    actual: [f32; 3],
    in_vehicle: bool,
    now_s: f64,
) -> WaitStep {
    if let Some(adopted) =
        match_transition_pose(track, waiting.jump.jump_row, actual, in_vehicle)
    {
        return WaitStep::Adopt { time: adopted.time, error_m: adopted.error_m };
    }
    if waiting.waited_s(now_s) >= WAIT_TIMEOUT_S {
        return WaitStep::Timeout;
    }
    WaitStep::KeepWaiting
}

/// The re-sync threshold for the current mode: in a vehicle
/// [`VEHICLE_RESYNC_ERROR_M`] (the follower's systematic 20-40 m lag at
/// speed is not divergence), on foot [`RESYNC_ERROR_M`].
pub fn resync_threshold(in_vehicle: bool) -> f32 {
    if in_vehicle { VEHICLE_RESYNC_ERROR_M } else { RESYNC_ERROR_M }
}

/// Wraps an angle in radians to `[-pi, pi)`.
pub fn wrap_radians(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// The shortest signed angle from `actual` to `desired`, in radians.
pub fn heading_error(desired: f32, actual: f32) -> f32 {
    wrap_radians(desired - actual)
}

/// The heading (radians) of a world x/y direction, the title's convention:
/// heading 0 faces +y, pi/2 faces -x.
pub fn direction_heading(x: f32, y: f32) -> f32 {
    (-x).atan2(y)
}

/// A heading in radians interpolated the shortest way.
pub fn lerp_angle(a: f32, b: f32, alpha: f32) -> f32 {
    wrap_radians(a + heading_error(b, a) * alpha)
}

/// Turns a world x/y direction into a pad stick at `heading_radians`, scaled
/// by `scale`: x right, y forward (the reference's `walk` projection). The
/// heading is the raw `GET_ENTITY_HEADING`/recorded value in radians.
pub fn world_to_stick(direction: [f32; 2], heading_radians: f32, scale: f32) -> (f32, f32) {
    let (s, c) = heading_radians.sin_cos();
    let x = (direction[0] * c + direction[1] * s) * scale;
    let y = (-direction[0] * s + direction[1] * c) * scale;
    (x, y)
}

/// What one on-foot tick drives: stick, velocity write and whether the ped
/// is running (the move-blend natives).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FootCommand {
    pub stick_x: f32,
    pub stick_y: f32,
    pub velocity: [f32; 2],
    pub running: bool,
}

/// The on-foot command toward `target` (the lookahead point) at the recorded
/// `speed`: stick toward the target in the ped's heading frame, velocity
/// along the direction at the recorded speed, running above
/// [`RUN_SPEED_MPS`]. `heading_radians` is the raw `GET_ENTITY_HEADING`
/// result in radians.
pub fn foot_command(
    actual: [f32; 3],
    heading_radians: f32,
    target: [f32; 3],
    speed: f32,
) -> FootCommand {
    let dx = target[0] - actual[0];
    let dy = target[1] - actual[1];
    let length = dx.hypot(dy);
    let speed = if speed.is_finite() { speed.clamp(0.0, MAX_FOOT_SPEED_MPS) } else { 0.0 };
    let direction = if length > 1e-3 && speed > 0.05 {
        [dx / length, dy / length]
    } else {
        [0.0, 0.0]
    };
    let running = speed >= RUN_SPEED_MPS;
    let moving = direction != [0.0, 0.0];
    let magnitude = if moving {
        (speed / if running { 6.0 } else { 4.5 }).clamp(0.35, 1.0)
    } else {
        0.0
    };
    let (stick_x, stick_y) = world_to_stick(direction, heading_radians, magnitude);
    FootCommand {
        stick_x: stick_x.clamp(-1.0, 1.0),
        stick_y: stick_y.clamp(-1.0, 1.0),
        velocity: [direction[0] * speed, direction[1] * speed],
        running,
    }
}

/// What one driving tick drives: the reference's `drive()` writes and pad.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriveCommand {
    /// Z angular velocity written with `SET_ENTITY_ANGULAR_VELOCITY`.
    pub angular_z: f32,
    pub stick_x: f32,
    pub left_trigger: f32,
    pub right_trigger: f32,
    /// World x/y velocity written with `SET_ENTITY_VELOCITY`.
    pub velocity: [f32; 2],
    pub acceleration: f32,
}

/// The reference's `drive()` (rush_hour.rs): position correction on the
/// recorded velocity, yaw toward the lookahead direction, angular velocity,
/// and the pad's steering and throttle. `heading_radians` is the raw
/// `GET_ENTITY_HEADING` result in radians.
pub fn drive_command(
    actual: [f32; 3],
    heading_radians: f32,
    target: [f32; 3],
    target_velocity: [f32; 2],
    lookahead_velocity: [f32; 2],
) -> DriveCommand {
    let [vx, vy] = target_velocity;
    let [nx, ny] = lookahead_velocity;
    let dx = (target[0] - actual[0]) * 3.0;
    let dy = (target[1] - actual[1]) * 3.0;
    let correction = 1.0 / (dx.hypot(dy) / 8.0).max(1.0);
    let yaw = wrap_radians((-nx).atan2(ny) - heading_radians);
    let angular_z = (yaw * 9.0).clamp(-1.6, 1.6);
    let x = vx + dx * correction;
    let y = vy + dy * correction;
    let acceleration = (nx.hypot(ny) - vx.hypot(vy)) / 0.12;
    DriveCommand {
        angular_z,
        stick_x: (-yaw * 2.0).clamp(-1.0, 1.0),
        left_trigger: (-acceleration * 0.085).clamp(0.0, 0.9),
        right_trigger: (0.28 + acceleration * 0.09).clamp(0.0, 1.0),
        velocity: [x, y],
        acceleration,
    }
}

/// The divergence re-sync rule: error above [`resync_threshold`] for longer
/// than [`RESYNC_HOLD_S`] asks for one re-snap, at most `limit` times. In a
/// vehicle the threshold is [`VEHICLE_RESYNC_ERROR_M`] and a re-snap is one
/// per divergence episode (re-armed only once the error comes back under
/// the threshold); on foot it is [`RESYNC_ERROR_M`] and the re-sync repeats
/// after each hold up to the limit, as before.
#[derive(Debug, Clone)]
pub struct Resync {
    limit: u32,
    over_since: Option<f64>,
    count: u32,
    /// A vehicle re-sync has fired in this divergence episode: another
    /// waits until the error comes back under the vehicle threshold.
    vehicle_spent: bool,
}

impl Resync {
    pub fn new(limit: u32) -> Self {
        Self { limit, over_since: None, count: 0, vehicle_spent: false }
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn limit(&self) -> u32 {
        self.limit
    }

    /// Feeds one tick's `t` and position error (m) on foot (the
    /// [`RESYNC_ERROR_M`] threshold); true asks for a re-snap this tick.
    pub fn update(&mut self, t: f64, error_m: f32) -> bool {
        self.update_for(t, error_m, false)
    }

    /// Feeds one tick's `t` and position error (m) in the current mode: the
    /// threshold is [`resync_threshold`]`(in_vehicle)`; in a vehicle at most
    /// one re-snap per divergence episode; true asks for a re-snap this
    /// tick.
    pub fn update_for(&mut self, t: f64, error_m: f32, in_vehicle: bool) -> bool {
        let threshold = resync_threshold(in_vehicle);
        if error_m <= threshold {
            self.over_since = None;
            self.vehicle_spent = false;
            return false;
        }
        if self.count >= self.limit {
            return false;
        }
        if in_vehicle && self.vehicle_spent {
            return false;
        }
        match self.over_since {
            Some(since) if t - since > RESYNC_HOLD_S => {
                self.count += 1;
                self.over_since = Some(t);
                if in_vehicle {
                    self.vehicle_spent = true;
                }
                true
            }
            Some(_) => false,
            None => {
                self.over_since = Some(t);
                false
            }
        }
    }

    /// Starts the divergence clock over (after a teleport, transition or
    /// re-snap).
    pub fn reset(&mut self) {
        self.over_since = None;
        self.vehicle_spent = false;
    }
}

/// What an exit's release step does on this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitStep {
    /// The ped is out of every vehicle: place it on the recorded pose now.
    Place,
    /// Still in a vehicle: repeat the clear and check again next tick.
    Retry,
    /// The limit is reached: place it anyway (the caller warns).
    GiveUp,
}

/// The exit's bounded release: the ped is placed on the recorded pose only
/// once `GET_VEHICLE_PED_IS_USING(ped)` is null; while the title still names
/// a vehicle the clear repeats, at most `limit` ticks. `CLEAR_PED_TASKS_IMMEDIATELY`
/// alone does not take a ped the title holds out of its vehicle (s36 L4d
/// play-3, the exit at t=424.82).
#[derive(Debug, Clone, Copy)]
pub struct ExitRelease {
    limit: u32,
    tries: u32,
}

impl ExitRelease {
    pub fn new(limit: u32) -> Self {
        Self { limit, tries: 0 }
    }

    pub fn tries(&self) -> u32 {
        self.tries
    }

    pub fn limit(&self) -> u32 {
        self.limit
    }

    /// Feeds whether the title still reports the ped in a vehicle; `Place`
    /// places it now, `Retry` repeats the clear next tick, `GiveUp` places it
    /// anyway at the limit.
    pub fn step(&mut self, in_vehicle: bool) -> ExitStep {
        if !in_vehicle {
            return ExitStep::Place;
        }
        if self.tries >= self.limit {
            return ExitStep::GiveUp;
        }
        self.tries += 1;
        ExitStep::Retry
    }
}

/// Whether an exit's placement must be repeated: the ped is out of any
/// vehicle, further than [`EXIT_HOLD_M`] from the pose it was placed on, and
/// fewer than [`EXIT_HOLD_LIMIT`] repeats have been made.
pub fn exit_hold_again(error_m: f32, in_vehicle: bool, repeats: u32) -> bool {
    !in_vehicle && error_m > EXIT_HOLD_M && repeats < EXIT_HOLD_LIMIT
}

/// Which entity a tick's adoption, re-sync and divergence checks track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tracked {
    /// The car being driven.
    Car,
    /// The ped's own position.
    Ped,
}

/// The tracked entity for a tick: in a vehicle the car while its handle
/// resolves, the ped otherwise. `car_resolved` is false when the handle is
/// `[0, 0]` or `DOES_ENTITY_EXIST` is false: the title took the car away and
/// the car read is `(0, 0, 0)`, which is where the bogus 7,152-7,225 m errors
/// of s36 play-3 came from.
pub fn tracked_entity(in_vehicle: bool, car_resolved: bool) -> Tracked {
    if in_vehicle && car_resolved {
        Tracked::Car
    } else {
        Tracked::Ped
    }
}

/// The position a tick's adoption, re-sync and divergence checks compare with
/// the recorded pose: the car's while it resolves in a vehicle, the ped's
/// otherwise (see [`tracked_entity`]).
pub fn tracked_position(
    in_vehicle: bool,
    car_resolved: bool,
    car_at: [f32; 3],
    ped_at: [f32; 3],
) -> [f32; 3] {
    match tracked_entity(in_vehicle, car_resolved) {
        Tracked::Car => car_at,
        Tracked::Ped => ped_at,
    }
}

/// An `f32` bit pattern in a cell (the reference's `f`).
const fn bits(value: f32) -> u64 {
    value.to_bits() as u64
}

/// The reference's `spawn_vehicle` create block: 14 cells as the title's own
/// calls fill it — model at +0x00, no setup (-1) at +0x1C, position at +0x20
/// (two cells), heading at +0x30 (radians, the recorded value unchanged),
/// flags 0x10100 at +0x38, -1.0f at +0x54; then the type token at +0x50.
pub fn spawn_cells(model: u64, pose: [f32; 3], heading_radians: f32, token: u32) -> [u64; 14] {
    let mut cells = [0u64; 14];
    cells[0] = model;
    cells[3] = 0xffff_ffff_u64 << 32;
    cells[4] = bits(pose[0]) | bits(pose[1]) << 32;
    cells[5] = bits(pose[2]);
    cells[6] = bits(heading_radians);
    cells[7] = 0x10100;
    cells[10] = 0xbf80_0000_0000_0000;
    cells[13] = u64::from(token);
    cells
}

/// One point of the corridor ahead: recorded position and velocity (x/y).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CorridorPoint {
    pub at: [f32; 3],
    pub velocity: [f32; 2],
}

/// The reference's `lane::intercepts`: whether a vehicle at `pos` moving at
/// `velocity` crosses the corridor ahead.
pub fn intercepts(route: &[CorridorPoint], pos: [f32; 3], velocity: [f32; 3]) -> bool {
    let [x, y, z] = pos;
    let [vx, vy, vz] = velocity;
    route.iter().enumerate().any(|(i, p)| {
        let dt = i as f32 * LANE_STEP_S;
        if (z + dt * vz - p.at[2]).abs() > 3.0 {
            return false;
        }
        let dx = x + dt * vx - p.at[0];
        let dy = y + dt * vy - p.at[1];
        if dx * dx + dy * dy > 100.0 {
            return false;
        }
        let [u, v] = p.velocity;
        let speed = u.hypot(v);
        if speed < 1.0 {
            return dx.hypot(dy) < 4.5;
        }
        let along = (dx * u + dy * v) / speed;
        let lateral = (dy * u - dx * v) / speed;
        (-5.5..9.0).contains(&along) && lateral.abs() < 2.95
    })
}

/// The existing vehicle to enter at an `in_vehicle` 0 -> 1 transition instead
/// of spawning one: the candidate nearest `pose` within `radius` (3-D
/// distance), skipping `previous` (the car of the segment just left) and any
/// non-finite distance. Returns the car handle and its distance.
pub fn choose_vehicle(
    candidates: &[([u64; 2], [f32; 3])],
    pose: [f32; 3],
    radius: f32,
    previous: Option<[u64; 2]>,
) -> Option<([u64; 2], f32)> {
    let mut best: Option<([u64; 2], f32)> = None;
    for &(car, at) in candidates {
        if Some(car) == previous {
            continue;
        }
        let distance = distance3(at, pose);
        if !distance.is_finite() || distance > radius {
            continue;
        }
        if best.is_none_or(|(_, near)| distance < near) {
            best = Some((car, distance));
        }
    }
    best
}

/// What an in-vehicle tick, recorded teleport or entry must do to get the ped
/// into the car the playback is driving (`GET_VEHICLE_PED_IS_USING(ped) == car`
/// is `in_car`, `car_resolved` is `car != [0, 0] && DOES_ENTITY_EXIST(car)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seat {
    /// Already in the car: write the car only. A ped's own coordinate write
    /// ejects it from the car (measured at every teleport in s36 play-3).
    Seated,
    /// At the car: `SET_PED_INTO_VEHICLE` only.
    Seat,
    /// Further than [`SEAT_RADIUS_M`]: place the ped at the car, then seat.
    PlaceAndSeat,
    /// The car handle no longer resolves: no seat step and no write at all.
    /// A dead handle reads `(0, 0, 0)` and placing the ped at it would move
    /// the ped to the origin (the play-3 t≈333 state: in-vehicle with the car
    /// taken away, the ped at `(-6582.54, 3915.91)`).
    Unresolved,
}

/// The seat check: an unresolved car is never placed or seated into; a ped
/// already in the car rides with it and is not written; a ped out of the car
/// is seated, and placed at the car first when it is further than
/// [`SEAT_RADIUS_M`] away (the reference's `board`: seat only at the driver's
/// door, `SET_PED_INTO_VEHICLE` from a distance did not take).
pub fn seat_plan(
    in_car: bool,
    car_resolved: bool,
    ped_at: [f32; 3],
    car_at: [f32; 3],
) -> Seat {
    if !car_resolved {
        Seat::Unresolved
    } else if in_car {
        Seat::Seated
    } else if distance3(ped_at, car_at) <= SEAT_RADIUS_M {
        Seat::Seat
    } else {
        Seat::PlaceAndSeat
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> String {
        format!("{CSV_HEADER}\n")
    }

    /// One CSV row from the columns playback reads plus the recorded pad
    /// columns (zero buttons, triggers at rest); the rest are zeros.
    fn row(
        seconds: f64,
        ped: [f32; 3],
        ped_heading: f32,
        in_vehicle: bool,
        vehicle: [f32; 3],
        vehicle_heading: f32,
        velocity: [f32; 3],
    ) -> String {
        row_with_buttons(seconds, ped, ped_heading, in_vehicle, vehicle, vehicle_heading, velocity, 0)
    }

    /// As [`row`], with `buttons` in the `pad_buttons` column.
    #[allow(clippy::too_many_arguments)]
    fn row_with_buttons(
        seconds: f64,
        ped: [f32; 3],
        ped_heading: f32,
        in_vehicle: bool,
        vehicle: [f32; 3],
        vehicle_heading: f32,
        velocity: [f32; 3],
        buttons: u32,
    ) -> String {
        let speed = velocity.iter().map(|v| v * v).sum::<f32>().sqrt();
        format!(
            "0,{seconds:.3},7,0x1:0x0,{:.4},{:.4},{:.4},{ped_heading:.4},{},0x2:0x0,{:.4},{:.4},{:.4},{vehicle_heading:.4},{:.4},{:.4},{:.4},{speed:.4},0,0,0,0,0,{buttons},0.0000,0.0000",
            ped[0], ped[1], ped[2],
            u8::from(in_vehicle),
            vehicle[0], vehicle[1], vehicle[2],
            velocity[0], velocity[1], velocity[2],
        )
    }

    /// A small valid route: 1 s on foot at the origin, then a vehicle from
    /// t=1 to t=2, then on foot again.
    fn sample_track() -> Track {
        let mut text = header();
        // Headings are radians in the recording (0..2pi).
        let quarter = std::f32::consts::FRAC_PI_2;
        text += &row(0.0, [0.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(1.0, [10.0, 0.0, 0.0], quarter, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(2.0, [10.0, 0.0, 0.0], quarter, true, [10.0, 0.0, 0.0], quarter, [1.0, 0.0, 0.0]);
        text += "\n";
        text += &row(3.0, [15.0, 0.0, 0.0], quarter, true, [15.0, 0.0, 0.0], quarter, [2.0, 0.0, 0.0]);
        text += "\n";
        text += &row(4.0, [15.0, 0.0, 0.0], quarter, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        Track::parse(&text).expect("the sample route parses")
    }

    #[test]
    fn a_recorded_csv_parses_into_rows_events_and_counts() {
        let track = sample_track();
        assert_eq!(track.len(), 5);
        assert_eq!(track.duration(), 4.0);
        assert_eq!(track.first_seconds(), 0.0);
        assert_eq!(track.last_seconds(), 4.0);
        assert_eq!(track.vehicle_segments(), 1);
        assert_eq!(track.teleport_count(), 0);
        let events: Vec<(f64, EventKind)> =
            track.events().iter().map(|e| (e.time, e.kind)).collect();
        assert_eq!(events, vec![(2.0, EventKind::EnterVehicle), (4.0, EventKind::ExitVehicle)]);
        let rows = track.rows();
        assert!(rows[2].in_vehicle);
        assert_eq!(rows[3].vehicle, [15.0, 0.0, 0.0]);
        assert_eq!(rows[3].vehicle_velocity, [2.0, 0.0, 0.0]);
        assert!((rows[3].vehicle_speed - 2.0).abs() < 1e-6);
    }

    #[test]
    fn the_parser_refuses_empty_garbage_and_missing_or_bad_columns() {
        assert!(Track::parse("").unwrap_err().contains("empty"));
        assert!(Track::parse(&header()).unwrap_err().contains("no route rows"));

        let good = row(0.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        // Wrong header.
        let bad_header = format!("frame,seconds\n{good}\n{good}\n");
        assert!(Track::parse(&bad_header).unwrap_err().contains("header"));
        // Missing column.
        let mut short = header();
        short += &good.replace(",0,0,0,0,0", "");
        short += "\n";
        assert!(Track::parse(&short).unwrap_err().contains("not 26"));
        // One row only.
        let mut one = header();
        one += &good;
        one += "\n";
        assert!(Track::parse(&one).unwrap_err().contains("two rows"));
        // Non-numeric coordinate.
        let mut text = header();
        text += &good.replace("0.0000,0.0000,0.0000,0.0000", "NaN,0.0000,0.0000,0.0000");
        text += "\n";
        text += &row(1.0, [1.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        assert!(Track::parse(&text).unwrap_err().contains("ped_x"));
        // Garbage row.
        let mut text = header();
        text += &good;
        text += "\nnot,a,route\n";
        assert!(Track::parse(&text).unwrap_err().contains("not 26"));
        // Time going backwards.
        let mut text = header();
        text += &row(1.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(0.5, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        assert!(Track::parse(&text).unwrap_err().contains("goes back"));
        // in_vehicle must be 0 or 1.
        let mut text = header();
        text += &good.replace(",0,0x2:0x0,", ",2,0x2:0x0,");
        text += "\n";
        text += &row(1.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        assert!(Track::parse(&text).unwrap_err().contains("in_vehicle"));
        // A byte order mark is skipped.
        let mut text = String::from("\u{FEFF}");
        text += &header();
        text += &row(0.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(1.0, [1.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        assert!(Track::parse(&text).is_ok());
    }

    #[test]
    fn the_cursor_interpolates_positions_and_headings_monotonically() {
        let track = sample_track();
        let mut cursor = Cursor::new();
        let at0 = cursor.at(&track, 0.5);
        assert_eq!(at0.ped[0], 5.0, "linear position between rows");
        assert!((at0.ped_heading - std::f32::consts::FRAC_PI_4).abs() < 1e-4);
        assert!((at0.ped_speed - 10.0).abs() < 1e-4);
        assert_eq!(cursor.index(), 0);

        // Radian headings wrap the shortest way: 6.2 -> 0.1 passes through 0,
        // not pi.
        assert!(lerp_angle(6.2, 0.1, 0.5).abs() < 0.02, "{}", lerp_angle(6.2, 0.1, 0.5));
        assert!(lerp_angle(0.1, 6.2, 0.5).abs() < 0.02, "{}", lerp_angle(0.1, 6.2, 0.5));
        let mut text = header();
        text += &row(0.0, [0.0; 3], 6.2, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(2.0, [2.0, 0.0, 0.0], 0.1, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(4.0, [4.0, 0.0, 0.0], 0.1, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        let wrap = Track::parse(&text).unwrap();
        let mut cursor = Cursor::new();
        let pose = cursor.at(&wrap, 1.0);
        assert!(wrap_radians(pose.ped_heading).abs() < 0.02, "{}", pose.ped_heading);
        assert_eq!(pose.ped[0], 1.0);
        // Duplicate timestamps never divide by zero.
        let mut text = header();
        text += &row(0.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(1.0, [1.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(1.0, [2.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(2.0, [3.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        let duplicate = Track::parse(&text).unwrap();
        let mut cursor = Cursor::new();
        assert_eq!(cursor.at(&duplicate, 1.0).ped[0], 2.0);
        assert_eq!(cursor.at(&duplicate, 1.5).ped[0], 2.5);
        // Monotonic: an earlier time does not move the cursor back.
        let mut cursor = Cursor::new();
        let later = cursor.at(&track, 2.5);
        assert_eq!(later.ped[0], 12.5);
        let earlier = cursor.at(&track, 0.5);
        assert_eq!(earlier.ped[0], 10.0, "a cursor returns its current row, never goes back");
        assert_eq!(cursor.index(), 2);
    }

    #[test]
    fn the_cursor_clamps_at_the_end_of_the_route() {
        let track = sample_track();
        let mut cursor = Cursor::new();
        let end = cursor.at(&track, 3.9);
        assert_eq!(end.in_vehicle, true);
        assert_eq!(end.vehicle[0], 15.0, "a transition holds the previous pose until its row");
        assert!(!track.finished(3.9));
        let after = cursor.at(&track, 99.0);
        assert_eq!(after.ped, [15.0, 0.0, 0.0]);
        assert!((after.ped_heading - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        assert!(track.finished(4.0));
        assert_eq!(track.pose_at(-1.0).ped, [0.0; 3]);
        assert_eq!(track.pose_at(99.0).ped, [15.0, 0.0, 0.0]);
        assert_eq!(track.pose_at(1.5).vehicle[0], 0.0, "a transition holds the previous pose");
        assert_eq!(track.pose_at(2.5).vehicle[0], 12.5);
    }

    #[test]
    fn teleport_points_are_jumps_between_same_state_samples() {
        let mut text = header();
        text += &row(0.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(1.0, [60.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(2.0, [61.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(3.0, [61.0, 0.0, 0.0], 0.0, true, [61.0, 0.0, 0.0], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(4.0, [100.0, 0.0, 0.0], 0.0, true, [100.0, 0.0, 0.0], 0.0, [10.0, 0.0, 0.0]);
        text += "\n";
        text += &row(5.0, [101.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        let track = Track::parse(&text).unwrap();
        let kinds: Vec<EventKind> = track.events().iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![
                EventKind::Teleport,
                EventKind::EnterVehicle,
                EventKind::Teleport,
                EventKind::ExitVehicle
            ]
        );
        assert_eq!(track.teleport_count(), 2);
        assert_eq!(track.vehicle_segments(), 1);
        // A 39 m jump at 10 m/s over 1 s is not coverable (more than double);
        // at 100 m/s 49 m is coverable and below the threshold, 51 m is not.
        let a = Row {
            seconds: 0.0,
            ped: [0.0; 3],
            ped_heading: 0.0,
            in_vehicle: true,
            vehicle: [0.0; 3],
            vehicle_heading: 0.0,
            vehicle_velocity: [10.0, 0.0, 0.0],
            vehicle_speed: 10.0,
            pad_buttons: 0,
            pad_lt: 0.0,
            pad_rt: 0.0,
        };
        let mut b = a;
        b.seconds = 1.0;
        b.vehicle = [39.0, 0.0, 0.0];
        assert!(is_jump(&a, &b), "39 m in 1 s at 10 m/s is beyond the recorded speed");
        let fast = Row { vehicle_velocity: [100.0, 0.0, 0.0], vehicle_speed: 100.0, ..a };
        b.vehicle = [49.0, 0.0, 0.0];
        assert!(!is_jump(&fast, &b), "49 m at 100 m/s is coverable and under 50 m");
        b.vehicle = [51.0, 0.0, 0.0];
        assert!(is_jump(&fast, &b), "over the 50 m threshold is a jump");
        // Distance beyond the recorded speed coverage: 10 m in 0.1 s at 1 m/s.
        let a2 = Row { vehicle_speed: 1.0, vehicle_velocity: [1.0, 0.0, 0.0], ..a };
        let b2 = Row { seconds: 0.1, vehicle: [10.0, 0.0, 0.0], ..a };
        assert!(is_jump(&a2, &b2));
        // A transition is not a teleport.
        let mut text = header();
        text += &row(0.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(1.0, [500.0, 0.0, 0.0], 0.0, true, [500.0, 0.0, 0.0], 0.0, [0.0; 3]);
        text += "\n";
        let transition = Track::parse(&text).unwrap();
        assert_eq!(transition.events().len(), 1);
        assert_eq!(transition.events()[0].kind, EventKind::EnterVehicle);
        assert_eq!(transition.teleport_count(), 0);
    }

    #[test]
    fn the_steering_geometry_works_in_radians() {
        use std::f32::consts::{FRAC_PI_2, PI};
        let eps = 1e-4;
        assert!((wrap_radians(2.0 * PI + 0.5) - 0.5).abs() < eps);
        assert!((wrap_radians(-2.0 * PI - 0.5) + 0.5).abs() < eps);
        assert!((wrap_radians(PI) + PI).abs() < eps);
        assert!((heading_error(0.5, 2.0 * PI - 0.3) - 0.8).abs() < eps);
        assert!((heading_error(2.0 * PI - 0.3, 0.5) + 0.8).abs() < eps);
        assert!(lerp_angle(2.0 * PI - 0.05, 0.05, 0.5).abs() < eps);
        // 1.5708 rad is +90 degrees: a direction heading of pi/2 faces -x.
        assert!((direction_heading(0.0, 1.0)).abs() < eps);
        assert!((direction_heading(-1.0, 0.0) - FRAC_PI_2).abs() < 1e-3);
        assert!((direction_heading(0.0, -1.0).abs() - PI).abs() < 1e-3);
        assert!((direction_heading(1.0, 0.0) + FRAC_PI_2).abs() < 1e-3);

        // Facing north (+y): north is forward, east is right.
        let (x, y) = world_to_stick([0.0, 1.0], 0.0, 1.0);
        assert!(x.abs() < 1e-5 && (y - 1.0).abs() < 1e-5, "{x} {y}");
        let (x, y) = world_to_stick([1.0, 0.0], 0.0, 1.0);
        assert!((x - 1.0).abs() < 1e-5 && y.abs() < 1e-5, "{x} {y}");
        // Facing west (-x, 1.5708 rad = +90 deg): north is right.
        let (x, y) = world_to_stick([0.0, 1.0], 1.5708, 1.0);
        assert!((x - 1.0).abs() < 1e-4 && y.abs() < 1e-4, "{x} {y}");
        // Facing east (+x, 4.7124 rad = 270 deg): north is left.
        let (x, y) = world_to_stick([0.0, 1.0], 4.7124, 1.0);
        assert!((x + 1.0).abs() < 1e-4 && y.abs() < 1e-4, "{x} {y}");
    }

    #[test]
    fn the_foot_command_walks_runs_and_stands_still() {
        use std::f32::consts::FRAC_PI_2;
        // Standing still: no stick, no velocity.
        let still = foot_command([0.0; 3], 0.0, [1.0, 0.0, 0.0], 0.0);
        assert_eq!(still.velocity, [0.0, 0.0]);
        assert_eq!((still.stick_x, still.stick_y), (0.0, 0.0));
        assert!(!still.running);

        // Walking north facing north: forward stick, velocity north at 2 m/s.
        let walk = foot_command([0.0; 3], 0.0, [0.0, 3.0, 0.0], 2.0);
        assert!(!walk.running);
        assert!(walk.stick_x.abs() < 1e-5);
        assert!((walk.stick_y - 0.35) > 0.0 && walk.stick_y <= 1.0, "{}", walk.stick_y);
        assert!((walk.velocity[0]).abs() < 1e-5);
        assert!((walk.velocity[1] - 2.0).abs() < 1e-5);

        // Running above the threshold and capped at MAX_FOOT_SPEED_MPS.
        let run = foot_command([0.0; 3], 0.0, [0.0, 10.0, 0.0], 20.0);
        assert!(run.running);
        assert!((run.velocity[1] - MAX_FOOT_SPEED_MPS).abs() < 1e-4);
        assert!((run.stick_y - 1.0).abs() < 1e-4);

        // Target east while facing north: stick right.
        let right = foot_command([0.0; 3], 0.0, [3.0, 0.0, 0.0], 3.0);
        assert!(right.stick_x > 0.0 && right.stick_y.abs() < 1e-5);
        assert!((right.velocity[0] - 3.0).abs() < 1e-4);

        // Facing west (pi/2 rad) toward north: stick right, velocity north.
        let west = foot_command([0.0; 3], FRAC_PI_2, [0.0, 3.0, 0.0], 3.0);
        assert!(west.stick_x > 0.0 && west.stick_y.abs() < 1e-4, "{} {}", west.stick_x, west.stick_y);
        assert!((west.velocity[1] - 3.0).abs() < 1e-4);
    }

    #[test]
    fn the_drive_command_copies_the_reference_formulas() {
        // Heading 0, driving north at 10 m/s on target, no position error:
        // angular velocity 0, throttle right_trigger 0.28, left 0.
        let cmd = drive_command([0.0; 3], 0.0, [0.0, 0.0, 0.0], [0.0, 10.0], [0.0, 10.0]);
        assert!(cmd.angular_z.abs() < 1e-5);
        assert!(cmd.stick_x.abs() < 1e-5);
        assert!(cmd.left_trigger.abs() < 1e-5);
        assert!((cmd.right_trigger - 0.28).abs() < 1e-5);
        assert!((cmd.velocity[0]).abs() < 1e-5);
        assert!((cmd.velocity[1] - 10.0).abs() < 1e-5);

        // Yaw error: lookahead east (+x) with heading 0 gives -pi/2 yaw,
        // clamped angular velocity -1.6 and stick x +1.
        let cmd = drive_command([0.0; 3], 0.0, [0.0, 0.0, 0.0], [0.0, 0.0], [10.0, 0.0]);
        assert_eq!(cmd.angular_z, -1.6);
        assert_eq!(cmd.stick_x, 1.0);

        // Radian heading pin: facing west (1.5708 rad) and looking north
        // gives -pi/2 yaw, so angular velocity -1.6 and stick x +1. (If the
        // value were read as degrees the yaw would be a different angle.)
        let cmd = drive_command([0.0; 3], 1.5708, [0.0, 0.0, 0.0], [0.0, 0.0], [0.0, 10.0]);
        assert_eq!(cmd.angular_z, -1.6);
        assert_eq!(cmd.stick_x, 1.0);
        // Facing east (4.7124 rad = 270 deg) and looking north gives +pi/2:
        // angular velocity +1.6 and stick x -1.
        let cmd = drive_command([0.0; 3], 4.7124, [0.0, 0.0, 0.0], [0.0, 0.0], [0.0, 10.0]);
        assert_eq!(cmd.angular_z, 1.6);
        assert_eq!(cmd.stick_x, -1.0);

        // Position correction adds 3*error/8 m/s when far, and acceleration
        // drives the triggers: 10 -> 20 m/s over the 0.12 s lookahead.
        let cmd = drive_command([-8.0, 0.0, 0.0], 0.0, [0.0, 0.0, 0.0], [0.0, 10.0], [0.0, 20.0]);
        // dx = 24, dy = 0, correction = 1/3, x = 8.
        assert!((cmd.velocity[0] - 8.0).abs() < 1e-4);
        let acc = (20.0 - 10.0) / 0.12;
        assert!((cmd.acceleration - acc).abs() < 1e-3);
        assert!(cmd.left_trigger.abs() < 1e-5, "positive acceleration");
        assert!((cmd.right_trigger - (0.28 + acc * 0.09).min(1.0)).abs() < 1e-4);
        // Deceleration: left_trigger takes the brake.
        let brake = drive_command([0.0; 3], 0.0, [0.0, 0.0, 0.0], [0.0, 10.0], [0.0, 0.0]);
        assert!((brake.acceleration + 10.0 / 0.12).abs() < 0.01);
        assert!((brake.left_trigger - (10.0_f32 / 0.12 * 0.085).min(0.9)).abs() < 1e-4);
        assert_eq!(brake.right_trigger, 0.0);
    }

    #[test]
    fn the_resync_fires_after_a_second_over_threshold_and_is_bounded() {
        let mut r = Resync::new(2);
        assert!(!r.update(0.0, 20.0));
        assert!(!r.update(0.5, 20.0));
        assert!(!r.update(1.0, 20.0), "not more than a second yet");
        assert!(r.update(1.01, 20.0));
        assert_eq!(r.count(), 1);
        assert!(!r.update(1.5, 20.0));
        assert!(r.update(2.02, 20.0));
        assert_eq!(r.count(), 2);
        assert!(!r.update(4.0, 20.0), "bounded: the limit stops further re-syncs");
        assert_eq!(r.count(), 2);

        // Under the threshold resets the clock.
        let mut r = Resync::new(9);
        assert!(!r.update(0.0, 16.0));
        assert!(!r.update(0.8, 16.0));
        assert!(!r.update(0.9, 14.0));
        assert!(!r.update(1.0, 16.0));
        assert!(!r.update(1.9, 16.0));
        assert!(r.update(2.01, 16.0));
    }

    #[test]
    fn the_lane_corridor_intercepts_a_car_crossing_ahead() {
        let route: Vec<CorridorPoint> = (0..LANE_SAMPLES)
            .map(|i| CorridorPoint {
                at: [0.0, i as f32 * LANE_STEP_S * 10.0, 0.0],
                velocity: [0.0, 10.0],
            })
            .collect();
        // A car beside the first point, stationary, is inside the 4.5 m
        // radius; one 8 m off the path is not.
        assert!(intercepts(&route, [2.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
        assert!(!intercepts(&route, [8.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
        // A car far above the route misses (height gate 3 m).
        assert!(!intercepts(&route, [0.0, 0.0, 20.0], [0.0, 0.0, 0.0]));
        // A car already behind the corridor with no motion does not count.
        assert!(!intercepts(&route, [0.0, -20.0, 0.0], [0.0, 0.0, 0.0]));
    }

    #[test]
    fn the_playback_constants_are_the_reference_values() {
        assert_eq!(TELEPORT_JUMP_M, 50.0);
        assert_eq!(RESYNC_ERROR_M, 15.0);
        assert_eq!(RESYNC_HOLD_S, 1.0);
        assert_eq!(RESYNC_LIMIT, 50);
        assert_eq!(LOG_TICKS, 600);
        assert_eq!(WALK_LOOKAHEAD_S, 0.35);
        assert_eq!(DRIVE_LOOKAHEAD_S, 0.12);
        assert_eq!(SPAWN_TASK_HASH, 0xB160_382E_3F59_FF92);
        assert_eq!(PIN_RVA, 0x381_A110);
        assert_eq!(UNPIN_RVA, 0x205_D410);
        assert_eq!(TEMPESTA, 0xC5DF_EB18_0225_A12A);
        assert_eq!(ENTER_RADIUS_M, 10.0);
        assert_eq!(PLAY_NATIVES.len(), 38);
        let unique: std::collections::HashSet<u64> = PLAY_NATIVES.iter().copied().collect();
        assert_eq!(unique.len(), 38, "every playback native id is unique");
        // The wanted-level pair: the reference's per-tick max (0) and its
        // clear with the ped handle.
        assert!(PLAY_NATIVES.contains(&NATIVE_SET_MAX_WANTED_LEVEL));
        assert!(PLAY_NATIVES.contains(&NATIVE_CLEAR_PLAYER_WANTED_LEVEL));
        // No street/area clear native: the playback keeps the save's cars (the reference's
        // per-tick density only; a 300 m clear faulted a worker thread).
        for id in [
            NATIVE_CLEAR_AREA,
            NATIVE_CLEAR_AREA_OF_PEDS,
            NATIVE_CLEAR_AMBIENT_ROAD_POPULATION,
        ] {
            assert!(
                !PLAY_NATIVES.contains(&id),
                "clearing native {id:#018x} not in the playback set"
            );
        }
    }

    #[test]
    fn the_inner_call_gate_ticks_only_inside_script_call_on_a_new_frame() {
        let inputs = || InnerGate {
            thread: 0x1000,
            tls_block: true,
            vm_ready: true,
            thread_calls: 1,
            tls_thread: 0x1000,
            instance: 0x2000,
            script_id: 0x77,
            frame: 100,
            last_frame: u32::MAX,
        };
        assert_eq!(decide_inner(&inputs()), Ok(()), "the inner interpreter call ticks");
        // The script_call-site outermost state (thread_calls 0, before script_call's
        // increment) and a nested re-entry (2, a native calling back into script_call)
        // do not tick.
        let mut g = inputs();
        g.thread_calls = 0;
        assert_eq!(decide_inner(&g), Err(InnerSkip::NotInnerCall));
        let mut g = inputs();
        g.thread_calls = 2;
        assert_eq!(decide_inner(&g), Err(InnerSkip::NotInnerCall));
        let mut g = inputs();
        g.tls_thread = 0x3000;
        assert_eq!(decide_inner(&g), Err(InnerSkip::NotInnerCall), "not the current thread");
        let mut g = inputs();
        g.thread = 0;
        assert_eq!(decide_inner(&g), Err(InnerSkip::NullThread));
        let mut g = inputs();
        g.tls_block = false;
        assert_eq!(decide_inner(&g), Err(InnerSkip::NoTlsBlock));
        let mut g = inputs();
        g.vm_ready = false;
        assert_eq!(decide_inner(&g), Err(InnerSkip::VmNotReady));
        let mut g = inputs();
        g.instance = 0;
        assert_eq!(decide_inner(&g), Err(InnerSkip::NoInstance));
        let mut g = inputs();
        g.script_id = 0;
        assert_eq!(decide_inner(&g), Err(InnerSkip::NoScript));
        let mut g = inputs();
        g.last_frame = g.frame;
        assert_eq!(decide_inner(&g), Err(InnerSkip::SameFrame));
    }

    #[test]
    fn an_existing_vehicle_is_chosen_only_within_the_radius_and_not_the_previous_car() {
        let pose = [10.0, 20.0, 3.0];
        let near = ([0x11, 0], [13.0, 20.0, 3.0]); // 3 m
        let far = ([0x12, 0], [25.0, 20.0, 3.0]); // 15 m
        assert_eq!(choose_vehicle(&[far, near], pose, ENTER_RADIUS_M, None), Some((near.0, 3.0)));
        assert_eq!(choose_vehicle(&[far], pose, ENTER_RADIUS_M, None), None, "beyond the radius");
        // Exactly at the radius is in; a hair beyond is out.
        let edge = ([0x13, 0], [10.0 + ENTER_RADIUS_M, 20.0, 3.0]);
        assert_eq!(choose_vehicle(&[edge], pose, ENTER_RADIUS_M, None), Some((edge.0, ENTER_RADIUS_M)));
        let beyond = ([0x14, 0], [10.0 + ENTER_RADIUS_M + 0.05, 20.0, 3.0]);
        assert_eq!(choose_vehicle(&[beyond], pose, ENTER_RADIUS_M, None), None);
        // The previous segment's car is skipped even when nearest.
        let other = ([0x15, 0], [15.0, 20.0, 3.0]);
        assert_eq!(
            choose_vehicle(&[near, other], pose, ENTER_RADIUS_M, Some(near.0)),
            Some((other.0, 5.0))
        );
        assert_eq!(choose_vehicle(&[near], pose, ENTER_RADIUS_M, Some(near.0)), None);
        assert_eq!(choose_vehicle(&[], pose, ENTER_RADIUS_M, None), None);
        // Height counts too: 12 m above the pose at the same x/y is outside 10 m.
        let above = ([0x16, 0], [10.0, 20.0, 15.0]);
        assert_eq!(choose_vehicle(&[above], pose, ENTER_RADIUS_M, None), None);
    }

    #[test]
    fn the_spawn_block_carries_the_recorded_heading_radians() {
        // The spawn heading is the recorded CSV/GET_ENTITY_HEADING value in
        // radians, passed through unchanged into the create block.
        let cells = spawn_cells(TEMPESTA, [1.5, -2.5, 3.25], 1.5708, 42);
        assert_eq!(cells[0], TEMPESTA);
        assert_eq!(cells[3], 0xffff_ffff_u64 << 32);
        assert_eq!(cells[4], bits(1.5) | bits(-2.5) << 32);
        assert_eq!(cells[5], bits(3.25));
        assert_eq!(f32::from_bits(cells[6] as u32), 1.5708);
        assert_eq!(cells[7], 0x10100);
        assert_eq!(cells[10], 0xbf80_0000_0000_0000);
        assert_eq!(cells[13], 42);
        // A heading from a parsed CSV row reaches the block unchanged.
        let heading = 2.75_f32;
        let cells = spawn_cells(TEMPESTA, [0.0; 3], heading, 7);
        assert_eq!(f32::from_bits(cells[6] as u32), heading);
    }

    /// A route on foot with a recorded teleport at t=4: the first place to
    /// t=2, 2000 m east at t=4, then a short walk.
    fn far_track() -> Track {
        let mut text = header();
        for (t, x) in [(0.0, 0.0), (2.0, 10.0), (4.0, 2000.0), (6.0, 2005.0), (8.0, 2010.0)] {
            text += &row(t, [x, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
            text += "\n";
        }
        Track::parse(&text).expect("the far route parses")
    }

    #[test]
    fn a_recorded_pose_ahead_matching_the_actual_position_is_adopted() {
        let track = far_track();
        // 3000 m off the recorded pose at t=2.5 but 1 m from the recorded row
        // at t=6: the title's teleport landed on the track ahead, so the row
        // nearest the actual position (t=6, 1 m) is adopted, not t=4 (4 m).
        let adopted = adopt_teleport(&track, 2.5, 3000.0, [2004.0, 0.0, 0.0], false);
        assert_eq!(adopted, Some(Adopted { time: 6.0, error_m: 1.0 }));
        // Within the threshold there is nothing to adopt.
        assert_eq!(adopt_teleport(&track, 2.5, ADOPT_ERROR_M, [2004.0, 0.0, 0.0], false), None);
        assert_eq!(adopt_teleport(&track, 2.5, 99.0, [2004.0, 0.0, 0.0], false), None);
        // Beyond the 25 m radius nothing matches, and rows at or behind t are
        // never candidates.
        assert_eq!(adopt_teleport(&track, 2.5, 3000.0, [2004.0, 30.0, 0.0], false), None);
        assert_eq!(adopt_teleport(&track, 8.0, 3000.0, [2005.0, 0.0, 0.0], false), None);
        // The window: a match 119 s ahead is adopted, 121 s ahead is not.
        let mut text = header();
        text += &row(0.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(119.0, [500.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(121.0, [900.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        let window = Track::parse(&text).unwrap();
        assert_eq!(adopt_teleport(&window, 0.0, 900.0, [900.0, 0.0, 0.0], false), None);
        assert_eq!(
            adopt_teleport(&window, 0.0, 900.0, [500.0, 0.0, 0.0], false),
            Some(Adopted { time: 119.0, error_m: 0.0 })
        );
        // Only a row of the same in-vehicle state matches: an in-vehicle
        // actual is compared with the vehicle column of in-vehicle rows.
        let mut text = header();
        text += &row(0.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(1.0, [400.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(2.0, [400.0, 0.0, 0.0], 0.0, true, [800.0, 0.0, 0.0], 0.0, [0.0; 3]);
        text += "\n";
        let mixed = Track::parse(&text).unwrap();
        assert_eq!(adopt_teleport(&mixed, 0.0, 400.0, [400.0, 0.0, 0.0], true), None);
        assert_eq!(
            adopt_teleport(&mixed, 0.0, 800.0, [800.0, 0.0, 0.0], true),
            Some(Adopted { time: 2.0, error_m: 0.0 })
        );
        assert_eq!(
            adopt_teleport(&mixed, 0.0, 400.0, [400.0, 0.0, 0.0], false),
            Some(Adopted { time: 1.0, error_m: 0.0 })
        );
    }

    #[test]
    fn the_cursor_seeks_forward_only_and_the_events_jumped_over_are_skipped() {
        let track = sample_track();
        // Events at t=2 (enter) and t=4 (exit).
        assert_eq!(next_event_after(&track, 0.0), 0, "the enter at 2 is still ahead");
        assert_eq!(next_event_after(&track, 2.0), 1, "the event at the adopted time is skipped too");
        assert_eq!(next_event_after(&track, 2.5), 1);
        assert_eq!(next_event_after(&track, 4.0), 2, "past every event");
        assert_eq!(next_event_after(&track, 99.0), 2);

        let mut cursor = Cursor::new();
        assert_eq!(cursor.at(&track, 0.5).ped[0], 5.0);
        // Seek to the row at t=2 (in-vehicle): the cursor lands there and at()
        // holds that row's pose for a time before it.
        cursor.seek(&track, 2.0);
        assert_eq!(cursor.index(), 2);
        assert_eq!(cursor.at(&track, 2.0).ped, [10.0, 0.0, 0.0]);
        // A seek backwards never moves the cursor.
        cursor.seek(&track, 0.5);
        assert_eq!(cursor.index(), 2);
        assert_eq!(cursor.at(&track, 0.5).ped, [10.0, 0.0, 0.0]);
        // Past the end it clamps at the last row.
        let mut end = Cursor::new();
        end.seek(&track, 99.0);
        assert_eq!(end.index(), 4);
        assert_eq!(end.at(&track, 99.0).ped, [15.0, 0.0, 0.0]);
    }

    #[test]
    fn the_ped_is_seated_only_when_it_is_not_already_in_the_car() {
        assert_eq!(seat_plan(true, true, [0.0; 3], [90.0, 0.0, 0.0]), Seat::Seated);
        // At the car (within the reference's 4 m driver's-door radius) it is
        // seated in place; further away it is placed at the car first.
        assert_eq!(seat_plan(false, true, [3.9, 0.0, 0.0], [0.0; 3]), Seat::Seat);
        assert_eq!(seat_plan(false, true, [4.0, 0.0, 0.0], [0.0; 3]), Seat::Seat);
        assert_eq!(seat_plan(false, true, [4.1, 0.0, 0.0], [0.0; 3]), Seat::PlaceAndSeat);
        assert_eq!(seat_plan(false, true, [0.0, 9.0, 0.0], [0.0; 3]), Seat::PlaceAndSeat);
    }

    #[test]
    fn the_seat_plan_never_places_or_seats_a_ped_into_a_car_that_no_longer_resolves() {
        // The dead handle reads (0, 0, 0): the play-3 t≈333 state is in-vehicle
        // with the car gone and the ped at (-6582.54, 3915.91). A PlaceAndSeat
        // would write the ped to the origin and the next read would be (0, 0, 0).
        let dead = [0.0; 3];
        let ped = [-6582.54, 3915.91, 8.12];
        assert_eq!(seat_plan(false, false, ped, dead), Seat::Unresolved);
        assert_eq!(seat_plan(true, false, ped, dead), Seat::Unresolved, "no write even if the ped reads in-car");
        // A resolved car keeps the seat plan.
        assert_eq!(seat_plan(false, true, [3.0, 0.0, 0.0], [0.0; 3]), Seat::Seat);
        assert_eq!(seat_plan(false, true, [10.0, 0.0, 0.0], [0.0; 3]), Seat::PlaceAndSeat);
        assert_eq!(seat_plan(true, true, [10.0, 0.0, 0.0], [0.0; 3]), Seat::Seated);
    }

    #[test]
    fn the_exit_release_waits_for_the_ped_to_leave_the_vehicle_and_is_bounded() {
        // The ped is already out: placed on the first step, no retries.
        let mut release = ExitRelease::new(2);
        assert_eq!(release.step(false), ExitStep::Place);
        assert_eq!(release.tries(), 0);
        // Still in a vehicle: the clear repeats, bounded by the limit.
        let mut release = ExitRelease::new(2);
        assert_eq!(release.step(true), ExitStep::Retry);
        assert_eq!(release.step(true), ExitStep::Retry);
        assert_eq!(release.tries(), 2);
        assert_eq!(release.step(true), ExitStep::GiveUp);
        assert_eq!(release.step(true), ExitStep::GiveUp, "the limit holds");
        // Leaving mid-way places it.
        let mut release = ExitRelease::new(5);
        assert_eq!(release.step(true), ExitStep::Retry);
        assert_eq!(release.step(false), ExitStep::Place);
        // The placement's hold check: only a ped out of any vehicle that is
        // not at the pose it was placed on is placed again, bounded.
        assert!(!exit_hold_again(99.0, true, 0), "a ped in a vehicle is not re-placed");
        assert!(!exit_hold_again(EXIT_HOLD_M, false, 0), "at the radius it holds");
        assert!(exit_hold_again(EXIT_HOLD_M + 0.1, false, 0));
        assert!(exit_hold_again(5.0, false, EXIT_HOLD_LIMIT - 1));
        assert!(!exit_hold_again(5.0, false, EXIT_HOLD_LIMIT), "bounded");
    }

    #[test]
    fn the_adoption_and_seating_constants_are_the_brief_values() {
        assert_eq!(ADOPT_ERROR_M, 100.0);
        assert_eq!(ADOPT_RADIUS_M, 25.0);
        assert_eq!(ADOPT_WINDOW_S, 120.0);
        assert_eq!(SEAT_RADIUS_M, 4.0);
        assert_eq!(SEAT_RETRIES, 60);
        assert_eq!(EXIT_RELEASE_LIMIT, 20);
        assert_eq!(EXIT_HOLD_M, 2.0);
        assert_eq!(EXIT_HOLD_LIMIT, 3);
    }

    #[test]
    fn the_tracked_position_is_the_car_while_it_resolves_and_the_ped_when_it_does_not() {
        let car = [1.0, 2.0, 3.0];
        let ped = [-6582.54, 3915.91, 8.12];
        // In a vehicle with the car handle resolving: the car's position.
        assert_eq!(tracked_entity(true, true), Tracked::Car);
        assert_eq!(tracked_position(true, true, car, ped), car);
        // In a vehicle whose car handle no longer resolves (the title took it
        // away, the read is (0, 0, 0)): the ped's own position.
        assert_eq!(tracked_entity(true, false), Tracked::Ped);
        assert_eq!(tracked_position(true, false, [0.0; 3], ped), ped);
        // On foot: the ped's position either way.
        assert_eq!(tracked_entity(false, true), Tracked::Ped);
        assert_eq!(tracked_position(false, true, car, ped), ped);
        assert_eq!(tracked_position(false, false, car, ped), ped);
    }

    #[test]
    fn a_legacy_23_column_csv_parses_with_no_recorded_buttons() {
        use crate::script_route::LEGACY_CSV_HEADER;
        let legacy_row = |seconds: f64, x: f32| {
            format!(
                "0,{seconds:.3},7,0x1:0x0,{x:.4},0.0000,0.0000,0.0000,0,0x0:0x0,0.0000,0.0000,\
                 0.0000,0.0000,0.0000,0.0000,0.0000,0.0000,0,0,0,0,0"
            )
        };
        let mut text = format!("{LEGACY_CSV_HEADER}\n");
        text += &legacy_row(0.0, 0.0);
        text += "\n";
        text += &legacy_row(1.0, 5.0);
        text += "\n";
        let track = Track::parse(&text).expect("the legacy header still parses");
        assert_eq!(track.len(), 2);
        assert_eq!(track.rows()[1].ped[0], 5.0);
        assert_eq!(track.rows()[1].pad_buttons, 0, "no pad column: no buttons");
        assert_eq!(track.buttons_at(0.5), 0);
        // The pad columns are the new header's alone: 23 cells under it are
        // refused, as are 26 cells under the legacy header.
        let mut text = header();
        text += &legacy_row(0.0, 0.0);
        text += "\n";
        text += &legacy_row(1.0, 1.0);
        text += "\n";
        assert!(Track::parse(&text).unwrap_err().contains("not 26"));
        let mut text = format!("{LEGACY_CSV_HEADER}\n");
        text += &row(0.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(1.0, [1.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        assert!(Track::parse(&text).unwrap_err().contains("not 23"));
    }

    #[test]
    fn the_recorded_pad_buttons_column_is_read_and_replayed_at_the_nearest_row() {
        // Three rows at 0, 1 and 2 s; A pressed on the 1 s row, X on the 2 s.
        let mut text = header();
        text += &row_with_buttons(0.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3], 0);
        text += "\n";
        text += &row_with_buttons(1.0, [1.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3], 0x4);
        text += "\n";
        text += &row_with_buttons(2.0, [2.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3], 0x10);
        text += "\n";
        let track = Track::parse(&text).expect("the pad columns parse");
        assert_eq!(track.rows()[1].pad_buttons, 0x4);
        assert_eq!(track.rows()[2].pad_buttons, 0x10);
        // Nearest row wins; a tie (0.5 s) lands on the earlier row.
        assert_eq!(track.buttons_at(-5.0), 0, "before the first row: the first row");
        assert_eq!(track.buttons_at(0.4), 0, "0.4 from the 0 s row, 0.6 from the 1 s row");
        assert_eq!(track.buttons_at(0.5), 0, "a tie lands on the earlier row (the 0 s row)");
        assert_eq!(track.buttons_at(0.9), 0x4);
        assert_eq!(track.buttons_at(1.4), 0x4, "0.4 from the 1 s row, 0.6 from the 2 s row");
        assert_eq!(track.buttons_at(1.5), 0x4, "a tie lands on the earlier row");
        assert_eq!(track.buttons_at(1.6), 0x10, "0.4 from the 2 s row, 0.6 from the 1 s row");
        assert_eq!(track.buttons_at(99.0), 0x10, "after the last row: the last row");
        // The pad columns are numbers: a bad button or trigger is refused.
        let mut text = header();
        text += &row_with_buttons(0.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3], 0)
            .replace(",0,0.0000,0.0000", ",not-a-bitmask,0.0000,0.0000");
        text += "\n";
        text += &row(1.0, [1.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        assert!(Track::parse(&text).unwrap_err().contains("pad_buttons"));
        let mut text = header();
        text += &row_with_buttons(0.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3], 0)
            .replace(",0,0.0000,0.0000", ",0,NaN,0.0000");
        text += "\n";
        text += &row(1.0, [1.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        assert!(Track::parse(&text).unwrap_err().contains("pad_lt"));
    }

    #[test]
    fn the_traffic_switch_words_parse_and_moving_is_the_default() {
        assert_eq!(TRAFFIC_WORDS, ["off", "density", "moving"]);
        assert_eq!(Traffic::default(), Traffic::Moving);
        assert_eq!(Traffic::from_word("off"), Some(Traffic::Off));
        assert_eq!(Traffic::from_word(" density "), Some(Traffic::Density));
        assert_eq!(Traffic::from_word("DENSITY"), Some(Traffic::Density));
        assert_eq!(Traffic::from_word("Moving"), Some(Traffic::Moving));
        assert_eq!(Traffic::from_word("parked"), None, "an unknown word is not a mode");
        assert_eq!(Traffic::from_word(""), None);
        assert_eq!(Traffic::Off.name(), "off");
        assert_eq!(Traffic::Density.name(), "density");
        assert_eq!(Traffic::Moving.name(), "moving");
        assert!(!Traffic::Off.clears_density() && !Traffic::Off.clears_lane());
        assert!(Traffic::Density.clears_density());
        assert!(!Traffic::Density.clears_lane(), "density writes no lane");
        assert!(Traffic::Moving.clears_density());
        assert!(Traffic::Moving.clears_lane());
        assert_eq!(MOVING_MPS, 1.0);
        assert_eq!(LANE_AHEAD_M, 20.0);
    }

    #[test]
    fn the_moving_traffic_mode_clears_only_moving_cars_ahead_while_in_a_car() {
        let moving = [3.0, 4.0, 0.0]; // 5 m/s
        let parked = [0.4, 0.3, 0.0]; // 0.5 m/s
        let edge = [1.0, 0.0, 0.0]; // exactly the threshold: not above it
        assert!(is_moving(moving));
        assert!(!is_moving(parked));
        assert!(!is_moving(edge));
        // In a car, the car moving, within the corridor: cleared.
        assert!(lane_may_defer(Traffic::Moving, true, moving, 10.0));
        // The corridor's edge is 20 m: at it in, a hair beyond out.
        assert!(lane_may_defer(Traffic::Moving, true, moving, LANE_AHEAD_M));
        assert!(!lane_may_defer(Traffic::Moving, true, moving, LANE_AHEAD_M + 0.1));
        // Parked/stationary cars are never touched, however close.
        assert!(!lane_may_defer(Traffic::Moving, true, parked, 0.0));
        // On foot: never.
        assert!(!lane_may_defer(Traffic::Moving, false, moving, 0.0));
        // off and density never defer at all.
        assert!(!lane_may_defer(Traffic::Off, true, moving, 0.0));
        assert!(!lane_may_defer(Traffic::Density, true, moving, 0.0));
    }

    #[test]
    fn the_small_corridor_ahead_is_the_points_within_the_fixed_distance() {
        // Points 2 m apart along +y: 0..=50 m.
        let points: Vec<CorridorPoint> = (0..LANE_SAMPLES)
            .map(|i| CorridorPoint { at: [0.0, i as f32 * 2.0, 0.0], velocity: [0.0, 2.0] })
            .collect();
        let ahead = corridor_ahead(&points);
        assert_eq!(ahead.len(), 11, "0..=20 m in 2 m steps");
        assert_eq!(ahead.last().expect("kept").at[1], 20.0);
        assert_eq!(corridor_ahead(&points[..1]).len(), 1, "always at least the first point");
        assert!(corridor_ahead(&[]).is_empty());
        // A point off the path between kept ones is dropped.
        let mut with_gap = points[..3].to_vec();
        with_gap[1].at = [0.0, 2.0, 50.0];
        let kept = corridor_ahead(&with_gap);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].at[1], 0.0);
        assert_eq!(kept[1].at[1], 4.0);
    }

    #[test]
    fn a_scouting_step_never_indexes_past_a_truncated_corridor() {
        // The reference's scouting steps (LANE_SAMPLES / 2 = 13 and
        // LANE_SAMPLES - 1 = 25) on the full 26-point corridor aim at the
        // same points as before.
        let full: Vec<CorridorPoint> = (0..LANE_SAMPLES)
            .map(|i| CorridorPoint { at: [0.0, i as f32, 0.0], velocity: [0.0, 1.0] })
            .collect();
        assert_eq!(scout_goal(&full, LANE_SAMPLES / 2).map(|p| p.at[1]), Some(13.0));
        assert_eq!(scout_goal(&full, LANE_SAMPLES - 1).map(|p| p.at[1]), Some(25.0));
        // A corridor truncated short of the steps (the `moving` mode's 20 m:
        // a fast car keeps fewer than 26 points) clamps to the last kept
        // point instead of indexing past the end (verifier F1): 8 points,
        // both steps land on the last kept point (7).
        let short: Vec<CorridorPoint> = full[..8].to_vec();
        assert_eq!(scout_goal(&short, LANE_SAMPLES / 2).map(|p| p.at[1]), Some(7.0));
        assert_eq!(scout_goal(&short, LANE_SAMPLES - 1).map(|p| p.at[1]), Some(7.0));
        // Every kept length 1..=26 of a truncated corridor gives a goal that
        // is a kept point, never one past the end.
        for len in 1..=LANE_SAMPLES {
            let kept = corridor_ahead(&full[..len]);
            for step in [LANE_SAMPLES / 2, LANE_SAMPLES - 1] {
                let goal = scout_goal(&kept, step).expect("a kept corridor has a goal");
                assert!(kept.iter().any(|point| point.at == goal.at), "len {len}, step {step}");
                assert_eq!(goal.at[1], (step.min(kept.len() - 1)) as f32);
            }
        }
        // An empty corridor has no goal: the caller stops scouting.
        assert_eq!(scout_goal(&[], LANE_SAMPLES / 2), None);
        assert_eq!(scout_goal(&[], LANE_SAMPLES - 1), None);
    }

    #[test]
    fn a_recorded_jump_over_fifty_metres_is_a_wait_site_and_smaller_jumps_are_not() {
        // far_track: the jump is between rows 1 (t=2) and 2 (t=4), 1990 m.
        let track = far_track();
        let jump = next_wait_jump(&track, 1).expect("the 1990 m jump is a wait site");
        assert_eq!(jump.before_row, 1);
        assert_eq!(jump.jump_row, 2);
        assert_eq!(jump.from_time, 2.0);
        assert_eq!(jump.jump_time, 4.0);
        assert!((jump.jump_m - 1990.0).abs() < 1e-3, "{}", jump.jump_m);
        assert_eq!(next_wait_jump(&track, 3), None, "the short walk steps are not wait sites");

        // A state transition whose ped moved more than 50 m is a wait site
        // too (play-5's veh 1 -> 0 jump at t=439.53, 440.3 m), while a
        // transition with the ped in place is not.
        let mut text = header();
        for (t, x, in_vehicle, vx) in [
            (0.0, 0.0, true, 0.0),
            (1.0, 0.2, false, 0.0),
            (2.0, 100.0, true, 100.0),
            (3.0, 600.0, false, 0.0),
        ] {
            text += &row(t, [x, 0.0, 0.0], 0.0, in_vehicle, [vx, 0.0, 0.0], 0.0, [0.0; 3]);
            text += "\n";
        }
        let track = Track::parse(&text).unwrap();
        let first = next_wait_jump(&track, 1).expect("the 99.8 m jump");
        assert_eq!((first.before_row, first.jump_row), (1, 2));
        let second = next_wait_jump(&track, first.jump_row + 1).expect("the 500 m transition");
        assert_eq!((second.before_row, second.jump_row), (2, 3));
        assert_eq!(second.jump_m, 500.0);

        // The threshold is strictly greater than 50 m: 50.0 m is not a wait
        // site, 50.1 m is.
        let mut text = header();
        for (t, x) in [(0.0, 0.0), (1.0, 50.0), (2.0, 100.1)] {
            text += &row(t, [x, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
            text += "\n";
        }
        let edge = Track::parse(&text).unwrap();
        let jump = next_wait_jump(&edge, 1).expect("only the 50.1 m step is a wait site");
        assert_eq!(jump.jump_row, 2);
        assert!(jump.jump_m > WAIT_JUMP_M && jump.jump_m < 50.2, "{}", jump.jump_m);
    }

    #[test]
    fn the_waiting_state_adopts_a_recorded_pose_after_the_jump_and_times_out() {
        // far_track: jump row 2 at t=4; rows after it: (4, 2000), (6, 2005),
        // (8, 2010).
        let track = far_track();
        let jump = next_wait_jump(&track, 1).unwrap();
        let waiting = Waiting::begin(jump, 100.0);
        // Actual still at the pre-jump pose: nothing to adopt yet.
        assert_eq!(
            wait_step(&track, &waiting, [10.0, 0.0, 0.0], false, 100.5),
            WaitStep::KeepWaiting
        );
        // The title's transition landed 1 m from the t=6 row (4 m from t=4):
        // the nearest row is adopted.
        assert_eq!(
            wait_step(&track, &waiting, [2004.0, 0.0, 0.0], false, 101.0),
            WaitStep::Adopt { time: 6.0, error_m: 1.0 }
        );
        assert_eq!(
            wait_step(&track, &waiting, [2009.0, 0.0, 0.0], false, 101.0),
            WaitStep::Adopt { time: 8.0, error_m: 1.0 }
        );
        // The 30 m radius: at 30 m from the last row in; a hair beyond out.
        assert_eq!(
            match_transition_pose(&track, 2, [2040.0, 0.0, 0.0], false),
            Some(Adopted { time: 8.0, error_m: 30.0 })
        );
        assert_eq!(match_transition_pose(&track, 2, [2040.1, 0.0, 0.0], false), None);
        // The 10 s wall timeout with no match; a match on the timeout tick
        // wins over the timeout.
        assert_eq!(
            wait_step(&track, &waiting, [10.0, 0.0, 0.0], false, 109.99),
            WaitStep::KeepWaiting
        );
        assert_eq!(
            wait_step(&track, &waiting, [10.0, 0.0, 0.0], false, 110.0),
            WaitStep::Timeout
        );
        assert_eq!(
            wait_step(&track, &waiting, [2004.0, 0.0, 0.0], false, 110.0),
            WaitStep::Adopt { time: 6.0, error_m: 1.0 }
        );

        // The 30 s recorded window from the jump row: a row at
        // jump_time + 30 s is in, one past it is not.
        let mut text = header();
        for (t, x) in [(0.0, 0.0), (1.0, 1000.0), (31.0, 1500.0), (32.0, 1800.0)] {
            text += &row(t, [x, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
            text += "\n";
        }
        let window = Track::parse(&text).unwrap();
        assert_eq!(
            match_transition_pose(&window, 1, [1500.0, 0.0, 0.0], false),
            Some(Adopted { time: 31.0, error_m: 0.0 })
        );
        assert_eq!(match_transition_pose(&window, 1, [1800.0, 0.0, 0.0], false), None);

        // Same-state rules: on foot only on-foot rows are candidates; in a
        // vehicle an in-vehicle row is the vehicle column and a post-exit
        // on-foot row the ped column (the transition the title did itself).
        let mut text = header();
        text += &row(0.0, [0.0; 3], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(1.0, [500.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(2.0, [500.0, 0.0, 0.0], 0.0, true, [800.0, 0.0, 0.0], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(3.0, [900.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        let mixed = Track::parse(&text).unwrap();
        assert_eq!(
            match_transition_pose(&mixed, 1, [800.0, 0.0, 0.0], true),
            Some(Adopted { time: 2.0, error_m: 0.0 })
        );
        assert_eq!(
            match_transition_pose(&mixed, 1, [900.0, 0.0, 0.0], true),
            Some(Adopted { time: 3.0, error_m: 0.0 })
        );
        assert_eq!(match_transition_pose(&mixed, 1, [800.0, 0.0, 0.0], false), None);
        assert_eq!(
            match_transition_pose(&mixed, 1, [900.0, 0.0, 0.0], false),
            Some(Adopted { time: 3.0, error_m: 0.0 })
        );
    }

    #[test]
    fn an_in_vehicle_lag_below_the_vehicle_threshold_never_snaps_but_a_real_divergence_snaps_once() {
        assert_eq!(resync_threshold(false), RESYNC_ERROR_M);
        assert_eq!(resync_threshold(true), VEHICLE_RESYNC_ERROR_M);
        assert_eq!(VEHICLE_RESYNC_ERROR_M, 100.0);

        // Play-5's in-vehicle follower lag: 34-39 m held for 20 s never
        // snaps.
        let mut vehicle = Resync::new(RESYNC_LIMIT);
        for step in 0..200 {
            let t = step as f64 * 0.1;
            assert!(!vehicle.update_for(t, 39.0, true), "lag at {t:.1} s must not snap");
        }
        assert_eq!(vehicle.count(), 0);

        // At exactly 100 m no snap; a hair over held more than 1 s snaps
        // once, and the vehicle re-sync is one per divergence episode: still
        // over the threshold, no second snap until the error recovers.
        assert!(!vehicle.update_for(20.0, 100.0, true));
        assert!(!vehicle.update_for(21.0, 100.0, true));
        assert!(!vehicle.update_for(22.0, 100.1, true), "the clock starts");
        assert!(!vehicle.update_for(23.0, 100.1, true), "held exactly 1 s: not more than 1 s");
        assert!(vehicle.update_for(23.01, 100.1, true));
        assert_eq!(vehicle.count(), 1);
        for step in 0..50 {
            assert!(
                !vehicle.update_for(24.0 + step as f64, 500.0, true),
                "no snap storm while still divergent"
            );
        }
        assert_eq!(vehicle.count(), 1);
        // Recovery under the vehicle threshold re-arms it (and the limit
        // still bounds the run).
        assert!(!vehicle.update_for(100.0, 50.0, true));
        assert!(!vehicle.update_for(101.0, 400.0, true));
        assert!(vehicle.update_for(102.01, 400.0, true));
        assert_eq!(vehicle.count(), 2);

        // On foot the 15 m threshold stays as it was (repeating re-syncs,
        // held 1 s, bounded by the limit).
        let mut foot = Resync::new(RESYNC_LIMIT);
        assert!(!foot.update_for(0.0, 39.0, false));
        assert!(!foot.update_for(1.0, 39.0, false));
        assert!(foot.update_for(1.01, 39.0, false));
        assert_eq!(foot.count(), 1);
        assert!(foot.update_for(2.02, 39.0, false), "on foot keeps the repeating re-sync");
        assert_eq!(foot.count(), 2);
        assert!(!foot.update(0.0, RESYNC_ERROR_M), "at the foot threshold: no snap");
    }

    #[test]
    fn the_wait_and_vehicle_resync_constants_are_the_brief_values() {
        assert_eq!(WAIT_JUMP_M, 50.0);
        assert_eq!(WAIT_MATCH_RADIUS_M, 30.0);
        assert_eq!(WAIT_WINDOW_S, 30.0);
        assert_eq!(WAIT_TIMEOUT_S, 10.0);
        assert_eq!(VEHICLE_RESYNC_ERROR_M, 100.0);
    }
}
