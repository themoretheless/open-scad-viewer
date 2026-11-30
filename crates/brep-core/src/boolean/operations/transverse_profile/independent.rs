//! Measure the material common to two independently oriented, capped profiles.
use super::*;
use num_traits::Signed;

type Point = [Q; 2];

fn clip(input: &[Point], normal: &Point, limit: &Q) -> Vec<Point> {
    let mut result = Vec::new();
    for (a, b) in input.iter().zip(input.iter().cycle().skip(1)) {
        let distance = |p: &Point| &normal[0] * &p[0] + &normal[1] * &p[1] - limit;
        let da = distance(a);
        let db = distance(b);
        if da <= Q::zero() {
            result.push(a.clone())
        }
        if da.is_positive() && db.is_negative() || da.is_negative() && db.is_positive() {
            let t = &da / (&da - &db);
            result.push(std::array::from_fn(|i| &a[i] + &t * (&b[i] - &a[i])));
        }
    }
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SectionCarrier {
    BoxMinX,
    BoxMaxX,
    LowerCap,
    UpperCap,
    MinVerticalWall,
    MaxVerticalWall,
    MinTransverseWall,
    MaxTransverseWall,
    MinTransverseCap,
    MaxTransverseCap,
}

#[derive(Clone, Debug)]
pub struct SectionCorner {
    pub point: [[f64; 2]; 3],
    pub incoming: SectionCarrier,
}

/// A CCW section in the XZ chart on a box's Y face. Each edge retains its
/// source carrier, including edges introduced by the two rational walls.
pub fn profile_box_section_loop(
    a: &Model,
    b: &Model,
    y: f64,
    x: [f64; 2],
    z: [f64; 2],
) -> Result<Option<Vec<SectionCorner>>> {
    use SectionCarrier::*;
    if !y.is_finite()
        || [x, z]
            .iter()
            .any(|r| !r[0].is_finite() || !r[1].is_finite() || r[0] >= r[1])
    {
        return Err(unproved("Invalid box section"));
    }
    a.validate()?;
    b.validate()?;
    let Some(pa) = profile(a, true)? else {
        return Ok(None);
    };
    let Some((frame, axis)) = placement::Frame::horizontal_rotation(b) else {
        return Ok(None);
    };
    let Some(pb) = profile(&frame.local(b)?, false)? else {
        return Ok(None);
    };
    let z = [z[0].max(pa.ends[0]), z[1].min(pa.ends[1])];
    if z[0] >= z[1] || y.abs() >= pa.radius.min(pb.radius) {
        return Ok(Some(vec![]));
    }
    let normal = [-axis[1].clone(), axis[0].clone()];
    let invert = |p: &Point| p.clone().map(std::ops::Neg::neg);
    let mut variants = Vec::new();
    for width in extent_with_precision::<48>(&q(pa.radius), &q(pa.weight), &q(y.abs())) {
        for reach in extent_with_precision::<48>(&q(pb.radius), &q(pb.weight), &q(y.abs())) {
            let mut corners = vec![
                ([q(x[0]), q(z[0])], BoxMinX),
                ([q(x[1]), q(z[0])], LowerCap),
                ([q(x[1]), q(z[1])], BoxMaxX),
                ([q(x[0]), q(z[1])], UpperCap),
            ];
            for (direction, limit, carrier) in [
                ([q(-1.), q(0.)], width.clone(), MinVerticalWall),
                ([q(1.), q(0.)], width.clone(), MaxVerticalWall),
                (axis.clone(), q(pb.ends[1]), MaxTransverseCap),
                (invert(&axis), q(-pb.ends[0]), MinTransverseCap),
                (normal.clone(), reach.clone(), MaxTransverseWall),
                (invert(&normal), reach, MinTransverseWall),
            ] {
                let mut clipped = Vec::new();
                for ((p, _), (r, edge)) in corners.iter().zip(corners.iter().cycle().skip(1)) {
                    let distance =
                        |pt: &Point| &direction[0] * &pt[0] + &direction[1] * &pt[1] - &limit;
                    let u = distance(p);
                    let v = distance(r);
                    if (u.is_positive() && !v.is_positive()) || (u.is_negative() && v.is_positive())
                    {
                        let t = &u / (&u - &v);
                        let hit = std::array::from_fn(|i| &p[i] + &t * (&r[i] - &p[i]));
                        clipped.push((hit, if u.is_positive() { carrier } else { *edge }));
                    }
                    if v.is_negative() || (v.is_zero() && !u.is_positive()) {
                        clipped.push((r.clone(), *edge));
                    }
                }
                corners = clipped;
            }
            if !corners.is_empty() {
                let area2: Q = corners.iter().zip(corners.iter().cycle().skip(1))
                    .map(|((p,_),(r,_))| &p[0]*&r[1] - &p[1]*&r[0]).sum();
                if !area2.is_positive() { return Ok(None); }
            }
            variants.push(corners);
        }
    }
    let mut result = Vec::new();
    for corners in &variants[1..] {
        if !corners
            .iter()
            .map(|c| c.1)
            .eq(variants[0].iter().map(|c| c.1))
        {
            return Ok(None);
        }
    }
    // For a fixed pair of incident carriers each coordinate is affine in
    // the two widths. Its extrema therefore occur at the four corners.
    for (i, (_, incoming)) in variants[0].iter().enumerate() {
        let coord = |axis: usize| {
            let mut vals = variants
                .iter()
                .map(|v| v[i].0[axis].clone())
                .collect::<Vec<_>>();
            vals.sort();
            super::independent_ports::outward(&[vals[0].clone(), vals[3].clone()])
        };
        result.push(SectionCorner {
            point: [coord(0)?, [y, y], coord(1)?],
            incoming: *incoming,
        });
    }
    Ok(Some(result))
}

/// The first extrusion is vertical. The second axis lies in the XZ plane,
/// with its cross-section centered on that axis through the origin.
/// Both finite end caps participate. A volume alone does not certify a BRep.
pub fn independent_profile_intersection_volume(
    a: &Model,
    b: &Model,
    tolerance: f64,
) -> Result<Option<[f64; 2]>> {
    profile_volume(a,b,None,tolerance)
}

/// Volume common to two qualified profiles and a finite world-axis box.
pub fn independent_box_intersection_volume(a: &Model, b: &Model, lo: [f64;3], hi: [f64;3], tolerance:f64) -> Result<Option<[f64;2]>> {
    if (0..3).any(|i| !lo[i].is_finite() || !hi[i].is_finite() || lo[i]>=hi[i]) {
        return Err(unproved("Invalid clipping box"));
    }
    profile_volume(a,b,Some([lo,hi]),tolerance)
}

fn profile_volume(a:&Model,b:&Model,bounds:Option<[[f64;3];2]>,tolerance:f64)->Result<Option<[f64;2]>> {
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(unproved("Invalid volume tolerance"));
    }
    a.validate()?;
    b.validate()?;
    let Some(pa) = profile(a, true)? else {
        return Ok(None);
    };
    let Some((frame, axis)) = placement::Frame::horizontal_rotation(b) else {
        return Ok(None);
    };
    let Some(pb) = profile(&frame.local(b)?, false)? else {
        return Ok(None);
    };
    let normal = [-axis[1].clone(), axis[0].clone()];
    let negative = |p: &Point| p.clone().map(std::ops::Neg::neg);
    let area = |x: &Q, r: &Q| {
        let [mut lo, mut hi] = pa.ends.map(q);
        let (mut left,mut right)=(-x,x.clone());
        if let Some([lower,upper])=bounds {
            left=left.max(q(lower[0]));
            right=right.min(q(upper[0]));
            lo=lo.max(q(lower[2]));
            hi=hi.min(q(upper[2]));
            if lo>=hi || left>=right { return Q::zero(); }
        }
        let polygon = [
            [left.clone(), lo.clone()],
            [right.clone(), lo],
            [right, hi.clone()],
            [left, hi],
        ];
        let p = clip(&polygon, &axis, &q(pb.ends[1]));
        let p = clip(&p, &negative(&axis), &q(-pb.ends[0]));
        let p = clip(&p, &normal, r);
        let p = clip(&p, &negative(&normal), r);
        p.iter()
            .zip(p.iter().cycle().skip(1))
            .map(|(a, b)| &a[0] * &b[1] - &a[1] * &b[0])
            .sum::<Q>()
            .abs()
            / q(2.)
    };
    let (ra, rb, wa, wb) = (q(pa.radius), q(pb.radius), q(pa.weight), q(pb.weight));
    let section = |y: &Q| {
        let x = extent(&ra, &wa, y);
        let z = extent(&rb, &wb, y);
        std::array::from_fn(|i| area(&x[i], &z[i]))
    };
    if let Some([lo,hi])=bounds {
        let limit=ra.clone().min(rb.clone());
        let mut total=[Q::zero(),Q::zero()];
        for (a,b) in [(lo[1],hi[1]),(-hi[1],-lo[1])] {
            let start=q(a.max(0.));
            let end=q(b).min(limit.clone());
            if start>=end || section(&start)[1].is_zero() {continue;}
            let part=integrate_nested_sections(&(end-&start),1,tolerance/3.,|y|section(&(y+&start)))?;
            total[0]+=q(part[0]); total[1]+=q(part[1]);
        }
        if total[1].is_zero(){return Ok(Some([0.;2]));}
        let result=super::independent_ports::outward(&total)?;
        if (result[1]-result[0]).next_up()>tolerance {return Err(unproved("Box volume tolerance exceeded"));}
        return Ok(Some(result));
    }
    if section(&Q::zero())[1].is_zero() {
        return Ok(Some([0.; 2]));
    }
    integrate_nested_sections(&ra.clone().min(rb.clone()), 2, tolerance, section).map(Some)
}

