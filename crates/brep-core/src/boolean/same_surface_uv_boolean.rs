//! Deterministic regularized Boolean operations on exact linear UV trims.
//!
//! This is a two-dimensional retained-region kernel, not a sheet/solid CSG
//! shortcut. Every input boundary segment is split at every arrangement
//! intersection. Output edges are admitted only when the operation has
//! opposite regularized material membership on their two sides. Nonlinear
//! pcurves, non-finite data and exhausted budgets are rejected before a result
//! is constructed. The certificate replays the complete operation.
use crate::boolean_robustness::{UvEquivalence, surface_uv_domains};
use crate::{Error, Face, Result, Surface};
use num_rational::BigRational as Q;
use num_traits::{Signed, Zero};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UvBooleanOperation {
    Union,
    Intersection,
    Difference,
    Xor,
}

impl UvBooleanOperation {
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "union" => Ok(Self::Union),
            "intersection" => Ok(Self::Intersection),
            "difference" => Ok(Self::Difference),
            "xor" => Ok(Self::Xor),
            _ => Err(refused(
                "UV operation must be union, intersection, difference or xor",
            )),
        }
    }
    fn apply(self, a: bool, b: bool) -> bool {
        match self {
            Self::Union => a || b,
            Self::Intersection => a && b,
            Self::Difference => a && !b,
            Self::Xor => a != b,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UvRegion {
    pub outer: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SameSurfaceUvBooleanCertificate {
    pub version: u32,
    pub operation: UvBooleanOperation,
    pub first: Vec<UvRegion>,
    pub second: Vec<UvRegion>,
    pub equivalence: Option<UvEquivalence>,
    pub limits: SameSurfaceUvLimits,
    pub work: u64,
    pub result: Vec<UvRegion>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SameSurfaceUvBoolean {
    regions: Vec<UvRegion>,
    certificate: SameSurfaceUvBooleanCertificate,
}

impl SameSurfaceUvBoolean {
    pub fn regions(&self) -> &[UvRegion] {
        &self.regions
    }
    pub fn certificate(&self) -> &SameSurfaceUvBooleanCertificate {
        &self.certificate
    }
    pub fn into_regions(self) -> Vec<UvRegion> {
        self.regions
    }
    /// Rehydrate a serialized result; call the verifier before trusting it.
    pub fn from_parts(
        regions: Vec<UvRegion>,
        certificate: SameSurfaceUvBooleanCertificate,
    ) -> Self {
        Self {
            regions,
            certificate,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SameSurfaceUvLimits {
    pub tolerance_uv: f64,
    pub max_segments: usize,
    pub max_work: u64,
}

impl Default for SameSurfaceUvLimits {
    fn default() -> Self {
        Self {
            tolerance_uv: 1e-9,
            max_segments: 2048,
            max_work: 2_000_000,
        }
    }
}

fn refused(message: impl Into<String>) -> Error {
    Error::new("BREP_SAME_SURFACE_UV_UNPROVEN", message)
}

pub(super) type ExactRings = Vec<Vec<[Q; 2]>>;

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

pub(super) fn exact_rings(regions: &[UvRegion]) -> Result<ExactRings> {
    let coord = |t| Q::from_float(t).ok_or_else(|| refused("Non-finite UV trim"));
    let mut rings = Vec::new();
    for region in regions {
        for (i, wire) in std::iter::once(&region.outer)
            .chain(&region.holes)
            .enumerate()
        {
            let ring: Vec<[Q; 2]> = wire
                .iter()
                .map(|&[u, v]| Ok([coord(u)?, coord(v)?]))
                .collect::<Result<_>>()?;
            let mut twice = Q::zero();
            for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                if a == b {
                    return Err(refused("Zero-length UV segment"));
                }
                twice += &a[0] * &b[1] - &b[0] * &a[1];
            }
            if twice.is_zero() || (i == 0) != twice.is_positive() {
                return Err(refused("UV outer/hole winding is not material-left"));
            }
            rings.push(ring);
        }
    }
    Ok(rings)
}

pub(super) fn face_regions(model: &crate::Model, face: &Face) -> Result<Vec<UvRegion>> {
    let mut loops = Vec::new();
    for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
        let mut points = Vec::new();
        for coedge in &model.loops[wire].coedges {
            let p = &coedge.pcurve;
            p.validate()?;
            if p.degree != 1 || p.control_points.len() != 2 || p.periodic || coedge.trim().is_some()
            {
                return Err(refused(
                    "Only exact degree-one two-pole UV trims belong to this kernel",
                ));
            }
            // UV pcurves are stored in traversal order. Coedge::reversed belongs
            // to the independent 3D edge and must not reverse this UV chain again.
            points.push(
                <[f64; 2]>::try_from(p.control_points[0].as_slice())
                    .map_err(|_| refused("UV pcurve is not two-dimensional"))?,
            );
        }
        loops.push(points);
    }
    let regions = vec![UvRegion {
        outer: loops.remove(0),
        holes: loops,
    }];
    exact_rings(&regions)?;
    Ok(regions)
}

pub(super) fn transform_regions(
    regions: &mut [UvRegion],
    map: UvEquivalence,
    second: &Surface,
    first: &Surface,
) {
    for region in regions {
        for p in std::iter::once(&mut region.outer)
            .chain(region.holes.iter_mut())
            .flatten()
        {
            *p = map.second_to_first(second, first, *p);
        }
        if map.transpose ^ map.reverse_u ^ map.reverse_v {
            for loop_ in std::iter::once(&mut region.outer).chain(region.holes.iter_mut()) {
                loop_.reverse();
            }
        }
    }
}

pub(super) fn select_regions(
    sets: [ExactRings; 2],
    operation: UvBooleanOperation,
    limits: SameSurfaceUvLimits,
) -> Result<(Vec<UvRegion>, u64)> {
    let (regions, work) = crate::profile_certificate::select_uv_rings(
        sets,
        &|a, b| operation.apply(a, b),
        limits.max_segments,
        limits.max_work,
        limits.tolerance_uv,
    )
    .map_err(|e| {
        if e.code == "BREP_RESOURCE_LIMIT" {
            e
        } else {
            refused(e.message)
        }
    })?;
    let mut out = Vec::with_capacity(regions.len());
    for group in regions {
        let mut wires = group.into_iter();
        let outer = wires
            .next()
            .ok_or_else(|| refused("Empty exact UV region"))?;
        out.push(UvRegion {
            outer,
            holes: wires.collect(),
        });
    }
    Ok((out, work))
}

fn arrangement(
    a: &[UvRegion],
    b: &[UvRegion],
    operation: UvBooleanOperation,
    limits: SameSurfaceUvLimits,
) -> Result<(Vec<UvRegion>, u64)> {
    let count = a
        .iter()
        .chain(b)
        .flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
        .map(Vec::len)
        .sum::<usize>();
    if count > limits.max_segments.min(8192) {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "UV input segment budget exhausted",
        ));
    }
    select_regions([exact_rings(a)?, exact_rings(b)?], operation, limits)
}

fn unwrap_periodic_regions(
    regions: &mut [UvRegion],
    surface: &Surface,
    tolerance: f64,
) -> Result<()> {
    let domains = surface_uv_domains(surface);
    let periodic = [surface.periodic_u, surface.periodic_v];
    let period = [domains[0][1] - domains[0][0], domains[1][1] - domains[1][0]];
    for region in regions {
        for loop_ in std::iter::once(&mut region.outer).chain(region.holes.iter_mut()) {
            let authored = loop_.clone();
            for axis in 0..2 {
                if periodic[axis] {
                    loop_[0][axis] = domains[axis][0]
                        + (loop_[0][axis] - domains[axis][0]).rem_euclid(period[axis]);
                }
            }
            for i in 1..loop_.len() {
                for axis in 0..2 {
                    if periodic[axis] {
                        while loop_[i][axis] - loop_[i - 1][axis] > period[axis] / 2. {
                            loop_[i][axis] -= period[axis];
                        }
                        while loop_[i][axis] - loop_[i - 1][axis] < -period[axis] / 2. {
                            loop_[i][axis] += period[axis];
                        }
                    }
                }
            }
            let authored_close = sub(authored[0], *authored.last().unwrap());
            let unwrapped_close = sub(loop_[0], *loop_.last().unwrap());
            for axis in 0..2 {
                let discrepancy = (unwrapped_close[axis] - authored_close[axis]).abs();
                let allowed = if periodic[axis] { period[axis] } else { 0. };
                if discrepancy > tolerance && (discrepancy - allowed).abs() > tolerance {
                    return Err(refused(
                        "Periodic UV loop does not close on one lifted chart",
                    ));
                }
                if periodic[axis]
                    && (0..loop_.len()).any(|i| {
                        let j = (i + 1) % loop_.len();
                        (loop_[j][axis] - loop_[i][axis]).abs() >= period[axis] - tolerance
                    })
                {
                    return Err(refused(
                        "Periodic UV loop spans a full period in one segment",
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Execute an atomic UV Boolean with default resource limits.
/// One operand of a same-surface UV Boolean: the face `face` of `model` and
/// the surface that face must carry.
#[derive(Clone, Copy)]
pub struct UvOperand<'a> {
    pub surface: &'a Surface,
    pub model: &'a crate::Model,
    pub face: usize,
}
pub fn boolean_same_surface_uv(
    first: UvOperand<'_>,
    second: UvOperand<'_>,
    equivalence: Option<UvEquivalence>,
    operation: UvBooleanOperation,
) -> Result<SameSurfaceUvBoolean> {
    boolean_same_surface_uv_with_limits(
        first,
        second,
        equivalence,
        operation,
        SameSurfaceUvLimits::default(),
    )
}

/// The result is a certified UV-region arrangement, not an authored 3D solid.
/// Every limit used by a successful run is replayed from its certificate.
/// Regularized 2D Boolean of material-left linear regions that already share
/// one parameter chart (outer loops counter-clockwise, holes clockwise). This
/// is the same arrangement kernel used for same-carrier faces, exposed for
/// callers that map coincident faces on distinct carriers into a common chart.
pub fn boolean_uv_regions(
    first: &[UvRegion],
    second: &[UvRegion],
    operation: UvBooleanOperation,
    limits: SameSurfaceUvLimits,
) -> Result<Vec<UvRegion>> {
    if !limits.tolerance_uv.is_finite()
        || limits.tolerance_uv <= 0.
        || limits.max_segments < 3
        || limits.max_work == 0
    {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "UV limits must be finite, positive and usable",
        ));
    }
    Ok(arrangement(first, second, operation, limits)?.0)
}

pub fn boolean_same_surface_uv_with_limits(
    first: UvOperand<'_>,
    second: UvOperand<'_>,
    equivalence: Option<UvEquivalence>,
    operation: UvBooleanOperation,
    limits: SameSurfaceUvLimits,
) -> Result<SameSurfaceUvBoolean> {
    let UvOperand {
        surface: first,
        model: a,
        face: face_a,
    } = first;
    let UvOperand {
        surface: second,
        model: b,
        face: face_b,
    } = second;
    first.validate()?;
    second.validate()?;
    if !limits.tolerance_uv.is_finite()
        || limits.tolerance_uv <= 0.
        || limits.max_segments < 3
        || limits.max_work == 0
    {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "UV limits must be finite, positive and usable",
        ));
    }
    let fa = a
        .faces
        .get(face_a)
        .ok_or_else(|| refused("Missing first UV face"))?;
    let fb = b
        .faces
        .get(face_b)
        .ok_or_else(|| refused("Missing second UV face"))?;
    if fa.surface != *first || fb.surface != *second {
        return Err(refused("Carrier arguments do not match the selected faces"));
    }
    if first != second && equivalence.is_none() {
        return Err(refused(
            "Distinct carriers need an exact UV equivalence map",
        ));
    }
    if let Some(map) = equivalence {
        if crate::boolean_robustness::certify_nurbs_uv_equivalence(first, second) != Some(map) {
            return Err(refused(
                "UV equivalence evidence does not certify these carriers",
            ));
        }
    }
    let mut ar = face_regions(a, fa)?;
    let mut br = face_regions(b, fb)?;
    if let Some(map) = equivalence {
        transform_regions(&mut br, map, second, first);
    }
    if first.periodic_u || first.periodic_v {
        unwrap_periodic_regions(&mut ar, first, limits.tolerance_uv)?;
        unwrap_periodic_regions(&mut br, first, limits.tolerance_uv)?;
    }
    let (regions, work) = arrangement(&ar, &br, operation, limits)?;
    let certificate = SameSurfaceUvBooleanCertificate {
        version: 1,
        operation,
        first: ar,
        second: br,
        equivalence,
        limits,
        work,
        result: regions.clone(),
    };
    Ok(SameSurfaceUvBoolean {
        regions,
        certificate,
    })
}

pub fn verify_same_surface_uv_boolean(
    first: UvOperand<'_>,
    second: UvOperand<'_>,
    result: &SameSurfaceUvBoolean,
) -> Result<()> {
    let c = &result.certificate;
    if c.version != 1 {
        return Err(refused("UV Boolean certificate version mismatch"));
    }
    let fresh =
        boolean_same_surface_uv_with_limits(first, second, c.equivalence, c.operation, c.limits)?;
    if fresh != *result {
        return Err(refused(
            "UV Boolean source, mapping, operation, limits or result changed",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    // Integration fixtures construct ordinary B-rep faces and exercise this
    // public certified API from `tests/same_surface_uv_boolean.rs`.
}
