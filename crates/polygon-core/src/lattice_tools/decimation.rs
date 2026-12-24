use super::*;

pub(super) fn ordered_contains(values: &[usize], x: usize) -> bool {
    values.contains(&x)
}

pub(super) fn ordered_push_unique(values: &mut Vec<usize>, x: usize) {
    if !ordered_contains(values, x) {
        values.push(x);
    }
}

pub(super) fn ordered_remove(values: &mut Vec<usize>, x: usize) {
    if let Some(pos) = values.iter().position(|&v| v == x) {
        values.remove(pos);
    }
}

pub(super) fn ordered_intersection_into(a: &[usize], b: &[usize], out: &mut Vec<usize>) {
    out.clear();
    for &x in a {
        if ordered_contains(b, x) {
            out.push(x);
        }
    }
}

pub(super) fn neighbors_into(v: usize, faces: &[[usize; 3]], incident: &[Vec<usize>], out: &mut Vec<usize>) {
    out.clear();
    for &fi in &incident[v] {
        for &w in &faces[fi] {
            if w != v {
                ordered_push_unique(out, w);
            }
        }
    }
}

#[derive(Clone, Copy)]
struct HeapEdge {
    a: usize,
    b: usize,
    cost: f64,
    va: usize,
    vb: usize,
    seq: u64,
}

struct EdgeHeap {
    data: Vec<HeapEdge>,
    seq: u64,
}

impl EdgeHeap {
    fn new() -> Self {
        Self {
            data: Vec::new(),
            seq: 0,
        }
    }
    fn push(
        &mut self,
        a: usize,
        b: usize,
        points: &[[f64; 3]],
        versions: &[usize],
        active: &[bool],
    ) {
        if a == b || !active[a] || !active[b] {
            return;
        }
        let dx = points[a][0] - points[b][0];
        let dy = points[a][1] - points[b][1];
        let dz = points[a][2] - points[b][2];
        let cost = (dx * dx + dy * dy + dz * dz).sqrt();
        let item = HeapEdge {
            a,
            b,
            cost,
            va: versions[a],
            vb: versions[b],
            seq: self.seq,
        };
        self.seq += 1;

        let mut i = self.data.len();
        self.data.push(item);
        while i > 0 {
            let parent = (i - 1) >> 1;
            let p = self.data[parent];
            if p.cost < item.cost || (p.cost == item.cost && p.seq <= item.seq) {
                break;
            }
            self.data[i] = p;
            i = parent;
        }
        self.data[i] = item;
    }
    fn pop(&mut self) -> Option<HeapEdge> {
        if self.data.is_empty() {
            return None;
        }
        let first = self.data[0];
        let last = self.data.pop().unwrap();
        if !self.data.is_empty() {
            let mut i = 0;
            while i * 2 + 1 < self.data.len() {
                let left = i * 2 + 1;
                let right = left + 1;
                let mut child = left;
                if right < self.data.len() && self.data[right].cost < self.data[left].cost {
                    child = right;
                }
                if self.data[child].cost >= last.cost {
                    break;
                }
                self.data[i] = self.data[child];
                i = child;
            }
            self.data[i] = last;
        }
        Some(first)
    }
}

fn moved(point: [f64; 3], axis: [f64; 3], length: f64) -> [f64; 3] {
    std::array::from_fn(|k| point[k] + axis[k] * length)
}

/// Unit normal and distance from the origin along it.
pub(super) type Plane = ([f64; 3], f64);
const MAX_SIDES: usize = 64;
/// Ten times the last written digit.
const SPECK: f64 = 1e-5;

fn unit_normal([a, b, c]: [[f64; 3]; 3]) -> Option<([f64; 3], f64)> {
    let normal = cross(sub(b, a), sub(c, a));
    let area = dot(normal, normal).sqrt();
    (area >= 1e-12).then(|| (normal.map(|x| x / area), area))
}

/// Twice the area over the square of the longest side: 0.87 at best, 0 for a line.
fn roundness(triangle: [[f64; 3]; 3]) -> f64 {
    unit_normal(triangle).map_or(0., |(_, area)| area / longest(triangle))
}

