//! Select through-cut wall regions using the bounded source face.
use super::*;

pub(super) fn classify(
    source: &Model,
    plane: &MixedPortPlane,
    target: &Model,
    stations: &MixedWallIntervals,
    loops: &[Vec<WallEdgeUse>; 2],
) -> Result<[bool; 2]> {
    let [i, j] = plane.charts[0].retained_axes;
    let source_face = &source.faces[plane.ports[0].face];
    let target_face = &target.faces[plane.ports[1].face];
    let bounds = [i, j].map(|axis| {
        target_face
            .surface
            .control_points
            .iter()
            .flatten()
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], p| {
                [a.min(p[axis]), b.max(p[axis])]
            })
    });
    if target_face
        .surface
        .weights
        .iter()
        .flatten()
        .any(|w| *w <= 0.)
    {
        return Err(unproven("Wall envelope requires positive target weights"));
    }
    let mut rings = Vec::new();
    for wire in std::iter::once(source_face.outer).chain(source_face.holes.iter().copied()) {
        let mut ring = Vec::new();
        for c in &source.loops[wire].coedges {
            let mut curve = source.edges[c.edge].curve.clone();
            if c.trim().is_some() || curve.weights.iter().any(|w| *w <= 0.) {
                return Err(unproven(
                    "Wall material needs full positive-weight source edges",
                ));
            }
            // A projected planar face interior is open in both retained coordinates.
            // Thus an edge on or beyond a supporting box line cannot enter it.
            if c.edge != plane.ports[0].edge
                && ![i, j].iter().enumerate().any(|(k, &axis)| {
                    curve.control_points.iter().all(|p| p[axis] <= bounds[k][0])
                        || curve.control_points.iter().all(|p| p[axis] >= bounds[k][1])
                })
            {
                return Err(unproven("Another source rim needs a wall partition"));
            }
            for p in &mut curve.control_points {
                *p = vec![p[i], p[j]];
            }
            ring.push(if c.reversed { curve.reverse()? } else { curve });
        }
        rings.push(ring);
    }
    let classify_walk = |walk: &[WallEdgeUse]| -> Result<bool> {
        // The first target fragment starts at a transverse crossing and ends
        // at an original vertex. Its open interior is on the selected side.
        let edge_use = &walk[0];
        let WallNode::Crossing(id) = edge_use.nodes[0] else {
            return Err(unproven("Missing wall witness station"));
        };
        let curve = &target.edges[edge_use.edge].curve;
        if curve.degree != 1
            || curve.control_points.len() != 2
            || curve.weights[0] != curve.weights[1]
            || curve.periodic
            || curve.knots
                != [
                    curve.domain()[0],
                    curve.domain()[0],
                    curve.domain()[1],
                    curve.domain()[1],
                ]
        {
            return Err(unproven(
                "Wall membership witness needs an affine target span",
            ));
        }
        let rat = |x| Q::from_float(x).ok_or_else(|| invalid("Nonfinite wall witness"));
        let [a, b] = curve.domain().map(rat);
        let (a, b) = (a?, b?);
        let range = stations.crossings[id].parameters[1];
        let t = if edge_use.reversed {
            (&a + rat(range[0])?) / Q::from_integer(2.into())
        } else {
            (&b + rat(range[1])?) / Q::from_integer(2.into())
        };
        let fraction = (t - &a) / (&b - &a);
        let point = |k| -> Result<[String; 2]> {
            let start = rat(curve.control_points[0][k])?;
            let end = rat(curve.control_points[1][k])?;
            let value = &start + &fraction * (end - &start);
            Ok([value.numer().to_string(), value.denom().to_string()])
        };
        let proof = crate::profile_certificate::certify_rational_point_winding(
            &rings,
            [point(i)?, point(j)?],
        )?;
        Ok(proof
            .windings
            .iter()
            .map(|w| w.unsigned_abs() % 2)
            .sum::<u64>()
            % 2
            == 1)
    };
    let inside = [classify_walk(&loops[0])?, classify_walk(&loops[1])?];
    if inside[0] == inside[1] {
        return Err(unproven("Wall regions lack opposite source membership"));
    }
    Ok(inside)
}
