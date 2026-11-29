use super::*;
fn fixture(nonplanar: bool) -> (Vec<Vec<Curve>>, LoftCap, Vec<RationalPiece>) {
    let corners = [
        vec![
            [5., -1.],
            [5., -0.75],
            [5., -0.5],
            [5., 0.],
            [5., 0.5],
            [5., 0.75],
            [5., 1.],
        ],
        vec![
            [5., 1.],
            [5., 1.25],
            [5., 1.5],
            [4.75, 1.75],
            [4.5, 2.],
            [4.25, 2.],
            [4., 2.],
        ],
        vec![
            [4., 2.],
            [3.75, 2.],
            [3.5, 2.],
            [3., if nonplanar { 2.0625 } else { 2. }],
            [2.5, 2.],
            [2.25, 2.],
            [2., 2.],
        ],
        vec![
            [2., 2.],
            [1.75, 2.],
            [1.5, 2.],
            [1.25, 1.75],
            [1., 1.5],
            [1., 1.25],
            [1., 1.],
        ],
        vec![
            [1., 1.],
            [1., 0.75],
            [1., 0.5],
            [1., 0.],
            [1., -0.5],
            [1., -0.75],
            [1., -1.],
        ],
        vec![
            [1., -1.],
            [1., -1.25],
            [1., -1.5],
            [1.25, -1.75],
            [1.5, -2.],
            [1.75, -2.],
            [2., -2.],
        ],
        vec![
            [2., -2.],
            [2.25, -2.],
            [2.5, -2.],
            [3., -2.],
            [3.5, -2.],
            [3.75, -2.],
            [4., -2.],
        ],
        vec![
            [4., -2.],
            [4.25, -2.],
            [4.5, -2.],
            [4.75, -1.75],
            [5., -1.5],
            [5., -1.25],
            [5., -1.],
        ],
    ];
    let ring = corners
        .iter()
        .map(|p| Curve {
            degree: 6,
            knots: [vec![0.; 7], vec![1.; 7]].concat(),
            control_points: p.iter().map(|p| vec![p[0], p[1], 0.]).collect(),
            weights: vec![1.; 7],
            periodic: false,
        })
        .collect::<Vec<_>>();
    let trims = ring
        .iter()
        .map(|c| {
            let mut c = c.clone();
            for p in &mut c.control_points {
                p.pop();
            }
            c
        })
        .collect();
    let u = [0.75, 5.25];
    let v = [-2.5, 2.5];
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![u[0], u[0], u[1], u[1]],
        knots_v: vec![v[0], v[0], v[1], v[1]],
        control_points: u
            .iter()
            .map(|&u| v.iter().map(|&v| vec![u, v, 0.]).collect())
            .collect(),
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let az = [
        [1., 0.],
        [1., 1.],
        [0., 1.],
        [-1., 1.],
        [-1., 0.],
        [-1., -1.],
        [0., -1.],
        [1., -1.],
        [1., 0.],
    ];
    let motion = (0..4)
        .map(|i| RationalPiece {
            weights: vec![1., 0.5, 1.],
            controls: az[2 * i..=2 * i + 2]
                .iter()
                .map(|p| [[p[0], p[1], 0.], [0., 0., 1.], [0.; 3], [0.; 3]])
                .collect(),
        })
        .collect();
    (
        vec![ring],
        LoftCap {
            surface,
            trims: vec![trims],
        },
        motion,
    )
}
fn limits() -> RationalClosedLimits {
    RationalClosedLimits {
        source_cells: 100000,
        source_exact_work: 1000000,
        construction_rows: 1000000,
        material: MaterialLimits {
            pairs: 100000,
            cells: 100000,
            domain_cells: 1000000,
        },
        max_faces: 1024,
        binding_work: 1000000,
        smoothness: crate::sweep_smoothness::complete::Limits {
            order: 2,
            exact_work: 16000000,
            agreement_work: 1000000,
            regularity_cells: 100000,
        },
        volume: IdealLimits {
            cells: 1000000,
            exact_work: 1000000,
            projection: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        },
        orientation_cells: 100000,
        cap_cells: 100000,
    }
}
fn body(a: RationalClosedAttempt) -> Box<RationalClosedBody> {
    match a {
        RationalClosedAttempt::Certified(b) => b,
        RationalClosedAttempt::Refused(r) => panic!(
            "refused {:?}, source work={} caps={} binding={:?} volume={:?} Gk={:?}",
            r.reason,
            r.work.source_exact_work,
            r.caps.len(),
            r.audits
                .binding
                .as_ref()
                .map(|p| (p.certified, p.faces, p.reason)),
            r.audits.volume,
            r.audits.smoothness.as_ref().map(|p| (
                &p.unresolved_edges,
                p.g2_certified,
                p.regularity.all_faces_regular
            ))
        ),
    }
}
#[test]
fn original_and_actual_rational_body_own_full_filled_planar_and_nonplanar_cap_g2() {
    for nonplanar in [false, true] {
        let (profiles, material, motion) = fixture(nonplanar);
        let b = body(
            construct_rational_closed_material(
                RationalClosedSweep {
                    profiles: &profiles,
                    material: &material,
                    origin: [0.; 3],
                    motion: &motion,
                    cap_profiles: &[[0, 2], [0, 6]],
                },
                1e-8,
                limits(),
            )
            .unwrap(),
        );
        let r = b.report();
        assert!(r.certified && r.source.boundary_exact && r.source.g2 && r.topology_preserved);
        let joint = b.joint_certificate(2).unwrap();
        assert!(std::ptr::eq(joint.model(), b.model()));
        assert_eq!(joint.boundary_error_upper(), 0.);
        assert_eq!(joint.order(), 2);
        assert_eq!(b.model().faces.len(), 32);
        assert_eq!(r.caps.len(), 2);
        assert!(
            r.caps
                .iter()
                .all(|c| c.faces.len() == 4 && c.parameter_monotonicity.spanwise_regular)
        );
        assert_eq!(r.caps[0].source_v_bounds[0], 2.);
        assert_eq!(
            r.caps[0].source_v_bounds[1],
            if nonplanar { 2.0625 } else { 2. }
        );
        assert_eq!(b.model().validate().unwrap().boundary_edge_count, 0);
        eprintln!(
            "actual physical annular graph caps nonplanar={nonplanar}, source/actual G2, volume={:?}, exact binding={} faces={}",
            r.audits.volume,
            r.audits.binding.as_ref().unwrap().exact_work,
            b.model().faces.len()
        );
    }
}
#[test]
fn curvature_jump_preserves_explicit_g1_and_refuses_strict_cap_g2() {
    let (mut profiles, mut material, motion) = fixture(true);
    profiles[0][2].control_points[2][1] = 2_f64.next_up();
    material.trims[0][2].control_points[2][1] = 2_f64.next_up();
    let strict = construct_rational_closed_material(
        RationalClosedSweep {
            profiles: &profiles,
            material: &material,
            origin: [0.; 3],
            motion: &motion,
            cap_profiles: &[[0, 2], [0, 6]],
        },
        1e-8,
        limits(),
    )
    .unwrap();
    assert!(matches!(strict, RationalClosedAttempt::Refused(_)));
    let mut l = limits();
    l.smoothness.order = 1;
    let b = body(
        construct_rational_closed_material(
            RationalClosedSweep {
                profiles: &profiles,
                material: &material,
                origin: [0.; 3],
                motion: &motion,
                cap_profiles: &[[0, 2], [0, 6]],
            },
            1e-8,
            l,
        )
        .unwrap(),
    );
    assert!(b.report().source.g1 && !b.report().source.g2);
    assert!(b.joint_certificate(1).is_ok());
    assert!(matches!(
        b.joint_certificate(2),
        Err(crate::sweep_boundary_owned::joint::Refusal::OriginalG2)
    ));
}

