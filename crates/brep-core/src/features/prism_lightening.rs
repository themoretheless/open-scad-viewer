//! Prismatic lightening on original, trimmed NURBS stock. A cut which
//! cannot fit as a whole never produces a partial wall or a loose pocket.
use crate::prism::*;
use crate::*;
use crate::{analysis::mass_properties, solid_audit::audit_solid};
use planar_geometry::voronoi::generate_lightening_cells;
mod admission;
mod walls;

type Point = [f64; 2];
type Bounds = [Point; 2];
#[derive(Clone, Debug)]
pub struct LighteningPlan {
    /// Coordinate 0, 1 or 2. The profile uses (Y,Z), (Z,X) or (X,Y).
    pub axis: usize,
    pub pattern: String,
    pub cell_mm: f64,
    pub rib_mm: f64,
    pub rim_mm: f64,
    pub bottom_mm: f64,
    pub top_mm: f64,
    pub seed: i64,
    pub jitter: f64,
    pub line_width_mm: f64,
    pub perimeters: usize,
}
pub struct LighteningResult {
    pub model: Model,
    pub cut_count: usize,
    pub skipped: usize,
    pub through: bool,
    pub closed_cavities: usize,
    pub depth_mm: f64,
    pub removed_mm3: f64,
    pub volume_before_mm3: f64,
    pub volume_after_mm3: f64,
    pub added_area_mm2: f64,
    pub caps: [usize; 2],
}

fn reject(why: &str) -> Error {
    Error::new("BREP_PRISM_LIGHTENING_REFUSED", why)
}

fn placement(axis: usize, inverse: bool) -> [[f64; 4]; 4] {
    let mut matrix = [[0.; 4]; 4];
    for i in 0..3 {
        let j = (axis + 1 + i) % 3;
        if inverse {
            matrix[j][i] = 1.;
        } else {
            matrix[i][j] = 1.;
        }
    }
    matrix[3][3] = 1.;
    matrix
}

fn hull(points: impl IntoIterator<Item = Point>) -> Bounds {
    let mut b = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for p in points {
        for k in 0..2 {
            b[0][k] = b[0][k].min(p[k]);
            b[1][k] = b[1][k].max(p[k]);
        }
    }
    b
}

/// Make through cuts, blind pockets or sealed voids. The profile and all
/// source-side ruling proofs precede the topological edit. Planar faces
/// remain in their original parameter domains, even on rotated cap charts.
pub fn lighten(source: &Model, plan: &LighteningPlan) -> Result<LighteningResult> {
    plan.validate()?;
    if source.bodies.len() != 1 || source.shells.len() != 1 {
        return Err(reject(
            "Use one closed prismatic stock without enclosed cavities",
        ));
    }
    audit_solid(source)?;
    let mut m = if plan.axis == 2 {
        source.clone()
    } else {
        crate::transform::affine(source, placement(plan.axis, false))?
    };
    let tol = m.tolerance_mm.max(TOLERANCE);
    let p = recognize(&m)?
        .ok_or_else(|| reject("The selected direction must follow an exact prismatic extrusion"))?;
    let low = p.z_min + plan.bottom_mm;
    let high = p.z_max - plan.top_mm;
    let depth = high - low;
    if depth <= tol * 8.
        || [plan.bottom_mm, plan.top_mm]
            .iter()
            .any(|&s| s > 0. && s <= 8. * tol)
    {
        return Err(reject(
            "Leave a positive cut depth and resolvable end skins",
        ));
    }
    let bounds = hull(
        p.loops
            .iter()
            .flatten()
            .flat_map(|c| c.control_points.iter().map(|q| [q[0], q[1]])),
    );
    let min = bounds[0].map(|x| x + plan.rim_mm);
    let max = bounds[1].map(|x| x - plan.rim_mm);
    if (0..2).any(|i| max[i] - min[i] <= plan.rib_mm) {
        return Err(reject("The rim and rib consume the available profile"));
    }
    let candidates = generate_lightening_cells(
        min,
        max,
        &plan.pattern,
        plan.cell_mm,
        plan.rib_mm,
        plan.seed as f64,
        plan.jitter,
    )
    .map_err(|e| reject(&e.message))?;
    let count = candidates.len();
    let cells = admission::retain(&p, plan, candidates, tol)?;
    let sealed = plan.bottom_mm > 0. && plan.top_mm > 0.;
    let through = plan.bottom_mm == 0. && plan.top_mm == 0.;
    let skins = usize::from(plan.bottom_mm > 0.) + usize::from(plan.top_mm > 0.);
    let new_faces = cells
        .iter()
        .map(|cell| cell.points.len() + skins)
        .sum::<usize>();
    if m.faces.len() + new_faces > 256 {
        return Err(reject(
            "Lightening exceeds the 256 face solid audit budget. Increase the cell size",
        ));
    }
    let caps = walls::caps(&m, &p)?;
    let mut removed = 0.;
    let mut added = 0.;
    for cell in &cells {
        removed += depth * cell.area;
        added += cell.perimeter * depth + 2. * (skins as f64 - 1.) * cell.area;
        walls::cut(
            &mut m,
            cell,
            caps,
            [low, high],
            [plan.bottom_mm > 0., plan.top_mm > 0.],
        )?;
    }
    m.rebuild_topology_ids();
    if plan.axis != 2 {
        m = crate::transform::affine(&m, placement(plan.axis, true))?;
    }
    m.inherit_topology_ids(&[source]);
    audit_solid(&m)?;
    let a = mass_properties(source, 1e-8, 2_000_000)?;
    let b = mass_properties(&m, 1e-8, 2_000_000)?;
    let expected = a.signed_volume_mm3 - removed;
    let area = a.surface_area_mm2 + added;
    if !(b.signed_volume_mm3 > 0.
        && removed > 0.
        && expected > 0.
        && (expected - b.signed_volume_mm3).abs() <= 1e-7 * a.signed_volume_mm3.max(1.)
        && (area - b.surface_area_mm2).abs() <= 1e-7 * area.max(1.))
    {
        return Err(reject(
            "Retained volume or area disagrees with the prismatic cut integral",
        ));
    }
    Ok(LighteningResult {
        model: m,
        cut_count: cells.len(),
        skipped: count - cells.len(),
        through,
        closed_cavities: if sealed { cells.len() } else { 0 },
        depth_mm: depth,
        removed_mm3: removed,
        volume_before_mm3: a.signed_volume_mm3,
        volume_after_mm3: b.signed_volume_mm3,
        added_area_mm2: added,
        caps: caps.map(|c| c.0),
    })
}
