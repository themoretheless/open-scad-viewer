use brep_core::{
    Model, cuboid,
    retained_uv_boolean::build_uv_region_sheet,
    same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion},
    sheet_boolean::split_sheet_by_solid,
};
use nurbs_core::surface::Surface;

fn rect(a: f64, b: f64, c: f64, d: f64) -> Vec<[f64; 2]> {
    vec![[a, b], [c, b], [c, d], [a, d]]
}

fn region(s: &Surface, outer: Vec<[f64; 2]>, holes: Vec<Vec<[f64; 2]>>) -> Model {
    build_uv_region_sheet(
        s,
        &[UvRegion { outer, holes }],
        false,
        1e-7,
        SameSurfaceUvLimits::default(),
    )
    .unwrap()
}

fn net() -> Surface {
    Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| vec![i as f64, j as f64, if i == 1 && j == 1 { 2. } else { 0. }])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    }
}

fn area(sheet: &Model) -> f64 {
    sheet
        .faces
        .iter()
        .map(|f| {
            std::iter::once(f.outer)
                .chain(f.holes.iter().copied())
                .map(|l| {
                    let p = sheet.loop_uv(l, 1).unwrap();
                    p.iter()
                        .zip(p.iter().cycle().skip(1))
                        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
                        .sum::<f64>()
                        * 0.5
                })
                .sum::<f64>()
        })
        .sum()
}

fn verify_lifts(sheet: &Model) {
    sheet.validate_continuous(100_000).unwrap();
    for face in &sheet.faces {
        for l in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            for use_ in &sheet.loops[l].coedges {
                let edge = &sheet.edges[use_.edge].curve;
                for i in 0..=12 {
                    let t = f64::from(i) / 12.;
                    let uv = use_.pcurve.evaluate(t).unwrap().point;
                    let actual = face.surface.evaluate(uv[0], uv[1]).unwrap().point;
                    let expected = edge
                        .evaluate(if use_.reversed { 1. - t } else { t })
                        .unwrap()
                        .point;
                    assert!(
                        actual
                            .iter()
                            .zip(expected)
                            .all(|(a, b)| (a - b).abs() < 1e-10)
                    );
                }
            }
        }
    }
}

#[test]
fn rational_biquadratic_diagonal_preserves_the_full_curve() {
    let mut surface = net();
    surface.weights[1][1] = 2.;
    let sheet = region(&surface, vec![[0., 0.], [1., 0.], [1., 1.]], vec![]);
    verify_lifts(&sheet);
    let edge = &sheet.edges[sheet.loops[0].coedges[2].edge].curve;
    let point = edge.evaluate(0.5).unwrap().point;
    assert!((point[2] - 0.8).abs() < 1e-12);
}

#[test]
fn curved_sheet_split_preserves_holes_and_material_on_both_sides() {
    let surface = net();
    let mut hole = rect(0.375, 0.375, 0.625, 0.625);
    hole.reverse();
    let sheet = region(&surface, rect(0., 0., 1., 1.), vec![hole]);
    let before = sheet.clone();
    let solid = cuboid([0.5, 0.5, -1.], [1.5, 1.5, 3.]).unwrap();
    let split = split_sheet_by_solid(&sheet, &solid).unwrap();
    assert_eq!(sheet, before);
    assert_eq!(split.inside.faces[0].holes.len(), 1);
    assert_eq!(split.outside.faces[0].holes.len(), 1);
    assert!((area(&split.inside) - 0.1875).abs() < 1e-9);
    assert!((area(&split.outside) - 0.75).abs() < 1e-9);
    assert_eq!(split.curves.len(), 4);
    for part in [&split.inside, &split.outside] {
        assert!(part.bodies.is_empty());
        assert_eq!(part.faces[0].surface, surface);
        verify_lifts(part);
    }
    assert_eq!(split, split_sheet_by_solid(&sheet, &solid).unwrap());
}

#[test]
fn disconnected_intersection_of_concave_sheet_has_two_components() {
    let s = nurbs_core::patches::plane([0.; 3], [1., 0., 0.], [0., 1., 0.]).unwrap();
    let u = vec![
        [0., 0.],
        [1., 0.],
        [1., 1.],
        [0.75, 1.],
        [0.75, 0.25],
        [0.25, 0.25],
        [0.25, 1.],
        [0., 1.],
    ];
    let sheet = region(&s, u, vec![]);
    let solid = cuboid([-1., 0.5, -1.], [2., 2., 1.]).unwrap();
    let split = split_sheet_by_solid(&sheet, &solid).unwrap();
    assert_eq!(split.inside.faces.len(), 2);
    assert_eq!(split.curves.len(), 2);
    assert!((area(&split.inside) - 0.25).abs() < 1e-9);
    assert!((area(&split.outside) - 0.375).abs() < 1e-9);
}

