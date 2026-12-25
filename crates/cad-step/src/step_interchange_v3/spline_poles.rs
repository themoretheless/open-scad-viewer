//! A spline patch with three sides has a fourth one that is a single point. The file lists
//! only the three real edges; the model also needs the side that is a point.
use super::*;

/// Share of the chart by which a rebuilt curve may miss the side that is a point.
const BESIDE: f64 = 1e-3;

impl DirectBuilder<'_> {
    pub(super) fn close_point_sides(&mut self, id: usize, wire: usize, s: &mut Surface) -> Result<()> {
        let mut i = 0;
        while i < self.loops[wire].coedges.len() {
            if self.close_point_side(wire, i, s)? {
                self.trim_repairs.push(crate::TrimRepair {
                    entity: id,
                    curve: None,
                    action: "splinePole",
                    chart_origin: None,
                    agreement_cells: 0,
                });
                i += 1;
            }
            i += 1;
        }
        Ok(())
    }

    /// Fill the gap behind coedge `i` when it runs along a side of the chart that is a point.
    fn close_point_side(&mut self, wire: usize, i: usize, s: &mut Surface) -> Result<bool> {
        let ring = &self.loops[wire].coedges;
        let j = (i + 1) % ring.len();
        if i == j || !self.rebuilt_trims.contains(&ring[i].edge) || !self.rebuilt_trims.contains(&ring[j].edge) {
            return Ok(false);
        }
        let v = self.edges[ring[i].edge].vertices[usize::from(!ring[i].reversed)];
        if v != self.edges[ring[j].edge].vertices[usize::from(ring[j].reversed)] {
            return Ok(false);
        }
        let point = self.vertices[v].point;
        let mut end = parameter_edges::uv(&ring[i], true)?;
        let mut start = parameter_edges::uv(&ring[j], false)?;
        let (nu, nv) = (s.control_points.len(), s.control_points[0].len());
        let domain = [[s.knots_u[s.degree_u], s.knots_u[nu]], [s.knots_v[s.degree_v], s.knots_v[nv]]];
        for axis in 0..2 {
            let across = domain[axis][1] - domain[axis][0];
            let along = domain[1 - axis][1] - domain[1 - axis][0];
            if (end[1 - axis] - start[1 - axis]).abs() <= BESIDE * along {
                continue;
            }
            for (side, value) in domain[axis].into_iter().enumerate() {
                if [end, start].iter().any(|p| (p[axis] - value).abs() > BESIDE * across) {
                    continue;
                }
                let row = |k: usize| match (axis, side) {
                    (0, 0) => (0, k),
                    (0, _) => (nu - 1, k),
                    (_, 0) => (k, 0),
                    _ => (k, nv - 1),
                };
                let count = if axis == 0 { nv } else { nu };
                let reach = self.tolerance_mm.clamp(1e-9, 1e-2);
                let is_point = (0..count).all(|k| {
                    let (a, b) = row(k);
                    let p = &s.control_points[a][b];
                    p.iter().zip(point).fold(0_f64, |sum, (x, y)| sum.hypot(x - y)) <= reach
                });
                if !is_point {
                    continue;
                }
                for k in 0..count {
                    let (a, b) = row(k);
                    s.control_points[a][b] = point.to_vec();
                }
                end[axis] = value;
                start[axis] = value;
                // The side is a corner of the chart when a neighbour runs along its end.
                for p in [&mut end, &mut start] {
                    for border in domain[1 - axis] {
                        if (p[1 - axis] - border).abs() <= BESIDE * along {
                            p[1 - axis] = border;
                        }
                    }
                }
                let ring = &mut self.loops[wire].coedges;
                if let Some(p) = ring[i].pcurve.control_points.last_mut() {
                    *p = end.to_vec();
                }
                if let Some(p) = ring[j].pcurve.control_points.first_mut() {
                    *p = start.to_vec();
                }
                let pole = self.pole_use(v, end, start)?;
                self.loops[wire].coedges.insert(i + 1, pole);
                return Ok(true);
            }
        }
        Ok(false)
    }
}
