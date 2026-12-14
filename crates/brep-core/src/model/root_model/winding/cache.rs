//! Short-lived winding data for one pass over one immutable source. This is
//! never retained by a certificate. Reverification starts with no entries.
use super::*;
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};
type Limits = ss::OriginalSsCurveLimits;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Budget([usize; 6], u64);
impl From<Limits> for Budget {
    fn from(r: Limits) -> Self {
        Self(
            [
                r.max_refinements,
                r.native_rectangles,
                r.interval_operations,
                r.projection.max_work,
                r.projection.max_terms,
                r.world_rectangles,
            ],
            r.projection.max_coefficient_bits,
        )
    }
}

pub(super) struct Prepared {
    pub shifts: Vec<[Q; 2]>,
    pub starts: Vec<Box2>,
    pub remaining: Limits,
}
type LoopKey = (usize, usize, Budget);
type ArcKey = (usize, [u64; 2], Budget);
pub(in crate::model::root_model) struct WindingCache {
    owner: Arc<RootBrep>,
    lifts: RefCell<BTreeMap<LoopKey, Rc<Prepared>>>,
    projections: RefCell<BTreeMap<ArcKey, ss::OriginalSsCurveBounds>>,
}

impl WindingCache {
    pub(in crate::model::root_model) fn new(owner: &Arc<RootBrep>) -> Self {
        Self {
            owner: owner.clone(),
            lifts: RefCell::default(),
            projections: RefCell::default(),
        }
    }

    pub(super) fn prepare(
        &self,
        source: &Arc<RootBrep>,
        face: usize,
        id: usize,
        limits: Limits,
        build: impl FnOnce() -> Result<Prepared>,
    ) -> Result<Rc<Prepared>> {
        if !Arc::ptr_eq(source, &self.owner) {
            return Err(unproved("Winding pass uses a different root owner"));
        }
        let key = (face, id, limits.into());
        if let Some(value) = self.lifts.borrow().get(&key) {
            return Ok(value.clone());
        }
        let entry = Rc::new(build()?);
        if self.lifts.borrow().len() < 64 && entry.starts.len() <= 256 {
            self.lifts.borrow_mut().insert(key, entry.clone());
        }
        Ok(entry)
    }

    pub(super) fn project(
        &self,
        edge: usize,
        d: [f64; 2],
        support: usize,
        r: &mut Limits,
    ) -> Result<Box2> {
        // All limits enter the key, including the remaining work. A warm
        // hit debits the original proof cost and cannot rescue a short pass.
        let key = (edge, d.map(f64::to_bits), (*r).into());
        let cached = self.projections.borrow().get(&key).cloned();
        let b = match cached {
            Some(b) => b,
            None => {
                let b = self.owner.topology().edges[edge]
                    .curve
                    .curve()
                    .enclose(d, *r)?;
                if self.projections.borrow().len() < 4096 {
                    self.projections.borrow_mut().insert(key, b.clone());
                }
                b
            }
        };
        charge(r, &b)?;
        Ok([b.uv[2 * support], b.uv[2 * support + 1]])
    }
}
