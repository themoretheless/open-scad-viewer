//! Height-plane sections of Bezier spans affine in one parameter. All
//! coordinates below are normalized span coordinates in Bernstein form.
use super::*;

#[derive(Clone, Debug)]
pub struct RuledHeightSection {
    pub free_axis: usize,
    pub numerator: Vec<Q>,
    pub denominator: Vec<Q>,
    pub intervals: Vec<[Q; 2]>,
}

fn split(row: &[Q], t: &Q) -> [Vec<Q>; 2] {
    let mut level = row.to_vec();
    let mut left = vec![level[0].clone()];
    let mut right = vec![level[level.len() - 1].clone()];
    while level.len() > 1 {
        level = level
            .windows(2)
            .map(|p| &p[0] + t * (&p[1] - &p[0]))
            .collect();
        left.push(level[0].clone());
        right.push(level[level.len() - 1].clone());
    }
    right.reverse();
    [left, right]
}

/// Solve N(t)/D(t) for the dependent coordinate and certify the subset of
/// [0,1] on which 0 <= N <= D. Mixed-sign leaves require more subdivision.
pub fn ruled_height_section(
    surface: &Surface,
    coordinate: usize,
    height: f64,
    max_cells: usize,
) -> Result<Option<RuledHeightSection>> {
    ruled_section_in_domain(surface, coordinate, height, max_cells, None)
}

fn ruled_section_in_domain(
    surface: &Surface, coordinate: usize, height: f64, max_cells: usize,
    domain: Option<[[f64; 2]; 2]>,
) -> Result<Option<RuledHeightSection>> {
    check(coordinate < 3, "Invalid ruled section coordinate")?;
    let mut normal = [0.; 3];
    normal[coordinate] = 1.;
    plane_section_in_domain(surface, normal, height, max_cells, domain)
}

fn plane_section_in_domain(
    surface: &Surface, normal: [f64; 3], offset: f64, max_cells: usize,
    domain: Option<[[f64; 2]; 2]>,
) -> Result<Option<RuledHeightSection>> {
    surface.validate()?;
    check(normal.iter().all(|v| v.is_finite()) && normal != [0.; 3]
        && offset.is_finite() && max_cells > 0, "Invalid ruled plane section")?;
    let degrees = [surface.degree_u, surface.degree_v];
    let knots = [&surface.knots_u, &surface.knots_v];
    if surface.periodic_u
        || surface.periodic_v
        || surface
            .control_points
            .iter()
            .flatten()
            .any(|p| p.len() != 3)
        || (0..2).any(|k| {
            let d = degrees[k];
            d == 0
                || knots[k].len() != 2 * (d + 1)
                || knots[k][..=d].iter().any(|x| *x != knots[k][d])
                || knots[k][d + 1..].iter().any(|x| *x != knots[k][d + 1])
        })
    {
        return Ok(None);
    }
    let normal = normal.map(|x| Q::from_float(x).unwrap());
    let offset = Q::from_float(offset).unwrap();
    let gauge = Q::from_float(surface.weights[0][0]).unwrap();
    for free in 0..2 {
        let d = degrees[1 - free];
        let mut num = Vec::new();
        let mut den = Vec::new();
        for i in 0..=degrees[free] {
            let h = |j| {
                let [u, v]: [usize; 2] = if free == 0 { [i, j] } else { [j, i] };
                let p = &surface.control_points[u][v];
                let signed = (0..3).map(|k| &normal[k] * Q::from_float(p[k]).unwrap())
                    .sum::<Q>() - &offset;
                signed * Q::from_float(surface.weights[u][v]).unwrap() / &gauge
            };
            let start = h(0);
            let delta = h(d) - &start;
            if (1..d).any(|j| h(j) != &start + &delta * Q::new(j.into(), d.into())) {
                break;
            }
            num.push(-start);
            den.push(delta);
        }
        if den.len() != degrees[free] + 1 {
            continue;
        }
        if den.iter().all(|x| x < &Q::zero()) {
            for x in num.iter_mut().chain(&mut den) {
                *x = -x.clone();
            }
        }
        if !den.iter().all(|x| x > &Q::zero()) {
            continue;
        }
        let mut bounds = [[Q::zero(), Q::one()], [Q::zero(), Q::one()]];
        if let Some(domain) = domain {
            for k in 0..2 {
                let start = knots[k][degrees[k]];
                let end = knots[k][degrees[k]+1];
                let [lo, hi] = domain[k];
                check(start <= lo && lo < hi && hi <= end, "Invalid ruled face trim rectangle")?;
                let start = Q::from_float(start).unwrap();
                let length = Q::from_float(end).unwrap() - &start;
                bounds[k] = [lo, hi].map(|x| (Q::from_float(x).unwrap() - &start) / &length);
            }
        }
        // Positive denominator makes these two Bernstein signs equivalent
        // to the dependent parameter lying in the authored trim interval.
        let [low, high] = &bounds[1-free];
        let lower: Vec<_> = den.iter().zip(&num).map(|(d,n)| n - low*d).collect();
        let upper: Vec<_> = den.iter().zip(&num).map(|(d,n)| high*d - n).collect();
        let [lo, hi] = bounds[free].clone();
        let restrict = |mut row: Vec<Q>| {
            if hi < Q::one() { row = split(&row, &hi)[0].clone(); }
            if lo > Q::zero() { row = split(&row, &(&lo / &hi))[1].clone(); }
            row
        };
        let mut pending = vec![(lo.clone(), hi.clone(), restrict(lower), restrict(upper))];
        let mut intervals: Vec<[Q; 2]> = Vec::new();
        let mut cells = 0;
        while let Some((lo, hi, a, b)) = pending.pop() {
            cells += 1;
            check(
                cells <= max_cells,
                "Ruled section clipping exceeds cell allowance",
            )?;
            let mut keep = |lo: Q, hi: Q| {
                if let Some(last) = intervals.last_mut()
                    && last[1] == lo
                {
                    last[1] = hi;
                } else {
                    intervals.push([lo, hi]);
                }
            };
            if a.iter().chain(&b).all(|x| x >= &Q::zero()) {
                keep(lo, hi);
                continue;
            }
            if [&a, &b]
                .into_iter()
                .any(|r| r.iter().all(|x| x <= &Q::zero()) && r.iter().any(|x| x < &Q::zero()))
            {
                for (i, t) in [(0, lo), (a.len() - 1, hi)] {
                    if a[i] >= Q::zero() && b[i] >= Q::zero() {
                        keep(t.clone(), t);
                    }
                }
                continue;
            }
            let mid = (&lo + &hi) / Q::from_integer(2.into());
            let half = Q::new(1.into(), 2.into());
            let [al, ar] = split(&a, &half);
            let [bl, br] = split(&b, &half);
            pending.push((mid.clone(), hi, ar, br));
            pending.push((lo, mid, al, bl));
        }
        return Ok(Some(RuledHeightSection {
            free_axis: free,
            numerator: num,
            denominator: den,
            intervals,
        }));
    }
    Ok(None)
}

