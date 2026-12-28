//! Proof that the boundaries of two solids stay apart: the faces are divided
//! until every pair of pieces is separated by a plane or one of them lies
//! outside its trims.
use super::patches::{Patch, apart, meeting};
use super::*;

const CELLS: usize = 60_000;
/// Pieces of a face before its trims are asked.
const TRIMMED: usize = 3;
const DEPTH: usize = 28;

/// How two shells without common points lie to each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Apart,
    /// The second solid fills the first one's inside in part.
    Holds,
    Within,
}

fn outside(site: &Site, patch: &Patch) -> Result<bool> {
    if patch.depth < TRIMMED {
        return Ok(false);
    }
    let at = std::array::from_fn(|k| {
        let ([a, b], [low, high]) = (patch.range[k], site.native[k]);
        [a.clamp(low, high), b.clamp(low, high)]
    });
    let found = site.domain.classify(at, 1000)?;
    Ok(found.location == Location::Outside)
}

/// The place of two solids of one shell each; none when their boundaries come
/// closer than the margin or the work is not enough.
pub(crate) fn place(first: &Model, second: &Model, margin: f64) -> Result<Option<Place>> {
    let models = [first, second];
    let curled = |m: &Model| (m.faces.iter()).any(|f| f.surface.periodic_u || f.surface.periodic_v);
    if models.iter().any(|m| m.faces.is_empty() || curled(m)) {
        return Ok(None);
    }
    let work = Work::new(models, margin)?;
    let mut cells = 0usize;
    for p in &work.sites[0] {
        for q in &work.sites[1] {
            if !p.meets(q.low, q.high, margin) {
                continue;
            }
            let Some(pairs) = meeting(&p.bounds, &q.bounds, margin) else {
                return Ok(None);
            };
            let mut pairs = pairs.into_iter().rev();
            let mut open: Vec<(Patch, Patch)> = Vec::new();
            while let Some((a, b)) = open.pop().or_else(|| {
                let (i, j) = pairs.next()?;
                Some((p.patches[i].clone(), q.patches[j].clone()))
            }) {
                if apart(&a, &b, margin) || outside(p, &a)? || outside(q, &b)? {
                    continue;
                }
                cells += 1;
                if cells > CELLS || a.depth.max(b.depth) > DEPTH {
                    return Ok(None);
                }
                if a.size() >= b.size() {
                    open.extend(a.split().map(|a| (a, b.clone())));
                } else {
                    open.extend(b.split().map(|b| (a.clone(), b)));
                }
            }
        }
    }
    Ok(Some(if work.inside(0, first.vertices[0].point)? {
        Place::Within
    } else if work.inside(1, second.vertices[0].point)? {
        Place::Holds
    } else {
        Place::Apart
    }))
}
