//! Convex hull by insertion of points in sorted order. The face behind a new point is reached
//! by walking over neighbouring faces, and only the faces the point sees are replaced, so the
//! cost follows the size of the change instead of the size of the hull.
use crate::{cross, dot, norm, sub};
use rustc_hash::FxHashMap;

type P = [f64; 3];
type Face = [usize; 3];

struct Plate {
    corners: Face,
    /// Face behind the edge from corner `k` to the next one.
    beyond: Face,
    normal: P,
    limit: f64,
    alive: bool,
}

struct Hull<'a> {
    points: &'a [P],
    center: P,
    eps: f64,
    slack: f64,
    plates: Vec<Plate>,
}

impl Hull<'_> {
    fn add(&mut self, corners: Face, beyond: Face) {
        let [a, b, c] = corners.map(|i| self.points[i]);
        let (u, v) = (sub(b, a), sub(c, a));
        let normal = cross(u, v);
        // The normal of a sliver is mostly rounding; it may not claim a point it cannot place.
        let limit = self.eps * (norm(normal) + 1e-5 * norm(u) * norm(v));
        self.plates.push(Plate {
            corners,
            beyond,
            normal,
            limit,
            alive: true,
        });
    }

    fn sees(&self, face: usize, p: P) -> bool {
        let plate = &self.plates[face];
        dot(plate.normal, sub(p, self.points[plate.corners[0]])) > plate.limit
    }

    /// The face that the ray from the middle of the hull to `p` leaves through.
    fn toward(&self, mut face: usize, p: P) -> Option<usize> {
        let ray = sub(p, self.center);
        for _ in 0..256 + self.plates.len() {
            let plate = &self.plates[face];
            let corner = plate.corners.map(|i| sub(self.points[i], self.center));
            let (side, k) = (0..3)
                .map(|k| (dot(cross(corner[k], corner[(k + 1) % 3]), ray), k))
                .min_by(|a, b| a.0.total_cmp(&b.0))?;
            // On an edge rounding would send the walk back and forth.
            if side >= -self.slack {
                return Some(face);
            }
            face = plate.beyond[k];
        }
        None
    }

    /// Adds one point. `None` when rounding leaves no simple outline around the faces it sees.
    fn insert(&mut self, id: usize, from: usize) -> Option<()> {
        let p = self.points[id];
        let below = self.toward(from, p)?;
        let near = std::iter::once(below).chain(self.plates[below].beyond);
        let Some(first) = near.into_iter().find(|&f| self.sees(f, p)) else {
            return Some(());
        };
        let mut seen = vec![first];
        let mut outline: Vec<(usize, usize, usize)> = Vec::new();
        self.plates[first].alive = false;
        let mut at = 0;
        loop {
            while let Some(&face) = seen.get(at) {
                at += 1;
                for k in 0..3 {
                    let next = self.plates[face].beyond[k];
                    if !self.plates[next].alive {
                        continue;
                    }
                    if self.sees(next, p) {
                        self.plates[next].alive = false;
                        seen.push(next);
                    } else {
                        let corners = self.plates[face].corners;
                        outline.push((corners[k], corners[(k + 1) % 3], next));
                    }
                }
            }
            // A face reached before its neighbour was found visible is no longer on the outline.
            outline.retain(|&(_, _, next)| self.plates[next].alive);
            // A new face would fold over one that lies in a plane with the point within the
            // tolerance: that one has to give way as well.
            for &(x, y, next) in &outline {
                let corner = self.points[x];
                let turn = dot(
                    cross(sub(self.points[y], corner), sub(p, corner)),
                    sub(self.center, corner),
                );
                if turn > 0. && self.plates[next].alive {
                    self.plates[next].alive = false;
                    seen.push(next);
                }
            }
            if at == seen.len() {
                break;
            }
        }
        outline.sort_unstable();
        let base = self.plates.len();
        let starts: FxHashMap<usize, usize> = outline
            .iter()
            .enumerate()
            .map(|(i, &(x, _, _))| (x, base + i))
            .collect();
        let ends: FxHashMap<usize, usize> = outline
            .iter()
            .enumerate()
            .map(|(i, &(_, y, _))| (y, base + i))
            .collect();
        if starts.len() != outline.len() || ends.len() != outline.len() {
            return None;
        }
        for (i, &(x, y, next)) in outline.iter().enumerate() {
            self.add([x, y, id], [next, *starts.get(&y)?, *ends.get(&x)?]);
            let back = &mut self.plates[next];
            let k = (0..3).find(|&k| back.corners[k] == y && back.corners[(k + 1) % 3] == x)?;
            back.beyond[k] = base + i;
        }
        Some(())
    }
}

