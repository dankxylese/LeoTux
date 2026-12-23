//! Read-only route recorder (`LARP_SCRIPT_ROUTE_RECORD=<csv path>`): the
//! probe's `script_call` detour writes one CSV sample per world frame of the
//! player, their vehicle and the rendered camera, through verified native
//! getters only.
//!
//! Off by default: with the variable unset or empty nothing is opened and
//! (unless `LARP_SCRIPT_PROBE` is on) nothing is installed. On, it reuses the
//! probe's `find_handlers` scan and expected-RVA check against
//! `SCRIPT_HOOK_NATIVES` for its seven getters (the probe's three plus
//! `GET_ENTITY_HEADING`, `GET_ENTITY_VELOCITY`, `GET_FINAL_RENDERED_CAM_COORD`
//! and `GET_FINAL_RENDERED_CAM_ROT`). An unwritable path or a handler
//! mismatch warns once and installs nothing.
//!
//! CSV columns (`larp_game::script_route::CSV_HEADER`):
//! `frame,seconds,script_id,ped,ped_x,ped_y,ped_z,ped_heading,in_vehicle,`
//! `vehicle,vehicle_x,vehicle_y,vehicle_z,vehicle_heading,vehicle_vx,`
//! `vehicle_vy,vehicle_vz,vehicle_speed,cam_x,cam_y,cam_z,cam_yaw_deg,`
//! `cam_pitch_deg,pad_buttons,pad_lt,pad_rt`
//! - `frame`: the title's world frame (`FRAME_NUMBER`); one row per frame.
//! - `seconds`: wall-clock seconds since the process start (the install,
//!   before the title runs).
//! - `script_id`: the tick gate's script id.
//! - `ped`, `vehicle`: the raw two-cell handles as `0x<lo>:0x<hi>` (`0x0:0x0`
//!   when null).
//! - coordinates (world metres), headings (radians, 0..2pi: the raw
//!   `GET_ENTITY_HEADING` result), velocity (m/s),
//!   `vehicle_speed`: the velocity magnitude in m/s; `in_vehicle`: 1 when the
//!   vehicle handle is non-zero.
//! - `cam_*`: the rendered camera's position and yaw/pitch in degrees from
//!   `GET_FINAL_RENDERED_CAM_ROT` rotation order 2 (`[pitch, roll, heading]`
//!   radians: yaw is heading).
//! - `pad_buttons`, `pad_lt`, `pad_rt`: the host pad of slot 0 as polled at
//!   the sample (`larp_hle::modules::gameinput::host_pad`: the host source's
//!   state, before the input script and route playback overlays): the title's
//!   button bits (u32), the left and right triggers (0..1); zero when the host
//!   has no pad in slot 0.
//! A null ped writes a row of zeros for the entity and camera columns (no
//! entity or camera native is called); a null vehicle writes zero vehicle
//! fields. Every row has all 26 columns; the first 23 are the pre-L4e
//! recording's columns unchanged (`LEGACY_CSV_HEADER`), so an existing
//! evidence CSV still parses.

use std::ffi::OsStr;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use larp_game::script_route::{
    CSV_HEADER, Camera, ROUTE_NATIVES, SAMPLES_PER_LOG, Sample, Vehicle, camera_coords_of,
    camera_rot_of, camera_yaw_pitch_deg, check_output_path, coords_of, handle, header_needed,
    heading_of, rate_hz, speed, velocity_of,
};

/// The environment variable that asks for a recording and names its file.
const SWITCH: &str = "LARP_SCRIPT_ROUTE_RECORD";
/// Flush the CSV at most once per this many samples.
const FLUSH_EVERY: u64 = 60;

/// The path in `LARP_SCRIPT_ROUTE_RECORD` from a value already read: unset,
/// empty or all whitespace is off (`None`); otherwise the path, with one
/// pair of surrounding double quotes and surrounding whitespace stripped as
/// the runtime switches do. A path that is not absolute or lies inside a
/// source tree (`larp_core::ensure_outside_repo`, the rule `LARP_LOG_FILE`
/// follows) is refused with one warning and records nothing.
pub fn route_path_from(value: Option<&OsStr>) -> Option<PathBuf> {
    let raw = value?;
    let Some(text) = raw.to_str() else {
        tracing::warn!("{SWITCH}: the value is not Unicode text; recording nothing");
        return None;
    };
    let text = larp_core::switch::unquoted(text);
    if text.is_empty() {
        return None;
    }
    let path = PathBuf::from(text);
    match check_output_path(&path) {
        Ok(()) => Some(path),
        Err(refusal) => {
            tracing::warn!("{SWITCH}: {}: {refusal}; recording nothing", path.display());
            None
        }
    }
}

/// The path the recorder is asked to write, if any.
pub fn asked() -> Option<PathBuf> {
    route_path_from(std::env::var_os(SWITCH).as_deref())
}

