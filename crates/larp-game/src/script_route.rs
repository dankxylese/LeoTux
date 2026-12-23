//! Tests first (s36 L4a): the read-only route recorder's pure pieces.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::{
        NATIVE_GET_ENTITY_COORDS, NATIVE_GET_ENTITY_HEADING, NATIVE_GET_ENTITY_VELOCITY,
        NATIVE_GET_FINAL_RENDERED_CAM_COORD, NATIVE_GET_FINAL_RENDERED_CAM_ROT,
        NATIVE_GET_VEHICLE_PED_IS_USING, NATIVE_PLAYER_PED_ID, hooks,
    };
    use crate::script_probe::{Cells, Context, f, unpack};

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
             vehicle_speed,cam_x,cam_y,cam_z,cam_yaw_deg,cam_pitch_deg"
        );
        let columns: Vec<&str> = CSV_HEADER.split(',').collect();
        assert_eq!(columns.len(), 23);
        let unique: std::collections::HashSet<&str> = columns.iter().copied().collect();
        assert_eq!(unique.len(), 23, "every column name is unique");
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
        };
        let row = sample.row();
        assert_eq!(
            row,
            "1234,12.346,7,0x1:0x0,1.5000,-2.2500,3.0000,90.0000,1,0x2:0x0,10.0000,20.0000,\
             30.0000,45.5000,3.0000,4.0000,0.0000,5.0000,-1.0000,2.0000,3.0000,180.0000,-12.5000"
        );
        assert_eq!(row.split(',').count(), 23, "one row has every column");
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
        };
        let row = sample.row();
        assert_eq!(
            row,
            "10,0.000,0,0x0:0x0,0.0000,0.0000,0.0000,0.0000,0,0x0:0x0,0.0000,0.0000,0.0000,\
             0.0000,0.0000,0.0000,0.0000,0.0000,0.0000,0.0000,0.0000,0.0000,0.0000"
        );
        assert_eq!(row.split(',').count(), 23);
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
}
