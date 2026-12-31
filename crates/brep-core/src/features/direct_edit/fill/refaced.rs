//! Take faces out of a body and put one face in each hole that they leave.
use super::*;
use crate::boolean::trimmed_boolean::shells;

/// Take faces out of a body and fill what they leave open.
pub fn reface(
    source: &Model,
    faces: &BTreeSet<usize>,
    options: FillOptions,
    budget: &Budget,
) -> Result<FillReport> {
    source.validate()?;
    if faces.is_empty() || faces.iter().any(|f| *f >= source.faces.len()) {
        return Err(error(SUPPRESS_INVALID, "Choose faces of the body"));
    }
    let gone = |shell: usize| (source.shells[shell].faces.iter()).all(|u| faces.contains(&u.face));
    if source.bodies.iter().any(|b| gone(b.outer_shell)) {
        return Err(unsupported("Nothing holds a face where these faces were"));
    }
    let (mut open, regions) = without(source, faces)?;
    let bodies = std::mem::take(&mut open.bodies);
    open.1.bodies.clear();
    let new: Vec<usize> = regions.keys().copied().collect();
    let mut wanted = Wanted {
        edges: Some(&new),
        loose: true,
        regions: Some(&regions),
        ..Wanted::default()
    };
    let mut report = fill_open(&open, &wanted, options, budget)?;
    if !report.skipped.is_empty() {
        // Not a face in each hole, then perhaps one that goes round what stays between them.
        wanted.round = true;
        let other = fill_open(&open, &wanted, options, budget)?;
        if other.skipped.is_empty() {
            report = other;
        }
    }
    if let Some(left) = report.skipped.first() {
        return Err(unsupported(left.reason.clone()));
    }
    if report.filled.is_empty() && !(0..source.shells.len()).any(gone) {
        return Err(unsupported("Nothing holds a face where these faces were"));
    }
    settle(&mut report.model, &bodies, open.faces.len())?;
    report.model.inherit_topology_ids(&[source]);
    report.model.validate()?;
    if !report.model.bodies.is_empty() {
        crate::solid_audit::audit_solid(&report.model)?;
    }
    let names = &report.model.1.faces[open.faces.len()..];
    for (filled, name) in report.filled.iter_mut().zip(names) {
        filled.face = *name;
    }
    Ok(report)
}

/// The model without some faces, and for each edge that this leaves open the region of
/// connected faces that was there.
fn without(source: &Model, faces: &BTreeSet<usize>) -> Result<(Model, BTreeMap<usize, usize>)> {
    let wires: BTreeSet<usize> = (faces.iter().map(|f| &source.faces[*f]))
        .flat_map(|f| std::iter::once(f.outer).chain(f.holes.iter().copied()))
        .collect();
    let table = use_table(source)?;
    let mut names: BTreeMap<usize, usize> = faces.iter().map(|f| (*f, *f)).collect();
    fn root(names: &BTreeMap<usize, usize>, mut f: usize) -> usize {
        while names[&f] != f {
            f = names[&f];
        }
        f
    }
    let (mut edges, mut border) = (BTreeSet::new(), Vec::new());
    for (edge, uses) in table.iter().enumerate() {
        let own: Vec<usize> = (uses.iter().map(|u| u.face))
            .filter(|f| faces.contains(f))
            .collect();
        for pair in own.windows(2) {
            let [a, b] = [pair[0], pair[1]].map(|f| root(&names, f));
            names.insert(a.max(b), a.min(b));
        }
        if own.len() == uses.len() {
            edges.insert(edge);
        } else if let Some(&face) = own.first()
            && !source.edges[edge].degenerate
        {
            border.push((edge, face));
        }
    }
    let held: BTreeSet<usize> = (source.edges.iter().enumerate())
        .filter(|(i, _)| !edges.contains(i))
        .flat_map(|(_, e)| e.vertices)
        .collect();
    let vertices = (0..source.vertices.len())
        .filter(|v| !held.contains(v))
        .collect();
    let mut open = suppression::compact(source, faces, &wires, &edges, &vertices)?;
    let regions = (border.into_iter())
        .map(|(edge, face)| (edge - edges.range(..edge).count(), root(&names, face)))
        .collect();
    let table = use_table(&open)?;
    for (uses, edge) in table.iter().zip(&open.0.edges) {
        if let ([only], false) = (&uses[..], edge.degenerate) {
            open.0.shells[only.shell].closed = false;
        }
    }
    Ok((open, regions))
}

