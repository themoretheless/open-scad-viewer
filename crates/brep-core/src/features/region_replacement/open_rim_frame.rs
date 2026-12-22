//! Setback directions at both ends of an open edge on a closed shell.
use super::refused;
use crate::Model;
use nurbs_core::Result;

#[derive(Clone, Copy, Debug)]
pub struct RimSupport {
    pub face: usize,
    pub direction: [f64; 3],
    /// Parametric displacement per millimetre along the end edge.
    pub uv_per_mm: [f64; 2],
}

#[derive(Debug)]
pub struct OpenRimFrame {
    /// Closed shell shared by both supports and both end faces.
    pub shell: usize,
    pub supports: [RimSupport; 2],
    pub end_faces: [usize; 2],
}

/// The face closing each end of the rim: the only one that holds both of its end edges.
fn rim_end_faces(
    model: &Model,
    supports: &[RimSupport; 2],
    ends: &[Vec<usize>; 2],
) -> Result<[usize; 2]> {
    let mut end_faces = [0; 2];
    for (i, pair) in ends.iter().enumerate() {
        if pair.len() != 2 || pair[0] == pair[1] {
            return Err(refused("Ambiguous rim end"));
        }
        let mut faces = model.faces.iter().enumerate().filter(|(f, face)| {
            !supports.iter().any(|s| s.face == *f)
                && pair
                    .iter()
                    .all(|e| model.loops[face.outer].coedges.iter().any(|c| c.edge == *e))
        });
        end_faces[i] = faces
            .next()
            .ok_or_else(|| refused("Missing common end face"))?
            .0;
        if faces.next().is_some() {
            return Err(refused("Ambiguous end face"));
        }
    }
    if end_faces[0] == end_faces[1] {
        return Err(refused("Expected distinct end faces"));
    }
    Ok(end_faces)
}

