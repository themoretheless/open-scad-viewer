//! A cone around the axis cuts a thread patch along a straight line of its parameters: the radius and the
//! height of a patch are both affine in them.
use super::*;

/// The cone r = `radius` + `slope` * (z - `level`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cone {
    pub level: f64,
    pub radius: f64,
    pub slope: f64,
}

impl Cone {
    /// Height at which the cone has this radius.
    pub fn height(&self, radius: f64) -> f64 {
        self.level + (radius - self.radius) / self.slope
    }
}

/// What ends the thread at its lower or upper side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bound {
    /// The plane at this Z.
    Plane(f64),
    /// The part of the thread between the cone and the other bound stays. `level` is where the cone ends.
    Cone(Cone),
}

/// Radii of the profile corners of an internal or external thread, in the order of its segments.
fn profile(source: &Patches) -> [f64; 6] {
    let (c, r) = (source.crest_radius, source.root_radius);
    [c, c, r, r, c, c]
}

/// The patches between two bounds. A cone cut must pass every corner of a patch by `clearance` in Z.
pub fn trim_bounded_candidates(spec: Spec, bounds: [Bound; 2], clearance: f64, axial_tolerance: f64) -> Result<TrimCandidates> {
    let valid = |bound: &Bound| match bound {
        Bound::Plane(z) => z.is_finite(),
        Bound::Cone(c) => [c.level, c.radius, c.slope].iter().all(|x| x.is_finite()) && c.radius > 0. && c.slope != 0.,
    };
    check(
        bounds.iter().all(valid) && clearance.is_finite() && clearance > 0.,
        "Thread cone needs a finite level, a positive radius and a slope",
    )?;
    let source = patches(spec)?;
    let radii = profile(&source);
    let lead = source.lead;
    // The plane beyond a cone only leaves out patches that the cone removes as a whole.
    let plane = |bound: &Bound, away: f64| match bound {
        Bound::Plane(z) => *z,
        Bound::Cone(cone) => cone.level + away,
    };
    let planes = [plane(&bounds[0], -lead), plane(&bounds[1], lead)];
    let mut trims = trim_patch_candidates(source.patches, lead, planes, axial_tolerance)?;
    for (bound, side) in bounds.iter().zip([1., -1.]) {
        if let Bound::Cone(cone) = bound {
            cut(&mut trims, *cone, side, &radii, clearance)?;
        }
    }
    Ok(trims)
}

/// Keep the part of every patch above the cone, or below it when `side` is -1.
fn cut(trims: &mut TrimCandidates, cone: Cone, side: f64, radii: &[f64; 6], clearance: f64) -> Result<()> {
    let mut kept = Vec::with_capacity(trims.candidates.len());
    for mut candidate in std::mem::take(&mut trims.candidates) {
        let [gamma, alpha, beta] = candidate.affine_z_coefficients;
        let segment = candidate.patch.profile_segment;
        let (from, to) = (radii[segment], radii[segment + 1]);
        // Height above the cone at the same radius is affine.
        let above = |p: [f64; 2]| {
            let radius = if p[0] == 1. { to } else { from + (to - from) * p[0] };
            side * (gamma + alpha * p[0] + beta * p[1] - cone.height(radius))
        };
        let count = candidate.polygon_uv.len();
        let heights: Vec<f64> = candidate.polygon_uv.iter().map(|&p| above(p)).collect();
        if heights.iter().all(|h| *h <= -clearance) {
            continue;
        }
        if heights.iter().any(|h| *h < clearance) {
            let whole = candidate.exact_uv_vertices.iter().all(|v| matches!(v, ExactUvVertex::Corner { .. }));
            check(
                whole && heights.iter().all(|h| h.abs() >= clearance),
                "The cone passes too close to a corner of the thread",
            )?;
            let mut vertices = vec![];
            for i in 0..count {
                let (a, b) = (heights[i], heights[(i + 1) % count]);
                if a > 0. {
                    vertices.push(candidate.exact_uv_vertices[i].clone());
                }
                if (a > 0.) != (b > 0.) {
                    let along = a / (a - b);
                    let at = if i < 2 { along } else { 1. - along };
                    vertices.push(ExactUvVertex::EdgePoint { edge: i, at });
                }
            }
            let corners = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
            candidate.polygon_uv = vertices
                .iter()
                .map(|v| match v {
                    ExactUvVertex::Corner { corner } => corners[*corner],
                    ExactUvVertex::EdgePlane { edge, .. } => corners[*edge],
                    ExactUvVertex::EdgePoint { edge, at } => edge_point(*edge, *at),
                })
                .collect();
            candidate.exact_uv_vertices = vertices;
        }
        kept.push(candidate);
    }
    trims.candidates = kept;
    Ok(())
}
