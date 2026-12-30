//! Which edges are finished in place, and the corners where they meet others.
use super::*;
use crate::boolean::trimmed_boolean::contacts::heading;

/// A new body, what was finished in it, and the edges of the old body that waited.
pub(super) type Stage = (Model, Vec<FinishedRun>, Vec<usize>);

/// Chosen edges that go on smoothly.
struct Chain {
    edges: BTreeSet<usize>,
    /// Its open ends: the edge and the vertex.
    tips: Vec<(usize, usize)>,
    /// The tools do not take it.
    free: bool,
}

fn chain(tool: &Tool, edge: usize, finish: Finish) -> Result<Chain> {
    let model = tool.model;
    let mut edges = BTreeSet::from([edge]);
    let mut tips = Vec::new();
    let ends = model.edges[edge].vertices;
    for v in ends.into_iter().filter(|_| ends[0] != ends[1]) {
        let (mut e, mut at) = (edge, v);
        while let Some(f) = next(model, e, at)? {
            if !edges.insert(f) {
                break;
            }
            let [a, b] = model.edges[f].vertices;
            (e, at) = (f, if a == at { b } else { a });
        }
        if next(model, e, at)?.is_none() {
            tips.push((e, at));
        }
    }
    let smooth = matches!(finish, Finish::Smooth { .. });
    let free = smooth
        || bent(model, &edges)?
        || match collect(tool, [edge], None) {
            Ok(_) => false,
            Err(e) if is_cancelled(&e) => return Err(e),
            Err(_) => true,
        };
    Ok(Chain { edges, tips, free })
}

/// Whether edges that go on smoothly have a tiny bend at a joint. The tools of both would
/// almost lie in each other there.
fn bent(model: &Model, edges: &BTreeSet<usize>) -> Result<bool> {
    const NONE: f64 = 1e-9;
    let mut heads: BTreeMap<usize, Vec<V3>> = BTreeMap::new();
    for &e in edges {
        let record = &model.edges[e];
        for (end, t) in record.curve.domain().into_iter().enumerate() {
            let away = scale(heading(&record.curve, t)?, [1., -1.][end]);
            heads.entry(record.vertices[end]).or_default().push(away);
        }
    }
    Ok(heads.values().any(|h| {
        let [a, b] = h[..] else { return false };
        norm(add(a, b)) > NONE
    }))
}

/// Whether an edge is straight and runs squarely into a plane across its end.
fn upright(tool: &Tool, edge: usize, vertex: usize) -> Result<bool> {
    let model = tool.model;
    let curve = &model.edges[edge].curve;
    let [a, b] = curve.domain();
    let along = heading(curve, a)?;
    for i in 1..=8 {
        let there = heading(curve, a + (b - a) * f64::from(i) / 8.)?;
        if dot(along, there) < 1. - 1e-12 {
            return Ok(false);
        }
    }
    let end = f64::from(u8::from(model.edges[edge].vertices[0] != vertex));
    let own = beside(model, edge, end)?.map(|x| x.face);
    for (e, record) in model.edges.iter().enumerate() {
        if e == edge || record.degenerate || !record.vertices.contains(&vertex) {
            continue;
        }
        let end = f64::from(u8::from(record.vertices[0] != vertex));
        for side in beside(model, e, end)? {
            if !own.contains(&side.face) {
                return Ok(dot(side.outward, along).abs() > 1. - 1e-9
                    && tool.site(side.face)?.carrier.is_plane());
            }
        }
    }
    Ok(false)
}

/// The chains that may be finished before the two others at a corner of three rounded
/// edges: the new face of one leads them around the corner. Without one the new faces meet
/// in sharp edges there.
fn leaders(tool: &Tool, (chains, round): (&[Chain], bool), vertex: usize) -> Result<Vec<usize>> {
    let around = (tool.model.edges.iter())
        .filter(|e| !e.degenerate && e.vertices.contains(&vertex))
        .count();
    let here: Vec<(usize, usize)> = (chains.iter().enumerate())
        .flat_map(|(i, c)| c.tips.iter().map(move |t| (i, *t)))
        .filter(|x| x.1.1 == vertex)
        .map(|(i, (e, _))| (i, e))
        .collect();
    let mut out = Vec::new();
    let mut inner = Vec::new();
    for &(_, e) in &here {
        let end = f64::from(u8::from(tool.model.edges[e].vertices[0] != vertex));
        let [a, b] = beside(tool.model, e, end)?;
        inner.push(dot(a.into, b.outward) > 0.);
    }
    let count = inner.iter().filter(|x| **x).count();
    if count > 0 && count < here.len() {
        // Outer and inner edges: the odd one leads.
        let odd = 2 * count < here.len();
        if around == 3 && 2 * count != here.len() {
            let own = here.iter().zip(&inner).filter(|x| *x.1 == odd);
            out.extend(own.map(|x| x.0.0));
        }
        return Ok(out);
    }
    if round && around == 3 && here.len() == 3 {
        for (i, edge) in here {
            if upright(tool, edge, vertex)? {
                out.push(i);
            }
        }
    }
    Ok(out)
}