pub fn open_rim_frame(model: &Model, rim: usize, setback: f64) -> Result<OpenRimFrame> {
    model.validate()?;
    let edge = model
        .edges
        .get(rim)
        .ok_or_else(|| refused("Missing selected edge"))?;
    if edge.vertices[0] == edge.vertices[1]
        || edge.degenerate
        || !setback.is_finite()
        || setback <= 0.
    {
        return Err(refused("Expected an open edge and a positive setback"));
    }
    let mut supports = [None; 2];
    let mut owner = None;
    let mut ends = [Vec::new(), Vec::new()];
    for (face_id, face) in model.faces.iter().enumerate() {
        if face
            .holes
            .iter()
            .any(|&l| model.loops[l].coedges.iter().any(|c| c.edge == rim))
        {
            return Err(refused("Selected edge belongs to an inner loop"));
        }
        let wire = &model.loops[face.outer].coedges;
        let Some(slot) = wire.iter().position(|c| c.edge == rim) else {
            continue;
        };
        if wire.len() < 3
            || wire.iter().filter(|c| c.edge == rim).count() != 1
            || wire[slot].trim().is_some()
        {
            return Err(refused("Expected a single full outer-boundary edge use"));
        }
        let mut side = None::<RimSupport>;
        for adj_slot in [
            (slot + wire.len() - 1) % wire.len(),
            (slot + 1) % wire.len(),
        ] {
            let co = &wire[adj_slot];
            let adjacent = &model.edges[co.edge];
            if adjacent.curve.degree != 1
                || adjacent.curve.control_points.len() != 2
                || co.trim().is_some()
                || co.pcurve.degree != 1
                || co.pcurve.control_points.len() != 2
            {
                return Err(refused(
                    "Expected straight end edges with linear parameter traces",
                ));
            }
            let endpoint = adjacent
                .vertices
                .iter()
                .position(|v| edge.vertices.contains(v))
                .ok_or_else(|| refused("Missing common end vertex"))?;
            let vertex = adjacent.vertices[endpoint];
            let end = usize::from(vertex == edge.vertices[1]);
            let a = model.vertices[vertex].point;
            let b = model.vertices[adjacent.vertices[1 - endpoint]].point;
            let delta: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
            let length = delta[0].hypot(delta[1]).hypot(delta[2]);
            if length <= setback || !length.is_finite() {
                return Err(refused("Setback reaches adjacent vertex"));
            }
            let j = endpoint ^ usize::from(co.reversed);
            let uv = &co.pcurve.control_points;
            let candidate = RimSupport {
                face: face_id,
                direction: delta.map(|x| x / length),
                uv_per_mm: std::array::from_fn(|i| (uv[1 - j][i] - uv[j][i]) / length),
            };
            if let Some(first) = side {
                if (0..3).any(|i| (first.direction[i] - candidate.direction[i]).abs() > 1e-10)
                    || (0..2).any(|i| (first.uv_per_mm[i] - candidate.uv_per_mm[i]).abs() > 1e-10)
                {
                    return Err(refused("End setbacks disagree across the selected edge"));
                }
            }
            side.get_or_insert(candidate);
            ends[end].push(co.edge);
        }
        let mut uses = model
            .shells
            .iter()
            .enumerate()
            .flat_map(|(shell_id, shell)| {
                shell
                    .faces
                    .iter()
                    .filter(move |f| f.face == face_id)
                    .map(move |f| (shell_id, shell.closed, f.reversed))
            });
        let (shell, true, reversed) = uses.next().ok_or_else(|| refused("Missing shell use"))?
        else {
            return Err(refused("Expected a closed shell"));
        };
        if uses.next().is_some() || owner.replace(shell).is_some_and(|s| s != shell) {
            return Err(refused("Expected one common shell"));
        }
        let index = usize::from(!(wire[slot].reversed ^ reversed));
        if supports[index]
            .replace(side.ok_or_else(|| refused("Missing end support"))?)
            .is_some()
        {
            return Err(refused("Conflicting rim orientations"));
        }
    }
    let [Some(first), Some(second)] = supports else {
        return Err(refused("Expected two incident supports"));
    };
    let supports = [first, second];
    let end_faces = rim_end_faces(model, &supports, &ends)?;
    let shell = owner.ok_or_else(|| refused("Missing rim shell"))?;
    for end in end_faces {
        let mut owners = model.shells.iter().enumerate().flat_map(|(index, shell)| {
            shell
                .faces
                .iter()
                .filter(move |use_| use_.face == end)
                .map(move |_| index)
        });
        if owners.next() != Some(shell) || owners.next().is_some() {
            return Err(refused("End face must belong uniquely to the rim shell"));
        }
    }
    Ok(OpenRimFrame {
        shell,
        supports,
        end_faces,
    })
}

/// A preview strip with whole-length contact proofs against both source faces.
/// Does not certify trimming, curvature magnitude or solid embedding.
pub fn open_rim_g2_strip(
    model: &Model,
    rim: usize,
    setback: f64,
) -> Result<(OpenRimFrame, nurbs_core::surface::Surface)> {
    open_rim_g2_strip_with_setbacks(model, rim, [setback; 2])
}

