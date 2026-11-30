//! Clip the union beneath a horizontal and a central inclined section plane.
use super::*;
use num_traits::Signed;
use std::collections::BTreeMap;

impl TransverseProfileSolid {
    /// Compare the active planes on the full x projection of the source.
    /// Each single cut first verifies that all other faces of its box clear
    /// the material. For affine planes the two endpoint comparisons suffice.
    pub fn tighter_profile_cutters<const N: usize>(
        &self,
        material: ProfileMaterial,
        boxes: [&Model; N],
        tolerance: f64,
    ) -> Result<Vec<usize>> {
        let mut heights = Vec::with_capacity(N);
        for m in boxes {
            let cut = self
                .subtract_symmetry_box(material, m, tolerance)?
                .ok_or_else(|| unproved("Unqualified section cutter"))?;
            let face = cut
                .topology
                .faces
                .last()
                .ok_or_else(|| unproved("Missing section plane"))?;
            let mut points = face
                .surface
                .control_points
                .iter()
                .flatten()
                .collect::<Vec<_>>();
            points.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let a = points
                .first()
                .ok_or_else(|| unproved("Empty section plane"))?;
            let b = points.last().unwrap();
            let dx = q(b[0]) - q(a[0]);
            if dx.is_zero() {
                return Err(unproved("Invalid section span"));
            }
            let slope = (q(b[1]) - q(a[1])) / dx;
            let intercept = q(a[1]) - &slope * q(a[0]);
            if points
                .iter()
                .any(|p| q(p[1]) != &intercept + &slope * q(p[0]))
            {
                return Err(unproved("Section face is not an affine y plane"));
            }
            heights.push(self.transverse.ends.map(|x| &intercept + &slope * q(x)));
        }
        Ok(active_plane_indices(&heights))
    }