/// Finish the chain of one edge with a size that changes along it.
fn alone(
    model: &Model,
    edge: usize,
    (finish, others): (Finish, &[Model]),
    lineage: &mut ChangeSet,
    guard: &mut BudgetGuard,
) -> Result<Stage> {
    let part = free::finish(model, edge, finish, guard)
        .map_err(|e| crate::refusal::at_edges(e, [edge]))?;
    if part.run.inner {
        bodies::hits_none(&part.model, others)?;
    }
    lineage.nodes.extend(&part.model.1.change_set.nodes);
    (lineage.changes).extend(part.model.1.change_set.changes.iter().cloned());
    Ok((part.model, vec![part.run], Vec::new()))
}

/// Free chains end at an inner corner of a face where the face across it goes on, so two of
/// them would leave a step there instead of a sharp edge between their new faces.
fn no_inner_corner(model: &Model, free: &[Vec<usize>], all: &[Vec<usize>]) -> Result<()> {
    let sharp = |e: usize, f: usize| -> Result<bool> {
        let [a, b] = [e, f].map(|e| model.edges[e].vertices);
        for (end, start) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            if a[end] != b[start] {
                continue;
            }
            let own = beside(model, e, end as f64)?;
            let other = beside(model, f, start as f64)?;
            let curve = &model.edges[f].curve;
            let away = scale(heading(curve, curve.domain()[start])?, [1., -1.][start]);
            let shared = (own.iter()).find(|x| other.iter().any(|y| y.face == x.face));
            // Smooth joints are none.
            if shared.is_some_and(|x| dot(x.into, away) < -1e-3) {
                return Ok(true);
            }
        }
        Ok(false)
    };
    for &e in free.iter().flatten() {
        for &f in all.iter().flatten().filter(|f| **f != e) {
            if sharp(e, f)? {
                return Err(crate::refusal::at_edges(
                    refused(
                        "The new faces cannot go around an inner corner beside a free wall; leave one of its edges out",
                    ),
                    [e, f],
                ));
            }
        }
    }
    Ok(())
}

/// Finish a chain beside a free wall. Where it meets a finished one, that happens on the old
/// body, and what both leave is the new one.
fn beside_others(
    before: Option<Model>,
    (model, chain): (&Model, &[usize]),
    (finish, near): (Finish, f64),
    done: &[FinishedRun],
    guard: &mut BudgetGuard,
) -> Result<free::Finished> {
    let named = |e| crate::refusal::at_edges(e, chain.to_vec());
    let vertices = |edges: &[usize]| -> BTreeSet<usize> {
        (edges.iter())
            .flat_map(|e| model.edges[*e].vertices)
            .collect()
    };
    let own = vertices(chain);
    if let Some(before) = &before
        && (done.iter()).all(|run| vertices(&run.edges).is_disjoint(&own))
        && let Some(&edge) = stages::left_of(model, before, chain[0], near)?.first()
    {
        let mut part = free::finish(before, edge, finish, guard).map_err(named)?;
        part.run.edges = chain.to_vec();
        return Ok(part);
    }
    let mut part = free::finish(model, chain[0], finish, guard).map_err(named)?;
    let Some(before) = before else {
        return Ok(part);
    };
    let operation = if part.run.inner {
        "union"
    } else {
        "intersection"
    };
    part.model = boolean_by_faces(&before, &part.model, operation).map_err(|e| {
        if is_cancelled(&e) {
            return e;
        }
        named(refused(format!(
            "The new faces do not meet in the corner; finish the edges one after another ({})",
            e.message
        )))
    })?;
    Ok(part)
}

const MIXED: &str = "Outer and inner edges meet in a corner; finish them one after another";

/// Edges with lines where their new faces start.
type Lines = [(Vec<usize>, Vec<V3>)];

