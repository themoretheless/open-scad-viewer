//! A section turned around an axis while it grows or shrinks about one of its points.
use super::*;

/// How the size of a section changes over an angle. It is even in the parameter of equal
/// arcs of a quarter at most, so every surface stays rational.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Growth {
    /// The point of the section that stays.
    pub(crate) at: [f64; 2],
    pub(crate) extent: f64,
    /// Sizes at the angle zero and at the extent.
    pub(crate) sizes: [f64; 2],
}

type Homogeneous = [f64; 3];

/// A stretch of one arc: weighted poles of its circle and the sizes at its ends.
struct Stretch {
    poles: [Homogeneous; 3],
    sizes: [f64; 2],
    angles: [f64; 2],
}

fn mix(a: Homogeneous, b: Homogeneous, t: f64) -> Homogeneous {
    std::array::from_fn(|k| (1. - t) * a[k] + t * b[k])
}

impl Growth {
    fn arcs(&self) -> usize {
        ((self.extent / std::f64::consts::FRAC_PI_2 - 1e-9).ceil() as usize).max(1)
    }

    /// The arc of an angle and the parameter there, also a little before and behind.
    fn place(&self, angle: f64) -> (usize, f64) {
        let step = self.extent / self.arcs() as f64;
        let k = (angle / step).floor().clamp(0., (self.arcs() - 1) as f64);
        (k as usize, self.within(k as usize, angle))
    }

    fn within(&self, arc: usize, angle: f64) -> f64 {
        let step = self.extent / self.arcs() as f64;
        let middle = (arc as f64 + 0.5) * step;
        let far = (0.5 * (angle - middle)).clamp(-1.57, 1.57);
        0.5 * (far.tan() / (0.25 * step).tan() + 1.)
    }

    pub(crate) fn size(&self, angle: f64) -> f64 {
        let (k, t) = self.place(angle);
        self.size_in(k, t)
    }

    fn size_in(&self, arc: usize, t: f64) -> f64 {
        let [a, b] = self.sizes;
        a + (b - a) * (arc as f64 + t) / self.arcs() as f64
    }

    fn stretches(&self, low: f64, high: f64) -> Result<Vec<Stretch>> {
        let step = self.extent / self.arcs() as f64;
        let (first, last) = (self.place(low).0, self.place(high).0);
        let mut out = Vec::new();
        for k in first..=last {
            let a = if k == first { low } else { k as f64 * step };
            let b = if k == last {
                high
            } else {
                (k + 1) as f64 * step
            };
            if b - a <= 1e-9 {
                continue;
            }
            let (from, to) = (k as f64 * step, (k + 1) as f64 * step);
            let (middle, half) = (0.5 * (from + to), (0.5 * step).cos());
            let base = [
                [from.cos(), from.sin(), 1.],
                [middle.cos(), middle.sin(), half],
                [to.cos(), to.sin(), 1.],
            ];
            let exact = |angle: f64, end: f64, t: f64| if angle == end { t } else { f64::NAN };
            let place = |angle: f64| {
                let known = exact(angle, from, 0.).max(exact(angle, to, 1.));
                if known.is_nan() {
                    self.within(k, angle)
                } else {
                    known
                }
            };
            let (s, t) = (place(a), place(b));
            // The polar form of the arc: the same circle over another range.
            let polar = |s: f64, t: f64| mix(mix(base[0], base[1], s), mix(base[1], base[2], s), t);
            let poles = [polar(s, s), polar(s, t), polar(t, t)];
            if poles.iter().any(|p| p[2] <= 1e-3) {
                return Err(Error::new(
                    "BREP_UNSUPPORTED",
                    "A stretch of a turned section is wider than half a circle",
                ));
            }
            out.push(Stretch {
                poles,
                sizes: [self.size_in(k, s), self.size_in(k, t)],
                angles: [a, b],
            });
        }
        Ok(out)
    }

