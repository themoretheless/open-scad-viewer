use brep_core::{
    GearSpec, Model,
    analysis::mass_properties,
    body_analysis::through_wall_cylinder::{AnnularChannel, BoreEnd::*, BoreFinish, finish_bore},
    boolean, cylinder, gear, tube,
};
use std::f64::consts::PI;

fn basic() -> BoreFinish {
    BoreFinish {
        bore_radius_mm: 5.,
        ends: [Round { radius_mm: 0.75 }, Round { radius_mm: 1.25 }],
        channel: None,
    }
}

fn compare(stock: &Model, spec: BoreFinish) {
    let copy = stock.clone();
    let out = finish_bore(stock, &spec).unwrap_or_else(|e| panic!("{spec:?}: {e:?}"));
    assert_eq!(&copy, stock);
    let result = &out.model;
    assert!(result.persistent_naming_complete());
    assert_eq!(result.bodies.len(), 1);
    assert_eq!(
        result.bodies[0].inner_shells.len(),
        usize::from(spec.channel.is_some())
    );
    assert!(result.shells.iter().all(|s| s.closed));
    for cap in out.cap_faces {
        assert!(
            stock
                .faces
                .iter()
                .any(|f| f.surface == result.faces[cap].surface)
        );
    }
    assert!((out.exterior_radius_lower_mm - 12.).abs() < 1e-9);
    assert!(out.radial_clearance_lower_mm > 1e-5);
    let vol = mass_properties(result, 1e-9, 1_000_000)
        .unwrap()
        .signed_volume_mm3;
    let expected =
        PI * (144. - 25.) * 10. - out.end_cut_mm3.iter().sum::<f64>() - out.channel_volume_mm3;
    assert!((vol - expected).abs() < 1e-6, "{vol} vs {expected}");
}

#[test]
fn rounds_chamfers_shoulders_and_an_enclosed_annulus() {
    let tube = tube(12., 5., 10.).unwrap();
    compare(&tube, basic());
    let channel = Some(AnnularChannel {
        radii_mm: [8., 11.],
        z_mm: [1., 8.5],
    });
    for ends in [
        [Sharp, Sharp],
        [Round { radius_mm: 0.5 }, Sharp],
        [
            Sharp,
            Chamfer {
                width_mm: 0.5,
                depth_mm: 1.2,
            },
        ],
        [
            Counterbore {
                radius_mm: 6.5,
                depth_mm: 1.,
            },
            Chamfer {
                width_mm: 1.,
                depth_mm: 2.,
            },
        ],
        [
            Counterbore {
                radius_mm: 7.,
                depth_mm: 1.,
            },
            Counterbore {
                radius_mm: 6.,
                depth_mm: 3.,
            },
        ],
    ] {
        compare(
            &tube,
            BoreFinish {
                ends,
                channel,
                ..basic()
            },
        );
    }
}

#[test]
fn guard_the_complete_wall_and_all_clearances() {
    let stock = tube(12., 5., 10.).unwrap();
    for spec in [
        BoreFinish {
            bore_radius_mm: 6.,
            ..basic()
        },
        BoreFinish {
            ends: [Round { radius_mm: 7. }, Sharp],
            ..basic()
        },
        BoreFinish {
            ends: [Round { radius_mm: 5. }; 2],
            ..basic()
        },
        BoreFinish {
            ends: [
                Counterbore {
                    radius_mm: 4.,
                    depth_mm: 1.,
                },
                Sharp,
            ],
            ..basic()
        },
        BoreFinish {
            ends: [
                Sharp,
                Chamfer {
                    width_mm: 0.,
                    depth_mm: 0.4,
                },
            ],
            ..basic()
        },
        BoreFinish {
            ends: [
                Round {
                    radius_mm: f64::NAN,
                },
                Sharp,
            ],
            ..basic()
        },
    ] {
        assert!(finish_bore(&stock, &spec).is_err());
    }
    for (radii_mm, z_mm) in [
        ([6., 10.], [1., 8.]),
        ([7., 12.], [2., 9.]),
        ([7., 10.], [8., 2.]),
        ([7., 10.], [0., 8.]),
        ([7., 10.], [2., 10.]),
    ] {
        assert!(
            finish_bore(
                &stock,
                &BoreFinish {
                    channel: Some(AnnularChannel { radii_mm, z_mm }),
                    ..basic()
                }
            )
            .is_err()
        );
    }
    let mut stale = stock.clone();
    stale.faces[2].surface.control_points[0][0][0] += 0.01;
    assert!(finish_bore(&stale, &basic()).is_err());
}

#[test]
fn herringbone_gear_retains_teeth_after_standard_cut_rounds_and_hollowing() {
    let sun = gear(&GearSpec {
        module: 1.5,
        teeth: 32,
        height: 10.,
        helix_angle_deg: -35.,
        herringbone: true,
        clearance: 0.1,
        backlash: 0.05,
        bore: 42.,
        ..Default::default()
    })
    .unwrap();
    let enlarged = boolean(&sun, &cylinder(22., 10.).unwrap(), "difference").unwrap();
    let plan = BoreFinish {
        bore_radius_mm: 22.,
        ends: [Round { radius_mm: 0.08 }, Round { radius_mm: 0.1 }],
        channel: Some(AnnularChannel {
            radii_mm: [22.15, 22.25],
            z_mm: [0.4, 9.6],
        }),
    };
    let out = finish_bore(&enlarged, &plan).unwrap();
    eprintln!(
        "gear {} faces to {}, exterior {} clearance {}",
        enlarged.faces.len(),
        out.model.faces.len(),
        out.exterior_radius_lower_mm,
        out.radial_clearance_lower_mm
    );
    assert_eq!(out.wall_faces.len(), 12);
    assert_eq!(out.model.shells.len(), 2);
    assert_eq!(out.model.bodies[0].inner_shells, [1]);
    assert!(out.radial_clearance_lower_mm > 0.02);
    assert!(out.exterior_radius_lower_mm > 22.3 && out.exterior_radius_lower_mm < 22.41);
    assert_eq!(out.model.faces.len(), enlarged.faces.len() + 18);
    let walls = brep_core::body_analysis::through_wall::between_holes(
        &enlarged,
        0,
        out.cap_faces.map(|c| (c, 0)),
    )
    .unwrap();
    for (i, f) in enlarged.faces.iter().enumerate() {
        if walls.contains(&i) || out.cap_faces.contains(&i) {
            continue;
        }
        let j = out
            .model
            .1
            .faces
            .iter()
            .position(|id| *id == enlarged.1.faces[i])
            .expect("unchanged tooth identity");
        assert_eq!(f.surface, out.model.faces[j].surface);
    }
    let invalid = BoreFinish {
        ends: [Round { radius_mm: 0.45 }, Sharp],
        ..plan
    };
    assert!(finish_bore(&enlarged, &invalid).is_err());
}