#[test]
fn filled_cap_charts_survive_moving_affine_axes_translation_and_weight_gauges() {
    let (profiles, material, mut motion) = fixture(true);
    let basis = [[1., 0.125, 0.25], [0., 1., 0.125], [0.125, 0., 1.]];
    for piece in &mut motion {
        for p in &mut piece.controls {
            p[1] = [p[0][0] / 8., p[0][1] / 8., 1.];
            for col in 0..3 {
                let q = p[col];
                p[col] = std::array::from_fn(|k| {
                    basis[0][k] * q[0] + basis[1][k] * q[1] + basis[2][k] * q[2]
                });
            }
            p[3] = [1., 2., 3.];
        }
    }
    for w in &mut motion[1].weights {
        *w *= 2.;
    }
    let b = body(
        construct_rational_closed_material(
            RationalClosedSweep {
                profiles: &profiles,
                material: &material,
                origin: [0.; 3],
                motion: &motion,
                cap_profiles: &[[0, 2], [0, 6]],
            },
            1e-8,
            limits(),
        )
        .unwrap(),
    );
    assert!(b.report().source.g2 && b.report().topology_preserved);
    assert_eq!(b.report().source.boundary_error_upper, Some(0.));
    assert_eq!(b.report().caps.len(), 2);
}

