//! Oblique through-holes. STEP stores a trigonometric angular pcurve
//! (often a high order polynomial approximation) for the spatial ellipse.
//! Certify it first; then express that same trace in the rational chart.
use super::*;
use std::f64::consts::{FRAC_PI_2, TAU};

mod agreement;

fn lift(v: &[f64], weights: &[f64], forward: bool) -> Result<Curve> {
    let mut p = Curve {
        degree: 3,
        control_points: Vec::new(),
        weights: Vec::new(),
        periodic: false,
        knots: vec![0.; 4],
    };
    let u = |i: usize| FRAC_PI_2 * (if forward { i } else { 4 - i }) as f64;
    for j in 0..4 {
        for i in usize::from(j != 0)..=3 {
            // Multiply the quadratic denominator by the linear u(t).
            // Elevate the numerator of the height and the denominator
            // by exactly the same operation. Rational u is then affine.
            let l = 2 * j + i.min(2);
            let r = 2 * j + i.saturating_sub(1);
            let a = weights[l] * (3 - i) as f64;
            let b = weights[r] * i as f64;
            let point = if i == 0 {
                [u(j), v[l]]
            } else if i == 3 {
                [u(j + 1), v[r]]
            } else {
                [
                    (u(j) * a + u(j + 1) * b) / (a + b),
                    (a * v[l] + b * v[r]) / (a + b),
                ]
            };
            p.control_points.push(point.to_vec());
            p.weights.push((a + b) / 3.);
        }
        p.knots.extend([(j + 1) as f64; 3]);
    }
    p.knots.push(4.);
    p.validate()?;
    Ok(p)
}

impl DirectBuilder<'_> {
    pub(super) fn elliptic_lift(
        &mut self,
        sid: usize,
        pcid: usize,
        ellipse: usize,
        pc: &Curve,
    ) -> Result<Option<Curve>> {
        let parts = components(self.entities, sid)?;
        let [("CYLINDRICAL_SURFACE", [_, axis, _])] = parts.as_slice() else {
            return Ok(None);
        };
        let basis = curve(self.entities, ellipse, 3, self.scale)?;
        let (o, x, y) = axis2(
            self.entities,
            one_ref(axis, "Cylinder frame")?,
            3,
            self.scale,
        )?;
        let z = [
            x[1] * y[2] - x[2] * y[1],
            x[2] * y[0] - x[0] * y[2],
            x[0] * y[1] - x[1] * y[0],
        ];
        let heights = basis
            .control_points
            .iter()
            .map(|p| (0..3).map(|i| (p[i] - o[i]) * z[i]).sum::<f64>())
            .collect::<Vec<_>>();
        let forward = pc.control_points[0][0] < pc.control_points[pc.control_points.len() - 1][0];
        let center = 0.5 * (heights[0] + heights[4]);
        let h = [
            center,
            heights[0] - center,
            if forward {
                heights[2] - center
            } else {
                center - heights[2]
            },
        ];
        let work = agreement::verify(pc, self.angle, self.scale, h)?;
        self.remaining_trim_work = self
            .remaining_trim_work
            .checked_sub(work)
            .ok_or_else(|| refuse("STEP elliptic pcurve exceeded the proof budget"))?;
        let trace = lift(&heights, &basis.weights, forward)?;
        self.trim_repairs.push(crate::TrimRepair {
            entity: sid,
            curve: Some(pcid),
            action: "ellipticCylinderSection",
            chart_origin: None,
            agreement_cells: work,
        });
        Ok(Some(trace))
    }
}