/// Square of the longest side.
fn longest(triangle: [[f64; 3]; 3]) -> f64 {
    (0..3).map(|k| squared_length(sub(triangle[(k + 1) % 3], triangle[k]))).fold(0., f64::max)
}

fn squared_length(v: [f64; 3]) -> f64 {
    dot(v, v)
}

/// Planes of the largest faces of a body.
pub(super) fn sides(body: &Mesh) -> Vec<Plane> {
    let mut triangles = body
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|f| {
            let triangle = f.map(|v| std::array::from_fn(|k| body.positions[3 * v + k]));
            unit_normal(triangle).map(|(normal, area)| (normal, dot(normal, triangle[0]), area))
        })
        .collect::<Vec<_>>();
    triangles.sort_by(|a, b| b.2.total_cmp(&a.2));
    let mut sides = Vec::<Plane>::new();
    for (normal, distance, _) in triangles {
        let known = |&(n, d): &Plane| dot(n, normal) > 1. - 1e-10 && (d - distance).abs() < 1e-7;
        if !sides.iter().any(known) {
            sides.push((normal, distance));
            if sides.len() == MAX_SIDES {
                break;
            }
        }
    }
    sides
}

/// Position of a collapsed edge: the point nearest to its middle that stays on the planes of the
/// faces around it. The plain middle cuts every convex arc, so rods lost up to a fifth of their
/// volume. `sides` hold the point exactly; without a common point the edge must stay.
fn collapse_point(middle: [f64; 3], around: &[[[f64; 3]; 3]], sides: &[Plane]) -> Option<[f64; 3]> {
    let mut point = middle;
    let mut fixed: Vec<[f64; 3]> = Vec::new();
    for &(normal, distance) in sides {
        let gap = distance - dot(normal, point);
        let axis = fixed.iter().fold(normal, |axis, &f| moved(axis, f, -dot(f, axis)));
        let length = dot(axis, axis).sqrt();
        if length > 1e-3 {
            let axis = axis.map(|x| x / length);
            point = moved(point, axis, gap / length);
            fixed.push(axis);
        } else if gap.abs() > 1e-7 {
            return None;
        }
    }
    let mut matrix = [[0.; 3]; 3];
    let mut rhs = [0.; 3];
    for &triangle in around {
        let Some((normal, area)) = unit_normal(triangle) else {
            continue;
        };
        let distance = dot(normal, sub(triangle[0], point));
        let free = fixed.iter().fold(normal, |free, &f| moved(free, f, -dot(f, free)));
        for r in 0..3 {
            rhs[r] += area * free[r] * distance;
            for s in 0..3 {
                matrix[r][s] += area * free[r] * free[s];
            }
        }
    }
    let (values, axes) = symmetric_eigen(matrix);
    let largest = values.iter().copied().fold(0., f64::max);
    for (value, axis) in values.into_iter().zip(axes) {
        // Directions that the faces barely constrain keep the middle.
        if value > 1e-9 && value > 1e-2 * largest {
            point = moved(point, axis, dot(axis, rhs) / value);
        }
    }
    Some(point)
}

/// Eigenvalues and unit eigenvectors of a symmetric matrix by Jacobi rotations.
fn symmetric_eigen(mut a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    for _ in 0..12 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() <= f64::EPSILON * (a[p][p].abs() + a[q][q].abs()) {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2. * a[p][q]);
            let t = theta.signum() / (theta.abs() + theta.hypot(1.));
            let c = 1. / t.hypot(1.);
            let s = t * c;
            for row in &mut a {
                (row[p], row[q]) = (c * row[p] - s * row[q], s * row[p] + c * row[q]);
            }
            for k in 0..3 {
                (a[p][k], a[q][k]) = (c * a[p][k] - s * a[q][k], s * a[p][k] + c * a[q][k]);
                (axes[p][k], axes[q][k]) = (c * axes[p][k] - s * axes[q][k], s * axes[p][k] + c * axes[q][k]);
            }
        }
    }
    ([a[0][0], a[1][1], a[2][2]], axes)
}