/// Exact world-space images of the section intervals when both planar
/// coordinates are affine in the free parameter. Point contacts are retained.
pub fn ruled_height_world_segments(
    surface: &Surface,
    coordinate: usize,
    height: f64,
    max_cells: usize,
) -> Result<Option<Vec<[[Q; 3]; 2]>>> {
    ruled_height_world_segments_in_domain(surface, coordinate, height, max_cells, None)
}

/// Clip the section to a native parameter rectangle before mapping it to space.
pub fn ruled_height_world_segments_in_domain(
    surface: &Surface, coordinate: usize, height: f64, max_cells: usize,
    domain: Option<[[f64; 2]; 2]>,
) -> Result<Option<Vec<[[Q; 3]; 2]>>> {
    let Some(section) = ruled_section_in_domain(surface, coordinate, height, max_cells, domain)? else {
        return Ok(None);
    };
    // The affine Euclidean world lift below uses an unweighted basis.
    if surface.weights.iter().flatten().any(|&w| w != surface.weights[0][0]) {
        return Ok(None);
    }
    let degrees = [surface.degree_u, surface.degree_v];
    let free = section.free_axis;
    let degree = degrees[free];
    let point = |i, j, axis: usize| {
        let [u, v]: [usize; 2] = if free == 0 { [i, j] } else { [j, i] };
        Q::from_float(surface.control_points[u][v][axis]).unwrap()
    };
    let origin: [Q; 3] = std::array::from_fn(|k| point(0, 0, k));
    let direction: [Q; 3] = std::array::from_fn(|k| point(degree, 0, k) - &origin[k]);
    for k in (0..3).filter(|&k| k != coordinate) {
        for i in 0..=degree {
            let expected = &origin[k] + &direction[k] * Q::new(i.into(), degree.into());
            if (0..=degrees[1 - free]).any(|j| point(i, j, k) != expected) {
                return Ok(None);
            }
        }
    }
    let height = Q::from_float(height).unwrap();
    Ok(Some(
        section
            .intervals
            .into_iter()
            .map(|ends| {
                ends.map(|t| {
                    std::array::from_fn(|k| {
                        if k == coordinate {
                            height.clone()
                        } else {
                            &origin[k] + &direction[k] * &t
                        }
                    })
                })
            })
            .collect(),
    ))
}

