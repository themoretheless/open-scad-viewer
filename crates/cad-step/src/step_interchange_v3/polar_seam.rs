//! The side of a chart that is a point cannot run across the seam of that chart. When a
//! face around a pole does, its chart turns by quarter circles until the seam is elsewhere.
use super::*;
use std::f64::consts::{FRAC_PI_2, TAU};

const SLACK: f64 = 1e-9;

impl DirectBuilder<'_> {
    pub(super) fn clear_polar_seam(&mut self, wires: &[usize], s: &mut Surface) -> Result<()> {
        if !self.tip_crosses_seam(wires, s)? {
            return Ok(());
        }
        let mut range = [f64::INFINITY, f64::NEG_INFINITY];
        for coedge in wires.iter().flat_map(|&wire| &self.loops[wire].coedges) {
            if !self.rebuilt_trims.contains(&coedge.edge) {
                return Ok(());
            }
            for p in &coedge.pcurve.control_points {
                range = [range[0].min(p[0]), range[1].max(p[0])];
            }
        }
        let Some((turns, shift)) = (1..4)
            .flat_map(|turns| [-1., 0., 1.].map(|laps| (turns, laps * TAU - turns as f64 * FRAC_PI_2)))
            .find(|(_, shift)| range[0] + shift >= 0. && range[1] + shift <= TAU)
        else {
            return Ok(());
        };
        turn(s, turns);
        for &wire in wires {
            for p in self.loops[wire].coedges.iter_mut().flat_map(|c| &mut c.pcurve.control_points) {
                p[0] += shift;
            }
        }
        Ok(())
    }

    fn tip_crosses_seam(&self, wires: &[usize], s: &Surface) -> Result<bool> {
        if s.degree_u != 2 || s.control_points.len() != 9 || s.knots_u[0] != 0. || s.knots_u[11] != TAU {
            return Ok(false);
        }
        let high = s.control_points[0].len() - 1;
        let reach = self.tolerance_mm.clamp(1e-9, 1e-2);
        for &wire in wires {
            let ring = &self.loops[wire].coedges;
            for (i, left) in ring.iter().enumerate() {
                let right = &ring[(i + 1) % ring.len()];
                let point = self.vertices[self.edges[left.edge].vertices[usize::from(!left.reversed)]].point;
                let at_pole = [0, high].into_iter().any(|row| {
                    s.control_points.iter().all(|p| {
                        p[row].iter().zip(point).fold(0_f64, |sum, (x, y)| sum.hypot(x - y)) <= reach
                    })
                });
                let ends = [parameter_edges::uv(left, true)?[0], parameter_edges::uv(right, false)?[0]];
                if at_pole
                    && (ends[0] - ends[1]).abs() > SLACK
                    && ends.iter().any(|u| *u < -SLACK || *u > TAU + SLACK)
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

/// Start the circle `turns` quarters later. Its nine columns repeat every quarter, so this
/// only reorders exact poles.
fn turn(s: &mut Surface, turns: usize) {
    let moved = |i: usize| if i == 8 { (2 * turns) % 8 } else { (i + 2 * turns) % 8 };
    s.control_points = (0..9).map(|i| s.control_points[moved(i)].clone()).collect();
    s.weights = (0..9).map(|i| s.weights[moved(i)].clone()).collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_chart_is_the_same_cone_a_quarter_later() {
        let text = "#1=CARTESIAN_POINT('',(0.,0.,0.));#2=DIRECTION('',(0.,0.,1.));#3=DIRECTION('',(1.,0.,0.));\
                    #4=AXIS2_PLACEMENT_3D('',#1,#2,#3);#5=CONICAL_SURFACE('',#4,2.,0.5);";
        let entities = crate::step_part21::parse_data(text).unwrap();
        let (kind, args) = call(&entities, 5).unwrap();
        let cone = analytic_surface(&entities, kind, args, 1.).unwrap();
        let mut turned = cone.clone();
        turn(&mut turned, 3);
        for u in [0.1, 1.3] {
            let p = turned.evaluate(u, 5.).unwrap().point;
            let q = cone.evaluate(u + 3. * FRAC_PI_2, 5.).unwrap().point;
            assert!(p.iter().zip(&q).all(|(x, y)| (x - y).abs() < 1e-9), "{p:?} {q:?}");
        }
    }
}
