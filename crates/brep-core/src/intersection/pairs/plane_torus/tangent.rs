//! An axial extremum is one double parallel. Each quadrant occurs twice
//! on the source torus. Keep both parameter preimages of every interval.
use super::torus_patch_curve::{TorusCircleSection, circle_components, plane_uv_metric};
use super::*;

pub(super) fn ring(
    planar: &Model,
    model: &Model,
    plane: &CanonicalPlane,
    torus: &CanonicalTorus,
    h: f64,
    rect: &[plane_sphere::Halfplane2; 4],
    options: Options,
    visited: &mut usize,
) -> Result<Option<Vec<PlaneTorusComponent>>> {
    let row = if h.is_sign_positive() { 1 } else { 3 };
    if plane_support::double_ring(planar, model, torus, row, options, visited).is_none() {
        return Ok(None);
    }
    let center = std::array::from_fn(|k| torus.center[k] + h * torus.axis[k]);
    let radius = torus.major;
    let [w1, w2] = torus.frame.map(|a| a.map(|x| x * radius));
    let (uv_center, uv_w1, uv_w2) = plane_uv_metric(plane, center, w1, w2);
    let (clip, tangent) = clip_ellipse(uv_center, uv_w1, uv_w2, rect);
    if tangent {
        return Ok(None);
    }
    let section = TorusCircleSection {
        center,
        radius,
        w1,
        w2,
        clip,
        uv_center,
        uv_w1,
        uv_w2,
    };
    let mut parts = circle_components(torus, plane, section, &|_, _| Vec::new())?;
    let mut wall = conic_lifts::Wall::ring(model, torus, row, options, *visited);
    for part in &mut parts {
        let PlaneTorusComponent::Circle {
            curve,
            torus_uv,
            contact,
            max_sample_residual,
            ..
        } = part
        else {
            return Ok(None);
        };
        if !max_sample_residual.is_finite() || *max_sample_residual > options.distance_tolerance {
            return Ok(None);
        }
        let Some(lifts) = wall.lift(curve, visited) else {
            return Ok(None);
        };
        *contact = Contact::Tangent { multiplicity: 2 };
        for lift in lifts {
            let patch = lift.patch;
            let Some(i) = torus.patches[row].iter().position(|&p| p == patch) else {
                return Ok(None);
            };
            let mut adjacent = lift.arcs.clone();
            for a in &mut adjacent {
                for p in &mut a.control_points {
                    p[1] = 1.
                }
            }
            // double_ring proved that the v=1 chart edge has exactly
            // the same positions, weights and parameter as its v=0 twin.
            torus_uv.push(TorusPatchCurve {
                patch,
                arcs: lift.arcs,
            });
            torus_uv.push(TorusPatchCurve {
                patch: torus.patches[row - 1][i],
                arcs: adjacent,
            });
        }
    }
    Ok(Some(parts))
}