/// The other chosen edges have to leave some part of every line of a finished one. Where
/// they meet it in a corner they may take all of a narrow side.
fn leave(tool: &Tool, rest: &[Vec<usize>], lines: &Lines, finish: Finish) -> Result<()> {
    let vertices = |edges: &[usize]| -> BTreeSet<usize> {
        (edges.iter())
            .flat_map(|e| tool.model.edges[*e].vertices)
            .collect()
    };
    for line in lines {
        let ends = vertices(&line.0);
        let mut apart = Vec::new();
        for chain in rest.iter().filter(|c| vertices(c).is_disjoint(&ends)) {
            apart.extend(collect(tool, chain.iter().copied(), None)?.0);
        }
        strip::leave_lines(
            tool,
            &apart,
            (finish, tool.near),
            std::slice::from_ref(line),
        )?;
    }
    Ok(())
}

/// Finish the chains that the tools take, on a body where the others are finished.
fn remaining(
    (tool, before): (&Tool, &Model),
    (rest, done, lines): (&[Vec<usize>], &[FinishedRun], &Lines),
    (finish, others): (Finish, &[Model]),
    guard: &mut BudgetGuard,
) -> Result<(Model, Vec<FinishedRun>)> {
    let (runs, links) = collect(tool, rest.iter().flatten().copied(), None)?;
    let inner = done.iter().map(|r| r.inner);
    let mixed = inner.chain(runs.iter().map(|r| r.corner.inner));
    if mixed.collect::<BTreeSet<bool>>().len() > 1 {
        let own = done.iter().flat_map(|r| &r.edges);
        let all: Vec<usize> = own.chain(rest.iter().flatten()).copied().collect();
        return Err(crate::refusal::at_edges(refused(MIXED), all));
    }
    leave(tool, rest, lines, finish)?;
    let mut out = before.clone();
    if done.iter().any(|r| r.inner) {
        bodies::hits_none(&out, others)?;
    }
    for piece in tools(tool, &runs, &links, finish, guard)? {
        out = joined(&out, &piece, others)?;
    }
    Ok((out, runs.into_iter().map(FinishedRun::from).collect()))
}

/// Finish the chains around one that the tools of [`stage`] do not take.
pub(super) fn in_place(
    at: (&Model, &BTreeMap<usize, usize>, f64),
    how: (Finish, &[Model]),
    lineage: &mut ChangeSet,
    guard: &mut BudgetGuard,
) -> Result<Option<Stage>> {
    laid(at, how, lineage, guard, false)
}

/// The same for chains that the tools take but the body does not.
pub(super) fn all_in_place(
    at: (&Model, &BTreeMap<usize, usize>, f64),
    how: (Finish, &[Model]),
    lineage: &mut ChangeSet,
    guard: &mut BudgetGuard,
) -> Result<Option<Stage>> {
    laid(at, how, lineage, guard, true)
}

