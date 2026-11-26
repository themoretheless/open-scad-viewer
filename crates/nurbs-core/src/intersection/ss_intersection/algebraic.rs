//! Original rational SS equations as exact polynomial ideals, including
//! rank-deficient/tangent/pole strata. This is equation authority, not branch
//! completeness, real-root isolation, physical embedding or a Boolean result.
use super::{FiberSources, Result, Surface, check};
use num_rational::BigRational as Q;
use num_traits::{One, Zero};
mod polynomial;
mod ruled_section;
mod paired_ruled_section;
pub use paired_ruled_section::{PairedRuledSection, complete_ruled_bisector_sections, discover_ruled_bisector_sections, paired_ruled_plane_sections};
pub use ruled_section::{RuledHeightSection, RuledPlaneSpan, ruled_plane_span_arcs, ruled_plane_native_arcs, ruled_height_native_arcs, ruled_height_world_segments, ruled_height_world_segments_in_domain, ruled_height_section};
mod span;
pub use polynomial::ExactSsPolynomial;
#[derive(Clone, Copy, Debug)]
pub struct ExactSsAlgebraLimits {
    pub max_work: usize,
    pub max_terms: usize,
    pub max_coefficient_bits: u64,
}
impl Default for ExactSsAlgebraLimits {
    fn default() -> Self {
        Self {
            max_work: 1000000,
            max_terms: 65536,
            max_coefficient_bits: 32768,
        }
    }
}
struct Work {
    used: usize,
    limits: ExactSsAlgebraLimits,
}
impl Work {
    fn charge(&mut self) -> Result<()> {
        if self.used == self.limits.max_work {
            return Err(crate::resource("Exact original SS algebra work exhausted"));
        }
        self.used += 1;
        Ok(())
    }
    fn coefficient(&self, c: &Q) -> Result<()> {
        if c.numer().bits() > self.limits.max_coefficient_bits
            || c.denom().bits() > self.limits.max_coefficient_bits
        {
            return Err(crate::resource(
                "Exact original SS coefficient size exhausted",
            ));
        }
        Ok(())
    }
}
fn q(x: f64) -> Result<Q> {
    Q::from_float(x).ok_or_else(|| crate::input("Nonfinite exact original SS input"))
}
fn validate_limits(l: ExactSsAlgebraLimits) -> Result<()> {
    check(
        (1..=10000000).contains(&l.max_work)
            && (1..=1000000).contains(&l.max_terms)
            && (64..=131072).contains(&l.max_coefficient_bits),
        "Invalid exact original SS algebra allowance",
    )
}
#[derive(Clone, Debug)]
pub struct QualifiedOriginalSsIdeal {
    source: FiberSources,
    spans: [usize; 4],
    homogeneous: [[ExactSsPolynomial; 4]; 2],
    equations: [ExactSsPolynomial; 3],
    limits: ExactSsAlgebraLimits,
    work: usize,
}
impl QualifiedOriginalSsIdeal {
    pub fn source(&self) -> &FiberSources {
        &self.source
    }
    pub fn spans(&self) -> [usize; 4] {
        self.spans
    }
    pub fn equations(&self) -> &[ExactSsPolynomial; 3] {
        &self.equations
    }
    /// Project an authored native UV rim with the same affine chart used for
    /// intersection arcs. Preserve its knots, weights and parameter direction.
    pub fn project_native_rim(&self, support: usize, axes: [usize; 2], rim: &crate::curve::Curve) -> Result<crate::curve::Curve> {
        use num_traits::ToPrimitive;
        check(support < 2 && axes[0] < 3 && axes[1] < 3 && axes[0] != axes[1], "Invalid rim projection")?;
        rim.validate()?;
        let surface = [self.source.first(), self.source.second()][support];
        let [u,v] = [0,1].map(|k| crate::surface_injectivity::exact_affine_xy::native_coordinate(surface,k,axes[k]));
        let frames = [u?,v?];
        let mut projected = rim.clone();
        for pole in &mut projected.control_points {
            check(pole.len() == 2, "Expected a two-dimensional rim pcurve")?;
            for k in 0..2 {
                let value = &frames[k][0] + &frames[k][1] * Q::from_float(pole[k]).unwrap();
                pole[k] = value.to_f64().filter(|&v| Q::from_float(v).as_ref() == Some(&value))
                    .ok_or_else(|| crate::input("Projected rim requires nonbinary pole"))?;
            }
        }
        Ok(projected)
    }
    /// Construct the four exact quarters when two original parameter roots
    /// are opposite points of a circle in a common affine projection.
    /// The lifted spatial branch may have varying height. Return quarters
    /// only after every four-parameter arc satisfies the original SS ideal.
    pub fn projected_circle_quarters(
        &self, ends: [&[Q; 4]; 2], limits: ExactSsAlgebraLimits,
    ) -> Result<Option<[[[Q; 5]; 3]; 4]>> {
        use crate::surface_injectivity::exact_affine_xy::frame_on;
        validate_limits(limits)?;
        let [a,b] = ends;
        if a == b { return Ok(None); }
        let two = Q::from_integer(2.into());
        let center: [Q; 4] = std::array::from_fn(|k| (&a[k] + &b[k]) / &two);
        let radius: [Q; 4] = std::array::from_fn(|k| &a[k] - &center[k]);
        for axes in [[0,1], [1,0], [0,2], [2,0], [1,2], [2,1]] {
            let (Ok(f), Ok(g)) = (frame_on(self.source.first(), axes), frame_on(self.source.second(), axes))
                else { continue; };
            let frames = [f,g];
            let perpendicular: [Q; 4] = std::array::from_fn(|k| {
                let frame = &frames[k/2];
                if k % 2 == 0 { -&radius[k+1] * &frame[3] / &frame[2] }
                else { &radius[k-1] * &frame[2] / &frame[3] }
            });
            let directions = [radius.clone(), perpendicular.clone(), radius.clone().map(|x| -x), perpendicular.map(|x| -x)];
            let quarters: [[[Q; 5]; 3]; 4] = std::array::from_fn(|i| {
                let first = &directions[i];
                let last = &directions[(i+1)%4];
                std::array::from_fn(|j| {
                    let weight = if j == 2 { two.clone() } else { Q::one() };
                    std::array::from_fn(|k| if k == 4 { weight.clone() } else {
                        let value = match j {
                            0 => &center[k] + &first[k],
                            1 => &center[k] + &first[k] + &last[k],
                            _ => &center[k] + &last[k],
                        };
                        value * &weight
                    })
                })
            });
            let mut valid = true;
            for arc in &quarters {
                if arc.iter().any(|row: &[Q;5]| row[..4].iter().any(|x| x < &Q::zero() || x > &row[4]))
                    || !self.contains_rational_bezier(arc, limits)? {
                    valid = false;
                    break;
                }
            }
            if valid { return Ok(Some(quarters)); }
        }
        Ok(None)
    }

