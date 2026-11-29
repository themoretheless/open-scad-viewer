//! Reuse the certified wall intersection to cut both whole source boundaries.
//! Bits denote the three open material cells: vertical only, transverse only,
//! and their common interior. Regularization takes the closure after selection.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileMaterial(u8);
impl ProfileMaterial {
    pub const VERTICAL: Self = Self(5);
    pub const TRANSVERSE: Self = Self(6);
    pub const COMMON: Self = Self(4);
    pub fn from_bits(bits: u8) -> Result<Self> {
        if bits > 7 {
            return Err(unproved("Invalid transverse material selection"));
        }
        Ok(Self(bits))
    }
    pub fn bits(self) -> u8 {
        self.0
    }
    pub fn boolean(self, other: Self, operation: &str) -> Result<Self> {
        Ok(Self(match operation {
            "intersection" => self.0 & other.0,
            "union" => self.0 | other.0,
            "difference" => self.0 & !other.0,
            "xor" => self.0 ^ other.0,
            _ => return Err(unproved("Unknown transverse material operation")),
        }))
    }
}
pub struct ProfileMaterialBody {
    pub topology: ProfileBoundary,
    pub volume_bounds: [f64; 2],
    pub material: ProfileMaterial,
}

impl Profile {
    fn location(&self, point: [f64; 3], axis: usize) -> i8 {
        let (lo, hi) = (self.ends[0], self.ends[1]);
        if point[axis] < lo || point[axis] > hi {
            return -1;
        }
        let quadrant = self.quadrant_location(q(point[2 - axis].abs()), q(point[1].abs()));
        if quadrant <= 0 {
            return quadrant;
        }
        if point[axis] == lo || point[axis] == hi {
            0
        } else {
            1
        }
    }
    pub(super) fn quadrant_location(&self, x: Q, y: Q) -> i8 {
        let r = q(self.radius);
        if x > r || y > r {
            return -1;
        }
        // Rational quadratic in Bernstein barycentric coordinates.
        let middle = &x + &y - &r;
        if middle >= Q::zero() {
            let residual =
                &middle * &middle - q(4.) * q(self.weight) * q(self.weight) * (&r - &x) * (&r - &y);
            if residual > Q::zero() {
                return -1;
            }
            if residual.is_zero() {
                return 0;
            }
        }
        1
    }
    pub(super) fn volume_enclosure(&self, tolerance: f64) -> Result<[Q; 2]> {
        if self.weight==1. {
            // Polynomial quadrant x=r(1-t²), y=r(2t-t²). Four times
            // the integral of x dy gives the exact section area 10r²/3.
            let r=q(self.radius);
            let volume=q(10.)*&r*&r*(q(self.ends[1])-q(self.ends[0]))/q(3.);
            return Ok([volume.clone(),volume]);
        }
        // On each rational quadrant, (X²+Y²)/r² differs from one by
        // (4w²-2)t²(1-t)² / D², D >= min(1,w). The exact profile disk
        // is therefore sandwiched between two concentric circular disks.
        let w = q(self.weight);
        let delta = q(4.) * &w * &w - q(2.);
        let min = w.clone().min(q(1.));
        let deviation = delta / (q(16.) * &min * &min);
        let scale = q(self.radius) * q(self.radius) * (q(self.ends[1]) - q(self.ends[0]));
        let pi = std::f64::consts::PI;
        let disk = [
            &scale * q(pi.next_down()) * (q(1.) + deviation.clone().min(Q::zero())).max(Q::zero()),
            scale * q(pi.next_up()) * (q(1.) + deviation.max(Q::zero())),
        ];
        if &disk[1] - &disk[0] <= q(tolerance) {
            return Ok(disk);
        }
        // At every positive-weight de Casteljau subdivision, the chord
        // underestimates the convex quadrant. The control polygon bounds
        // it from outside. The area between the two is one triangle.
        let r = q(self.radius);
        let mut arcs = vec![[
            [r.clone(), q(0.), q(1.)],
            [&r * &w, &r * &w, w.clone()],
            [q(0.), r, q(1.)],
        ]];
        let factor = q(2.) * (q(self.ends[1]) - q(self.ends[0]));
        let midpoint = |a: &[Q; 3], b: &[Q; 3]| std::array::from_fn(|i| (&a[i] + &b[i]) / q(2.));
        let cross = |a: &[Q; 3], b: &[Q; 3]| (&a[0] * &b[1] - &a[1] * &b[0]) / (&a[2] * &b[2]);
        for _ in 0..16 {
            let mut sum = [0.0_f64; 2];
            for [a, b, c] in &arcs {
                let lo = (&factor * cross(a, c))
                    .to_f64()
                    .ok_or_else(|| unproved("Quadrant area overflow"))?;
                let hi = (&factor * (cross(a, b) + cross(b, c)))
                    .to_f64()
                    .ok_or_else(|| unproved("Quadrant area overflow"))?;
                sum = [
                    (sum[0] + lo.next_down()).next_down(),
                    (sum[1] + hi.next_up()).next_up(),
                ];
            }
            if (sum[1] - sum[0]).next_up() <= tolerance {
                return Ok(sum.map(q));
            }
            let mut next = Vec::with_capacity(arcs.len() * 2);
            for [a, b, c] in arcs {
                let ab = midpoint(&a, &b);
                let bc = midpoint(&b, &c);
                let mid = midpoint(&ab, &bc);
                next.push([a, ab, mid.clone()]);
                next.push([mid, bc, c]);
            }
            arcs = next;
        }
        Err(unproved(
            "Rational profile volume exceeds subdivision budget",
        ))
    }
}
impl TransverseProfileSolid {
    /// Strict interior membership; None denotes the actual selected boundary.
    pub fn material_contains(
        &self,
        mask: ProfileMaterial,
        point: [f64; 3],
    ) -> Result<Option<bool>> {
        if point.iter().any(|v| !v.is_finite()) {
            return Err(unproved("Invalid material point"));
        }
        let a = self.vertical.location(point, 2);
        let b = self.transverse.location(point, 0);
        let mut selected = None;
        for x in [false, true] {
            for y in [false, true] {
                if (a != 0 && (a > 0) != x) || (b != 0 && (b > 0) != y) {
                    continue;
                }
                let cell = match (x, y) {
                    (false, false) => 0,
                    (true, false) => 1,
                    (false, true) => 2,
                    (true, true) => 4,
                };
                let inside = cell & mask.bits() != 0;
                if selected.replace(inside).is_some_and(|old| old != inside) {
                    return Ok(None);
                }
            }
        }
        Ok(selected)
    }