pub struct IndependentProfileIntersection {
    sources:[Model;2],
    pub topology: ProfileBoundary,
    pub volume_bounds: [f64; 2],
    vertical: Profile,
    transverse: Profile,
    axis: [Q; 2],
}

impl IndependentProfileIntersection {
    /// World-space enclosure in the common stored direction, from -y to +y.
    pub fn edge_point_bounds(&self, edge: usize, t: f64) -> Result<[[f64; 2]; 3]> {
        if edge >= 3 || !(0.0..=1.0).contains(&t) {
            return Err(unproved("Invalid independent trim clock"));
        }
        if t == 0. || t == 1. {
            return Ok(self.topology.vertices[usize::from(t == 1.)].point);
        }
        self.edge_interior(edge,t,self.topology.vertices[1].point[1].map(q))
    }

    fn edge_interior(&self,edge:usize,t:f64,port:[Q;2])->Result<[[f64;2];3]> {
        let [c, s] = &self.axis;
        let h = q(self.vertical.ends[0]);
        let rb = q(self.transverse.radius);

        let clock = q(t);
        let interp = |a: [Q; 2], b: [Q; 2], t: Q| {
            std::array::from_fn::<_, 2, _>(|i| &a[i] * (q(1.) - &t) + &b[i] * &t)
        };
        let neg = |v: [Q; 2]| [-v[1].clone(), -v[0].clone()];
        let tip = [rb.clone(), rb.clone()];
        let (y, positive) = if edge == 0 {
            (interp(neg(port.clone()), port, clock), true)
        } else if t <= 0.25 {
            (interp(neg(port), neg(tip), clock * q(4.)), false)
        } else if t >= 0.75 {
            (interp(tip, port, clock * q(4.) - q(3.)), false)
        } else {
            (interp(neg(tip.clone()), tip, clock * q(2.) - q(0.5)), true)
        };
        let ymin = y[0].abs().min(y[1].abs());
        let ymin = if y[0] <= Q::zero() && y[1] >= Q::zero() {
            Q::zero()
        } else {
            ymin
        };
        let ymax = y[0].abs().max(y[1].abs());
        let width = |p: &Profile| {
            [
                extent(&q(p.radius), &q(p.weight), &ymax)[0].clone(),
                extent(&q(p.radius), &q(p.weight), &ymin)[1].clone(),
            ]
        };
        let mut x = width(&self.vertical);
        let mut z = [h.clone(), h.clone()];
        if edge != 0 {
            let n = width(&self.transverse);
            let n = if positive { n } else { neg(n) };
            if edge == 1 {
                x = std::array::from_fn(|i| (c * &h - &n[1 - i]) / s)
            } else {
                z = std::array::from_fn(|i| (s * &x[i] + &n[i]) / c)
            }
        }
        let mut result = [[0.; 2]; 3];
        for (out, span) in result.iter_mut().zip([x, y, z]) {
            *out = super::independent_ports::outward(&span)?;
        }
        Ok(result)
    }
}

