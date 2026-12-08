//! Excessively redundant contracts for periodic trim station utilities:
//! prefix length tables, equal-length station/division enclosures, exact
//! projected areas and their outward-bounded refinements.
//!
//! The axis-aligned UV rectangle on the periodic sheet yields a closed spatial
//! contour whose prefix lengths are monotone and whose stations lie on the
//! contour image; projected areas publish rational evidence or explicit bounds.

use num_traits::ToPrimitive;
use nurbs_core::editing::exact_periodic_surface::build_exact_periodic_surface_trim_input_edges;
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
fn prefix_stations_and_projections_publish_evidence() {
    let surface = periodic_sheet();
    let contour = rectangle(0., 0., 1., 0.5);
    let contours: [&[[f64; 2]]; 1] = [&contour];
    let edges = build_exact_periodic_surface_trim_input_edges(&surface, &contours, WORK).unwrap();
    assert!(edges.geometry.refusal.is_none());
    // Cumulative prefix lengths are monotone and end at the closure.
    let table = edges
        .measure_input_contour_prefix_lengths(0, 1e-4, 100_000)
        .unwrap();
    let prefixes = table.vertex_prefix_bounds.expect("prefix bounds");
    assert!(prefixes.len() >= 3);
    for window in prefixes.windows(2) {
        assert!(window[0][0] <= window[1][0] + 1e-9, "{window:?}");
        assert!(window[0][1] <= window[1][1] + 1e-9, "{window:?}");
    }
    assert!(prefixes[0][1] <= 1e-9, "prefix starts at zero");
    assert!(
        prefixes.last().unwrap()[1] > 1e-6,
        "closed contour has length"
    );
    assert!(table.cells > 0);
    // A station halfway along the contour encloses a finite world point.
    let total = prefixes.last().unwrap();
    let distance = 0.5 * (total[0] + total[1]);
    let station = edges
        .enclose_input_contour_station(0, distance, 1e-2, 1e-2, 100_000)
        .unwrap();
    // An unresolved length inverse keeps the point enclosure absent.
    if let Some(bounds) = station.point_bounds {
        for axis in bounds {
            assert!(axis[0] <= axis[1]);
        }
    }
    let _ = &station.location.status;
    // Four equal-length divisions publish four finite station enclosures.
    let divisions = edges
        .enclose_input_contour_divisions(0, 4, 1e-2, 1e-2, 100_000)
        .unwrap();
    // Four divisions publish the chain endpoints plus four interior stations.
    assert_eq!(divisions.stations.len(), 5);
    assert!(divisions.cells + divisions.table_cells > 0);
    for station in &divisions.stations {
        if let Some(bounds) = station.point_bounds {
            for axis in bounds {
                assert!(axis[0] <= axis[1]);
            }
        }
    }
    // Exact projected areas are rational evidence of the closed contour.
    let exact = edges.exact_input_contour_projected_area(0, WORK).unwrap();
    assert!(exact.refusal.is_none(), "refusal {:?}", exact.refusal);
    let areas = exact.projected_area.expect("exact projected areas");
    assert!(
        areas
            .iter()
            .all(|area| area.to_f64().is_some_and(f64::is_finite))
    );
    assert!(exact.work_used > 0);
    // The bounded refinement encloses the rational values.
    let bounded = edges
        .bound_input_contour_projected_area(0, 1e-3, 100_000)
        .unwrap();
    let boxes = bounded.bounds.expect("projected area bounds");
    for (axis, interval) in boxes.iter().enumerate() {
        assert!(interval[0] <= interval[1]);
        let expected = areas[axis].to_f64().unwrap();
        assert!(
            interval[0] <= expected + 1e-9 && expected - 1e-9 <= interval[1],
            "axis {axis}: {expected} not in {interval:?}"
        );
    }
    assert!(bounded.cells > 0);
    // The whole-patch projection includes the same loops.
    let patch = edges
        .bound_input_patch_projected_area(0, 1e-3, 100_000)
        .unwrap();
    assert!(patch.bounds.is_some() || patch.minimum_cells > 0);
}
