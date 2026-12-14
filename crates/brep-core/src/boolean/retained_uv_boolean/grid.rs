//! Exact merging of complete neighboring tensor patches. The topology
//! supplies the grid, never a fit or a proximity search. A cyclic row
//! retains two distinct pcurves at its cut. Degenerate pole edges and
//! every trimmed hole stay in the model.
use super::*;
use num_rational::BigRational as Q;
use num_traits::{One, Signed, ToPrimitive, Zero};

mod join;
mod layout;
mod placement;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridJoin {
    /// Source faces in the order of the output cells, U varying fastest.
    pub faces: Vec<usize>,
    pub dimensions: [usize; 2],
    pub closed: [bool; 2],
}

#[derive(Debug, Clone, PartialEq)]
pub struct GridJoinReport {
    pub model: Model,
    pub grids: Vec<GridJoin>,
    pub inserted_knots: usize,
    pub checked_seams: usize,
    /// Upper bound on the transverse jet residual in millimetres per
    /// unit output cell after positive rescaling. Zero means exact.
    pub max_jet_gap_mm: f64,
    pub work_used: u64,
}

struct Budget {
    left: u64,
    insertions: usize,
    joins: usize,
    tolerance: f64,
    gap: f64,
}
impl Budget {
    fn charge(&mut self, cost: u64) -> Result<()> {
        self.left = self
            .left
            .checked_sub(cost)
            .filter(|n| *n > 0)
            .ok_or_else(|| {
                Error::new(
                    "BREP_RESOURCE_LIMIT",
                    "Exact tensor merge work allowance exhausted",
                )
            })?;
        Ok(())
    }
}

// Each pole is a single topological edge. Merge its adjacent UV
// segments only when every control of the complete side is that pole.
fn collapse_pole(m: &Model, s: &Surface, side: usize, edges: &mut Vec<Coedge>) -> Result<()> {
    if !edges.iter().any(|c| m.edges[c.edge].degenerate) {
        return Ok(());
    }
    let edge = edges[0].edge;
    if !edges.iter().all(|c| c.edge == edge) {
        return Err(refused("A collapsed grid side must have one pole identity"));
    }
    let pole = m.vertices[m.edges[edge].vertices[0]].point;
    let n = s.control_points.len();
    let k = s.control_points[0].len();
    let identical = match side {
        0 | 2 => s
            .control_points
            .iter()
            .all(|row| row[if side == 0 { 0 } else { k - 1 }] == pole),
        _ => s.control_points[if side == 1 { n - 1 } else { 0 }]
            .iter()
            .all(|p| p == &pole),
    };
    if !identical {
        return Err(refused(
            "The merged surface does not collapse exactly at its pole",
        ));
    }
    let end = edges[edges.len() - 1].pcurve.control_points[1].clone();
    edges[0].pcurve.control_points[1] = end;
    edges.truncate(1);
    Ok(())
}

fn boundaries(
    source: &Model,
    surface: &Surface,
    patches: &mut [placement::Patch],
    layout: &layout::Layout,
) -> Result<Vec<Vec<Coedge>>> {
    let (cols, rows) = (layout.cols, layout.rows);
    let at = |x: usize, y: usize, side: usize| &patches[y * cols + x].sides[side];
    let mut outer = Vec::new();
    for side in 0..4 {
        let count = if side % 2 == 0 { cols } else { rows };
        let mut edges = (0..count)
            .map(|k| {
                match side {
                    0 => at(k, 0, 0),
                    1 => at(cols - 1, k, 1),
                    2 => at(cols - 1 - k, rows - 1, 2),
                    _ => at(0, rows - 1 - k, 3),
                }
                .clone()
            })
            .collect::<Vec<_>>();
        collapse_pole(source, surface, side, &mut edges)?;
        outer.append(&mut edges);
    }
    let mut rings = vec![outer];
    for p in patches {
        rings.append(&mut p.holes)
    }
    if merge::certify(&rings, 1e-12)? != 0 {
        return Err(refused("Invalid nesting of grid face boundaries"));
    }
    Ok(rings)
}