    pub fn select_material(
        &self,
        material: ProfileMaterial,
        tolerance: f64,
    ) -> Result<ProfileMaterialBody> {
        let mask = material.bits();
        let volume = selected_volume(
            &self.vertical,
            &self.transverse,
            self.volume,
            material,
            tolerance,
            |tol| measure(&self.vertical, &self.transverse, tol),
        )?;
        let mut result = self.topology.clone();
        result.vertices.clear();
        result.edges.clear();
        result.loops.clear();
        result.faces.clear();
        result.shells.clear();
        result.bodies.clear();
        if mask == 3 {
            // Exclusive regions only touch on their intersection rims.
            self.append_region(1, &mut result)?;
            self.append_region(2, &mut result)?;
        } else if mask != 0 {
            self.append_region(mask, &mut result)?;
        }
        if mask != 0 {
            result.validate_topology_with_vertices(|_| Ok(()))?;
        }
        Ok(ProfileMaterialBody {
            topology: result,
            volume_bounds: volume,
            material,
        })
    }
    fn append_region(&self, mask: u8, t: &mut ProfileBoundary) -> Result<()> {
        let [a, b] = &self.sources;
        let (pa, pb) = (&self.vertical, &self.transverse);
        let mut points: Vec<_> = self.topology.vertices.iter().map(|v| v.point).collect();
        for i in 0..4 {
            let mut p = points[i];
            p[2] = [pa.ends[1]; 2];
            points.push(p);
        }
        for (i, side) in [(0, 0), (1, 1), (2, 1), (3, 0)] {
            let mut p = points[i];
            p[0] = [pb.ends[side]; 2];
            p[2] = [pa.ends[0]; 2];
            points.push(p);
        }
        let mut edges: Vec<_> = self
            .topology
            .edges
            .iter()
            .map(|e| (e.vertices, e.curve))
            .collect();
        edges.extend([([0, 1], "bottom-rim:-y"), ([2, 3], "bottom-rim:+y")]);
        for i in 0..4 {
            edges.push(([i, i + 4], "vertical-generator"));
        }
        for (i, arc) in ["top-rim:-y", "top-rim:+x", "top-rim:+y", "top-rim:-x"]
            .into_iter()
            .enumerate()
        {
            edges.push(([i + 4, (i + 1) % 4 + 4], arc));
        }
        edges.extend([
            ([8, 0], "cap-generator:-y"),
            ([1, 9], "cap-generator:-y"),
            ([10, 2], "cap-generator:+y"),
            ([3, 11], "cap-generator:+y"),
            ([9, 10], "right-end:upper"),
            ([11, 8], "left-end:upper"),
            ([10, 9], "right-end:lower"),
            ([8, 11], "left-end:lower"),
        ]);
        let mut vertices = BTreeMap::new();
        let mut edge_ids = BTreeMap::new();
        let mut faces = Vec::new();
        // Signed 1-based edge references describe the outward traversal on
        // the original solid. Keep a patch iff its two material cells disagree.
        let mut patch =
            |m: &Model, face: usize, inside: u8, outside: u8, walk: &[i32]| -> Result<()> {
                let keep_inside = mask & inside != 0;
                if keep_inside == (mask & outside != 0) {
                    return Ok(());
                }
                let reversed = m.shells[0]
                    .faces
                    .iter()
                    .find(|u| u.face == face)
                    .ok_or_else(|| unproved("Missing source face orientation"))?
                    .reversed;
                let mut coedges = Vec::new();
                for &signed in walk {
                    let index = signed.unsigned_abs() as usize - 1;
                    let id = *edge_ids.entry(index).or_insert_with(|| {
                        let (ends, curve) = edges[index];
                        let ends = ends.map(|v| {
                            *vertices.entry(v).or_insert_with(|| {
                                t.vertices.push(Vertex { point: points[v] });
                                t.vertices.len() - 1
                            })
                        });
                        t.edges.push(Edge {
                            curve,
                            vertices: ends,
                            degenerate: false,
                        });
                        t.edges.len() - 1
                    });
                    coedges.push(Coedge::new(id, (signed < 0) ^ reversed, id));
                }
                if reversed {
                    coedges.reverse();
                }
                let outer = t.loops.len();
                t.loops.push(Loop { coedges });
                faces.push(FaceUse {
                    face: t.faces.len(),
                    reversed: reversed ^ !keep_inside,
                });
                t.faces.push(Face {
                    outer,
                    holes: vec![],
                    surface: m.faces[face].surface.clone(),
                });
                Ok(())
            };
        // Common cap, roof, and the two wall digons.
        patch(a, pa.cap, 4, 2, &[-4, -3, -2, -1])?;
        patch(b, pb.wall, 4, 1, &[1, 5, 3, 6])?;
        patch(a, pa.wall, 4, 2, &[2, -5])?;
        patch(a, pa.wall, 4, 2, &[4, -6])?;
        let far = |m: &Model, p: &Profile| {
            (0..m.faces.len())
                .find(|&i| i != p.wall && i != p.cap)
                .unwrap()
        };
        patch(a, pa.cap, 1, 0, &[1, -7])?;
        patch(a, pa.cap, 1, 0, &[3, -8])?;
        for (i, bottom) in [7, 5, 8, 6].into_iter().enumerate() {
            let j = i as i32;
            patch(
                a,
                pa.wall,
                1,
                0,
                &[bottom, 9 + (j + 1) % 4, -(13 + j), -(9 + j)],
            )?;
        }
        patch(a, far(a, pa), 1, 0, &[13, 14, 15, 16])?;
        patch(b, pb.wall, 2, 0, &[17, -6, 20, 22])?;
        patch(b, pb.wall, 2, 0, &[18, 21, 19, -5])?;
        patch(b, pb.wall, 2, 0, &[-18, -1, -17, 24, -20, -3, -19, 23])?;
        patch(b, pb.cap, 2, 0, &[-22, -24])?;
        patch(b, far(b, pb), 2, 0, &[-21, -23])?;
        t.bodies.push(Body {
            outer_shell: t.shells.len(),
            inner_shells: vec![],
        });
        t.shells.push(Shell {
            closed: true,
            faces,
        });
        Ok(())
    }
}

