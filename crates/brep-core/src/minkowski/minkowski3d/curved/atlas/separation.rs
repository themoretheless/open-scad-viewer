//! Strict separation of every pair of nonincident triangles during the
//! entire deformation. Cache hulls by source patch, never by pair or depth.
use super::*;
use std::cell::OnceCell;
mod axis;
pub(super) fn hulls(patches: &[Patch]) -> Vec<Hull<'_>> {
    patches.iter().map(|p| Hull::new(&p.motion)).collect()
}

/// Try in-plane edges and normals as candidate separating axes.
/// Points and axes use the same positive scaling as for spatial charts.
pub(super) fn projected(a: &[P], b: &[P], n: &P, work: &mut Work) -> Result<bool> {
    if a.is_empty() || b.is_empty() {
        return Ok(false);
    }
    let a = a.iter().map(Point::new).collect::<Vec<_>>();
    let b = b.iter().map(Point::new).collect::<Vec<_>>();
    let normal = Point::new(n).sub(&Point::new(&std::array::from_fn(|_| Q::zero())));
    for v in [&a, &b] {
        for (i, p) in v.iter().enumerate() {
            for q in &v[i + 1..] {
                work.charge(1)?;
                let edge = q.sub(p);
                if separates(&a, &b, &edge) || separates(&a, &b, &cross(&normal, &edge)) {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}
use axis::{Point, cross, separates};

pub(super) struct Hull<'a> {
    motion: &'a [Net; 2],
    vertices: Vec<P>,
    bounds: [[usize; 2]; 3],
    homogeneous: OnceCell<Vec<Point>>,
    center: OnceCell<Point>,
}

impl<'a> Hull<'a> {
    pub(super) fn new(motion: &'a [Net; 2]) -> Self {
        // Preserve order, including repeats between the two endpoint nets:
        // it determines the centroid and the sequence of candidate axes.
        let vertices = motion.iter().flat_map(points).collect::<Vec<_>>();
        let bounds = std::array::from_fn(|k| {
            let mut pair = [0, 0];
            for i in 1..vertices.len() {
                if vertices[i][k] < vertices[pair[0]][k] {
                    pair[0] = i;
                }
                if vertices[i][k] > vertices[pair[1]][k] {
                    pair[1] = i;
                }
            }
            pair
        });
        Self {
            motion,
            vertices,
            bounds,
            homogeneous: OnceCell::new(),
            center: OnceCell::new(),
        }
    }

    fn endpoint(&self, k: usize, end: usize) -> &Q {
        &self.vertices[self.bounds[k][end]][k]
    }
    fn diameter(&self) -> Q {
        (0..3)
            .map(|k| self.endpoint(k, 1) - self.endpoint(k, 0))
            .max()
            .unwrap()
    }
    fn points(&self) -> &[Point] {
        self.homogeneous
            .get_or_init(|| self.vertices.iter().map(Point::new).collect())
    }
    fn center(&self) -> &Point {
        self.center.get_or_init(|| {
            let count = integer(self.vertices.len() as i64);
            Point::new(&std::array::from_fn(|i| {
                self.vertices.iter().map(|p| &p[i]).sum::<Q>() / &count
            }))
        })
    }
}

fn separated(a: &Hull<'_>, b: &Hull<'_>, work: &mut Work) -> Result<bool> {
    for k in 0..3 {
        if a.endpoint(k, 1) < b.endpoint(k, 0) || b.endpoint(k, 1) < a.endpoint(k, 0) {
            return Ok(true);
        }
    }
    let n = a.center().sub(b.center());
    let (a, b) = (a.points(), b.points());
    if separates(a, b, &n) {
        return Ok(true);
    }
    if a.len() >= 3 && b.len() >= 3 {
        for p in [a, b] {
            let n = cross(&p[1].sub(&p[0]), &p[2].sub(&p[0]));
            if separates(a, b, &n) {
                return Ok(true);
            }
            for k in 0..3 {
                work.charge(1)?;
                if separates(a, b, &cross(&n, &p[(k + 1) % 3].sub(&p[k]))) {
                    return Ok(true);
                }
            }
        }
        for i in 0..3 {
            let edge = a[(i + 1) % 3].sub(&a[i]);
            for j in 0..3 {
                work.charge(1)?;
                if separates(a, b, &cross(&edge, &b[(j + 1) % 3].sub(&b[j]))) {
                    return Ok(true);
                }
            }
        }
    }
    for p in [a, b] {
        for i in 0..p.len().min(6) {
            for j in i + 1..p.len().min(6) {
                let edge = p[j].sub(&p[i]);
                for k in j + 1..p.len().min(6) {
                    work.charge(1)?;
                    if separates(a, b, &cross(&edge, &p[k].sub(&p[i]))) {
                        return Ok(true);
                    }
                }
            }
        }
    }
    Ok(false)
}

pub(super) fn disjoint(a: &Hull<'_>, b: &Hull<'_>, depth: u8, work: &mut Work) -> Result<bool> {
    work.charge(1)?;
    if separated(a, b, work)? {
        return Ok(true);
    }
    if depth == 4 {
        return Ok(false);
    }
    let swap = a.diameter() < b.diameter();
    let first = if swap { b } else { a };
    let x = bernstein::subdivide(&first.motion[0], work)?;
    let y = bernstein::subdivide(&first.motion[1], work)?;
    for (x, y) in x.into_iter().zip(y) {
        let motion = [x, y];
        let child = Hull::new(&motion);
        if !(if swap {
            disjoint(a, &child, depth + 1, work)?
        } else {
            disjoint(&child, b, depth + 1, work)?
        }) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