fn publish(
    result: &mut Model,
    first: usize,
    layout: &layout::Layout,
    surface: Surface,
    rings: Vec<Vec<Coedge>>,
) {
    let outer = result.loops.len();
    result
        .loops
        .extend(rings.into_iter().map(|coedges| Loop { coedges }));
    result.faces[first] = Face {
        surface,
        outer,
        holes: (outer + 1..result.loops.len()).collect(),
    };
    for usage in &mut result.shells[layout.shell].faces {
        if usage.face == first {
            usage.reversed = layout.sense;
        }
    }
}

/// Join 2..=64 selected faces in complete rectangular groups. Adjacent
/// surfaces must be equal-degree after reorientation, with compatible
/// transverse bases after exact knot insertion. The homogeneous boundary
/// rows must be proportional and the common transverse jet relation must
/// hold on the full seam. The work limit bounds the tensor edits. No
/// result is published on partial alignment or failed boundary validation.
pub fn merge_surface_grid_faces(
    source: &Model,
    selected: &[usize],
    max_work: u64,
) -> Result<GridJoinReport> {
    if !(1..=cad_predicates::MAX_WORK).contains(&max_work) {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "Grid merge work must be in 1..=1000000",
        ));
    }
    let chosen = selected.iter().copied().collect::<BTreeSet<_>>();
    if !(2..=64).contains(&selected.len())
        || chosen.len() != selected.len()
        || chosen.iter().any(|i| *i >= source.faces.len())
    {
        return Err(refused("Select 2 to 64 distinct grid faces"));
    }
    validate_staged(source)?;
    let mut budget = Budget {
        left: max_work,
        insertions: 0,
        joins: 0,
        tolerance: source
            .1
            .local_tolerances_mm
            .values()
            .copied()
            .fold(source.tolerance_mm, f64::min),
        gap: 0.,
    };
    let mut uses = 0;
    for &i in &chosen {
        let f = &source.faces[i];
        let s = &f.surface;
        let controls = s.control_points.len() * s.control_points[0].len();
        let n = std::iter::once(f.outer)
            .chain(f.holes.iter().copied())
            .map(|w| source.loops[w].coedges.len())
            .sum::<usize>();
        uses += n;
        budget.charge((controls + n) as u64)?;
        if uses > 1024 || s.weights.iter().flatten().any(|w| *w <= 0.) {
            return Err(refused(
                "Grid requires positive weights and at most 1024 complete coedges",
            ));
        }
    }
    let layouts = layout::recover(source, chosen)?;
    let mut groups = Vec::new();
    let mut removed = BTreeSet::new();
    let mut grids = Vec::new();
    let mut result = source.clone();
    for layout in layouts {
        let mut patches = layout
            .tiles
            .iter()
            .enumerate()
            .map(|(i, tile)| placement::place(source, tile, [i % layout.cols, i / layout.cols]))
            .collect::<Result<Vec<_>>>()?;
        let surface = join::join(&mut patches, &layout, &mut budget)?;
        let rings = boundaries(source, &surface, &mut patches, &layout)?;
        let mut group = layout.tiles.iter().map(|t| t.face).collect::<Vec<_>>();
        grids.push(GridJoin {
            faces: group.clone(),
            dimensions: [layout.cols, layout.rows],
            closed: layout.closed,
        });
        group.sort_unstable();
        publish(&mut result, group[0], &layout, surface, rings);
        removed.extend(group.iter().skip(1).copied());
        groups.push(group);
    }
    let model = merge::finish(source, result, &groups, &removed)?;
    if !source.bodies.is_empty() && source.shells.iter().all(|s| s.closed) {
        for m in [source, &model] {
            if !crate::solid_audit::audit_solid(m)?.ok {
                return Err(refused("Grid edit failed the closed solid audit"));
            }
        }
    }
    Ok(GridJoinReport {
        model,
        grids,
        inserted_knots: budget.insertions,
        checked_seams: budget.joins,
        max_jet_gap_mm: budget.gap,
        work_used: max_work - budget.left,
    })
}
