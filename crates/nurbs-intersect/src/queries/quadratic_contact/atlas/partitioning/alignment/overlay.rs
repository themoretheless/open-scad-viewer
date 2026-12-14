//! Common rational denominator on the union of all active knot spans.
//! A global gauge changes no point. Do not drop a factor independently
//! on adjacent spans, as that could change the stored clock of a wall.
use super::*;
use std::collections::BTreeSet;

fn partition(charts: &[Vec<Piece>]) -> Option<Vec<Rect>> {
    let cuts = |i: usize| {
        charts
            .iter()
            .flatten()
            .flat_map(|p| p.rect[i].iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>()
    };
    let (u, v) = (cuts(0), cuts(1));
    if (u.len() - 1) * (v.len() - 1) > 128 {
        return None;
    }
    let mut rects = vec![];
    for a in u.windows(2) {
        for b in v.windows(2) {
            rects.push([[a[0].clone(), a[1].clone()], [b[0].clone(), b[1].clone()]]);
        }
    }
    Some(rects)
}
fn cells(charts: &[Vec<Piece>], work: &mut Work) -> Option<Vec<Vec<Piece>>> {
    let rects = partition(charts)?;
    let mut result = Vec::with_capacity(charts.len());
    for chart in charts {
        let mut pieces = Vec::with_capacity(rects.len());
        for r in &rects {
            work.charge(chart.len())?;
            let source = chart
                .iter()
                .find(|p| (0..2).all(|i| p.rect[i][0] <= r[i][0] && r[i][1] <= p.rect[i][1]))?;
            work.charge(
                source
                    .h
                    .iter()
                    .map(|g| g.size().iter().product::<usize>())
                    .sum(),
            )?;
            pieces.push(Piece {
                rect: r.clone(),
                h: source.h.clone(),
            });
        }
        result.push(pieces);
    }
    Some(result)
}
fn classes(charts: &[Vec<Piece>], work: &mut Work) -> Option<Vec<(usize, Q)>> {
    let mut bases = Vec::<usize>::new();
    let mut groups = vec![];
    for (i, chart) in charts.iter().enumerate() {
        let mut matched = None;
        for &k in &bases {
            let other = &charts[k];
            work.charge(other.len())?;
            if let Some(scale) = other[0].h[3].ratio(&chart[0].h[3])
                && scale.is_positive()
                && other
                    .iter()
                    .zip(chart)
                    .all(|(a, b)| a.h[3] == b.h[3].scaled(&scale))
            {
                matched = Some((k, scale));
                break;
            }
        }
        groups.push(matched.unwrap_or_else(|| {
            bases.push(i);
            (i, Q::one())
        }));
    }
    Some(groups)
}

pub(super) fn unify(
    raw: Vec<Vec<Piece>>,
    work: &mut Work,
) -> Option<(Vec<Vec<Piece>>, [usize; 2])> {
    let mut charts = cells(&raw, work)?;
    let groups = classes(&charts, work)?;
    let mut degree = [0; 2];
    for id in 0..charts[0].len() {
        let den = charts
            .iter()
            .enumerate()
            .filter(|(i, _)| groups[*i].0 == *i)
            .map(|(i, p)| (i, p[id].h[3].clone()))
            .collect::<Vec<_>>();
        for (cells, (base, gauge)) in charts.iter_mut().zip(&groups) {
            let piece = &mut cells[id];
            for g in &mut piece.h {
                *g = g.scaled(gauge);
                for (other, w) in &den {
                    if base != other {
                        let [a, b] = g.size();
                        let [c, d] = w.size();
                        if a + c > 14 || b + d > 14 {
                            return None;
                        }
                        work.charge(a * b * c * d)?;
                        *g = g.mul(w);
                    }
                }
                for (target, n) in degree.iter_mut().zip(g.size()) {
                    *target = (*target).max(n - 1);
                }
            }
        }
    }
    Some((charts, degree))
}