pub fn decimate(mesh: Mesh, tolerance: f64, target: f64) -> Result<Mesh> {
    decimate_inside(mesh, tolerance, target, &[])
}

/// `decimate` for a mesh cut out of a body: what lies on its `planes` stays on them.
pub(super) fn decimate_inside(mesh: Mesh, tolerance: f64, target: f64, planes: &[Plane]) -> Result<Mesh> {
    if !tolerance.is_finite() || tolerance < 0. {
        return Err(input(
            "Lattice decimation tolerance must be a non-negative finite number.",
        ));
    }
    let target: usize = {
        let t = target;
        if !t.is_finite() {
            return Err(input("Lattice decimation target must be finite."));
        }
        if t < 0. {
            return Err(input("Lattice decimation target must be non-negative."));
        }
        t.floor() as usize
    };
    mesh.validate()?;

    let mut points = (0..mesh.positions.len() / 3)
        .map(|i| std::array::from_fn(|k| mesh.positions[i * 3 + k]))
        .collect::<Vec<_>>();
    let mut faces = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|f| [f[0], f[1], f[2]])
        .collect::<Vec<_>>();

    let mut sides_of = points
        .iter()
        .map(|&p| (0..planes.len()).filter(|&i| (dot(planes[i].0, p) - planes[i].1).abs() < 1e-7).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let mut alive = vec![true; faces.len()];
    let mut active = vec![true; points.len()];
    let mut version = vec![0usize; points.len()];
    let mut radius = vec![0f64; points.len()];
    let mut incident = vec![Vec::<usize>::new(); points.len()];

    for (i, face) in faces.iter().enumerate() {
        for &v in face {
            ordered_push_unique(&mut incident[v], i);
        }
    }

    let mut heap = EdgeHeap::new();
    for face in &faces {
        for i in 0..3 {
            let a = face[i];
            let b = face[(i + 1) % 3];
            if a < b {
                heap.push(a, b, &points, &version, &active);
            } else {
                heap.push(b, a, &points, &version, &active);
            }
        }
    }

    let mut count = faces.len();
    let mut attempts = 0usize;

    // Scratch buffers reused across decimation attempts to avoid a fresh
    // allocation for every edge popped from the heap.
    let mut shared = Vec::new();
    let mut na = Vec::new();
    let mut nb = Vec::new();
    let mut common = Vec::new();
    let mut nv = Vec::new();

    while count > target && !heap.data.is_empty() && attempts < 1_000_000 {
        attempts += 1;
        let e = match heap.pop() {
            Some(edge) => edge,
            None => break,
        };
        let a = e.a;
        let b = e.b;
        if !active[a] || !active[b] || version[a] != e.va || version[b] != e.vb {
            continue;
        }

        ordered_intersection_into(&incident[a], &incident[b], &mut shared);
        if shared.len() != 2 {
            continue;
        }

        neighbors_into(a, &faces, &incident, &mut na);
        neighbors_into(b, &faces, &incident, &mut nb);
        ordered_intersection_into(&na, &nb, &mut common);
        if common.len() != 2 {
            continue;
        }

        let mut affected = Vec::new();
        for &i in &incident[a] {
            ordered_push_unique(&mut affected, i);
        }
        for &i in &incident[b] {
            ordered_push_unique(&mut affected, i);
        }
        let middle = std::array::from_fn(|k| (points[a][k] + points[b][k]) / 2.);
        let mut sides = sides_of[a].clone();
        for &side in &sides_of[b] {
            ordered_push_unique(&mut sides, side);
        }
        let around = affected.iter().map(|&i| faces[i].map(|v| points[v])).collect::<Vec<_>>();
        // The sampler leaves clusters of points closer than the written digits: they always merge.
        let speck = squared_length(sub(points[b], points[a])) < SPECK * SPECK;
        let held = sides.iter().map(|&side| planes[side]).collect::<Vec<_>>();
        let Some(mut point) = collapse_point(middle, if speck { &[] } else { &around }, &held) else {
            continue;
        };
        // Material on one side of a face of the body must not come through it.
        let bounds = planes
            .iter()
            .filter(|(n, d)| around.iter().flatten().all(|&p| dot(*n, p) - d < 1e-7))
            .collect::<Vec<_>>();
        for (normal, distance) in &bounds {
            point = moved(point, *normal, -(dot(*normal, point) - distance).max(0.));
        }
        if bounds.iter().any(|(n, d)| dot(*n, point) - d > 1e-7)
            || held.iter().any(|(n, d)| (dot(*n, point) - d).abs() > 1e-7)
        {
            continue;
        }
        let ra = (point[0] - points[a][0])
            .hypot(point[1] - points[a][1])
            .hypot(point[2] - points[a][2]);
        let rb = (point[0] - points[b][0])
            .hypot(point[1] - points[b][1])
            .hypot(point[2] - points[b][2]);
        let radius_new = (radius[a] + ra).max(radius[b] + rb);
        if radius_new > tolerance {
            continue;
        }

        let mut valid = true;
        for &i in &affected {
            if ordered_contains(&shared, i) {
                continue;
            }
            let f = faces[i];
            let old = [points[f[0]], points[f[1]], points[f[2]]];
            if speck && (roundness(old) < 1e-3 || longest(old) < SPECK * SPECK) {
                continue;
            }
            // Both ends move, so the faces of either can flip.
            let next = f.map(|v| if v == a || v == b { point } else { points[v] });
            let n = cross(sub(old[1], old[0]), sub(old[2], old[0]));
            let m = cross(sub(next[1], next[0]), sub(next[2], next[0]));
            let nn = dot(n, n);
            let nm = dot(m, m);
            // A needle may only improve, and never to a shape that export rounds into a line.
            let quality = roundness(next);
            let needle = quality < 1e-3 || quality < 0.02 && quality <= roundness(old);
            if nm < 1e-16 || needle || dot(n, m) < 0.2 * nn.sqrt() * nm.sqrt() {
                valid = false;
                break;
            }
        }
        if !valid {
            continue;
        }

        let mut touched = na.clone();
        for &x in &nb {
            ordered_push_unique(&mut touched, x);
        }
        ordered_push_unique(&mut touched, a);
        ordered_push_unique(&mut touched, b);

        for &i in &affected {
            for &w in &faces[i] {
                ordered_remove(&mut incident[w], i);
            }
        }

        points[a] = point;
        radius[a] = radius_new;
        sides_of[a] = sides;
        active[b] = false;

        for &i in &affected {
            if ordered_contains(&shared, i) {
                if alive[i] {
                    alive[i] = false;
                    count -= 1;
                }
            } else {
                let f = &mut faces[i];
                for value in f.iter_mut().take(3) {
                    if *value == b {
                        *value = a;
                    }
                }
                for &w in f.iter() {
                    ordered_push_unique(&mut incident[w], i);
                }
            }
        }

        for &v in &touched {
            version[v] += 1;
        }
        for &v in &touched {
            if !active[v] {
                continue;
            }
            neighbors_into(v, &faces, &incident, &mut nv);
            for &neighbor in &nv {
                heap.push(v, neighbor, &points, &version, &active);
            }
        }
    }

    let mut positions = Vec::new();
    let mut indices = Vec::new();
    let mut mapping = BTreeMap::<usize, usize>::new();

    for i in 0..faces.len() {
        if !alive[i] {
            continue;
        }
        for &v in &faces[i] {
            if !active[v] {
                continue;
            }
            let id = match mapping.get(&v) {
                Some(&id) => id,
                None => {
                    let id = positions.len() / 3;
                    mapping.insert(v, id);
                    let p = points[v];
                    positions.extend([
                        (p[0] * 1_000_000.).round() / 1_000_000.,
                        (p[1] * 1_000_000.).round() / 1_000_000.,
                        (p[2] * 1_000_000.).round() / 1_000_000.,
                    ]);
                    id
                }
            };
            indices.push(id);
        }
    }

    Ok(Mesh {
        positions,
        indices,
        uv: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh_shell::{ShellStyle, lattice};
    use crate::solid::primitives::cube;

    fn volume(mesh: &Mesh) -> f64 {
        let report = mesh.inspect().unwrap();
        assert!(report.closed && report.degenerate_triangles == 0, "{} {} {report:?}", mesh.indices.len(), mesh.positions.len());
        report.signed_volume_mm3
    }

    #[test]
    fn rods_keep_their_thickness_and_end_on_the_faces_of_the_body() {
        let body = cube([16., 12., 10.], false).unwrap();
        let nodes = vec![[8., 6., 0.], [8., 6., 10.], [0., 6., 5.], [16., 6., 5.], [8., 0., 5.], [8., 12., 5.]];
        let edges = vec![[0, 1], [2, 3], [4, 5], [0, 3]];
        let style = ShellStyle { skin: 0., organic: false, open_top: false, wall_depth: 0., keep_core: false };
        let step = 3.2 / 3.;
        let planes = sides(&body);
        let sampled = lattice(&body, nodes, edges, 1.6, step, style).unwrap().mesh;
        let reduced = decimate_inside(sampled.clone(), step * 1.5, 600., &planes).unwrap();
        assert!(reduced.indices.len() < sampled.indices.len() / 2);
        assert!((volume(&reduced) / volume(&sampled) - 1.).abs() < 0.01);
        for (axis, size) in [16., 12., 10.].into_iter().enumerate() {
            let along = reduced.positions.iter().skip(axis).step_by(3).copied();
            assert_eq!(along.clone().fold(f64::MAX, f64::min), 0.);
            assert_eq!(along.fold(f64::MIN, f64::max), size);
        }
    }

    #[test]
    fn a_sampled_rod_has_the_volume_of_a_round_one() {
        let body = cube([16., 12., 10.], false).unwrap();
        let style = ShellStyle { skin: 0., organic: false, open_top: false, wall_depth: 0., keep_core: false };
        let exact = std::f64::consts::PI * 1.6 * 1.6 * 10.;
        // Straight, slanted: the slanted rod is cut by both faces at the same angle.
        for end in [[8f64, 6.], [11., 8.]] {
            for step in [3.2 / 3., 0.8, 0.5] {
                let from = [16. - end[0], 12. - end[1]];
                // The rod goes past both faces, so that its rounded ends are cut off.
                let nodes = vec![
                    [from[0] * 1.5 - end[0] * 0.5, from[1] * 1.5 - end[1] * 0.5, -5.],
                    [end[0] * 1.5 - from[0] * 0.5, end[1] * 1.5 - from[1] * 0.5, 15.],
                ];
                let slope = ((end[0] - from[0]).powi(2) + (end[1] - from[1]).powi(2)) / 100.;
                let sampled = lattice(&body, nodes, vec![[0, 1]], 1.6, step, style).unwrap().mesh;
                assert!((volume(&sampled) / (exact * (1. + slope).sqrt()) - 1.).abs() < 0.03);
            }
        }
    }

    #[test]
    fn clusters_of_points_closer_than_the_written_digits_merge() {
        let body = cube([16., 12., 10.], false).unwrap();
        let style = ShellStyle { skin: 0., organic: false, open_top: false, wall_depth: 0., keep_core: false };
        for pattern in ["spatial", "bcc"] {
            for step in [0.4, 0.45, 0.55, 0.7, 0.9] {
                let g = crate::lattice_tools::graph(body.clone(), 10., 0., 42., pattern, true).unwrap();
                let sampled = lattice(&body, g.nodes, g.edges, 1.6, step, style).unwrap().mesh;
                let reduced = decimate_inside(sampled.clone(), step * 1.5, 2600., &sides(&body)).unwrap();
                assert!((volume(&reduced) / volume(&sampled) - 1.).abs() < 0.02, "{pattern} {step}");
            }
        }
    }
}
