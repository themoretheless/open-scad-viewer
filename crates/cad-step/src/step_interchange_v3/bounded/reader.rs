//! Part 21 inheritance: a simple instance has the inherited name first.
//! Complex PCURVE/SURFACE_CURVE instances keep it on REPRESENTATION_ITEM.
use super::*;
use nurbs_core::curve_surface_agreement::{Status, verify};
use nurbs_core::editing::exact_projective::certify_pcurve_chart_domain;

pub(super) fn boundary(
    b: &mut DirectBuilder<'_>,
    id: usize,
    basis: usize,
    s: &Surface,
    count: &mut usize,
) -> Result<(Ring, bool)> {
    let (ty, args) = call(b.entities, id)?;
    if !matches!(ty, "BOUNDARY_CURVE" | "OUTER_BOUNDARY_CURVE") {
        return Err(refuse(
            "STEP bounded surface requires boundary curves on one chart",
        ));
    }
    let mut reader = Reader {
        entities: b.entities,
        basis,
        s,
        scale: b.scale,
        angle: b.angle,
        interior: b.interior_point_selectors,
        count,
        remaining: &mut b.remaining_trim_work,
    };
    let mut segments = Vec::new();
    reader.composite(args, false, 0, &mut segments)?;
    Ok((Ring { id, segments }, ty == "OUTER_BOUNDARY_CURVE"))
}

struct Reader<'a> {
    entities: &'a BTreeMap<usize, Entity>,
    basis: usize,
    s: &'a Surface,
    scale: f64,
    angle: f64,
    interior: bool,
    count: &'a mut usize,
    remaining: &'a mut usize,
}

fn own_args<'a>(
    parts: &[(&str, &'a [Value])],
    kinds: &[&str],
    arity: usize,
) -> Result<Option<&'a [Value]>> {
    let mut found = None;
    for &(ty, args) in parts {
        if !kinds.contains(&ty) {
            continue;
        }
        if parts.len() > 1 && args.is_empty() {
            continue;
        }
        let offset = usize::from(parts.len() == 1);
        if args.len() != arity + offset || found.replace(&args[offset..]).is_some() {
            return Err(refuse("Malformed or ambiguous curve-on-surface attributes"));
        }
    }
    Ok(found)
}

