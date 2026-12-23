//! test-first: route playback pure pieces (tests only).
#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> String {
        format!("{CSV_HEADER}\n")
    }

    /// One CSV row from the columns playback reads; the rest are zeros.
    fn row(
        seconds: f64,
        ped: [f32; 3],
        ped_heading: f32,
        in_vehicle: bool,
        vehicle: [f32; 3],
        vehicle_heading: f32,
        velocity: [f32; 3],
    ) -> String {
        let speed = velocity.iter().map(|v| v * v).sum::<f32>().sqrt();
        format!(
            "0,{seconds:.3},7,0x1:0x0,{:.4},{:.4},{:.4},{ped_heading:.4},{},0x2:0x0,{:.4},{:.4},{:.4},{vehicle_heading:.4},{:.4},{:.4},{:.4},{speed:.4},0,0,0,0,0",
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
        text += &row(0.0, [0.0, 0.0, 0.0], 0.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(1.0, [10.0, 0.0, 0.0], 90.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(2.0, [10.0, 0.0, 0.0], 90.0, true, [10.0, 0.0, 0.0], 90.0, [1.0, 0.0, 0.0]);
        text += "\n";
        text += &row(3.0, [15.0, 0.0, 0.0], 90.0, true, [15.0, 0.0, 0.0], 90.0, [2.0, 0.0, 0.0]);
        text += "\n";
        text += &row(4.0, [15.0, 0.0, 0.0], 90.0, false, [0.0; 3], 0.0, [0.0; 3]);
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
        assert!(Track::parse(&short).unwrap_err().contains("not 23"));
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
        assert!(Track::parse(&text).unwrap_err().contains("not 23"));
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
        assert!((at0.ped_heading - 45.0).abs() < 1e-4);
        assert!((at0.ped_speed - 10.0).abs() < 1e-4);
        assert_eq!(cursor.index(), 0);

        // Heading wraps the shortest way: 350 -> 10 passes through 0.
        let mut text = header();
        text += &row(0.0, [0.0; 3], 350.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(2.0, [2.0, 0.0, 0.0], 10.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        text += &row(4.0, [4.0, 0.0, 0.0], 10.0, false, [0.0; 3], 0.0, [0.0; 3]);
        text += "\n";
        let wrap = Track::parse(&text).unwrap();
        let mut cursor = Cursor::new();
        let pose = cursor.at(&wrap, 1.0);
        assert!(wrap_degrees(pose.ped_heading).abs() < 1e-4, "{}", pose.ped_heading);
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
        assert_eq!(after.ped_heading, 90.0);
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
    fn the_steering_geometry_matches_the_titles_heading_convention() {
        assert_eq!(wrap_degrees(370.0), 10.0);
        assert_eq!(wrap_degrees(-370.0), -10.0);
        assert_eq!(wrap_degrees(180.0), -180.0);
        assert_eq!(heading_error_deg(10.0, 350.0), 20.0);
        assert_eq!(heading_error_deg(350.0, 10.0), -20.0);
        assert!((lerp_degrees(350.0, 10.0, 0.5)).abs() < 1e-4);

        // Heading 0 faces +y; 90 faces -x; 270 faces +x.
        assert!(direction_heading_deg(0.0, 1.0).abs() < 1e-4);
        assert!((direction_heading_deg(-1.0, 0.0) - 90.0).abs() < 1e-3);
        assert!((direction_heading_deg(0.0, -1.0).abs() - 180.0).abs() < 1e-3);
        assert!((direction_heading_deg(1.0, 0.0) + 90.0).abs() < 1e-3);

        // Facing north (+y): north is forward, east is right.
        let (x, y) = world_to_stick([0.0, 1.0], 0.0, 1.0);
        assert!(x.abs() < 1e-5 && (y - 1.0).abs() < 1e-5, "{x} {y}");
        let (x, y) = world_to_stick([1.0, 0.0], 0.0, 1.0);
        assert!((x - 1.0).abs() < 1e-5 && y.abs() < 1e-5, "{x} {y}");
        // Facing west (-x, heading 90): north is right.
        let (x, y) = world_to_stick([0.0, 1.0], 90.0, 1.0);
        assert!((x - 1.0).abs() < 1e-5 && y.abs() < 1e-5, "{x} {y}");
        // Facing east (+x, heading 270): north is left.
        let (x, y) = world_to_stick([0.0, 1.0], 270.0, 1.0);
        assert!((x + 1.0).abs() < 1e-5 && y.abs() < 1e-5, "{x} {y}");
    }

    #[test]
    fn the_foot_command_walks_runs_and_stands_still() {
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
        assert_eq!(PLAY_NATIVES.len(), 39);
        let unique: std::collections::HashSet<u64> = PLAY_NATIVES.iter().copied().collect();
        assert_eq!(unique.len(), 39, "every playback native id is unique");
    }
}
