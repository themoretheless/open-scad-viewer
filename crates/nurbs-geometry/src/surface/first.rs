use super::*;
use crate::curve::first::stack_basis_first_sided;
use crate::derivatives::Side;
impl Surface {
    /// Point and first derivatives without second derivatives, curvature or
    /// normal metadata. Used by boundary quadrature where only `point`, `du`
    /// and `dv` are consumed.
    pub fn evaluate_first_validated_with(
        &self,
        domain_u: [f64; 2],
        domain_v: [f64; 2],
        scale: f64,
        u: f64,
        v: f64,
    ) -> Result<([f64; 3], [f64; 3], [f64; 3])> {
        self.first_with_sides(domain_u, domain_v, scale, [u, v], [Side::Auto; 2])
    }
    pub(super) fn first_with_sides(
        &self,
        domain_u: [f64; 2],
        domain_v: [f64; 2],
        scale: f64,
        uv: [f64; 2],
        sides: [Side; 2],
    ) -> Result<([f64; 3], [f64; 3], [f64; 3])> {
        let (u, left_u) = sides[0].coordinate(uv[0], domain_u, self.periodic_u)?;
        let (v, left_v) = sides[1].coordinate(uv[1], domain_v, self.periodic_v)?;
        let bu = stack_basis_first_sided(
            self.degree_u,
            &self.knots_u,
            self.control_points.len(),
            domain_u,
            u,
            left_u,
        )?;
        let bv = stack_basis_first_sided(
            self.degree_v,
            &self.knots_v,
            self.control_points[0].len(),
            domain_v,
            v,
            left_v,
        )?;
        let first_u = bu.base
            + bu.basis[..bu.len]
                .iter()
                .position(|value| *value > 0.)
                .ok_or_else(|| crate::numeric_err("Empty basis support"))?;
        let first_v = bv.base
            + bv.basis[..bv.len]
                .iter()
                .position(|value| *value > 0.)
                .ok_or_else(|| crate::numeric_err("Empty basis support"))?;
        let origin = &self.control_points[first_u][first_v];
        let mut h: [f64; 4] = [0.; 4];
        let mut hu: [f64; 4] = [0.; 4];
        let mut hv: [f64; 4] = [0.; 4];
        for iu_off in 0..bu.len {
            let i = bu.base + iu_off;
            let cp_row = &self.control_points[i];
            let w_row = &self.weights[i];
            for iv_off in 0..bv.len {
                let j = bv.base + iv_off;
                let w = w_row[j] / scale;
                let cp = &cp_row[j];
                let rel = [cp[0] - origin[0], cp[1] - origin[1], cp[2] - origin[2]];
                let value = bu.basis[iu_off] * bv.basis[iv_off] * w;
                let du = bu.d1[iu_off] * bv.basis[iv_off] * w;
                let dv = bu.basis[iu_off] * bv.d1[iv_off] * w;
                for axis in 0..3 {
                    h[axis] += value * rel[axis];
                    hu[axis] += du * rel[axis];
                    hv[axis] += dv * rel[axis];
                }
                h[3] += value;
                hu[3] += du;
                hv[3] += dv;
            }
        }
        numeric(
            h[3].is_finite() && h[3] > 0.,
            "NURBS surface has an invalid rational denominator.",
        )?;
        let relative: [f64; 3] = std::array::from_fn(|axis| h[axis] / h[3]);
        let point = std::array::from_fn(|axis| relative[axis] + origin[axis]);
        let du: [f64; 3] = std::array::from_fn(|axis| (hu[axis] - hu[3] * relative[axis]) / h[3]);
        let dv: [f64; 3] = std::array::from_fn(|axis| (hv[axis] - hv[3] * relative[axis]) / h[3]);
        numeric(
            [point, du, dv]
                .iter()
                .flatten()
                .all(|value| value.is_finite()),
            "NURBS surface evaluation exceeded finite numeric bounds.",
        )?;
        Ok((point, du, dv))
    }
}
