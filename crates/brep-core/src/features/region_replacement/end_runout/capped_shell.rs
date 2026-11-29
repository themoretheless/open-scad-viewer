//! Oriented incidence for a single transition panel, two supports, two back
//! walls and two exact planar caps. Closure does not establish embeddedness.
use super::{QualifiedEndRunout, RunoutCapFace, refused};
use nurbs_core::{Result, surface::Surface};

pub struct CappedRunoutShell<'a> {
    caps: [RunoutCapFace<'a>; 2],
    walls: [Surface; 2],
    /// (edge, reversed) in directed face-wire order. Side faces follow the
    /// low-end cap around the panel, second support, back walls, first support.
    faces: [Vec<(usize, bool)>; 7],
}

impl<'a> CappedRunoutShell<'a> {
    pub fn caps(&self) -> &[RunoutCapFace<'a>; 2] {
        &self.caps
    }
    pub fn walls(&self) -> &[Surface; 2] {
        &self.walls
    }
    pub fn faces(&self) -> &[Vec<(usize, bool)>; 7] {
        &self.faces
    }

    /// Canonically oriented homogeneous 3D Bezier controls for a shared shell
    /// edge. Keep rational trim endpoints exact until the exchange boundary.
    pub fn spatial_edge_controls(
        &self,
        edge: usize,
    ) -> Result<Vec<[num_rational::BigRational; 4]>> {
        use num_rational::BigRational as Q;
        if edge < 10 {
            let end = edge / 5;
            let (slot, &(_, reversed)) = self.faces[5 + end]
                .iter()
                .enumerate()
                .find(|(_, entry)| entry.0 == edge)
                .ok_or_else(|| refused("Missing cap edge"))?;
            let mut controls = self.caps[end]
                .spatial_edge(slot)
                .ok_or_else(|| refused("Missing cap section"))?;
            if reversed {
                controls.reverse();
            }
            return Ok(controls);
        }
        let r = self.caps[0].runout();
        let (s, v) = match edge {
            10 => (&r.supports[0], r.traces[0].at),
            11 => (&r.supports[1], r.traces[1].at),
            12 => (&self.walls[0], self.walls[0].knots_v[1]),
            13 => (&self.walls[1], self.walls[1].knots_v[1]),
            14 => (&r.supports[0], r.supports[0].knots_v[1]),
            _ => return Err(refused("Unknown shell edge")),
        };
        // Assembly admitted a single clamped span in U and a linear V chart.
        let q = |x| Q::from_float(x).ok_or_else(|| refused("Unrepresentable surface data"));
        let v0 = q(s.knots_v[1])?;
        let t = (q(v)? - &v0) / (q(s.knots_v[2])? - v0);
        let net: Vec<[Q; 4]> = s
            .control_points
            .iter()
            .zip(&s.weights)
            .map(|(points, weights)| {
                let lerp = |k: usize| -> Result<Q> {
                    let h = |j: usize| -> Result<Q> {
                        Ok(if k == 3 {
                            q(weights[j])?
                        } else {
                            q(points[j][k])? * q(weights[j])?
                        })
                    };
                    let a = h(0)?;
                    Ok(&a + &t * (h(1)? - &a))
                };
                Ok([lerp(0)?, lerp(1)?, lerp(2)?, lerp(3)?])
            })
            .collect::<Result<_>>()?;
        let u0 = q(s.knots_u[s.degree_u])?;
        let span = q(s.knots_u[net.len()])? - &u0;
        let [lo, hi] = [
            (q(r.traces[0].along[0])? - &u0) / &span,
            (q(r.traces[0].along[1])? - &u0) / &span,
        ];
        Ok((0..net.len())
            .map(|j| {
                let mut column = net.clone();
                for step in 0..s.degree_u {
                    let u = if step < s.degree_u - j { &lo } else { &hi };
                    for i in 0..s.degree_u - step {
                        column[i] = std::array::from_fn(|k| {
                            &column[i][k] + u * (&column[i + 1][k] - &column[i][k])
                        });
                    }
                }
                column.swap_remove(0)
            })
            .collect())
    }