    /// A point of the section at another size.
    fn sized(&self, p: &[f64], size: f64) -> [f64; 2] {
        [0, 1].map(|k| self.at[k] + size * (p[k] - self.at[k]))
    }

    /// Weighted poles of the path of a point of the section, of degree three.
    fn path(&self, stretch: &Stretch, p: &[f64]) -> [[f64; 4]; 4] {
        let c = &stretch.poles;
        let times = |[a, b]: [f64; 2]| -> [Homogeneous; 4] {
            std::array::from_fn(|j| {
                std::array::from_fn(|k| match j {
                    0 => a * c[0][k],
                    1 => (b * c[0][k] + 2. * a * c[1][k]) / 3.,
                    2 => (2. * b * c[1][k] + a * c[2][k]) / 3.,
                    _ => b * c[2][k],
                })
            })
        };
        let (whole, part) = (times([1.; 2]), times(stretch.sizes));
        let (r, z) = (p[0] - self.at[0], p[1] - self.at[1]);
        std::array::from_fn(|j| {
            let (e, m) = (whole[j], part[j]);
            [
                self.at[0] * e[0] + r * m[0],
                self.at[0] * e[1] + r * m[1],
                self.at[1] * e[2] + z * m[2],
                e[2],
            ]
        })
    }

    /// The path of a point of the section between two angles.
    pub(crate) fn line(&self, p: [f64; 2], low: f64, high: f64) -> Result<Curve> {
        let mut out = Curve {
            degree: 3,
            knots: vec![0.; 4],
            control_points: Vec::new(),
            weights: Vec::new(),
            periodic: false,
        };
        let stretches = self.stretches(low, high)?;
        for (i, stretch) in stretches.iter().enumerate() {
            let path = curve(self.path(stretch, &p));
            let skip = usize::from(i > 0);
            out.control_points
                .extend(path.control_points.into_iter().skip(skip));
            out.weights.extend(path.weights.into_iter().skip(skip));
            let more = if i + 1 == stretches.len() { 4 } else { 3 };
            out.knots.extend(vec![(i + 1) as f64; more]);
        }
        Ok(out)
    }
}

fn curve(poles: [[f64; 4]; 4]) -> Curve {
    Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: (poles.iter())
            .map(|p| vec![p[0] / p[3], p[1] / p[3], p[2] / p[3]])
            .collect(),
        weights: poles.iter().map(|p| p[3]).collect(),
        periodic: false,
    }
}

