//! Outgoing tangent order in a common original support chart.
use super::*;
use crate::distance_bounds::Interval as I;
use std::cmp::Ordering;

fn minor(matrix: &[[I; 4]; 3], omitted: usize) -> Result<I> {
    let mut axes = [0; 3];
    for (slot, axis) in (0..4).filter(|&axis| axis != omitted).enumerate() {
        axes[slot] = axis;
    }
    let [a, b, c] = axes;
    let m = |u: usize, v: usize| matrix[1][u].mul(matrix[2][v])?.sub(matrix[1][v].mul(matrix[2][u])?);
    let value = matrix[0][a].mul(m(b, c)?)?
        .sub(matrix[0][b].mul(m(a, c)?)?)?
        .add(matrix[0][c].mul(m(a, b)?)?)?;
    Ok(if omitted % 2 == 0 { value } else { I { lo: -value.hi, hi: -value.lo } })
}

fn outgoing(
    edge: &OriginalSsRootEdge,
    at_start: bool,
    support: usize,
    limits: OriginalSsCurveLimits,
) -> Result<Option<[I; 2]>> {
    let port = if at_start { edge.start() } else { edge.end() };
    let curve = edge.curve();
    let source = curve.source();
    if [source.first(), source.second()].iter().any(|s| s.periodic_u || s.periodic_v)
        || matches!(&curve.carrier, Carrier::Pole(_) | Carrier::Blowup(_))
    {
        return Ok(None);
    }
    let bounds = port.parameter_bounds();
    let clock = [frames::outward(bounds[0].clone())?[0], frames::outward(bounds[1].clone())?[1]];
    let domain = curve.parameter_domain();
    let bounds = curve.enclose([clock[0].max(domain[0]), clock[1].min(domain[1])], limits)?;
    let mut uv = bounds.uv;
    for interval in &mut uv {
        interval[0] = interval[0].next_down();
        interval[1] = interval[1].next_up();
    }
    let jacobian = crate::ss_intersection::fiber::original_pair_jacobian(
        source, uv, limits.native_rectangles,
    )?;
    let free = minor(&jacobian, curve.free_axis().index())?;
    let negative = if free.lo > 0. {
        false
    } else if free.hi < 0. {
        true
    } else {
        return Ok(None);
    };
    let flip = negative ^ (edge.forward() != at_start);
    let u = minor(&jacobian, 2 * support)?;
    let v = minor(&jacobian, 2 * support + 1)?;
    Ok(Some(if flip { [u, v].map(|x| I { lo: -x.hi, hi: -x.lo }) } else { [u, v] }))
}

/// Compare two rays pointing away from an exact shared UV vertex. A positive
/// cross product returns Greater. Collinear or unresolved rays return None.
pub fn compare_original_ss_outgoing_turn(
    a: (&OriginalSsRootEdge, bool, usize),
    b: (&OriginalSsRootEdge, bool, usize),
    limits: OriginalSsCurveLimits,
) -> Result<Option<Ordering>> {
    let (a, a_start, a_support) = a;
    let (b, b_start, b_support) = b;
    check(a_support < 2 && b_support < 2, "Invalid outgoing SS support")?;
    let a_port = if a_start { a.start() } else { a.end() };
    let b_port = if b_start { b.start() } else { b.end() };
    if !a_port.same_third_surface_uv(b_port, a_support, b_support)? {
        return Ok(None);
    }
    let (Some(a), Some(b)) = (
        outgoing(a, a_start, a_support, limits)?,
        outgoing(b, b_start, b_support, limits)?,
    ) else {
        return Ok(None);
    };
    let cross = a[0].mul(b[1])?.sub(a[1].mul(b[0])?)?;
    Ok(if cross.lo > 0. { Some(Ordering::Greater) }
       else if cross.hi < 0. { Some(Ordering::Less) }
       else { None })
}

/// Walk the left-hand boundaries of an already split SS graph on one support.
/// Each entry is (input edge index, follows input traversal). Both uses of each
/// edge are returned. Disconnected boundary components are separate walks.
pub fn walk_original_ss_sectors(
    edges: &[(&OriginalSsRootEdge, usize)],
    limits: OriginalSsCurveLimits,
) -> Result<Vec<Vec<(usize, bool)>>> {
    check((1..=256).contains(&edges.len()), "Invalid SS sector graph size")?;
    let mut vertices: Vec<Vec<usize>> = Vec::new();
    let endpoint = |id: usize| {
        let (edge, support) = edges[id / 2];
        (if id % 2 == 0 { edge.start() } else { edge.end() }, support)
    };
    let mut vertex_of = Vec::with_capacity(2 * edges.len());
    for id in 0..2 * edges.len() {
        let (port, support) = endpoint(id);
        check(support < 2, "Invalid SS sector support")?;
        let vertex = vertices.iter().position(|darts| {
            endpoint(darts[0]).0.point().same_selector(port.point())
        });
        let vertex = vertex.unwrap_or_else(|| {
            vertices.push(Vec::new());
            vertices.len() - 1
        });
        vertices[vertex].push(id);
        vertex_of.push(vertex);
    }
    let support_surface = |id: usize| {
        let (edge, support) = edges[id / 2];
        let source = edge.curve().source();
        [source.first(), source.second()][support]
    };
    check(
        (0..2 * edges.len()).all(|id| support_surface(id) == support_surface(0)),
        "SS sector graph must lie on a single original support chart",
    )?;
    let mut next = vec![0; 2 * edges.len()];
    for vertex in &mut vertices {
        check(vertex.len() <= 16, "SS sector vertex exceeds the valence limit")?;
        let (first, first_support) = endpoint(vertex[0]);
        for &id in &vertex[1..] {
            let (other, support) = endpoint(id);
            let a = first.target().source();
            let b = other.target().source();
            let ordinary = |port: &QualifiedOriginalSsPort| {
                matches!(port.kind(), OriginalSsPortKind::SameRootSelector | OriginalSsPortKind::OriginalParameterRoot)
                    && port.phase() == [0; 4]
            };
            let same_pair = support == first_support && ordinary(first) && ordinary(other)
                && a.first() == b.first() && a.second() == b.second();
            check(
                same_pair || first.same_third_surface_uv(other, first_support, support)?,
                "SS sector vertex has unproved common UV incidence",
            )?;
        }
        if vertex.len() > 2 {
            let rays = vertex.iter().map(|&id| {
                let (edge, support) = edges[id / 2];
                outgoing(edge, id % 2 == 0, support, limits)?
                    .ok_or_else(|| crate::input("SS sector tangent remains unproved"))
            }).collect::<Result<Vec<_>>>()?;
            let order = order_rays(&rays)?;
            *vertex = order.into_iter().map(|i| vertex[i]).collect();
        }
        for (i, &out) in vertex.iter().enumerate() {
            next[out ^ 1] = vertex[(i + vertex.len() - 1) % vertex.len()];
        }
    }
    walk_successors(&next)
}

