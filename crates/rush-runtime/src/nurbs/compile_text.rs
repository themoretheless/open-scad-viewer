use super::*;

mod fields;
mod operations;
mod select;

use operations::{OpTraits, DIRECT_OPS, SUPPORTED_OPS};

pub fn compile_text(nodes: Vec<J>, parameters: &[J], root: String) -> Result<J> {
    let params = parameters
        .iter()
        .map(|p| {
            let value = p["value"].as_f64().unwrap_or(f64::NAN);
            let numeric = if let Some(unit) = p["unit"].as_str() {
                units::quantity(value, unit, s(p, "id"))
                    .map_err(|error| text_error(s(p, "id"), &error.message))?
            } else {
                Numeric {
                    value,
                    dimension: SCALAR,
                }
            };
            Ok((s(p, "id").to_owned(), numeric))
        })
        .collect::<Result<BTreeMap<_, _>>>()?;
    let (nodes, root) = select::resolve_conditionals(nodes, &params, root)?;
    let mut lowered = Vec::new();
    for mut node in nodes {
        if s(&node, "op") == "nurbs_surface" {
            node["op"] = json!("surface")
        }
        if s(&node, "op") == "nurbs_curve" {
            node["op"] = json!("curve")
        }
        let direct=DIRECT_OPS.contains(&s(&node,"op"));
        if !direct && !SUPPORTED_OPS.contains(&s(&node, "op")) {
            return Err(text_error(
                s(&node, "id"),
                &format!(
                    "Operation {} cannot be mixed with own NURBS/mesh operations",
                    s(&node, "op")
                ),
            ));
        }
        let op = OpTraits::of(s(&node, "op"));
        for (key, value) in node.as_object_mut().unwrap() {
            if op.patch_sampling && fields::lower_patch_count(key, value)? {
                continue;
            }
            if direct {
                fields::lower_direct_field(key, value, &params)?;
            } else {
                fields::lower_field(key, value, &op, &params)?;
            }
        }
        lowered.push(node)
    }
    compile(
        json!({"language":"rush/nurbs-1","units":"mm","parameters":[],"nodes":lowered,"root":root}),
    )
}
