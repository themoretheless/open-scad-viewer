//! Solid separation for two interlocking toroidal bands with overlapping boxes.
use brep_core::{
    Model, analysis::mass_properties, analytic, analytic_boolean, boolean,
    solid_audit::audit_solid, transform,
};

fn pair(x: f64) -> (Model, Model) {
    let a = analytic::torus(3., 1.).unwrap();
    let b = transform::affine(
        &analytic::torus(2., 0.5).unwrap(),
        [
            [1., 0., 0., x],
            [0., 0., -1., 0.],
            [0., 1., 0., 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    (a, b)
}
fn volume(m: &Model) -> f64 {
    mass_properties(m, 1e-6, 2_000_000)
        .unwrap()
        .signed_volume_mm3
}

#[test]
fn linked_rings_retain_two_audited_bodies_and_both_orientation_orders() {
    let (a, b) = pair(3.);
    let expected = 2. * std::f64::consts::PI.powi(2) * (3. + 2. * 0.5 * 0.5);
    for (x, y, op, n) in [
        (&a, &b, "union", 2),
        (&b, &a, "xor", 2),
        (&a, &b, "intersection", 0),
        (&b, &a, "difference", 1),
    ] {
        let start = std::time::Instant::now();
        let out = boolean(x, y, op).unwrap_or_else(|e| panic!("{op}: {e:?}"));
        eprintln!(
            "linked {op} {:?}, {} shells, {} faces",
            start.elapsed(),
            out.shells.len(),
            out.faces.len()
        );
        assert_eq!(out.bodies.len(), n);
        assert_eq!(out.shells.len(), n);
        assert_eq!(out.faces.len(), 16 * n);
        audit_solid(&out).unwrap();
        if n > 0 {
            out.validate_continuous(100000).unwrap();
        }
        if n == 2 {
            assert!((volume(&out) - expected).abs() < 1e-5);
        }
        if n == 1 {
            assert!((volume(&out) - volume(&b)).abs() < 1e-5);
        }
    }
}
fn artificial_join(a: &Model, b: &Model) -> nurbs_core::Result<Model> {
    use brep_core::imprint_pipeline::{SpatialRelation, regularized_empty_algebra};
    regularized_empty_algebra(a, b, "union", SpatialRelation::Disjoint)
}

#[test]
fn touching_rings_are_two_bodies_but_small_overlaps_and_nesting_are_not() {
    // At x=3.5 the minor radii sum to the distance between the central circles.
    for (x, apart) in [(3.5, true), (3.5 - 1e-10, true), (3.51, false)] {
        let (a, b) = pair(x);
        let joined = artificial_join(&a, &b).unwrap();
        assert_eq!(audit_solid(&joined).is_ok(), apart, "x={x}");
    }
    let outer = analytic::torus(3., 1.).unwrap();
    let inner = analytic::torus(3., 0.5).unwrap();
    let joined = artificial_join(&outer, &inner).unwrap();
    assert!(audit_solid(&joined).is_err());
}
#[test]
fn tilted_translated_hopf_link_has_a_complete_empty_section_certificate() {
    let (a, b) = pair(3.);
    let place = |m: &Model| {
        transform::affine(
            m,
            [
                [0.6, 0., 0.8, 31.],
                [0., 1., 0., -51.],
                [-0.8, 0., 0.6, 7.],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap()
    };
    let (out, proof) = analytic_boolean(&place(&b), &place(&a), "union").unwrap();
    assert_eq!(out.bodies.len(), 2);
    assert!(proof.permits_topology_change());
    audit_solid(&out).unwrap();
}

#[test]
fn clearance_is_independent_of_projection_overlap_and_of_vertex_sampling() {
    use brep_core::clearance::{Decision, check};
    let (a, b) = pair(3.);
    let x = check(&a, &b, 0.49, 20000).unwrap();
    assert_eq!(x.decision, Decision::Clear, "{x:?}");
    assert!(x.lower_mm >= 0.49 && x.lower_mm <= 0.5);
    assert_eq!(x.method, "ringEnvelope");
    assert!(x.ring_cells > 0 && x.work_used <= 20000);
    let y = check(&b, &a, 0.51, 20000).unwrap();
    assert_eq!(y.decision, Decision::VertexBelowMinimum, "{y:?}");
    let limited = check(&a, &b, 0.3, 2).unwrap();
    assert_eq!(limited.decision, Decision::WorkLimit);
    assert!(limited.work_used <= 2);
    let shaft = transform::affine(
        &analytic::cylinder(0.5, 10.).unwrap(),
        [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., -5.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let through = check(&shaft, &a, 1.49, 20000).unwrap();
    assert_eq!(through.decision, Decision::Clear, "{through:?}");
    assert_eq!(through.method, "ringEnvelope");
    let shell = brep_core::cuboid([-8.; 3], [8.; 3]).unwrap();
    assert_ne!(
        check(&a, &shell, 0.01, 20000).unwrap().decision,
        Decision::Clear
    );
}

#[test]
fn projection_lower_bounds_also_cover_skew_stock() {
    use brep_core::clearance::{Decision, check};
    let bar = brep_core::cuboid([-8., -0.25, 0.], [8., 0.25, 1.]).unwrap();
    let place = |d: f64| {
        transform::affine(
            &bar,
            [
                [0.8, -0.6, 0., -0.6 * d],
                [0.6, 0.8, 0., 0.8 * d],
                [0., 0., 1., 0.],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap()
    };
    let result = check(&place(0.), &place(2.), 1.49, 30000).unwrap();
    assert_eq!(result.decision, Decision::Clear, "{result:?}");
    assert_eq!(result.method, "projection");
    assert!(result.lower_mm <= 1.5 + 1e-13);
}

fn chain(end: f64) -> Vec<Model> {
    let a = analytic::torus(3., 0.5).unwrap();
    let b = transform::affine(
        &a,
        [
            [1., 0., 0., 4.5],
            [0., 0., -1., 0.],
            [0., 1., 0., 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let c = transform::affine(
        &a,
        [
            [1., 0., 0., end],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    vec![a, b, c]
}
#[test]
fn assembly_occurrences_keep_their_own_identifiers_and_bounds() {
    use brep_core::clearance::{Decision, assemble};
    let parts = chain(9.);
    let out = assemble(parts.clone(), 0.49, 100000).unwrap();
    assert_eq!(out.decision, Decision::Clear, "{:?}", out.pairs);
    assert_eq!(
        out.work_used,
        out.pairs
            .iter()
            .map(|p| p.clearance.work_used)
            .sum::<usize>()
    );
    assert_eq!(out.lower_mm, Some(0.49));
    assert_eq!(out.pair_count, 3);
    assert_eq!(out.pairs[1].parts, [0, 2]);
    assert_eq!(out.pairs[1].clearance.work_used, 1);
    assert_eq!(out.pairs[1].clearance.method, "controlBox");
    let m = out.model.unwrap();
    assert_eq!((m.bodies.len(), m.faces.len()), (3, 48));
    assert!(m.persistent_naming_complete());
    assert!(out.remaps[0].is_empty());
    for (i, part) in parts.iter().enumerate() {
        for (k, id) in part.1.faces.iter().enumerate() {
            assert_eq!(&m.1.faces[i * 16 + k], out.remaps[i].get(id).unwrap_or(id));
        }
    }
    assert_eq!(
        m,
        assemble(parts.clone(), 0.49, 100000)
            .unwrap()
            .model
            .unwrap()
    );
    assert!((volume(&m) - 3. * volume(&parts[0])).abs() < 1e-5);
}
#[test]
fn assembly_rejection_is_atomic_and_names_the_pair() {
    use brep_core::clearance::{Decision, assemble};
    let out = assemble(chain(9.25), 0.49, 100000).unwrap();
    assert_eq!(
        out.decision,
        Decision::VertexBelowMinimum,
        "{:?}",
        out.pairs
    );
    assert_eq!(out.blocking_pair, Some([1, 2]));
    assert!(out.model.is_none() && out.remaps.is_empty() && out.lower_mm.is_none());
    let exhausted = assemble(chain(9.), 0.49, 1).unwrap();
    assert_eq!(exhausted.decision, Decision::WorkLimit);
    assert_eq!(exhausted.work_used, 1);
    assert_eq!(exhausted.blocking_pair, Some([0, 1]));
    let boxes = (0..5)
        .map(|i| brep_core::cuboid([3. * i as f64, 0., 0.], [3. * i as f64 + 1., 1., 1.]).unwrap())
        .collect::<Vec<_>>();
    let partial = assemble(boxes.clone(), 0.5, 9).unwrap();
    assert!(partial.model.is_none());
    assert_eq!(partial.work_used, 9);
    assert_eq!(partial.blocking_pair, Some([3, 4]));
    let full = assemble(boxes, 0.5, 10).unwrap();
    assert_eq!(full.model.unwrap().bodies.len(), 5);
    assert!(full.lower_mm.unwrap() > 1.99);
}

#[test]
fn separated_parts_only_consume_their_own_face_pair_budget() {
    use brep_core::clearance::assemble;
    let link = analytic::torus(3., 0.5).unwrap();
    let parts = (0..32)
        .map(|i| {
            transform::affine(
                &link,
                [
                    [1., 0., 0., 8. * i as f64],
                    [0., 1., 0., 0.],
                    [0., 0., 1., 0.],
                    [0., 0., 0., 1.],
                ],
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    let result = assemble(parts.clone(), 0.9, 496).unwrap();
    let m = result.model.unwrap();
    assert_eq!(m.faces.len(), 512);
    assert_eq!(result.work_used, 496);
    let cert = audit_solid(&m).unwrap();
    assert_eq!(cert.body_count, 32);
    assert_eq!(cert.self_intersection_pairs_candidate, 32 * (16 * 15 / 2));
    assert_eq!(cert.self_intersection_pairs_checked, 0);
    assert!(!cert.self_intersection_complete);
    let mut too_many = parts;
    too_many.push(link);
    assert!(assemble(too_many, 0.5, 1000).is_err());
}

#[test]
fn regularized_operations_on_linked_assembly_keep_the_untouched_members() {
    use brep_core::clearance::assemble;
    let parts = chain(9.);
    let all = assemble(parts.clone(), 0.49, 100000)
        .unwrap()
        .model
        .unwrap();
    let middle = &parts[1];
    let rest = boolean(&all, middle, "difference").unwrap();
    assert_eq!(rest.bodies.len(), 2);
    assert_eq!(&rest.1.faces[..16], &all.1.faces[..16]);
    assert_eq!(&rest.1.faces[16..], &all.1.faces[32..]);
    for (a, b, op, count) in [
        (&rest, middle, "union", 3),
        (middle, &rest, "xor", 3),
        (&rest, middle, "intersection", 0),
        (&all, middle, "union", 3),
        (middle, &all, "intersection", 1),
        (&all, middle, "xor", 2),
        (middle, &all, "difference", 0),
    ] {
        let after = boolean(a, b, op).unwrap_or_else(|e| panic!("{op} {count}: {e:?}"));
        assert_eq!(after.bodies.len(), count, "{op}");
        assert_eq!(after.faces.len(), 16 * count);
        if count > 0 {
            after.validate_continuous(200000).unwrap();
            assert!(
                (volume(&after) - count as f64 * volume(middle)).abs() < 1e-5,
                "{op}"
            );
        }
        audit_solid(&after).unwrap();
    }
}
#[test]
fn independent_pairs_in_two_assemblies_are_evaluated_in_source_order() {
    use brep_core::clearance::assemble;
    let links = chain(9.);
    let a = assemble(vec![links[0].clone(), links[1].clone()], 0.49, 100000)
        .unwrap()
        .model
        .unwrap();
    let b = assemble(vec![links[1].clone(), links[2].clone()], 0.49, 100000)
        .unwrap()
        .model
        .unwrap();
    for (operation, count) in [
        ("intersection", 1),
        ("union", 3),
        ("difference", 1),
        ("xor", 2),
    ] {
        let out = boolean(&a, &b, operation).unwrap_or_else(|e| panic!("{operation}: {e:?}"));
        assert_eq!(out.bodies.len(), count, "{operation}");
        audit_solid(&out).unwrap();
        if operation == "difference" || operation == "union" {
            assert_eq!(&out.1.faces[..16], &a.1.faces[..16]);
        }
    }
}

#[test]
fn radial_bounds_follow_the_actual_trimmed_caps_and_world_frame() {
    use brep_core::clearance::{Decision, assemble, check};
    let sleeve = analytic::tube(2.5, 1.5, 8.).unwrap();
    let shaft = analytic::cylinder(1., 12.).unwrap();
    let place = |m: &Model, x: f64, z: f64| {
        transform::affine(
            m,
            [
                [0.6, 0., 0.8, 21. + 0.6 * x + 0.8 * z],
                [0., 1., 0., -20.],
                [-0.8, 0., 0.6, 80. - 0.8 * x + 0.6 * z],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap()
    };
    let bore = place(&sleeve, 0., 0.);
    let pin = place(&shaft, 0., -2.);
    for (x, y) in [(&bore, &pin), (&pin, &bore)] {
        let r = check(x, y, 0.49999, 20000).unwrap();
        assert_eq!(r.decision, Decision::Clear, "{r:?}");
        assert_eq!(r.method, "radialEnvelope");
        assert!(r.lower_mm <= 0.5000000000001 && r.radial_cells > 0);
    }
    let parts = assemble(vec![pin.clone(), bore.clone()], 0.49, 30000).unwrap();
    assert_eq!(parts.model.unwrap().bodies.len(), 2);
    let moved = place(&shaft, 0.2, -2.);
    let pass = check(&bore, &moved, 0.29, 30000).unwrap();
    assert_eq!(pass.decision, Decision::Clear, "{pass:?}");
    assert!(pass.lower_mm <= 0.3 + 1e-11);
    assert_ne!(
        check(&bore, &moved, 0.31, 30000).unwrap().decision,
        Decision::Clear
    );
    assert_ne!(
        check(&bore, &place(&shaft, 0.55, -2.), 0.01, 30000)
            .unwrap()
            .decision,
        Decision::Clear
    );
    let full = place(&analytic::cylinder(2.5, 8.).unwrap(), 0., 0.);
    assert_ne!(
        check(&full, &pin, 0.1, 30000).unwrap().decision,
        Decision::Clear
    );
    for (op, n) in [
        ("union", 2),
        ("intersection", 0),
        ("difference", 1),
        ("xor", 2),
    ] {
        let result = boolean(&bore, &pin, op).unwrap_or_else(|e| panic!("{op}: {e:?}"));
        assert_eq!(result.bodies.len(), n);
        audit_solid(&result).unwrap();
    }
}
