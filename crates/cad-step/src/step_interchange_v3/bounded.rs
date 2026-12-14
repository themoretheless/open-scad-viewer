//! ISO 10303-42 curve_bounded_surface. Keep the basis and the ordered
//! parameter curves. A boundary may consist solely of PCURVEs. A supplied
//! 3D curve is additional evidence, never a substitute for the UV domain.
use super::*;
use nurbs_core::trim_region_audit::nesting;
mod agreement;
mod reader;
mod sheet;

const EPS_UV: f64 = 1e-9;
const MAX_SEGMENTS: usize = 4096;
pub(super) const REPRESENTATION: &str = "GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION";
pub(super) fn item(ty: &str) -> bool {
    matches!(ty, "CURVE_BOUNDED_SURFACE" | "GEOMETRIC_SET")
}

pub(super) struct Spec {
    pub basis: usize,
    implicit: bool,
    pub boundaries: BTreeSet<usize>,
    pub typed: bool,
}

pub(super) fn read(entities: &BTreeMap<usize, Entity>, id: usize) -> Result<Option<Spec>> {
    let (ty, args) = call(entities, id)?;
    if ty != "CURVE_BOUNDED_SURFACE" {
        return Ok(None);
    }
    if args.len() != 4 {
        return Err(refuse("CURVE_BOUNDED_SURFACE argument count mismatch"));
    }
    let implicit = boolean(&args[3], "CURVE_BOUNDED_SURFACE implicit_outer")?;
    let basis = one_ref(&args[1], "CURVE_BOUNDED_SURFACE basis")?;
    let mut boundaries = BTreeSet::new();
    let mut typed = false;
    for b in list(&args[2], "CURVE_BOUNDED_SURFACE boundaries")? {
        let b = one_ref(b, "CURVE_BOUNDED_SURFACE boundary")?;
        if !boundaries.insert(b) {
            return Err(refuse("CURVE_BOUNDED_SURFACE has duplicate boundaries"));
        }
        typed |= components(entities, b)?.iter().any(|(name, _)| {
            matches!(
                *name,
                "OUTER_BOUNDARY_CURVE"
                    | "BOUNDARY_CURVE"
                    | "DEGENERATE_PCURVE"
                    | "EVALUATED_DEGENERATE_PCURVE"
            )
        });
    }
    if boundaries.is_empty() {
        return Err(refuse("CURVE_BOUNDED_SURFACE has no boundaries"));
    }
    if boundaries.len() > 128 {
        return Err(refuse("Too many STEP surface boundaries"));
    }
    Ok(Some(Spec {
        basis,
        implicit,
        boundaries,
        typed,
    }))
}

struct Segment {
    uv: Curve,
    xyz: Option<Curve>,
}
struct Ring {
    id: usize,
    segments: Vec<Segment>,
}
struct Domain {
    outer: Ring,
    holes: Vec<Ring>,
}

fn debit(remaining: &mut usize, amount: usize) -> Result<()> {
    *remaining = remaining
        .checked_sub(amount.max(1))
        .ok_or_else(|| refuse("STEP bounded surface work limit"))?;
    Ok(())
}

