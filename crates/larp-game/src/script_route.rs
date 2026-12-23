//! The read-only route recorder's pure pieces (s36 L4a): the CSV sample
//! layout, the native result decoding and the recorder's native set.
//!
//! Nothing here touches title memory or the file system: `apps/larp`'s
//! `script_route` module reads the mapped image, ticks on the probe's
//! `script_call` detour, calls the natives through [`call`] and writes the
//! CSV these functions format.
//!
//! CSV columns ([`CSV_HEADER`]): `frame` (the title's world frame),
//! `seconds` (wall-clock seconds since process start), `script_id` (the tick
//! gate's script id), `ped` and `vehicle` (raw two-cell handles,
//! `0x<lo>:0x<hi>`, `0x0:0x0` when null), `ped_x`, `ped_y`, `ped_z`,
//! `ped_heading` (radians, 0..2pi: the raw `GET_ENTITY_HEADING` result),
//! `in_vehicle` (1 when the vehicle handle is non-zero), `vehicle_x`,
//! `vehicle_y`, `vehicle_z`, `vehicle_heading` (radians, 0..2pi, the raw
//! `GET_ENTITY_HEADING` result), `vehicle_vx`, `vehicle_vy`, `vehicle_vz`
//! (m/s), `vehicle_speed` (m/s, the velocity magnitude), `cam_x`, `cam_y`,
//! `cam_z`, `cam_yaw_deg` and `cam_pitch_deg` (degrees), then the recorded
//! host pad of slot 0 as it was polled at the sample: `pad_buttons` (the
//! title's pad bits, u32), `pad_lt` and `pad_rt` (triggers 0..1). A null
//! entity, camera or pad writes zeros; every row has all 26 columns. The
//! first 23 columns are [`LEGACY_CSV_HEADER`], unchanged, so a recording made
//! before the pad columns still parses (its rows have 23 columns and no
//! recorded buttons). The column names keep `ped_heading`/`vehicle_heading`
//! (no `_deg` suffix) because they are radians, while the camera columns are
//! degrees.

use std::path::Path;

use crate::hooks::{
    NATIVE_GET_ENTITY_COORDS, NATIVE_GET_ENTITY_HEADING, NATIVE_GET_ENTITY_VELOCITY,
    NATIVE_GET_FINAL_RENDERED_CAM_COORD, NATIVE_GET_FINAL_RENDERED_CAM_ROT,
    NATIVE_GET_VEHICLE_PED_IS_USING, NATIVE_PLAYER_PED_ID,
};
use crate::script_probe::{Cells, call};
pub use crate::script_probe::{Gate, Skip, decide, unpack};

/// The CSV header line, without the newline: the exact columns of every
/// sample row.
pub const CSV_HEADER: &str = "frame,seconds,script_id,ped,ped_x,ped_y,ped_z,ped_heading,in_vehicle,vehicle,vehicle_x,vehicle_y,vehicle_z,vehicle_heading,vehicle_vx,vehicle_vy,vehicle_vz,vehicle_speed,cam_x,cam_y,cam_z,cam_yaw_deg,cam_pitch_deg,pad_buttons,pad_lt,pad_rt";

/// The 23-column header every recording before the pad columns carries; the
/// playback still accepts it, with no recorded buttons.
pub const LEGACY_CSV_HEADER: &str = "frame,seconds,script_id,ped,ped_x,ped_y,ped_z,ped_heading,in_vehicle,vehicle,vehicle_x,vehicle_y,vehicle_z,vehicle_heading,vehicle_vx,vehicle_vy,vehicle_vz,vehicle_speed,cam_x,cam_y,cam_z,cam_yaw_deg,cam_pitch_deg";

/// A count line every this many samples.
pub const SAMPLES_PER_LOG: u64 = 600;

/// The seven native ids the route recorder calls, in the order the install
/// verifies them: the probe's three, then the entity heading and velocity
/// and the rendered camera's position and rotation (the reference's route
/// view reads).
pub const ROUTE_NATIVES: [u64; 7] = [
    NATIVE_PLAYER_PED_ID,
    NATIVE_GET_ENTITY_COORDS,
    NATIVE_GET_VEHICLE_PED_IS_USING,
    NATIVE_GET_ENTITY_HEADING,
    NATIVE_GET_ENTITY_VELOCITY,
    NATIVE_GET_FINAL_RENDERED_CAM_COORD,
    NATIVE_GET_FINAL_RENDERED_CAM_ROT,
];