    pub fn subtract_crossed_boxes<const N: usize>(
        &self,
        material: ProfileMaterial,
        boxes: [&Model; N],
        tol: f64,
    ) -> Result<Option<ProfileMaterialBody>> {
        if material.bits() != 7 || !(2..=3).contains(&N) {
            return Ok(None);
        }
        let part_tol = if N == 3 { tol / 4. } else { tol };
        let mut sections = Vec::new();
        for m in boxes {
            let Some(cut) = self.subtract_symmetry_box(material, m, part_tol)? else {
                return Ok(None);
            };
            let cap = cut
                .topology
                .faces
                .last()
                .ok_or_else(|| unproved("Missing cut face"))?;
            let pts = &cap.surface.control_points;
            let p = pts
                .iter()
                .flatten()
                .min_by(|a, b| a[0].total_cmp(&b[0]))
                .unwrap();
            let r = pts
                .iter()
                .flatten()
                .max_by(|a, b| a[0].total_cmp(&b[0]))
                .unwrap();
            let k = (r[1] - p[1]) / (r[0] - p[0]);
            if !k.is_finite() {
                return Ok(None);
            }
            let h = q(p[1]) - q(k) * q(p[0]);
            if pts.iter().flatten().any(|p| q(p[1]) != &h + q(k) * q(p[0])) {
                return Ok(None);
            }
            sections.push((k, p[1], cut));
        }
        sections.sort_by(|a, b| a.0.total_cmp(&b.0));
        let Some(index) = sections.iter().position(|s| s.0 == 0.) else {
            if N != 2 || sections[0].0 == sections[1].0 {
                return Ok(None);
            }
            // Both planes pass through the central generator. Build their
            // common ridge at y=0, then move each side onto its owning plane.
            let vertices = &boxes[0].vertices;
            let min = |i: usize| {
                vertices
                    .iter()
                    .map(|v| v.point[i])
                    .fold(f64::INFINITY, f64::min)
            };
            let max = |i: usize| {
                vertices
                    .iter()
                    .map(|v| v.point[i])
                    .fold(f64::NEG_INFINITY, f64::max)
            };
            let flat = crate::cuboid([min(0), 0., min(2)], [max(0), max(1), max(2)])?;
            let Some(flat) = self.subtract_symmetry_box(material, &flat, tol / 4.)? else {
                return Ok(None);
            };
            // For two positive slopes the steeper plane cuts below the flat
            // section on the negative x side. Otherwise the lower slope
            // performs the first cut on the positive x side.
            if sections[0].0 > 0. {
                sections.swap(0, 1);
            }
            let (first_slope, _, first) = sections.remove(0);
            let (second_slope, _, second) = sections.remove(0);
            let cap = flat.topology.faces.len() - 1;
            let mut result = flat;
            if [&first, &second].iter().any(|cut| {
                cut.topology.edges != result.topology.edges
                    || cut.topology.loops != result.topology.loops
                    || cut.topology.shells != result.topology.shells
                    || cut.topology.vertices.len() != result.topology.vertices.len()
                    || cut.topology.faces.len() != cap + 1
            }) {
                return Err(unproved("Unmatched central section graphs"));
            }
            if self
                .split_remaining_flat_cap(
                    &mut result.topology,
                    &first.topology,
                    cap,
                    first_slope,
                    0.,
                )?
                .is_none()
            {
                return Ok(None);
            }
            for (i, v) in result
                .topology
                .vertices
                .iter_mut()
                .take(second.topology.vertices.len())
                .enumerate()
            {
                let remaining_side = if first_slope < 0. {
                    v.point[0][1] < 0.
                } else {
                    v.point[0][0] > 0.
                };
                if remaining_side && v.point[1] == [0.; 2] {
                    v.point = second.topology.vertices[i].point;
                }
            }
            result.topology.faces[cap].surface = second.topology.faces[cap].surface.clone();
            let w1 = self.wedge_volume(first_slope.abs(), 0., tol / 4.)?;
            let w2 = self.wedge_volume(second_slope.abs(), 0., tol / 4.)?;
            // Reflection about y=0 exchanges the wedge removed below the
            // flat section with an equal-volume wedge added above it.
            let delta = if first_slope.signum() == second_slope.signum() {
                w2
            } else {
                [-w2[1], -w2[0]]
            };
            result.volume_bounds = [
                ((result.volume_bounds[0] - w1[1]).next_down() + delta[0]).next_down(),
                ((result.volume_bounds[1] - w1[0]).next_up() + delta[1]).next_up(),
            ];
            if result.volume_bounds[0] <= 0.
                || (result.volume_bounds[1] - result.volume_bounds[0]).next_up() > tol
            {
                return Err(unproved("Unqualified central section volume"));
            }
            result
                .topology
                .validate_topology_with_vertices(|_| Ok(()))?;
            return Ok(Some(result));
        };
        let (_, level, mut result) = sections.remove(index);
        let flat_volume = result.volume_bounds;
        let cap = result.topology.faces.len() - 1;
        if N == 3 && !(level < 0. && sections[0].0 < 0. && sections[1].0 > 0.) {
            return Ok(None);
        }
        for (_, _, angled) in &sections {
            let t = &result.topology;
            let tilted = &angled.topology;
            if t.edges != tilted.edges
                || t.shells != tilted.shells
                || t.loops != tilted.loops
                || t.vertices.len() != tilted.vertices.len()
                || t.faces.len() != tilted.faces.len()
            {
                return Err(unproved("Unmatched section graphs"));
            }
        }
        for (index, (k, _, angled)) in sections.into_iter().enumerate() {
            if k == 0. {
                return Ok(None);
            }
            let mut heights = self.transverse.ends.map(|x| q(k) * q(x));
            heights.sort();
            if q(level) <= heights[0] {
                continue;
            }
            if q(level) >= heights[1] {
                return Ok(Some(angled));
            }
            if self
                .split_remaining_flat_cap(&mut result.topology, &angled.topology, cap, k, level)?
                .is_none()
            {
                return Ok(None);
            }
            let removed = self.wedge_volume(k.abs(), level, part_tol / 4.)?;
            let [lo, hi] = angled.volume_bounds;
            let pair = [(lo - removed[1]).next_down(), (hi - removed[0]).next_up()];
            // For h<0, the two inclined planes remove disjoint subsets of
            // the flat cut, one on each side of x=0.
            result.volume_bounds = if index == 0 {
                pair
            } else {
                [
                    ((result.volume_bounds[0] + pair[0]).next_down() - flat_volume[1]).next_down(),
                    ((result.volume_bounds[1] + pair[1]).next_up() - flat_volume[0]).next_up(),
                ]
            };
        }
        if result.volume_bounds[0] <= 0.
            || (result.volume_bounds[1] - result.volume_bounds[0]).next_up() > tol
        {
            return Err(unproved("Unqualified crossed-section volume"));
        }
        Ok(Some(result))
    }

