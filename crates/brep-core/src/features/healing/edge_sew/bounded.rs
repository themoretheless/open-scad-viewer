//! Auditable sewing of independent open shells. No vertex coordinates are
//! overwritten. Each removed endpoint is charged to the displacement ledger.
use super::*;
use crate::healing_report::model_hash;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug)]
pub struct FreeSewBudget {
    /// Bounds both the spatial curve change and every endpoint merge in mm.
    pub user_cap_mm: f64,
    /// Sum of endpoint merge distances, accounting for repeated merges.
    pub cumulative_cap_mm: f64,
    pub max_candidates: usize,
    pub max_pair_checks: usize,
    pub require_closed: bool,
}

#[derive(Clone, Debug)]
pub struct VertexMerge {
    pub removed: TopoId,
    pub kept: TopoId,
    pub upper_mm: f64,
}

#[derive(Clone, Debug)]
pub struct SewProof {
    pub merges: Vec<VertexMerge>,
    pub tolerance_mm: f64,
    pub curve_upper_mm: f64,
    pub cells: usize,
}

#[derive(Clone, Debug)]
pub struct SewRecord {
    pub dropped: TopoId,
    pub kept: Vec<TopoId>,
    pub cuts: Vec<f64>,
    pub proof: SewProof,
}

#[derive(Clone, Debug)]
pub struct FreeSewReport {
    pub stage: HealingStageReport,
    pub records: Vec<SewRecord>,
    pub cumulative_upper_mm: f64,
    pub input_hash: String,
    pub output_hash: String,
    pub pair_checks: usize,
    pub attempts: usize,
}

/// When an ID disappears its narrower local bound follows all its survivors.
pub(super) fn inherited_limits(
    model: &Model,
    chain: &SewnChain,
    target: &[usize],
) -> BTreeMap<TopoId, f64> {
    let mut limits = model.1.local_tolerances_mm.clone();
    let mut transfer = |from: TopoId, to: &[TopoId]| {
        if let Some(local) = limits.remove(&from) {
            for &id in to {
                limits
                    .entry(id)
                    .and_modify(|v| *v = v.min(local))
                    .or_insert(local);
            }
        }
    };
    for (from, &to) in target.iter().enumerate() {
        if from != to {
            transfer(model.1.vertices[from], &[model.1.vertices[to]]);
        }
    }
    let links = chain
        .links
        .iter()
        .map(|&i| model.1.edges[i])
        .collect::<Vec<_>>();
    transfer(model.1.edges[chain.dropped], &links);
    limits
}

fn sum_upper(a: f64, b: f64) -> f64 {
    if a == 0. {
        b
    } else if b == 0. {
        a
    } else {
        (a + b).next_up()
    }
}

#[derive(Default)]
struct Ledger {
    /// Number of represented source vertices and longest prior path per ID.
    paths: BTreeMap<TopoId, (usize, f64)>,
    sum: f64,
}
impl Ledger {
    fn charge(&mut self, proof: &SewProof, budget: FreeSewBudget) -> Result<()> {
        for merge in &proof.merges {
            let (count, old) = self.paths.remove(&merge.removed).unwrap_or((1, 0.));
            let length = sum_upper(old, merge.upper_mm);
            if length > budget.user_cap_mm {
                return Err(refuse(
                    "Repeated vertex merges exceed the authorized endpoint displacement",
                ));
            }
            let kept = self.paths.entry(merge.kept).or_insert((1, 0.));
            kept.0 += count;
            kept.1 = kept.1.max(length);
            let distance = if count > 1 && merge.upper_mm > 0. {
                (count as f64 * merge.upper_mm).next_up()
            } else {
                merge.upper_mm
            };
            self.sum = sum_upper(self.sum, distance);
            if self.sum > budget.cumulative_cap_mm {
                return Err(refuse(
                    "Free-edge sewing exceeds the cumulative endpoint displacement",
                ));
            }
        }
        Ok(())
    }
}