/// A vehicle sample: the raw two-cell handle, world coordinates and heading
/// (degrees), velocity (m/s).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vehicle {
    pub handle: [u64; 2],
    pub coords: [f32; 3],
    pub heading: f32,
    pub velocity: [f32; 3],
}

/// A camera sample: the rendered camera's position and yaw/pitch in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub coords: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
}

/// One per-frame route sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub frame: u32,
    pub seconds: f64,
    pub script_id: u32,
    pub ped: [u64; 2],
    pub ped_coords: [f32; 3],
    pub ped_heading: f32,
    pub vehicle: Option<Vehicle>,
    pub camera: Option<Camera>,
    /// The host pad of slot 0 as polled at the sample: the title's pad bits.
    pub pad_buttons: u32,
    /// Left trigger, 0..1.
    pub pad_lt: f32,
    /// Right trigger, 0..1.
    pub pad_rt: f32,
}

impl Sample {
    /// The sample as one CSV line, without the newline: all 26 columns in
    /// [`CSV_HEADER`] order. Null vehicle, camera and pad fields are zero.
    pub fn row(&self) -> String {
        let (vehicle, vehicle_coords, vehicle_heading, [vx, vy, vz]) = match self.vehicle {
            Some(v) => (v.handle, v.coords, v.heading, v.velocity),
            None => ([0; 2], [0.0; 3], 0.0, [0.0; 3]),
        };
        let (cam, cam_yaw, cam_pitch) = match self.camera {
            Some(c) => (c.coords, c.yaw_deg, c.pitch_deg),
            None => ([0.0; 3], 0.0, 0.0),
        };
        format!(
            "{},{:.3},{},{},{:.4},{:.4},{:.4},{:.4},{},{},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{:.4},{},{:.4},{:.4}",
            self.frame,
            self.seconds,
            self.script_id,
            handle(self.ped),
            self.ped_coords[0],
            self.ped_coords[1],
            self.ped_coords[2],
            self.ped_heading,
            u8::from(self.vehicle.is_some()),
            handle(vehicle),
            vehicle_coords[0],
            vehicle_coords[1],
            vehicle_coords[2],
            vehicle_heading,
            vx,
            vy,
            vz,
            speed([vx, vy, vz]),
            cam[0],
            cam[1],
            cam[2],
            cam_yaw,
            cam_pitch,
            self.pad_buttons,
            self.pad_lt,
            self.pad_rt,
        )
    }
}

/// A raw two-cell entity handle as the probe logs it: `0x<lo>:0x<hi>`.
pub fn handle(entity: [u64; 2]) -> String {
    format!("0x{:x}:0x{:x}", entity[0], entity[1])
}

/// The speed of a velocity in m/s: its magnitude.
pub fn speed(velocity: [f32; 3]) -> f32 {
    velocity.iter().map(|v| v * v).sum::<f32>().sqrt()
}

/// `GET_ENTITY_HEADING(entity)`'s one result cell: degrees in f32 bits.
pub fn heading(cells: Cells) -> f32 {
    f32::from_bits(cells.0[0] as u32)
}

/// A two-cell vector result (`GET_ENTITY_COORDS`, the camera position and
/// rotation, entity velocity): `[x, y, z]`.
pub fn coords(cells: Cells) -> [f32; 3] {
    unpack([cells.0[0], cells.0[1]])
}

/// `GET_ENTITY_VELOCITY`'s two result cells: `[vx, vy, vz]` in m/s.
pub fn velocity(cells: Cells) -> [f32; 3] {
    unpack([cells.0[0], cells.0[1]])
}

/// The rendered camera's rotation in rotation order 2 (`[pitch, roll,
/// heading]`, radians) as `(yaw_deg, pitch_deg)`: yaw is the heading.
pub fn camera_yaw_pitch_deg(rotation: [f32; 3]) -> (f32, f32) {
    (rotation[2].to_degrees(), rotation[0].to_degrees())
}

/// `PLAYER_PED_ID()`: no arguments, two result cells.
///
/// # Safety
/// `handler` is a native handler verified by `find_handlers`.
pub unsafe fn player_ped_of(handler: usize) -> [u64; 2] {
    // SAFETY: the caller's contract.
    let cells = unsafe { call(handler, &[], 2) };
    [cells.0[0], cells.0[1]]
}

