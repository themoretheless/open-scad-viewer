//! Offset either side of a sleeve without moving its opposite wall.
//! Poles of a rational quarter are not all on the wall. Classify a
//! whole edge by its incident support, never by each pole's radius.
use super::*;

fn xyz(p: &[f64]) -> Result<V> {
    p.try_into()
        .map_err(|_| reject("Expected a spatial tube control"))
}

fn assign(slot: &mut Option<usize>, wall: usize) -> Result<()> {
    if slot.replace(wall).is_some_and(|k| k != wall) {
        return Err(reject("The two cylindrical supports share a wire"));
    }
    Ok(())
}

/// UV point of the tube axis on an affine cap. Use the actual chart,
/// including its orientation and knot ranges, for imported supports.
fn axis_uv(m: &Model, face: usize, center: V) -> Result<[f64; 2]> {
    let surface = &m.faces[face].surface;
    let net = &surface.control_points;
    let fail = || reject("An annular cap needs an invertible affine chart");
    if net.len() != 2
        || net.iter().any(|r| r.len() != 2)
        || surface
            .weights
            .iter()
            .flatten()
            .any(|&w| w != surface.weights[0][0])
        || surface.periodic_u
        || surface.periodic_v
    {
        return Err(fail());
    }
    let p = xyz(&net[0][0])?;
    let u = sub(xyz(&net[1][0])?, p);
    let v = sub(xyz(&net[0][1])?, p);
    let n = cross(u, v);
    let d = sub(center, p);
    let det = dot(n, n);
    if !det.is_finite()
        || det <= 0.
        || dist(add(add(p, u), v), xyz(&net[1][1])?) > m.tolerance_mm
        || dot(d, n).abs() > m.tolerance_mm * det.sqrt()
    {
        return Err(fail());
    }
    let a = dot(cross(d, v), n) / det;
    let b = dot(cross(u, d), n) / det;
    let uv = [(&surface.knots_u, a), (&surface.knots_v, b)]
        .map(|(knots, t)| knots[1] + (knots[2] - knots[1]) * t);
    if !uv.into_iter().all(f64::is_finite) {
        return Err(fail());
    }
    Ok(uv)
}

impl Profile {
    pub(super) fn change_tube(
        &self,
        m: &mut Model,
        face: usize,
        action: CarrierChange,
    ) -> Result<Change> {
        let tol = m.tolerance_mm;
        let old = [self.r[0], self.bore];
        let mut groups = [vec![], vec![]];
        let mut edges = vec![None; m.edges.len()];
        let mut verts = vec![None; m.vertices.len()];
        for &id in &self.sides {
            let side = &m.faces[id];
            let first = xyz(&side.surface.control_points[0][0])?;
            let radius = norm(cross(sub(first, self.origin), self.axis));
            let k = usize::from((radius - old[1]).abs() < (radius - old[0]).abs());
            if (radius - old[k]).abs() > tol {
                return Err(reject("Unresolved cylindrical support"));
            }
            groups[k].push(id);
            for c in &m.loops[side.outer].coedges {
                assign(&mut edges[c.edge], k)?;
                for v in m.edges[c.edge].vertices {
                    assign(&mut verts[v], k)?;
                }
            }
        }
        let selected = groups
            .iter()
            .position(|g| g.contains(&face))
            .ok_or_else(|| reject("Select one tube wall"))?;
        let mut new = old;
        match action {
            CarrierChange::Offset { distance_mm: d } => {
                new[selected] += if selected == 0 { d } else { -d }
            }
            CarrierChange::Tube { outer_mm, inner_mm } => new = [outer_mm, inner_mm],
            _ => {
                return Err(reject(
                    "Use a signed offset or two tube radii on a cylindrical wall",
                ));
            }
        }
        if new.iter().any(|&r| !check_range(r) || r <= 8. * tol)
            || new[0] - new[1] < (8. * tol).max(1e-5)
            || (new[selected] - old[selected]).abs() <= tol
        {
            return Err(reject(
                "The selected wall would collapse, intersect or remain unchanged",
            ));
        }
        let scales = [0, 1].map(|k| new[k] / old[k]);
        let point = |p: V, k: usize| {
            let radial = sub(p, self.origin);
            add(
                p,
                mul(
                    sub(radial, mul(self.axis, dot(radial, self.axis))),
                    scales[k] - 1.,
                ),
            )
        };
        let map = |p: &mut Vec<f64>, k| -> Result<()> {
            let result = point(xyz(p)?, k);
            p.copy_from_slice(&result);
            Ok(())
        };
        for (v, which) in m.vertices.iter_mut().zip(verts) {
            v.point = point(
                v.point,
                which.ok_or_else(|| reject("An extra vertex misses both walls"))?,
            );
        }
        for (edge, which) in m.edges.iter_mut().zip(&edges) {
            let k = which.ok_or_else(|| reject("An extra edge misses both walls"))?;
            for p in &mut edge.curve.control_points {
                map(p, k)?;
            }
        }
        let mut driven = vec![];
        for (k, g) in groups.iter().enumerate() {
            if scales[k] != 1. {
                driven.extend(g);
            }
            for &i in g {
                for p in m.faces[i].surface.control_points.iter_mut().flatten() {
                    map(p, k)?;
                }
            }
        }
        for (j, cap) in self.caps.into_iter().enumerate() {
            let i = cap.ok_or_else(|| reject("Missing tube cap"))?;
            let center = axis_uv(m, i, add(self.origin, mul(self.axis, j as f64 * self.h)))?;
            let f = &mut m.faces[i];
            for p in f.surface.control_points.iter_mut().flatten() {
                map(p, 0)?;
            }
            for (k, w) in [f.outer, f.holes[0]].into_iter().enumerate() {
                for c in &mut m.loops[w].coedges {
                    if edges[c.edge] != Some(k) {
                        return Err(reject("An end trim is on the wrong tube wall"));
                    }
                    if k == 1 {
                        let ratio = scales[1] / scales[0];
                        for pole in &mut c.pcurve.control_points {
                            for d in 0..2 {
                                pole[d] = center[d] + (pole[d] - center[d]) * ratio;
                            }
                        }
                    }
                }
            }
        }
        let fit =
            Self::from_model(m)?.ok_or_else(|| reject("The new sleeve could not be recognized"))?;
        let error = fit
            .error
            .max((new[0] - fit.r[0]).abs())
            .max((new[1] - fit.bore).abs())
            .max((fit.h - self.h).abs())
            .max(dist(self.origin, fit.origin))
            .max(dist(self.axis, fit.axis) * self.h);
        Ok(Change {
            kind: "tube",
            driven,
            shift: [0.; 3],
            radii: [old.to_vec(), new.to_vec()],
            volume: [old, new].map(|[a, b]| PI * self.h * (a - b) * (a + b)),
            error,
        })
    }
}