    fn split_remaining_flat_cap(
        &self,
        t: &mut ProfileBoundary,
        tilted: &ProfileBoundary,
        cap: usize,
        k: f64,
        level: f64,
    ) -> Result<Option<()>> {
        let xr = q(level) / q(k);
        let rx = xr
            .to_f64()
            .ok_or_else(|| unproved("Section ridge overflow"))?;
        let ridge_x = if xr == q(rx) {
            [rx; 2]
        } else {
            [rx.next_down(), rx.next_up()]
        };
        let roof = extent(
            &q(self.transverse.radius),
            &q(self.transverse.weight),
            &q(level.abs()),
        );
        let bottom = if level == 0. {
            [-self.transverse.radius; 2]
        } else {
            [
                -roof[1]
                    .to_f64()
                    .ok_or_else(|| unproved("Invalid ridge height"))?
                    .next_up(),
                -roof[0]
                    .to_f64()
                    .ok_or_else(|| unproved("Invalid ridge height"))?
                    .next_down(),
            ]
        };
        let side = self.vertical.quadrant_location(xr.abs(), q(level.abs()));
        let outside_vertical = side < 0;
        let mut ridge_vertices = Vec::new();
        for (id, (p, a)) in t.vertices.iter_mut().zip(&tilted.vertices).enumerate() {
            if p.point[1] == [level; 2] && a.point[1][0] <= level && level <= a.point[1][1] {
                // Interval overlap alone cannot identify a coincident port.
                if side != 0 || p.point[0][0] > ridge_x[1] || p.point[0][1] < ridge_x[0] {
                    return Ok(None);
                }
                p.point[0] = ridge_x;
                if p.point[2][0] < self.vertical.ends[1] {
                    // The ridge shared by the two cap faces terminates at the
                    // roof. Above it the existing generator belongs to the
                    // taller cap and the vertical wall.
                    if p.point[2][0] > -bottom[0] || p.point[2][1] < -bottom[1] {
                        return Ok(None);
                    }
                    ridge_vertices.push(id);
                }
                continue;
            }
            if p.point[1] == [level; 2] && a.point[1][1] < level {
                p.point = a.point;
            }
        }
        let ring = t.faces[cap].outer;
        let mut splits = BTreeMap::new();
        let mut centers = Vec::new();
        for c in &t.loops[ring].coedges {
            let e = &t.edges[c.edge];
            let [a, b] = e.vertices.map(|v| t.vertices[v].point);
            if a[0][1] < ridge_x[0] && b[0][0] > ridge_x[1]
                || b[0][1] < ridge_x[0] && a[0][0] > ridge_x[1]
            {
                let z = if !outside_vertical
                    && [a[2], b[2]]
                        .iter()
                        .all(|z| z[0] <= self.vertical.ends[1] && self.vertical.ends[1] <= z[1])
                {
                    [self.vertical.ends[1]; 2]
                } else if a[2][1] < 0. && b[2][1] < 0. {
                    bottom
                } else if outside_vertical && a[2][0] > 0. && b[2][0] > 0. {
                    [-bottom[1], -bottom[0]]
                } else {
                    return Err(unproved("Unexpected crossing of the section ridge"));
                };
                if centers.contains(&z) {
                    return Err(unproved("Duplicate section ridge endpoint"));
                }
                centers.push(z);
                let v = t.vertices.len();
                ridge_vertices.push(v);
                t.vertices.push(Vertex {
                    point: [ridge_x, [level; 2], z],
                });
                let mut second = e.clone();
                second.vertices[0] = v;
                t.edges[c.edge].vertices[1] = v;
                splits.insert(c.edge, t.edges.len());
                t.edges.push(second);
            }
        }
        if ridge_vertices.len() != 2 {
            return Err(unproved("Incomplete section ridge"));
        }
        for l in &mut t.loops {
            let mut coedges = Vec::new();
            for c in l.coedges.drain(..) {
                if let Some(&other) = splits.get(&c.edge) {
                    let next = Coedge::new(other, c.reversed, other);
                    if c.reversed {
                        coedges.extend([next, c]);
                    } else {
                        coedges.extend([c, next]);
                    }
                } else {
                    coedges.push(c)
                }
            }
            l.coedges = coedges;
        }
        let start = |c: &Coedge<usize>| t.edges[c.edge].vertices[usize::from(c.reversed)];
        let mut walk = t.loops[ring].coedges.clone();
        let on_axis = |c: &Coedge<usize>| ridge_vertices.contains(&start(c));
        let first = walk
            .iter()
            .position(on_axis)
            .ok_or_else(|| unproved("No shared section vertex"))?;
        walk.rotate_left(first);
        let second = 1 + walk[1..]
            .iter()
            .position(on_axis)
            .ok_or_else(|| unproved("Open section ridge"))?;
        let mut other = walk.split_off(second);
        let ends = [start(&other[0]), start(&walk[0])];
        let first_tilted = walk
            .iter()
            .map(start)
            .any(|v| t.vertices[v].point[1][1] < level);
        let ridge = t.edges.len();
        t.edges.push(Edge {
            curve: "plane-plane:section",
            vertices: ends,
            degenerate: false,
        });
        walk.push(Coedge::new(ridge, false, ridge));
        other.push(Coedge::new(ridge, true, ridge));
        if first_tilted {
            std::mem::swap(&mut walk, &mut other);
        }
        t.loops[ring].coedges = walk;
        let mut added = tilted.faces[cap].clone();
        added.outer = t.loops.len();
        t.loops.push(Loop { coedges: other });
        let reversed = t.shells[0]
            .faces
            .iter()
            .find(|u| u.face == cap)
            .unwrap()
            .reversed;
        t.shells[0].faces.push(FaceUse {
            face: t.faces.len(),
            reversed,
        });
        t.faces.push(added);
        t.validate_topology_with_vertices(|_| Ok(()))?;
        Ok(Some(()))
    }