/// Faces of a shell that hang together by their edges.
fn pieces(
    model: &Model,
    table: &[Vec<crate::healing::edge_sew::Use>],
    shell: usize,
) -> Vec<Vec<usize>> {
    let mut names: BTreeMap<usize, usize> = (model.shells[shell].faces.iter())
        .map(|u| (u.face, u.face))
        .collect();
    loop {
        let mut still = true;
        for uses in table {
            let own = uses.iter().filter(|u| u.shell == shell).map(|u| u.face);
            let own: Vec<usize> = own.collect();
            if let Some(low) = own.iter().map(|f| names[f]).min() {
                for f in own {
                    still &= names.insert(f, low) == Some(low);
                }
            }
        }
        if still {
            break;
        }
    }
    let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (face, name) in names {
        out.entry(name).or_default().push(face);
    }
    out.into_values().collect()
}

/// Which way a closed shell looks: whether it has its material inside.
fn encloses(model: &Model, shell: usize) -> Result<bool> {
    if let Ok(answer) = shells::encloses(model, shell) {
        return Ok(answer);
    }
    let volume = |cavity: bool| {
        let alone = crate::solid_audit::isolated_outward_shell(model, shell, cavity)?;
        crate::analysis::mass_properties(&alone, gaps::VOLUME_SHARE, VOLUME_CELLS)
    };
    match volume(false) {
        Ok(_) => Ok(true),
        Err(first) => volume(true).map(|_| false).map_err(|_| first),
    }
}

/// Give the finished shells to bodies. A shell may have come apart into several: another
/// body or a cavity. Faces from the `first` one on are new.
fn settle(model: &mut Model, bodies: &[brep_topology::Body], first: usize) -> Result<()> {
    let table = use_table(model)?;
    let old = model.shells.clone();
    let mut shells = Vec::new();
    // The new shells of each old one, and whether they were changed.
    let mut now = Vec::new();
    for (i, shell) in old.iter().enumerate() {
        let parts = pieces(model, &table, i);
        let mut own = Vec::new();
        for part in parts {
            let open = (table.iter().zip(&model.edges)).any(|(uses, edge)| {
                !edge.degenerate && uses.len() == 1 && part.contains(&uses[0].face)
            });
            own.push(shells.len());
            shells.push(brep_topology::Shell {
                faces: (shell.faces.iter().filter(|u| part.contains(&u.face)))
                    .cloned()
                    .collect(),
                closed: !open,
            });
        }
        now.push(own);
    }
    model.shells = shells;
    model.1.shells.clear();
    for body in bodies {
        let mut own = Vec::new();
        for (shell, cavity) in std::iter::once((body.outer_shell, false))
            .chain(body.inner_shells.iter().map(|s| (*s, true)))
        {
            let mut turned = cavity;
            for &part in &now[shell] {
                if !model.shells[part].closed {
                    return Err(unsupported("Nothing holds a face where these faces were"));
                }
                let whole = now[shell].len() == 1
                    && model.shells[part].faces.iter().all(|u| u.face < first);
                own.push(part);
                // What stood in a cavity may be a body of its own now.
                turned &= !whole && encloses(model, part)?;
            }
            if turned {
                return Err(unsupported("The new face would turn the cavity inside out"));
            }
        }
        let made = if let [only] = own[..] {
            if !encloses(model, only)? {
                return Err(only_a_hollow());
            }
            vec![brep_topology::Body {
                outer_shell: only,
                inner_shells: Vec::new(),
            }]
        } else {
            shells::bodies(model, &own).map_err(|e| {
                if e.message.contains("outside every body") {
                    only_a_hollow()
                } else {
                    e
                }
            })?
        };
        model.bodies.extend(made);
    }
    Ok(())
}

fn only_a_hollow() -> Error {
    unsupported("Without these faces only a hollow is left, with no body around it")
}
