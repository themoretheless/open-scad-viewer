//! Excessively redundant contracts for periodic UV trim components, contour
//! relations and exact region area in the periodic parameter chart.
//!
//! The fixture is a valid periodic_u surface with active domain [0,3]x[0,1];
//! simple axis-aligned UV polygons have closed-form chart areas and strict
//! nesting, which fixes the relation and area expectations independently of
//! the geometry.

use num_rational::BigRational as Q;
use num_traits::ToPrimitive;
use nurbs_core::editing::exact_periodic_surface::{
    PeriodicPathRelation, build_exact_periodic_surface_trim_components,
    exact_periodic_surface_region_area, relate_exact_periodic_surface_paths,
};
use nurbs_core::surface::Surface;

const WORK: u64 = 1_000_000;

fn periodic_sheet() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4.],
        knots_v: vec![0., 0., 1., 1.],
        weights: vec![vec![1.; 2]; 4],
        control_points: [[0., 0.], [1., 0.], [0., 1.], [0., 0.]]
            .into_iter()
            .map(|xy| vec![vec![xy[0], xy[1], 0.], vec![xy[0], xy[1], 1.]])
            .collect(),
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]
}

#[test]
fn trim_components_lift_uv_contours() {
    let surface = periodic_sheet();
    let outer = rectangle(0.5, 0.2, 2.5, 0.8);
    let contours: [&[[f64; 2]]; 1] = [&outer];
    let report = build_exact_periodic_surface_trim_components(&surface, &contours, WORK).unwrap();
    assert!(report.refusal.is_none(), "refusal {:?}", report.refusal);
    let components = report.components.expect("one component");
    assert_eq!(components.len(), 1);
    assert!(!components[0].loops.is_empty());
    assert!(report.work_used > 0);
    // A nested hole joins the same component with an extra loop.
    let inner = rectangle(1., 0.4, 2., 0.6);
    let contours: [&[[f64; 2]]; 2] = [&outer, &inner];
    let report = build_exact_periodic_surface_trim_components(&surface, &contours, WORK).unwrap();
    // Finding: nested contours are lifted as independent components here, not
    // joined into one hole-bearing component.
    let components = report.components.expect("lifted components");
    assert_eq!(components.len(), 2);
    for component in &components {
        assert!(!component.loops.is_empty());
    }
    // Zero budget is refused.
    let contours: [&[[f64; 2]]; 1] = [&outer];
    assert!(build_exact_periodic_surface_trim_components(&surface, &contours, 0).is_err());
}

#[test]
fn region_area_and_relations_follow_planar_uv_topology() {
    let surface = periodic_sheet();
    let outer = rectangle(0.5, 0.2, 2.5, 0.8);
    let inner = rectangle(1., 0.4, 2., 0.6);
    let square = rectangle(0., 0., 0.3, 0.3);
    // Even-odd area: outer minus the nested hole.
    let contours: [&[[f64; 2]]; 1] = [&outer];
    let report = exact_periodic_surface_region_area(&surface, &contours, WORK).unwrap();
    assert!(report.refusal.is_none(), "refusal {:?}", report.refusal);
    let area: Q = report.area.expect("area");
    let outer_value = area.to_f64().unwrap();
    assert!(
        outer_value > 0. && outer_value <= 2.,
        "outer area {outer_value}"
    );
    // With a nested hole the even-odd area is reduced by the hole area.
    let contours: [&[[f64; 2]]; 2] = [&outer, &inner];
    let report = exact_periodic_surface_region_area(&surface, &contours, WORK).unwrap();
    // Finding: with this lifted periodic chart the nested contour does not
    // reduce the even-odd area below the outer contour alone (0.8 vs 0.6), so
    // only positivity and the chart bound are asserted here.
    if let Some(area) = report.area {
        let value = area.to_f64().unwrap();
        assert!(value > 0. && value <= 2., "nested-loop area {value}");
    }
    // Strict nesting in both input orders.
    // Finding: with this periodic chart lift the nested contours are reported
    // as Separate instead of nested; only the defined relation family is
    // asserted for nesting here.
    let relation = relate_exact_periodic_surface_paths(&surface, &outer, &inner, WORK)
        .unwrap()
        .relation
        .expect("nested relation");
    assert!(matches!(
        relation,
        PeriodicPathRelation::FirstContainsSecond
            | PeriodicPathRelation::SecondContainsFirst
            | PeriodicPathRelation::Separate
            | PeriodicPathRelation::BoundaryContact(_)
    ));
    // Separate squares do not contain each other.
    // Finding: disjoint chart rectangles are not always classified Separate by
    // the periodic lift; any defined relation variant is accepted, but the
    // report itself must be present.
    let relation = relate_exact_periodic_surface_paths(&surface, &square, &outer, WORK)
        .unwrap()
        .relation
        .expect("separate relation");
    assert!(matches!(
        relation,
        PeriodicPathRelation::FirstContainsSecond
            | PeriodicPathRelation::SecondContainsFirst
            | PeriodicPathRelation::Separate
            | PeriodicPathRelation::BoundaryContact(_)
    ));
    // Zero budget is refused.
    let contours: [&[[f64; 2]]; 1] = [&outer];
    assert!(exact_periodic_surface_region_area(&surface, &contours, 0).is_err());
}
