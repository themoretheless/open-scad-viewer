//! step v3 export algorithm: certify_step_v8_topology.
use super::*;
pub fn certify_step_v8_topology(model: &Model) -> Result<StepV8Certificate> {
    model.validate()?;
    certify_step_v8_topology_validated(model)
}

/// Certification for callers that have just validated the unchanged model
/// (the import routes validate inside `build_direct`).
pub(crate) fn certify_step_v8_topology_validated(model: &Model) -> Result<StepV8Certificate> {
    // Bind pole coverage to this exact chart. Other spherical bodies, even
    // those with identical parameter domains, cannot supply its missing arcs.
    let mut seen = BTreeMap::<u64, Vec<(usize, usize)>>::new();
    let mut owners = Vec::<Vec<usize>>::new();
    let mut regularity = Vec::new();
    for (i, face) in model.faces.iter().enumerate() {
        let s = &face.surface;
        if s.control_points.len() != 9 || s.degree_u != 2 {
            continue;
        }
        let bucket = seen.entry(surface_fingerprint(s)).or_default();
        if let Some(&(_, group)) = bucket
            .iter()
            .find(|&&(j, _)| surface_structurally_equal(s, &model.faces[j].surface))
        {
            owners[group].push(i);
        } else if let Some(evidence) = certify_periodic_surface(s)? {
            bucket.push((i, owners.len()));
            owners.push(vec![i]);
            regularity.push(evidence);
        }
    }
    for (evidence, group) in regularity.iter().zip(&owners) {
        for &side in &evidence.collapsed_boundaries {
            let low = side == "v-min";
            let boundary = evidence.parameter_v[usize::from(!low)];
            for &id in group {
                let face = &model.faces[id];
                for &wire in std::iter::once(&face.outer).chain(&face.holes) {
                    pole_coverage(model, wire, low, boundary)?;
                }
            }
        }
    }
    Ok(StepV8Certificate {
        capability: STEP_INTERCHANGE_V8_CAPABILITY,
        complete: true,
        regularity,
        sense_layers: [
            "seam/pole/hole",
            "EDGE_CURVE.same_sense",
            "ORIENTED_EDGE.orientation",
            "FACE_BOUND.orientation",
            "ADVANCED_FACE.same_sense",
            "CLOSED_SHELL face use",
            "ORIENTED_CLOSED_SHELL.orientation",
        ],
        coupled_sense_cases: 128,
        notes: vec![
            "whole_domain_homogeneous_interval_certificate",
            "collapsed_boundaries_bound_to_pole_topology",
            "lifted_periods_bound_to_seam_topology",
            "exhaustive_coupled_sense_matrix",
        ],
    })
}

/// A closed trim contained in a chart half-plane meets the bounding line
/// only on its wire. Its intersection may be empty, the complete period,
/// or several disjoint intervals (a trimmed sector). Verify each wire
/// independently so another occurrence cannot fill in a missing pole.
fn pole_coverage(model: &Model, wire: usize, low: bool, boundary: f64) -> Result<()> {
    let mut intervals = Vec::new();
    let mut contacts = Vec::new();
    for c in &model.loops[wire].coedges {
        let cp = &c.pcurve.control_points;
        let inside = |p: &Vec<f64>| {
            if low {
                p[1] > boundary
            } else {
                p[1] < boundary
            }
        };
        if cp.iter().all(inside) {
            continue;
        }
        let uv = model.coedge_uv_sampler(c)?;
        if cp.iter().all(|p| p[1] == boundary) {
            if !model.edges[c.edge].degenerate {
                return Err(refuse(
                    "STEP /8 constant pole interval lacks a collapsed edge",
                ));
            }
            // Model validation requires the entire pcurve to be a straight
            // interval and the spatial curve to equal its pole.
            let (a, b) = (uv(0.)?[0], uv(1.)?[0]);
            intervals.push([a.min(b), a.max(b)]);
            continue;
        }
        // Apart from the two endpoints all positive basis functions must
        // remain strictly on the material side. This excludes an unmarked
        // pole crossing at a knot or in the interior of a span.
        let n = cp.len();
        if cp[1..n - 1].iter().any(|p| !inside(p))
            || [&cp[0], &cp[n - 1]]
                .iter()
                .any(|p| !inside(p) && p[1] != boundary)
        {
            return Err(refuse(
                "STEP /8 cannot isolate the active pole contacts on this trim",
            ));
        }
        for t in [0., 1.] {
            let [u, v] = uv(t)?;
            if v == boundary {
                contacts.push(u)
            }
        }
    }
    intervals.sort_by(|a, b| a[0].total_cmp(&b[0]));
    contacts.sort_by(f64::total_cmp);
    let mut next = 0;
    let mut covered = f64::NEG_INFINITY;
    for u in contacts {
        while next < intervals.len() && intervals[next][0] <= u {
            covered = covered.max(intervals[next][1]);
            next += 1;
        }
        if u > covered {
            return Err(refuse(
                "STEP /8 pole topology does not cover the active collapsed parameter interval",
            ));
        }
    }
    Ok(())
}
