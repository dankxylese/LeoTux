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

// (the tests come first: nothing below them exists yet)

#[cfg(test)]
mod tests {
    use super::{
        Blend, Drawn, Formats, Pair, Pass, Shape, Target, blend_op_name, format_name, heaviest,
        pair_text, pipeline_text, topology_name, topology_type_name,
    };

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
             0xf; depth D32_FLOAT; type triangle; samples 1; key 9c3d2f1e"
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
             0x7; depth none; type triangle; samples 4; key abc"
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
            text.starts_with("d 1.000 ms a frame, 2.2 draws a frame, 2200 indices a frame in 2.2 indexed draws (1000 a draw), 4 instances a frame;"),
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
            key: "k",
        });
        assert_eq!(
            formats,
            "targets 1: 0 format 999 blend on src 1 dst 2 op 9 alpha-op add mask 0xf; depth format 999; type \
             triangle; samples 1; key k"
        );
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
}