#[test]
fn sharp_cap_join_is_explicit_c0_and_cannot_be_hidden_by_an_empty_cap_selection() {
    let (mut profiles, mut material, motion) = fixture(true);
    profiles[0][2].control_points[1][1] = 2_f64.next_up();
    material.trims[0][2].control_points[1][1] = 2_f64.next_up();
    for caps in [vec![], vec![[0, 2], [0, 6]]] {
        let mut l = limits();
        l.smoothness.order = 1;
        assert!(matches!(
            construct_rational_closed_material(
                RationalClosedSweep {
                    profiles: &profiles,
                    material: &material,
                    origin: [0.; 3],
                    motion: &motion,
                    cap_profiles: &caps,
                },
                1e-8,
                l,
            )
            .unwrap(),
            RationalClosedAttempt::Refused(_)
        ));
    }
    let mut l = limits();
    l.smoothness.order = 0;
    let b = body(
        construct_rational_closed_material(
            RationalClosedSweep {
                profiles: &profiles,
                material: &material,
                origin: [0.; 3],
                motion: &motion,
                cap_profiles: &[[0, 2], [0, 6]],
            },
            1e-8,
            l,
        )
        .unwrap(),
    );
    assert!(b.report().certified && !b.report().source.g1 && !b.report().source.g2);
    assert!(b.joint_certificate(0).is_ok());
    assert!(b.joint_certificate(1).is_err());
    assert_eq!(b.report().source.seam_continuity, "C0");
    assert!(
        b.report()
            .audits
            .c0_regularity
            .as_ref()
            .unwrap()
            .all_faces_regular
    );
    assert!(b.report().audits.c0_agreement.as_ref().unwrap().all_equal);
}

#[test]
fn all_original_caps_volume_construction_and_boundary_owner_budgets_refuse_partial_solids() {
    let (profiles, material, motion) = fixture(false);
    let full = body(
        construct_rational_closed_material(
            RationalClosedSweep {
                profiles: &profiles,
                material: &material,
                origin: [0.; 3],
                motion: &motion,
                cap_profiles: &[[0, 2], [0, 6]],
            },
            1e-8,
            limits(),
        )
        .unwrap(),
    );
    let r = full.report();
    let mut cases = Vec::new();
    for budget in [0, r.work.source_cells - 1] {
        cases.push(RationalClosedLimits {
            source_cells: budget,
            ..limits()
        });
    }
    for budget in [0, r.work.source_exact_work - 1] {
        cases.push(RationalClosedLimits {
            source_exact_work: budget,
            ..limits()
        });
    }
    for budget in [0, r.work.construction_rows - 1] {
        cases.push(RationalClosedLimits {
            construction_rows: budget,
            ..limits()
        });
    }
    for budget in [0, r.audits.binding.as_ref().unwrap().exact_work - 1] {
        cases.push(RationalClosedLimits {
            binding_work: budget,
            ..limits()
        });
    }
    for budget in [0, r.work.cap_cells - 1] {
        cases.push(RationalClosedLimits {
            cap_cells: budget,
            ..limits()
        });
    }
    for budget in [0, r.work.orientation_cells - 1] {
        cases.push(RationalClosedLimits {
            orientation_cells: budget,
            ..limits()
        });
    }
    for budget in [0, r.audits.volume.as_ref().unwrap().cells - 1] {
        let mut l = limits();
        l.volume.cells = budget;
        cases.push(l);
    }
    for budget in [0, r.audits.volume.as_ref().unwrap().exact_work - 1] {
        let mut l = limits();
        l.volume.exact_work = budget;
        cases.push(l);
    }
    for budget in [0, r.audits.smoothness.as_ref().unwrap().exact_work - 1] {
        let mut l = limits();
        l.smoothness.exact_work = budget;
        cases.push(l);
    }
    for budget in [
        0,
        r.audits
            .smoothness
            .as_ref()
            .unwrap()
            .edge_correspondence
            .as_ref()
            .unwrap()
            .work
            - 1,
    ] {
        let mut l = limits();
        l.smoothness.agreement_work = budget;
        cases.push(l);
    }
    for budget in [
        0,
        r.audits.smoothness.as_ref().unwrap().regularity.cells - 1,
    ] {
        let mut l = limits();
        l.smoothness.regularity_cells = budget;
        cases.push(l);
    }
    let mut l = limits();
    l.material.cells = 0;
    cases.push(l);
    let mut l = limits();
    l.material.pairs = 0;
    cases.push(l);
    let mut l = limits();
    l.material.domain_cells = 0;
    cases.push(l);
    for (i, l) in cases.into_iter().enumerate() {
        let RationalClosedAttempt::Refused(r) = construct_rational_closed_material(
            RationalClosedSweep {
                profiles: &profiles,
                material: &material,
                origin: [0.; 3],
                motion: &motion,
                cap_profiles: &[[0, 2], [0, 6]],
            },
            1e-8,
            l,
        )
        .unwrap() else {
            panic!("short stage {i} returned Solid");
        };
        assert!(!r.certified && !r.topology_preserved && !r.source.g2);
        assert!(
            r.work.source_cells <= l.source_cells
                && r.work.source_exact_work <= l.source_exact_work
                && r.work.construction_rows <= l.construction_rows
                && r.work.cap_cells <= l.cap_cells
                && r.work.orientation_cells <= l.orientation_cells
        );
    }
    let mut malformed = motion;
    malformed[3].weights[0] = 0.;
    let mut l = limits();
    l.cap_cells = 0;
    assert!(
        construct_rational_closed_material(
            RationalClosedSweep {
                profiles: &profiles,
                material: &material,
                origin: [0.; 3],
                motion: &malformed,
                cap_profiles: &[[0, 2], [0, 6]],
            },
            1e-8,
            l,
        )
        .is_err()
    );
}

