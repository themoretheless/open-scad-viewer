use super::*;

fn surface() -> Surface {
    nurbs_core::patches::bezier(
        vec![
            vec![vec![2., 3., 5.], vec![2., 7., 5.]],
            vec![vec![10., 3., 5.], vec![10., 7., 7.]],
        ],
        None,
    )
    .unwrap()
}
fn emit_curve(w: &mut Writer, points: Vec<Vec<f64>>, dim: usize) -> usize {
    let c = Curve::from_polyline(points).unwrap();
    w.emit(126, curve_values(&c, dim).unwrap())
}

fn boundary(
    w: &mut Writer,
    s: &Surface,
    geometry: usize,
    kind: usize,
    inner: bool,
    split: bool,
) -> usize {
    let (a, b) = if inner { (0.25, 0.75) } else { (0., 1.) };
    let mut corners = [[a, a], [b, a], [b, b], [a, b]];
    if inner {
        corners.reverse();
    }
    let mut parameters = vec![141, kind, if kind == 0 { 1 } else { 3 }, geometry, 4];
    for i in 0..4 {
        let (start, stop) = (corners[i], corners[(i + 1) % 4]);
        let mut xyz = [start, stop]
            .map(|[u, v]| s.evaluate(u, v).unwrap().point.to_vec())
            .to_vec();
        let sense = if i % 2 == 0 {
            1
        } else {
            xyz.reverse();
            2
        };
        let edge = emit_curve(w, xyz, 3);
        parameters.extend([edge, sense]);
        if kind == 0 {
            parameters.push(0);
            continue;
        }
        if i == 0 && split {
            let mid = vec![(start[0] + stop[0]) / 2., (start[1] + stop[1]) / 2.];
            parameters.extend([
                2,
                emit_curve(w, vec![start.to_vec(), mid.clone()], 2),
                emit_curve(w, vec![mid, stop.to_vec()], 2),
            ]);
        } else {
            parameters.extend([1, emit_curve(w, vec![start.to_vec(), stop.to_vec()], 2)]);
        }
    }
    w.emit(141, parameters.into_iter().map(|n| n.to_string()).collect())
}
fn fixture(kind: usize, split: bool, shell: bool) -> (String, usize, usize) {
    let s = surface();
    let mut w = Writer::new();
    let geom = w.emit(128, surface_values(&s).unwrap());
    let outer = boundary(&mut w, &s, geom, kind, false, split);
    let inner = boundary(&mut w, &s, geom, kind, true, false);
    // Hole before outer. Neither DE order nor boundary list order controls material roles.
    let face = w.emit(
        143,
        [143, kind, geom, 2, inner, outer]
            .map(|n| n.to_string())
            .to_vec(),
    );
    if shell {
        let id = w.emit(514, [514, 1, face, 1].map(|n| n.to_string()).to_vec());
        w.entities[(id - 1) / 2].form = 2;
    }
    (render(w).unwrap(), outer, face)
}
#[test]
fn standard_boundary_141_both_modes_hole_first_and_explicit_shell_ownership() {
    for (kind, split) in [(0, false), (1, false), (1, true)] {
        for shell in [false, true] {
            let (text, _, _) = fixture(kind, split, shell);
            let (model, _, _) =
                import_iges_v2(&text).unwrap_or_else(|e| panic!("{kind} {split} {shell} {e:?}"));
            assert_eq!(
                (
                    model.vertices.len(),
                    model.edges.len(),
                    model.loops.len(),
                    model.faces.len()
                ),
                (8, 8, 2, 1)
            );
            assert_eq!(model.faces[0].outer, 1);
            assert_eq!(model.faces[0].holes, vec![0]);
            assert_eq!(model.faces[0].surface, surface());
            assert_eq!(model.shells.len(), 1);
            assert!(!model.shells[0].closed);
            assert!(model.bodies.is_empty());
            model.validate_continuous(100_000).unwrap();
            let exported = export_iges_v2(&model).unwrap().0;
            let round = import_iges_v2(&exported).unwrap().0;
            assert_eq!(round.faces[0].holes.len(), 1);
            assert_eq!(round.validate().unwrap().boundary_edge_count, 8);
        }
    }
}
#[test]
fn boundary_141_rejects_mismatched_sense_type_domain_wrong_count_or_dangling_owners() {
    let (text, outer, face) = fixture(1, false, false);
    for (de, field, value) in [
        (outer, 1, 0),
        (outer, 2, 9),
        (outer, 3, 3),
        (outer, 4, 9999),
        (outer, 5, 0),
        (outer, 6, 2),
        (outer, 6, 3),
        (outer, 7, 9999),
        (outer, 8, 9999),
        (face, 1, 0),
        (face, 2, 5),
        (face, 4, outer),
    ] {
        let broken = rewire_reference(&text, de, field, value);
        assert!(
            import_iges_v2(&broken).is_err(),
            "Accepted {de} field {field}={value}"
        );
    }
}

#[test]
fn closed_141_single_edge_keeps_only_the_original_boundary() {
    let mut w = Writer::new();
    let s = surface();
    let geom = w.emit(128, surface_values(&s).unwrap());
    let corners = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let xyz = emit_curve(
        &mut w,
        corners
            .map(|[x, y]| s.evaluate(x, y).unwrap().point.to_vec())
            .to_vec(),
        3,
    );
    let uv = emit_curve(&mut w, corners.map(|p| p.to_vec()).to_vec(), 2);
    let b = w.emit(
        141,
        [141, 1, 3, geom, 1, xyz, 1, 1, uv]
            .map(|n| n.to_string())
            .to_vec(),
    );
    w.emit(143, [143, 1, geom, 1, b].map(|n| n.to_string()).to_vec());
    let m = import_iges_v2(&render(w).unwrap()).unwrap().0;
    assert_eq!(m.edges.len(), 1);
    assert_eq!(m.loops[0].coedges.len(), 1);
    m.validate_continuous(100_000).unwrap();
}

#[test]
fn midspan_disagreement_hidden_between_all_nine_old_probes_is_rejected() {
    let s = surface();
    let uv = Curve::from_polyline(vec![vec![0., 0.], vec![1., 0.]]).unwrap();
    let mut curve = Curve::from_polyline(
        (0..=16)
            .map(|i| s.evaluate(i as f64 / 16., 0.).unwrap().point.to_vec())
            .collect(),
    )
    .unwrap();
    let mut work = 0;
    let mut e = Edge {
        degenerate: false,
        curve: curve.clone(),
        vertices: [0, 1],
    };
    verify_correspondence(&e, &uv, &s, false, &mut work).unwrap();
    curve.control_points[1][2] += 0.1;
    e.curve = curve;
    for i in 0..=8 {
        let u = i as f64 / 8.;
        assert_eq!(
            e.curve.evaluate(u * 16.).unwrap().point,
            s.evaluate(u, 0.).unwrap().point
        );
    }
    assert!(verify_correspondence(&e, &uv, &s, false, &mut work).is_err());
    work = MAX_GRAPH_WORK;
    assert!(verify_correspondence(&e, &uv, &s, true, &mut work).is_err());
}