    /// Test the complete plane-height numerator against a line times a circle
    /// in an exact affine projection. The diameter endpoints determine both
    /// factors. A nonzero constant ratio excludes any additional zero locus.
    pub fn height_is_diameter_line_times_circle(
        &self, support: usize, axes: [usize; 2], height: &Q, ends: [&[Q; 4]; 2],
        limits: ExactSsAlgebraLimits,
    ) -> Result<bool> {
        validate_limits(limits)?;
        check(support < 2 && axes.iter().all(|&a| a < 3) && axes[0] != axes[1],
            "Invalid plane height projection")?;
        let mut work = Work { used: 0, limits };
        let h = &self.homogeneous[support];
        let normal = 3 - axes[0] - axes[1];
        let numerator = h[normal].subtract(&h[3].scale_monomial([0;4], height, &mut work)?, &mut work)?;
        if numerator.is_zero() { return Ok(false); }
        let surface = [self.source.first(), self.source.second()][support];
        let Ok([x,y,dx,dy]) = crate::surface_injectivity::exact_affine_xy::frame_on(surface, axes)
            else { return Ok(false); };
        let u = 2*support;
        let v = u+1;
        let world = |p: &[Q;4]| [&x + &dx * &p[u], &y + &dy * &p[v]];
        let [a,b] = ends.map(world);
        let direction = [&b[0]-&a[0], &b[1]-&a[1]];
        if direction.iter().all(Zero::is_zero) { return Ok(false); }
        // Grid identity uses the separate degrees in the original chart.
        // (P-A) dot (P-B) vanishes on the diameter circle.
        let degrees = [u,v].map(|k| numerator.terms.keys().map(|e| e[k]).max().unwrap_or(0).max(3));
        if numerator.terms.keys().any(|e| (0..4).any(|k| k != u && k != v && e[k] != 0)) {
            return Ok(false);
        }
        let mut scale = None;
        for i in 0..=degrees[0] {
            for j in 0..=degrees[1] {
                work.charge()?;
                let mut point = std::array::from_fn(|_| Q::zero());
                point[u] = Q::new(i.into(), degrees[0].into());
                point[v] = Q::new(j.into(), degrees[1].into());
                let [px,py] = world(&point);
                let ax = &px - &a[0];
                let ay = &py - &a[1];
                let product = (&ax * &direction[1] - &ay * &direction[0])
                    * (&ax * (&px - &b[0]) + &ay * (&py - &b[1]));
                let value = localization::evaluate(&numerator, &point, &mut work)?;
                work.coefficient(&product)?;
                if product.is_zero() {
                    if !value.is_zero() { return Ok(false); }
                } else {
                    let ratio = value / product;
                    if ratio.is_zero() || scale.as_ref().is_some_and(|r| r != &ratio) { return Ok(false); }
                    work.coefficient(&ratio)?;
                    scale = Some(ratio);
                }
            }
        }
        Ok(scale.is_some())
    }

