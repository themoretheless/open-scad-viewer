//! Full-sphere IGES 120 sheets whose single authored boundary is the seam
//! meridian traversed down and up. The regular trimmed-boundary path would join
//! two periodic seam copies into one degenerate UV loop; instead build the
//! periodic rectangle: seam copy, synthetic pole edge, second seam copy,
//! opposite pole edge.
use super::*;

fn near3(a: &[f64], b: &[f64], tolerance: f64) -> bool {
    a.len() == 3 && b.len() == 3 && (0..3).all(|axis| (a[axis] - b[axis]).abs() <= tolerance)
}

fn near2(a: &[f64], b: &[f64], tolerance: f64) -> bool {
    a.len() == 2 && b.len() == 2 && (0..2).all(|axis| (a[axis] - b[axis]).abs() <= tolerance)
}

impl Builder<'_> {
    /// Returns Some(loop) only for a full periodic sphere sheet whose boundary
    /// is two composite seam legs and two pole ends; other 142 records return
    /// None and follow the generic trimmed-boundary path.
    pub(super) fn periodic_sphere_sheet_loop(
        &mut self,
        de: usize,
        entity: &Entity,
        surface: &Surface,
        tolerance: f64,
    ) -> Result<Option<usize>> {
        if entity.directory.ty != 142 || entity.values.len() != 6 {
            return Ok(None);
        }
        if surface.degree_u != 2
            || surface.degree_v != 2
            || !surface.closed_v()
            || surface.closed_u()
            || surface.periodic_u
            || surface.periodic_v
        {
            return Ok(None);
        }
        let u_domain = [
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.control_points.len()],
        ];
        let v_domain = [
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.control_points[0].len()],
        ];
        if (u_domain[1] - u_domain[0] - std::f64::consts::PI).abs() > 1e-6
            || (v_domain[1] - v_domain[0] - std::f64::consts::TAU).abs() > 1e-6
        {
            return Ok(None);
        }
        let pcurve_de = u(&entity.values, 3, "boundary pcurve")?;
        let model_de = u(&entity.values, 4, "boundary model curve")?;
        let members = |id: usize| -> Result<Option<Vec<usize>>> {
            let e = self
                .e
                .get(&id)
                .ok_or_else(|| refuse(format!("Missing IGES boundary curve DE {id}")))?;
            if e.directory.ty != 102 {
                return Ok(None);
            }
            let n = u(&e.values, 1, "composite segment count")?;
            if n != 2 {
                return Ok(None);
            }
            Ok(Some(
                (0..2)
                    .map(|i| u(&e.values, 2 + i, "composite segment"))
                    .collect::<Result<Vec<_>>>()?,
            ))
        };
        let Some(pcurve_members) = members(pcurve_de)? else {
            return Ok(None);
        };
        let Some(model_members) = members(model_de)? else {
            return Ok(None);
        };
        let bound = surface;
        let pole_at = |uv: &[f64]| -> [f64; 3] {
            if (uv[0] - u_domain[0]).abs() <= tolerance {
                let p = &bound.control_points[0][0];
                [p[0], p[1], p[2]]
            } else if (uv[0] - u_domain[1]).abs() <= tolerance {
                let p = &bound.control_points[bound.control_points.len() - 1][0];
                [p[0], p[1], p[2]]
            } else {
                bound
                    .evaluate(uv[0], uv[1])
                    .ok()
                    .map(|ev| [ev.point[0], ev.point[1], ev.point[2]])
                    .unwrap_or([f64::NAN; 3])
            }
        };
        let mut legs = Vec::new();
        for index in 0..2 {
            let mut pcurve = self.curve(pcurve_members[index], 2)?;
            if pcurve.degree != 1 || pcurve.control_points.len() != 2 {
                return Ok(None);
            }
            analytic_surfaces::clamp_curve_to_chart(&mut pcurve, surface, tolerance)?;
            let uv_start = pcurve.control_points[0].clone();
            let uv_end = pcurve.control_points[1].clone();
            let start = pole_at(&uv_start);
            let end = pole_at(&uv_end);
            let curve = self.curve(model_members[index], 3)?;
            let domain = curve.domain();
            let curve_start = curve.evaluate(domain[0])?.point;
            let curve_end = curve.evaluate(domain[1])?.point;
            let reversed = if near3(&curve_start, &start, tolerance) && near3(&curve_end, &end, tolerance) {
                false
            } else if near3(&curve_start, &end, tolerance) && near3(&curve_end, &start, tolerance) {
                true
            } else {
                return Ok(None);
            };
            let start_vertex = self.trimmed_vertex(de, start.to_vec())?;
            let end_vertex = self.trimmed_vertex(de, end.to_vec())?;
            let edge = self.edges.len();
            self.edges.push(Edge {
                degenerate: false,
                vertices: if reversed {
                    [end_vertex, start_vertex]
                } else {
                    [start_vertex, end_vertex]
                },
                curve,
            });
            self.edge_de.push(model_members[index]);
            legs.push((Coedge::new(edge, reversed, pcurve), uv_start, uv_end));
        }
        // The two seam legs must meet at opposite poles across one whole
        // periodic v step. Their endpoints are the rectangle corners.
        let period = v_domain[1] - v_domain[0];
        let join_ok = |a: &[f64], b: &[f64]| -> bool {
            near2(&[a[0], a[1]], &[b[0], b[1]], tolerance)
                || ((a[0] - b[0]).abs() <= tolerance
                    && ((a[1] - b[1]).abs() - period).abs() <= tolerance)
        };
        if !join_ok(&legs[0].2, &legs[1].1) || !join_ok(&legs[1].2, &legs[0].1) {
            return Ok(None);
        }
        let pole_edge = |builder: &mut Self, uv_a: &[f64], uv_b: &[f64]| -> Result<Coedge> {
            let point = pole_at(uv_a);
            let vertex = builder.trimmed_vertex(de, point.to_vec())?;
            let curve = Curve::from_polyline(vec![point.to_vec(), point.to_vec()])?;
            let edge = builder.edges.len();
            builder.edges.push(Edge {
                degenerate: true,
                vertices: [vertex, vertex],
                curve,
            });
            builder.edge_de.push(de);
            let pcurve = Curve::from_polyline(vec![uv_a.to_vec(), uv_b.to_vec()])?;
            Ok(Coedge::new(edge, false, pcurve))
        };
        let mut coedges = Vec::with_capacity(4);
        coedges.push(legs[0].0.clone());
        coedges.push(pole_edge(self, &legs[0].2, &legs[1].1)?);
        coedges.push(legs[1].0.clone());
        coedges.push(pole_edge(self, &legs[1].2, &legs[0].1)?);
        let index = self.loops.len();
        self.loops.push(Loop { coedges });
        self.loop_de.push(de);
        Ok(Some(index))
    }
}