/// `GET_ENTITY_COORDS(entity, alive)`: the entity's two cells and the flag,
/// two result cells.
///
/// # Safety
/// `handler` is a native handler verified by `find_handlers`.
pub unsafe fn coords_of(handler: usize, entity: [u64; 2], alive: bool) -> [f32; 3] {
    // SAFETY: the caller's contract.
    let cells = unsafe { call(handler, &[entity[0], entity[1], u64::from(alive)], 2) };
    coords(cells)
}

/// `GET_VEHICLE_PED_IS_USING(ped, 0)`: the ped's two cells and seat 0, two
/// result cells.
///
/// # Safety
/// `handler` is a native handler verified by `find_handlers`.
pub unsafe fn vehicle_of(handler: usize, ped: [u64; 2]) -> [u64; 2] {
    // SAFETY: the caller's contract.
    let cells = unsafe { call(handler, &[ped[0], ped[1], 0], 2) };
    [cells.0[0], cells.0[1]]
}

/// `GET_ENTITY_HEADING(entity)`: the entity's two cells, one result cell.
///
/// # Safety
/// `handler` is a native handler verified by `find_handlers`.
pub unsafe fn heading_of(handler: usize, entity: [u64; 2]) -> f32 {
    // SAFETY: the caller's contract.
    let cells = unsafe { call(handler, &[entity[0], entity[1]], 1) };
    heading(cells)
}

/// `GET_ENTITY_VELOCITY(entity, u32::MAX)`: the entity's two cells and the
/// velocity type, two result cells.
///
/// # Safety
/// `handler` is a native handler verified by `find_handlers`.
pub unsafe fn velocity_of(handler: usize, entity: [u64; 2]) -> [f32; 3] {
    // SAFETY: the caller's contract.
    let cells = unsafe { call(handler, &[entity[0], entity[1], u32::MAX as u64], 2) };
    velocity(cells)
}

/// `GET_FINAL_RENDERED_CAM_COORD()`: no arguments, two result cells.
///
/// # Safety
/// `handler` is a native handler verified by `find_handlers`.
pub unsafe fn camera_coords_of(handler: usize) -> [f32; 3] {
    // SAFETY: the caller's contract.
    let cells = unsafe { call(handler, &[], 2) };
    coords(cells)
}

/// `GET_FINAL_RENDERED_CAM_ROT(2)`: rotation order 2, two result cells
/// (`[pitch, roll, heading]`, radians).
///
/// # Safety
/// `handler` is a native handler verified by `find_handlers`.
pub unsafe fn camera_rot_of(handler: usize) -> [f32; 3] {
    // SAFETY: the caller's contract.
    let cells = unsafe { call(handler, &[2], 2) };
    coords(cells)
}

/// The sample rate of a recording: `samples` over `seconds` (0 when no
/// positive time has passed).
pub fn rate_hz(samples: u64, seconds: f64) -> f64 {
    if seconds > 0.0 { samples as f64 / seconds } else { 0.0 }
}

/// Whether a CSV file of `existing_len` bytes needs the header line first:
/// an append into an empty file writes it, an existing recording keeps its
/// one header.
pub fn header_needed(existing_len: u64) -> bool {
    existing_len == 0
}

/// Why a route CSV output path is refused: the recorder must never write
/// game-derived data into a source tree, and a relative path would resolve
/// against wherever the process was started.
#[derive(Debug)]
pub enum PathRefusal {
    /// The path is not absolute.
    Relative,
    /// `larp_core::ensure_outside_repo` refused the path.
    InsideRepo(larp_core::PolicyError),
}

impl std::fmt::Display for PathRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Relative => write!(f, "the path is not absolute"),
            Self::InsideRepo(error) => write!(f, "{error}"),
        }
    }
}

/// Checks a route CSV output path before anything opens it: it must be
/// absolute and outside every source tree, the same
/// `larp_core::ensure_outside_repo` rule `LARP_LOG_FILE` follows (rule #1:
/// game-derived data never lands in the repo). `Ok(())` means the path may
/// be created or appended; `Err` gives the reason to warn with.
pub fn check_output_path(path: &Path) -> Result<(), PathRefusal> {
    if !path.is_absolute() {
        return Err(PathRefusal::Relative);
    }
    larp_core::ensure_outside_repo(path).map_err(PathRefusal::InsideRepo)
}

