//! Unresolved queries intentionally omit the contact arrays. This prevents a
//! consumer from mistaking lack of coverage for a proof of disjointness.
use super::*;
use bridge_codec::{json, require_exact_fields};
use nurbs_core::surface::Surface;
use queries::nurbs_ss::{quadratic_plane_contacts, quadratic_sheet_contacts};

pub(super) fn run(v: &Value, options: Options) -> Result<Value> {
    let plane = v.get("plane").is_some();
    if plane == v.get("second").is_some() {
        return Err(input("Supply exactly one plane or second surface"));
    }
    let mut keys = vec!["op", "surface", if plane { "plane" } else { "second" }];
    if let Some(o) = v.get("options") {
        keys.push("options");
        let object = o
            .as_object()
            .ok_or_else(|| input("Invalid contact options"))?;
        if object.keys().any(|name| {
            !matches!(
                name.as_str(),
                "distanceTolerance" | "parameterTolerance" | "maxBoxes" | "maxDepth"
            )
        }) {
            return Err(input("Unknown quadratic contact option"));
        }
    }
    require_exact_fields(v, &keys, "quadratic contact")?;
    let s: Surface = field(v, "surface")?;
    let section = if plane {
        require_exact_fields(&v["plane"], &["normal", "offset"], "contact plane")?;
        quadratic_plane_contacts(&s, field(v, "plane")?, options)?
    } else {
        quadratic_sheet_contacts(&s, &field(v, "second")?, options)?
    };
    let Some(section) = section else {
        return Ok(json!({"status":"unresolved","permitsTopologyChange":false}));
    };
    let mut points = Vec::new();
    for p in section.points {
        let sample = s.evaluate_validated(p.first[0], p.first[1])?.point;
        points.push(json!({
            "first":p.first,"second":p.second,"sample":sample,"multiplicity":p.multiplicity,
            "uvErrorUpper":p.uv_error_upper,"imageErrorUpper":p.image_error_upper
        }));
    }
    let label = |axis| if axis == 0 { "u" } else { "v" };
    let first_axis = section.branches.first().map_or(section.axis, |b| b.axis);
    let axis = if section.branches.iter().any(|arc| arc.axis != first_axis) {
        "mixed"
    } else {
        label(first_axis)
    };
    let branches = section
        .branches
        .into_iter()
        .map(|path| {
            json!({
                "axis":label(path.axis),
                "first":path.first,"second":path.second,"multiplicity":path.multiplicity,
                "uvErrorUpper":path.uv_error_upper,"imageErrorUpper":path.image_error_upper
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({"status":"resolved","permitsTopologyChange":false,
        "axis":axis,"boxesVisited":section.boxes_visited,"points":points,"branches":branches}))
}
