//! Separable tensor extraction with random access to one patch. This keeps a
//! dense 256 × 256 surface usable without materializing tens of millions of
//! coefficients when only a small window is needed.
use super::{BezierPatch, LocalOperator, Result, Surface, check, local_operators};
use crate::resource;

pub struct BezierGrid<'a> {
    surface: &'a Surface,
    u: Vec<LocalOperator>,
    v: Vec<LocalOperator>,
    weights: [f64; 2],
}

impl<'a> BezierGrid<'a> {
    pub fn new(s: &'a Surface) -> Result<Self> {
        s.validate()?;
        Ok(Self {
            surface: s,
            weights: super::weight_range(s.weights.iter().flatten()),
            u: local_operators(s.degree_u, &s.knots_u, s.control_points.len())?,
            v: local_operators(s.degree_v, &s.knots_v, s.control_points[0].len())?,
        })
    }
    pub fn operators(&self) -> (&[LocalOperator], &[LocalOperator]) {
        (&self.u, &self.v)
    }
    /// Indices enumerate nonempty active knot spans, starting at zero.
    pub fn patch(&self, u: usize, v: usize) -> Result<BezierPatch> {
        let Some((ou, ov)) = self.u.get(u).zip(self.v.get(v)) else {
            return Err(crate::input(
                "Bézier element index is outside the surface grid",
            ));
        };
        let s = self.surface;
        let (m, n) = (ou.matrix.len(), ov.matrix.len());
        // Apply C_v, retaining homogeneous coordinates through both passes.
        let mut mid = vec![[0.; 4]; m * n];
        for (i, work) in mid.chunks_exact_mut(n).enumerate() {
            let a = ou.first + i;
            for (value, cv) in work.iter_mut().zip(&ov.matrix) {
                for (j, &c) in cv.iter().enumerate() {
                    if c == 0. {
                        continue;
                    }
                    let b = ov.first + j;
                    let w = c * s.weights[a][b];
                    for (axis, x) in s.control_points[a][b].iter().enumerate() {
                        value[axis] += w * x;
                    }
                    value[3] += w;
                }
            }
        }
        let mut control_points = Vec::with_capacity(m);
        let mut weights = Vec::with_capacity(m);
        for cu in &ou.matrix {
            let mut row = vec![[0.; 4]; n];
            for (&c, src) in cu.iter().zip(mid.chunks_exact(n)) {
                if c == 0. {
                    continue;
                }
                for (target, p) in row.iter_mut().zip(src) {
                    for k in 0..4 {
                        target[k] += c * p[k];
                    }
                }
            }
            let mut points = Vec::with_capacity(n);
            let mut ws = Vec::with_capacity(n);
            for [x, y, z, w] in row {
                check(w > 0. && w.is_finite(), "Invalid homogeneous Bézier weight")?;
                points.push([x, y, z].map(|a| (a / w).clamp(-1e9, 1e9)));
                ws.push(w.clamp(self.weights[0], self.weights[1]));
            }
            control_points.push(points);
            weights.push(ws);
        }
        Ok(BezierPatch {
            degree_u: s.degree_u,
            degree_v: s.degree_v,
            domain: [ou.span[0], ou.span[1], ov.span[0], ov.span[1]],
            control_points,
            weights,
        })
    }
}

/// Extract every patch in U-major order, V varying fastest (592).
/// For larger grids use [`BezierGrid::patch`] to stream selected elements.
pub fn extract_bezier_patches(surface: &Surface) -> Result<Vec<BezierPatch>> {
    let grid = BezierGrid::new(surface)?;
    let count = grid.u.len() * grid.v.len();
    if count * (surface.degree_u + 1) * (surface.degree_v + 1) > cad_predicates::MAX_WORK as usize {
        return Err(resource(
            "Bézier net exceeds the materialization budget, extract individual patches",
        ));
    }
    let mut out = Vec::with_capacity(count);
    for u in 0..grid.u.len() {
        for v in 0..grid.v.len() {
            out.push(grid.patch(u, v)?);
        }
    }
    Ok(out)
}
