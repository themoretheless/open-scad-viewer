//! Profile both mouths of a coaxial through bore and optionally cut an
//! enclosed annular channel. All checks use the stored wall surfaces. A
//! channel leaves a thicker tooth region and is not a uniform tooth offset.
use super::*;
use crate::analytic::bore::{MeridianSpan, annular_channel, bore_tool};
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy)]
pub enum BoreEnd {
    Sharp,
    Round { radius_mm: f64 },
    Chamfer { width_mm: f64, depth_mm: f64 },
    Counterbore { radius_mm: f64, depth_mm: f64 },
}

#[derive(Debug, Clone, Copy)]
pub struct AnnularChannel {
    /// Inner and outer radii, measured from the axis.
    pub radii_mm: [f64; 2],
    /// Lower and upper elevations in the original part coordinates.
    pub z_mm: [f64; 2],
}

#[derive(Debug, Clone, Copy)]
pub struct BoreFinish {
    /// Radius of the cylindrical wall on the input part.
    pub bore_radius_mm: f64,
    /// Lower and upper ends, respectively.
    pub ends: [BoreEnd; 2],
    pub channel: Option<AnnularChannel>,
}

#[derive(Debug, Clone)]
pub struct FinishedBore {
    pub model: Model,
    pub cap_faces: [usize; 2],
    pub wall_faces: Vec<usize>,
    pub height_mm: f64,
    pub exterior_radius_lower_mm: f64,
    pub bore_radius_upper_mm: f64,
    pub radial_clearance_lower_mm: f64,
    /// Integral of the ideal meridian in excess of the cylindrical bore.
    pub end_cut_mm3: [f64; 2],
    pub channel_volume_mm3: f64,
}

fn refuse(s: &str) -> Error {
    Error::new("BREP_BORE_FINISH_REFUSED", s)
}
fn require(ok: bool, s: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(refuse(s)) }
}

fn ends(m: &Model) -> Result<([usize; 2], f64)> {
    let mut ids: Vec<_> = m
        .faces
        .iter()
        .enumerate()
        .filter_map(|(i, f)| (!f.holes.is_empty()).then_some(i))
        .collect();
    require(
        ids.len() == 2 && m.bodies.len() == 1 && m.shells.len() == 1 && m.shells[0].closed,
        "Need one solid and two holed caps",
    )?;
    let z = |i: usize| m.faces[i].surface.control_points[0][0][2];
    ids.sort_by(|&a, &b| z(a).total_cmp(&z(b)));
    let [a, b] = [ids[0], ids[1]];
    let h = z(b);
    require(
        z(a) == 0.
            && h > 64. * m.tolerance_mm
            && h <= 1e6
            && m.faces.iter().all(|f| {
                f.surface
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| (0.0..=h).contains(&p[2]))
            }),
        "Bore stock must occupy the slab from zero to the upper cap",
    )?;
    Ok(([a, b], h))
}

fn radial(s: &crate::Face) -> Result<[f64; 2]> {
    piecewise_axis_radius_bounds(&s.surface, 2, [0.; 3], 256)?
        .ok_or_else(|| refuse("Unresolved bore clearance"))
}

fn span(start: [f64; 2], end: [f64; 2]) -> MeridianSpan {
    MeridianSpan {
        start,
        end,
        corner: None,
    }
}

impl BoreEnd {
    // Work bottom-up on a local (radius, depth) half-plane. Reverse these
    // spans after reflecting the upper end about the stock mid-plane.
    fn profile(self, r: f64, min: f64) -> Result<(Vec<MeridianSpan>, f64)> {
        let valid = |d: f64| d.is_finite() && d >= min && d <= 1e6;
        let cut = match self {
            Self::Sharp => (vec![], 0.),
            Self::Round { radius_mm: d } => {
                require(valid(d), "Invalid bore round radius")?;
                let arc = MeridianSpan {
                    start: [r + d, 0.],
                    end: [r, d],
                    corner: Some([r, 0.]),
                };
                (
                    vec![arc],
                    PI * d * d * ((2. - PI / 2.) * r + (5. / 3. - PI / 2.) * d),
                )
            }
            Self::Chamfer {
                width_mm: w,
                depth_mm: d,
            } => {
                require(valid(w) && valid(d), "Invalid bore chamfer")?;
                (vec![span([r + w, 0.], [r, d])], PI * d * w * (r + w / 3.))
            }
            Self::Counterbore {
                radius_mm: b,
                depth_mm: d,
            } => {
                require(
                    valid(b - r) && valid(d),
                    "A counterbore needs a larger radius and positive depth",
                )?;
                (
                    vec![span([b, 0.], [b, d]), span([b, d], [r, d])],
                    PI * d * (b - r) * (b + r),
                )
            }
        };
        Ok(cut)
    }
}

