use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct PatchFrame {
    pub(super) a: [f64; 3],
    pub(super) b: [f64; 3],
    /// Signed unit vector toward this patch's pole.
    pub(super) pole: [f64; 3],
}

#[derive(Clone, Debug)]
pub struct CanonicalSphere {
    pub center: [f64; 3],
    pub radius: f64,
    /// Observed structural deviation bound; feeds the outward classification.
    pub error: f64,
    pub(super) patches: Vec<PatchFrame>,
    pub(super) pole_surfaces: Option<Vec<nurbs_core::surface::Surface>>,
}

pub fn unit_quarter_arc(curve: &Curve) -> bool {
    curve.degree == 2
        && curve.knots == [0., 0., 0., 1., 1., 1.]
        && curve.control_points == [[1., 0.].to_vec(), [1., 1.].to_vec(), [0., 1.].to_vec()]
        && (curve.weights == [1., ARC_WEIGHT, 1.] || curve.weights == [1., 1., 2.])
}
pub fn axis_line(curve: &Curve, from: [f64; 2], to: [f64; 2]) -> bool {
    curve.degree == 1
        && curve.knots == [0., 0., 1., 1.]
        && curve.control_points == [from.to_vec(), to.to_vec()]
        && curve.weights == [1., 1.]
}

/// Faces of the canonical stereographic sphere.
const PATCH_COUNT: usize = 8;
/// Pole and equator vertices of the canonical stereographic sphere.
const VERTEX_COUNT: usize = 6;
/// Smallest and largest admitted sphere radius.
const RADIUS_RANGE: std::ops::RangeInclusive<f64> = 1e-5..=1e6;
/// Absolute floor added to the relative control-point recognition band.
const ABSOLUTE_SLACK: f64 = 1e-12;

/// Certifies one face's exact biquadratic stereographic surface structure,
/// weights, and quarter-disk trims (arc plus both axis lines).
fn stereographic_patch_structure(model: &Model, face_index: usize) -> bool {
    let face = &model.faces[face_index];
    let surface = &face.surface;
    if surface.degree_u != 2
        || surface.degree_v != 2
        || surface.periodic_u
        || surface.periodic_v
        || surface.knots_u != [0., 0., 0., 1., 1., 1.]
        || surface.knots_v != [0., 0., 0., 1., 1., 1.]
        || surface.control_points.len() != 3
        || surface.control_points.iter().any(|row| row.len() != 3)
        || surface.weights.len() != 3
        || surface.weights.iter().any(|row| row.len() != 3)
        || !face.holes.is_empty()
    {
        return false;
    }
    for (i, row) in surface.weights.iter().enumerate() {
        for (j, w) in row.iter().enumerate() {
            if *w != 1. + SQUARE[i] + SQUARE[j] {
                return false;
            }
        }
    }
    let loop_ = &model.loops[face.outer];
    if loop_.coedges.len() != 3 {
        return false;
    }
    let mut trims = [false; 3];
    for coedge in &loop_.coedges {
        let pcurve = &coedge.pcurve;
        if unit_quarter_arc(pcurve) {
            trims[0] = true;
        } else if axis_line(pcurve, [0., 0.], [1., 0.]) {
            trims[1] = true;
        } else if axis_line(pcurve, [0., 1.], [0., 0.]) {
            trims[2] = true;
        }
    }
    trims.into_iter().all(|hit| hit)
}

/// Certifies every control point of one patch against the exact
/// stereographic construction in its recovered frame; returns the worst
/// deviation.
fn patch_control_deviation(
    surface: &nurbs_core::surface::Surface,
    center: [f64; 3],
    radius: f64,
    frame: &PatchFrame,
) -> Option<f64> {
    let PatchFrame { a, b, pole } = *frame;
    let mut error: f64 = 0.;
    for i in 0..3 {
        for j in 0..3 {
            let w = 1. + SQUARE[i] + SQUARE[j];
            let expected: [f64; 3] = std::array::from_fn(|axis| {
                center[axis]
                    + (2. * radius * (LINEAR[i] * a[axis] + LINEAR[j] * b[axis])
                        + radius * (1. - SQUARE[i] - SQUARE[j]) * pole[axis])
                        / w
            });
            let actual = surface.control_points.get(i)?.get(j)?;
            if actual.len() != 3 {
                return None;
            }
            let deviation = (0..3).map(|k| actual[k] - expected[k]).collect::<Vec<_>>();
            let deviation = deviation[0].hypot(deviation[1]).hypot(deviation[2]);
            if !deviation.is_finite() || deviation > RECOGNITION * radius + ABSOLUTE_SLACK {
                return None;
            }
            error = error.max(deviation);
        }
    }
    Some(error)
}