/// The body of a section of single spans over `0..1` between two angles.
pub(crate) fn revolve_sized(wire: &[Curve], law: &Growth, low: f64, high: f64) -> Result<Model> {
    let stretches = law.stretches(low, high)?;
    let widest = (stretches.iter().flat_map(|s| s.sizes)).fold(0., f64::max);
    let nodes: Vec<(f64, f64)> = (stretches.iter())
        .map(|s| (s.angles[0], s.sizes[0]))
        .chain(stretches.last().map(|s| (s.angles[1], s.sizes[1])))
        .collect();
    let reaches = |c: &Curve| (c.control_points.iter()).any(|p| law.sized(p, widest)[0] <= 0.);
    if nodes.len() < 2 || law.at[0] <= 0. || wire.iter().any(reaches) {
        return Err(Error::new(
            "BREP_UNSUPPORTED",
            "A turned section reaches its axis",
        ));
    }
    let ways: Vec<[f64; 2]> = nodes.iter().map(|(a, _)| [a.cos(), a.sin()]).collect();
    // The section where a node is, in its own plane.
    let flat = |c: &Curve, size: f64| {
        let mut c = c.clone();
        (c.control_points.iter_mut()).for_each(|p| *p = law.sized(p, size).to_vec());
        c
    };
    let mut build = Builder::new();
    let mut rings: Vec<Vec<usize>> = Vec::new();
    for c in wire {
        let mut ring = Vec::new();
        for ((_, size), way) in nodes.iter().zip(&ways) {
            let [r, z] = law.sized(&c.control_points[0], *size);
            ring.push(build.model.vertices.len());
            build.model.vertices.push(Vertex {
                point: [r * way[0], r * way[1], z],
            });
        }
        rings.push(ring);
    }
    for (j, section) in wire.iter().enumerate() {
        let next = (j + 1) % wire.len();
        let start = &section.control_points[0];
        let end = &section.control_points[section.degree];
        let meridian = |i: usize| {
            let mut c = flat(section, nodes[i].1);
            for p in &mut c.control_points {
                *p = vec![p[0] * ways[i][0], p[0] * ways[i][1], p[1]];
            }
            c
        };
        let stays = |p: &[f64]| (0..2).all(|k| (p[k] - law.at[k]).abs() <= 1e-12);
        for (i, stretch) in stretches.iter().enumerate() {
            let corners = [
                rings[j][i],
                rings[j][i + 1],
                rings[next][i + 1],
                rings[next][i],
            ];
            let curves = [
                curve(law.path(stretch, start)),
                meridian(i + 1),
                reversed(curve(law.path(stretch, end))),
                reversed(meridian(i)),
            ];
            let knots_v = section.knots.clone();
            if section.degree == 1 && (stays(start) || stays(end)) {
                // It moves within a figure around the axis: the figure keeps its own even
                // net, and the boundary gets the slope.
                let even = flat(section, widest);
                let c = &stretch.poles;
                let surface = Surface {
                    degree_u: 2,
                    degree_v: 1,
                    knots_u: vec![0., 0., 0., 1., 1., 1.],
                    knots_v,
                    control_points: (c.iter())
                        .map(|a| {
                            (even.control_points.iter())
                                .map(|b| vec![b[0] * a[0] / a[2], b[0] * a[1] / a[2], b[1]])
                                .collect()
                        })
                        .collect(),
                    weights: c.iter().map(|a| vec![a[2]; 2]).collect(),
                    periodic_u: false,
                    periodic_v: false,
                };
                let part = stretch.sizes.map(|s| s / widest);
                let [from, to] = if stays(start) {
                    [[0.; 2], part]
                } else {
                    [part.map(|s| 1. - s), [1.; 2]]
                };
                let uv = [[0., from[0]], [1., from[1]], [1., to[1]], [0., to[0]]];
                let uses = (curves.into_iter().enumerate())
                    .map(|(k, c)| {
                        let after = (k + 1) % 4;
                        let track = line(uv[k].to_vec(), uv[after].to_vec());
                        build.coedge(corners[k], corners[after], c, track)
                    })
                    .collect();
                let outer = build.wire(uses);
                build.face(surface, outer, vec![], false);
                continue;
            }
            let paths: Vec<_> = (section.control_points.iter())
                .map(|p| law.path(stretch, p))
                .collect();
            let surface = Surface {
                degree_u: 3,
                degree_v: section.degree,
                knots_u: vec![0., 0., 0., 0., 1., 1., 1., 1.],
                knots_v,
                control_points: (0..4)
                    .map(|u| {
                        (paths.iter())
                            .map(|p| (0..3).map(|k| p[u][k] / p[u][3]).collect())
                            .collect()
                    })
                    .collect(),
                weights: (0..4)
                    .map(|u| {
                        (paths.iter().zip(&section.weights))
                            .map(|(p, w)| p[u][3] * w)
                            .collect()
                    })
                    .collect(),
                periodic_u: false,
                periodic_v: false,
            };
            build.rectangular_patch(surface, corners, curves);
        }
    }
    let last = nodes.len() - 1;
    for (i, reverse) in [(0, false), (last, true)] {
        let section: Vec<Curve> = wire.iter().map(|c| flat(c, nodes[i].1)).collect();
        let ring: Vec<usize> = rings.iter().map(|r| r[i]).collect();
        build.analytic_cap(&section, &ring, ways[i], reverse);
    }
    build.finish()
}
