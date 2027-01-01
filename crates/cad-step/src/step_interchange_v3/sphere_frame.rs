//! Longitude and latitude of a sphere are a choice of the importer when the file has no
//! parameter curves. A boundary through a pole has no continuous image in the authored
//! frame, so the sphere is turned until its poles are off the boundary.
use super::*;

type Vec3 = [f64; 3];

const SAMPLES: usize = 48;
/// A pole this close to the boundary makes longitude useless there.
const POLE_CLEARANCE: f64 = 0.995;
const DIRECTIONS: usize = 24;

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: Vec3) -> Option<Vec3> {
    let length = dot(a, a).sqrt();
    (length.is_finite() && length > 1e-9).then(|| a.map(|x| x / length))
}

/// Axes of a chart in which the closed `ring` of unit directions is regular. The face lies
/// to the left of the ring, seen from outside the sphere.
fn frame(ring: &[Vec3]) -> Option<[Vec3; 3]> {
    let next = |i: usize| ring[(i + 1) % ring.len()];
    // Twice the vector area: the normal of a circle, whichever way it is sampled.
    let area = (0..ring.len()).fold([0.; 3], |sum: Vec3, i| {
        let c = cross(ring[i], next(i));
        std::array::from_fn(|k| sum[k] + c[k])
    });
    let normal = unit(area)?;
    let sum = ring.iter().fold([0.; 3], |sum: Vec3, p| std::array::from_fn(|k| sum[k] + p[k]));
    let centre = if dot(sum, sum).sqrt() > 1e-3 * ring.len() as f64 { unit(sum)? } else { normal };
    // The left side is the patch around `centre` when the ring turns about it.
    let z = quiet_axis(ring, centre)
        .filter(|z| dot(centre, normal) > 0. && winding(ring, *z) == 0)
        .unwrap_or(centre);
    Some(axes(z, centre))
}

