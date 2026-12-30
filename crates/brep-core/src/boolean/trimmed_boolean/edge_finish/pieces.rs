//! The bodies between edges and their new faces, and putting them to the body.
use super::*;

/// A body to add or to take away for some edges.
pub(super) struct Piece {
    pub(super) body: Model,
    pub(super) inner: bool,
    pub(super) edges: Vec<usize>,
}

fn named(error: Error, run: &Run) -> Error {
    crate::refusal::at_edges(error, run.edges.clone())
}

/// The sections of the material that goes away or comes in.
pub(super) fn cuts(tool: &Tool, runs: &[Run], finish: Finish) -> Result<Vec<Cut>> {
    (runs.iter())
        .map(|run| {
            let finish = (run.even).map_or(finish, |radius_mm| Finish::Round { radius_mm });
            let mut cut = (run.corner.cut(finish, tool.near)).map_err(|e| named(e, run))?;
            if run.frame.turned {
                cut.settle(tool.near);
            }
            Ok(cut)
        })
        .collect()
}

/// The tools for runs that do not wait for others.
pub(super) fn tools(
    tool: &Tool,
    runs: &[Run],
    links: &BTreeSet<usize>,
    finish: Finish,
    guard: &mut BudgetGuard,
) -> Result<Vec<Piece>> {
    let cuts = cuts(tool, runs, finish)?;
    strip::apart(runs, &cuts, tool.near)?;
    let tips: BTreeSet<usize> = (runs.iter())
        .flat_map(|r| r.tips)
        .filter(|v| !links.contains(v))
        .collect();
    let mut balls = BTreeMap::new();
    if let Finish::Round { radius_mm } = finish {
        for &v in &tips {
            if let Some(found) = ball::ball(tool, runs, v, radius_mm)? {
                balls.insert(v, found);
            }
        }
    }
    let mut turned = BTreeMap::new();
    for &v in tips.iter().filter(|v| !balls.contains_key(v)) {
        if let Some(found) = tool.turned_corner(runs, &cuts, v)? {
            turned.insert(v, found);
        }
    }
    let mut along = Vec::new();
    for (run, cut) in runs.iter().zip(&cuts) {
        let joined = run.tips.map(|v| links.contains(&v));
        let taken = run.tips.map(|v| {
            let ball = balls.get(&v);
            ball.and_then(|b| b.taken.get(&run.edges[0]))
                .map_or(0., |x| *x)
        });
        let body = tool.build(
            run,
            cut,
            (joined, taken),
            run.tips.map(|v| turned.contains_key(&v)),
            guard,
        );
        along.push(Piece {
            body: body.map_err(|e| named(e, run))?,
            inner: run.corner.inner,
            edges: run.edges.clone(),
        });
    }
    let at = |v: usize| -> Vec<usize> {
        let here = runs.iter().filter(|r| r.tips.contains(&v));
        here.flat_map(|r| r.edges.iter().copied()).collect()
    };
    along.extend(turned.into_iter().map(|(v, (body, inner))| Piece {
        body,
        inner,
        edges: at(v),
    }));
    // A ball comes first: the tools of its edges then end at its flat sides.
    let mut out: Vec<_> = (balls.into_iter())
        .map(|(v, b)| Piece {
            body: b.tool,
            inner: b.inner,
            edges: at(v),
        })
        .collect();
    out.extend(along);
    // Material is added first: a cut then goes through what an inner corner brought.
    out.sort_by_key(|t| !t.inner);
    // Tools of equal shape at different places are different bodies.
    out.iter_mut().for_each(|t| t.body.rebuild_topology_ids());
    Ok(out)
}

pub(super) const JOIN: &str = "The new face could not be joined to the body";

/// The body with one tool put to it.
pub(super) fn joined(out: &Model, piece: &Piece, others: &[Model]) -> Result<Model> {
    let named = |e: Error| crate::refusal::at_edges(e, piece.edges.clone());
    let operation = if piece.inner {
        bodies::hits_none(&piece.body, others).map_err(named)?;
        "union"
    } else {
        "difference"
    };
    boolean_by_faces(out, &piece.body, operation).map_err(|e| {
        if is_cancelled(&e) {
            return e;
        }
        named(refused(format!(
            "{JOIN}; choose a slightly different size or finish the edges one after another ({})",
            e.message
        )))
    })
}