impl Reader<'_> {
    fn composite(
        &mut self,
        args: &[Value],
        reverse: bool,
        depth: usize,
        out: &mut Vec<Segment>,
    ) -> Result<()> {
        if depth >= MAX_GRAPH_DEPTH
            || args.len() != 3
            || !matches!(&args[2],Value::Enum(s) if s=="F"||s=="U")
        {
            return Err(refuse("Malformed or self-intersecting STEP boundary"));
        }
        let list = list(&args[1], "STEP boundary segments")?;
        if list.is_empty() || list.len() > MAX_SEGMENTS.saturating_sub(*self.count) {
            return Err(refuse("Empty or excessive STEP boundary segment list"));
        }
        *self.count += list.len();
        debit(self.remaining, list.len())?;
        for k in 0..list.len() {
            let i = if reverse { list.len() - 1 - k } else { k };
            let id = one_ref(&list[i], "STEP boundary segment")?;
            let ("COMPOSITE_CURVE_SEGMENT", [Value::Enum(transition), same, parent]) =
                call(self.entities, id)?
            else {
                return Err(refuse("Expected a STEP COMPOSITE_CURVE_SEGMENT"));
            };
            if !matches!(
                transition.as_str(),
                "CONTINUOUS" | "CONTSAMEGRADIENT" | "CONTSAMEGRADIENTSAMECURVATURE"
            ) && !(depth > 0 && i + 1 == list.len() && transition == "DISCONTINUOUS")
            {
                return Err(refuse("Discontinuous STEP boundary chain"));
            }
            let backwards = reverse ^ !boolean(same, "STEP composite sense")?;
            let parent = one_ref(parent, "STEP segment parent")?;
            let parts = components(self.entities, parent)?;
            if let [("COMPOSITE_CURVE_ON_SURFACE", children)] = parts.as_slice() {
                self.composite(children, backwards, depth + 1, out)?;
            } else {
                let mut segment = self.segment(&parts)?;
                if backwards {
                    segment.uv = segment.uv.reverse()?;
                    segment.xyz = segment.xyz.map(|c| c.reverse()).transpose()?;
                }
                self.check(&segment)?;
                out.push(segment);
            }
        }
        Ok(())
    }

    fn curve(&mut self, id: usize, dim: usize) -> Result<Curve> {
        let scale = if dim == 3 { self.scale } else { 1. };
        let (ty, args) = call(self.entities, id)?;
        if ty == "LINE" {
            return Err(refuse("Untrimmed STEP line does not bound a finite curve"));
        }
        if ty == "POLYLINE" {
            if args.len() != 2 {
                return Err(refuse("STEP boundary POLYLINE argument count"));
            }
            let pts = list(&args[1], "STEP polyline points")?;
            if !(2..=256).contains(&pts.len()) {
                return Err(refuse("STEP boundary POLYLINE length"));
            }
            debit(self.remaining, pts.len())?;
            return Curve::from_polyline(
                pts.iter()
                    .map(|p| {
                        point(
                            self.entities,
                            one_ref(p, "STEP polyline point")?,
                            dim,
                            scale,
                        )
                    })
                    .collect::<Result<_>>()?,
            );
        }
        curve_v5(self.entities, id, dim, scale, self.interior)
    }

    fn pcurve(&mut self, args: &[Value]) -> Result<Curve> {
        if one_ref(&args[0], "STEP boundary basis")? != self.basis {
            return Err(refuse("STEP boundary PCURVE has the wrong support"));
        }
        let rep = one_ref(&args[1], "STEP boundary reference")?;
        let id = chart_units::parameter_item(self.entities, rep)?;
        let uv = self.curve(id, 2)?;
        chart_units::chart(self.entities, self.basis, uv, self.scale, self.angle)
    }

    fn segment(&mut self, parts: &[(&str, &[Value])]) -> Result<Segment> {
        let pc = ["PCURVE", "BOUNDED_PCURVE"];
        let param = own_args(parts, &pc, 2)?;
        let world = own_args(
            parts,
            &["SURFACE_CURVE", "BOUNDED_SURFACE_CURVE", "SEAM_CURVE"],
            3,
        )?;
        let data = match (param, world) {
            (Some(p), None) => {
                return Ok(Segment {
                    uv: self.pcurve(p)?,
                    xyz: None,
                });
            }
            (None, Some(d)) => d,
            _ => return Err(refuse("Expected one bounded STEP curve on surface")),
        };
        let geometry = list(&data[1], "STEP associated geometry")?;
        if !(1..=2).contains(&geometry.len()) {
            return Err(refuse("STEP boundary association count"));
        }
        let mut picked = None;
        for value in geometry {
            let id = one_ref(value, "STEP associated geometry")?;
            if id == self.basis {
                continue;
            }
            let a = components(self.entities, id)?;
            if let Some(p) = own_args(&a, &pc, 2)?
                && one_ref(&p[0], "STEP associated support")? == self.basis
            {
                if picked.is_some() {
                    return Err(refuse("Ambiguous STEP boundary seam charts"));
                }
                picked = Some(self.pcurve(p)?);
            }
        }
        let uv = picked.ok_or_else(|| refuse("STEP boundary has no PCURVE for its support"))?;
        let xyz = self.curve(one_ref(&data[0], "STEP boundary spatial curve")?, 3)?;
        Ok(Segment { uv, xyz: Some(xyz) })
    }

    fn check(&mut self, segment: &Segment) -> Result<()> {
        let (u, v) = domains(self.s);
        debit(self.remaining, segment.uv.control_points.len())?;
        let domain = certify_pcurve_chart_domain(
            &segment.uv,
            [u, v],
            (*self.remaining).min(1_000_000) as u64,
        )?;
        debit(self.remaining, domain.work_used as usize)?;
        if domain.inside != Some(true) {
            return Err(refuse(
                "STEP boundary leaves the chart or cannot be certified",
            ));
        }
        if let Some(xyz) = &segment.xyz {
            let report = verify(
                xyz,
                &segment.uv,
                self.s,
                false,
                DEFAULT_STEP_TOLERANCE_MM,
                (*self.remaining).min(100_000),
            )?;
            debit(self.remaining, report.cells)?;
            if report.status != Status::WithinTolerance {
                return Err(refuse("STEP boundary spatial and UV curves disagree"));
            }
        }
        Ok(())
    }
}
