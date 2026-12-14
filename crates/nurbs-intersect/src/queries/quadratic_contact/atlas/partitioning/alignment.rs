//! Register the projected charts *before* any section or wall is built.
//! Work in the normalized clock of the first input. The original trimmed
//! surfaces and all of their native domains stay in the output.
use super::*;
mod clocks;
mod overlay;
pub(super) use clocks::Clocks;

pub(super) struct Frame {
    pub cells: Vec<Vec<Piece>>,
    pub maps: Vec<UvEquivalence>,
    pub orientation: i8,
    pub coordinate: usize,
    pub degree: [usize; 2],
}

fn permutations() -> impl Iterator<Item = UvEquivalence> {
    (0..8).map(|i| {
        let (t, u, v) = (i & 4 != 0, i & 2 != 0, i & 1 != 0);
        UvEquivalence {
            transpose: t,
            reverse_u: u,
            reverse_v: v,
            opposite_normals: t ^ u ^ v,
        }
    })
}
fn same_basis(a: &Surface, b: &Surface) -> bool {
    a.degree_u == b.degree_u
        && a.degree_v == b.degree_v
        && a.knots_u == b.knots_u
        && a.knots_v == b.knots_v
        && a.weights == b.weights
}
fn common_ray(
    a: &[Piece],
    b: &[Piece],
    ray: Option<Vector>,
    work: &mut Work,
) -> Option<Option<Vector>> {
    let mut ray = ray;
    for b in b {
        for a in a {
            work.charge(1)?;
            if a.overlap(b).is_none() {
                continue;
            }
            let (wa, wb) = (&a.h[3], &b.h[3]);
            let size = |g: &Grid| g.size().iter().product::<usize>();
            work.charge(size(wa) + size(wb))?;
            let delta = if let Some(s) = wa.ratio(wb) {
                std::array::from_fn::<_, 3, _>(|i| a.h[i].clone().minus(&b.h[i].scaled(&s)))
            } else {
                work.charge(
                    (0..3)
                        .map(|i| size(&a.h[i]) * size(wb) + size(&b.h[i]) * size(wa))
                        .sum(),
                )?;
                std::array::from_fn(|i| a.h[i].mul(wb).minus(&b.h[i].mul(wa)))
            };
            let Some(j) = delta.iter().position(|v| v.first().is_some()) else {
                continue;
            };
            if ray.is_none() {
                let (x, y, _) = delta[j].first()?;
                let d = delta.each_ref().map(|v| {
                    v.0.get(x)
                        .and_then(|v| v.get(y))
                        .cloned()
                        .unwrap_or_else(Q::zero)
                });
                let k = (0..3).max_by_key(|&k| d[k].abs())?;
                ray = Some(d.each_ref().map(|v| v / &d[k]));
            }
            let d = ray.as_ref()?;
            if d[j].is_zero()
                || (0..3).any(|i| i != j && delta[i] != delta[j].scaled(&(&d[i] / &d[j])))
            {
                return None;
            }
        }
    }
    Some(ray)
}

fn register(mut cells: Vec<Vec<Piece>>, work: &mut Work) -> Option<Frame> {
    let mut maps = vec![permutations().next()?];
    let mut ray = None;
    let mut sign = None;
    let (base, others) = cells.split_first_mut()?;
    for chart in others {
        let mut ok = false;
        for map in permutations() {
            work.charge(chart.len())?;
            let pieces = chart.iter().map(|p| p.map(map)).collect::<Vec<_>>();
            let Some(candidate) = common_ray(base, &pieces, ray.clone(), work) else {
                continue;
            };
            if sign.is_none()
                && let Some(ref dir) = candidate
            {
                let Some(value) = projection::prove(base, dir, work) else {
                    continue;
                };
                sign = Some(value);
            }
            *chart = pieces;
            maps.push(map);
            ray = candidate;
            ok = true;
            break;
        }
        if !ok {
            return None;
        }
    }
    let dir = ray?;
    let coordinate = (0..3).max_by_key(|&k| dir[k].abs())?;
    let (cells, degree) = overlay::unify(cells, work)?;
    Some(Frame {
        cells,
        maps,
        orientation: sign?,
        coordinate,
        degree,
    })
}

pub(super) fn prepare(s: &[&Surface], work: &mut Work) -> Option<Frame> {
    let cells = s
        .iter()
        .map(|sheet| atlas(sheet, work))
        .collect::<Option<Vec<_>>>()?;
    if s[1..].iter().all(|p| same_basis(s[0], p))
        && let Some((dir, coordinate)) = direction(s, work)
        && let Some(orientation) = projection::prove(&cells[0], &dir, work)
    {
        return Some(Frame {
            cells,
            coordinate,
            orientation,
            maps: vec![permutations().next()?; s.len()],
            degree: [s[0].degree_u, s[0].degree_v],
        });
    }
    register(cells, work)
}