    /// Full-chart injectivity in the face order of the assembled shell. A
    /// trim inherits injectivity of its parent surface. Both planar caps
    /// already own simple wires in invertible planar charts.
    pub fn face_injectivity(&self, max_cells: usize) -> Result<[bool; 7]> {
        if max_cells > 100_000 {
            return Err(refused("Face injectivity budget exceeds 100000 cells"));
        }
        let runout = self.caps[0].runout();
        let mut proven = [false; 7];
        proven[0] = runout.interiors()[0].certified;
        proven[5] = true;
        proven[6] = true;
        let mut remaining = max_cells;
        for (index, surface) in [
            &runout.supports[1],
            &self.walls[0],
            &self.walls[1],
            &runout.supports[0],
        ]
        .into_iter()
        .enumerate()
        {
            if remaining == 0 {
                break;
            }
            let proof =
                nurbs_core::surface_linear_monotonicity::inspect_candidate(surface, remaining)?;
            remaining -= proof.cells;
            proven[index + 1] = proof.certified;
        }
        Ok(proven)
    }

    /// Exclude subthreshold normal chords on each individual face. Certificates
    /// on the full original surfaces cover their retained trims as subsets.
    pub fn exclude_same_face_wall_chords(
        &self,
        minimum_mm: f64,
        sine_squared: f64,
        per_surface: nurbs_core::surface_self_chord_coverage::Limits,
    ) -> Result<[bool; 7]> {
        use nurbs_core::surface_self_chord_coverage as coverage;
        if !minimum_mm.is_finite()
            || minimum_mm <= 0.
            || !(0.0..1.0).contains(&sine_squared)
            || per_surface.cells > 100000
            || per_surface.spans > 100000
        {
            return Err(refused(
                "Require positive thickness, squared sine below one, and bounded work",
            ));
        }
        let mut excluded = [false; 7];
        // Every nonzero chord in either plane is perpendicular to its normal.
        excluded[5] = true;
        excluded[6] = true;
        if per_surface.cells == 0 || per_surface.spans == 0 {
            return Ok(excluded);
        }
        let r = self.caps[0].runout();
        for (index, surface) in [
            &r.panels()[0].faces[0].surface,
            &r.supports[1],
            &self.walls[0],
            &self.walls[1],
            &r.supports[0],
        ]
        .into_iter()
        .enumerate()
        {
            let report = coverage::qualify(
                surface,
                minimum_mm,
                sine_squared,
                coverage::Limits {
                    cells: per_surface.cells,
                    spans: per_surface.spans,
                },
            )?;
            excluded[index] = report.certificate.is_some();
        }
        Ok(excluded)
    }

