//! The new faces against the rest of the body.
use super::*;
use crate::boolean::trimmed_boolean::patches::{crossings, is_touching, piercings};
use crate::model::face_domain::FaceDomain;

/// New edges must not meet others of the same faces away from their common ends, and no
/// opening may be left outside.
pub(super) fn apart(
    model: &Model,
    renewed: &BTreeSet<usize>,
    touched: &BTreeSet<usize>,
    guard: &mut BudgetGuard,
) -> Result<()> {
    let near = 10. * model.tolerance_mm;
    for &f in touched {
        let edges: BTreeSet<usize> = super::super::super::nodes::boundary(model, f)
            .map(|c| c.edge)
            .collect();
        for &e in edges.iter().filter(|e| renewed.contains(e)) {
            simple(&model.edges[e], near, guard)?;
            for &o in edges.iter().filter(|o| **o != e) {
                let (a, b) = (&model.edges[e], &model.edges[o]);
                if a.degenerate || b.degenerate || (renewed.contains(&o) && o < e) {
                    continue;
                }
                let (from, to) = super::super::super::nodes::reach(&a.curve);
                let (low, high) = super::super::super::nodes::reach(&b.curve);
                if (0..3).any(|k| from[k] > high[k] + near || low[k] > to[k] + near) {
                    continue;
                }
                let common: Vec<V3> = (a.vertices.iter())
                    .filter(|v| b.vertices.contains(v))
                    .map(|v| model.vertices[*v].point)
                    .collect();
                for [t, _] in
                    super::super::super::contacts::contacts(&a.curve, &b.curve, near, guard)?
                {
                    let p = piece_of(&a.curve, t)?;
                    if common.iter().all(|c| dist(*c, p) > 100. * near) {
                        return Err(too_far());
                    }
                }
            }
        }
        let record = &model.faces[f];
        if record.holes.is_empty() {
            continue;
        }
        let outer = crate::model::face_domain::FaceDomain::nonperiodic_outer(model, f, 1e-7)?;
        for hole in &record.holes {
            for c in &model.loops[*hole].coedges {
                let uv = &c.pcurve.control_points[0];
                let at = outer.classify([[uv[0]; 2], [uv[1]; 2]], TRIM_CELLS)?;
                if at.location == Location::Outside {
                    return Err(too_far());
                }
            }
        }
        swallowed(model, f, renewed)?;
    }
    Ok(())
}

/// A new edge must not cross itself, as it does around a neck that is too narrow.
fn simple(edge: &crate::Edge, near: f64, guard: &mut BudgetGuard) -> Result<()> {
    const PARTS: usize = 8;
    if edge.degenerate || edge.curve.degree < 2 {
        return Ok(());
    }
    let [a, b] = edge.curve.domain();
    let at = |i: usize| {
        let whole = i == PARTS;
        if whole {
            b
        } else {
            a + (b - a) * i as f64 / PARTS as f64
        }
    };
    let parts: Vec<Curve> = (0..PARTS)
        .map(|i| edge.curve.trim(at(i), at(i + 1)))
        .collect::<Result<_>>()?;
    let boxes: Vec<(V3, V3)> = parts
        .iter()
        .map(super::super::super::nodes::reach)
        .collect();
    for i in 0..PARTS {
        for j in i + 1..PARTS {
            let ((from, to), (low, high)) = (boxes[i], boxes[j]);
            if (0..3).any(|k| from[k] > high[k] + near || low[k] > to[k] + near) {
                continue;
            }
            let mut common = Vec::new();
            if j == i + 1 {
                common.push(piece_of(&edge.curve, at(j))?);
            }
            if i == 0 && j + 1 == PARTS && edge.vertices[0] == edge.vertices[1] {
                common.push(piece_of(&edge.curve, a)?);
            }
            for [t, _] in
                super::super::super::contacts::contacts(&parts[i], &parts[j], near, guard)?
            {
                let p = piece_of(&parts[i], t)?;
                if common.iter().all(|c| dist(*c, p) > 100. * near) {
                    return Err(too_far());
                }
            }
        }
    }
    Ok(())
}

