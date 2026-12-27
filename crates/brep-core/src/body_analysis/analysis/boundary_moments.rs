//! Enclosures for the signed integrals of authored closed boundaries.
//! Claims cover the stored geometry. They do not add an independent proof
//! of global injectivity, shell disjointness, or a manufacturing tolerance.
use super::{CertifiedInterval, SolidAuditCertificate};
use crate::{Error, Model, Result, body_edit, solid_audit::audit_measured_solid};
use nurbs_core::{
    interval_eval::Interval as I,
    numerics::progress::Stage,
    trimmed_moments::{Patch, integrate_joined},
};

#[derive(Clone, Debug)]
pub struct BoundaryMassBounds {
    pub surface_area_mm2: CertifiedInterval,
    pub volume_mm3: CertifiedInterval,
    pub centroid: [CertifiedInterval; 3],
    pub inertia_mm5: [[CertifiedInterval; 3]; 3],
    pub audit: SolidAuditCertificate,
    pub scale_mm: f64,
    pub within_tolerance: bool,
    pub cells: usize,
    pub strips: usize,
    pub exact_work: u64,
    /// Face corners whose UV curves meet only within the model tolerance, and the widest one.
    pub joints: usize,
    pub widest_joint_mm: f64,
}

fn interval([lo, hi]: [f64; 2]) -> Result<I> {
    I::new(lo, hi)
}
fn output(x: I) -> CertifiedInterval {
    CertifiedInterval {
        lower: x.lo,
        upper: x.hi,
    }
}
fn uncertain(message: &str) -> Error {
    Error::new("BREP_ANALYSIS_INDETERMINATE", message)
}

pub(super) fn patches(model: &Model) -> Result<Vec<Patch<'_>>> {
    let mut result = Vec::with_capacity(model.faces.len());
    for side in model.shells.iter().flat_map(|s| &s.faces) {
        let face = &model.faces[side.face];
        let mut loops = Vec::with_capacity(1 + face.holes.len());
        for &i in std::iter::once(&face.outer).chain(&face.holes) {
            let mut wire = Vec::new();
            for edge in &model.loops[i].coedges {
                if let Some(trim) = edge.trim()
                    && (trim.pcurve_parameter != edge.pcurve.domain()
                        || trim.curve_parameter != model.edges[edge.edge].curve.domain()
                        || trim.periodic_lift != [[0; 2]; 2])
                {
                    return Err(uncertain(
                        "Partial or lifted clocks require an explicit trimmed boundary",
                    ));
                }
                wire.push(&edge.pcurve);
            }
            loops.push(wire);
        }
        result.push(Patch {
            surface: &face.surface,
            loops,
            reversed: side.reversed,
        });
    }
    Ok(result)
}

fn central_inertia(second: [[f64; 2]; 6], first: [I; 3], volume: I) -> Result<[[I; 3]; 3]> {
    let mut m = [[I::point(0.); 3]; 3];
    for (r, (i, j)) in second
        .into_iter()
        .zip([(0, 0), (1, 1), (2, 2), (0, 1), (0, 2), (1, 2)])
    {
        m[i][j] = interval(r)?.sub(first[i].mul(first[j])?.div(volume)?)?;
        m[j][i] = m[i][j];
    }
    let mut inertia = m;
    for i in 0..3 {
        for j in 0..3 {
            let k = (i + 1) % 3;
            let l = (i + 2) % 3;
            inertia[i][j] = if i == j {
                m[k][k].add(m[l][l])?
            } else {
                I::point(0.).sub(m[i][j])?
            };
        }
    }
    Ok(inertia)
}