/// End setbacks in the selected edge's native traversal direction.
pub fn open_rim_g2_strip_with_setbacks(
    model: &Model,
    rim: usize,
    setbacks: [f64; 2],
) -> Result<(OpenRimFrame, nurbs_core::surface::Surface)> {
    use nurbs_core::{
        curve::Curve,
        surface::Axis,
        surface_g2_pcurves::{
            G2Budget, G2PcurveTolerance, PcurveSeam, inspect, inspect_extrusion_boundary,
        },
        surface_join::Decision,
    };
    if setbacks.iter().any(|s| !s.is_finite() || *s <= 0.) {
        return Err(refused("Expected two finite positive setbacks"));
    }
    let frame = open_rim_frame(model, rim, setbacks[0].max(setbacks[1]))?;
    let edge = &model.edges[rim].curve;
    let varying = setbacks[0] != setbacks[1];
    let elevated;
    let (spine, widths) = if varying && edge.weights.iter().any(|weight| *weight != edge.weights[0])
    {
        let (curve, widths) = rational_bezier_setbacks(edge, setbacks)?;
        elevated = curve;
        (&elevated, widths)
    } else if varying {
        // A B-spline reproduces its parameter with the Greville abscissae as
        // scalar controls. The resulting rail offset follows the same linear
        // law as the support trim, including across nonuniform knot spans.
        let [start, end] = edge.domain();
        let widths = (0..edge.control_points.len())
            .map(|i| {
                let t = edge.knots[i + 1..=i + edge.degree]
                    .iter()
                    .map(|knot| (knot - start) / (end - start))
                    .sum::<f64>()
                    / edge.degree as f64;
                (1. - t) * setbacks[0] + t * setbacks[1]
            })
            .collect();
        (edge, widths)
    } else {
        (edge, vec![setbacks[0]; edge.control_points.len()])
    };
    let strip = super::propose_nurbs_edge_transition(
        spine,
        &widths,
        frame.supports.map(|s| s.direction),
        0.214,
    )?
    .blend;
    let [a, b] = edge.domain();
    for (side, support) in frame.supports.iter().enumerate() {
        let face = &model.faces[support.face];
        let co = model.loops[face.outer]
            .coedges
            .iter()
            .find(|c| c.edge == rim)
            .ok_or_else(|| refused("Missing source edge use"))?;
        let mut trace = if co.reversed {
            co.pcurve.reverse()?
        } else {
            co.pcurve.clone()
        };
        if varying
            && (trace.degree != 1
                || trace.control_points.len() != 2
                || trace.weights[0] != trace.weights[1])
        {
            return Err(refused("Variable setbacks require linear support traces"));
        }
        for (i, point) in trace.control_points.iter_mut().enumerate() {
            let setback = if varying { setbacks[i] } else { setbacks[0] };
            for (v, delta) in point.iter_mut().zip(support.uv_per_mm) {
                *v += setback * delta;
            }
        }
        let u = side as f64;
        let boundary = strip.iso(Axis::U, u)?;
        let linear = Curve::from_polyline(vec![vec![u, a], vec![u, b]])?;
        // The extrusion certificate compares the original support with a V-boundary.
        // Transpose only the strip chart and its UV trace. Single patches have no
        // interior knot at which an additional continuity proof would be needed.
        if trace.degree == 1
            && face.surface.control_points.len() == face.surface.degree_u + 1
            && face.surface.control_points[0].len() == face.surface.degree_v + 1
            && edge.control_points.len() == edge.degree + 1
            && let Some(axis) = (0..3).find(|&axis| {
                support.direction[axis].abs() == 1.
                    && (0..3).all(|k| k == axis || support.direction[k] == 0.)
            })
        {
            let chart = nurbs_core::surface_edit::transpose(&strip)?;
            let chart_trace = Curve::from_polyline(vec![vec![a, u], vec![b, u]])?;
            let proof = inspect_extrusion_boundary(
                &boundary,
                [&trace, &chart_trace],
                [&face.surface, &chart],
                axis,
                [None, None],
                G2Budget {
                    tolerances: [1e-7, 1e-5, 1e-4],
                    max_cells: 512,
                    max_exact: 8192,
                },
            );
            if proof.is_ok_and(|r| {
                r.positions.proven
                    && r.regularity_proven
                    && r.pending == 0
                    && r.decision == Decision::WithinTolerance
            }) {
                continue;
            }
        }
        let proof = inspect(
            PcurveSeam {
                curve: &boundary,
                pcurves: [&linear, &trace],
                surfaces: [&strip, &face.surface],
                reversed: [false; 2],
            },
            G2PcurveTolerance {
                position: 1e-7,
                normal: 1e-5,
                curvature: 1e-4,
            },
            100_000,
            1_000_000,
        )?;
        if !proof.positions.proven || proof.geometric.decision != Decision::WithinTolerance {
            return Err(refused(
                "Could not verify G2 contact along the selected edge",
            ));
        }
    }
    Ok((frame, strip))
}