/// A new edge must not lead around another opening of its face: the walls of that one
/// would stay in the middle of the part that goes away.
fn swallowed(model: &Model, face: usize, renewed: &BTreeSet<usize>) -> Result<()> {
    let holes = &model.faces[face].holes;
    if holes.len() < 2 {
        return Ok(());
    }
    for around in holes {
        if !(model.loops[*around].coedges.iter()).any(|c| renewed.contains(&c.edge)) {
            continue;
        }
        let region = FaceDomain::nonperiodic_wire(model, face, *around, 1e-7)?;
        for hole in holes.iter().filter(|h| *h != around) {
            let uv = &model.loops[*hole].coedges[0].pcurve.control_points[0];
            let at = region.classify([[uv[0]; 2], [uv[1]; 2]], TRIM_CELLS)?;
            if at.location != Location::Outside {
                return Err(in_the_way());
            }
        }
    }
    Ok(())
}

fn in_the_way() -> Error {
    refused(
        "Another part of the body is in the way of the new face; choose a smaller size, or finish the edge before that part is made",
    )
}

/// The new faces, which come after `first`, must not run through other faces of the body.
pub(super) fn clear(
    model: &Model,
    (first, inner, smooth): (usize, bool, bool),
    guard: &mut BudgetGuard,
) -> Result<()> {
    let near = 10. * model.tolerance_mm;
    let mut sites: BTreeMap<usize, Site> = BTreeMap::new();
    let edges_of = |f: usize| -> BTreeSet<usize> {
        super::super::super::nodes::boundary(model, f)
            .map(|c| c.edge)
            .collect()
    };
    let hulls: Vec<[V3; 2]> = (model.faces.iter())
        .map(|f| {
            let net = f.surface.control_points.iter().flatten();
            let points: Vec<V3> = net.map(|p| [p[0], p[1], p[2]]).collect();
            hull(&points)
        })
        .collect();
    for n in first..model.faces.len() {
        let own = edges_of(n);
        for g in 0..n {
            guard.tick()?;
            let [a, b] = [&hulls[n], &hulls[g]];
            if (0..3).any(|k| a[0][k] > b[1][k] || b[0][k] > a[1][k]) {
                continue;
            }
            for f in [n, g] {
                if let std::collections::btree_map::Entry::Vacant(slot) = sites.entry(f) {
                    slot.insert(Site::new(model, f)?);
                }
            }
            let other = edges_of(g);
            let mut shared = (own.intersection(&other)).filter(|e| !model.edges[**e].degenerate);
            let sites = [&sites[&n], &sites[&g]];
            if let Some(&edge) = shared.next() {
                // The dihedral of the common edge tells on which side the new face starts.
                let [a, b] = beside(model, edge, 0.5)?;
                let rise = dot(a.into, b.outward);
                if rise.abs() > 1e-3 {
                    one_side(sites, rise > 0., near, guard)?;
                } else if g < first {
                    one_side(sites, inner, near, guard)?;
                    if smooth {
                        within(sites, inner, near, guard)?;
                    }
                }
            } else {
                pair(model, sites, [&own, &other], near, guard)?;
            }
        }
    }
    Ok(())
}

