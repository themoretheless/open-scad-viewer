use num_rational::BigRational as Q;
use nurbs_core::ss_intersection as ss;
use nurbs_core::surface::Surface;
use std::sync::Arc;
#[path = "support/ss_root_circle.rs"]
mod circle;

fn plane(z: f64) -> Surface {
    Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., z], vec![0., 1., z]],
            vec![vec![1., 0., z], vec![1., 1., z]],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    }
}
fn contour(center: [f64; 2], scale: f64) -> ss::OriginalSsRootWire {
    circle::wire_circle_on(plane(0.), center, scale)
}
fn q(n: i64, d: i64) -> Q {
    Q::new(n.into(), d.into())
}
fn contains(window: &[Q; 2], value: &Q) -> bool {
    let (lo, hi) = if window[0] <= window[1] {
        (&window[0], &window[1])
    } else {
        (&window[1], &window[0])
    };
    lo <= value && value <= hi
}

/// Two equal circles on one carrier plane whose centres are 0.125 apart meet in
/// exactly two points. Both must be certified, own one shared selector on both
/// contours, and split both closed wires.
#[test]
fn offset_contours_certify_every_crossing_as_one_shared_vertex_and_split_both() {
    let first = circle::wire();
    let second = contour([0.625, 0.5], 1.);
    let report = ss::certify_wire_crossings(&first, &second, Default::default()).unwrap();
    assert_eq!(report.crossings().len(), 2);
    assert!(report.charts() > 0);
    let overlay = report.split().unwrap();
    assert_eq!(overlay.shared_vertices(), 2);
    assert_eq!(
        overlay
            .contour(0)
            .iter()
            .map(|e| e.pieces.len())
            .sum::<usize>(),
        first.edges().len() + 2
    );
    assert_eq!(
        overlay
            .contour(1)
            .iter()
            .map(|e| e.pieces.len())
            .sum::<usize>(),
        second.edges().len() + 2
    );
    for crossing in report.crossings() {
        // One literal selector owns the vertex on both contours.
        assert!(Arc::ptr_eq(crossing.vertex(), crossing.port(0).point()));
        assert!(Arc::ptr_eq(
            crossing.witness().point(),
            crossing.port(1).point()
        ));
        assert!(
            crossing
                .port(0)
                .point()
                .same_selector(crossing.port(1).point())
        );
        assert_eq!(
            crossing.port(1).kind(),
            ss::OriginalSsPortKind::OriginalThirdSurface
        );
        // The contact sits on the mirror line of the two equal circles.
        assert!(contains(&crossing.carrier_uv()[0], &q(9, 16)));
        crossing.reverify().unwrap();
    }
    // The two contacts lie on that mirror line, each on the opposite side of
    // the centre line, and on different source edges of both contours.
    let [low, high] = report.crossings() else {
        unreachable!("census is two contacts")
    };
    assert_ne!(low.edge(0), high.edge(0));
    assert_ne!(low.edge(1), high.edge(1));
    assert_eq!(low.carrier_uv()[0], high.carrier_uv()[0]);
    let (upper, lower) = if high.carrier_uv()[1][0] > q(1, 2) {
        (high, low)
    } else {
        (low, high)
    };
    assert!(upper.carrier_uv()[1][0] > q(1, 2) && upper.carrier_uv()[1][1] < q(1, 1));
    assert!(lower.carrier_uv()[1][0] > q(0, 1) && lower.carrier_uv()[1][1] < q(1, 2));
    for (contour, pieces) in [(0usize, overlay.contour(0)), (1, overlay.contour(1))] {
        for edge in pieces
            .iter()
            .filter(|edge| edge.vertices.iter().any(Option::is_some))
        {
            assert_eq!(
                edge.pieces.len(),
                edge.vertices.iter().filter(|v| v.is_some()).count() + 1
            );
            for slot in edge.vertices.iter().skip(1).take(edge.vertices.len() - 2) {
                let index = slot.unwrap();
                assert_eq!(report.crossings()[index].edge(contour), edge.source);
            }
        }
    }
    overlay.reverify().unwrap();
}

/// Circles that stay apart produce a completed census with no crossing, so the
/// empty result is itself the disjointness certificate.
#[test]
fn disjoint_contours_complete_their_census_without_a_single_crossing() {
    let first = contour([0.3, 0.5], 0.5);
    let second = contour([0.7, 0.5], 0.5);
    let report = ss::certify_wire_crossings(&first, &second, Default::default()).unwrap();
    assert!(report.crossings().is_empty());
    assert!(report.charts() >= first.edges().len());
    let overlay = report.split().unwrap();
    assert_eq!(overlay.shared_vertices(), 0);
    assert_eq!(overlay.contour(0).len(), first.edges().len());
    assert!(
        overlay
            .contour(0)
            .iter()
            .all(|e| e.pieces.len() == 1 && e.vertices.iter().all(Option::is_none))
    );
    overlay.reverify().unwrap();
}

/// Overlays are only defined for two distinct original pairs on one carrier.
/// Sharing both surfaces, sharing neither, and an exhausted chart budget stay
/// explicit refusals instead of a silent empty crossing list.
#[test]
fn ambiguous_pairs_and_exhausted_budgets_refuse_instead_of_claiming_disjointness() {
    let first = circle::wire();
    assert!(ss::certify_wire_crossings(&first, &first, Default::default()).is_err());
    let lifted = circle::wire_circle_on(plane(0.25), [0.5, 0.5], 1.);
    assert!(ss::certify_wire_crossings(&first, &lifted, Default::default()).is_err());
    assert!(
        ss::certify_wire_crossings(
            &first,
            &contour([0.625, 0.5], 1.),
            ss::SsWireCrossingLimits {
                max_charts: 1,
                ..Default::default()
            }
        )
        .is_err()
    );
}
