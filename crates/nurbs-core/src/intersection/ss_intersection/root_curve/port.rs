//! Root-valued endpoint binding. Exact source membership plus native uniqueness
//! proves world-point identity. Pole aliases use their exact constant image;
//! no nearest midpoint or rounded period translation authorizes a join.
use super::*;
pub(super) mod membership;
mod third;
pub use third::{bind_original_ss_third_port, bind_original_ss_third_port_with_phase};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OriginalSsPortKind {
    SameRootSelector,
    OriginalParameterRoot,
    CollapsedPole,
    OriginalSourceNode,
    OriginalThirdSurface,
}
#[derive(Clone, Debug)]
pub struct QualifiedOriginalSsPort {
    point: Arc<OriginalSsRootPoint>,
    target: Arc<OriginalSsRootCurve>,
    phase: [i32; 4],
    parameter: [Q; 2],
    kind: OriginalSsPortKind,
    limits: OriginalSsCurveLimits,
    third: Option<(Arc<QualifiedSsThirdSurfacePoint>, [usize; 2], [[Q; 2]; 4])>,
}
// A period flag alone cannot identify two native node coordinates. Verify
// the original boundary maps before accepting a nonzero deck translation.
fn node_period_delta(
    source: &FiberSources,
    target: &FiberSources,
    a: &QualifiedSsRootNode,
    b: &QualifiedSsRootNode,
    coordinate: usize,
) -> Result<Option<i32>> {
    let same_surface = if coordinate < 2 {
        source.first() == target.first()
    } else {
        source.second() == target.second()
    };
    if !same_surface {
        return Ok(None);
    }
    let delta = &b.native_uv()[coordinate] - &a.native_uv()[coordinate];
    if delta == Q::zero() {
        return Ok(Some(0));
    }
    let Some(period) = membership::native_period(source, coordinate)? else {
        return Ok(None);
    };
    Ok([-2, -1, 1, 2]
        .into_iter()
        .find(|&shift| period.clone() * Q::from_integer(shift.into()) == delta))
}

impl QualifiedOriginalSsPort {
    pub fn point(&self) -> &Arc<OriginalSsRootPoint> {
        &self.point
    }
    /// Infer the unique certified deck shift that puts a source selector
    /// inside the target's native graph. Refuse ambiguous lifts.
    pub fn bind_with_inferred_phase(
        point: Arc<OriginalSsRootPoint>,
        target: Arc<OriginalSsRootCurve>,
        limits: OriginalSsCurveLimits,
    ) -> Result<Self> {
        if let (Some(a), Carrier::Blowup(chart)) = (point.source_node()?, &target.carrier) {
            let b = chart.source().node();
            if a.world() == b.world() && chart.exact_node_parameter().is_some() {
                let mut phase = [0; 4];
                for (coordinate, shift) in phase.iter_mut().enumerate() {
                    *shift = node_period_delta(
                        point.curve.source(),
                        target.source(),
                        a,
                        b,
                        coordinate,
                    )?
                    .ok_or_else(|| crate::input("No proved native phase for original SS node"))?;
                }
                return bind_original_ss_port(point, target, phase, limits);
            }
        }
        let phase = membership::infer_phase(&point, &target, limits)?;
        bind_original_ss_port(point, target, phase, limits)
    }