/// Faces of the hull of `points` grown from an outward tetrahedron, in the order they appear.
/// `None` when rounding spoils the outline of a point, or above `most` faces.
pub(super) async fn grow(
    points: &[P],
    start: [Face; 4],
    center: P,
    eps: f64,
    most: usize,
) -> Option<Vec<Face>> {
    let size = eps * 1e10;
    let mut hull = Hull {
        points,
        center,
        eps,
        slack: 1e-14 * size * size * size,
        plates: Vec::new(),
    };
    for (i, face) in start.iter().enumerate() {
        let mut beyond = [usize::MAX; 3];
        for (k, slot) in beyond.iter_mut().enumerate() {
            let (x, y) = (face[k], face[(k + 1) % 3]);
            *slot = (0..4).find(|&j| {
                j != i && (0..3).any(|l| start[j][l] == y && start[j][(l + 1) % 3] == x)
            })?;
        }
        hull.add(*face, beyond);
    }
    let (mut alive, mut dead) = (0, 0);
    for id in 0..points.len() {
        let from = (dead..hull.plates.len())
            .rev()
            .find(|&f| hull.plates[f].alive)?;
        hull.insert(id, from)?;
        if id % 1024 == 1023 {
            crate::pause::pause().await;
        }
        if id % 256 == 0 {
            alive = hull.plates.iter().filter(|p| p.alive).count();
            dead = hull.plates.iter().position(|p| p.alive)?;
        }
        if alive > most {
            return None;
        }
    }
    let faces: Vec<Face> = hull
        .plates
        .iter()
        .filter(|p| p.alive)
        .map(|p| p.corners)
        .collect();
    (faces.len() <= most).then_some(faces)
}

#[cfg(test)]
mod tests {
    use crate::solid::primitives::{cube, cylinder, hull3, sphere};
    use crate::{Mesh, cross, dot, norm, sub};

    #[test]
    fn every_point_is_behind_every_face() {
        let ball = sphere(2., 40).unwrap();
        let sum = |a: &Mesh, b: &Mesh| Mesh {
            positions: a
                .positions
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| {
                    b.positions
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .flat_map(move |q| [p[0] + q[0], p[1] + q[1], p[2] + q[2]])
                })
                .collect(),
            indices: vec![],
            uv: None,
        };
        let bar = cube([10., 3., 1.], false).unwrap();
        let drum = cylinder(3., 2., 1., 33, true).unwrap();
        for cloud in [
            ball.clone(),
            sum(&bar, &ball),
            sum(&bar, &drum),
            sum(&bar, &bar),
            sum(&drum, &drum),
        ] {
            let mut p = cloud.positions.as_chunks::<3>().0.to_vec();
            p.sort_by(|a, b| a.partial_cmp(b).unwrap());
            p.dedup();
            let made = hull3(&[cloud]).unwrap();
            let report = made.inspect().unwrap();
            assert!(report.closed);
            // Every point is inside every face.
            for t in made.indices.as_chunks::<3>().0 {
                let a = made.point(t[0]).unwrap();
                let n = cross(
                    sub(made.point(t[1]).unwrap(), a),
                    sub(made.point(t[2]).unwrap(), a),
                );
                assert!(p.iter().all(|&q| dot(n, sub(q, a)) <= 1e-8 * norm(n)));
            }
        }
    }

    #[test]
    fn dense_operands_fit() {
        let ball = sphere(10., 200).unwrap();
        let far = ball
            .transform([
                [1., 0., 0., 27.],
                [0., 1., 0., 3.],
                [0., 0., 1., 2.],
                [0., 0., 0., 1.],
            ])
            .unwrap();
        let hull = hull3(&[ball.clone(), far]).unwrap().inspect().unwrap();
        assert!(
            hull.closed && hull.signed_volume_mm3 > 2. * ball.inspect().unwrap().signed_volume_mm3
        );
    }
}