#[test]
fn a_non_affine_cut_cannot_be_replaced_by_its_chord() {
    let s = net();
    let sheet = region(&s, rect(0., 0., 1., 1.), vec![]);
    let solid = cuboid([-1., -1., 0.25], [3., 3., 1.]).unwrap();
    let error = split_sheet_by_solid(&sheet, &solid).unwrap_err();
    assert_eq!(error.code, "BREP_SHEET_BOOLEAN_UNSUPPORTED");
}

fn trim(solid: &Model, sheet: &Model) -> nurbs_core::Result<Model> {
    use brep_core::boolean_robustness::{SheetBooleanSemantics, boolean_with_sheet_semantics};
    boolean_with_sheet_semantics(solid, sheet, SheetBooleanSemantics::TrimSolidBySheet)
}

#[test]
fn finite_oriented_cutter_keeps_the_authored_side_and_all_caps_are_closed() {
    let mut s = nurbs_core::patches::plane([0., 0., 0.25], [2., 0., 0.], [0., 2., 0.]).unwrap();
    s.knots_u = vec![2., 2., 6., 6.];
    s.knots_v = vec![-3., -3., 1., 1.];
    let solid = cuboid([0.; 3], [1.; 3]).unwrap();
    // Two sides of the finite patch are precisely on the box boundary.
    let mut sheet = region(&s, rect(2., -3., 4., -1.), vec![]);
    for (reversed, volume) in [(false, 0.25), (true, 0.75)] {
        sheet.shells[0].faces[0].reversed = reversed;
        sheet.rebuild_topology_ids();
        let inputs = [solid.clone(), sheet.clone()];
        let part = trim(&solid, &sheet).unwrap();
        assert_eq!(part, trim(&sheet, &solid).unwrap());
        assert_eq!(inputs, [solid.clone(), sheet.clone()]);
        assert_eq!(part.bodies.len(), 1);
        assert!(part.shells[0].closed);
        part.validate_continuous(100_000).unwrap();
        let measured = brep_core::analysis::mass_properties(&part, 1e-9, 100_000).unwrap();
        assert!((measured.signed_volume_mm3 - volume).abs() < 1e-9);
    }
}

#[test]
fn coverage_is_checked_over_the_cap_not_just_its_corners() {
    let s = nurbs_core::patches::plane([0., 0., 0.5], [2., 0., 0.], [0., 2., 0.]).unwrap();
    let solid = cuboid([0.25, 0.25, 0.], [1.75, 1.75, 1.]).unwrap();
    let mut hole = rect(0.25, 0.25, 0.375, 0.375);
    hole.reverse();
    let notch = vec![
        [0., 0.],
        [1., 0.],
        [1., 1.],
        [0.5, 1.],
        [0.5, 0.5],
        [0.25, 0.5],
        [0.25, 1.],
        [0., 1.],
    ];
    for cutter in [
        region(&s, rect(0., 0., 1., 1.), vec![hole]),
        region(&s, notch, vec![]),
        region(&s, rect(0., 0., 0.5, 1.), vec![]),
    ] {
        assert_eq!(
            trim(&solid, &cutter).unwrap_err().code,
            "BREP_SHEET_BOOLEAN_UNSUPPORTED"
        );
    }
    let mut clear_hole = rect(0.02, 0.02, 0.10, 0.10);
    clear_hole.reverse();
    let sheet = region(&s, rect(0., 0., 1., 1.), vec![clear_hole]);
    assert!(trim(&solid, &sheet).is_ok());
}

#[test]
fn oblique_sheet_does_not_need_an_axis_aligned_or_rectangular_section() {
    let s = nurbs_core::patches::plane([0., 0., 1.5], [1., 0., -1.], [0., 1., -1.]).unwrap();
    let sheet = region(&s, rect(0., 0., 1., 1.), vec![]);
    let solid = cuboid([0.; 3], [1.; 3]).unwrap();
    let part = trim(&solid, &sheet).unwrap();
    let result = brep_core::analysis::mass_properties(&part, 1e-9, 100_000).unwrap();
    assert!((result.signed_volume_mm3 - 0.5).abs() < 1e-9);
    assert!(part.loops.iter().any(|l| l.coedges.len() == 6));
}

