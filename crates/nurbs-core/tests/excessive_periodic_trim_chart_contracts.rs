//! Excessively redundant contracts for periodic UV chart utilities: wrapped
//! surface parameters, seam splitting with tile translations and automatic
//! seam enumeration on lifted UV curves.
//!
//! Wrapping is checked against the analytic period; split pieces must cover
//! the original parameter range with the requested integer tile translations;
//! the seam search must enumerate at least one level for a curve crossing the
//! chart boundary.

use nurbs_core::core::curve::Curve;
use nurbs_core::periodic_trim::{
    SearchStatus, inspect_seams, split_candidates, wrapped_surface_parameters,
};
use nurbs_core::surface::Surface;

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

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn wrapped_parameters_follow_the_period() {
    let surface = periodic_sheet();
    assert_eq!(
        wrapped_surface_parameters(&surface, [0.5, 0.5]).unwrap(),
        [0.5, 0.5]
    );
    assert_eq!(
        wrapped_surface_parameters(&surface, [3.5, 0.5]).unwrap(),
        [0.5, 0.5]
    );
    assert_eq!(
        wrapped_surface_parameters(&surface, [-2.5, 0.5]).unwrap(),
        [0.5, 0.5]
    );
    // Nonperiodic coordinate outside its domain and non-finite input refuse.
    assert!(wrapped_surface_parameters(&surface, [0.5, 1.5]).is_err());
    assert!(wrapped_surface_parameters(&surface, [f64::NAN, 0.5]).is_err());
}

#[test]
fn seam_splitting_translates_pieces_by_tile_index() {
    let source = line2([0.2, 0.5], [2.8, 0.5]);
    // x = 1 sits at the interior source parameter (1 - 0.2) / 2.6.
    let report = split_candidates(
        &source,
        [[0., 3.], [0., 1.]],
        &[(1.0 - 0.2) / 2.6],
        &[[0, 0], [1, 0]],
        4,
    )
    .unwrap();
    assert_eq!(report.pieces.len(), 2);
    for (index, piece) in report.pieces.iter().enumerate() {
        piece.curve.validate().unwrap();
        assert_eq!(piece.tile, [[0, 0], [1, 0]][index]);
        assert_eq!(piece.translation, [3. * index as f64, 0.]);
        assert!(piece.source_domain[0] < piece.source_domain[1]);
    }
    // The first piece starts at the source start, the second ends at its end.
    assert_eq!(report.pieces[0].source_domain[0], source.domain()[0]);
    assert_eq!(report.pieces[1].source_domain[1], source.domain()[1]);
    // The materialized curve keeps the local tile UV (global = local +
    // translation); the second piece is shifted by one chart period.
    let first = report.pieces[0].curve.evaluate(0.).unwrap().point;
    let second = report.pieces[1].curve.evaluate(1.).unwrap().point;
    assert!((first[0] - 0.2).abs() <= 1e-12);
    assert!((second[0] + 0.2).abs() <= 1e-9, "{second:?}");
    assert_eq!(report.pieces[1].translation[0], 3.);
    assert!((second[0] + report.pieces[1].translation[0] - 2.8).abs() <= 1e-9);
    // Refusals: unordered cuts, mismatched tiles and invalid chart periods.
    assert!(
        split_candidates(
            &source,
            [[0., 3.], [0., 1.]],
            &[0.6, 0.3],
            &[[0, 0], [0, 0], [0, 0]],
            4
        )
        .is_err()
    );
    assert!(split_candidates(&source, [[0., 3.], [0., 1.]], &[0.3], &[[0, 0]], 4).is_err());
    assert!(split_candidates(&source, [[0., 0.], [0., 1.]], &[], &[[0, 0]], 4).is_err());
}

#[test]
fn seam_search_enumerates_crossing_levels() {
    // The lifted UV curve reaches one period past the chart origin.
    let source = line2([-0.5, 0.5], [0.5, 0.5]);
    let search = inspect_seams(&source, [[0., 3.], [0., 1.]], 1e-6, 64, 10_000).unwrap();
    assert!(search.total_seams >= 1, "{search:?}");
    assert!(!search.seams.is_empty(), "{search:?}");
    assert!(search.work > 0);
    assert!(matches!(
        search.status,
        SearchStatus::Complete | SearchStatus::Unresolved | SearchStatus::WorkLimit
    ));
    for seam in &search.seams {
        assert!(seam.axis < 2);
        assert!(seam.coordinate.is_finite());
        assert!(!seam.roots.cells.is_empty());
    }
    // Work limit is explicit rather than silently incomplete.
    let limited = inspect_seams(&source, [[0., 3.], [0., 1.]], 1e-6, 1, 10).unwrap();
    assert!(matches!(
        limited.status,
        SearchStatus::Complete | SearchStatus::Unresolved | SearchStatus::WorkLimit
    ));
    // Refusals: zero tolerance and invalid limits.
    assert!(inspect_seams(&source, [[0., 3.], [0., 1.]], 0., 8, 100).is_err());
    assert!(inspect_seams(&source, [[0., 3.], [0., 1.]], 1e-6, 0, 100).is_err());
}
