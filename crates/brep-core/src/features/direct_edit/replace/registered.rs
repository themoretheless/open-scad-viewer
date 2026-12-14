//! Replace a rotational wall without sliding any of its incident edges.
//! Fit only proposes a carrier. Require the requested surface to represent
//! precisely that map under a signed normalized UV permutation. Independently
//! certify the resulting 3D lift of every authored boundary, including holes.
use super::*;
use crate::{Coedge, boundary_agreement, watertight};
use nurbs_core::{
    analysis::analytic_recognition::AnalyticPrimitive,
    curve_surface_agreement::Status,
    editing::rotational_reduction::{UNSUPPORTED, reduce_revolved_surface},
    periodic_trim::wrapped_surface_parameters,
    surface_injectivity::{UvEquivalence, certify_chart, compare_parameterizations},
};

fn unsupported(message: &str) -> Error {
    error(REPLACE_UNSUPPORTED, message)
}

pub(super) fn replace(
    source: &Model,
    face: usize,
    target: &Surface,
    budget: &Budget,
    guard: &mut BudgetGuard,
) -> Result<Option<Replacement>> {
    let original = &source.faces[face].surface;
    if target.degree_u.max(target.degree_v) < 2 || original.degree_u.max(original.degree_v) < 2 {
        return Ok(None);
    }
    // An explicit replacement may intentionally reshape the interior. Only
    // the retained 3D boundary has a displacement limit, the model tolerance.
    let fit =
        match reduce_revolved_surface(original, f64::MAX, source.tolerance_mm.min(1e-7), budget) {
            Ok(fit) => fit,
            Err(e) if e.code == UNSUPPORTED => return Ok(None),
            Err(e) => return Err(e),
        };
    let target_kind = match fit.recognition.primitive {
        AnalyticPrimitive::Cylinder { .. } => "cylinder",
        AnalyticPrimitive::Cone { .. } => "cone",
        _ => return Ok(None),
    };
    guard.check()?;
    let Some(map) = compare_parameterizations(&fit.surface, target, 200_000, 1_000_000)?.mapping
    else {
        return Ok(None);
    };
    guard.check()?;
    if !certify_chart(&fit.surface, 10_000)?.proven {
        return Ok(None);
    }
    apply(source, face, target, map, target_kind, false, guard).map(Some)
}

pub(super) fn rechart(
    source: &Model,
    face: usize,
    options: RechartOptions,
    guard: &mut BudgetGuard,
) -> Result<Replacement> {
    let original = &source.faces[face].surface;
    let swapped;
    let base = if options.transpose {
        swapped = nurbs_core::surface_edit::transpose(original)?;
        &swapped
    } else {
        original
    };
    let map_surface = nurbs_core::editing::exact_projective::affine_surface_clock(
        base,
        options.endpoints,
        1_000_000,
    )?;
    let target = map_surface.geometry.ok_or_else(|| {
        error(
            REPLACE_UNSUPPORTED,
            format!(
                "Exact affine UV knot mapping failed: {:?}",
                map_surface.refusal
            ),
        )
    })?;
    // UvEquivalence stores the reversals on the *input* axes.
    let mut reverse = options.endpoints.map(|[x, y]| x > y);
    if options.transpose {
        reverse.swap(0, 1);
    }
    let map = UvEquivalence {
        transpose: options.transpose,
        reverse_u: reverse[0],
        reverse_v: reverse[1],
        opposite_normals: options.transpose ^ reverse[0] ^ reverse[1],
    };
    apply(
        source,
        face,
        &target,
        map,
        "rechart",
        options.require_exact_uv,
        guard,
    )
}

fn apply(
    source: &Model,
    face: usize,
    target: &Surface,
    map: UvEquivalence,
    target_kind: &'static str,
    exact_uv: bool,
    guard: &mut BudgetGuard,
) -> Result<Replacement> {
    let original = &source.faces[face].surface;
    let mut staged = source.clone();
    let mut rounded = 0;
    staged.faces[face].surface = target.clone();
    let f = &source.faces[face];
    let mut tally = PcurveTally {
        recomputed: 0,
        rounded_uv_poles: None,
        correspondences: Vec::new(),
        max_residual: 0.,
    };
    let sampler = SurfaceRefSampler::new(target)?;
    for &wire in std::iter::once(&f.outer).chain(&f.holes) {
        let uses = &mut staged.loops[wire].coedges;
        for c in uses.iter_mut() {
            guard.tick()?;
            *c = transfer(c, original, target, map, guard, &mut rounded)?;
            if exact_uv && rounded != 0 {
                return Err(unsupported(
                    "Exact UV transfer requires representable trim control points",
                ));
            }
        }
        if map.opposite_normals {
            uses.reverse();
        }
        for slot in 0..uses.len() {
            guard.tick()?;
            let record = certificate(&staged, face, wire, slot, &sampler)?;
            tally.max_residual = tally.max_residual.max(record.max_residual_mm);
            tally.correspondences.push(record);
            tally.recomputed += 1;
        }
    }
    if map.opposite_normals {
        for entry in staged
            .shells
            .iter_mut()
            .flat_map(|s| &mut s.faces)
            .filter(|u| u.face == face)
        {
            entry.reversed = !entry.reversed;
        }
    }
    guard.check()?;
    if watertight::inspect(&staged, 200_000)?.status != watertight::Closure::WithinTolerance {
        return Err(unsupported(
            "Replaced wall did not preserve complete shell closure",
        ));
    }
    tally.rounded_uv_poles = Some(rounded);
    Ok(Replacement {
        staged,
        target_kind,
        retrimmed_vertices: 0,
        reauthored_edges: 0,
        tally,
    })
}