    /// Exclude cap-to-side wall chords when no line can be within the
    /// specified angular tolerance of both endpoint normals. Each true entry
    /// covers both parallel caps and the entire corresponding side chart.
    pub fn exclude_cap_side_wall_chords(
        &self,
        sine_squared: f64,
        max_cells: usize,
    ) -> Result<[bool; 5]> {
        use num_traits::Zero;
        if !(0.0..1.0).contains(&sine_squared) || max_cells > 100_000 {
            return Err(refused(
                "Choose a squared sine below one and bounded normal work",
            ));
        }
        let mut excluded = [false; 5];
        let Some(threshold) = crate::material_wall_coverage::necessary_normal_sine(sine_squared)?
        else {
            return Ok(excluded);
        };
        let plane = self.caps[0].plane();
        let Some(axis) = (0..3).find(|&i| !plane[i].is_zero()) else {
            return Ok(excluded);
        };
        if (0..3).any(|i| i != axis && !plane[i].is_zero())
            || self.parallel_cap_gap_squared().is_none()
        {
            return Ok(excluded);
        }
        let mut direction = [0.; 3];
        direction[axis] = 1.;
        let r = self.caps[0].runout();
        let mut cells = 0;
        for (index, s) in [
            &r.panels()[0].faces[0].surface,
            &r.supports[1],
            &self.walls[0],
            &self.walls[1],
            &r.supports[0],
        ]
        .into_iter()
        .enumerate()
        {
            let mut pending = vec![(
                [
                    [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
                    [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
                ],
                0usize,
            )];
            let mut complete = true;
            while let Some((domain, depth)) = pending.pop() {
                if cells == max_cells {
                    complete = false;
                    break;
                }
                cells += 1;
                let proof =
                    nurbs_core::normal_alignment::inspect(s, domain, direction, threshold, 1)?;
                if proof.aligned == Some(false) {
                    continue;
                }
                let a = depth % 2;
                let [lo, hi] = domain[a];
                let mid = 0.5 * lo + 0.5 * hi;
                if proof.aligned == Some(true) || depth >= 32 || !(lo < mid && mid < hi) {
                    complete = false;
                    break;
                }
                let mut left = domain;
                let mut right = domain;
                left[a][1] = mid;
                right[a][0] = mid;
                pending.extend([(right, depth + 1), (left, depth + 1)]);
            }
            excluded[index] = complete;
        }
        Ok(excluded)
    }

    /// Exact squared distance in mm² between the two supporting planes,
    /// independent of equation scale. Nonparallel planes have no constant gap.
    pub fn parallel_cap_gap_squared(&self) -> Option<num_rational::BigRational> {
        use num_rational::BigRational as Q;
        use num_traits::Zero;
        let [a, b] = self.caps.each_ref().map(RunoutCapFace::plane);
        let axis = (0..3).find(|&i| !a[i].is_zero())?;
        let scale = &b[axis] / &a[axis];
        if scale.is_zero() || (0..3).any(|i| &a[i] * &scale != b[i]) {
            return None;
        }
        let delta = &a[3] * scale - &b[3];
        let normal_squared: Q = b[..3].iter().map(|v| v * v).sum();
        Some(&delta * &delta / normal_squared)
    }

    /// Exclude all contacts with either cap except the registered end edges.
    /// For each fixed V, positive Bezier weights make a strictly ordered
    /// sequence of projected U controls strictly monotone in the open span.
    /// The assembled ends lie on the two different parallel cap planes.
    pub fn cap_contacts_only_at_registered_edges(&self) -> bool {
        use num_rational::BigRational as Q;
        use num_traits::Zero;
        if self
            .parallel_cap_gap_squared()
            .is_none_or(|gap| gap.is_zero())
        {
            return false;
        }
        let normal = self.caps[0].plane();
        let runout = self.caps[0].runout();
        let sides = [
            &runout.panels()[0].faces[0].surface,
            &runout.supports[0],
            &runout.supports[1],
            &self.walls[0],
            &self.walls[1],
        ];
        sides.into_iter().all(|surface| {
            let count = surface.control_points.len();
            if count != surface.degree_u + 1
                || surface.periodic_u
                || !surface.knots_u[..count]
                    .iter()
                    .all(|u| *u == surface.knots_u[0])
                || !surface.knots_u[count..]
                    .iter()
                    .all(|u| *u == surface.knots_u[count])
            {
                return false;
            }
            let project = |p: &[f64]| -> Option<Q> {
                p.iter()
                    .zip(&normal[..3])
                    .map(|(x, n)| Q::from_float(*x).map(|x| x * n))
                    .sum()
            };
            let mut rows = Vec::with_capacity(count);
            for row in &surface.control_points {
                let Some(height) = project(&row[0]) else {
                    return false;
                };
                if row[1..]
                    .iter()
                    .any(|p| project(p).as_ref() != Some(&height))
                {
                    return false;
                }
                rows.push(height);
            }
            let order = rows[0].cmp(&rows[count - 1]);
            !order.is_eq()
                && rows
                    .windows(2)
                    .all(|pair| pair[0].cmp(&pair[1]) != order.reverse())
        })
    }

    /// Certify the minimum distance of the two bounded faces when the chosen
    /// start vertices attain the supporting-plane lower bound.
    pub fn cap_distance_at_vertices(
        &self,
        vertices: [usize; 2],
    ) -> Option<(
        num_rational::BigRational,
        [[num_rational::BigRational; 3]; 2],
    )> {
        use num_rational::BigRational as Q;
        let lower_squared = self.parallel_cap_gap_squared()?;
        let vertex = |side: usize| {
            let edge = self.caps[side].spatial_edge(vertices[side])?;
            let h = edge.first()?;
            Some(std::array::from_fn::<_, 3, _>(|k| &h[k] / &h[3]))
        };
        let points = [vertex(0)?, vertex(1)?];
        let chord_squared: Q = points[0]
            .iter()
            .zip(&points[1])
            .map(|(a, b)| {
                let d = b - a;
                &d * &d
            })
            .sum();
        (chord_squared == lower_squared).then_some((lower_squared, points))
    }

    /// Derive both axial cap wires directly from the strip and back walls.
    /// Assembly verifies the two connecting edges against the retained supports.
    pub fn from_axial_walls(runout: &'a QualifiedEndRunout, walls: [Surface; 2]) -> Result<Self> {
        use num_rational::BigRational as Q;
        for wall in &walls {
            wall.validate()?;
            if wall.control_points.len() != wall.degree_u + 1
                || wall.degree_v != 1
                || wall.control_points[0][0].len() != 3
            {
                return Err(refused(
                    "Axial cap construction requires single-span 3D walls linear in V",
                ));
            }
        }
        let cap = |end: usize| -> Result<_> {
            let panel = runout.exact_end_controls(end)?;
            let x = &panel[0][0] / &panel[0][3];
            let project = |controls: Vec<[Q; 4]>| -> Result<Vec<[Q; 3]>> {
                controls
                    .into_iter()
                    .map(|[px, y, z, w]| {
                        if px != &x * &w {
                            return Err(refused("Section leaves the axial cap plane"));
                        }
                        Ok([y, z, w])
                    })
                    .collect()
            };
            let panel = project(panel)?;
            let u = runout.traces[0].along[end];
            let first = project(super::bezier_u_section(&walls[0], u)?)?;
            let second = project(super::bezier_u_section(&walls[1], u)?)?;
            let connector = vec![
                panel
                    .last()
                    .ok_or_else(|| refused("Empty cap panel section"))?
                    .clone(),
                first[0].clone(),
            ];
            let closing = vec![second[1].clone(), panel[0].clone()];
            let mut wire = vec![panel, connector, first, second, closing];
            if end == 1 {
                wire[1..].reverse();
                for edge in &mut wire {
                    edge.reverse();
                }
            }
            let [a, b, c] = [1, 0, 0].map(|n| Q::from_integer(n.into()));
            runout.build_planar_end_face(end, [a, b, c, -x], 0, wire, 0)
        };
        let caps = [cap(0)?, cap(1)?];
        Self::assemble(runout, caps, walls)
    }

    pub fn assemble(
        runout: &'a QualifiedEndRunout,
        caps: [RunoutCapFace<'a>; 2],
        walls: [Surface; 2],
    ) -> Result<Self> {
        if runout.panels().len() != 1
            || !runout.verify_back_wall_joins(walls.each_ref(), 1_000_000)?
        {
            return Err(refused("Longitudinal wall joins remain unproven"));
        }
        let context = cad_predicates::ToleranceContext::default_valid();
        for (side, seam) in [2, 0].into_iter().enumerate() {
            let strip = runout.retained_support_strip(
                side,
                &context,
                1e-8,
                crate::trimmed_face_recipe::Limits {
                    pairs: 1000,
                    region_cells: 10000,
                    domain_cells: 10000,
                    agreement_cells: 10000,
                },
            )?;
            runout.bind_support_seam(side, &strip.loops()[0][seam], 1_000_000)?;
        }
        let mut faces: [Vec<(usize, bool)>; 7] = Default::default();
        for (end, cap) in caps.iter().enumerate() {
            if !std::ptr::eq(cap.runout(), runout) || cap.end() != end || cap.wire().len() != 5 {
                return Err(refused(
                    "Require both five-edge caps of this runout in end order",
                ));
            }
            let slot = |role: usize| (cap.seam() + if end == 0 { role } else { 5 - role }) % 5;
            if cap.support_edges()? != Some([slot(4), slot(1)]) {
                return Err(refused("Cap-to-support incidence remains unproven"));
            }
            let u = runout.traces[0].along[end];
            for (i, wall) in walls.iter().enumerate() {
                let mut v = [
                    wall.knots_v[wall.degree_v],
                    wall.knots_v[wall.control_points[0].len()],
                ];
                if end == 1 {
                    v.reverse();
                }
                if !cap.matches_wall_section(slot(i + 2), wall, u, v)? {
                    return Err(refused("Cap-to-back-wall incidence remains unproven"));
                }
            }
            faces[5 + end] = vec![(0, false); 5];
            for role in 0..5 {
                faces[5 + end][slot(role)] = (5 * end + role, end == 1);
            }
        }
        for (role, face) in faces[..5].iter_mut().enumerate() {
            *face = vec![
                (role, true),
                (10 + role, false),
                (5 + role, false),
                (10 + (role + 1) % 5, true),
            ];
        }
        let mut uses = [[0; 2]; 15];
        for &(edge, reversed) in faces.iter().flatten() {
            uses[edge][usize::from(reversed)] += 1;
        }
        if uses.iter().any(|count| *count != [1, 1]) {
            return Err(refused("Unpaired shell coedge"));
        }
        Ok(Self { caps, walls, faces })
    }
}
