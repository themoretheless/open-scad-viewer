use super::*;
use crate::edge_partition::{PcurveCut, partition_with_original_carriers};
use num_rational::BigRational as Q;
use num_traits::ToPrimitive;

pub(super) fn split(
    source: &Model,
    edge: usize,
    cuts: &[f64],
    key: &str,
    uv_tolerance: f64,
    domain: [f64; 2],
    limits: Limits,
) -> Result<Split> {
    if cuts.iter().any(|&t| !(domain[0] < t && t < domain[1]))
        || cuts.windows(2).any(|w| w[0] >= w[1])
    {
        return Err(error("Cuts must lie strictly inside the active world interval"));
    }
    let uses: Vec<_> = source.faces.iter().enumerate().flat_map(|(face, f)| {
        std::iter::once(f.outer).chain(f.holes.iter().copied()).flat_map(move |wire| {
            source.loops[wire].coedges.iter().enumerate()
                .filter(move |(_, c)| c.edge == edge)
                .map(move |(slot, c)| (face, wire, slot, c))
        })
    }).collect();
    if uses.len() != 2 || uses[0].1 == uses[1].1 {
        return Err(error("Active subdivision needs two distinct original coedge uses"));
    }
    let q = |t: f64| Q::from_float(t).unwrap();
    let origin = q(domain[0]);
    let span = q(domain[1]) - &origin;
    let tol = source.1.local_tolerances_mm.get(&source.1.edges[edge])
        .copied().unwrap_or(source.tolerance_mm).min(source.tolerance_mm);
    let mut work = Work::default();
    let qualify = |model: &Model, work: &mut Work| {
        let mut budget = work.remaining(limits)?.max_cells as u64;
        let before = budget;
        let view = crate::closed_solid::exact_active_edge_restrictions(model, &mut budget)?;
        work.cells += (before - budget) as usize;
        qualification::verify_edge_refinement(&view, work.remaining(limits)?)
    };
    let initial = qualify(source, &mut work)
        .map_err(|e| error(format!("Original active edge qualification: {e:?}")))?;
    work.cells += initial.cells;
    work.pairs += initial.pairs;
    work.domain_cells += initial.domain_cells;
    let mut model = source.clone();
    let mut exact_work = cad_predicates::MAX_WORK;
    let mut vertices = Vec::with_capacity(cuts.len());
    let mut edges = vec![edge];
    for &parameter in cuts.iter().rev() {
        let fraction = (q(parameter) - &origin) / &span;
        let uv = uses.iter().map(|&(_, wire, _, old)| {
            let coedge = model.loops[wire].coedges.iter().position(|c| c.edge == edge)
                .ok_or_else(|| error("Active subdivision lost an original coedge use"))?;
            let [mut a, mut b] = old.trim().unwrap().pcurve_parameter;
            if old.reversed {
                std::mem::swap(&mut a, &mut b);
            }
            let exact = q(a) + (q(b) - q(a)) * &fraction;
            let parameter = exact.to_f64().filter(|&x| Q::from_float(x).as_ref() == Some(&exact))
                .ok_or_else(|| error("Active subdivision UV parameter needs exact representation"))?;
            Ok(PcurveCut { wire, coedge, parameter })
        }).collect::<Result<Vec<_>>>()?;
        let point = source.edges[edge].curve.evaluate(parameter)?.point.try_into()
            .map_err(|_| error("Expected a 3D active edge point"))?;
        let part = partition_with_original_carriers(
            &model, source, edge, parameter, &uv, (point, tol),
            work.remaining(limits)?.max_cells, Some(&mut exact_work),
        ).map_err(|e| error(format!("Active edge split at {parameter}: {e:?}")))?;
        work.cells += part.cells;
        edges.push(part.child_edges[1]);
        vertices.push(part.vertex);
        model = part.model;
    }
    edges[1..].reverse();
    vertices.reverse();
    // Subdivision changes only edge and loop roles. Restore original face,
    // body and unrelated identities before assigning the usual split names.
    model.1 = source.1.clone();
    let wires = uses.iter().map(|&(_, wire, _, _)| wire).collect();
    naming::assign(source, &mut model, edge, &edges, &vertices, &wires, key)?;
    if source.1.sewed_edges.contains(&source.1.edges[edge]) {
        model.1.sewed_edges.extend(edges.iter().map(|&edge| model.1.edges[edge]));
    }
    let mut evidence = qualify(&model, &mut work)
        .map_err(|e| error(format!("Stored active edge qualification: {e:?}")))?;
    work.include(&mut evidence);
    let relations = uses.iter().map(|&(face, wire, coedge, old)| {
        let original = old.trim().unwrap();
        let fragments = model.loops[wire].coedges.iter().filter(|c| edges.contains(&c.edge))
            .map(|c| {
                let transferred = c.trim().unwrap();
                let [a, b] = transferred.curve_parameter.map(|t| (q(t) - &origin) / &span);
                let relation_range = if old.reversed {
                    let one = q(1.);
                    [&one - b, one - a]
                } else {
                    [a, b]
                };
                RelationFragment {
                    relation_range,
                    edge: c.edge, transferred, original_distance_upper: tol, original_curve_distance_upper: 0.,
                }
            }).collect();
        AuthoredRelation { face, wire, coedge, original, fragments }
    }).collect();
    Ok(Split {
        source: source.clone(), model, edge, cuts: cuts.to_vec(), key: key.into(), limits,
        uv_tolerance, edges, vertices, evidence, relations,
    })
}