    pub fn target(&self) -> &Arc<OriginalSsRootCurve> {
        &self.target
    }
    pub fn parameter_bounds(&self) -> &[Q; 2] {
        &self.parameter
    }
    pub fn phase(&self) -> [i32; 4] {
        self.phase
    }
    pub fn kind(&self) -> OriginalSsPortKind {
        self.kind
    }
    /// A world-space node join preserves a support's UV only if both
    /// selectors use the same surface and agree after the certified phase shift.
    pub fn preserves_singular_node_uv(&self, support: usize) -> Result<bool> {
        check(support < 2, "Invalid singular-port surface support")?;
        if self.kind != OriginalSsPortKind::OriginalSourceNode {
            return Ok(false);
        }
        let (Some(source), Carrier::Blowup(target)) =
            (self.point.source_node()?, &self.target.carrier)
        else {
            return Ok(false);
        };
        let a = self.point.curve.source();
        let b = self.target.source();
        for coordinate in 2 * support..2 * support + 2 {
            if node_period_delta(a, b, source, target.source().node(), coordinate)?
                != Some(self.phase[coordinate])
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
    /// Sealed original triple witness and explicit surface roles, if present.
    pub fn third_surface_binding(&self) -> Option<(&Arc<QualifiedSsThirdSurfacePoint>, [usize;2])> {
        self.third.as_ref().map(|(w,r,_)| (w,*r))
    }
    /// Exact normalized target UV enclosure for a sealed triple-surface port.
    /// These coordinates belong to the target graph, not the global point graph.
    pub fn third_target_local_uv_bounds(&self) -> Option<&[[Q; 2]; 4]> {
        self.third.as_ref().map(|(_, _, uv)| uv)
    }
    /// Prove identical native UV on a common surface using the same sealed
    /// triple witness and surface role. World incidence alone is insufficient
    /// on self-intersecting or periodic surfaces. False means unproved.
    pub fn same_third_surface_uv(&self, other: &Self, support: usize, other_support: usize) -> Result<bool> {
        Ok(self.third_surface_uv_period_delta(other, support, other_support)? == Some([0, 0]))
    }

    /// Return the exact native period offset from this support to the other
    /// support when both are bound to the same witness and surface role.
    /// Each nonzero phase was checked against the original surface seam
    /// during binding. A zero component denotes identical native coordinates.
    pub fn third_surface_uv_period_delta(
        &self,
        other: &Self,
        support: usize,
        other_support: usize,
    ) -> Result<Option<[i32; 2]>> {
        check(support < 2 && other_support < 2, "Invalid triple-port surface support")?;
        let (Some((a, ar, _)), Some((b, br, _))) = (&self.third, &other.third) else {
            return Ok(None);
        };
        if !Arc::ptr_eq(a, b)
            || ar[support] != br[other_support]
            || !self.point.same_selector(&other.point)
        {
            return Ok(None);
        }
        Ok(Some(std::array::from_fn(|axis| {
            other.phase[2 * other_support + axis] - self.phase[2 * support + axis]
        })))
    }
    /// Replace an independent endpoint owner only after exact point identity.
    pub fn rebind_equivalent(&self, point: Arc<OriginalSsRootPoint>, limits: SsAlgebraicClockLimits) -> Result<Self> {
        if let Some((witness, roles, _)) = &self.third {
            check(point.same_selector(witness.point()), "Third-surface port requires its literal global vertex owner")?;
            let mut fresh = bind_original_ss_third_port_with_phase(witness.clone(), self.target.clone(), *roles, self.phase, self.limits)?;
            fresh.point = point;
            return Ok(fresh);
        }
        check(self.point.same_source_point_in_charts(&point,limits,self.limits)?,"Independent SS endpoint identity remains unproved")?;
        bind_original_ss_port(point,self.target.clone(),self.phase,self.limits)
    }
    pub fn reverify(&self) -> Result<()> {
        self.point.reverify()?;
        self.target.reverify()?;
        if let Some((witness, roles, _)) = &self.third {
            witness.reverify()?;
            let fresh = bind_original_ss_third_port_with_phase(witness.clone(), self.target.clone(), *roles, self.phase, self.limits)?;
            return check(self.point.same_selector(witness.point()) && self.parameter == fresh.parameter
                && self.kind == fresh.kind && self.phase == fresh.phase
                && self.third_target_local_uv_bounds() == fresh.third_target_local_uv_bounds(), "Third-surface port proof changed");
        }
        let fresh = bind_original_ss_port(
            self.point.clone(),
            self.target.clone(),
            self.phase,
            self.limits,
        )?;
        check(
            self.parameter == fresh.parameter && self.kind == fresh.kind,
            "Original shared SS endpoint or its exact phase membership changed",
        )
    }
}
/// phase[k] adds an exact INTEGER original source period to coordinate k.
/// Nonzero shifts require native seam identity. The point selector remains
/// unchanged; its parameter on the target may remain algebraic/root-valued.
pub fn bind_original_ss_port(
    point: Arc<OriginalSsRootPoint>,
    target: Arc<OriginalSsRootCurve>,
    phase: [i32; 4],
    limits: OriginalSsCurveLimits,
) -> Result<QualifiedOriginalSsPort> {
    check(
        phase.iter().all(|v| (-2..=2).contains(v)),
        "Original root endpoint phase allowance exceeded",
    )?;
    if phase == [0; 4] && point.curve.same_definition(&target)? {
        return Ok(QualifiedOriginalSsPort {
            parameter: point.clock_bounds()?,
            point,
            target,
            phase,
            kind: OriginalSsPortKind::SameRootSelector,
            limits,
            third: None,
        });
    }
    if let (Some(a), Carrier::Blowup(chart)) = (point.source_node()?, &target.carrier) {
        let b = chart.source().node();
        if let Some(parameter) = chart.exact_node_parameter().filter(|_| a.world() == b.world()) {
            if phase != [0; 4] {
                for (coordinate, &shift) in phase.iter().enumerate() {
                    check(
                        node_period_delta(point.curve.source(), target.source(), a, b, coordinate)?
                            == Some(shift),
                        "Original SS node does not match the requested native phase",
                    )?;
                }
            }
            return Ok(QualifiedOriginalSsPort {
                parameter: [parameter.clone(), parameter],
                point,
                target,
                phase,
                kind: OriginalSsPortKind::OriginalSourceNode,
                limits,
                third: None,
            });
        }
    }
    if phase == [0; 4] {
        if let (Some((parameter, a)), Some((end, b))) =
            (point.curve.pole_endpoint(), target.pole_endpoint())
        {
            if point.equals_binary_parameter(parameter)? && a == b {
                return Ok(QualifiedOriginalSsPort {
                    parameter: [membership::q(end)?, membership::q(end)?],
                    point,
                    target,
                    phase,
                    kind: OriginalSsPortKind::CollapsedPole,
                    limits,
                    third: None,
                });
            }
        }
    }
    let parameter = membership::bind(&point, &target, phase, limits)?;
    Ok(QualifiedOriginalSsPort {
        point,
        target,
        phase,
        parameter,
        kind: OriginalSsPortKind::OriginalParameterRoot,
        limits,
        third: None,
    })
}
