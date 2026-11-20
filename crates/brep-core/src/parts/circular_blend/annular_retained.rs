//! Open three-face proposal. Full-rail agreement on the saved support charts
//! remains a separate geometric admission from sharing the two 3D edges.
use super::*;
use nurbs_core::surface::Axis;

fn line(a: Vec<f64>, b: Vec<f64>) -> Curve {
    Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a, b],
        weights: vec![1.; 2],
        periodic: false,
    }
}

fn retained(
    source: &Surface,
    rail: Curve,
    levels: [f64; 2],
    wall: bool,
    tolerance: f64,
) -> Result<crate::Model> {
    source.validate()?;
    if source.periodic_u
        || source.periodic_v
        || source.degree_v != 1
        || source.knots_v != [0., 0., 1., 1.]
        || source.knots_u[source.degree_u] != 0.
        || source.knots_u[source.control_points.len()] != 1.
        || !levels.iter().all(|v| *v > 0. && *v < 1.)
    {
        return Err(invalid(
            "Expected an open ruled sector and interior contact levels",
        ));
    }
    let outer = f64::from(u8::from(wall));
    let original = source.iso(Axis::V, outer)?;
    let trace = Curve {
        degree: 5,
        knots: [vec![0.; 6], vec![1.; 6]].concat(),
        control_points: (0..6).map(|j| vec![j as f64 / 5., levels[j / 3]]).collect(),
        weights: vec![1.; 6],
        periodic: false,
    };
    let rim = line(vec![0., outer], vec![1., outer]);
    let (bottom, bottom_uv, top, top_uv) = if wall {
        (rail, trace, original, rim)
    } else {
        (original, rim, rail, trace)
    };
    let end = |c: &Curve| c.control_points.last().unwrap().clone();
    let start = |c: &Curve| c.control_points[0].clone();
    let sides = [
        (bottom.clone(), bottom_uv.clone()),
        (
            line(end(&bottom), end(&top)),
            line(end(&bottom_uv), end(&top_uv)),
        ),
        (top.reverse()?, top_uv.reverse()?),
        (
            line(start(&top), start(&bottom)),
            line(start(&top_uv), start(&bottom_uv)),
        ),
    ];
    open_face(
        source.clone(),
        sides.map(|(curve, pcurve)| CircularBlendBoundary {
            curve,
            pcurve,
            collapsed_pole: None,
        }),
        tolerance,
    )
}

/// Trim original ruled cap and wall sectors with the two quintic contact laws
/// and sew their common rails to the bridge. Returns an open proposal only.
pub fn annular_retained_region(
    middle: &Surface,
    sources: [&Surface; 2],
    levels: [[f64; 2]; 2],
    tolerance: f64,
) -> Result<crate::Model> {
    annular_retained_strip(
        &[AnnularSector {
            panel: middle,
            sources,
            levels,
        }],
        tolerance,
    )
}

pub struct AnnularSector<'a> {
    pub panel: &'a Surface,
    pub sources: [&'a Surface; 2],
    pub levels: [[f64; 2]; 2],
}

/// Sew an ordered open strip, requiring both longitudinal rails and every
/// transverse section to use the same authored 3D edge on adjacent faces.
pub fn annular_retained_strip(
    sectors: &[AnnularSector<'_>],
    tolerance: f64,
) -> Result<crate::Model> {
    assemble_annular_strip(sectors, tolerance, false)
}

/// Add the bottom and bore wall to each angular sector. Only the two
/// transverse end loops remain open, for attachment to the rest of the ring.
pub fn annular_sector_shell(sectors: &[AnnularSector<'_>], tolerance: f64) -> Result<crate::Model> {
    assemble_annular_strip(sectors, tolerance, true)
}

fn ruled_sector(a: &Curve, b: &Curve, tolerance: f64) -> Result<crate::Model> {
    if a.degree != b.degree
        || a.knots != b.knots
        || a.weights != b.weights
        || a.periodic
        || b.periodic
    {
        return Err(invalid(
            "Annular sector rails require a common angular basis",
        ));
    }
    let s = Surface {
        degree_u: a.degree,
        knots_u: a.knots.clone(),
        degree_v: 1,
        knots_v: vec![0., 0., 1., 1.],
        control_points: a
            .control_points
            .iter()
            .zip(&b.control_points)
            .map(|(p, q)| vec![p.clone(), q.clone()])
            .collect(),
        weights: a.weights.iter().map(|w| vec![*w, *w]).collect(),
        periodic_u: false,
        periodic_v: false,
    };
    crate::feature_ops::freeform::sheet(&s, tolerance)
}

fn assemble_annular_strip(
    sectors: &[AnnularSector<'_>],
    tolerance: f64,
    with_base: bool,
) -> Result<crate::Model> {
    let stride = if with_base { 5 } else { 3 };
    if sectors.is_empty() {
        return Err(invalid("Missing annular sectors"));
    }
    let mut sheets = Vec::new();
    for sector in sectors {
        let sheet = crate::feature_ops::freeform::sheet(sector.panel, tolerance)?;
        let cap = retained(
            sector.sources[0],
            sheet.edges[0].curve.clone(),
            sector.levels[0],
            false,
            tolerance,
        )?;
        let wall = retained(
            sector.sources[1],
            sheet.edges[2].curve.reverse()?,
            sector.levels[1],
            true,
            tolerance,
        )?;
        sheets.extend([(sheet, false), (cap, false), (wall, false)]);
        if with_base {
            let inner = sector.sources[0].iso(Axis::V, 0.)?;
            let outer_bottom = sector.sources[1].iso(Axis::V, 1.)?;
            let z = outer_bottom.control_points[0][2];
            if outer_bottom.control_points.iter().any(|p| p[2] != z)
                || inner.control_points.iter().any(|p| p[2] <= z)
            {
                return Err(invalid(
                    "Annular base needs a planar bottom below the inner rim",
                ));
            }
            let mut inner_bottom = inner.clone();
            for point in &mut inner_bottom.control_points {
                point[2] = z;
            }
            sheets.push((
                ruled_sector(&outer_bottom, &inner_bottom, tolerance)?,
                false,
            ));
            sheets.push((ruled_sector(&inner_bottom, &inner, tolerance)?, false));
        }
    }
    let strip = assemble_support_sheets(sheets)?;
    let edge_at =
        |face: usize, side: usize| strip.loops[strip.faces[face].outer].coedges[side].edge;
    for i in 0..sectors.len() {
        let face = stride * i;
        if edge_at(face, 0) != edge_at(face + 1, 2)
            || edge_at(face, 2) != edge_at(face + 2, 0)
            || (with_base
                && (edge_at(face + 2, 2) != edge_at(face + 3, 0)
                    || edge_at(face + 3, 2) != edge_at(face + 4, 0)
                    || edge_at(face + 4, 2) != edge_at(face + 1, 0)))
            || (i > 0 && (0..stride).any(|j| edge_at(face - stride + j, 1) != edge_at(face + j, 3)))
        {
            return Err(invalid("Missing shared annular rail or transverse section"));
        }
    }
    if strip.validate()?.boundary_edge_count != if with_base { 10 } else { 2 * sectors.len() + 6 } {
        return Err(invalid("Unexpected annular strip perimeter"));
    }
    Ok(strip)
}