#[test]
fn supplied_rational_cap_body_is_reproved_without_reconstruction_or_reorientation() {
    let (profiles, material, motion) = fixture(true);
    let built = body(
        construct_rational_closed_material(
            RationalClosedSweep {
                profiles: &profiles,
                material: &material,
                origin: [0.; 3],
                motion: &motion,
                cap_profiles: &[[0, 2], [0, 6]],
            },
            1e-8,
            limits(),
        )
        .unwrap(),
    );
    let mut model = built.model().clone();
    model.faces.swap(0, 7);
    for shell in &mut model.shells {
        for u in &mut shell.faces {
            u.face = match u.face {
                0 => 7,
                7 => 0,
                x => x,
            };
        }
    }
    let saved = model.clone();
    let mut l = limits();
    l.construction_rows = 0;
    let audited = body(
        verify_rational_closed_material(
            RationalClosedSweep {
                profiles: &profiles,
                material: &material,
                origin: [0.; 3],
                motion: &motion,
                cap_profiles: &[[0, 2], [0, 6]],
            },
            1e-8,
            l,
            &model,
        )
        .unwrap(),
    );
    assert_eq!(model, saved);
    assert_eq!(audited.model(), &saved);
    let r = audited.report();
    assert!(r.certified && r.source.boundary_exact && r.source.g2 && r.topology_preserved);
    assert_eq!(r.work.construction_rows, 0);
    assert_eq!(r.source.boundary_error_upper, Some(0.));
    assert_eq!(r.caps[0].faces.len(), motion.len());
    for i in 0..8 {
        let mut changed = saved.clone();
        match i {
            0 => {
                changed.faces[0].surface.control_points[1][1][0] =
                    changed.faces[0].surface.control_points[1][1][0].next_up()
            }
            1 => {
                changed.faces[0].surface.weights[1][1] =
                    changed.faces[0].surface.weights[1][1].next_up()
            }
            2 => changed.shells[0].faces[0].reversed ^= true,
            3 => changed.shells[0].closed = false,
            4 => {
                changed.shells[0].faces.pop();
            }
            5 => changed.loops[0].coedges[0].pcurve.control_points[1][0] = 1e-12,
            6 => changed.bodies[0].inner_shells.push(0),
            7 => changed.faces[0].surface.knots_u[0] = 1e-12,
            _ => unreachable!(),
        }
        let before = changed.clone();
        let result = verify_rational_closed_material(
            RationalClosedSweep {
                profiles: &profiles,
                material: &material,
                origin: [0.; 3],
                motion: &motion,
                cap_profiles: &[[0, 2], [0, 6]],
            },
            1e-8,
            l,
            &changed,
        );
        assert!(
            !matches!(result, Ok(RationalClosedAttempt::Certified(_))),
            "mutation {i} returned certified Solid"
        );
        assert_eq!(changed, before, "audit mutation {i} repaired input");
    }
    for stage in 0..6 {
        let mut short = l;
        match stage {
            0 => short.binding_work = 0,
            1 => short.binding_work = r.audits.binding.as_ref().unwrap().exact_work - 1,
            2 => short.orientation_cells = r.work.orientation_cells - 1,
            3 => short.volume.cells = r.audits.volume.as_ref().unwrap().cells - 1,
            4 => short.smoothness.exact_work = r.audits.smoothness.as_ref().unwrap().exact_work - 1,
            5 => short.smoothness.agreement_work = 0,
            _ => unreachable!(),
        }
        assert!(
            matches!(
                verify_rational_closed_material(
                    RationalClosedSweep {
                        profiles: &profiles,
                        material: &material,
                        origin: [0.; 3],
                        motion: &motion,
                        cap_profiles: &[[0, 2], [0, 6]],
                    },
                    1e-8,
                    short,
                    &saved,
                )
                .unwrap(),
                RationalClosedAttempt::Refused(_)
            ),
            "short audit stage {stage} returned certified Solid"
        );
    }
}