/// Native UV section arcs, in exact homogeneous Bernstein form. Isolated
/// contacts have one control; positive-length intervals retain their full
/// rational parameterization even when Euclidean poles are nonbinary.
pub fn ruled_height_native_arcs(
    surface: &Surface,
    coordinate: usize,
    height: f64,
    max_cells: usize,
) -> Result<Option<Vec<Vec<[Q; 3]>>>> {
    check(coordinate < 3, "Invalid ruled section coordinate")?;
    let mut normal = [0.; 3];
    normal[coordinate] = 1.;
    ruled_plane_native_arcs(surface, normal, height, max_cells)
}

/// Exact native UV traces of normal · S(u,v) = offset on a rational Bézier
/// patch whose homogeneous plane equation is affine along one parameter.
pub fn ruled_plane_native_arcs(
    surface: &Surface, normal: [f64; 3], offset: f64, max_cells: usize,
) -> Result<Option<Vec<Vec<[Q; 3]>>>> {
    let Some(section) = plane_section_in_domain(surface, normal, offset, max_cells, None)? else {
        return Ok(None);
    };
    Ok(Some(section_native_arcs(surface, section)))
}

fn section_native_arcs(surface: &Surface, section: RuledHeightSection) -> Vec<Vec<[Q; 3]>> {
    let free = section.free_axis;
    let domain = [&surface.knots_u, &surface.knots_v].map(|knots| {
        let lo = Q::from_float(knots[0]).unwrap();
        let hi = Q::from_float(*knots.last().unwrap()).unwrap();
        [lo.clone(), hi - lo]
    });
    let mut arcs = Vec::new();
    for [lo, hi] in section.intervals {
        let restrict = |row: &[Q]| {
            let left = split(row, &hi)[0].clone();
            if lo == hi {
                return vec![left.last().unwrap().clone()];
            }
            split(&left, &(&lo / &hi))[1].clone()
        };
        let n = restrict(&section.numerator);
        let d = restrict(&section.denominator);
        if d.iter().all(|w| w == &d[0]) {
            // A constant denominator keeps t*D affine. Store it directly in
            // the numerator's degree to avoid inflating all downstream lifts.
            let mut poles = Vec::with_capacity(d.len());
            for (i, numerator) in n.iter().enumerate() {
                let t = if n.len() == 1 {
                    lo.clone()
                } else {
                    &lo + (&hi - &lo) * Q::new(i.into(), (n.len() - 1).into())
                };
                let mut pole = [Q::zero(), Q::zero(), d[0].clone()];
                pole[free] = (&domain[free][0] + &domain[free][1] * t) * &d[0];
                pole[1 - free] = &domain[1 - free][0] * &d[0] + &domain[1 - free][1] * numerator;
                poles.push(pole);
            }
            arcs.push(poles);
            continue;
        }
        // Elevate N and D by one degree while multiplying D by the
        // affine free coordinate. All three channels then share a basis.
        let degree = d.len();
        let mut poles = Vec::new();
        for i in 0..=degree {
            let alpha = Q::new(i.into(), degree.into());
            let beta = Q::one() - &alpha;
            let a = i.min(degree - 1);
            let b = i.saturating_sub(1);
            let weight = &beta * &d[a] + &alpha * &d[b];
            let tw = &lo * &beta * &d[a] + &hi * &alpha * &d[b];
            let dependent = &beta * &n[a] + &alpha * &n[b];
            let mut pole = [Q::zero(), Q::zero(), weight.clone()];
            pole[free] = &domain[free][0] * &weight + &domain[free][1] * tw;
            pole[1 - free] = &domain[1 - free][0] * &weight + &domain[1 - free][1] * dependent;
            poles.push(pole);
        }
        if lo == hi {
            poles.truncate(1);
        }
        arcs.push(poles);
    }
    arcs
}

/// A native chart interval and its exact homogeneous UV arcs. Adjacent
/// intervals retain separate endpoint uses, including both periodic seam uses.
#[derive(Clone, Debug)]
pub struct RuledPlaneSpan {
    pub free_axis: usize,
    pub domain: [[f64; 2]; 2],
    pub arcs: Vec<Vec<[Q; 3]>>,
    /// Exact homogeneous world poles, when one full translational section is present.
    pub world: Option<Vec<[Q; 4]>>,
}