fn meridian(plan: &BoreFinish, h: f64, min: f64) -> Result<(Vec<MeridianSpan>, [f64; 2])> {
    let r = plan.bore_radius_mm;
    require((min..=1e6).contains(&r), "Invalid original bore radius")?;
    let (mut p, low) = plan.ends[0].profile(r, min)?;
    let (q, high) = plan.ends[1].profile(r, min)?;
    let reflect = |[a, z]: [f64; 2]| [a, h - z];
    let a = p.last().map_or([r, 0.], |s| s.end);
    let b = q.last().map_or([r, h], |s| reflect(s.end));
    require(
        b[1] - a[1] > min,
        "Bore end treatments consume the cylindrical land",
    )?;
    p.push(span(a, b));
    p.extend(q.iter().rev().map(|s| MeridianSpan {
        start: reflect(s.end),
        end: reflect(s.start),
        corner: s.corner.map(reflect),
    }));
    Ok((p, [low, high]))
}

fn clearance(a: f64, b: f64) -> f64 {
    (b - a).next_down()
}

/// Retain all outside surfaces. Both caps must be affine and horizontal.
/// As with the cylindrical Boolean, the input must already be a solid. The
/// clearance here concerns the replacement and does not qualify unrelated
/// self-intersections on the exterior.
pub fn finish_bore(source: &Model, plan: &BoreFinish) -> Result<FinishedBore> {
    source.validate_continuous(1_000_000)?;
    let tol = source.tolerance_mm;
    let min = (64. * tol).max(1e-5);
    let (caps, h) = ends(source)?;
    let old = super::super::through_wall::between_holes(source, 0, caps.map(|cap| (cap, 0)))?;
    let (profile, volumes) = meridian(plan, h, min)?;
    let mut exterior = f64::INFINITY;
    for (i, f) in source.faces.iter().enumerate() {
        if !caps.contains(&i) && old.binary_search(&i).is_err() {
            exterior = exterior.min(radial(f)?[0]);
        }
    }
    let tool = bore_tool(&profile, tol)?;
    let mut upper = 0_f64;
    for f in &tool.faces {
        if ![0., h].iter().any(|z| {
            f.surface
                .control_points
                .iter()
                .flatten()
                .all(|p| p[2] == *z)
        }) {
            upper = upper.max(radial(f)?[1]);
        }
    }
    let mut margin = clearance(upper, exterior);
    require(
        exterior.is_finite() && upper > 0. && margin > min,
        "Bore finish reaches the external wall",
    )?;
    let mut model = graft(
        source,
        caps,
        h,
        Region::Outside,
        &tool,
        Some(plan.bore_radius_mm),
    )?;
    let (caps, _) = ends(&model)?;
    let wall = super::super::through_wall::between_holes(&model, 0, caps.map(|cap| (cap, 0)))?;
    let mut channel_volume = 0.;
    if let Some(channel) = plan.channel {
        let [a, b] = channel.radii_mm;
        let [l, u] = channel.z_mm;
        require(
            a.is_finite()
                && b.is_finite()
                && b - a > min
                && a > upper
                && b < exterior
                && l > min
                && u < h - min
                && u - l > min,
            "Annular channel lies outside the available material",
        )?;
        let void = annular_channel([a, b], [l, u], tol)?;
        // Bound the actual rational circles, not just their nominal radii.
        // The annular end faces are planes trimmed between these same rims.
        for f in &void.faces {
            if f.holes.is_empty() {
                let [r, s] = radial(f)?;
                margin = margin.min(clearance(upper, r)).min(clearance(s, exterior));
            }
        }
        require(
            margin > min,
            "Annular channel leaves insufficient radial stock",
        )?;
        channel_volume = PI * (b - a) * (b + a) * (u - l);
        model = crate::imprint_pipeline::cavity(&model, &void, tol)?;
    }
    let check = model.validate_continuous(1_000_000)?;
    require(
        check.boundary_edge_count == 0 && model.persistent_naming_complete(),
        "Incomplete bore boundary or naming",
    )?;
    Ok(FinishedBore {
        model,
        cap_faces: caps,
        wall_faces: wall,
        height_mm: h,
        exterior_radius_lower_mm: exterior,
        bore_radius_upper_mm: upper,
        radial_clearance_lower_mm: margin,
        end_cut_mm3: volumes,
        channel_volume_mm3: channel_volume,
    })
}