/// Closed common material when the lower cap clips one connected wall/wall
/// arc and the opposite cap and both ends of the rotated extrusion clear it.
pub fn intersect_independent_profiles(
    a: &Model,
    b: &Model,
    tolerance: f64,
) -> Result<Option<IndependentProfileIntersection>> {
    a.validate()?;
    b.validate()?;
    let Some(pa) = profile(a, true)? else {
        return Ok(None);
    };
    let Some((frame, [c, s])) = placement::Frame::horizontal_rotation(b) else {
        return Ok(None);
    };
    let Some(pb) = profile(&frame.local(b)?, false)? else {
        return Ok(None);
    };
    let (ra, rb, h) = (q(pa.radius), q(pb.radius), q(pa.ends[0]));
    if c <= Q::zero() || s <= Q::zero() || h <= Q::zero() || ra <= rb {
        return Ok(None);
    }
    // On A's disk, x is between -ra and ra. On B's wall the
    // normal coordinate n=-sx+cz lies between -rb and rb. Thus
    // B's axial coordinate (x+sn)/c cannot meet either finite cap.
    let reach = (&ra + &s * &rb) / &c;
    if q(pb.ends[0]) >= -&reach || q(pb.ends[1]) <= reach || q(pa.ends[1]) * &c <= &s * &ra + &rb {
        return Ok(None);
    }
    let ch = &c * &h;
    let x_at_tip = extent(&ra, &q(pa.weight), &rb);
    // At y=0 both left-wall shores are below the cap; exactly the
    // upper right shore is above. At |y|=rb the two right shores
    // meet above it. The complete cap census below excludes extra
    // crossings between those samples (including even contacts).
    if &rb - &s * &ra >= ch
        || &s * &ra - &rb >= ch
        || &s * &ra + &rb <= ch
        || &s * &x_at_tip[0] <= ch
    {
        return Ok(None);
    }
    let Some([lower, upper]) = super::independent_ports::simple_cap_ports(a, b)? else {
        return Ok(None);
    };
    if !upper.is_empty()
        || lower.len() != 2
        || lower
            .iter()
            .any(|p| p[0][0] <= 0. || &ch - &s * q(p[0][0]) >= Q::zero())
        || lower[0][1][1] >= 0.
        || lower[1][1][0] <= 0.
    {
        return Ok(None);
    }
    let Some(volume_bounds) = independent_profile_intersection_volume(a, b, tolerance)? else {
        return Ok(None);
    };
    if volume_bounds[0] <= 0. {
        return Ok(None);
    }
    let carriers = [(&a, pa.cap), (&a, pa.wall), (&b, pb.wall)];
    let mut loops = Vec::new();
    let mut faces = Vec::new();
    let mut uses = Vec::new();
    // Directed outwards on the lower cap, its right rim runs from +y
    // to -y. The three material patches then induce the other uses.
    for (face, ((source, id), pair)) in carriers
        .into_iter()
        .zip([
            [(0, true), (1, false)],
            [(0, false), (2, true)],
            [(2, false), (1, true)],
        ])
        .enumerate()
    {
        let reversed = source.shells[0]
            .faces
            .iter()
            .find(|u| u.face == id)
            .ok_or_else(|| unproved("Missing independent profile face"))?
            .reversed;
        let mut coedges: Vec<_> = pair
            .map(|(edge, rev)| Coedge::new(edge, rev ^ reversed, edge))
            .into();
        if reversed {
            coedges.reverse()
        }
        loops.push(Loop { coedges });
        faces.push(Face {
            surface: source.faces[id].surface.clone(),
            outer: face,
            holes: vec![],
        });
        uses.push(FaceUse { face, reversed });
    }
    let topology = ProfileBoundary {
        vertices: lower.into_iter().map(|point| Vertex { point }).collect(),
        edges: [
            "independent:cap-first-wall:right",
            "independent:cap-second-wall:left-arc",
            "independent:wall-wall:right-arc",
        ]
        .map(|curve| Edge {
            vertices: [0, 1],
            curve,
            degenerate: false,
        })
        .into(),
        loops,
        faces,
        shells: vec![Shell {
            closed: true,
            faces: uses,
        }],
        bodies: vec![Body {
            outer_shell: 0,
            inner_shells: vec![],
        }],
        tolerance_mm: a.tolerance_mm.max(b.tolerance_mm),
    };
    topology.validate_topology_with_vertices(|_| Ok(()))?;
    Ok(Some(IndependentProfileIntersection {
        sources:[a.clone(),b.clone()],
        topology,
        volume_bounds,
        vertical: pa,
        transverse: pb,
        axis: [c, s],
    }))
}

mod material_cells;
pub(super) use material_cells::{axial_stations,full_width_stations};
mod deep_pocket;
pub use deep_pocket::IndependentDeepPocket;

pub use material_cells::{IndependentAxialSplit,IndependentSidePocket};
