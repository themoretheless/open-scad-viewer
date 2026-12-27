//! Removes what the infinitesimal displacement leaves behind: coincident vertices,
//! pairs of opposite triangles and triangles without a height.
use super::{Broken, Triangle};
use crate::solid::boolean::{Point, operation::Vertices};
use crate::{cross, dot, norm, sub};
use rustc_hash::FxHashMap;
use std::collections::{BTreeMap, BinaryHeap};

pub(super) struct Soup {
    pub points: Vec<Point>,
    pub triangles: Vec<Triangle>,
    pub tags: Vec<u32>,
}

/// Share of the tolerance below which a height is rounding. A face of the size of the tolerance
/// itself is kept: taking its corner away could bend the face behind it by as much.
const FLAT: f64 = 0.01;

impl Soup {
    fn keep(&mut self, wanted: impl Fn(usize) -> bool) {
        let mut at = 0;
        self.triangles.retain(|_| (wanted(at), at += 1).0);
        at = 0;
        self.tags.retain(|_| (wanted(at), at += 1).0);
    }
}

/// The corner of a triangle that lies on the opposite edge.
fn flat_corner(points: &[Point], t: Triangle, eps: f64) -> Option<usize> {
    let p = t.map(|v| points[v]);
    let apex = (0..3).max_by(|&i, &j| {
        let length = |k: usize| norm(sub(p[(k + 2) % 3], p[(k + 1) % 3]));
        length(i).total_cmp(&length(j))
    })?;
    let base = sub(p[(apex + 2) % 3], p[(apex + 1) % 3]);
    let height = norm(cross(base, sub(p[apex], p[(apex + 1) % 3]))) / norm(base);
    (height <= FLAT * eps).then_some(apex)
}

/// Opposite triangles over the same corners enclose nothing.
fn cancel(soup: &mut Soup) -> Result<(), Broken> {
    let mut faces = BTreeMap::<Triangle, (i32, usize, usize)>::new();
    for (i, t) in soup.triangles.iter().enumerate() {
        let mut key = *t;
        key.sort_unstable();
        let even = [[t[0], t[1], t[2]], [t[1], t[2], t[0]], [t[2], t[0], t[1]]].contains(&key);
        let entry = faces.entry(key).or_insert((0, i, i));
        entry.0 += if even { 1 } else { -1 };
        *(if even { &mut entry.1 } else { &mut entry.2 }) = i;
    }
    if faces.len() == soup.triangles.len() {
        return Ok(());
    }
    let mut kept = Vec::new();
    for (count, even, odd) in faces.into_values() {
        match count {
            0 => {}
            1 => kept.push(even),
            -1 => kept.push(odd),
            _ => return Err(Broken("a face is covered twice")),
        }
    }
    kept.sort_unstable();
    soup.triangles = kept.iter().map(|&i| soup.triangles[i]).collect();
    soup.tags = kept.iter().map(|&i| soup.tags[i]).collect();
    Ok(())
}

pub(super) fn clean(mut soup: Soup, eps: f64) -> Result<Soup, Broken> {
    let mut vertices = Vertices::new(eps);
    let ids: Vec<usize> = soup.points.iter().map(|&p| vertices.insert(p)).collect();
    let mut tags = Vec::with_capacity(soup.tags.len());
    let mut triangles = Vec::with_capacity(soup.triangles.len());
    for (t, tag) in soup.triangles.iter().zip(&soup.tags) {
        let t = t.map(|v| ids[v]);
        if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
            triangles.push(t);
            tags.push(*tag);
        }
    }
    soup = Soup {
        points: vertices.points,
        triangles,
        tags,
    };
    cancel(&mut soup)?;
    flatten(&mut soup, eps)?;
    cancel(&mut soup)?;
    drop_films(&mut soup, eps);
    Ok(soup)
}

