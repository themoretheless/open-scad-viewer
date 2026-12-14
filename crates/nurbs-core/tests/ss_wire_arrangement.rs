use nurbs_core::ss_intersection as ss;
use nurbs_core::surface::Surface;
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

/// Two overlapping circles cut the carrier chart into exactly four regions: neither,
/// each alone, and the lens. The arrangement must find all four, prove each region's
/// inside/outside pair from two independent exact facts, keep the crossing vertices
/// shared between both contours, and reuse every arc fragment on exactly one side of
/// each of its two regions.
#[test]
fn crossed_contours_decompose_into_regions_with_exact_side_pairs() {
    let first = circle::wire();
    let second = contour([0.625, 0.5], 1.);
    let overlay = ss::certify_wire_crossings(&first, &second, Default::default())
        .unwrap()
        .split()
        .unwrap();
    let arrangement = ss::CrossedFaceArrangement::certify(&overlay, Default::default()).unwrap();
    assert_eq!(arrangement.cells().len(), overlay.crossings().len() + 2);
    let mut signatures: Vec<[bool; 2]> = arrangement
        .cells()
        .iter()
        .map(|cell| *cell.signature())
        .collect();
    signatures.sort();
    assert_eq!(
        signatures,
        vec![[false, false], [false, true], [true, false], [true, true]],
        "crossed circles must yield all four region pairs"
    );
    assert_eq!(
        arrangement.orientation(0),
        arrangement.orientation(1),
        "both contours are built the same way"
    );
    let mut touched = vec![0usize; arrangement.node_count()];
    let mut arcs = 0;
    for cell in arrangement.cells() {
        // Each region keeps its interior to the left of a counterclockwise boundary.
        for (index, arc) in cell.arcs().iter().enumerate() {
            arcs += 1;
            touched[arc.to()] += 1;
            let next = &cell.arcs()[(index + 1) % cell.arcs().len()];
            assert_eq!(arc.to(), next.from(), "region boundary is not a closed chain");
            let edge = arrangement.edge(arc);
            let side = if arc.reversed() {
                edge.end().point()
            } else {
                edge.start().point()
            };
            assert!(
                side.same_selector(arrangement.node(arc.from()).unwrap().point()),
                "region arc lost its own endpoint lineage"
            );
        }
        // Every region of two crossing contours is bounded by both of them, and each
        // boundary turns through a crossing, because plain corners only continue a contour.
        for contour in 0..2 {
            assert!(
                cell.arcs().iter().any(|arc| arc.contour() == contour),
                "region ignores contour {contour}"
            );
        }
        assert!(
            cell.arcs()
                .iter()
                .any(|arc| arrangement.node(arc.to()).unwrap().crossing().is_some()),
            "region boundary never turns at a crossing"
        );
        let at = arrangement
            .cell_for_signature(cell.signature())
            .unwrap();
        assert!(
            arrangement.cells()[..at]
                .iter()
                .all(|other| other.signature() != cell.signature()),
            "region pairs must name one region each"
        );
    }
    assert_eq!(arcs, arrangement.arcs().len(), "an arc lost its second side");
    for (id, node) in arrangement.nodes().iter().enumerate() {
        if node.crossing().is_some() {
            assert_eq!(touched[id], 4, "a crossing corners four regions");
        }
    }
    arrangement.reverify().unwrap();
}

/// A single certified contact is not a crossed pair: with one vertex the census cannot
/// even alternate, so the arrangement refuses instead of inventing regions.
#[test]
fn uncrossed_contact_refuses_a_joint_arrangement() {
    let first = contour([0.5, 0.5], 1.);
    let second = contour([0.656_25, 0.5], 0.5);
    let overlay = ss::certify_wire_crossings(&first, &second, Default::default())
        .unwrap()
        .split()
        .unwrap();
    let error = match ss::CrossedFaceArrangement::certify(&overlay, Default::default()) {
        Ok(_) => panic!("a tangent contact must not receive regions"),
        Err(error) => error,
    };
    assert!(
        error.message.contains("rotation system")
            || error.message.contains("even crossing census"),
        "refusal came from elsewhere: {}",
        error.message
    );
}

/// Two circles that miss each other have no shared vertex at all, so the joint walk has
/// nothing to alternate and must refuse rather than treat nesting as a crossing.
#[test]
fn disjoint_contours_refuse_a_joint_arrangement() {
    // Radius is exactly 0.3125 times the scale, so the 0.4 centre gap strictly exceeds
    // the 0.390625 radius sum while both circles stay inside the unit chart.
    let first = contour([0.5, 0.5], 1.);
    let second = contour([0.9, 0.5], 0.25);
    let report = ss::certify_wire_crossings(&first, &second, Default::default()).unwrap();
    assert_eq!(report.crossings().len(), 0);
    let overlay = report.split().unwrap();
    assert!(ss::CrossedFaceArrangement::certify(&overlay, Default::default()).is_err());
}
