//! Shared generator extraction for conical and cylindrical side patches.
//! The source side determines the angle and patch ownership. In particular,
//! a narrowing frustum points *towards* its axis for increasing v, so the
//! azimuth of its derivative points at the opposite patch.
use super::*;
use crate::{Model, intersections::CanonicalPlane};

mod factor;

pub(super) struct Ruling {
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub direction: [f64; 3],
    pub curve: Curve,
    pub plane_uv: Vec<PlanePatchCurve>,
    pub side_uv: Vec<CylinderPatchCurve>,
    pub contact: Contact,
    pub residual: f64,
}

pub(super) struct Section {
    pub lines: Vec<Ruling>,
    pub apex: Option<([f64; 3], [f64; 2], f64)>,
    pub tangent: bool,
    pub ambiguous: bool,
}

fn uv(plane: &CanonicalPlane, p: [f64; 3]) -> [f64; 2] {
    let d = sub(p, plane.origin);
    [
        dot(d, plane.u) / plane.u_len.powi(2),
        dot(d, plane.v) / plane.v_len.powi(2),
    ]
}
fn line<const N: usize>(p: [f64; N], q: [f64; N]) -> Result<Curve> {
    Curve::from_polyline(vec![p.to_vec(), q.to_vec()])
}

pub(super) fn section(
    planar: &Model,
    plane: &CanonicalPlane,
    wall: &Model,
    sides: [usize; 4],
    collapsed: Option<usize>,
    band: f64,
    options: Options,
) -> Result<Option<Section>> {
    let Some(roots) =
        factor::generators(planar, wall, sides, collapsed, options.parameter_tolerance)
    else {
        return Ok(None);
    };
    let mut out = Section {
        lines: Vec::new(),
        apex: None,
        tangent: false,
        ambiguous: false,
    };
    let eps = [band / plane.u_len, band / plane.v_len];
    let lift = |st: [f64; 2]| -> Result<[f64; 3]> {
        Ok(point3(
            &planar.faces[0].surface.evaluate(st[0], st[1])?.point,
        ))
    };
    if roots.is_empty()
        && let Some(j) = collapsed
    {
        let p = point3(&wall.faces[sides[0]].surface.control_points[0][j]);
        let t = uv(plane, p);
        if (0..2).any(|a| t[a] < -eps[a] || t[a] > 1. + eps[a]) {
            return Ok(Some(out));
        }
        if (0..2).any(|a| !t[a].is_finite() || t[a] <= eps[a] || t[a] >= 1. - eps[a]) {
            return Ok(None);
        }
        let residual = norm(sub(p, lift(t)?));
        if residual > options.distance_tolerance {
            return Ok(None);
        }
        out.apex = Some((p, t, residual));
    }
    for root in roots {
        let (patch, u) = root.owners[0];
        let surface = &wall.faces[patch].surface;
        let a = point3(&surface.evaluate(u, 0.)?.point);
        let b = point3(&surface.evaluate(u, 1.)?.point);
        let delta = sub(b, a);
        let length = norm(delta);
        if !length.is_finite() || length <= band {
            return Ok(None);
        }
        let direction = delta.map(|x| x / length);
        let oa = uv(plane, a);
        let ob = uv(plane, b);
        let d = [ob[0] - oa[0], ob[1] - oa[1]];
        let contact = if root.multiplicity == 2 {
            out.tangent = true;
            Contact::Tangent { multiplicity: 2 }
        } else {
            Contact::Boundary
        };
        match clip_line_rect(oa, d, 0., 1., band / length, eps) {
            LineClip::Miss => continue,
            LineClip::Tangent => {
                out.ambiguous = true;
                continue;
            }
            LineClip::Span(lo, hi) => {
                let mut residual = 0_f64;
                let mut plane_ends = [[0.; 2]; 2];
                let mut ends = [[0.; 3]; 2];
                for (i, t) in [lo, hi].into_iter().enumerate() {
                    let st: [f64; 2] = std::array::from_fn(|j| (oa[j] + t * d[j]).clamp(0., 1.));
                    let xyz = point3(&surface.evaluate(u, t)?.point);
                    residual = residual.max(norm(sub(xyz, lift(st)?)));
                    ends[i] = xyz;
                    plane_ends[i] = st;
                }
                // Matching v weights make both lifts and the world segment
                // affine. Endpoint agreement thus covers the entire segment.
                if residual > options.distance_tolerance || ends[0] == ends[1] {
                    return Ok(None);
                }
                let mut side_uv = Vec::with_capacity(root.owners.len());
                for (patch, angle) in root.owners {
                    side_uv.push(CylinderPatchCurve {
                        patch,
                        arcs: vec![line([angle, lo], [angle, hi])?],
                    });
                }
                out.lines.push(Ruling {
                    start: ends[0],
                    end: ends[1],
                    curve: line(ends[0], ends[1])?,
                    direction,
                    contact,
                    residual,
                    side_uv,
                    plane_uv: vec![PlanePatchCurve {
                        patch: 0,
                        arcs: vec![line(plane_ends[0], plane_ends[1])?],
                    }],
                });
            }
        }
    }
    Ok(Some(out))
}

/// Clip the line `foot_uv + t * dir_uv` to `[lo0, hi0]` and the unit square.
/// Returns the surviving interval, or the reason it fails: misses are
/// silent, boundary-coincident lines, band-thin clips and patch-corner
/// touches are tangencies.
enum LineClip {
    Miss,
    Tangent,
    Span(f64, f64),
}

fn clip_line_rect(
    foot_uv: [f64; 2],
    dir_uv: [f64; 2],
    lo0: f64,
    hi0: f64,
    band: f64,
    band_uv: [f64; 2],
) -> LineClip {
    let mut lo = lo0;
    let mut hi = hi0;
    for k in 0..2 {
        let f = foot_uv[k];
        let d = dir_uv[k];
        if d.abs() <= band_uv[k] {
            if f < -band_uv[k] || f > 1. + band_uv[k] {
                return LineClip::Miss;
            }
            if f.abs() <= band_uv[k] || (f - 1.).abs() <= band_uv[k] {
                return LineClip::Tangent;
            }
            continue;
        }
        let t0 = -f / d;
        let t1 = (1. - f) / d;
        lo = lo.max(t0.min(t1));
        hi = hi.min(t0.max(t1));
    }
    if hi < lo - band {
        return LineClip::Miss;
    }
    if hi - lo <= band {
        return LineClip::Tangent;
    }
    for t in [lo, hi] {
        let q = [foot_uv[0] + t * dir_uv[0], foot_uv[1] + t * dir_uv[1]];
        let near_u = q[0].abs() <= band_uv[0] || (q[0] - 1.).abs() <= band_uv[0];
        let near_v = q[1].abs() <= band_uv[1] || (q[1] - 1.).abs() <= band_uv[1];
        if near_u && near_v {
            return LineClip::Tangent;
        }
    }
    LineClip::Span(lo, hi)
}