/// Extract original Bézier elements without rounding their poles. An interior
/// knot of lower multiplicity needs basis conversion and is currently refused.
pub fn ruled_plane_span_arcs(
    surface: &Surface, normal: [f64; 3], offset: f64, max_cells: usize,
) -> Result<Option<Vec<RuledPlaneSpan>>> {
    surface.validate()?;
    let elements = |knots: &[f64], degree: usize| -> Option<Vec<usize>> {
        let mut indices = Vec::new();
        for i in degree..knots.len() - degree - 1 {
            if knots[i] == knots[i+1] { continue; }
            if knots[i+1-degree] != knots[i] || knots[i+degree] != knots[i+1] {
                return None;
            }
            indices.push(i);
        }
        Some(indices)
    };
    let (du, dv) = (surface.degree_u, surface.degree_v);
    check(du > 0 && dv > 0 && max_cells > 0, "Invalid ruled span request")?;
    let (Some(us), Some(vs)) = (elements(&surface.knots_u, du), elements(&surface.knots_v, dv))
        else { return Ok(None); };
    let count = us.len().checked_mul(vs.len()).filter(|&n| n > 0 && n <= max_cells)
        .ok_or_else(|| crate::Error::new(crate::RESOURCE_LIMIT, "Ruled section span allowance exhausted"))?;
    let mut spans = Vec::with_capacity(count);
    for u in us {
        for &v in &vs {
            let ku = &surface.knots_u;
            let kv = &surface.knots_v;
            let domain = [[ku[u], ku[u+1]], [kv[v], kv[v+1]]];
            let clamped = |[a,b]: [f64;2], d: usize| [vec![a;d+1], vec![b;d+1]].concat();
            let patch = Surface {
                degree_u: du, degree_v: dv,
                knots_u: clamped(domain[0], du), knots_v: clamped(domain[1], dv),
                control_points: surface.control_points[u-du..=u].iter().map(|row| row[v-dv..=v].to_vec()).collect(),
                weights: surface.weights[u-du..=u].iter().map(|row| row[v-dv..=v].to_vec()).collect(),
                periodic_u: false, periodic_v: false,
            };
            let Some(section) = plane_section_in_domain(&patch, normal, offset, max_cells/count, None)?
                else { return Ok(None); };
            let world = extrusion_section_world(&patch, &section, normal, offset);
            spans.push(RuledPlaneSpan { free_axis: section.free_axis, domain, arcs: section_native_arcs(&patch, section), world });
        }
    }
    Ok(Some(spans))
}

// Project the original rational profile parallel to its extrusion onto the plane.
// The projection is affine, so it commutes with rational Bernstein evaluation.
fn extrusion_section_world(
    patch: &Surface, section: &RuledHeightSection, normal: [f64; 3], offset: f64,
) -> Option<Vec<[Q; 4]>> {
    if section.intervals.as_slice() != [[Q::zero(), Q::one()]] { return None; }
    let free = section.free_axis;
    let degrees = [patch.degree_u, patch.degree_v];
    if degrees[1 - free] != 1 { return None; }
    let indices = |i: usize, j: usize| if free == 0 { [i,j] } else { [j,i] };
    let point = |i,j| {
        let [u,v] = indices(i,j);
        std::array::from_fn::<_,3,_>(|k| Q::from_float(patch.control_points[u][v][k]).unwrap())
    };
    let normal = normal.map(|x| Q::from_float(x).unwrap());
    let dot = |p: &[Q;3]| (0..3).map(|k| &normal[k]*&p[k]).sum::<Q>();
    let delta = |i| {
        let (a,b) = (point(i,0),point(i,1));
        std::array::from_fn(|k| &b[k]-&a[k])
    };
    let direction = delta(0);
    let denominator = dot(&direction);
    if denominator.is_zero() { return None; }
    let offset = Q::from_float(offset)?;
    let mut poles = Vec::new();
    for i in 0..=degrees[free] {
        let [u,v] = indices(i,0);
        let [s,t] = indices(i,1);
        if delta(i) != direction || patch.weights[u][v] != patch.weights[s][t] { return None; }
        let w = Q::from_float(patch.weights[u][v])?;
        let a = point(i,0);
        let shift = (&offset-dot(&a))/&denominator;
        poles.push(std::array::from_fn(|k| if k==3 { w.clone() } else { (&a[k]+&shift*&direction[k])*&w }));
    }
    Some(poles)
}

