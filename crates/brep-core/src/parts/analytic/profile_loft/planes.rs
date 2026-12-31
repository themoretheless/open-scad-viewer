//! Loft sections in planes that are not parallel.
//!
//! Two neighbouring planes meet in a line that neither section reaches. The
//! projective map that sends this line to infinity makes the planes parallel
//! and keeps every ruling straight, so the proofs for parallel sections hold
//! for its images. Layers that are not neighbours are told apart by a plane.
use super::{Piece, Ring, refused, station_rings};
use nurbs_core::{Result, curve::Curve};

type P3 = [f64; 3];

/// Planes closer than this to one direction count as parallel.
const PARALLEL: f64 = 1e-9;
/// Planes whose line of intersection is too far to compute with.
const NEARLY_PARALLEL: f64 = 1e-7;
/// Least distance between a section and the plane of its neighbour.
const CLEARANCE: f64 = 1e-7;

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn minus(a: P3, b: P3) -> P3 {
    std::array::from_fn(|k| a[k] - b[k])
}

/// Plane of a section with orthonormal axes. The loft goes along `x` × `y`.
#[derive(Clone, Copy, Debug)]
pub struct LoftPlane {
    pub origin: P3,
    pub x: P3,
    pub y: P3,
}

impl LoftPlane {
    pub fn level(height: f64) -> Self {
        Self {
            origin: [0., 0., height],
            x: [1., 0., 0.],
            y: [0., 1., 0.],
        }
    }

    pub(in super::super) fn normal(&self) -> P3 {
        cross(self.x, self.y)
    }

    pub(super) fn place(&self, p: [f64; 2]) -> P3 {
        std::array::from_fn(|k| self.origin[k] + p[0] * self.x[k] + p[1] * self.y[k])
    }

    pub(super) fn is_valid(&self) -> bool {
        let unit = |a: P3| (dot(a, a) - 1.).abs() <= 1e-9;
        self.origin.iter().all(|c| c.abs() <= 1e6)
            && unit(self.x)
            && unit(self.y)
            && dot(self.x, self.y).abs() <= 1e-9
    }

    /// The affine function `along` · (point − `from`) as a row for x w, y w, w.
    fn row(&self, along: P3, from: P3) -> P3 {
        [
            dot(along, self.x),
            dot(along, self.y),
            dot(along, minus(self.origin, from)),
        ]
    }
}

/// Section of a loft in a plane of its own, given in the coordinates of `plane`,
/// whose normal may point either way.
pub struct LoftSection {
    pub loops: Vec<Vec<Curve>>,
    pub plane: LoftPlane,
}

/// Turn the planes to face along the loft with as little twist between them as
/// possible, and express the boundaries in them.
pub fn face_along(sections: &[LoftSection], tolerance: f64) -> Result<Vec<super::LoftStation>> {
    if !sections.iter().all(|s| s.plane.is_valid()) {
        return Err(refused("Loft planes need orthonormal axes"));
    }
    let mut centres = Vec::with_capacity(sections.len());
    for section in sections {
        let rings = station_rings(&section.loops, tolerance)?;
        centres.push(section.plane.place(rings[0].centre));
    }
    let mut stations: Vec<super::LoftStation> = Vec::with_capacity(sections.len());
    for (i, section) in sections.iter().enumerate() {
        let own = section.plane;
        let normal = own.normal();
        let ahead = match (i, centres.get(1)) {
            (0, Some(next)) => dot(normal, minus(*next, own.origin)),
            _ => dot(normal, minus(own.origin, centres[i.saturating_sub(1)])),
        };
        let normal = normal.map(|c| if ahead < 0. { -c } else { c });
        let x = match stations.last() {
            None => own.x,
            Some(previous) => carried(previous.plane.x, previous.plane.normal(), normal)?,
        };
        let plane = LoftPlane {
            origin: own.origin,
            x,
            y: cross(normal, x),
        };
        let mut loops = section.loops.clone();
        for p in loops
            .iter_mut()
            .flatten()
            .flat_map(|c| &mut c.control_points)
        {
            let turned = |axis: P3| p[0] * dot(own.x, axis) + p[1] * dot(own.y, axis);
            *p = vec![turned(plane.x), turned(plane.y)];
        }
        stations.push(super::LoftStation { loops, plane });
    }
    Ok(stations)
}

/// Direction in the plane of `from` turned the shortest way into that of `to`.
fn carried(x: P3, from: P3, to: P3) -> Result<P3> {
    let cosine = dot(from, to);
    if cosine < -1. + 1e-6 {
        return Err(refused(
            "Two neighbouring loft sections look in opposite directions; check their order, or add a section between them",
        ));
    }
    let axis = cross(from, to);
    let once = cross(axis, x);
    let twice = cross(axis, once);
    let turned: P3 = std::array::from_fn(|k| x[k] + once[k] + twice[k] / (1. + cosine));
    // Remove what rounding left along the normal.
    let off = dot(turned, to);
    let flat: P3 = std::array::from_fn(|k| turned[k] - off * to[k]);
    let length = dot(flat, flat).sqrt();
    Ok(flat.map(|c| c / length))
}