/// Complete interval bounds on area, signed volume, volume centroid and
/// central inertia at unit density. The absolute width target for dimension
/// d is relative_width times the d-th power of the longest control-box edge.
/// A small cell budget may return wider enclosures with within_tolerance=false.
pub fn boundary_mass_bounds(
    model: &Model,
    relative_width: f64,
    max_cells: usize,
) -> Result<BoundaryMassBounds> {
    if !(1e-12..=1e-2).contains(&relative_width) || !(1..=400_000).contains(&max_cells) {
        return Err(Error::new(
            "BREP_INVALID_ANALYSIS_OPTIONS",
            "Use relative width 1e-12 to 1e-2 and 1 to 400000 cells",
        ));
    }
    let mut stage = Stage::new("mass bounds", 10);
    stage.step()?;
    model.validate_continuous(100_000)?;
    // Open sheets beside the bodies bound no volume.
    let owned: usize = model
        .bodies
        .iter()
        .map(|b| 1 + b.inner_shells.len())
        .sum();
    let alone = (0 < owned && owned < model.shells.len()).then(|| body_edit::solids(model));
    let model = alone.as_ref().unwrap_or(model);
    if model.bodies.is_empty() || model.shells.iter().any(|s| !s.closed) {
        return Err(uncertain("Volume moments require closed body shells"));
    }
    stage.step()?;
    let audit = audit_measured_solid(model)?;
    if !audit.ok {
        return Err(uncertain("Solid ownership or incidence is unresolved"));
    }
    let bounds = super::mass_properties::control_bounds(model);
    let scale_mm = (0..3)
        .map(|i| bounds[1][i] - bounds[0][i])
        .fold(0.0f64, f64::max);
    let origin = std::array::from_fn(|i| bounds[0][i].midpoint(bounds[1][i]));
    let target = |n| relative_width * scale_mm.powi(n);
    let widths = [target(2), target(3) / 16., target(4) / 16., target(5) / 16.];
    let spans = patches(model)?;
    let joint = model.tolerance_mm;
    stage.steps(4)?;
    let mut m = integrate_joined(&spans, origin, widths, max_cells, joint)?;
    // A thin lens can occupy a tiny fraction of the control box. Division
    // by its volume magnifies the absolute flux errors. Use the first
    // enclosure to allocate the remaining cells, never a sampled volume.
    let v = m.volume[0];
    let remaining = max_cells - m.cells;
    let budget = v * relative_width / 8.;
    if v > 0.
        && budget < widths[1]
        && remaining >= m.cells
        && (m.volume[1] - v > budget || m.first.iter().any(|x| x[1] - x[0] > budget * scale_mm))
    {
        let refined = [widths[0], budget, budget * scale_mm, widths[3]];
        if refined.iter().all(|x| *x > 0. && x.is_finite()) {
            stage.steps(4)?;
            let next = integrate_joined(&spans, origin, refined, remaining, joint)?;
            let narrow = |a: &mut [f64; 2], b: [f64; 2]| {
                a[0] = a[0].max(b[0]);
                a[1] = a[1].min(b[1]);
            };
            narrow(&mut m.area, next.area);
            narrow(&mut m.volume, next.volume);
            for (a, b) in m.first.iter_mut().zip(next.first) {
                narrow(a, b);
            }
            for (a, b) in m.second.iter_mut().zip(next.second) {
                narrow(a, b);
            }
            m.cells += next.cells;
            m.exact_work += next.exact_work;
        }
    }
    let volume = interval(m.volume)?;
    let area = interval(m.area)?;
    if volume.lo <= 0. || area.lo <= 0. {
        return Err(uncertain(
            "Boundary area or volume is not separated from zero",
        ));
    }
    let first = [
        interval(m.first[0])?,
        interval(m.first[1])?,
        interval(m.first[2])?,
    ];
    let mut centroid = first;
    for i in 0..3 {
        centroid[i] = first[i].div(volume)?.add(I::point(origin[i]))?;
    }
    let inertia = central_inertia(m.second, first, volume)?;
    let meets = |x: I, n| (x.hi - x.lo).next_up() <= target(n);
    let within_tolerance = meets(volume, 3)
        && meets(area, 2)
        && centroid.iter().all(|&x| meets(x, 1))
        && inertia.iter().flatten().all(|&x| meets(x, 5));
    Ok(BoundaryMassBounds {
        surface_area_mm2: output(area),
        volume_mm3: output(volume),
        centroid: centroid.map(output),
        inertia_mm5: inertia.map(|row| row.map(output)),
        audit,
        scale_mm,
        within_tolerance,
        cells: m.cells,
        strips: m.strips,
        exact_work: m.exact_work,
        joints: m.joints,
        widest_joint_mm: m.widest_joint,
    })
}
