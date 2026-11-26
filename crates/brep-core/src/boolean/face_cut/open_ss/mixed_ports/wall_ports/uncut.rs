//! Regularized intersection on an uncut common supporting plane.
use super::*;
use nurbs_core::analysis::exact_affine_hull::{
    PlanarSurfaceProjection, SharedPlanarProjectionOutcome, project_coplanar_surfaces,
};

pub struct MixedUncutWall {
    pub source_face: usize,
    pub target_face: usize,
    pub retained: bool,
}

fn supporting_side(model: &Model, chart: &PlanarSurfaceProjection, face: usize) -> Result<bool> {
    let [x, y] = chart.retained_axes;
    let q = |x| Q::from_float(x).ok_or_else(|| invalid("Nonfinite supporting-plane coordinate"));
    let zero = Q::from_integer(0.into());
    let mut side = None;
    for (i, f) in model.faces.iter().enumerate() {
        let s = &f.surface;
        if s.control_points.len() != s.degree_u + 1
            || s.control_points[0].len() != s.degree_v + 1
            || s.weights.iter().flatten().any(|w| *w <= 0.)
        {
            return Err(unproven(
                "Uncut contact needs positive single-span carrier hulls",
            ));
        }
        let mut off = false;
        for p in s.control_points.iter().flatten() {
            let gap = q(p[chart.omitted_axis])?
                - (&chart.offset + &chart.slopes[0] * q(p[x])? + &chart.slopes[1] * q(p[y])?);
            if gap != zero {
                off = true;
                let positive = gap > zero;
                if side.replace(positive).is_some_and(|prev| prev != positive) {
                    return Err(unproven("Wall plane does not support the entire operand"));
                }
            }
        }
        if off == (i == face) {
            return Err(unproven("Wall needs a single face on its supporting plane"));
        }
    }
    side.ok_or_else(|| unproven("Wall operand lacks positive thickness"))
}

fn projected_rings(
    model: &Model,
    face: usize,
    axes: [usize; 2],
) -> Result<Vec<Vec<nurbs_core::curve::Curve>>> {
    let f = &model.faces[face];
    std::iter::once(f.outer)
        .chain(f.holes.iter().copied())
        .map(|w| {
            model.loops[w]
                .coedges
                .iter()
                .map(|c| {
                    if c.trim().is_some() {
                        return Err(unproven("Uncut wall needs full original edges"));
                    }
                    let mut edge = model.edges[c.edge].curve.clone();
                    if edge.weights.iter().any(|w| *w <= 0.) {
                        return Err(unproven("Wall rim needs positive weights"));
                    }
                    for p in &mut edge.control_points {
                        *p = vec![p[axes[0]], p[axes[1]]];
                    }
                    if c.reversed { edge.reverse() } else { Ok(edge) }
                })
                .collect()
        })
        .collect()
}

impl MixedWallCapAssembly<'_> {
    pub fn uncut_intersection_walls(&self, work_per_plane: u64) -> Result<Vec<MixedUncutWall>> {
        let known = [
            self.primary_face,
            self.opposite_ports[0].face,
            self.walls[0].target_face,
            self.walls[1].target_face,
        ];
        let mut walls = Vec::new();
        for (id, target_face) in self
            .target_model
            .faces
            .iter()
            .enumerate()
            .filter(|(i, _)| !known.contains(i))
        {
            let mut candidate = None;
            for (src, face) in self.source_model.faces.iter().enumerate() {
                let pair = [face.surface.clone(), target_face.surface.clone()];
                match project_coplanar_surfaces(&pair, work_per_plane)?.outcome {
                    SharedPlanarProjectionOutcome::Projected(charts) => {
                        if candidate.replace((src, charts)).is_some() {
                            return Err(unproven("Multiple coplanar source walls"));
                        }
                    }
                    SharedPlanarProjectionOutcome::ResourceLimit => {
                        return Err(unproven("Wall plane search exhausted"));
                    }
                    SharedPlanarProjectionOutcome::NotPlane(_) => {}
                }
            }
            let (src, charts) = candidate
                .ok_or_else(|| unproven("Remaining wall lacks a coplanar original face"))?;
            let chart = &charts[1];
            let source_side = supporting_side(self.source_model, chart, src)?;
            let target_side = supporting_side(self.target_model, chart, id)?;
            let bounds = [0, 1].map(|k| {
                chart
                    .surface
                    .control_points
                    .iter()
                    .flatten()
                    .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], p| {
                        [lo.min(p[k]), hi.max(p[k])]
                    })
            });
            let source = projected_rings(self.source_model, src, chart.retained_axes)?;
            for edge in source.iter().flatten() {
                if !(0..2).any(|k| {
                    edge.control_points.iter().all(|p| p[k] <= bounds[k][0])
                        || edge.control_points.iter().all(|p| p[k] >= bounds[k][1])
                }) {
                    return Err(unproven("Source rim may cut the remaining wall"));
                }
            }
            let target = projected_rings(self.target_model, id, chart.retained_axes)?;
            let witness = bounds.map(|[lo, hi]| lo * 0.5 + hi * 0.5);
            let inside = |rings: &[Vec<nurbs_core::curve::Curve>]| -> Result<bool> {
                let proof = crate::profile_certificate::certify_point_winding(rings, witness)?;
                Ok(proof
                    .windings
                    .iter()
                    .map(|w| w.unsigned_abs() % 2)
                    .sum::<u64>()
                    % 2
                    == 1)
            };
            if !inside(&target)? {
                return Err(unproven("No bounded wall interior witness"));
            }
            walls.push(MixedUncutWall {
                source_face: src,
                target_face: id,
                retained: source_side == target_side && inside(&source)?,
            });
        }
        Ok(walls)
    }
}
