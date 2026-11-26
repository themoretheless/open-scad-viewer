use super::*;

/// One matched section in a common clock. Each UV row uses its source's native domain.
#[derive(Clone, Debug, PartialEq)]
pub struct PairedRuledSection {
    pub free_axes: [usize; 2],
    pub world: Vec<[Q; 4]>,
    pub uv: [Vec<[Q; 3]>; 2],
    pub domains: [[[f64; 2]; 2]; 2],
}

/// Match full planar sections of two translational surfaces. Equality compares
/// every homogeneous coefficient up to a single positive gauge and reversal.
/// This proves the returned traces; it does not exclude intersections off the plane.
pub fn paired_ruled_plane_sections(
    surfaces: [&Surface; 2],
    normal: [f64; 3],
    offset: f64,
    max_cells: usize,
) -> Result<Option<Vec<PairedRuledSection>>> {
    let mut remaining = max_cells;
    let mut collect = |surface| {
        let allowance = max_cells / 3;
        remaining -= allowance;
        ruled_plane_span_arcs(surface, normal, offset, allowance)
    };
    let (Some(first), Some(mut second)) = (collect(surfaces[0])?, collect(surfaces[1])?) else {
        return Ok(None);
    };
    if first.len() != second.len() {
        return Ok(None);
    }
    let mut result = Vec::with_capacity(first.len());
    for a in first {
        let Some(world) = a.world else {
            return Ok(None);
        };
        let mut matched = None;
        for (i, b) in second.iter().enumerate() {
            let Some(other) = &b.world else {
                return Ok(None);
            };
            if other.len() != world.len() {
                continue;
            }
            for reverse in [false, true] {
                remaining = remaining.checked_sub(1).ok_or_else(|| {
                    crate::Error::new(
                        crate::RESOURCE_LIMIT,
                        "Ruled section pairing allowance exhausted",
                    )
                })?;
                let at = |j| if reverse { other.len() - 1 - j } else { j };
                let gauge = &other[at(0)][3] / &world[0][3];
                if world
                    .iter()
                    .enumerate()
                    .all(|(j, p)| (0..4).all(|k| &p[k] * &gauge == other[at(j)][k]))
                {
                    if matched.is_some() {
                        return Ok(None);
                    }
                    matched = Some((i, reverse));
                }
            }
        }
        let Some((i, reverse)) = matched else {
            return Ok(None);
        };
        let mut b = second.swap_remove(i);
        let mut uv = b.arcs.pop().unwrap();
        if reverse {
            uv.reverse();
        }
        result.push(PairedRuledSection {
            free_axes: [a.free_axis, b.free_axis],
            world,
            domains: [a.domain, b.domain],
            uv: [a.arcs.into_iter().next().unwrap(), uv],
        });
    }
    Ok(Some(result))
}