    /// Prove the height difference on the common footprint of two original
    /// graph spans, allowing both carriers to be curved. Clearing their two
    /// positive denominators turns the check into a bivariate identity.
    pub fn height_gap_is_diameter_line_times_circle(
        &self, axes:[usize;2], ends:[&[Q;4];2], limits:ExactSsAlgebraLimits,
    ) -> Result<bool> {
        validate_limits(limits)?;
        check(axes[0]<3 && axes[1]<3 && axes[0]!=axes[1],"Invalid graph footprint axes")?;
        let surfaces=[self.source.first(),self.source.second()];
        let [Ok(a),Ok(b)]=surfaces.map(|s|crate::surface_injectivity::exact_affine_xy::frame_on(s,axes)) else {
            return Ok(false);
        };
        // frame_on describes the whole patch, while the ideal uses normalized
        // span parameters. Here the selected span must cover that patch.
        if surfaces.iter().any(|s|s.control_points.len()!=s.degree_u+1
            || s.control_points[0].len()!=s.degree_v+1 || !s.weights.iter().flatten().all(|&w|w>0.)) {
            return Ok(false);
        }
        let xy=|p:&[Q;4]|[&a[0]+&a[2]*&p[0],&a[1]+&a[3]*&p[1]];
        let [p,q]=ends.map(xy);
        if p==q {return Ok(false);}
        let delta=[&q[0]-&p[0],&q[1]-&p[1]];
        let degree=[surfaces[0].degree_u+surfaces[1].degree_u+3,
            surfaces[0].degree_v+surfaces[1].degree_v+3];
        let normal=3-axes[0]-axes[1];
        let mut work=Work{used:0,limits};
        let mut scale=None;
        for i in 0..=degree[0] {
            for j in 0..=degree[1] {
                work.charge()?;
                let u=Q::new(i.into(),degree[0].into());
                let v=Q::new(j.into(),degree[1].into());
                let x=&a[0]+&a[2]*&u;
                let y=&a[1]+&a[3]*&v;
                let point=[u,v,(&x-&b[0])/&b[2],(&y-&b[1])/&b[3]];
                let mut eval=|side:usize,k:usize|localization::evaluate(&self.homogeneous[side][k],&point,&mut work);
                let (w0,w1)=(eval(0,3)?,eval(1,3)?);
                let gap=eval(0,normal)?*&w1-eval(1,normal)?*&w0;
                let factor=((&x-&p[0])*&delta[1]-(&y-&p[1])*&delta[0])
                    *((&x-&p[0])*(&x-&q[0])+(&y-&p[1])*(&y-&q[1]))*w0*w1;
                if factor.is_zero() {
                    if !gap.is_zero(){return Ok(false);}
                } else {
                    let ratio=gap/factor;
                    if ratio.is_zero() || scale.as_ref().is_some_and(|r|r!=&ratio){return Ok(false);}
                    work.coefficient(&ratio)?;
                    scale=Some(ratio);
                }
            }
        }
        Ok(scale.is_some())
    }