/// Longest edge of a flat face, longest first in the queue: every step replaces it by shorter ones.
#[derive(PartialEq)]
struct Flat {
    length: f64,
    face: usize,
}
impl Eq for Flat {}
impl Ord for Flat {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.length
            .total_cmp(&other.length)
            .then(other.face.cmp(&self.face))
    }
}
impl PartialOrd for Flat {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Gives the corner of every flat face to the face behind its long edge.
fn flatten(soup: &mut Soup, eps: f64) -> Result<(), Broken> {
    let flat = |soup: &Soup, face: usize| {
        let t = soup.triangles[face];
        flat_corner(&soup.points, t, eps).map(|apex| Flat {
            length: norm(sub(
                soup.points[t[(apex + 1) % 3]],
                soup.points[t[(apex + 2) % 3]],
            )),
            face,
        })
    };
    let mut queue: BinaryHeap<Flat> = (0..soup.triangles.len())
        .filter_map(|i| flat(soup, i))
        .collect();
    if queue.is_empty() {
        return Ok(());
    }
    // Directed edges with their faces; coincident surfaces may use one twice.
    let mut edges = FxHashMap::<(usize, usize), Vec<usize>>::default();
    let sides = |t: Triangle| (0..3).map(move |k| (t[k], t[(k + 1) % 3]));
    for (i, t) in soup.triangles.iter().enumerate() {
        for side in sides(*t) {
            edges.entry(side).or_default().push(i);
        }
    }
    let mut gone = vec![false; soup.triangles.len()];
    let mut budget = 256 * queue.len() + 1024;
    while let Some(Flat { length, face: i }) = queue.pop() {
        if gone[i] || flat(soup, i).is_none_or(|now| now.length != length) {
            continue;
        }
        budget -= 1;
        if budget == 0 {
            return Err(Broken("thin faces do not disappear"));
        }
        let t = soup.triangles[i];
        let Some(apex) = flat_corner(&soup.points, t, eps) else {
            continue;
        };
        // The face behind the long edge takes the corner that lies on that edge.
        let (c, a, b) = (t[apex], t[(apex + 1) % 3], t[(apex + 2) % 3]);
        let behind = edges.get(&(b, a)).map_or(&[][..], Vec::as_slice);
        let opposite = behind
            .iter()
            .copied()
            .find(|&j| soup.triangles[j].contains(&c));
        let Some(j) = opposite.or_else(|| behind.iter().copied().min()) else {
            return Err(Broken("a thin face has no neighbour to join"));
        };
        let other = soup.triangles[j];
        for (face, old) in [(i, t), (j, other)] {
            for side in sides(old) {
                if let Some(list) = edges.get_mut(&side) {
                    list.retain(|&f| f != face);
                }
            }
        }
        if opposite.is_some() {
            (gone[i], gone[j]) = (true, true);
            continue;
        }
        let Some(&d) = other.iter().find(|v| **v != a && **v != b) else {
            return Err(Broken("a face repeats a corner"));
        };
        soup.triangles[i] = [c, a, d];
        soup.triangles[j] = [b, c, d];
        soup.tags[i] = soup.tags[j];
        for face in [i, j] {
            for side in sides(soup.triangles[face]) {
                edges.entry(side).or_default().push(face);
            }
            queue.extend(flat(soup, face));
        }
    }
    soup.keep(|i| !gone[i]);
    Ok(())
}

/// Drops separate pieces without a thickness: the solids only touch there.
fn drop_films(soup: &mut Soup, eps: f64) {
    let mut parent: Vec<usize> = (0..soup.points.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for t in &soup.triangles {
        for k in 1..3 {
            let (a, b) = (root(&mut parent, t[0]), root(&mut parent, t[k]));
            parent[a.max(b)] = a.min(b);
        }
    }
    let mut size = FxHashMap::<usize, (f64, f64)>::default();
    for t in &soup.triangles {
        let owner = root(&mut parent, t[0]);
        let base = soup.points[owner];
        let [a, b, c] = t.map(|v| sub(soup.points[v], base));
        let n = cross(sub(b, a), sub(c, a));
        let entry = size.entry(owner).or_default();
        entry.0 += dot(a, n) / 6.;
        entry.1 += norm(n) / 2.;
    }
    let owners: Vec<usize> = soup
        .triangles
        .iter()
        .map(|t| root(&mut parent, t[0]))
        .collect();
    soup.keep(|i| size[&owners[i]].0.abs() > 2. * eps * size[&owners[i]].1);
}