/// Discover and verify common section curves on the two axial bisector
/// planes of centered extrusion profiles. A candidate that fails full
/// coefficient matching contributes no branch.
pub fn discover_ruled_bisector_sections(
    surfaces: [&Surface; 2],
    max_cells: usize,
) -> Result<Vec<Vec<PairedRuledSection>>> {
    let mut axes = [[0.; 3]; 2];
    let mut centers = [[0.; 3]; 2];
    for (i, surface) in surfaces.into_iter().enumerate() {
        surface.validate()?;
        let rows = &surface.control_points;
        if rows.iter().flatten().any(|p| p.len() != 3) {
            return Ok(Vec::new());
        }
        let end = match (surface.periodic_u, surface.periodic_v) {
            (true, false) if surface.degree_v == 1 => rows[0].last().unwrap(),
            (false, true) if surface.degree_u == 1 => &rows.last().unwrap()[0],
            _ => return Ok(Vec::new()),
        };
        let axis = std::array::from_fn::<_, 3, _>(|k| end[k] - rows[0][0][k]);
        let length = axis[0].hypot(axis[1]).hypot(axis[2]);
        if !length.is_finite() || length == 0. {
            return Ok(Vec::new());
        }
        axes[i] = axis.map(|v| v / length);
        for k in 0..3 {
            let (lo, hi) = rows
                .iter()
                .flatten()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                    (lo.min(p[k]), hi.max(p[k]))
                });
            centers[i][k] = lo.midpoint(hi);
        }
    }
    // Axial limits locate the end caps but do not locate the intersection
    // of the profile axes. Use their closest points to propose bisectors;
    // exact homogeneous matching below still verifies each proposed trace.
    let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| a[k]*b[k]).sum::<f64>();
    let delta = std::array::from_fn(|k| centers[1][k] - centers[0][k]);
    let [u,v] = axes;
    let (uu,uv,vv) = (dot(u,u), dot(u,v), dot(v,v));
    let determinant = uu*vv - uv*uv;
    let (t,s) = if determinant > 0. {
        ((vv*dot(u,delta) - uv*dot(v,delta))/determinant,
         (uv*dot(u,delta) - uu*dot(v,delta))/determinant)
    } else { (0.,0.) };
    let center: [f64; 3] = std::array::from_fn(|k|
        (centers[0][k] + t*u[k]).midpoint(centers[1][k] + s*v[k]));
    if center.iter().any(|x| !x.is_finite()) { return Ok(Vec::new()); }
    let mut branches = Vec::new();
    for sign in [-1., 1.] {
        let normal = std::array::from_fn(|k| axes[0][k] + sign * axes[1][k]);
        if normal == [0.; 3] {
            continue;
        }
        let offset = (0..3).map(|k| normal[k] * center[k]).sum();
        if let Some(matches) = paired_ruled_plane_sections(surfaces, normal, offset, max_cells / 2)?
        {
            branches.push(matches);
        }
    }
    Ok(branches)
}

type Point = [Q; 3];

fn cross(a: &Point, b: &Point) -> Point {
    std::array::from_fn(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        &a[j] * &b[k] - &a[k] * &b[j]
    })
}

// One global direction is needed even when every local element is ruled.
fn translation(surface: &Surface) -> Option<Point> {
    let rows = &surface.control_points;
    let (n, m) = (rows.len(), rows[0].len());
    let (count, length) = if surface.periodic_u { (n, m) } else { (m, n) };
    if length != 2 {
        return None;
    }
    let mut direction = None;
    for i in 0..count {
        let (a, b) = if surface.periodic_u {
            ([i, 0], [i, 1])
        } else {
            ([0, i], [1, i])
        };
        let w = surface.weights[a[0]][a[1]];
        if w <= 0. || w != surface.weights[b[0]][b[1]] {
            return None;
        }
        let d = std::array::from_fn(|k| {
            Q::from_float(rows[b[0]][b[1]][k]).unwrap()
                - Q::from_float(rows[a[0]][a[1]][k]).unwrap()
        });
        if direction.as_ref().is_some_and(|v| v != &d) {
            return None;
        }
        direction = Some(d);
    }
    direction
}

struct SliceRange {
    ends: [Point; 2],
    levels: [Q; 2],
}

fn monotone_slices(section: &PairedRuledSection, normal: &Point) -> Option<SliceRange> {
    let point = |p: &[Q; 4]| std::array::from_fn(|k| &p[k] / &p[3]);
    let heights: Vec<Q> = section
        .world
        .iter()
        .map(|p| (0..3).map(|k| &normal[k] * &p[k]).sum::<Q>() / &p[3])
        .collect();
    let last = heights.len() - 1;
    let increasing = heights[0] < heights[last];
    // Ordered control values with positive Bernstein weights and distinct
    // end values imply strict monotonicity in the open interval.
    if heights[0] == heights[last]
        || !heights.windows(2).all(|w| {
            if increasing {
                w[0] <= w[1]
            } else {
                w[0] >= w[1]
            }
        })
    {
        return None;
    }
    let order = if increasing { [0, last] } else { [last, 0] };
    Some(SliceRange {
        ends: order.map(|i| point(&section.world[i])),
        levels: order.map(|i| heights[i].clone()),
    })
}

