use brep_core::{
    Model,
    analysis::mass_properties,
    boolean,
    boolean_robustness::{
        BooleanOperandKind, CoincidentFaceClass, SheetBooleanSemantics,
        boolean_with_sheet_semantics, classify_boolean_operand, preclassify_coincident_faces,
    },
    cuboid,
};

fn volume(model: &Model) -> f64 {
    if model.is_empty() {
        0.
    } else {
        mass_properties(model, 1e-8, 100_000)
            .unwrap()
            .signed_volume_mm3
    }
}

fn face_at_x(model: &Model, x: f64) -> usize {
    model
        .faces
        .iter()
        .position(|face| {
            face.surface
                .control_points
                .iter()
                .flatten()
                .all(|point| (point[0] - x).abs() < 1e-12)
        })
        .unwrap()
}

fn open_sheet(mut model: Model) -> Model {
    model.bodies.clear();
    for shell in &mut model.shells {
        shell.closed = false;
    }
    model.rebuild_topology_ids();
    model
}

#[test]
fn coincident_faces_are_classified_before_curved_marching() {
    let a = cuboid([0.; 3], [1.; 3]).unwrap();
    let b = cuboid([1., 0., 0.], [2., 1., 1.]).unwrap();
    assert_eq!(
        preclassify_coincident_faces(&a, 0, &a, 0).unwrap(),
        CoincidentFaceClass::IdenticalCarrier
    );
    let class = preclassify_coincident_faces(&a, face_at_x(&a, 1.), &b, face_at_x(&b, 1.)).unwrap();
    assert!(
        matches!(
            class,
            CoincidentFaceClass::CoincidentPlane { .. } | CoincidentFaceClass::EquivalentNurbs(_)
        ),
        "{class:?}"
    );
    let delta = a.tolerance_mm * 2.;
    let near = cuboid([1. + delta, 0., 0.], [2. + delta, 1., 1.]).unwrap();
    assert_eq!(
        preclassify_coincident_faces(&a, face_at_x(&a, 1.), &near, face_at_x(&near, 1. + delta),)
            .unwrap(),
        CoincidentFaceClass::NearCoincident
    );
    assert!(preclassify_coincident_faces(&a, usize::MAX, &b, 0).is_err());
}

#[test]
fn analytic_cylinders_require_coaxial_bounded_control_net_evidence() {
    let a = brep_core::analytic::cylinder(1., 2.).unwrap();
    let b = brep_core::analytic::cylinder(1., 2.).unwrap();
    let mut equivalent = b.clone();
    equivalent.faces[0].surface.knots_u = equivalent.faces[0]
        .surface
        .knots_u
        .iter()
        .map(|k| 2. + 3. * k)
        .collect();
    equivalent.faces[0].surface.weights = equivalent.faces[0]
        .surface
        .weights
        .iter()
        .map(|row| row.iter().map(|w| 4. * w).collect())
        .collect();
    assert!(matches!(
        preclassify_coincident_faces(&a, 0, &equivalent, 0).unwrap(),
        CoincidentFaceClass::EquivalentNurbs(_)
    ));
    let mut approximate = b.clone();
    for point in approximate.faces[0]
        .surface
        .control_points
        .iter_mut()
        .flatten()
    {
        point[2] += 1e-9;
    }
    let class = preclassify_coincident_faces(&a, 0, &approximate, 0).unwrap();
    assert!(
        matches!(
            class,
            CoincidentFaceClass::CoincidentCylinder { max_deviation_mm, .. } if max_deviation_mm <= a.tolerance_mm
        ),
        "{class:?}"
    );
    let different = brep_core::analytic::cylinder(2., 2.).unwrap();
    assert_eq!(
        preclassify_coincident_faces(&a, 0, &different, 0).unwrap(),
        CoincidentFaceClass::NonCoincident
    );
}

#[test]
fn sheets_never_become_implicit_solid_operands() {
    let solid = cuboid([0.; 3], [1.; 3]).unwrap();
    let sheet = open_sheet(solid.clone());
    assert_eq!(
        classify_boolean_operand(&solid).unwrap(),
        BooleanOperandKind::Solid
    );
    assert_eq!(
        classify_boolean_operand(&sheet).unwrap(),
        BooleanOperandKind::Sheet
    );
    let error = boolean(&solid, &sheet, "intersection").unwrap_err();
    assert_eq!(error.code, "BREP_SHEET_BOOLEAN_REQUIRES_SEMANTICS");
    let error =
        boolean_with_sheet_semantics(&solid, &sheet, SheetBooleanSemantics::TrimSolidBySheet)
            .unwrap_err();
    assert_eq!(error.code, "BREP_SHEET_BOOLEAN_UNSUPPORTED");
    let error =
        boolean_with_sheet_semantics(&solid, &solid, SheetBooleanSemantics::TrimSolidBySheet)
            .unwrap_err();
    assert_eq!(error.code, "BREP_SHEET_BOOLEAN_OPERAND_MISMATCH");
}