    fn wedge_volume(&self, k: f64, level: f64, tol: f64) -> Result<[f64; 2]> {
        let a = &self.vertical;
        let b = &self.transverse;
        let height = q(a.ends[1]) - q(a.ends[0]);
        let length = q(b.ends[1]);
        let end = q(k) * &length;
        let begin = q(level);
        let span = &end - &begin;
        if span <= Q::zero() {
            return Err(unproved("Section wedge outside profile"));
        }
        // For y above the flat cap the half-plane y <= kx retains x >= y/|k|
        // after reflection. Both rectangular profiles shrink as |y| grows.
        // Split at zero to keep their extents monotone on each interval.
        let at = |y: &Q| {
            (
                extent(&q(a.radius), &q(a.weight), &y.abs()),
                extent(&q(b.radius), &q(b.weight), &y.abs()),
            )
        };
        let mut ys = vec![begin.clone()];
        if begin < Q::zero() {
            ys.push(Q::zero())
        }
        ys.push(end);
        let mut samples: Vec<_> = ys.iter().map(at).collect();
        for _ in 0..16 {
            let mut sum = [0.0_f64; 2];
            for (j, pair) in samples.windows(2).enumerate() {
                let step = &ys[j + 1] - &ys[j];
                let area = |side: usize| {
                    let aidx = if ys[j] >= Q::zero() { 1 - side } else { side };
                    let x = &pair[aidx].0[side];
                    let z = &pair[aidx].1[side];
                    let start = &ys[j + 1 - side] / q(k);
                    let aw = (x - &start).max(Q::zero()).min(q(2.) * x);
                    let bw = (&length - start).max(Q::zero()).min(q(2.) * &length);
                    // This is the union of two nested-in-extent rectangles
                    // clipped to the same half-line; the union is monotone
                    // in each extent, even where the rectangles overlap.
                    &aw * &height + q(2.) * bw * z - aw * (z - q(a.ends[0])).max(Q::zero())
                };
                for i in 0..2 {
                    let v = (&step * area(i))
                        .to_f64()
                        .ok_or_else(|| unproved("Wedge volume overflow"))?;
                    sum[i] = if i == 0 {
                        (sum[i] + v.next_down()).next_down()
                    } else {
                        (sum[i] + v.next_up()).next_up()
                    };
                }
            }
            if (sum[1] - sum[0]).next_up() <= tol {
                return Ok(sum);
            }
            let mut coords = Vec::with_capacity(2 * ys.len() - 1);
            let mut next = Vec::with_capacity(2 * ys.len() - 1);
            for (i, v) in samples.into_iter().enumerate() {
                coords.push(ys[i].clone());
                next.push(v);
                if i + 1 < ys.len() {
                    let mid = (&ys[i] + &ys[i + 1]) / q(2.);
                    next.push(at(&mid));
                    coords.push(mid);
                }
            }
            samples = next;
            ys = coords;
        }
        Err(unproved("Wedge volume exceeds integration budget"))
    }
}

// A face must attain the minimum on an interval of positive length. Several
// competitors can cover a plane jointly, even when none dominates it alone.
fn active_plane_indices(heights: &[[Q; 2]]) -> Vec<usize> {
    (0..heights.len())
        .filter(|&i| {
            let mut lo = q(0.);
            let mut hi = q(1.);
            for (j, other) in heights.iter().enumerate() {
                if i == j {
                    continue;
                }
                let a = &heights[i][0] - &other[0];
                let b = &heights[i][1] - &other[1];
                if a == b {
                    if a.is_positive() || (a.is_zero() && j < i) {
                        return false;
                    }
                } else if a.is_positive() || b.is_positive() {
                    if a.is_positive() && b.is_positive() {
                        return false;
                    }
                    let root = &a / (&a - &b);
                    if a.is_positive() {
                        lo = lo.max(root)
                    } else {
                        hi = hi.min(root)
                    }
                    if lo >= hi {
                        return false;
                    }
                }
            }
            true
        })
        .collect()
}
