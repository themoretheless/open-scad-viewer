//! Transfer the exact graph topology into the ordinary, tolerance-checked B-rep.
use super::*;
use num_traits::ToPrimitive;
use nurbs_core::curve::Curve;

fn stored(q: &Q) -> Result<f64> {
    q.to_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| Error::new("BREP_GRAPH_STEP_CANDIDATE", "Coordinate cannot be stored"))
}

fn bernstein<const DIM: usize>(points: &[[Q; DIM]]) -> Result<Curve> {
    let count = points.len();
    let control_points = points
        .iter()
        .map(|point| point.iter().map(stored).collect::<Result<Vec<_>>>())
        .collect::<Result<Vec<_>>>()?;
    Ok(Curve {
        degree: count - 1,
        knots: [vec![0.; count], vec![1.; count]].concat(),
        control_points,
        weights: vec![1.; count],
        periodic: false,
    })
}

impl NativeVolume {
    /// Rebuild an exchange candidate from actual owned trims and edge pieces.
    /// Binary64 storage and B-rep validation do not carry the exact proof over
    /// to a STEP reader. The exporter and reimport must qualify separately.
    pub fn step_candidate(&self, budget: &mut Budget) -> Result<crate::Model> {
        let source = self.topology();
        let mut result = crate::Model::empty(source.tolerance_mm)?;
        for vertex in &source.vertices {
            let [x, y, z] = &vertex.point;
            result.vertices.push(crate::Vertex {
                point: [stored(x)?, stored(y)?, stored(z)?],
            });
        }
        for edge in &source.edges {
            result.edges.push(crate::Edge {
                vertices: edge.vertices,
                degenerate: edge.degenerate,
                curve: bernstein(edge.curve.points())?,
            });
        }
        for face in &source.faces {
            let surface = match &face.surface {
                FaceGeometry::Transition(patch) => patch.preview(budget)?.0,
                FaceGeometry::Retained(region) => region.source().clone(),
                FaceGeometry::Imported(original) => original.source().clone(),
            };
            require(
                face.holes.is_empty(),
                "Unexpected hole in the certified graph shell",
            )?;
            let mut coedges = Vec::new();
            for coedge in &source.loops[face.outer].coedges {
                let pcurve = match (&face.surface, &coedge.pcurve) {
                    (FaceGeometry::Transition(_), FaceUseGeometry::Transition(line)) => {
                        bernstein(line.points())?
                    }
                    (FaceGeometry::Retained(region), FaceUseGeometry::Retained(index)) => {
                        let (use_, reversed) = &region.uses()[*index];
                        let mut curve = bernstein(use_.uv_points())?;
                        if *reversed {
                            curve.control_points.reverse();
                            curve.weights.reverse();
                        }
                        curve
                    }
                    (FaceGeometry::Imported(original), FaceUseGeometry::Imported(index)) => {
                        bernstein(&original.uses[*index].uv)?
                    }
                    _ => {
                        return Err(Error::new(
                            "BREP_GRAPH_STEP_CANDIDATE",
                            "Face use has no matching carrier",
                        ));
                    }
                };
                pcurve.validate()?;
                coedges.push(crate::Coedge::new(coedge.edge, coedge.reversed, pcurve));
            }
            let outer = result.loops.len();
            result.loops.push(crate::Loop { coedges });
            result.faces.push(crate::Face {
                surface,
                outer,
                holes: Vec::new(),
            });
        }
        result.shells = source.shells.clone();
        result.bodies = source.bodies.clone();
        result.rebuild_topology_ids();
        result.validate()?;
        Ok(result)
    }
}