fn walk_successors(next: &[usize]) -> Result<Vec<Vec<(usize, bool)>>> {
    let mut visited = vec![false; next.len()];
    let mut walks = Vec::new();
    for first in 0..next.len() {
        if visited[first] {
            continue;
        }
        let mut walk = Vec::new();
        let mut id = first;
        loop {
            check(!visited[id], "SS sector successor is not a permutation")?;
            visited[id] = true;
            walk.push((id / 2, id % 2 == 0));
            id = next[id];
            if id == first {
                break;
            }
        }
        walks.push(walk);
    }
    Ok(walks)
}

fn order_rays(rays: &[[I; 2]]) -> Result<Vec<usize>> {
    // Pick a reference line with all rays strictly on one side or the other.
    // This separates opposite rays without relying on a rounded angle.
    let mut halves = None;
    for slope in -16..=16 {
        let mut sides = Vec::new();
        for &[u, v] in rays {
            let cross = v.sub(u.mul(I::point(f64::from(slope)))?)?;
            if cross.lo > 0. {
                sides.push(false);
            } else if cross.hi < 0. {
                sides.push(true);
            } else {
                break;
            }
        }
        if sides.len() == rays.len() {
            halves = Some(sides);
            break;
        }
    }
    let halves = halves.ok_or_else(|| crate::input("SS sector reference line remains unproved"))?;
    let mut order = Vec::new();
    for (i, &[u, v]) in rays.iter().enumerate() {
        let mut place = order.len();
        while place > 0 {
            let j: usize = order[place - 1];
            let before = if halves[i] != halves[j] {
                !halves[i]
            } else {
                let cross = u.mul(rays[j][1])?.sub(v.mul(rays[j][0])?)?;
                check(cross.lo > 0. || cross.hi < 0., "SS sector ray order remains unproved")?;
                cross.lo > 0.
            };
            if !before {
                break;
            }
            place -= 1;
        }
        order.insert(place, i);
    }
    Ok(order)
}

impl RationalSsArcGraph {
    /// Walk the left-hand sectors in one span projection. Bridges may be
    /// traversed on both sides in the exterior walk until face rims are added.
    pub fn sector_walks(&self, support: usize) -> Result<Vec<Vec<(usize, bool)>>> {
        check(support < 2, "Invalid rational SS sector support")?;
        let mut vertices = vec![Vec::new(); self.vertices.len()];
        let mut rays = Vec::new();
        for (edge, (ends, controls)) in self.edges.iter().enumerate() {
            check(controls.len() >= 2 && controls.iter().all(|p| p[4] > Q::zero()),
                "Invalid rational SS sector edge")?;
            for (side, &vertex) in ends.iter().enumerate() {
                let count = controls.len();
                let (p, neighbor) = if side == 0 { (&controls[0], &controls[1]) }
                    else { (&controls[count-1], &controls[count-2]) };
                check(vertex < vertices.len() && (0..4).all(|k| &self.vertices[vertex][k] * &p[4] == p[k]),
                    "Rational SS sector endpoint differs from vertex")?;
                let tangent = |k: usize| -> Result<I> {
                    let value = &neighbor[k] * &p[4] - &p[k] * &neighbor[4];
                    let [lo,hi] = frames::outward(value)?;
                    I::new(lo,hi)
                };
                rays.push([tangent(2*support)?, tangent(2*support+1)?]);
                vertices[vertex].push(2*edge+side);
            }
        }
        let mut next = vec![0; rays.len()];
        for vertex in vertices {
            if vertex.is_empty() { continue; }
            let order = if vertex.len() > 2 {
                let directions = vertex.iter().map(|&id| rays[id]).collect::<Vec<_>>();
                order_rays(&directions)?
            } else { (0..vertex.len()).collect() };
            for (i,&index) in order.iter().enumerate() {
                next[vertex[index]^1] = vertex[order[(i+order.len()-1)%order.len()]];
            }
        }
        walk_successors(&next)
    }
}
