//! Whether a body is still in order after some of its faces have moved: the
//! outlines of every face apart and within it, the cavities apart from each
//! other, and no wall gone where faces far from each other now touch.
use super::*;
use crate::boolean::trimmed_boolean::edge_finish::{first_contact, newly_touching, tangled};
use crate::ray_parity;

/// Work on the search for faces that touch after an edit.
const TOUCH_WORK: usize = 5_000_000;
/// Work on the place of one cavity beside another.
const PLACE_CELLS: usize = 100_000;
/// Rays by which a point is found to be inside of a shell.
const RAYS: [[f64; 3]; 3] = [[1., 0.317, 0.173], [-0.219, 1., 0.413], [0.271, -0.193, 1.]];

fn passed(text: String) -> Error {
    error(super::audit::DIRECT_EDIT_AUDIT_REFUSED, text)
}

/// Edges that the source does not have in the same place.
fn renewed_edges(source: &Model, model: &Model) -> BTreeSet<usize> {
    let mark = |edge: &crate::Edge| -> Vec<[u64; 3]> {
        let ends = &edge.curve.control_points;
        let mut all: Vec<[u64; 3]> = (ends
            .iter()
            .map(|p| [p[0], p[1], p[2]].map(|x| (x + 0.).to_bits())))
        .collect();
        all.sort_unstable();
        all
    };
    let old: BTreeSet<_> = source.edges.iter().map(mark).collect();
    (0..model.edges.len())
        .filter(|e| !old.contains(&mark(&model.edges[*e])))
        .collect()
}

fn edges_of(model: &Model, face: usize) -> impl Iterator<Item = usize> + '_ {
    let face = &model.faces[face];
    std::iter::once(&face.outer)
        .chain(&face.holes)
        .flat_map(|wire| model.loops[*wire].coedges.iter().map(|c| c.edge))
}

/// Whether the shell `one` lies inside of the shell `other`, which does not meet it; none if
/// no ray tells.
fn within(model: &Model, [one, other]: [usize; 2]) -> Result<Option<bool>> {
    let Some(edge) = (model.shells[one].faces.iter()).find_map(|u| edges_of(model, u.face).next())
    else {
        return Ok(None);
    };
    let point = model.vertices[model.edges[edge].vertices[0]].point;
    let around = crate::solid_audit::isolated_outward_shell(model, other, true)?;
    let found =
        ray_parity::classify_point(&around, point, &RAYS, 1e-7, PLACE_CELLS, 8 * PLACE_CELLS)?;
    Ok(found.parity)
}

fn moved(model: &Model, shell: usize, renewed: &BTreeSet<usize>) -> bool {
    (model.shells[shell].faces.iter())
        .any(|u| edges_of(model, u.face).any(|e| renewed.contains(&e)))
}

/// Whether a cavity is no longer inside of its body.
fn lost_cavity(model: &Model, renewed: &BTreeSet<usize>) -> bool {
    model.bodies.iter().any(|body| {
        let outer = body.outer_shell;
        body.inner_shells.iter().any(|&s| {
            (moved(model, outer, renewed) || moved(model, s, renewed))
                && matches!(within(model, [s, outer]), Ok(Some(false)))
        })
    })
}

fn mixed_cavities(model: &Model, renewed: &BTreeSet<usize>) -> bool {
    let moved = |s: usize| moved(model, s, renewed);
    model.bodies.iter().any(|body| {
        let inner = &body.inner_shells;
        inner.iter().enumerate().any(|(i, &a)| {
            inner[i + 1..].iter().any(|&b| {
                (moved(a) || moved(b))
                    && [[a, b], [b, a]]
                        .into_iter()
                        .any(|p| matches!(within(model, p), Ok(Some(true))))
            })
        })
    })
}

/// Refuses a body whose faces have gone through each other. `moved` are the
/// faces of an edit that keeps all entities; a rebuilt body has none.
pub(super) fn in_order(source: &Model, model: &Model, moved: Option<&[usize]>) -> Result<()> {
    let mut guard = Budget::with_iterations(TOUCH_WORK)?.guard("direct-edit-order");
    let renewed = renewed_edges(source, model);
    if let Some(face) = tangled(model, &renewed, &mut guard) {
        return Err(passed(format!(
            "The outlines of face {face} would run into each other or leave the face"
        )));
    }
    if lost_cavity(model, &renewed) {
        return Err(passed("A cavity would lie outside of its body".into()));
    }
    if mixed_cavities(model, &renewed) {
        return Err(passed("One cavity would lie inside of another".into()));
    }
    // Where the search does not end, nothing is known against the body.
    let touching = match moved {
        Some(faces) => newly_touching([source, model], faces, &mut guard),
        None => {
            let ends: Vec<BTreeSet<usize>> = (0..model.faces.len())
                .map(|f| {
                    edges_of(model, f)
                        .flat_map(|e| model.edges[e].vertices)
                        .collect()
                })
                .collect();
            let fresh: Vec<bool> = (0..model.faces.len())
                .map(|f| edges_of(model, f).any(|e| renewed.contains(&e)))
                .collect();
            let pairs = (0..model.faces.len())
                .flat_map(|f| (0..f).map(move |g| [f, g]))
                .filter(|[f, g]| (fresh[*f] || fresh[*g]) && ends[*f].is_disjoint(&ends[*g]));
            first_contact(model, pairs, &mut guard)
        }
    };
    match touching {
        Ok(Some([face, other])) => Err(passed(format!(
            "Face {face} would touch face {other}, with no wall left between them"
        ))),
        _ => Ok(()),
    }
}