/// Maps of two neighbouring planes onto one plane, in which every section
/// between them is the blend of the two images at the ends of the rulings.
pub(super) struct Images([[P3; 3]; 2]);

impl Images {
    /// `pieces` are all boundaries of both sections.
    pub(super) fn new(planes: [&LoftPlane; 2], pieces: [&[Piece]; 2]) -> Result<Self> {
        let [n0, n1] = planes.map(LoftPlane::normal);
        let line = cross(n0, n1);
        let sine = dot(line, line).sqrt();
        // Ways to go from each section to the other plane.
        let mut rows = [
            planes[0].row(n1.map(|c| -c), planes[1].origin),
            planes[1].row(n0, planes[0].origin),
        ];
        let mut least = f64::INFINITY;
        for (row, pieces) in rows.iter().zip(pieces) {
            for p in pieces.iter().flatten() {
                least = least.min(dot(*row, *p) / p[2]);
            }
        }
        if least.is_nan() || least <= CLEARANCE {
            return Err(refused(
                "A loft section must lie on one side of the next section's plane",
            ));
        }
        if sine <= PARALLEL {
            let from = planes[0].origin;
            return Ok(Self(planes.map(|p| {
                [
                    p.row(planes[0].x, from),
                    p.row(planes[0].y, from),
                    [0., 0., 1.],
                ]
            })));
        }
        if sine <= NEARLY_PARALLEL {
            return Err(refused("Neighbouring loft planes are almost parallel"));
        }
        // Distances from the line, and positions along it.
        for row in &mut rows {
            *row = row.map(|c| c / sine);
        }
        let near = least / sine;
        let along = line.map(|c| c / sine);
        let middle = planes[0].place({
            let p = pieces[0]
                .first()
                .and_then(|p| p.first())
                .ok_or_else(|| refused("A loft section has no boundary"))?;
            [p[0] / p[2], p[1] / p[2]]
        });
        // The images keep the size of what is nearest to the line and shrink
        // everything else, so gaps between images are never too large.
        let mut maps = [[[0.; 3]; 3]; 2];
        for ((map, plane), away) in maps.iter_mut().zip(planes).zip(rows) {
            let place = plane.row(along, middle);
            let hand = if place[0] * away[1] > place[1] * away[0] {
                -near
            } else {
                near
            };
            *map = [
                place.map(|c| c * hand),
                [-near * away[0], -near * away[1], near * (near - away[2])],
                away,
            ];
        }
        Ok(Self(maps))
    }

    pub(super) fn piece(&self, side: usize, piece: &Piece) -> Piece {
        let map = &self.0[side];
        piece.iter().map(|p| map.map(|row| dot(row, *p))).collect()
    }

    pub(super) fn centre(&self, side: usize, ring: &Ring) -> [f64; 2] {
        let p = [ring.centre[0], ring.centre[1], 1.];
        let [x, y, w] = self.0[side].map(|row| dot(row, p));
        [x / w, y / w]
    }
}

/// Prove that layers which are not neighbours never meet. `points` are the
/// control points of every section.
pub(super) fn layers_apart(planes: &[&LoftPlane], points: &[Vec<P3>]) -> Result<()> {
    let range = |stations: [usize; 2], along: P3| {
        stations.iter().flat_map(|&s| &points[s]).fold(
            [f64::INFINITY, f64::NEG_INFINITY],
            |r, p| {
                let d = dot(along, *p);
                [r[0].min(d), r[1].max(d)]
            },
        )
    };
    let centre = |stations: [usize; 2]| -> P3 {
        std::array::from_fn(|k| {
            let axis = std::array::from_fn(|i| if i == k { 1. } else { 0. });
            let [low, high] = range(stations, axis);
            (low + high) / 2.
        })
    };
    let layers = planes.len() - 1;
    for i in 0..layers {
        for j in i + 2..layers {
            let (a, b) = ([i, i + 1], [j, j + 1]);
            let between = minus(centre(b), centre(a));
            let size = dot(between, between).sqrt().max(f64::MIN_POSITIVE);
            let directions = [
                planes[i + 1].normal(),
                planes[j].normal(),
                between.map(|c| c / size),
                [1., 0., 0.],
                [0., 1., 0.],
                [0., 0., 1.],
            ];
            let apart = directions.iter().any(|&along| {
                let (a, b) = (range(a, along), range(b, along));
                a[1] + CLEARANCE < b[0] || b[1] + CLEARANCE < a[0]
            });
            if !apart {
                return Err(refused("Two parts of the loft could meet"));
            }
        }
    }
    Ok(())
}
