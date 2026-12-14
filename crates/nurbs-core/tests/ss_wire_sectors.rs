use nurbs_core::ss_intersection as ss;
use nurbs_core::surface::Surface;
use num_traits::ToPrimitive;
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

/// Two circles that meet twice own four arc ends at each contact. Because a crossing
/// separates the contours, exactly one end of each contour lies inside the other, and
/// that pair of sides is what fixes the counterclockwise order without any tangent.
/// The atlas must report that order, keep the contours alternating, and agree with the
/// geometry: the end heading toward the other circle's centre is the inside one.
#[test]
fn crossing_arcs_rotate_alternately_around_every_shared_vertex() {
    let first = circle::wire();
    let second = contour([0.625, 0.5], 1.);
    let report = ss::certify_wire_crossings(&first, &second, Default::default()).unwrap();
    assert_eq!(report.crossings().len(), 2);
    let overlay = report.split().unwrap();
    let atlas = ss::CrossedSectorAtlas::certify(&overlay, Default::default()).unwrap();
    assert_eq!(atlas.sectors().len(), 2);
    for (crossing, record) in overlay.crossings().iter().enumerate() {
        let sectors = atlas.get(crossing).unwrap();
        assert_eq!(sectors.crossing(), crossing);
        let cyclic = sectors.cyclic();
        assert_eq!(cyclic.len(), 4);
        let apex = record.carrier_uv()[0].clone();
        let apex = (apex[0].to_f64().unwrap() + apex[1].to_f64().unwrap()) * 0.5;
        // One inside and one outside end per contour is transversality itself.
        for owner in 0..2 {
            let ends: Vec<_> = cyclic
                .iter()
                .filter(|end| end.contour() == owner)
                .collect();
            assert_eq!(ends.len(), 2);
            let inside = ends.iter().find(|end| end.inside_other()).unwrap();
            let outside = ends.iter().find(|end| !end.inside_other()).unwrap();
            assert_ne!(inside.piece(), outside.piece());
            assert_eq!(inside.winding().abs(), 1);
            assert_eq!(outside.winding(), 0);
            assert_eq!(
                ends.iter().filter(|end| end.inside_other()).count(),
                1,
                "crossing contours did not separate at their shared vertex"
            );
            assert_eq!(
                usize::min(inside.piece(), outside.piece()) + 1,
                usize::max(inside.piece(), outside.piece())
            );
            assert_ne!(inside.departing(), outside.departing());
            for end in ends {
                // The fixture separates the centres along u only, so the side an end
                // occupies is visible in the u position of its own enclosure.
                let bound = end.carrier_uv()[0].clone();
                let middle = (bound[0].to_f64().unwrap() + bound[1].to_f64().unwrap()) * 0.5;
                let east = middle > apex;
                assert_eq!(
                    end.inside_other(),
                    if end.contour() == 0 { east } else { !east },
                    "certified side contradicts the enclosure position"
                );
                // The claimed side must be the piece's own literal shared selector.
                let group = overlay
                    .contour(end.contour())
                    .iter()
                    .find(|pieces| pieces.source == record.edge(end.contour()))
                    .unwrap();
                let piece = &group.pieces[end.piece()];
                let at_start = piece
                    .start()
                    .point()
                    .same_selector(record.vertex());
                let at_end = piece.end().point().same_selector(record.vertex());
                assert_eq!(
                    at_start,
                    end.departing(),
                    "sector end lost the vertex side it reports"
                );
                assert_ne!(at_start, at_end, "one piece owns the vertex twice");
                assert_eq!(
                    group.vertices[end.piece() + usize::from(!end.departing())],
                    Some(crossing)
                );
            }
        }
        // Counterclockwise neighbours belong to opposite contours, and walking the
        // cycle returns to the start.
        for index in 0..4 {
            assert_ne!(cyclic[index].contour(), cyclic[(index + 1) % 4].contour());
            let here = &cyclic[index];
            let next = sectors
                .next_ccw(here.contour(), here.group(), here.piece())
                .unwrap();
            assert_eq!(next.contour(), cyclic[(index + 1) % 4].contour());
            assert_eq!(next.piece(), cyclic[(index + 1) % 4].piece());
            let back = sectors
                .next_cw(here.contour(), here.group(), here.piece())
                .unwrap();
            assert_eq!(back.piece(), cyclic[(index + 3) % 4].piece());
            assert_eq!(
                sectors.position(here.contour(), here.group(), here.piece()),
                Some(index),
            );
        }
        assert!(sectors.departing(0).is_some() && sectors.departing(1).is_some());
    }
    atlas.reverify().unwrap();
}

/// Internally tangent circles meet in one certified contact whose arcs never separate.
/// No arc region admits a witness that puts their ends on opposite sides, so the atlas
/// must refuse instead of inventing an order the enclosures do not support.
#[test]
fn tangent_contours_refuse_a_rotation_system_instead_of_inventing_one() {
    // Carrier-UV radii are exactly 0.3125 and 0.15625, so the centres sit one radius
    // apart and the contact is exact, not approximate.
    let first = contour([0.5, 0.5], 1.);
    let second = contour([0.656_25, 0.5], 0.5);
    let report = ss::certify_wire_crossings(&first, &second, Default::default()).unwrap();
    assert_eq!(report.crossings().len(), 1);
    let overlay = report.split().unwrap();
    let error = ss::CrossedSectorAtlas::certify(&overlay, Default::default())
        .err()
        .expect("a tangent contact must not receive a rotation system");
    assert!(
        error
            .message
            .starts_with("Crossing arc ends leave no certified rotation system: "),
        "tangent refusal came from elsewhere: {}",
        error.message
    );
    assert!(
        error.message.len() > "Crossing arc ends leave no certified rotation system: ".len(),
        "the refusal must name why the witness failed: {}",
        error.message
    );
}

/// Refinement budget is a refusal boundary, not a tolerance: a region that still
/// overlaps the other contour cannot name a side.
#[test]
fn starved_sector_budget_refuses_before_the_enclosure_separates_the_contours() {
    let first = circle::wire();
    let second = contour([0.625, 0.5], 1.);
    let overlay = ss::certify_wire_crossings(&first, &second, Default::default())
        .unwrap()
        .split()
        .unwrap();
    let roomy = ss::CrossedSectorAtlas::certify(&overlay, Default::default());
    assert!(roomy.is_ok());
    assert!(
        ss::CrossedSectorAtlas::certify(
            &overlay,
            ss::SsCrossingSectorLimits {
                max_refinements: 1,
                ..Default::default()
            },
        )
        .is_err(),
        "a single region halvings must not certify a rotation system"
    );
    assert!(
        ss::CrossedSectorAtlas::certify(
            &overlay,
            ss::SsCrossingSectorLimits {
                max_refinements: 0,
                ..Default::default()
            },
        )
        .is_err()
    );
}