fn laid(
    (model, wanted, near): (&Model, &BTreeMap<usize, usize>, f64),
    (finish, others): (Finish, &[Model]),
    lineage: &mut ChangeSet,
    guard: &mut BudgetGuard,
    every: bool,
) -> Result<Option<Stage>> {
    let tool = Tool::new(model, near);
    let smooth = matches!(finish, Finish::Smooth { .. });
    if let Finish::Smooth { from_mm, to_mm } = finish
        && from_mm != to_mm
    {
        let edge = taper::chosen(wanted)?;
        return alone(model, edge, (finish, others), lineage, guard).map(Some);
    }
    if let Finish::Taper { from_mm, to_mm } = finish {
        let edge = taper::chosen(wanted)?;
        let simple = collect(&tool, [edge], Some(edge)).and_then(|(mut runs, links)| {
            taper::shape(&tool, &mut runs, &links, (edge, [from_mm, to_mm]))
        });
        return match simple {
            Ok(()) => Ok(None),
            Err(e) if is_cancelled(&e) => Err(e),
            Err(_) => alone(model, edge, (finish, others), lineage, guard).map(Some),
        };
    }
    let mut chains: Vec<Chain> = Vec::new();
    for &edge in wanted.keys() {
        if !chains.iter().any(|c| c.edges.contains(&edge)) {
            let mut chain = chain(&tool, edge, finish)?;
            chain.free |= every;
            chains.push(chain);
        }
    }
    let Some(first) = chains.iter().position(|c| c.free) else {
        return Ok(None);
    };
    // All chains that meet the first one, directly or through others.
    let mut group = BTreeSet::from([first]);
    let mut open = vec![first];
    let round = matches!(finish, Finish::Round { .. });
    // The leaders at every corner that has some.
    let mut corners: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    while let Some(i) = open.pop() {
        for &(_, v) in &chains[i].tips {
            if !smooth && !corners.contains_key(&v) {
                corners.insert(v, leaders(&tool, (&chains, round), v)?);
            }
            for (j, other) in chains.iter().enumerate() {
                if other.tips.iter().any(|t| t.1 == v) && group.insert(j) {
                    open.push(j);
                }
            }
        }
    }
    // One edge beside a free surface is best: the others then follow plain arcs.
    let waits = |i: &usize| {
        let tips = chains[*i].tips.iter().filter_map(|t| corners.get(&t.1));
        tips.filter(|l| !l.is_empty()).any(|l| !l.contains(i))
    };
    let rank = |i: &usize| (waits(i), chains[*i].edges.len() > 1, !chains[*i].free, *i);
    if let Some(lead) = corners.values().flatten().copied().min_by_key(rank) {
        group = BTreeSet::from([lead]);
    }
    // Both faces leave their common side without a bend, so no sharp edge starts there. A
    // smooth face bends tighter than the ball, so none of the same size leads the others.
    if smooth && group.len() > 1 {
        let all: Vec<usize> = (group.iter())
            .flat_map(|i| chains[*i].edges.iter().copied())
            .collect();
        return Err(crate::refusal::at_edges(
            refused(
                "Two smooth faces cannot meet in a sharp corner; finish the edge across it first with a clearly larger size, then the others",
            ),
            all,
        ));
    }
    let edges = |free: bool| {
        let own = (group.iter())
            .map(|i| &chains[*i])
            .filter(move |c| c.free == free);
        own.map(|c| c.edges.iter().copied().collect::<Vec<usize>>())
    };
    let mut done: Vec<FinishedRun> = Vec::new();
    let mut out: Option<Model> = None;
    let all: Vec<Vec<usize>> = edges(true).chain(edges(false)).collect();
    no_inner_corner(model, &edges(true).collect::<Vec<_>>(), &all)?;
    // Free chains are finished on the old body; what all of them leave is the new one.
    let mut lines = Vec::new();
    for chain in edges(true) {
        let part = beside_others(out, (model, &chain), (finish, near), &done, guard)?;
        lines.extend(part.lines.map(|line| (chain.clone(), line)));
        out = Some(part.model);
        done.push(part.run);
    }
    let later: Vec<Vec<usize>> = (chains.iter().enumerate())
        .filter(|(i, c)| !group.contains(i) && !c.free)
        .map(|(_, c)| c.edges.iter().copied().collect())
        .collect();
    leave(&tool, &later, &lines, finish)?;
    // The tools of the others go to the new body.
    let rest: Vec<Vec<usize>> = edges(false).collect();
    let before = out.unwrap_or_else(|| model.clone());
    let simple = remaining(
        (&tool, &before),
        (&rest, &done, &lines),
        (finish, others),
        guard,
    );
    let (mut out, runs) = match simple {
        Err(e) if !is_cancelled(&e) && e.message != MIXED => {
            // Those that end at a free wall are finished the way of the free ones.
            let (mut hard, mut easy) = (Vec::new(), Vec::new());
            for chain in &rest {
                let alone = collect(&tool, chain.iter().copied(), None)
                    .and_then(|(runs, links)| tools(&tool, &runs, &links, finish, guard));
                match alone {
                    Err(e) if is_cancelled(&e) => return Err(e),
                    Err(_) => hard.push(chain.clone()),
                    Ok(_) => easy.push(chain.clone()),
                }
            }
            if hard.is_empty() {
                return Err(e);
            }
            no_inner_corner(model, &hard, &all)?;
            let mut out = before;
            for chain in &hard {
                let part = beside_others(Some(out), (model, chain), (finish, near), &done, guard)?;
                lines.extend(part.lines.map(|line| (chain.clone(), line)));
                out = part.model;
                done.push(part.run);
            }
            remaining(
                (&tool, &out),
                (&easy, &done, &lines),
                (finish, others),
                guard,
            )?
        }
        done => done?,
    };
    done.extend(runs);
    out.inherit_topology_ids(&[model]);
    lineage.nodes.extend(&out.1.change_set.nodes);
    (lineage.changes).extend(out.1.change_set.changes.iter().cloned());
    let waiting = (wanted.keys().copied())
        .filter(|e| !group.iter().any(|i| chains[*i].edges.contains(e)))
        .collect();
    Ok(Some((out, done, waiting)))
}