/// Axis across `centre` that stays as far from the points as possible.
fn quiet_axis(points: &[Vec3], centre: Vec3) -> Option<Vec3> {
    let least = (0..3).min_by(|&a, &b| centre[a].abs().total_cmp(&centre[b].abs()))?;
    let first = unit(cross(centre, std::array::from_fn(|k| f64::from(k == least))))?;
    let second = cross(centre, first);
    let closest = |z: Vec3| points.iter().map(|p| dot(*p, z).abs()).fold(0., f64::max);
    (0..DIRECTIONS)
        .map(|i| {
            let (s, c) = (std::f64::consts::PI * i as f64 / DIRECTIONS as f64).sin_cos();
            let z: Vec3 = std::array::from_fn(|k| c * first[k] + s * second[k]);
            (z, closest(z))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .filter(|(_, reach)| *reach < POLE_CLEARANCE)
        .map(|(z, _)| z)
}

/// Turns of the ring about `z`.
fn winding(ring: &[Vec3], z: Vec3) -> i64 {
    let [x, y, _] = axes(z, ring[0]);
    let longitude = |p: Vec3| dot(p, y).atan2(dot(p, x));
    let tau = std::f64::consts::TAU;
    let total: f64 = (0..ring.len())
        .map(|i| {
            let step = longitude(ring[(i + 1) % ring.len()]) - longitude(ring[i]);
            step - tau * (step / tau).round()
        })
        .sum();
    (total / tau).round() as i64
}

/// Whether the face to the left of the ring holds both poles of `z`: then the ring is a hole
/// in the chart, and no loop bounds the rest of it.
fn holds_both_poles(ring: &[Vec3], z: Vec3) -> bool {
    let [x, y, _] = axes(z, ring[0]);
    let longitude = |p: Vec3| dot(p, y).atan2(dot(p, x));
    let tau = std::f64::consts::TAU;
    let area: f64 = (0..ring.len())
        .map(|i| {
            let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
            let step = longitude(q) - longitude(p);
            -(step - tau * (step / tau).round()) * (dot(p, z) + dot(q, z)) / 2.
        })
        .sum();
    area < 0. && winding(ring, z) == 0
}

/// Right-handed axes around `z` with the seam on the far side of `centre`.
fn axes(z: Vec3, centre: Vec3) -> [Vec3; 3] {
    let along = dot(centre, z);
    let far = unit(std::array::from_fn(|k| along * z[k] - centre[k]));
    let least = if z[0].abs() < 0.6 { [1., 0., 0.] } else { [0., 1., 0.] };
    let x = far.or_else(|| unit(cross(z, least))).unwrap_or([1., 0., 0.]);
    [x, cross(z, x), z]
}

/// The same sphere with its poles off `curve`.
pub(super) fn beside_curve(
    entities: &BTreeMap<usize, Entity>,
    placement: usize,
    scale: f64,
    surface: &Surface,
    curve: &Curve,
) -> Result<Option<Surface>> {
    let sphere = Placed::read(entities, placement, scale)?;
    let mut points = Vec::new();
    sphere.look_at(curve, &mut points)?;
    let sum = points.iter().fold([0.; 3], |sum: Vec3, p| std::array::from_fn(|k| sum[k] + p[k]));
    let Some(centre) = unit(sum).or_else(|| points.first().copied()) else { return Ok(None) };
    Ok(quiet_axis(&points, centre).map(|z| sphere.turned(surface, axes(z, centre))))
}

struct Placed {
    origin: Vec3,
    axes: [Vec3; 3],
}

impl Placed {
    fn read(entities: &BTreeMap<usize, Entity>, placement: usize, scale: f64) -> Result<Self> {
        let (origin, x, y) = axis2(entities, placement, 3, scale)?;
        let [origin, x, y]: [Vec3; 3] = [origin, x, y].map(|v| std::array::from_fn(|k| v[k]));
        Ok(Self { origin, axes: [x, y, cross(x, y)] })
    }

    /// Directions from the centre to samples of the curve, without its last point.
    fn look_at(&self, curve: &Curve, points: &mut Vec<Vec3>) -> Result<()> {
        let [a, b] = curve.domain();
        for i in 0..SAMPLES {
            let p = curve.evaluate(a + (b - a) * i as f64 / SAMPLES as f64)?.point;
            points.extend(unit(std::array::from_fn(|k| p[k] - self.origin[k])));
        }
        Ok(())
    }

    fn turned(&self, surface: &Surface, new: [Vec3; 3]) -> Surface {
        let mut turned = surface.clone();
        for p in turned.control_points.iter_mut().flatten() {
            let offset: Vec3 = std::array::from_fn(|k| p[k] - self.origin[k]);
            let local = self.axes.map(|axis| dot(offset, axis));
            *p = (0..3).map(|k| self.origin[k] + (0..3).map(|i| local[i] * new[i][k]).sum::<f64>()).collect();
        }
        turned
    }
}

impl DirectBuilder<'_> {
    /// The same sphere with other poles, or nothing when this boundary offers no better chart.
    /// With `only_at_poles` a boundary clear of the authored poles keeps the authored chart,
    /// unless the face holds both of them.
    pub(super) fn turned_sphere(
        &mut self,
        bounds: &[Value],
        same_sense: bool,
        surface: &Surface,
        placement: usize,
        only_at_poles: bool,
    ) -> Result<Option<Surface>> {
        // A lone pole beside the real boundary says nothing.
        let mut real = Vec::new();
        for bound in bounds {
            let (_, bound) = call(self.entities, one_ref(bound, "sphere bound")?)?;
            if call(self.entities, one_ref(&bound[1], "sphere loop")?)?.0 != "VERTEX_LOOP" {
                real.push(bound);
            }
        }
        let [bound] = real.as_slice() else { return Ok(None) };
        let ("EDGE_LOOP", wire) = call(self.entities, one_ref(&bound[1], "sphere loop")?)? else {
            return Ok(None);
        };
        let sphere = Placed::read(self.entities, placement, self.scale)?;
        let mut ring = Vec::new();
        for oriented in list(&wire[1], "sphere loop members")? {
            let (_, use_) = call(self.entities, one_ref(oriented, "sphere loop member")?)?;
            let Some(curve) = self.direct_world_curve(one_ref(&use_[3], "sphere edge")?)? else {
                return Ok(None);
            };
            let curve = if boolean(&use_[4], "sphere edge orientation")? { curve } else { curve.reverse()? };
            sphere.look_at(&curve, &mut ring)?;
        }
        if boolean(&bound[2], "sphere bound orientation")? != same_sense {
            ring.reverse();
        }
        let pole = sphere.axes[2];
        let clear = ring.iter().all(|p| dot(*p, pole).abs() < POLE_CLEARANCE);
        if only_at_poles && (ring.is_empty() || clear && !holds_both_poles(&ring, pole)) {
            return Ok(None);
        }
        Ok(frame(&ring).map(|new| sphere.turned(surface, new)))
    }

    /// The curve of an edge without parameter curves, from its start to its end.
    fn direct_world_curve(&mut self, id: usize) -> Result<Option<Curve>> {
        if let Some((curve, _)) = self.world_curve_cache.get(&id) {
            return Ok(Some(curve.clone()));
        }
        let ("EDGE_CURVE", [_, start, end, geometry, sense]) = call(self.entities, id)? else {
            return Ok(None);
        };
        let geometry = one_ref(geometry, "EDGE_CURVE geometry")?;
        if components(self.entities, geometry)?.iter().any(|(kind, _)| matches!(*kind, "SURFACE_CURVE" | "SEAM_CURVE")) {
            return Ok(None);
        }
        let start = self.vertex(one_ref(start, "EDGE_CURVE start")?)?;
        let end = self.vertex(one_ref(end, "EDGE_CURVE end")?)?;
        let points = [start, end].map(|v| self.vertices[v].point);
        let sense = boolean(sense, "EDGE_CURVE same_sense")?;
        direct_bounded_curve(
            self.entities, geometry, &points[0], &points[1], start == end, sense, self.scale, self.edge_reach(),
        )
        .map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn circle(height: f64, turns: f64) -> Vec<Vec3> {
        let r = (1. - height * height).sqrt();
        (0..64)
            .map(|i| {
                let (s, c) = (turns * std::f64::consts::TAU * f64::from(i) / 64.).sin_cos();
                [height, r * c, r * s]
            })
            .collect()
    }

    #[test]
    fn a_small_patch_lies_between_the_poles() {
        let ring = circle(0.8, 1.);
        let [x, y, z] = frame(&ring).unwrap();
        assert!(dot(z, [1., 0., 0.]).abs() < 1e-12);
        assert_eq!(winding(&ring, z), 0);
        assert!((x[0] + 1.).abs() < 1e-12);
        assert!((dot(cross(x, y), z) - 1.).abs() < 1e-12);
    }

    #[test]
    fn a_large_cap_beside_the_axis_holds_both_poles() {
        for z in [[0., 0., 1.], [0., 0.6, 0.8]] {
            assert!(holds_both_poles(&circle(0.2, -1.), z));
            assert!(!holds_both_poles(&circle(0.2, 1.), z));
        }
        assert!(!holds_both_poles(&circle(0.2, -1.), [1., 0., 0.]));
    }

    #[test]
    fn a_segment_between_two_poles_gets_other_poles() {
        let arc = |longitude: f64, up: bool| {
            (0..40).map(move |i| {
                let t = std::f64::consts::PI * f64::from(if up { i } else { 40 - i }) / 40.;
                [t.sin() * longitude.cos(), t.sin() * longitude.sin(), -t.cos()]
            })
        };
        let ring = arc(0.5, true).chain(arc(0., false)).collect::<Vec<_>>();
        let [_, _, z] = frame(&ring).unwrap();
        assert!(ring.iter().all(|p| dot(*p, z).abs() < 0.5));
    }

    #[test]
    fn a_hemisphere_and_a_large_cap_turn_around_the_axis() {
        for ring in [circle(0., 1.), circle(0.8, -1.)] {
            let [_, _, z] = frame(&ring).unwrap();
            assert!((z[0].abs() - 1.).abs() < 1e-12);
        }
    }
}