/// Checks a route CSV input path (the playback's `LARP_SCRIPT_ROUTE_PLAY`):
/// the same policy as [`check_output_path`] — absolute, outside every source
/// tree, so a route stays in the run directories and not in the repo.
pub fn check_input_path(path: &Path) -> Result<(), PathRefusal> {
    check_output_path(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::{
        NATIVE_GET_ENTITY_COORDS, NATIVE_GET_ENTITY_HEADING, NATIVE_GET_ENTITY_VELOCITY,
        NATIVE_GET_FINAL_RENDERED_CAM_COORD, NATIVE_GET_FINAL_RENDERED_CAM_ROT,
        NATIVE_GET_VEHICLE_PED_IS_USING, NATIVE_PLAYER_PED_ID, hooks,
    };
    use crate::script_probe::{Cells, Context, f};

    fn build() -> &'static str {
        crate::KNOWN_BUILDS[0].blake3
    }

    fn hook() -> crate::hooks::ScriptHook {
        hooks(build()).and_then(|h| h.script_hook).expect("the build's script hook entry")
    }

    #[test]
    fn the_route_natives_are_the_seven_verified_handlers() {
        assert_eq!(
            ROUTE_NATIVES,
            [
                NATIVE_PLAYER_PED_ID,
                NATIVE_GET_ENTITY_COORDS,
                NATIVE_GET_VEHICLE_PED_IS_USING,
                NATIVE_GET_ENTITY_HEADING,
                NATIVE_GET_ENTITY_VELOCITY,
                NATIVE_GET_FINAL_RENDERED_CAM_COORD,
                NATIVE_GET_FINAL_RENDERED_CAM_ROT,
            ]
        );
        let s = hook();
        let at = |id: u64| s.natives.iter().find(|n| n.id == id).map(|n| n.rva);
        assert_eq!(at(NATIVE_PLAYER_PED_ID), Some(0x450_4480));
        assert_eq!(at(NATIVE_GET_ENTITY_COORDS), Some(0x3C0_9D00));
        assert_eq!(at(NATIVE_GET_VEHICLE_PED_IS_USING), Some(0x4BF_5050));
        assert_eq!(at(NATIVE_GET_ENTITY_HEADING), Some(0x3C0_9ED0));
        assert_eq!(at(NATIVE_GET_ENTITY_VELOCITY), Some(0x3C0_AAB0));
        assert_eq!(at(NATIVE_GET_FINAL_RENDERED_CAM_COORD), Some(0x3CD_2F10));
        assert_eq!(at(NATIVE_GET_FINAL_RENDERED_CAM_ROT), Some(0x3CD_3090));
    }

    #[test]
    fn the_csv_header_lists_the_route_columns() {
        assert_eq!(
            CSV_HEADER,
            "frame,seconds,script_id,ped,ped_x,ped_y,ped_z,ped_heading,in_vehicle,vehicle,\
             vehicle_x,vehicle_y,vehicle_z,vehicle_heading,vehicle_vx,vehicle_vy,vehicle_vz,\
             vehicle_speed,cam_x,cam_y,cam_z,cam_yaw_deg,cam_pitch_deg,pad_buttons,pad_lt,pad_rt"
        );
        let columns: Vec<&str> = CSV_HEADER.split(',').collect();
        assert_eq!(columns.len(), 26);
        let unique: std::collections::HashSet<&str> = columns.iter().copied().collect();
        assert_eq!(unique.len(), 26, "every column name is unique");
        // The first 23 columns are the legacy header's, unchanged: the
        // evidence recorded before the pad columns still parses.
        assert_eq!(
            CSV_HEADER,
            format!("{LEGACY_CSV_HEADER},pad_buttons,pad_lt,pad_rt")
        );
        assert_eq!(LEGACY_CSV_HEADER.split(',').count(), 23);
        assert_eq!(
            LEGACY_CSV_HEADER,
            "frame,seconds,script_id,ped,ped_x,ped_y,ped_z,ped_heading,in_vehicle,vehicle,\
             vehicle_x,vehicle_y,vehicle_z,vehicle_heading,vehicle_vx,vehicle_vy,vehicle_vz,\
             vehicle_speed,cam_x,cam_y,cam_z,cam_yaw_deg,cam_pitch_deg"
        );
    }

    #[test]
    fn the_csv_row_formats_one_sample() {
        let sample = Sample {
            frame: 1234,
            seconds: 12.3456,
            script_id: 7,
            ped: [0x1, 0x0],
            ped_coords: [1.5, -2.25, 3.0],
            ped_heading: 90.0,
            vehicle: Some(Vehicle {
                handle: [0x2, 0x0],
                coords: [10.0, 20.0, 30.0],
                heading: 45.5,
                velocity: [3.0, 4.0, 0.0],
            }),
            camera: Some(Camera { coords: [-1.0, 2.0, 3.0], yaw_deg: 180.0, pitch_deg: -12.5 }),
            pad_buttons: 0x10,
            pad_lt: 0.25,
            pad_rt: 1.0,
        };
        let row = sample.row();
        assert_eq!(
            row,
            "1234,12.346,7,0x1:0x0,1.5000,-2.2500,3.0000,90.0000,1,0x2:0x0,10.0000,20.0000,\
             30.0000,45.5000,3.0000,4.0000,0.0000,5.0000,-1.0000,2.0000,3.0000,180.0000,-12.5000,\
             16,0.2500,1.0000"
        );
        assert_eq!(row.split(',').count(), 26, "one row has every column");
    }

    #[test]
    fn a_sample_without_a_vehicle_or_camera_writes_zeros() {
        let sample = Sample {
            frame: 10,
            seconds: 0.0,
            script_id: 0,
            ped: [0, 0],
            ped_coords: [0.0; 3],
            ped_heading: 0.0,
            vehicle: None,
            camera: None,
            pad_buttons: 0,
            pad_lt: 0.0,
            pad_rt: 0.0,
        };
        let row = sample.row();
        assert_eq!(
            row,
            "10,0.000,0,0x0:0x0,0.0000,0.0000,0.0000,0.0000,0,0x0:0x0,0.0000,0.0000,0.0000,\
             0.0000,0.0000,0.0000,0.0000,0.0000,0.0000,0.0000,0.0000,0.0000,0.0000,0,0.0000,0.0000"
        );
        assert_eq!(row.split(',').count(), 26);
    }

    #[test]
    fn the_handle_formats_both_raw_cells() {
        assert_eq!(handle([0, 0]), "0x0:0x0");
        assert_eq!(handle([0x1a, 0x2b]), "0x1a:0x2b");
    }

    #[test]
    fn the_speed_is_the_velocity_magnitude() {
        assert_eq!(speed([3.0, 4.0, 0.0]), 5.0);
        assert_eq!(speed([0.0, 0.0, 2.0]), 2.0);
        assert_eq!(speed([0.0, 0.0, 0.0]), 0.0);
    }

    #[test]
    fn the_native_results_decode_as_the_reference_reads_them() {
        let mut heading_cells = Cells::zeros();
        heading_cells.0[0] = f(123.5);
        assert_eq!(heading(heading_cells), 123.5);

        let mut coords_cells = Cells::zeros();
        coords_cells.0[0] = f(1.5) | f(-2.5) << 32;
        coords_cells.0[1] = f(3.25);
        assert_eq!(coords(coords_cells), [1.5, -2.5, 3.25]);

        let mut velocity_cells = Cells::zeros();
        velocity_cells.0[0] = f(3.0) | f(-4.0) << 32;
        velocity_cells.0[1] = f(0.5);
        assert_eq!(velocity(velocity_cells), [3.0, -4.0, 0.5]);

        // Rotation order 2 is [pitch, roll, heading] in radians.
        let (yaw, pitch) = camera_yaw_pitch_deg([
            (-30.0f32).to_radians(),
            0.0,
            90.0f32.to_radians(),
        ]);
        assert!((yaw - 90.0).abs() < 1e-4, "yaw {yaw}");
        assert!((pitch + 30.0).abs() < 1e-4, "pitch {pitch}");
    }

    extern "win64" fn fake_player_ped(context: *mut Context) {
        // SAFETY: the caller passes a live Context over 16-cell storage.
        unsafe {
            let c = &mut *context;
            assert_eq!(c.argc, 0);
            assert_eq!(c.retc, 2);
            let ret = std::slice::from_raw_parts_mut(c.ret, 2);
            ret[0] = 0x55;
            ret[1] = 0x66;
        }
    }

    extern "win64" fn fake_coords(context: *mut Context) {
        // SAFETY: the caller passes a live Context over 16-cell storage.
        unsafe {
            let c = &mut *context;
            assert_eq!(c.argc, 3);
            assert_eq!(c.retc, 2);
            let args = std::slice::from_raw_parts(c.args, 3);
            assert_eq!(args, [0x11, 0x22, 1]);
            let ret = std::slice::from_raw_parts_mut(c.ret, 2);
            ret[0] = f(1.5) | f(-2.5) << 32;
            ret[1] = f(3.5);
        }
    }

    extern "win64" fn fake_vehicle(context: *mut Context) {
        // SAFETY: the caller passes a live Context over 16-cell storage.
        unsafe {
            let c = &mut *context;
            assert_eq!(c.argc, 3);
            assert_eq!(c.retc, 2);
            let args = std::slice::from_raw_parts(c.args, 3);
            assert_eq!(args, [0x11, 0x22, 0]);
            let ret = std::slice::from_raw_parts_mut(c.ret, 2);
            ret[0] = 0x33;
            ret[1] = 0x44;
        }
    }

    extern "win64" fn fake_heading(context: *mut Context) {
        // SAFETY: the caller passes a live Context over 16-cell storage.
        unsafe {
            let c = &mut *context;
            assert_eq!(c.argc, 2);
            assert_eq!(c.retc, 1);
            let args = std::slice::from_raw_parts(c.args, 2);
            assert_eq!(args, [0x11, 0x22]);
            let ret = std::slice::from_raw_parts_mut(c.ret, 1);
            ret[0] = f(77.5);
        }
    }

    extern "win64" fn fake_velocity(context: *mut Context) {
        // SAFETY: the caller passes a live Context over 16-cell storage.
        unsafe {
            let c = &mut *context;
            assert_eq!(c.argc, 3);
            assert_eq!(c.retc, 2);
            let args = std::slice::from_raw_parts(c.args, 3);
            assert_eq!(args, [0x33, 0x44, u32::MAX as u64]);
            let ret = std::slice::from_raw_parts_mut(c.ret, 2);
            ret[0] = f(3.0) | f(4.0) << 32;
            ret[1] = f(0.0);
        }
    }

    extern "win64" fn fake_cam_coord(context: *mut Context) {
        // SAFETY: the caller passes a live Context over 16-cell storage.
        unsafe {
            let c = &mut *context;
            assert_eq!(c.argc, 0);
            assert_eq!(c.retc, 2);
            let ret = std::slice::from_raw_parts_mut(c.ret, 2);
            ret[0] = f(-1.0) | f(2.0) << 32;
            ret[1] = f(3.0);
        }
    }

    extern "win64" fn fake_cam_rot(context: *mut Context) {
        // SAFETY: the caller passes a live Context over 16-cell storage.
        unsafe {
            let c = &mut *context;
            assert_eq!(c.argc, 1);
            assert_eq!(c.retc, 2);
            let args = std::slice::from_raw_parts(c.args, 1);
            assert_eq!(args, [2], "rotation order 2: pitch, roll, heading");
            let ret = std::slice::from_raw_parts_mut(c.ret, 2);
            ret[0] = f(0.25) | f(0.0) << 32;
            ret[1] = f(-0.5);
        }
    }

    #[test]
    fn the_route_call_wrappers_feed_the_reference_argument_layouts() {
        let p = fake_player_ped as *const () as usize;
        // SAFETY: the fakes have the native handler's shape and read only the context.
        assert_eq!(unsafe { player_ped_of(p) }, [0x55, 0x66]);

        let c = fake_coords as *const () as usize;
        // SAFETY: as above.
        assert_eq!(unsafe { coords_of(c, [0x11, 0x22], true) }, [1.5, -2.5, 3.5]);

        let v = fake_vehicle as *const () as usize;
        // SAFETY: as above.
        assert_eq!(unsafe { vehicle_of(v, [0x11, 0x22]) }, [0x33, 0x44]);

        let h = fake_heading as *const () as usize;
        // SAFETY: as above.
        assert_eq!(unsafe { heading_of(h, [0x11, 0x22]) }, 77.5);

        let vel = fake_velocity as *const () as usize;
        // SAFETY: as above.
        assert_eq!(unsafe { velocity_of(vel, [0x33, 0x44]) }, [3.0, 4.0, 0.0]);

        let cc = fake_cam_coord as *const () as usize;
        // SAFETY: as above.
        assert_eq!(unsafe { camera_coords_of(cc) }, [-1.0, 2.0, 3.0]);

        let cr = fake_cam_rot as *const () as usize;
        // SAFETY: as above.
        assert_eq!(unsafe { camera_rot_of(cr) }, [0.25, 0.0, -0.5]);
    }

    fn gate(thread: usize, tls_block: bool, vm_ready: bool, instance: usize, thread_calls: u32) -> Gate {
        Gate {
            thread,
            tls_block,
            vm_ready,
            instance,
            thread_calls,
            tls_thread: 0,
            tls_thread_calls: 0,
            script_id: 0x77,
            frame: 100,
            last_frame: u32::MAX,
        }
    }

    #[test]
    fn the_route_gate_is_the_probe_gate() {
        let first = gate(0x1000, true, true, 0x2000, 0);
        assert_eq!(super::decide(&first), Ok(()));
        assert_eq!(crate::script_probe::decide(&first), Ok(()));

        let mut same = first;
        same.last_frame = same.frame;
        assert_eq!(super::decide(&same), Err(Skip::SameFrame));
        assert_eq!(crate::script_probe::decide(&same), Err(Skip::SameFrame));

        let nested = gate(0x1000, true, true, 0x2000, 1);
        assert_eq!(super::decide(&nested), Err(Skip::Nested));

        let null_thread = gate(0, true, true, 0x2000, 0);
        assert_eq!(super::decide(&null_thread), Err(Skip::NullThread));

        let no_tls = gate(0x1000, false, true, 0x2000, 0);
        assert_eq!(super::decide(&no_tls), Err(Skip::NoTlsBlock));

        let not_ready = gate(0x1000, true, false, 0x2000, 0);
        assert_eq!(super::decide(&not_ready), Err(Skip::VmNotReady));

        let no_instance = gate(0x1000, true, true, 0, 0);
        assert_eq!(super::decide(&no_instance), Err(Skip::NoInstance));

        let mut no_script = first;
        no_script.script_id = 0;
        assert_eq!(super::decide(&no_script), Err(Skip::NoScript));

        assert_eq!(unpack([f(1.0) | f(2.0) << 32, f(3.0)]), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn the_rate_is_samples_over_seconds() {
        assert_eq!(SAMPLES_PER_LOG, 600);
        assert_eq!(rate_hz(600, 10.0), 60.0);
        assert_eq!(rate_hz(0, 0.0), 0.0);
        assert_eq!(rate_hz(300, 0.0), 0.0);
    }

    #[test]
    fn a_header_is_written_only_into_an_empty_file() {
        assert!(header_needed(0));
        assert!(!header_needed(1));
        assert!(!header_needed(4096));
    }

    #[test]
    fn a_route_output_path_must_be_absolute_and_outside_a_source_tree() {
        use std::path::Path;

        assert!(
            matches!(check_output_path(Path::new("route.csv")), Err(PathRefusal::Relative)),
            "a relative path is refused"
        );
        assert!(
            matches!(check_output_path(Path::new("../route.csv")), Err(PathRefusal::Relative)),
            "a parent-relative path is refused"
        );
        assert!(PathRefusal::Relative.to_string().contains("absolute"));

        // A tree marked with `.larp-root` under the temp dir: refused on every
        // platform (the compiled workspace root is a POSIX path when the
        // Windows tests run under Wine, where it is not an absolute path).
        let scratch = std::env::temp_dir().join(format!("larp-route-policy-{}", std::process::id()));
        std::fs::create_dir_all(&scratch).expect("scratch directory");
        std::fs::write(scratch.join(larp_core::policy::ROOT_MARKER), b"").expect("root marker");
        let inside = scratch.join("crates").join("route.csv");
        match check_output_path(&inside) {
            Err(PathRefusal::InsideRepo(error)) => {
                let text = error.to_string();
                assert!(text.contains("source tree"), "{text}");
            }
            other => panic!("expected InsideRepo for {inside:?}, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&scratch);

        let outside = std::env::temp_dir().join("s36-l4a-route.csv");
        assert!(
            check_output_path(&outside).is_ok(),
            "{outside:?} is outside the tree and should be accepted"
        );
    }
}