pub(super) fn selected_volume(
    vertical: &Profile,
    transverse: &Profile,
    mut common: [f64; 2],
    material: ProfileMaterial,
    tolerance: f64,
    refine: impl FnOnce(f64) -> Result<[f64; 2]>,
) -> Result<[f64; 2]> {
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(unproved("Invalid volume tolerance"));
    }
    let mask = material.bits();
    let va = vertical.volume_enclosure(tolerance / 8.)?;
    let vb = transverse.volume_enclosure(tolerance / 8.)?;
    let a = i32::from(mask & 1 != 0);
    let b = i32::from(mask & 2 != 0);
    let correction = i32::from(mask & 4 != 0) - a - b;

    if correction != 0 && (common[1] - common[0]) * f64::from(correction.abs()) >= tolerance {
        common = refine(tolerance / (2. * f64::from(correction.abs())))?;
    }
    let mut volume = [0.; 2];
    if mask != 0 {
        for j in 0..2 {
            let k = if correction < 0 { 1 - j } else { j };
            let value = &va[j] * q(f64::from(a))
                + &vb[j] * q(f64::from(b))
                + q(common[k]) * q(f64::from(correction));
            let v = value
                .to_f64()
                .ok_or_else(|| unproved("Material volume overflow"))?;
            volume[j] = if j == 0 {
                v.next_down().max(0.)
            } else {
                v.next_up()
            };
        }
        if volume[0] <= 0. || (volume[1] - volume[0]).next_up() > tolerance {
            return Err(unproved(
                "Material volume not qualified at requested tolerance",
            ));
        }
    }
    Ok(volume)
}