    /// Verify a rational Bezier path in all four normalized span parameters.
    /// Controls contain weighted coordinates followed by the positive weight.
    /// After clearing the common denominator, each composition has degree at
    /// most path_degree * total_equation_degree; one more distinct rational
    /// zero proves its polynomial identity over the entire closed path.
    pub fn contains_rational_bezier(&self, controls: &[[Q; 5]], limits: ExactSsAlgebraLimits) -> Result<bool> {
        validate_limits(limits)?;
        check(controls.len() >= 2 && controls.len() <= limits.max_terms,
            "Invalid original SS Bezier path size")?;
        let mut work = Work { used: 0, limits };
        for row in controls {
            for c in row { work.charge()?; work.coefficient(c)?; }
            check(row[4] > Q::zero() && row[..4].iter().all(|c| Q::zero() <= *c && c <= &row[4]),
                "Bezier path control leaves the positive normalized span hull")?;
        }
        let degree = self.equations.iter().flat_map(|p| p.terms.keys())
            .map(|e| e.iter().sum::<usize>()).max().unwrap_or(0);
        let bound = degree.checked_mul(controls.len() - 1)
            .ok_or_else(|| crate::resource("SS path composition degree overflow"))?;
        let denominator = Q::from_integer(bound.max(1).into());
        for index in 0..=bound {
            let t = Q::from_integer(index.into()) / &denominator;
            let mut level = controls.to_vec();
            for n in (1..level.len()).rev() {
                for i in 0..n {
                    for k in 0..5 {
                        work.charge()?;
                        let a = &level[i][k];
                        let value = a + &t * (&level[i+1][k] - a);
                        work.coefficient(&value)?;
                        level[i][k] = value;
                    }
                }
            }
            let point = std::array::from_fn(|k| &level[0][k] / &level[0][4]);
            for equation in &self.equations {
                if !localization::evaluate(equation, &point, &mut work)?.is_zero() { return Ok(false); }
            }
        }
        Ok(true)
    }
    pub fn homogeneous(&self) -> &[[ExactSsPolynomial; 4]; 2] {
        &self.homogeneous
    }
    pub fn work(&self) -> usize {
        self.work
    }
    pub fn reverify(&self) -> Result<()> {
        let fresh = qualify_original_ss_ideal(&self.source, self.spans, self.limits)?;
        check(
            fresh.homogeneous == self.homogeneous
                && fresh.equations == self.equations
                && fresh.work == self.work,
            "Original rational SS span equations changed",
        )
    }
}
/// Original positive weights and the original nonempty Cox spans give positive
/// denominators on each closed span patch. Thus all three cleared numerators
/// vanish iff the original surfaces agree. Source-wide C0 and exact periodic
/// seam proofs bind the span closures to the actual original evaluator.
pub fn qualify_original_ss_ideal(
    source: &FiberSources,
    spans: [usize; 4],
    limits: ExactSsAlgebraLimits,
) -> Result<QualifiedOriginalSsIdeal> {
    validate_limits(limits)?;
    source.verify_continuous_ss_source()?;
    let mut w = Work { used: 0, limits };
    let a = span::homogeneous(source.first(), [spans[0], spans[1]], 0, &mut w)?;
    let b = span::homogeneous(source.second(), [spans[2], spans[3]], 1, &mut w)?;
    let mut equations = Vec::new();
    for k in 0..3 {
        let left = a[k].product(&b[3], &mut w)?;
        let right = a[3].product(&b[k], &mut w)?;
        equations.push(left.subtract(&right, &mut w)?);
    }
    Ok(QualifiedOriginalSsIdeal {
        source: source.clone(),
        spans,
        homogeneous: [a, b],
        equations: equations.try_into().unwrap(),
        limits,
        work: w.used,
    })
}
mod groebner;
pub use groebner::{ExactSsGroebnerLimits, QualifiedSsGroebnerBasis, qualify_ss_groebner_basis};
mod division;
mod gcd;
mod deflate;
pub use deflate::{ExactSsDeflationProof,QualifiedSsDeflatedSystem,qualify_ss_deflated_system};
mod pole;
pub use pole::{QualifiedSsPoleStratum,QualifiedSsPoleSaturation,qualify_ss_pole_stratum,qualify_ss_pole_saturation};
mod fiber;
pub(crate) use fiber::covers_blowup_box;
pub use fiber::{QualifiedPoleSsRootArc,qualify_pole_ss_root_arc,DeflatedSsFiberLimits,DeflatedSsFiberReport,QualifiedDeflatedSsFiber,DeflatedSsFiberResult,qualify_deflated_ss_fiber};
mod localization;
mod blowup;
pub use blowup::{QualifiedSsRootNode,QualifiedSsBlowupChart,QualifiedSsBlowupRootArc,qualify_ss_root_node,qualify_ss_blowup_chart,qualify_ss_blowup_root_arc};
mod rank_strata;
pub use rank_strata::{SsRankStrataLimits,ExactSsRankLocation,RationalSsArcGraph, QualifiedSsRankStrata,qualify_ss_rank_strata};
mod flux;
pub(crate) use flux::bound as original_polynomial_flux;

mod clock_consequence;
pub(crate) use clock_consequence::prove as prove_clock_consequence;
pub(crate) use clock_consequence::project as project_original_ss_clock;

mod third_surface;
pub use third_surface::{SsThirdSurfaceBranchLimits,SsThirdSurfaceBranchEntry,QualifiedSsThirdSurfaceBranchCensus,SsThirdSurfaceExclusionKind,QualifiedSsThirdSurfaceExclusion,SsThirdSurfaceMembershipLimits,QualifiedSsThirdSurfacePoint,QualifiedSsThirdSurfaceCandidates,qualify_ss_third_surface_candidates};