/// Whether a face runs through no other face of the body.
pub(crate) fn stands_free(model: &Model, face: usize, guard: &mut BudgetGuard) -> Result<bool> {
    let near = 10. * model.tolerance_mm;
    let edges_of = |f: usize| -> BTreeSet<usize> {
        super::super::super::nodes::boundary(model, f)
            .map(|c| c.edge)
            .collect()
    };
    let hull_of = |f: usize| {
        let net = model.faces[f].surface.control_points.iter().flatten();
        hull(&net.map(|p| [p[0], p[1], p[2]]).collect::<Vec<V3>>())
    };
    let (own, a, site) = (edges_of(face), hull_of(face), Site::new(model, face)?);
    for f in (0..model.faces.len()).filter(|f| *f != face) {
        guard.tick()?;
        let b = hull_of(f);
        if (0..3).any(|k| a[0][k] > b[1][k] || b[0][k] > a[1][k]) {
            continue;
        }
        let (other, sites) = (edges_of(f), [&site, &Site::new(model, f)?]);
        let free = if own.is_disjoint(&other) {
            match pair(model, sites, [&own, &other], near, guard) {
                Err(e) if e.message == in_the_way().message => false,
                done => done.map(|()| true)?,
            }
        } else {
            true
        };
        // Beside a common edge or corner it stays above the other face or below it.
        let crosses = |guard: &mut BudgetGuard| {
            one_side(sites, true, near, guard).is_err()
                && one_side(sites, false, near, guard).is_err()
        };
        if !free || crosses(guard) {
            return Ok(false);
        }
        if !own.is_disjoint(&other)
            && (passes(sites, near, guard)? || passes([sites[1], sites[0]], near, guard)?)
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether one face goes through another beside which it lies, seen by neighbouring places
/// of the first over and under the second. Every piece of it has places of its own.
fn passes([one, other]: [&Site; 2], near: f64, guard: &mut BudgetGuard) -> Result<bool> {
    const PLACES: usize = 9;
    for (patch, [low, high]) in one.patches.iter().zip(&one.bounds) {
        if !other.meets(*low, *high, near) {
            continue;
        }
        let mut feet = Vec::with_capacity(PLACES * PLACES);
        for uv in patch.grid([PLACES; 2]) {
            guard.tick()?;
            let p = one.carrier.point(uv)?;
            let foot = (other.carrier.far_foot(p, [0.; 3], other.near(p)?).ok())
                .map(|[foot, _]| -> Result<_> {
                    let up = other.outward(foot)?;
                    Ok((uv, foot, dot(sub(p, other.carrier.point(foot)?), up)))
                })
                .transpose()?;
            feet.push(foot.filter(|f| f.2.abs() > 5. * near));
        }
        for i in 0..feet.len() {
            let beside = [(i % PLACES + 1 < PLACES).then_some(i + 1), Some(i + PLACES)];
            for j in beside.into_iter().flatten().filter(|j| *j < feet.len()) {
                let (Some(a), Some(b)) = (feet[i], feet[j]) else {
                    continue;
                };
                if (a.2 > 0.) != (b.2 > 0.)
                    && one.holds(a.0)? == Some(true)
                    && one.holds(b.0)? == Some(true)
                    && other.holds(a.1)? == Some(true)
                    && other.holds(b.1)? == Some(true)
                {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

fn hull(points: &[V3]) -> [V3; 2] {
    let of = |start: f64, pick: fn(f64, f64) -> f64| {
        std::array::from_fn(|k| points.iter().fold(start, |m, p| pick(m, p[k])))
    };
    [of(f64::INFINITY, f64::min), of(f64::NEG_INFINITY, f64::max)]
}

/// A new face stays on one side of a face with which it has an edge in common: above it, on
/// the outside of the body, or below. Looked at in places a sixth of its width apart.
fn one_side([new, old]: [&Site; 2], above: bool, near: f64, guard: &mut BudgetGuard) -> Result<()> {
    const ACROSS: u32 = 6;
    const ALONG: u32 = 8;
    let surface = &new.carrier;
    let mut stops: Vec<f64> = new.patches.iter().flat_map(|p| p.range[0]).collect();
    stops.sort_by(f64::total_cmp);
    stops.dedup();
    let [low, high] = new.native[1];
    for w in stops.windows(2) {
        for i in 0..ALONG {
            let u = w[0] + (w[1] - w[0]) * (f64::from(i) + 0.5) / f64::from(ALONG);
            for j in 0..ACROSS {
                guard.tick()?;
                let v = low + (high - low) * (f64::from(j) + 0.5) / f64::from(ACROSS);
                if new.holds([u, v])? != Some(true) {
                    continue;
                }
                let p = surface.point([u, v])?;
                if (0..3).any(|k| p[k] < old.low[k] - near || p[k] > old.high[k] + near) {
                    continue;
                }
                let Ok([foot, _]) = old.carrier.far_foot(p, [0.; 3], old.near(p)?) else {
                    continue;
                };
                if old.holds(foot)? != Some(true) {
                    continue;
                }
                let height = dot(sub(p, old.carrier.point(foot)?), old.outward(foot)?);
                if if above { height < -near } else { height > near } {
                    return Err(in_the_way());
                }
            }
        }
    }
    Ok(())
}

/// A smooth face lies between its neighbours: it does not swell out over one of them, also
/// not where that one has ended.
fn within([new, old]: [&Site; 2], above: bool, near: f64, guard: &mut BudgetGuard) -> Result<()> {
    const ACROSS: u32 = 12;
    const ALONG: u32 = 16;
    let [[a, b], [low, high]] = new.native;
    for i in 0..=ALONG {
        let u = a + (b - a) * f64::from(i) / f64::from(ALONG);
        for j in 1..ACROSS {
            guard.tick()?;
            let v = low + (high - low) * f64::from(j) / f64::from(ACROSS);
            let p = new.carrier.point([u, v])?;
            let Ok([foot, _]) = old.carrier.far_foot(p, [0.; 3], old.near(p)?) else {
                continue;
            };
            let height = dot(sub(p, old.carrier.point(foot)?), old.outward(foot)?);
            if if above { height < -near } else { height > near } {
                return Err(refused(
                    "The size is too large for the faces beside the edge; choose a smaller one",
                ));
            }
        }
    }
    Ok(())
}

/// Two faces may meet only in the vertices that both have.
fn pair(
    model: &Model,
    sites: [&Site; 2],
    edges: [&BTreeSet<usize>; 2],
    near: f64,
    guard: &mut BudgetGuard,
) -> Result<()> {
    if !sites[0].meets(sites[1].low, sites[1].high, 0.) {
        return Ok(());
    }
    let corners = edges.map(|all| -> BTreeSet<usize> {
        all.iter().flat_map(|e| model.edges[*e].vertices).collect()
    });
    let ends: Vec<V3> = (corners[0].intersection(&corners[1]))
        .map(|v| model.vertices[*v].point)
        .collect();
    // A section that both faces hold ends where an edge of one goes through the other, or
    // it is closed and lies within both.
    for (site, own) in [(sites[1], edges[0]), (sites[0], edges[1])] {
        for edge in own
            .iter()
            .map(|e| &model.edges[*e])
            .filter(|e| !e.degenerate)
        {
            let (from, to) = super::super::super::nodes::reach(&edge.curve);
            if !site.meets(from, to, 0.) {
                continue;
            }
            // An edge along the carrier of the other face tells nothing.
            let through = match piercings(
                (&edge.curve, edge.curve.domain()),
                site,
                (&ends, near),
                guard,
            ) {
                Err(e) if e.code == "BREP_UNSUPPORTED_OPERATION" => continue,
                found => found?,
            };
            for (_, uv) in through {
                if site.holds(uv)? != Some(true) {
                    continue;
                }
                let p = site.carrier.point(uv)?;
                if ends.iter().all(|v| dist(*v, p) > 100. * near) {
                    return Err(in_the_way());
                }
            }
        }
    }
    let cells = match crossings(sites, (&[], &ends), &|_, _| Ok(None), 100. * near, guard) {
        // It may touch the next face of a smooth wall there.
        Err(e) if is_touching(&e) && !ends.is_empty() => return Ok(()),
        Err(e) if is_touching(&e) => return Err(in_the_way()),
        cells => cells?,
    };
    for cell in cells {
        let held = [sites[0].holds(cell.uv[0])?, sites[1].holds(cell.uv[1])?];
        if held.contains(&Some(false)) {
            continue;
        }
        let p = sites[0].carrier.point(cell.uv[0])?;
        if ends.iter().all(|v| dist(*v, p) > 10. * near) {
            return Err(in_the_way());
        }
    }
    Ok(())
}

/// The faces whose outlines run into each other, lie within one another or leave the face,
/// if there are any; `renewed` are the edges that have changed.
pub(crate) fn tangled(
    model: &Model,
    renewed: &BTreeSet<usize>,
    guard: &mut BudgetGuard,
) -> Option<usize> {
    let verdicts = [too_far().message, in_the_way().message];
    (0..model.faces.len()).find(|&f| {
        let own: BTreeSet<usize> =
            (super::super::super::nodes::boundary(model, f).map(|c| c.edge)).collect();
        !own.is_disjoint(renewed)
            && (apart(model, renewed, &BTreeSet::from([f]), guard))
                .and_then(|()| swallowed(model, f, &own))
                .is_err_and(|e| verdicts.contains(&e.message))
    })
}

/// Whether two faces are farther from each other than `near`, or none if that is not found
/// out soon.
fn distant(model: &Model, faces: [usize; 2], near: f64) -> Result<Option<bool>> {
    const WORK: usize = 4096;
    let [a, b] = faces.map(|f| FaceDomain::new(model, f, 1e-7));
    let (a, b) = (a?, b?);
    let found = nurbs_core::trimmed_surface_distance::distance_below(
        &model.faces[faces[0]].surface,
        &a.region,
        &model.faces[faces[1]].surface,
        &b.region,
        4. * near,
        &[],
        near,
        WORK,
        16 * WORK,
    )?;
    Ok(if found.lower_bound_mm > near {
        Some(true)
    } else if found.upper_bound_mm.is_some_and(|far| far <= near) {
        Some(false)
    } else {
        match found.parameters {
            Some([uv, _]) if come_near(model, faces, uv, near)? => Some(false),
            _ => None,
        }
    })
}

/// Whether two faces come within `near` of each other beside a place of the first one,
/// found by steps towards the other face. Cells close in on a tangent line too slowly.
fn come_near(model: &Model, faces: [usize; 2], start: Uv, near: f64) -> Result<bool> {
    let [own, other] = [Site::new(model, faces[0])?, Site::new(model, faces[1])?];
    let gap = |uv: Uv| other.closest(own.carrier.point(uv)?);
    let mut uv = start;
    let (mut foot, mut far) = gap(uv)?;
    let mut step = own.native.map(|[a, b]| (b - a) / 64.);
    for _ in 0..64 {
        if far <= near {
            let outside = Some(false);
            return Ok(own.holds(uv)? != outside && other.holds(foot)? != outside);
        }
        let mut better = false;
        for (k, sign) in [(0, 1.), (0, -1.), (1, 1.), (1, -1.)] {
            let mut next = uv;
            next[k] = (uv[k] + sign * step[k]).clamp(own.native[k][0], own.native[k][1]);
            let (at, d) = gap(next)?;
            if d < far {
                (uv, foot, far, better) = (next, at, d, true);
            }
        }
        if !better {
            step = step.map(|x| 0.5 * x);
        }
    }
    Ok(false)
}

/// Whether two faces without a common edge touch. Only a proved answer counts.
fn meet(model: &Model, [f, g]: [usize; 2], guard: &mut BudgetGuard) -> Result<bool> {
    let near = 10. * model.tolerance_mm;
    let sites = [&Site::new(model, f)?, &Site::new(model, g)?];
    let none = BTreeSet::new();
    match pair(model, sites, [&none, &none], near, guard) {
        // Neighbours that are too close to be told apart by their cells.
        Err(e) if e.message == in_the_way().message => {
            let limits = crate::shell_distance::DistanceLimits {
                tolerance_mm: near,
                tolerance_uv: 1e-7,
                max_cells: 20_000,
                max_domain_cells: 200_000,
            };
            let found =
                crate::shell_distance::distance_between_face_sets(model, &[f], model, &[g], limits);
            Ok(!found.is_ok_and(|d| d.lower_bound_mm > near))
        }
        // Cells do not see a round face that stands on another in one point.
        done => {
            let done = done.map(|()| false);
            let bent = |f: usize| {
                let s = &model.faces[f].surface;
                s.degree_u.max(s.degree_v) > 1
            };
            if (bent(f) || bent(g)) && matches!(distant(model, [f, g], near), Ok(Some(false))) {
                return Ok(true);
            }
            done
        }
    }
}

fn hull_of(model: &Model, face: usize) -> [V3; 2] {
    let net = model.faces[face].surface.control_points.iter().flatten();
    hull(&net.map(|p| [p[0], p[1], p[2]]).collect::<Vec<V3>>())
}

fn hulls_apart([a, b]: [&[V3; 2]; 2], near: f64) -> bool {
    (0..3).any(|k| a[0][k] > b[1][k] + near || b[0][k] > a[1][k] + near)
}

/// The first of the pairs of faces, none of which has a common corner, that touches.
pub(crate) fn first_contact(
    model: &Model,
    pairs: impl Iterator<Item = [usize; 2]>,
    guard: &mut BudgetGuard,
) -> Result<Option<[usize; 2]>> {
    let near = 10. * model.tolerance_mm;
    let hulls: Vec<[V3; 2]> = (0..model.faces.len()).map(|f| hull_of(model, f)).collect();
    for [f, g] in pairs {
        if !hulls_apart([&hulls[f], &hulls[g]], near) && meet(model, [f, g], guard)? {
            return Ok(Some([f, g]));
        }
    }
    Ok(None)
}

/// A pair of faces without a common corner that touch each other, one of them among
/// `faces`, where they did not in the `source`, which has the same entities.
pub(crate) fn newly_touching(
    [source, model]: [&Model; 2],
    faces: &[usize],
    guard: &mut BudgetGuard,
) -> Result<Option<[usize; 2]>> {
    let ends_of = |f: usize| -> BTreeSet<usize> {
        super::super::super::nodes::boundary(model, f)
            .flat_map(|c| model.edges[c.edge].vertices)
            .collect()
    };
    let near = 10. * model.tolerance_mm;
    for &f in faces {
        let (ends, own) = (ends_of(f), hull_of(model, f));
        for g in (0..model.faces.len()).filter(|g| *g != f) {
            if !hulls_apart([&own, &hull_of(model, g)], near)
                && ends.is_disjoint(&ends_of(g))
                && meet(model, [f, g], guard)?
                && !meet(source, [f, g], guard)?
            {
                return Ok(Some([f, g]));
            }
        }
    }
    Ok(None)
}