/// Return the bisector traces only after proving coverage of every original
/// span pair by slicing perpendicular to both extrusion directions.
pub fn complete_ruled_bisector_sections(
    surfaces: [&Surface; 2],
    max_cells: usize,
) -> Result<Option<Vec<Vec<PairedRuledSection>>>> {
    let branches = discover_ruled_bisector_sections(surfaces, max_cells / 2)?;
    let Some(first) = branches.first() else {
        return Ok(None);
    };
    let profile_axes = surfaces.map(|surface| usize::from(surface.periodic_v));
    if branches
        .iter()
        .flatten()
        .any(|s| s.free_axes != profile_axes)
    {
        return Ok(None);
    }
    let [Some(a), Some(b)] = surfaces.map(translation) else {
        return Ok(None);
    };
    let normal = cross(&a, &b);
    if normal.iter().all(Q::is_zero) {
        return Ok(None);
    }
    let Some(slices) = first
        .iter()
        .map(|s| monotone_slices(s, &normal))
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(None);
    };
    let mut remaining = max_cells - max_cells / 2;
    let mut debit = || {
        remaining = remaining.checked_sub(1).ok_or_else(|| {
            crate::Error::new(
                crate::RESOURCE_LIMIT,
                "Ruled section coverage allowance exhausted",
            )
        })?;
        Ok::<(), crate::Error>(())
    };
    for (left, ls) in first.iter().zip(&slices) {
        for (right, rs) in first.iter().zip(&slices) {
            debit()?;
            let lo = (&ls.levels[0]).max(&rs.levels[0]);
            let hi = (&ls.levels[1]).min(&rs.levels[1]);
            if lo > hi {
                continue;
            }
            // At each common height the profiles give just one ruling per
            // wall. Nonparallel lines intersect in at most one world point.
            let domains = [left.domains[0], right.domains[1]];
            let mut matched = false;
            for s in branches.iter().flatten() {
                debit()?;
                if s.domains == domains {
                    matched = true;
                    break;
                }
            }
            if matched {
                continue;
            }
            if lo != hi {
                return Ok(None);
            }
            let origins = [ls, rs].map(|slice| &slice.ends[usize::from(slice.levels[1] == *lo)]);
            let mut covered = false;
            'ports: for s in branches.iter().flatten() {
                for p in [s.world.first().unwrap(), s.world.last().unwrap()] {
                    debit()?;
                    if [&a, &b].into_iter().zip(origins).all(|(direction, o)| {
                        let delta = std::array::from_fn(|k| &p[k] - &o[k] * &p[3]);
                        cross(&delta, direction).iter().all(Q::is_zero)
                    }) {
                        covered = true;
                        break 'ports;
                    }
                }
            }
            if !covered {
                return Ok(None);
            }
        }
    }
    Ok(Some(branches))
}

impl super::super::QualifiedRuledSections {
    /// Restrict each source ruling between the two section curves. The
    /// profile clock is unchanged. The other parameter runs from zero to
    /// one between the lower and upper intersections in source orientation.
    pub fn between_section_patches(&self, side: usize) -> Result<Option<Vec<Surface>>> {
        check(side < 2, "Invalid ruled source side")?;
        let [first, second] = self.sections() else {
            return Ok(None);
        };
        let surface = [self.source().first(), self.source().second()][side];
        let Some(direction) = translation(surface) else {
            return Ok(None);
        };
        let axis = direction.iter().position(|v| !v.is_zero()).unwrap();
        let mut patches = Vec::with_capacity(first.len());
        for a in first {
            let Some(b) = second.iter().find(|b| b.domains[side] == a.domains[side]) else {
                return Ok(None);
            };
            let ordered = |s: &PairedRuledSection| {
                let uv = &s.uv[side];
                let k = s.free_axes[side];
                let (start, end) = (&uv[0], uv.last().unwrap());
                let mut poles = s.world.clone();
                if &end[k] * &start[2] < &start[k] * &end[2] {
                    poles.reverse();
                }
                poles
            };
            let (mut low, mut high) = (ordered(a), ordered(b));
            if low.len() != high.len() {
                return Ok(None);
            }
            let ratio = &high[0][3] / &low[0][3];
            let mut signs = Vec::new();
            for (p, q) in low.iter().zip(&high) {
                if &p[3] * &ratio != q[3] {
                    return Ok(None);
                }
                signs.push((&q[axis] - &p[axis] * &ratio) * &direction[axis]);
            }
            // Identical positive weights give a common Bernstein denominator.
            // A one-sided nonzero difference proves strict interior ordering.
            if signs.iter().all(Q::is_zero) {
                return Ok(None);
            }
            if signs.iter().all(|s| s <= &Q::zero()) {
                std::mem::swap(&mut low, &mut high);
            } else if !signs.iter().all(|s| s >= &Q::zero()) {
                return Ok(None);
            }
            let Some(patch) = between_patch(&low, &high, a.free_axes[side], a.domains[side])?
            else {
                return Ok(None);
            };
            patches.push(patch);
        }
        Ok(Some(patches))
    }
}