fn budget_error() -> Error {
    fail(
        super::super::edge_fix::EDGE_FIX_BUDGET,
        "Free-edge sewing needs bounded work and finite authorizations",
    )
}

fn skip(stage: &mut HealingStageReport, model: &Model, p: &Proposal, message: String) {
    stage.skipped_details.push(HealingStageSkip {
        entity: model.1.edges[p.dropped],
        code: EDGE_SEW_REFUSED.into(),
        message,
        measured_mm: Some(p.gap_mm),
    });
}

/// Sew an explicitly selected chain or every unambiguous proven proposal.
/// Candidate exhaustion, a cumulative overrun or requested closure failure
/// publishes no intermediate model. In open mode unresolved proposals remain
/// visible in the report. No solid or material classification is inferred.
pub fn sew_free_edges_bounded(
    source: &Model,
    budget: FreeSewBudget,
    selected: Option<(usize, &[usize])>,
) -> Result<(Model, FreeSewReport)> {
    if !budget.user_cap_mm.is_finite()
        || budget.user_cap_mm <= 0.
        || !budget.cumulative_cap_mm.is_finite()
        || budget.cumulative_cap_mm < 0.
        || !(1..=4096).contains(&budget.max_candidates)
        || !(1..=10_000_000).contains(&budget.max_pair_checks)
    {
        return Err(budget_error());
    }
    source.validate().map_err(wrap)?;
    let mut model = source.clone();
    let mut stage = metric("freeEdgeSew");
    let mut search = budget.max_pair_checks;
    let mut attempts = 0;
    let mut records = Vec::new();
    let mut ledger = Ledger::default();
    loop {
        stage.skipped_details.clear();
        let proposals = if let Some((dropped, links)) = selected {
            structure(dropped, links, model.edges.len())?;
            vec![Proposal {
                dropped,
                links: links.to_vec(),
                gap_mm: 0.,
                ambiguous: false,
            }]
        } else {
            propose(&model, &mut search)?
        };
        let mut incidence = BTreeMap::new();
        for proposal in &proposals {
            for id in proposal.indices() {
                *incidence.entry(id).or_insert(0usize) += 1;
            }
        }
        let mut changed = false;
        for proposal in proposals {
            attempts += 1;
            if attempts > budget.max_candidates {
                return Err(budget_error());
            }
            if proposal.ambiguous || proposal.indices().any(|id| incidence[&id] > 1) {
                skip(
                    &mut stage,
                    &model,
                    &proposal,
                    "Multiple possible neighbors need an explicit chain".into(),
                );
                continue;
            }
            let result = sew_with_cap(
                &model,
                proposal.dropped,
                &proposal.links,
                budget.user_cap_mm,
            );
            match result {
                Ok((next, chain, proof)) => {
                    ledger.charge(&proof, budget)?;
                    records.push(SewRecord {
                        dropped: model.1.edges[chain.dropped],
                        kept: chain.links.iter().map(|&i| model.1.edges[i]).collect(),
                        cuts: chain.cuts,
                        proof,
                    });
                    model = next;
                    changed = true;
                    break;
                }
                Err(error) if selected.is_none() && error.code == EDGE_SEW_REFUSED => {
                    skip(&mut stage, &model, &proposal, error.message);
                }
                Err(error) => return Err(error),
            }
        }
        if !changed || selected.is_some() {
            break;
        }
    }
    stage.fixed = records.len();
    stage.skipped = stage.skipped_details.len();
    stage.remaining = free_edges(&model)?.len();
    if budget.require_closed
        && (stage.remaining != 0
            || model.shells.is_empty()
            || model.shells.iter().any(|s| !s.closed))
    {
        return Err(refuse("Sewing did not close every shell"));
    }
    model.validate().map_err(wrap)?;
    let report = FreeSewReport {
        stage,
        records,
        cumulative_upper_mm: ledger.sum,
        input_hash: model_hash(source),
        output_hash: model_hash(&model),
        pair_checks: budget.max_pair_checks - search,
        attempts,
    };
    Ok((model, report))
}
