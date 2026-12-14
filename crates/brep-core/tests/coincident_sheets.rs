use brep_core::{
    Model,
    boolean_robustness::{
        SheetBooleanSemantics::{
            RegularizedSheetDifference as Difference, RegularizedSheetIntersection as Intersection,
            SewnSheetUnion as Union,
        },
        boolean_with_sheet_semantics as apply,
    },
    retained_uv_boolean::build_uv_region_sheet,
    same_surface_uv_boolean::{
        SameSurfaceUvLimits, UvBooleanOperation, UvRegion, boolean_uv_regions,
    },
};
use nurbs_core::{
    patches::plane,
    surface::{Axis, Surface},
    surface_edit,
};

fn rect(a: f64, b: f64, c: f64, d: f64) -> UvRegion {
    UvRegion {
        outer: vec![[a, b], [c, b], [c, d], [a, d]],
        holes: vec![],
    }
}
fn unit() -> UvRegion {
    rect(0., 0., 1., 1.)
}
fn sheet(s: &Surface, r: &[UvRegion], reversed: bool) -> Model {
    build_uv_region_sheet(s, r, reversed, 1e-7, SameSurfaceUvLimits::default()).unwrap()
}
fn square() -> Surface {
    plane([0.; 3], [2., 0., 0.], [0., 2., 0.]).unwrap()
}
fn xy_area(m: &Model) -> f64 {
    m.validate_continuous(100_000).unwrap();
    assert!(m.bodies.is_empty() && m.shells.iter().all(|s| !s.closed));
    m.faces
        .iter()
        .map(|face| {
            std::iter::once(face.outer)
                .chain(face.holes.iter().copied())
                .map(|id| {
                    let p = m
                        .loop_uv(id, 1)
                        .unwrap()
                        .into_iter()
                        .map(|uv| face.surface.evaluate(uv[0], uv[1]).unwrap().point)
                        .collect::<Vec<_>>();
                    p.iter()
                        .zip(p.iter().cycle().skip(1))
                        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
                        .sum::<f64>()
                        * 0.5
                })
                .sum::<f64>()
                .abs()
        })
        .sum()
}

#[test]
fn distinct_sheared_planes_keep_holes_and_extend_only_the_output_support() {
    let mut region = unit();
    let mut hole = rect(0.125, 0.125, 0.375, 0.375).outer;
    hole.reverse();
    region.holes.push(hole);
    let a = sheet(&square(), &[region], false);
    let b = sheet(
        &plane([1., 0., 0.], [2., 0., 0.], [1., 2., 0.]).unwrap(),
        &[unit()],
        false,
    );
    let before = [a.clone(), b.clone()];
    for (op, area) in [(Intersection, 1.), (Difference, 2.75), (Union, 6.75)] {
        let result = apply(&a, &b, op).unwrap();
        assert!((xy_area(&result) - area).abs() < 1e-12, "{op:?}");
        assert_eq!(result.faces[0].holes.len(), usize::from(op != Intersection));
        if op == Union {
            assert_eq!(result.faces[0].surface.knots_u, vec![0., 0., 2., 2.]);
            let again = apply(&result, &a, Union).unwrap();
            assert_eq!(xy_area(&again), area);
        } else {
            assert_eq!(result.faces[0].surface, a.faces[0].surface);
        }
    }
    assert_eq!(before, [a, b]);
}

#[test]
fn material_side_includes_the_chart_jacobian_and_the_shell_use() {
    let a = sheet(&square(), &[unit()], false);
    let turned = plane([1., 0., 0.], [0., 2., 0.], [2., 0., 0.]).unwrap();
    let uncorrected = sheet(&turned, &[unit()], false);
    assert!(apply(&a, &uncorrected, Union).is_err());
    let b = sheet(&turned, &[unit()], true);
    for (first, second) in [(&a, &b), (&b, &a)] {
        assert_eq!(xy_area(&apply(first, second, Intersection).unwrap()), 2.);
        assert_eq!(xy_area(&apply(first, second, Union).unwrap()), 6.);
    }
}

#[test]
fn rescaled_degree_elevated_non_affine_sheet_uses_physical_uv_before_boolean() {
    let mut s = square();
    s.control_points[1][1][2] = 1.;
    let a = sheet(&s, &[rect(0., 0., 0.75, 1.)], false);
    let b = surface_edit::elevate(&s, Axis::U, 2).unwrap();
    let b = surface_edit::insert(&b, Axis::V, 0.5, 1).unwrap();
    let mut b = surface_edit::reverse(&b, Axis::U).unwrap();
    b.knots_u = vec![-2., -2., -2., 6., 6., 6.];
    b.knots_v = vec![10., 10., 12., 14., 14.];
    let region = rect(-2., 10., 2., 14.);
    let wrong = sheet(&b, std::slice::from_ref(&region), false);
    assert!(apply(&a, &wrong, Union).is_err());
    let b = sheet(&b, &[region], true);
    for (op, expected) in [(Intersection, 1.), (Union, 4.), (Difference, 2.)] {
        let out = apply(&a, &b, op).unwrap();
        assert_eq!(out.faces[0].surface, s);
        assert_eq!(xy_area(&out), expected);
    }
}

#[test]
fn disconnected_components_can_be_reused_and_then_merged() {
    let s = square();
    let a = sheet(&s, &[rect(0., 0., 0.25, 1.), rect(0.75, 0., 1., 1.)], false);
    let b = sheet(&s, &[rect(0.125, 0., 0.875, 1.)], false);
    let intersect = apply(&a, &b, Intersection).unwrap();
    assert_eq!(intersect.faces.len(), 2);
    assert_eq!(xy_area(&intersect), 1.);
    let joined = apply(&intersect, &b, Union).unwrap();
    assert_eq!(joined.faces.len(), 1);
    assert_eq!(xy_area(&joined), 3.);
    let empty = apply(&intersect, &b, Difference).unwrap();
    assert!(empty.faces.is_empty() && empty.edges.is_empty() && empty.bodies.is_empty());
}

#[test]
fn no_tolerance_weld_of_parallel_distinct_carriers() {
    let mut a = square();
    for p in a.control_points.iter_mut().flatten() {
        p[2] = 1.;
    }
    let mut b = a.clone();
    for p in b.control_points.iter_mut().flatten() {
        p[2] = 1_f64.next_up();
    }
    let a = sheet(&a, &[unit()], false);
    let b = sheet(&b, &[unit()], false);
    for op in [Intersection, Union, Difference] {
        assert_eq!(
            apply(&a, &b, op).unwrap_err().code,
            "BREP_SHEET_BOOLEAN_UNSUPPORTED"
        );
    }
}

#[test]
fn exact_winding_keeps_narrow_strips_and_large_translated_coordinates() {
    for (x, width) in [(0., 2_f64.powi(-35)), (2_f64.powi(43), 0.25)] {
        let a = rect(x, x, x + 1., x + 1.);
        let b = rect(x + width, x, x + 2., x + 1.);
        let out = boolean_uv_regions(
            &[a],
            &[b],
            UvBooleanOperation::Difference,
            SameSurfaceUvLimits::default(),
        )
        .unwrap();
        assert_eq!(out, vec![rect(x, x, x + width, x + 1.)]);
    }
}
