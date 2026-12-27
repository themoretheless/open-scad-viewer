//! Topological BRep targets; tessellation density does not define feature edges.
use crate::{Model, Result};
use geometry_ops::keypoints::{Curve, Geometry, Kind, dot, length, sampled_circle_center};
use geometry_ops::keypoints::{cross, sub};
type P = [f64; 3];
fn invalid(message: &str) -> nurbs_core::Error {
    nurbs_core::Error::new("NURBS_INVALID_INPUT", message)
}
fn point(p: &[f64]) -> Result<P> {
    p.try_into()
        .map_err(|_| invalid("Keypoints require three-dimensional geometry"))
}
fn support(points: &[P]) -> Option<(P, P)> {
    let origin = *points.first()?;
    let mut normal = None;
    for i in 1..points.len() {
        for j in i + 1..points.len() {
            if normal.is_some() {
                break;
            }
            let n = cross(sub(points[i], origin), sub(points[j], origin));
            let l = length(n);
            if l > 1e-10 {
                normal = Some(n.map(|v| v / l));
            }
        }
        if normal.is_some() {
            break;
        }
    }
    let normal = normal?;
    points
        .iter()
        .all(|p| dot(sub(*p, origin), normal).abs() < 1e-6)
        .then_some((origin, normal))
}
/// Area of what a loop bounds in a plane, and that area times the place of its center from `origin`.
fn enclosed(
    model: &Model,
    id: usize,
    (origin, normal): (P, P),
    rule: &[(f64, f64)],
) -> Result<(f64, P)> {
    let (mut area, mut moment) = (0., [0.; 3]);
    let bounds = model
        .loops
        .get(id)
        .ok_or_else(|| invalid("Invalid keypoint loop"))?;
    for coedge in &bounds.coedges {
        let edge = model
            .edges
            .get(coedge.edge)
            .ok_or_else(|| invalid("Invalid keypoint edge"))?;
        if edge.degenerate {
            continue;
        }
        let curve = &edge.curve;
        let [first, last] = coedge
            .trim()
            .map_or_else(|| curve.domain(), |trim| trim.curve_parameter);
        let mut breaks = vec![first];
        breaks.extend(curve.knots.iter().filter(|&&t| first < t && t < last));
        breaks.push(last);
        for &[low, high] in breaks.array_windows() {
            let half = (high - low) / 2.;
            for &(x, weight) in rule {
                let place = curve.evaluate((low + half * (x + 1.)).clamp(low, high))?;
                let Some(along) = place.d1 else { continue };
                let from = sub(point(&place.point)?, origin);
                let part = dot(normal, cross(from, point(&along)?)) * weight * half / 2.;
                let part = if coedge.reversed { -part } else { part };
                area += part;
                moment = std::array::from_fn(|k| moment[k] + from[k] * part * 2. / 3.);
            }
        }
    }
    Ok(if area < 0. {
        (-area, moment.map(|v| -v))
    } else {
        (area, moment)
    })
}
/// Centers of the flat regions: faces of one plane that share an edge are one region.
fn flat_centers(
    out: &mut Geometry,
    model: &Model,
    supports: &[Option<(P, P)>],
    region: &[usize],
) -> Result<()> {
    let rule = nurbs_core::bezier_extraction::gauss_legendre(8)?;
    let mut sums = vec![(0., [0.; 3]); model.faces.len()];
    for (i, face) in model.faces.iter().enumerate() {
        let Some(support) = supports[i] else { continue };
        let holes = face.holes.iter().map(|&id| (id, -1.));
        for (id, sign) in std::iter::once((face.outer, 1.)).chain(holes) {
            let (area, moment) = enclosed(model, id, support, &rule)?;
            let sum = &mut sums[region[i]];
            sum.0 += sign * area;
            sum.1 = std::array::from_fn(|k| sum.1[k] + sign * (moment[k] + support.0[k] * area));
        }
    }
    for (area, moment) in sums {
        if area > 1e-12 {
            out.add(moment.map(|v| v / area), Kind::Center);
        }
    }
    Ok(())
}
pub fn geometry(model: &Model) -> Result<Geometry> {
    let supports = model
        .faces
        .iter()
        .map(|face| {
            face.surface.validate()?;
            let points = face
                .surface
                .control_points
                .iter()
                .flatten()
                .map(|p| point(p))
                .collect::<Result<Vec<_>>>()?;
            Ok(support(&points))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut adjacent = vec![Vec::new(); model.edges.len()];
    for (i, face) in model.faces.iter().enumerate() {
        for id in std::iter::once(&face.outer).chain(&face.holes) {
            let bounds = model
                .loops
                .get(*id)
                .ok_or_else(|| invalid("Invalid keypoint loop"))?;
            for coedge in &bounds.coedges {
                let faces = adjacent
                    .get_mut(coedge.edge)
                    .ok_or_else(|| invalid("Invalid keypoint edge"))?;
                faces.push(i);
            }
        }
    }
    let mut region: Vec<_> = (0..model.faces.len()).collect();
    let mut out = Geometry::default();
    for (index, edge) in model.edges.iter().enumerate() {
        let faces = &adjacent[index];
        if faces.len() >= 2 {
            if let Some((origin, normal)) = supports[faces[0]] {
                if faces.iter().all(|&i| {
                    supports[i].is_some_and(|(o, n)| {
                        (dot(n, normal).abs() - 1.).abs() < 1e-7
                            && dot(sub(o, origin), normal).abs() < 1e-6
                    })
                }) {
                    let joined: Vec<_> = faces.iter().map(|&i| region[i]).collect();
                    for name in &mut region {
                        if joined.contains(name) {
                            *name = joined[0];
                        }
                    }
                    continue;
                }
            }
        }
        if edge.degenerate {
            continue;
        }
        let curve = &edge.curve;
        curve.validate()?;
        let [a, b] = curve.domain();
        // `a + (b - a)` can round past `b`, where the curve has no point.
        let at = |t: f64| (a + (b - a) * t).min(b);
        let eval = |t: f64| curve.evaluate(at(t)).and_then(|e| point(&e.point));
        let first = eval(0.)?;
        let middle = eval(0.5)?;
        let last = eval(1.)?;
        out.add(first, Kind::Vertex);
        out.add(last, Kind::Vertex);
        out.add(middle, Kind::Midpoint);
        if curve.degree == 1 {
            out.lines.push([first, last]);
        } else {
            out.curves.push(Curve {
                index,
                breaks: (0..17).map(|i| at(i as f64 / 16.)).collect(),
            });
            if curve.degree == 2 && curve.control_points.len() == 3 {
                let samples = (0..17)
                    .map(|i| eval(i as f64 / 16.))
                    .collect::<Result<Vec<_>>>()?;
                if let Some(center) = sampled_circle_center(first, middle, last, &samples) {
                    out.add(center, Kind::Center)
                }
            }
        }
    }
    flat_centers(&mut out, model, &supports, &region)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn centers(model: &Model) -> Vec<P> {
        let points = geometry(model).unwrap().points;
        let centers = points.iter().filter(|target| target.kind == Kind::Center);
        centers.map(|target| target.point).collect()
    }
    fn assert_places(found: &[P], expected: &[P]) {
        assert_eq!(found.len(), expected.len());
        for place in expected {
            let near = |p: &P| length(sub(*p, *place)) < 1e-12;
            assert!(found.iter().any(near), "{place:?} is not among {found:?}");
        }
    }

    #[test]
    fn a_flat_face_has_the_center_of_its_exact_outline() {
        let mut model = crate::cylinder(5., 10.).unwrap();
        // A rough model does not make its round wall flat.
        model.tolerance_mm = 1.;
        assert_places(&centers(&model), &[[0.; 3], [0., 0., 10.]]);
        let cube = crate::cuboid([0.; 3], [4., 2., 6.]).unwrap();
        let sides = [
            [0., 1., 3.],
            [4., 1., 3.],
            [2., 0., 3.],
            [2., 2., 3.],
            [2., 1., 0.],
            [2., 1., 6.],
        ];
        assert_places(&centers(&cube), &sides);
    }

    #[test]
    fn faces_of_one_region_share_a_center() {
        let cube = crate::cuboid([0.; 3], [4., 2., 6.]).unwrap();
        let flat = |face: &crate::Face| {
            let points: Vec<P> = face
                .surface
                .control_points
                .iter()
                .flatten()
                .map(|p| point(p).unwrap())
                .collect();
            support(&points)
        };
        let supports: Vec<_> = cube.faces.iter().map(flat).collect();
        let mut out = Geometry::default();
        flat_centers(&mut out, &cube, &supports, &[0; 6]).unwrap();
        // Every wall pulls its own way, and the center of the whole shell is the middle.
        assert_eq!(out.points.len(), 1);
        assert!(length(sub(out.points[0].point, [2., 1., 3.])) < 1e-12);
    }

    #[test]
    fn a_domain_whose_width_rounds_up_keeps_every_target_inside() {
        // The width of this domain rounds up, so that `a + (b - a) > b`.
        let [a, b] = [-0.8656357558875988, 0.8474337369372327];
        assert!(a + (b - a) > b);
        let mut model = crate::cylinder(1., 2.).unwrap();
        for edge in &mut model.edges {
            let [first, last] = edge.curve.domain();
            for knot in &mut edge.curve.knots {
                let t = (*knot - first) / (last - first);
                *knot = if t == 1. { b } else { a + (b - a) * t };
            }
        }
        let targets = geometry(&model).unwrap();
        let ends = targets.curves.iter().flat_map(|c| c.breaks.iter().copied());
        assert_eq!(ends.fold(f64::MIN, f64::max), b);
    }

    #[test]
    fn supporting_plane_requires_independent_and_coplanar_controls() {
        let controls = [[2., 3., 4.], [3., 3., 4.], [4., 3., 4.], [2., 5., 4.]];
        let (origin, normal) = support(&controls).unwrap();
        assert_eq!(origin, controls[0]);
        assert_eq!(normal, [0., 0., 1.]);
        assert!(support(&controls[..3]).is_none());
        let mut bent = controls.to_vec();
        bent.push([2., 3., 5.]);
        assert!(support(&bent).is_none());
        assert!(point(&[1., 2.]).is_err());
    }
}