/// Elevate the homogeneous spine and multiply its denominator by the linear
/// setback polynomial in the same Bernstein basis. Simply interpolating the
/// widths at the original poles would vary the setback with the weight law.
fn rational_bezier_setbacks(
    edge: &nurbs_core::curve::Curve,
    setbacks: [f64; 2],
) -> Result<(nurbs_core::curve::Curve, Vec<f64>)> {
    let count = edge.control_points.len();
    if count != edge.degree + 1 {
        return super::rational_taper::multispan(edge, setbacks);
    }
    if edge.degree >= 8 || edge.periodic {
        return Err(refused(
            "Variable rational setback requires a single clamped span of degree at most seven",
        ));
    }
    let [a, b] = edge.domain();
    if !edge.knots[..count].iter().all(|k| *k == a) || !edge.knots[count..].iter().all(|k| *k == b)
    {
        return Err(refused("Expected clamped rational edge ends"));
    }
    let mut curve = edge.clone();
    curve.degree += 1;
    curve.knots.insert(0, a);
    curve.knots.push(b);
    curve.control_points.clear();
    curve.weights.clear();
    let mut widths = Vec::with_capacity(count + 1);
    for i in 0..=count {
        let prev = i.saturating_sub(1);
        let next = i.min(count - 1);
        let alpha = i as f64 / count as f64;
        let left = alpha * edge.weights[prev];
        let right = (1. - alpha) * edge.weights[next];
        let weight = left + right;
        let point = (0..3)
            .map(|axis| {
                (left * edge.control_points[prev][axis] + right * edge.control_points[next][axis])
                    / weight
            })
            .collect();
        curve.weights.push(weight);
        curve.control_points.push(point);
        widths.push((left * setbacks[1] + right * setbacks[0]) / weight);
    }
    curve.validate()?;
    Ok((curve, widths))
}

#[cfg(test)]
mod rational_setback_tests {
    use super::rational_bezier_setbacks;
    use nurbs_core::curve::Curve;

    #[test]
    fn unequal_weights_preserve_the_original_spine_and_linear_setback_clock() {
        let edge = Curve {
            degree: 3,
            knots: vec![2., 2., 2., 2., 6., 6., 6., 6.],
            weights: vec![1., 0.875, 1.125, 1.],
            control_points: vec![
                vec![16., 0., 0.],
                vec![18., 0., 8.],
                vec![16., 2., 16.],
                vec![16., 0., 24.],
            ],
            periodic: false,
        };
        let mut multispan = edge.clone();
        multispan.knots.insert(4, 3.5);
        multispan.weights.insert(3, 0.9375);
        multispan.control_points.insert(3, vec![17., 1., 20.]);
        for edge in [edge, multispan] {
            check_law(&edge);
        }
    }

    fn check_law(edge: &Curve) {
        for widths in [[1., 1.5], [1.5, 1.]] {
            let (elevated, offsets) = rational_bezier_setbacks(edge, widths).unwrap();
            let mut rail = elevated.clone();
            for (point, offset) in rail.control_points.iter_mut().zip(offsets) {
                point[1] += offset;
            }
            for i in 0..=32 {
                let t = i as f64 / 32.;
                let at = 2. + 4. * t;
                let source = edge.evaluate(at).unwrap().point;
                let actual = rail.evaluate(at).unwrap().point;
                let expected = (1. - t) * widths[0] + t * widths[1];
                for axis in 0..3 {
                    let offset = if axis == 1 { expected } else { 0. };
                    assert!((actual[axis] - source[axis] - offset).abs() < 1e-12);
                }
            }
        }
    }
}
