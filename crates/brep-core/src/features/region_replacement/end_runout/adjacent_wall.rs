//! Normal-chord exclusion across the five sewn longitudinal seams.
use super::{CappedRunoutShell, refused};
use nurbs_core::{Result, normal_alignment as normals, surface::Surface, surface_distance};

type Rectangle = [[f64; 2]; 2];

fn exclude_product(
    s: [&Surface; 2],
    uv: [Rectangle; 2],
    seam: [f64; 2],
    sine: f64,
    double: f64,
    seam_domain: [f64; 2],
) -> Result<bool> {
    let pair = normals::inspect_pair(s, uv, double, 2)?;
    if pair.aligned == Some(false) {
        return Ok(true);
    }
    let bounds = [
        surface_distance::rectangle_bounds(s[0], uv[0])?,
        surface_distance::rectangle_bounds(s[1], uv[1])?,
    ];
    let points = std::array::from_fn(|i| std::array::from_fn(|k| bounds[i][k]));
    if normals::endpoint_chord_excluded(points, pair.normal_components, sine)? {
        return Ok(true);
    }

    // Decompose the chord into two forward V paths and the signed U path
    // along the admitted common seam. Each derivative enclosure covers the
    // complete path between its endpoints.
    let along = seam_domain;
    let (Some(tangent), _) = normals::derivative_path_bounds(s[0], [along, [seam[0]; 2]], 0, 1)?
    else {
        return Ok(false);
    };
    let mut transverse = [[[0.; 2]; 3]; 2];
    for i in 0..2 {
        let mut path = uv[i];
        path[1] = [seam[i].min(path[1][0]), seam[i].max(path[1][1])];
        let (Some(d), _) = normals::derivative_path_bounds(s[i], path, 1, 1)? else {
            return Ok(false);
        };
        transverse[i] = d.components();
    }
    for n in pair.normal_components.into_iter().flatten() {
        if normals::shared_chord_cone_excluded(tangent.components(), transverse, n, sine)? {
            return Ok(true);
        }
    }
    Ok(false)
}

impl CappedRunoutShell<'_> {
    /// Exact minimum under the two-endpoint normal criterion, when an axial
    /// material chord attains the parallel-cap bound and all 28 unordered
    /// same/distinct face products exclude shorter admissible chords.
    pub fn minimum_wall_at_axial_chord(
        &self,
        yz: [num_rational::BigRational; 2],
        sine: f64,
        cells_per_check: usize,
    ) -> Result<Option<num_rational::BigRational>> {
        use num_rational::BigRational as Q;
        use num_traits::{Signed, ToPrimitive};
        if !(0.0..1.0).contains(&sine) || cells_per_check > 100_000 {
            return Err(refused("Invalid wall normal tolerance or cell budget"));
        }
        let Some([a, b]) = self.axial_material_chord(yz, cells_per_check)? else {
            return Ok(None);
        };
        let length = (&b[0] - &a[0]).abs();
        let squared = &length * &length;
        if self.parallel_cap_gap_squared() != Some(squared.clone())
            || !self
                .nonadjacent_side_gap_bounds_squared()
                .is_some_and(|gaps| gaps.iter().all(|g| *g >= squared))
        {
            return Ok(None);
        }
        let Some(bound) = length.to_f64().map(f64::next_up).filter(|v| v.is_finite()) else {
            return Ok(None);
        };
        if Q::from_float(bound).is_none_or(|q| q < length) {
            return Ok(None);
        }
        let same = self.exclude_same_face_wall_chords(
            bound,
            sine,
            nurbs_core::surface_self_chord_coverage::Limits {
                cells: cells_per_check,
                spans: cells_per_check,
            },
        )?;
        if !same.into_iter().all(|ok| ok)
            || !self
                .exclude_cap_side_wall_chords(sine, cells_per_check)?
                .into_iter()
                .all(|ok| ok)
            || !self
                .exclude_adjacent_wall_chords(sine, cells_per_check)?
                .into_iter()
                .all(|ok| ok)
        {
            return Ok(None);
        }
        Ok(Some(length))
    }

    /// One result per adjacent pair in ring order, including the closing pair.
    pub fn exclude_adjacent_wall_chords(
        &self,
        sine: f64,
        cells_per_pair: usize,
    ) -> Result<[bool; 5]> {
        if !(0.0..1.0).contains(&sine) || cells_per_pair > 100000 {
            return Err(refused("Invalid wall normal tolerance or cell budget"));
        }
        let mut out = [false; 5];
        let Some(double) = crate::material_wall_coverage::necessary_normal_sine(sine)? else {
            return Ok(out);
        };
        let r = self.caps()[0].runout();
        let panel = &r.panels()[0];
        let face = &panel.faces[0];
        let along = r.traces[0].along;
        let pc = &panel.loops[face.outer].coedges[0].pcurve;
        if pc.control_points.len() != 2 {
            return Ok(out);
        }
        let panel_u = [pc.control_points[0][0], pc.control_points[1][0]];
        if panel_u[0] >= panel_u[1] {
            return Ok(out);
        }
        let domains = [panel_u, r.traces[1].along, along, along, along];
        let sides = [
            &face.surface,
            &r.supports[1],
            &self.walls()[0],
            &self.walls()[1],
            &r.supports[0],
        ];
        let mut ranges =
            sides.map(|s| [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]]);
        ranges[1][0] = r.traces[1].at;
        ranges[4][1] = r.traces[0].at;
        for i in 0..5 {
            let j = (i + 1) % 5;
            let surfaces = [sides[i], sides[j]];
            let seam = [ranges[i][1], ranges[j][0]];
            let mut pending = vec![([[domains[i], ranges[i]], [domains[j], ranges[j]]], 0)];
            for _ in 0..cells_per_pair {
                let Some((uv, depth)) = pending.pop() else {
                    break;
                };
                let seam_domain = if domains[i] == domains[j] {
                    [uv[0][0][0].min(uv[1][0][0]), uv[0][0][1].max(uv[1][0][1])]
                } else {
                    domains[i]
                };
                if exclude_product(surfaces, uv, seam, sine, double, seam_domain)? {
                    continue;
                }
                let (side, axis) = ((depth / 2) % 2, depth % 2);
                let [lo, hi] = uv[side][axis];
                let mid = lo * 0.5 + hi * 0.5;
                if !(lo < mid && mid < hi) {
                    pending.push((uv, depth));
                    break;
                }
                let mut halves = [uv; 2];
                halves[0][side][axis][1] = mid;
                halves[1][side][axis][0] = mid;
                pending.extend(halves.map(|v| (v, depth + 1)));
            }
            out[i] = pending.is_empty();
        }
        Ok(out)
    }
}