fn exact_image(
    old: &Surface,
    new: &Surface,
    map: UvEquivalence,
    src: &[f64],
    dst: [f64; 2],
) -> Result<bool> {
    use num_rational::BigRational as Q;
    let domains = |s: &Surface| {
        [
            knot_domain(&s.knots_u, s.degree_u),
            knot_domain(&s.knots_v, s.degree_v),
        ]
    };
    let q = |x| Q::from_float(x).ok_or_else(|| unsupported("Non-finite UV clock"));
    for (i, rev) in [map.reverse_u, map.reverse_v].into_iter().enumerate() {
        let j = i ^ usize::from(map.transpose);
        let [a, b] = domains(old)[i];
        let [x, y] = domains(new)[j];
        let [c, d] = if rev { [y, x] } else { [x, y] };
        if (src[i] == a && dst[j] == c)
            || (src[i] == b && dst[j] == d)
            || (a == c && b == d && src[i] == dst[j])
        {
            continue;
        }
        if (q(dst[j])? - q(c)?) * (q(b)? - q(a)?) != (q(src[i])? - q(a)?) * (q(d)? - q(c)?) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn transfer(
    c: &Coedge,
    old: &Surface,
    new: &Surface,
    map: UvEquivalence,
    guard: &mut BudgetGuard,
    rounded: &mut usize,
) -> Result<Coedge> {
    let mut p = c.pcurve.clone();
    for point in &mut p.control_points {
        guard.tick()?;
        let uv = map.first_to_second(old, new, [point[0], point[1]]);
        if !uv.iter().all(|x| x.is_finite()) {
            return Err(unsupported(
                "Cannot represent the target pcurve in its UV domain",
            ));
        }
        if !exact_image(old, new, map, point, uv)? {
            *rounded += 1;
        }
        point.copy_from_slice(&uv);
    }
    // Reflect knots about zero so even a widely translated clock is reversed
    // exactly. Partial diagnostic windows must reverse along with the curve.
    if map.opposite_normals {
        p.control_points.reverse();
        p.weights.reverse();
        p.knots.reverse();
        for x in &mut p.knots {
            *x = -*x;
        }
    }
    p.validate()?;
    let result = Coedge::new(c.edge, c.reversed ^ map.opposite_normals, p);
    if let Some(mut trim) = c.trim() {
        if map.opposite_normals {
            let [a, b] = trim.pcurve_parameter;
            trim.pcurve_parameter = [-b, -a];
        }
        trim.periodic_lift =
            boundary_agreement::periodic_lifts(new, &result.pcurve, trim.pcurve_parameter)?;
        result.with_trim(trim)
    } else {
        Ok(result)
    }
}

fn certificate(
    m: &Model,
    face: usize,
    wire: usize,
    slot: usize,
    s: &SurfaceRefSampler<'_>,
) -> Result<EdgeCorrespondenceCertificate> {
    let (status, cells) =
        boundary_agreement::verify_authored_use(m, face, wire, slot, AGREEMENT_CELLS)?;
    if status != Status::WithinTolerance {
        return Err(unsupported(
            "Transferred pcurve failed continuous boundary agreement",
        ));
    }
    let c = &m.loops[wire].coedges[slot];
    let point = m.coedge_uv_sampler(c)?;
    let edge = CurveSampler::new(&m.edges[c.edge].curve)?;
    let mut max_residual_mm = 0f64;
    for i in 0..=RESIDUAL_SAMPLES {
        let t = i as f64 / RESIDUAL_SAMPLES as f64;
        let [u, v] = wrapped_surface_parameters(&m.faces[face].surface, point(t)?)?;
        let q = edge.point_at_fraction3(if c.reversed { 1. - t } else { t })?;
        max_residual_mm = max_residual_mm.max(dist(s.point(u, v)?, q));
    }
    Ok(EdgeCorrespondenceCertificate {
        edge: c.edge,
        exact: false,
        agreement_cells: cells,
        max_residual_mm,
    })
}