fn domains(s: &Surface) -> ([f64; 2], [f64; 2]) {
    (
        [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
        [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
    )
}

fn natural(id: usize, surface: &Surface) -> Result<Ring> {
    if surface.periodic_u || surface.periodic_v {
        return Err(refuse(
            "Implicit outer needs a finite nonperiodic STEP chart",
        ));
    }
    let ([u, v], [s, t]) = domains(surface);
    let corners = [[u, s], [v, s], [v, t], [u, t]];
    let segments = (0..4)
        .map(|i| {
            Ok(Segment {
                uv: Curve::from_polyline(vec![corners[i].to_vec(), corners[(i + 1) % 4].to_vec()])?,
                xyz: None,
            })
        })
        .collect::<Result<_>>()?;
    Ok(Ring { id, segments })
}

impl DirectBuilder<'_> {
    fn bounded_domain(&mut self, spec: &Spec, surface: &Surface) -> Result<Domain> {
        let mut rings = Vec::new();
        let mut designated = None;
        if spec.implicit {
            let parts = components(self.entities, spec.basis)?;
            if !parts.iter().any(|(name, _)| {
                matches!(
                    *name,
                    "B_SPLINE_SURFACE_WITH_KNOTS"
                        | "B_SPLINE_SURFACE"
                        | "BEZIER_SURFACE"
                        | "UNIFORM_SURFACE"
                        | "QUASI_UNIFORM_SURFACE"
                )
            }) {
                return Err(refuse(
                    "Implicit outer requires a bounded STEP basis surface",
                ));
            }
            designated = Some(0);
            rings.push(natural(spec.basis, surface)?);
        }
        let mut count = 0usize;
        for &id in &spec.boundaries {
            let (ring, outer) = reader::boundary(self, id, spec.basis, surface, &mut count)?;
            if outer && designated.replace(rings.len()).is_some() {
                return Err(refuse("Ambiguous explicit or implicit STEP outer boundary"));
            }
            rings.push(ring);
        }
        let mut wires = Vec::new();
        for ring in &rings {
            let mut curves = ring
                .segments
                .iter()
                .map(|s| s.uv.clone())
                .collect::<Vec<_>>();
            if let [curve] = curves.as_slice() {
                let proof = crate::bounded_wires::split_closed(curve, self.remaining_trim_work)?;
                debit(&mut self.remaining_trim_work, proof.work_used as usize)?;
                curves = proof
                    .pieces
                    .ok_or_else(|| refuse("Uncertified single-curve STEP boundary"))?;
            }
            wires.push(curves);
        }
        let cap = self.remaining_trim_work / 3;
        if cap == 0 {
            return Err(refuse("STEP bounded surface work limit"));
        }
        let shape = nesting::build(
            &wires,
            EPS_UV,
            nesting::Limits {
                pairs: cap.min(100000),
                cells: cap.min(100000),
                domain_cells: cap.min(1000000),
                ..Default::default()
            },
        )?;
        let proof = shape.proof();
        debit(
            &mut self.remaining_trim_work,
            proof.pairs + proof.cells + proof.domain_cells,
        )?;
        let [part] = shape.components() else {
            return Err(refuse("STEP bounded surface requires a connected domain"));
        };
        if designated.is_some_and(|i| i != part.outer)
            || shape.nodes().iter().any(|n| n.reversed)
            || part.holes.len() + 1 != rings.len()
        {
            return Err(refuse(
                "STEP outer boundary or directed material side disagrees with nesting",
            ));
        }
        let outer = rings.remove(part.outer);
        Ok(Domain {
            outer,
            holes: rings,
        })
    }
}

/// Admit only complete sets of supported surfaces. Skipping an item of
/// mixed type here would silently change the selected product.
pub(super) fn surfaces(entities: &BTreeMap<usize, Entity>, id: usize) -> Result<Vec<usize>> {
    let (ty, args) = call(entities, id)?;
    if ty == "CURVE_BOUNDED_SURFACE" {
        return Ok(vec![id]);
    }
    let [_, Value::List(members)] = args else {
        return Err(refuse("Malformed STEP surface set"));
    };
    if ty != "GEOMETRIC_SET" || members.is_empty() || members.len() > 256 {
        return Err(refuse("Invalid STEP geometric set"));
    }
    let mut seen = BTreeSet::new();
    members
        .iter()
        .map(|v| {
            let key = one_ref(v, "STEP geometric set member")?;
            if !seen.insert(key) || call(entities, key)?.0 != "CURVE_BOUNDED_SURFACE" {
                return Err(refuse(
                    "STEP geometric set requires distinct bounded surfaces",
                ));
            }
            Ok(key)
        })
        .collect()
}