#[path = "../../../../../tests/fixtures/clock_conjugacy.rs"]
mod clock_case;
#[test]
fn clock_conjugacy_transfers_original_global_volume_without_borrowing_retained_proofs() {
    let (profiles, material, _) = fixture(false);
    let (reference, target, map) = clock_case::motion();
    let saved = (reference.clone(), target.clone(), map.clone());
    let l = limits();
    let result = crate::sweep_boundary_owned::clock::construct(
        &profiles,
        &material,
        [0.; 3],
        crate::sweep_boundary_owned::clock::ClockTransfer {
            reference: &reference,
            target: &target,
            map: &map,
        },
        &[],
        1e-8,
        l,
    )
    .unwrap();
    let body = match result {
        crate::sweep_boundary_owned::clock::Attempt::Certified(b) => b,
        crate::sweep_boundary_owned::clock::Attempt::Refused(r) => panic!(
            "clock refused {} work={} cols={} reference={:?}",
            r.reason,
            r.proof.exact_work,
            r.proof.columns,
            r.reference.as_ref().map(|r| (
                r.reason,
                r.work.source_exact_work,
                r.audits.volume.as_ref().map(|v| v.reason)
            ))
        ),
    };
    assert_eq!(body.clock_proof().columns, 4);
    assert!(body.clock_proof().c2_clock && body.clock_proof().periodic_derivatives);
    assert!(body.source_exact_work() <= l.source_exact_work);
    let proof = body.joint_certificate(2).unwrap();
    assert_eq!(proof.boundary_error_upper(), 0.);
    assert!(std::ptr::eq(proof.model(), body.model()));
    let mut altered = target.clone();
    altered[1].controls[3][0][0] = altered[1].controls[3][0][0].next_up();
    let denied = crate::sweep_boundary_owned::clock::construct(
        &profiles,
        &material,
        [0.; 3],
        crate::sweep_boundary_owned::clock::ClockTransfer {
            reference: &reference,
            target: &altered,
            map: &map,
        },
        &[],
        1e-8,
        l,
    )
    .unwrap();
    assert!(matches!(
        denied,
        crate::sweep_boundary_owned::clock::Attempt::Refused(_)
    ));
    let mut translated = target.clone();
    translated[2].controls[4][3][2] = 0.125;
    assert!(matches!(
        crate::sweep_boundary_owned::clock::construct(
            &profiles,
            &material,
            [0.; 3],
            crate::sweep_boundary_owned::clock::ClockTransfer {
                reference: &reference,
                target: &translated,
                map: &map,
            },
            &[],
            1e-8,
            l,
        )
        .unwrap(),
        crate::sweep_boundary_owned::clock::Attempt::Refused(_)
    ));
    let mut short = l;
    short.source_exact_work = body.clock_proof().exact_work - 1;
    assert!(matches!(
        crate::sweep_boundary_owned::clock::construct(
            &profiles,
            &material,
            [0.; 3],
            crate::sweep_boundary_owned::clock::ClockTransfer {
                reference: &reference,
                target: &target,
                map: &map,
            },
            &[],
            1e-8,
            short,
        )
        .unwrap(),
        crate::sweep_boundary_owned::clock::Attempt::Refused(_)
    ));
    let mut global = l;
    global.volume.cells = 0;
    match crate::sweep_boundary_owned::clock::construct(
        &profiles,
        &material,
        [0.; 3],
        crate::sweep_boundary_owned::clock::ClockTransfer {
            reference: &reference,
            target: &target,
            map: &map,
        },
        &[],
        1e-8,
        global,
    )
    .unwrap()
    {
        crate::sweep_boundary_owned::clock::Attempt::Refused(r) => {
            assert!(r.proof.certified);
            assert_eq!(r.reason, "reference-original-global-proof-unproved");
        }
        _ => panic!("A valid clock cannot supply a missing original global proof"),
    }
    for (a, b) in reference
        .iter()
        .zip(&saved.0)
        .chain(target.iter().zip(&saved.1))
    {
        assert_eq!(a.controls, b.controls);
        assert_eq!(a.weights, b.weights);
    }
    assert_eq!(map, saved.2);
}

#[path = "tests/geometry.rs"]
mod geometry;