impl super::super::QualifiedRuledSections {
    /// The two complementary wall strips in native profile order, from each
    /// original axial rim to the nearest certified section.
    pub fn outside_section_patches(&self, side: usize) -> Result<Option<Vec<[Surface; 2]>>> {
        let Some(middle) = self.between_section_patches(side)? else {
            return Ok(None);
        };
        let surface = [self.source().first(), self.source().second()][side];
        let free = usize::from(surface.periodic_v);
        let knots = [&surface.knots_u, &surface.knots_v][free];
        let degree = [surface.degree_u, surface.degree_v][free];
        let mut strips = Vec::with_capacity(middle.len());
        for (s, patch) in self.sections()[0].iter().zip(middle) {
            let domain = s.domains[side];
            let Some(span) = knots.windows(2).position(|w| w == domain[free]) else {
                return Ok(None);
            };
            let index = |i, j| if free == 0 { [i, j] } else { [j, i] };
            let poles = |s: &Surface, start: usize, end: usize| -> Vec<[Q; 4]> {
                (0..=degree)
                    .map(|i| {
                        let [u, v] = index(start + i, end);
                        let w = Q::from_float(s.weights[u][v]).unwrap();
                        std::array::from_fn(|k| {
                            if k == 3 {
                                w.clone()
                            } else {
                                Q::from_float(s.control_points[u][v][k]).unwrap() * &w
                            }
                        })
                    })
                    .collect()
            };
            let mut pair = Vec::with_capacity(2);
            for end in 0..2 {
                let rim = poles(surface, span - degree, end);
                let cut = poles(&patch, 0, end);
                let ratio = &rim[0][3] / &cut[0][3];
                if !rim.iter().zip(&cut).all(|(p, q)| p[3] == &ratio * &q[3]) {
                    return Ok(None);
                }
                let (lo, hi) = if end == 0 { (&rim, &cut) } else { (&cut, &rim) };
                let Some(strip) = between_patch(lo, hi, free, domain)? else {
                    return Ok(None);
                };
                pair.push(strip);
            }
            strips.push(pair.try_into().unwrap());
        }
        Ok(Some(strips))
    }
}

fn between_patch(
    low: &[[Q; 4]],
    high: &[[Q; 4]],
    free: usize,
    domain: [[f64; 2]; 2],
) -> Result<Option<Surface>> {
    use num_traits::ToPrimitive;
    let exact = |q: &Q| q.to_f64().filter(|v| Q::from_float(*v).as_ref() == Some(q));
    let degree = low.len() - 1;
    let degrees = if free == 0 { [degree, 1] } else { [1, degree] };
    let mut knots = degrees.map(|_| Vec::new());
    for k in 0..2 {
        let [lo, hi] = if k == free { domain[k] } else { [0., 1.] };
        knots[k] = [vec![lo; degrees[k] + 1], vec![hi; degrees[k] + 1]].concat();
    }
    let [ku, kv] = knots;
    let mut patch = Surface {
        degree_u: degrees[0],
        degree_v: degrees[1],
        knots_u: ku,
        knots_v: kv,
        control_points: vec![],
        weights: vec![],
        periodic_u: false,
        periodic_v: false,
    };
    for u in 0..=degrees[0] {
        let mut row = Vec::new();
        let mut weights = Vec::new();
        for v in 0..=degrees[1] {
            let [i, j] = if free == 0 { [u, v] } else { [v, u] };
            let p = &[low, high][j][i];
            let Some(coords) = (0..3)
                .map(|k| exact(&(&p[k] / &p[3])))
                .collect::<Option<Vec<_>>>()
            else {
                return Ok(None);
            };
            let Some(w) = exact(&low[i][3]) else {
                return Ok(None);
            };
            row.push(coords);
            weights.push(w);
        }
        patch.control_points.push(row);
        patch.weights.push(weights);
    }
    patch.validate()?;
    Ok(Some(patch))
}