#[test]
fn a_single_half_space_cuts_two_material_strips_and_both_can_be_cut_again() {
    let s = nurbs_core::primitives::quadratic_patch([0., 1., 0., 1.], [4., 0., 0., -4., 0., 1.])
        .unwrap();
    let sheet = region(&s, rect(0., 0., 1., 1.), vec![]);
    let tool = cuboid([-1., -1., 0.25], [2., 2., 2.]).unwrap();
    let cut = split_sheet_by_solid(&sheet, &tool).unwrap();
    assert_eq!(cut.inside.faces.len(), 2);
    assert_eq!(cut.outside.faces.len(), 1);
    assert!((area(&cut.inside) - 0.5).abs() < 1e-10);
    assert!((area(&cut.outside) - 0.5).abs() < 1e-10);
    assert_eq!(cut.curves.len(), 2);
    for c in &cut.curves {
        for t in [0., 0.5, 1.] {
            assert!((c.evaluate(t).unwrap().point[2] - 0.25).abs() < 1e-10);
        }
    }
    let box2 = cuboid([-1., 0.25, -1.], [2., 0.75, 2.]).unwrap();
    let again = split_sheet_by_solid(&cut.inside, &box2).unwrap();
    assert_eq!(
        (again.inside.faces.len(), again.outside.faces.len()),
        (2, 4)
    );
    assert_eq!(again.curves.len(), 4);
    assert!((area(&again.inside) - 0.25).abs() < 1e-10);
    assert!((area(&again.outside) - 0.25).abs() < 1e-10);
    for m in [&again.inside, &again.outside] {
        verify_lifts(m);
        assert!(m.faces.iter().all(|f| f.surface == s));
        for parent in &cut.inside.1.faces {
            assert!(
                m.1.lineage
                    .iter()
                    .any(|entry| entry.entity_kind == "face" && entry.parents == [*parent])
            );
        }
    }
}

#[test]
fn quarter_cylinder_cut_retains_the_exact_carrier_and_the_curved_cross_edges() {
    let w = std::f64::consts::FRAC_1_SQRT_2;
    let arc = nurbs_core::curve::Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        weights: vec![1., w, 1.],
        control_points: vec![vec![2., 0., 0.], vec![2., 2., 0.], vec![0., 2., 0.]],
        periodic: false,
    };
    let s = nurbs_core::surface::extrude(&arc, [0., 0., 3.]).unwrap();
    let sheet = region(&s, rect(0., 0., 1., 1.), vec![]);
    let stock = cuboid([1., -1., 0.75], [3., 3., 2.25]).unwrap();
    let r = split_sheet_by_solid(&sheet, &stock).unwrap();
    assert_eq!(r.curves.len(), 3);
    assert_eq!(r.inside.faces.len(), 1);
    assert!((area(&r.inside) + area(&r.outside) - 1.).abs() < 1e-9);
    assert_eq!(r.inside.faces[0].surface, s);
    assert_eq!(r.outside.faces[0].surface, s);
    verify_lifts(&r.inside);
    verify_lifts(&r.outside);
    let mut arcs = 0;
    for c in &r.curves {
        let mid = c.evaluate(0.5).unwrap().point;
        if (mid[0] - 1.).abs() > 1e-8 {
            arcs += 1;
        }
        for i in 0..=32 {
            let p = c.evaluate(f64::from(i) / 32.).unwrap().point;
            assert!((p[0].hypot(p[1]) - 2.).abs() < 1e-9);
            assert!(
                (p[0] - 1.).abs() < 1e-8
                    || (p[2] - 0.75).abs() < 1e-8
                    || (p[2] - 2.25).abs() < 1e-8
            );
        }
    }
    assert_eq!(arcs, 2);
}

#[test]
fn tangent_without_material_area_never_creates_a_sliver_face() {
    let s = nurbs_core::primitives::quadratic_patch([0., 1., 0., 1.], [9., 0., 0., -6., 0., 1.])
        .unwrap();
    let sheet = region(&s, rect(0., 0., 1., 1.), vec![]);
    let box1 = cuboid([-1.; 3], [2., 2., 0.]).unwrap();
    let r = split_sheet_by_solid(&sheet, &box1).unwrap();
    assert!(r.inside.is_empty() && r.curves.is_empty());
    assert!((area(&r.outside) - 1.).abs() < 1e-9);
    verify_lifts(&r.outside);
}
