//! Compare control ranges at common U. All faces must share one strictly
//! monotone X(U) and exactly proportional longitudinal Bernstein weights.
use super::CappedRunoutShell;
use num_rational::BigRational as Q;

type Row = Vec<[Q; 2]>;

impl CappedRunoutShell<'_> {
    fn common_sections(&self) -> Option<Vec<Vec<Row>>> {
        let r = self.caps()[0].runout();
        let sides = [
            &r.panels()[0].faces[0].surface,
            &r.supports[1],
            &self.walls()[0],
            &self.walls()[1],
            &r.supports[0],
        ];
        let base = &r.supports[0];
        let x = |i: usize| base.control_points[i][0][0];
        let count = base.control_points.len();
        if count != base.degree_u + 1
            || !(1..count).all(|i| x(i - 1) < x(i))
            || !base.knots_u[..count].iter().all(|k| *k == base.knots_u[0])
            || !base.knots_u[count..]
                .iter()
                .all(|k| *k == base.knots_u[count])
        {
            return None;
        }
        let q = |n| Q::from_float(n);
        let mut sections = Vec::new();
        for (side, s) in sides.iter().enumerate() {
            // A degree-one strip may be stored already clipped between its
            // end planes. Express its section controls in the support basis
            // using physical X. Equal weights make every control affine in X.
            if side == 0
                && count == 2
                && s.degree_u == 1
                && s.control_points.len() == 2
                && base.weights[0][0] == base.weights[1][0]
                && s.weights.iter().flatten().all(|w| *w == s.weights[0][0])
            {
                let ends = [s.control_points[0][0][0], s.control_points[1][0][0]];
                if ends[0] >= ends[1]
                    || !s
                        .control_points
                        .iter()
                        .zip(ends)
                        .all(|(row, station)| row.iter().all(|p| p[0] == station))
                {
                    return None;
                }
                let rows = (0..2)
                    .map(|i| {
                        let t = (q(x(i))? - q(ends[0])?) / (q(ends[1])? - q(ends[0])?);
                        s.control_points[0]
                            .iter()
                            .zip(&s.control_points[1])
                            .map(|(a, b)| {
                                let lerp = |k: usize| {
                                    Some(q(a[k + 1])? + &t * (q(b[k + 1])? - q(a[k + 1])?))
                                };
                                Some([lerp(0)?, lerp(1)?])
                            })
                            .collect()
                    })
                    .collect::<Option<_>>()?;
                sections.push(rows);
                continue;
            }
            if s.degree_u != base.degree_u
                || s.knots_u != base.knots_u
                || s.control_points.len() != count
            {
                return None;
            }
            let mut rows = Vec::new();
            for (i, points) in s.control_points.iter().enumerate() {
                let w = s.weights[i][0];
                if points.iter().any(|p| p[0] != x(i))
                    || s.weights[i].iter().any(|v| *v != w)
                    || q(w)? * q(base.weights[0][0])?
                        != q(base.weights[i][0])? * q(s.weights[0][0])?
                {
                    return None;
                }
                let mut row: Row = points
                    .iter()
                    .map(|p| Some([q(p[1])?, q(p[2])?]))
                    .collect::<Option<_>>()?;
                // In ring order all five faces traverse increasing V. Only
                // the two original support sections have a retained V trim.
                if side == 1 || side == 4 {
                    if s.degree_v != 1 || row.len() != 2 {
                        return None;
                    }
                    let t = (q(r.traces[usize::from(side == 1)].at)? - q(s.knots_v[1])?)
                        / (q(s.knots_v[2])? - q(s.knots_v[1])?);
                    let cut = std::array::from_fn(|k| &row[0][k] + &t * (&row[1][k] - &row[0][k]));
                    row[usize::from(side == 4)] = cut;
                }
                rows.push(row);
            }
            sections.push(rows);
        }
        Some(sections)
    }

    /// Squared distance lower bounds for the five nonadjacent ring pairs in
    /// (0,2), (0,3), (1,3), (1,4), (2,4) order. Each point can have its own U.
    pub fn nonadjacent_side_gap_bounds_squared(&self) -> Option<[Q; 5]> {
        use num_traits::Zero;
        let sections = self.common_sections()?;
        let runout = self.caps()[0].runout();
        let reference = &runout.supports[0];
        let exact = |x| Q::from_float(x);
        let start = exact(reference.knots_u[reference.degree_u])?;
        let span = exact(reference.knots_u[reference.control_points.len()])? - &start;
        let along = runout.traces[0].along;
        let [lo, hi] = [
            (exact(along[0])? - &start) / &span,
            (exact(along[1])? - &start) / &span,
        ];
        let mut bounds = Vec::new();
        let mut hulls = Vec::new();
        for rows in sections {
            let mut controls = Vec::new();
            for j in 0..rows[0].len() {
                let net: Vec<[Q; 4]> = rows
                    .iter()
                    .enumerate()
                    .map(|(i, row)| {
                        let w = exact(reference.weights[i][0])?;
                        Some([
                            &row[j][0] * &w,
                            &row[j][1] * &w,
                            exact(reference.control_points[i][0][0])? * &w,
                            w,
                        ])
                    })
                    .collect::<Option<_>>()?;
                // The k-th restricted control is the homogeneous blossom
                // at n-k copies of lo and k copies of hi.
                let n = net.len() - 1;
                for k in 0..=n {
                    let mut column = net.clone();
                    for step in 0..n {
                        let t = if step < n - k { &lo } else { &hi };
                        for i in 0..n - step {
                            column[i] = std::array::from_fn(|a| {
                                &column[i][a] + t * (&column[i + 1][a] - &column[i][a])
                            });
                        }
                    }
                    let h = &column[0];
                    controls.push([&h[0] / &h[3], &h[1] / &h[3], &h[2] / &h[3]]);
                }
            }
            let first = controls.first()?;
            bounds.push(std::array::from_fn::<_, 2, _>(|k| {
                let values = controls.iter().map(|p| &p[k]);
                (
                    values.clone().fold(&first[k], Ord::min).clone(),
                    values.fold(&first[k], Ord::max).clone(),
                )
            }));
            hulls.push(controls);
        }
        let [b02, b03, b13, b14, b24] = [(0, 2), (0, 3), (1, 3), (1, 4), (2, 4)].map(|(i, j)| {
            let mut lower: Q = (0..2)
                .map(|axis| {
                    let (a, b) = (&bounds[i][axis], &bounds[j][axis]);
                    let gap = Q::zero().max(&a.0 - &b.1).max(&b.0 - &a.1);
                    &gap * &gap
                })
                .sum();
            // Project each convex hull onto normals of its longitudinal
            // chords in the XY and XZ planes. Each projected interval
            // separation bounds distances for independently chosen U.
            for hull in [&hulls[i], &hulls[j]] {
                let a = &hull[0];
                let b = &hull[reference.degree_u];
                let dx = &b[2] - &a[2];
                for axis in 0..2 {
                    let dy = &b[axis] - &a[axis];
                    if dx.is_zero() || dy.is_zero() {
                        continue;
                    }
                    let range = |points: &Vec<[Q; 3]>| {
                        let values = points.iter().map(|p| &dx * &p[axis] - &dy * &p[2]);
                        Some((values.clone().min()?, values.max()?))
                    };
                    let (amin, amax) = range(&hulls[i])?;
                    let (bmin, bmax) = range(&hulls[j])?;
                    let gap = Q::zero().max(amin - bmax).max(bmin - amax);
                    lower = lower.max(&gap * &gap / (&dx * &dx + &dy * &dy));
                }
            }
            Some(lower)
        });
        Some([b02?, b03?, b13?, b14?, b24?])
    }

    /// Two exact cap witnesses joined by an X-directed material chord. Certify
    /// a nonzero winding at the requested YZ throughout the swept interval.
    pub fn axial_material_chord(
        &self,
        yz: [Q; 2],
        max_cells: usize,
    ) -> nurbs_core::Result<Option<[[Q; 3]; 2]>> {
        use num_traits::Zero;
        let planes = self.caps().each_ref().map(|cap| cap.plane());
        if planes
            .iter()
            .any(|p| p[0].is_zero() || !p[1].is_zero() || !p[2].is_zero())
            || !self.cap_contacts_only_at_registered_edges()
            || !self.side_contacts_only_at_registered_edges(max_cells)?
        {
            return Ok(None);
        }
        let Some(sections) = self.common_sections() else {
            return Ok(None);
        };
        let mut winding = 0_i32;
        for rows in sections {
            let points = rows.iter().flatten();
            // These convex hulls miss the negative-Y ray at the chosen Z.
            if points.clone().all(|p| p[0] > yz[0])
                || points.clone().all(|p| p[1] > yz[1])
                || points.clone().all(|p| p[1] < yz[1])
            {
                continue;
            }
            if !points.clone().all(|p| p[0] < yz[0]) {
                return Ok(None);
            }
            // Entire edge is strictly left. Its net signed crossings depend
            // only on the two endpoint heights, even for nonmonotone curves.
            for (index, sign) in [(0, -1), (rows[0].len() - 1, 1)] {
                if rows.iter().all(|r| r[index][1] > yz[1]) {
                    winding += sign;
                } else if !rows.iter().all(|r| r[index][1] < yz[1]) {
                    return Ok(None);
                }
            }
        }
        Ok((winding.abs() == 1)
            .then(|| planes.map(|p| [-&p[3] / &p[0], yz[0].clone(), yz[1].clone()])))
    }

    /// Bound volume by integrating transverse Bernstein sections over X.
    /// The longitudinal normalized basis weights are common, positive, and
    /// sum to one. The section integral is thus a convex combination of
    /// mixed row integrals (one weight each for Y and the derivative of Z).
    pub fn section_volume_bounds(&self, max_cells: usize) -> nurbs_core::Result<Option<[Q; 2]>> {
        use num_traits::{Signed, Zero};
        if !self.cap_contacts_only_at_registered_edges()
            || !self.side_contacts_only_at_registered_edges(max_cells)?
        {
            return Ok(None);
        }
        let planes = self.caps().each_ref().map(|cap| cap.plane());
        if planes
            .iter()
            .any(|p| p[0].is_zero() || !p[1].is_zero() || !p[2].is_zero())
        {
            return Ok(None);
        }
        let Some(sections) = self.common_sections() else {
            return Ok(None);
        };
        let span = (&planes[0][3] / &planes[0][0] - &planes[1][3] / &planes[1][0]).abs();
        let choose = |n: usize, k: usize| -> i64 {
            (0..k).fold(1, |v, i| v * (n - i) as i64 / (i + 1) as i64)
        };
        let mut integrals = Vec::new();
        for a in 0..sections[0].len() {
            for b in 0..sections[0].len() {
                let mut area = Q::zero();
                for rows in &sections {
                    let n = rows[a].len() - 1;
                    // Integrate B_i^n times the derivative's B_j^(n-1).
                    // The n from differentiation cancels half of 2n.
                    for i in 0..=n {
                        for j in 0..n {
                            let factor = Q::new(
                                (choose(n, i) * choose(n - 1, j)).into(),
                                (2 * choose(2 * n - 1, i + j)).into(),
                            );
                            area += &rows[a][i][0] * (&rows[b][j + 1][1] - &rows[b][j][1]) * factor;
                        }
                    }
                }
                integrals.push(area * &span);
            }
        }
        // Remove an affine trend in X before bounding the residual. The
        // shared basis reproduces X from its row controls, so the trend
        // integrates exactly at the midpoint of the two cap positions.
        let surface = &self.caps()[0].runout().supports[0];
        let xs: Vec<Q> = surface
            .control_points
            .iter()
            .map(|row| Q::from_float(row[0][0]))
            .collect::<Option<_>>()
            .ok_or_else(|| super::refused("Unrepresentable support control"))?;
        let n = xs.len();
        if n == 2 {
            // With two longitudinal rows the second normalized basis weight
            // is affine in physical X, even for unequal projective weights.
            // The section area is quadratic, so Simpson integration is exact.
            let t = planes.map(|p| (-&p[3] / &p[0] - &xs[0]) / (&xs[1] - &xs[0]));
            let scaled_area = |t: &Q| {
                let u = Q::from_integer(1.into()) - t;
                &integrals[0] * &u * &u
                    + (&integrals[1] + &integrals[2]) * &u * t
                    + &integrals[3] * t * t
            };
            let mid = (&t[0] + &t[1]) / num_bigint::BigInt::from(2);
            let volume = (scaled_area(&t[0])
                + scaled_area(&mid) * num_bigint::BigInt::from(4)
                + scaled_area(&t[1]))
            .abs()
                / num_bigint::BigInt::from(6);
            return Ok((!volume.is_zero()).then(|| [volume.clone(), volume]));
        }
        for a in 0..n {
            for b in 0..a {
                let mean =
                    (&integrals[a * n + b] + &integrals[b * n + a]) / num_bigint::BigInt::from(2);
                integrals[a * n + b] = mean.clone();
                integrals[b * n + a] = mean;
            }
        }
        let slope = (&integrals[n * n - 1] - &integrals[0]) / (&xs[n - 1] - &xs[0]);
        let twice_mid = -&planes[0][3] / &planes[0][0] - &planes[1][3] / &planes[1][0];
        let empty = || super::refused("Empty section integrals");
        let old_low = integrals.iter().min().ok_or_else(empty)?.clone();
        let old_high = integrals.iter().max().ok_or_else(empty)?.clone();
        for (k, coefficient) in integrals.iter_mut().enumerate() {
            *coefficient +=
                &slope * (&twice_mid - &xs[k / n] - &xs[k % n]) / num_bigint::BigInt::from(2);
        }
        let low = integrals.iter().min().ok_or_else(empty)?.max(&old_low);
        let high = integrals.iter().max().ok_or_else(empty)?.min(&old_high);
        if low.is_positive() {
            Ok(Some([low.clone(), high.clone()]))
        } else if high.is_negative() {
            Ok(Some([-high, -low]))
        } else {
            Ok(None)
        }
    }

    /// Sufficient global exclusion for the ten side pairs of an assembled shell.
    pub fn side_contacts_only_at_registered_edges(
        &self,
        max_cells: usize,
    ) -> nurbs_core::Result<bool> {
        if !self.face_injectivity(max_cells)?.iter().all(|v| *v) {
            return Ok(false);
        }
        let Some(sections) = self.common_sections() else {
            return Ok(false);
        };
        for a in 0..5 {
            for b in a + 1..5 {
                let adjacent = b == a + 1 || (a == 0 && b == 4);
                let a_end = if b == a + 1 {
                    sections[a][0].len() - 1
                } else {
                    0
                };
                let b_end = if b == a + 1 {
                    0
                } else {
                    sections[b][0].len() - 1
                };
                let separated = [[1, 0], [0, 1], [1, 1], [1, -1]].into_iter().any(|axis| {
                    [1, -1].into_iter().any(|sign| {
                        let project = |p: &[Q; 2]| {
                            &p[0] * num_bigint::BigInt::from(sign * axis[0])
                                + &p[1] * num_bigint::BigInt::from(sign * axis[1])
                        };
                        sections[a].iter().zip(&sections[b]).all(|(ra, rb)| {
                            let pa: Vec<_> = ra.iter().map(project).collect();
                            let pb: Vec<_> = rb.iter().map(project).collect();
                            let (Some(upper), Some(lower)) = (pa.iter().max(), pb.iter().min())
                            else {
                                return false;
                            };
                            if !adjacent {
                                return upper < lower;
                            }
                            // An open Bezier section is strictly below/above
                            // its extremum if any control is strictly inside.
                            // Keep the far endpoint off the contact line too.
                            upper == lower
                                && &pa[a_end] == upper
                                && &pb[b_end] == lower
                                && (&pa[ra.len() - 1 - a_end] < upper
                                    || &pb[rb.len() - 1 - b_end] > lower)
                        })
                    })
                });
                if !separated {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}
