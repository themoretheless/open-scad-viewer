//! M1 from docs/qualification/nurbs-brep-2026-12-13/references/models.py.
//! OCCT exports the planar caps on [0, 80] x [0, 50], with a circular inner loop.
use brep_core::{
    Model,
    analysis::mass_properties,
    direct_edit::{OffsetOptions, offset_face},
};
use cad_step::{export_step_v9, import_step_geometry, import_step_v9};
use nurbs_core::foundation::guards::Budget;
use std::f64::consts::PI;

fn plate() -> (Model, usize) {
    let m = import_step_geometry(include_str!("fixtures/offset-bore-ap214.step"))
        .unwrap()
        .model;
    let walls: Vec<_> = m
        .faces
        .iter()
        .enumerate()
        .filter(|(_, f)| f.surface.degree_u > 1 || f.surface.degree_v > 1)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(walls.len(), 1);
    (m, walls[0])
}

fn check_plate(m: &Model, radius: f64) {
    m.validate_continuous(1_000_000).unwrap();
    assert_eq!(m.bodies.len(), 1);
    assert_eq!(m.faces.len(), 7);
    let drilled = PI * 12. * radius * radius;
    let volume = 48000. - drilled;
    let mass = mass_properties(m, 1e-8, 1_000_000).unwrap();
    assert!((mass.signed_volume_mm3 - volume).abs() < 1e-5);
    let x = (48000. * 40. - drilled * 20.) / volume;
    for (actual, expected) in mass.centroid.into_iter().zip([x, 25., 6.]) {
        assert!((actual - expected).abs() < 1e-6);
    }
}

#[test]
fn offset_inner_wall_preserves_cap_charts_outer_boundary_and_ids() {
    let (m, wall) = plate();
    let before = m.clone();
    check_plate(&m, 4.);
    for distance in [1., -1.] {
        let budget = Budget::new(10_000_000, 8, 60_000).unwrap();
        let report =
            offset_face(&m, wall, distance, OffsetOptions { strict: true }, &budget).unwrap();
        let changed = &report.model;
        assert_eq!(m, before);
        assert_eq!(changed.1, before.1);
        assert_eq!(report.offset_faces, [wall]);
        assert_eq!(report.recomputed_pcurves, 2);
        for (i, f) in m.faces.iter().enumerate() {
            if i != wall {
                assert_eq!(changed.faces[i], *f);
                assert_eq!(changed.loops[f.outer], m.loops[f.outer]);
                for c in &m.loops[f.outer].coedges {
                    assert_eq!(changed.edges[c.edge], m.edges[c.edge]);
                }
            }
        }
        let r = 4. + distance;
        let delta = PI * 12. * (16. - r * r);
        assert!((report.delta_volume_estimate_mm3 - delta).abs() < 1e-6);
        assert!((report.delta_volume_actual_mm3 - delta).abs() < 1e-3);
        check_plate(changed, r);
        let (returned, _, info) = import_step_v9(&export_step_v9(changed).unwrap().0).unwrap();
        assert!(info.identity.preserved);
        check_plate(&returned, r);
    }
}

#[test]
fn offset_that_consumes_or_breaks_through_the_wall_is_atomic() {
    let (m, wall) = plate();
    let before = m.clone();
    for distance in [-4., 16., 17.] {
        let budget = Budget::new(10_000_000, 8, 60_000).unwrap();
        assert!(offset_face(&m, wall, distance, OffsetOptions { strict: true }, &budget).is_err());
        assert_eq!(m, before);
    }
}

// The second parallel bore has radius 2 and its axis is 12 mm from the first.
#[test]
fn offset_respects_another_hole_even_when_the_new_rim_would_swallow_it() {
    let m = import_step_geometry(include_str!("fixtures/offset-bore-pair-ap214.step"))
        .unwrap()
        .model;
    let before = m.clone();
    let wall = m
        .faces
        .iter()
        .position(|f| {
            f.surface.degree_u > 1
                && f.surface
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| p[0] < 30.)
        })
        .unwrap();
    let offset = |delta| {
        offset_face(
            &m,
            wall,
            delta,
            OffsetOptions { strict: true },
            &Budget::new(10_000_000, 8, 60_000).unwrap(),
        )
    };
    let report = offset(5.).unwrap();
    let moved = &report.model;
    moved.validate_continuous(1_000_000).unwrap();
    let mass = mass_properties(moved, 1e-8, 1_000_000).unwrap();
    let expected = 48000. - PI * 12. * (9. * 9. + 2. * 2.);
    assert!((mass.signed_volume_mm3 - expected).abs() < 1e-5);
    assert_eq!(moved.1, m.1);
    assert_eq!(report.recomputed_pcurves, 2);
    for delta in [6., 7., 11.] {
        let err = offset(delta).unwrap_err();
        assert_eq!(err.code, brep_core::direct_edit::OFFSET_UNSUPPORTED);
        assert!(err.message.contains("fixed edge"), "{err:?}");
        assert_eq!(m, before);
    }
}

/// The caps hold the bore as one closed curve, which no check of their outlines may refuse.
#[test]
fn every_flat_wall_moves() {
    use brep_core::direct_edit::{FaceShift, shift_faces};
    let (m, wall) = plate();
    let volume = |m: &Model| {
        mass_properties(m, 1e-8, 1_000_000)
            .unwrap()
            .signed_volume_mm3
    };
    let before = volume(&m);
    let bore = PI * 16.;
    let mut areas = Vec::new();
    for face in (0..m.faces.len()).filter(|f| *f != wall) {
        let budget = Budget::new(10_000_000, 8, 60_000).unwrap();
        let done = shift_faces(&m, &[face], FaceShift::Normal(0.5), &budget).unwrap();
        done.model.validate_continuous(1_000_000).unwrap();
        areas.push(2. * (volume(&done.model) - before));
    }
    areas.sort_by(f64::total_cmp);
    let expected = [600., 600., 960., 960., 4000. - bore, 4000. - bore];
    for (got, want) in areas.iter().zip(expected) {
        assert!((got - want).abs() < 1e-4, "{got} instead of {want}");
    }
}