#[test]
fn deterministic_cuboid_corpus_obeys_boolean_volume_and_symmetry_invariants() {
    // A tiny deterministic xorshift corpus: no random-state or test dependency.
    let mut state = 0x4d595df4d0f33173_u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % 7) as f64 / 2.
    };
    for _ in 0..12 {
        let a = cuboid([0.; 3], [2., 3., 4.]).unwrap();
        let lo = [next() - 1., next() - 1., next() - 1.];
        let hi = [
            lo[0] + 1. + next() / 3.,
            lo[1] + 1. + next() / 3.,
            lo[2] + 1. + next() / 3.,
        ];
        let b = cuboid(lo, hi).unwrap();
        let union = boolean(&a, &b, "union").unwrap();
        let intersection = boolean(&a, &b, "intersection").unwrap();
        let difference = boolean(&a, &b, "difference").unwrap();
        for result in [&union, &intersection, &difference] {
            result.validate().unwrap();
            let used = result.loops.iter().flat_map(|wire| &wire.coedges).fold(
                vec![0_usize; result.edges.len()],
                |mut counts, coedge| {
                    counts[coedge.edge] += 1;
                    counts
                },
            );
            assert!(used.into_iter().all(|count| count == 2));
        }
        let va = volume(&a);
        let vb = volume(&b);
        let vu = volume(&union);
        let vi = volume(&intersection);
        let tolerance = (va + vb).max(1.) * 2e-7;
        assert!((vu + vi - va - vb).abs() <= tolerance);
        assert!((volume(&difference) + vi - va).abs() <= tolerance);
        assert!((volume(&boolean(&b, &a, "union").unwrap()) - vu).abs() <= tolerance);
        assert!((volume(&boolean(&b, &a, "intersection").unwrap()) - vi).abs() <= tolerance);
    }
}

fn uv_sheet(outer: &[[f64; 2]], holes: &[Vec<[f64; 2]>]) -> Model {
    let surface = nurbs_core::surface::Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-10., -10., 10., 10.],
        knots_v: vec![-10., -10., 10., 10.],
        control_points: vec![
            vec![vec![-10., -10., 0.], vec![-10., 10., 0.]],
            vec![vec![10., -10., 0.], vec![10., 10., 0.]],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    brep_core::retained_uv_boolean::build_uv_region_sheet(
        &surface,
        &[brep_core::same_surface_uv_boolean::UvRegion {
            outer: outer.to_vec(),
            holes: holes.to_vec(),
        }],
        false,
        1e-7,
        brep_core::same_surface_uv_boolean::SameSurfaceUvLimits::default(),
    )
    .unwrap()
}

fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn ring_area(loop_: &[[f64; 2]]) -> f64 {
    loop_
        .iter()
        .zip(loop_.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum::<f64>()
        / 2.
}

fn sheet_area(model: &Model) -> f64 {
    model
        .faces
        .iter()
        .map(|face| {
            ring_area(&model.loop_uv(face.outer, 1).unwrap())
                - face
                    .holes
                    .iter()
                    .map(|&hole| ring_area(&model.loop_uv(hole, 1).unwrap()).abs())
                    .sum::<f64>()
        })
        .sum()
}

fn assert_open_sheet(model: &Model) {
    model.validate().unwrap();
    model.validate_continuous(100_000).unwrap();
    assert_eq!(
        classify_boolean_operand(model).unwrap(),
        BooleanOperandKind::Sheet
    );
    assert!(model.bodies.is_empty());
    assert!(model.shells.iter().all(|shell| !shell.closed));
}

#[test]
fn same_carrier_sheet_booleans_sew_without_solid_promotion() {
    let a = uv_sheet(&rectangle(0., 0., 2., 2.), &[]);
    let b = uv_sheet(&rectangle(1., 0., 3., 2.), &[]);
    for (semantics, expected) in [
        (SheetBooleanSemantics::RegularizedSheetIntersection, 2.),
        (SheetBooleanSemantics::SewnSheetUnion, 6.),
        (SheetBooleanSemantics::RegularizedSheetDifference, 2.),
    ] {
        let result = boolean_with_sheet_semantics(&a, &b, semantics).unwrap();
        assert_open_sheet(&result);
        assert!(
            (sheet_area(&result) - expected).abs() < 1e-8,
            "{semantics:?}"
        );
        assert_eq!(
            result,
            boolean_with_sheet_semantics(&a, &b, semantics).unwrap()
        );
    }

    let right = uv_sheet(&rectangle(2., 0., 3., 2.), &[]);
    let sewn =
        boolean_with_sheet_semantics(&a, &right, SheetBooleanSemantics::SewnSheetUnion).unwrap();
    assert_open_sheet(&sewn);
    assert_eq!(sewn.faces.len(), 1);
    assert!((sheet_area(&sewn) - 6.).abs() < 1e-8);
}

#[test]
fn sheet_solid_trim_subtract_and_split_share_real_boundary_curves() {
    let sheet = uv_sheet(&rectangle(-1., -1., 2., 2.), &[]);
    let solid = cuboid([0., 0., 0.], [1., 1., 1.]).unwrap();
    let split = brep_core::sheet_boolean::split_sheet_by_solid(&sheet, &solid).unwrap();
    assert_open_sheet(&split.inside);
    assert_open_sheet(&split.outside);
    assert!((sheet_area(&split.inside) - 1.).abs() < 1e-8);
    assert!((sheet_area(&split.outside) - 8.).abs() < 1e-8);
    assert!(
        (sheet_area(&split.inside) + sheet_area(&split.outside) - sheet_area(&sheet)).abs() < 1e-8
    );
    assert_eq!(split.curves.len(), 4);
    for curve in &split.curves {
        let domain = curve.domain();
        let point = curve.evaluate((domain[0] + domain[1]) / 2.).unwrap().point;
        assert!(point.iter().all(|coordinate| coordinate.is_finite()));
        assert!(point[2].abs() < 1e-8);
    }
    assert_eq!(
        split,
        brep_core::sheet_boolean::split_sheet_by_solid(&sheet, &solid).unwrap()
    );

    let inside =
        boolean_with_sheet_semantics(&sheet, &solid, SheetBooleanSemantics::TrimSheetBySolid)
            .unwrap();
    let outside =
        boolean_with_sheet_semantics(&sheet, &solid, SheetBooleanSemantics::SubtractSheetBySolid)
            .unwrap();
    assert_eq!(inside, split.inside);
    assert_eq!(outside, split.outside);
}

#[test]
fn unsupported_sheet_forms_and_nan_fail_atomically_with_typed_errors() {
    let sheet = uv_sheet(&rectangle(-1., -1., 2., 2.), &[]);
    let solid = cuboid([0., 0., 0.], [1., 1., 1.]).unwrap();
    let snapshots = [sheet.clone(), solid.clone()];

    let holed = uv_sheet(
        &rectangle(-1., -1., 2., 2.),
        &[rectangle(-0.5, -0.5, -0.25, -0.25)
            .into_iter()
            .rev()
            .collect()],
    );
    let split = brep_core::sheet_boolean::split_sheet_by_solid(&holed, &solid).unwrap();
    assert_eq!(split.outside.faces[0].holes.len(),2);
    assert!((sheet_area(&split.inside)-1.).abs() < 1e-8);
    assert!((sheet_area(&split.outside)-7.9375).abs() < 1e-8);

    let mut non_affine = sheet.clone();
    non_affine.faces[0].surface.control_points[1][1][2] = 1.;
    let error = brep_core::sheet_boolean::split_sheet_by_solid(&non_affine, &solid).unwrap_err();
    assert_eq!(error.code, "BREP_SHEET_BOOLEAN_UNSUPPORTED");

    let mut transverse = sheet.clone();
    for face in &mut transverse.faces {
        for point in face.surface.control_points.iter_mut().flatten() {
            point[2] = 1.;
        }
    }
    for vertex in &mut transverse.vertices {
        vertex.point[2] = 1.;
    }
    for edge in &mut transverse.edges {
        for point in &mut edge.curve.control_points {
            point[2] = 1.;
        }
    }
    let error = boolean_with_sheet_semantics(
        &sheet,
        &transverse,
        SheetBooleanSemantics::RegularizedSheetIntersection,
    )
    .unwrap_err();
    assert_eq!(error.code, "BREP_SHEET_BOOLEAN_UNSUPPORTED");

    let mut nan = sheet.clone();
    nan.faces[0].surface.control_points[0][0][0] = f64::NAN;
    assert!(brep_core::sheet_boolean::split_sheet_by_solid(&nan, &solid).is_err());
    assert_eq!([sheet, solid], snapshots);
}