/// The route recorder's seven resolved handler addresses, in `ROUTE_NATIVES`
/// order: `PLAYER_PED_ID`, `GET_ENTITY_COORDS`, `GET_VEHICLE_PED_IS_USING`,
/// `GET_ENTITY_HEADING`, `GET_ENTITY_VELOCITY`,
/// `GET_FINAL_RENDERED_CAM_COORD`, `GET_FINAL_RENDERED_CAM_ROT`.
#[derive(Clone, Copy, Debug)]
pub struct Handlers(pub [usize; 7]);

struct Recorder {
    path: PathBuf,
    file: File,
    samples: u64,
    failed: bool,
}

struct Route {
    handlers: Handlers,
    recorder: Mutex<Recorder>,
}

static ROUTE: OnceLock<Route> = OnceLock::new();
/// The wall-clock start of the recording: the install, just before the title
/// runs.
static START: OnceLock<Instant> = OnceLock::new();
static WARNED: AtomicBool = AtomicBool::new(false);

fn warn_once(message: &str) {
    if !WARNED.swap(true, Ordering::Relaxed) {
        tracing::warn!("{message}");
    }
}

/// Opens `path` for append, writing the CSV header first when the file is
/// empty. `None` after one warning when the path cannot be opened or
/// written; a path that is not absolute or lies inside a source tree is
/// refused before any file is created (the policy `route_path_from` already
/// applies).
pub fn open(path: &Path) -> Option<File> {
    if let Err(refusal) = check_output_path(path) {
        warn_once(&format!("script route: {}: {refusal}; recording nothing", path.display()));
        return None;
    }
    let mut file = match std::fs::OpenOptions::new().create(true).append(true).open(path) {
        Ok(file) => file,
        Err(error) => {
            warn_once(&format!(
                "script route: cannot open {} for append: {error}; recording nothing",
                path.display()
            ));
            return None;
        }
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    if header_needed(len)
        && let Err(error) = writeln!(file, "{CSV_HEADER}").and_then(|_| file.flush())
    {
        warn_once(&format!(
            "script route: cannot write the header to {}: {error}; recording nothing",
            path.display()
        ));
        return None;
    }
    Some(file)
}

/// Records `file` as the open recording for `handlers`, and logs the start.
pub fn start(path: &Path, file: File, handlers: Handlers) -> bool {
    let _ = START.get_or_init(Instant::now);
    let route = Route {
        handlers,
        recorder: Mutex::new(Recorder { path: path.to_path_buf(), file, samples: 0, failed: false }),
    };
    if ROUTE.set(route).is_err() {
        warn_once("script route: already recording; the new path is not used");
        return false;
    }
    tracing::info!(
        path = %path.display(),
        natives = ROUTE_NATIVES.len(),
        "script route: script_call hooked; one CSV sample per world frame"
    );
    true
}

/// Whether a recording is open.
pub fn recording() -> bool {
    ROUTE.get().is_some()
}

/// Records one world frame's sample. Called from the probe's tick on the
/// script thread, once per frame, with the ped handle and the `world` (ped
/// coordinates and vehicle handle) the probe already read.
///
/// # Safety
/// Called on the title's script thread with `handlers` verified against the
/// loaded image; the getters read live title state and write nothing.
pub unsafe fn sample(
    frame: u32,
    script_id: u32,
    ped: [u64; 2],
    world: Option<([f32; 3], [u64; 2])>,
) {
    let Some(route) = ROUTE.get() else { return };
    let seconds = START.get().map_or(0.0, |start| start.elapsed().as_secs_f64());
    // The host pad of slot 0 as the poll thread last published it (the host
    // source's own state): the recording's button presses, replayed later.
    let (pad_buttons, pad_lt, pad_rt) = match larp_hle::modules::gameinput::host_pad() {
        Some(pad) => (pad.buttons, pad.left_trigger, pad.right_trigger),
        None => (0, 0.0, 0.0),
    };
    let sample = if let Some((ped_coords, vehicle_handle)) = world {
        let h = &route.handlers;
        // SAFETY: the getter handlers were verified against the loaded image
        // at install and are called on the title's script thread; getters only.
        let (ped_heading, vehicle, camera) = unsafe {
            let ped_heading = heading_of(h.0[3], ped);
            let vehicle = if vehicle_handle != [0, 0] {
                Some(Vehicle {
                    handle: vehicle_handle,
                    coords: coords_of(h.0[1], vehicle_handle, true),
                    heading: heading_of(h.0[3], vehicle_handle),
                    velocity: velocity_of(h.0[4], vehicle_handle),
                })
            } else {
                None
            };
            let rot = camera_rot_of(h.0[6]);
            let (yaw_deg, pitch_deg) = camera_yaw_pitch_deg(rot);
            let camera = Camera { coords: camera_coords_of(h.0[5]), yaw_deg, pitch_deg };
            (ped_heading, vehicle, camera)
        };
        Sample {
            frame,
            seconds,
            script_id,
            ped,
            ped_coords,
            ped_heading,
            vehicle,
            camera: Some(camera),
            pad_buttons,
            pad_lt,
            pad_rt,
        }
    } else {
        Sample {
            frame,
            seconds,
            script_id,
            ped,
            ped_coords: [0.0; 3],
            ped_heading: 0.0,
            vehicle: None,
            camera: None,
            pad_buttons,
            pad_lt,
            pad_rt,
        }
    };
    let row = sample.row();
    let mut recorder = route.recorder.lock().unwrap_or_else(|e| e.into_inner());
    if recorder.failed {
        return;
    }
    if let Err(error) = writeln!(recorder.file, "{row}") {
        recorder.failed = true;
        warn_once(&format!(
            "script route: writing to {} failed: {error}; recording stopped",
            recorder.path.display()
        ));
        return;
    }
    let count = recorder.samples + 1;
    recorder.samples = count;
    if count % FLUSH_EVERY == 0 {
        let _ = recorder.file.flush();
    }
    if count == 1 {
        tracing::info!(
            samples = count,
            hz = format_args!("{:.1}", rate_hz(count, seconds)),
            last = %summary(&sample),
            "script route: first sample"
        );
    } else if count % SAMPLES_PER_LOG == 0 {
        tracing::info!(
            samples = count,
            hz = format_args!("{:.1}", rate_hz(count, seconds)),
            last = %summary(&sample),
            "script route: samples"
        );
    }
}

/// One last-sample summary for the periodic log line.
fn summary(sample: &Sample) -> String {
    let ped = format!(
        "({:.2}, {:.2}, {:.2})",
        sample.ped_coords[0], sample.ped_coords[1], sample.ped_coords[2]
    );
    let vehicle = match sample.vehicle {
        Some(v) => format!(
            "{} ({:.2}, {:.2}, {:.2}) heading={:.1} speed={:.2}",
            handle(v.handle),
            v.coords[0],
            v.coords[1],
            v.coords[2],
            v.heading,
            speed(v.velocity),
        ),
        None => "none".to_owned(),
    };
    let camera = match sample.camera {
        Some(c) => format!(
            "({:.2}, {:.2}, {:.2}) yaw={:.1} pitch={:.1}",
            c.coords[0], c.coords[1], c.coords[2], c.yaw_deg, c.pitch_deg,
        ),
        None => "none".to_owned(),
    };
    format!(
        "frame={} ped={} coords={} heading={:.1} vehicle={} camera={}",
        sample.frame,
        handle(sample.ped),
        ped,
        sample.ped_heading,
        vehicle,
        camera,
    )
}

/// Flushes the CSV and logs the counts at exit, if a recording is open.
pub fn report() {
    let Some(route) = ROUTE.get() else { return };
    let mut recorder = route.recorder.lock().unwrap_or_else(|e| e.into_inner());
    let _ = recorder.file.flush();
    if recorder.samples == 0 {
        return;
    }
    let seconds = START.get().map_or(0.0, |start| start.elapsed().as_secs_f64());
    tracing::info!(
        samples = recorder.samples,
        hz = format_args!("{:.1}", rate_hz(recorder.samples, seconds)),
        path = %recorder.path.display(),
        "script route: recording flushed at exit"
    );
}

#[cfg(test)]
mod tests {
    use super::route_path_from;
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

    #[test]
    fn the_route_recorder_path_is_unset_by_default() {
        assert_eq!(route_path_from(None), None);
        assert_eq!(route_path_from(Some(OsStr::new(""))), None);
        assert_eq!(route_path_from(Some(OsStr::new("   "))), None);
        assert_eq!(route_path_from(Some(OsStr::new("\"\""))), None);
    }

    #[test]
    fn the_route_recorder_path_is_the_value_given() {
        assert_eq!(
            route_path_from(Some(OsStr::new("C:\\runs\\route.csv"))),
            Some(PathBuf::from("C:\\runs\\route.csv"))
        );
        assert_eq!(
            route_path_from(Some(OsStr::new(" \"C:\\runs\\route.csv\" "))),
            Some(PathBuf::from("C:\\runs\\route.csv"))
        );
    }

    #[test]
    fn the_route_recorder_refuses_a_relative_or_in_repo_path() {
        assert_eq!(route_path_from(Some(OsStr::new("route.csv"))), None);
        assert_eq!(route_path_from(Some(OsStr::new("..\\route.csv"))), None);
        let inside = Path::new(env!("CARGO_MANIFEST_DIR")).join("route.csv");
        assert_eq!(route_path_from(Some(inside.as_os_str())), None);
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("route.csv");
        assert_eq!(route_path_from(Some(root.as_os_str())), None);
    }
}