/// Recognizes a canonical stereographic sphere solid, certifying every patch
/// control point and weight against the exact construction in its recovered
/// frame, the exact quarter-disk trim pcurves, and a globally consistent
/// pole/quadrant tiling (each (hemisphere, quadrant) pair exactly once).
pub fn recognize(model: &Model) -> Result<Option<CanonicalSphere>> {
    model.validate()?;
    if model.bodies.len() != 1
        || model.shells.len() != 1
        || model.faces.len() != PATCH_COUNT
        || model.vertices.len() != VERTEX_COUNT
    {
        return Ok(None);
    }
    let center = {
        let mut c = [0.; 3];
        for vertex in &model.vertices {
            for axis in 0..3 {
                c[axis] += vertex.point[axis] / 6.;
            }
        }
        c
    };
    let mut radius = 0.;
    for vertex in &model.vertices {
        let d = sub(vertex.point, center);
        radius += d[0].hypot(d[1]).hypot(d[2]) / 6.;
    }
    if !radius.is_finite() || !RADIUS_RANGE.contains(&radius) {
        return Ok(None);
    }
    let mut error: f64 = 0.;
    for vertex in &model.vertices {
        let d = sub(vertex.point, center);
        error = error.max((d[0].hypot(d[1]).hypot(d[2]) - radius).abs());
    }
    if error > RECOGNITION * radius {
        return Ok(None);
    }
    let mut frames = Vec::with_capacity(PATCH_COUNT);
    for (face_index, face) in model.faces.iter().enumerate() {
        if !stereographic_patch_structure(model, face_index) {
            return Ok(None);
        }
        let surface = &face.surface;
        let pole_point = surface.evaluate(0., 0.)?.point;
        let a_point = surface.evaluate(1., 0.)?.point;
        let b_point = surface.evaluate(0., 1.)?.point;
        let pole = sub(pole_point, center).map(|x| x / radius);
        let a = sub(a_point, center).map(|x| x / radius);
        let b = sub(b_point, center).map(|x| x / radius);
        for (x, y) in [(pole, a), (pole, b), (a, b)] {
            if dot(x, y).abs() > RECOGNITION {
                return Ok(None);
            }
        }
        for x in [pole, a, b] {
            if (dot(x, x) - 1.).abs() > RECOGNITION {
                return Ok(None);
            }
        }
        let frame = PatchFrame { a, b, pole };
        let Some(deviation) = patch_control_deviation(surface, center, radius, &frame) else {
            return Ok(None);
        };
        error = error.max(deviation);
        frames.push(frame);
    }
    frames::finish(center, radius, error, frames, None)
}

impl CanonicalSphere {
    /// Snapped exact frame of one patch: (equator basis a, equator basis b,
    /// signed pole). Patch indices are source model face indices.
    pub fn frame(&self, patch: usize) -> ([f64; 3], [f64; 3], [f64; 3]) {
        let frame = &self.patches[patch];
        (frame.a, frame.b, frame.pole)
    }
    /// Exact rational UV inversion of a 3D point on one patch; None at or
    /// beyond the patch antipode. Uses the snapped certified frame, so the
    /// residual against the authored surface is bounded by `self.error`.
    pub fn invert_uv(&self, patch: usize, point: [f64; 3]) -> Option<[f64; 2]> {
        if self.pole_surfaces.is_some() {
            return pole_charts::invert(self, &self.patches[patch], point);
        }
        let uv = invert_patch(self, &self.patches[patch], point);
        (uv[0].abs() < 1e29 && uv[1].abs() < 1e29).then_some(uv)
    }
}
