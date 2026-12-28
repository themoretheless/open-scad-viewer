//! Assemblies and constrained sketches written as records.
use super::*;

pub(super) const OPS: &[&str] = &["assembly", "sketch"];

type Fields = Map<String, V>;

/// A record whose fields are taken one by one, so that a leftover is a mistake.
struct Record {
    owner: String,
    fields: Fields,
}

impl Record {
    fn new(owner: impl Into<String>, value: V) -> R<Self> {
        let owner = owner.into();
        match value {
            V::Record(fields, ..) => Ok(Self { owner, fields }),
            _ => Err(crate::error(format!(
                "{owner} must be a record such as {{name: value}}"
            ))),
        }
    }

    fn take(&mut self, name: &str) -> Option<V> {
        self.fields.shift_remove(name)
    }

    fn need(&mut self, name: &str) -> R<V> {
        self.take(name)
            .ok_or_else(|| crate::error(format!("{} needs {name}", self.owner)))
    }

    /// The name in quotes that a field holds.
    fn name(&mut self, field: &str) -> R<String> {
        let value = self.need(field)?;
        text(&format!("{}: {field}", self.owner), value)
    }

    fn raw(&mut self, name: &str) -> R<Option<J>> {
        self.take(name).map(raw).transpose()
    }

    fn truth(&mut self, name: &str) -> R<Option<bool>> {
        // `true` and `false` arrive as one and zero.
        match self.raw(name)?.map(|v| v.as_f64()) {
            None => Ok(None),
            Some(Some(1.)) => Ok(Some(true)),
            Some(Some(0.)) => Ok(Some(false)),
            _ => Err(crate::error(format!(
                "{}: {name} must be true or false",
                self.owner
            ))),
        }
    }

    fn end(self) -> R<()> {
        match self.fields.keys().next() {
            Some(name) => Err(crate::error(format!("{} does not take {name}", self.owner))),
            None => Ok(()),
        }
    }
}

fn text(owner: &str, value: V) -> R<String> {
    match value {
        V::Json(j) if j["text"].is_string() => Ok(s(&j, "text").to_owned()),
        _ => Err(crate::error(format!("{owner} must be a name in quotes"))),
    }
}

fn texts(owner: &str, value: V) -> R<Vec<String>> {
    match value {
        V::Array(items) => items.into_iter().map(|item| text(owner, item)).collect(),
        value => Ok(vec![text(owner, value)?]),
    }
}

fn items(owner: &str, value: V) -> R<Vec<V>> {
    match value {
        V::Array(items) => Ok(items),
        _ => Err(crate::error(format!("{owner} must be a list"))),
    }
}

/// `"component.anchor"`
fn place(owner: &str, value: V) -> R<(String, String)> {
    let name = text(owner, value)?;
    match name.split_once('.') {
        Some((component, anchor)) if !component.is_empty() && !anchor.is_empty() => {
            Ok((component.to_owned(), anchor.to_owned()))
        }
        _ => Err(crate::error(format!(
            "{owner} must name a component and its anchor, such as \"base.top\""
        ))),
    }
}

fn zero() -> J {
    json!([0, 0, 0])
}

fn anchor(owner: &str, id: &str, value: V) -> R<J> {
    if matches!(value, V::Array(_)) {
        return Ok(json!({"id": id, "origin": raw(value)?, "rotation": zero()}));
    }
    let mut record = Record::new(format!("{owner} anchor {id}"), value)?;
    let origin = record.raw("at")?.unwrap_or_else(zero);
    let rotation = record.raw("turn")?.unwrap_or_else(zero);
    record.end()?;
    Ok(json!({"id": id, "origin": origin, "rotation": rotation}))
}

/// `mass: 120`, or `mass: {grams: 120, center: [x, y, z], inertia: [x, y, z]}`.
fn mass_of(owner: &str, value: V) -> R<J> {
    if !matches!(value, V::Record(..)) {
        return Ok(json!({"grams": raw(value)?, "center": zero()}));
    }
    let mut record = Record::new(format!("{owner} mass"), value)?;
    let mut mass = json!({
        "grams": raw(record.need("grams")?)?,
        "center": record.raw("center")?.unwrap_or_else(zero),
    });
    if let Some(inertia) = record.raw("inertia")? {
        mass["inertia"] = inertia;
    }
    record.end()?;
    Ok(mass)
}

/// `hinge: angle` or `slide: length` with `limits`, `free` and `friction`.
fn joint(record: &mut Record) -> R<Option<J>> {
    let (kind, position) = match (record.raw("hinge")?, record.raw("slide")?) {
        (None, None) => return Ok(None),
        (Some(position), None) => ("revolute", position),
        (None, Some(position)) => ("slider", position),
        _ => {
            return Err(crate::error(format!(
                "{} turns or slides, not both",
                record.owner
            )));
        }
    };
    let limits = record.need("limits")?;
    let V::Array(mut limits) = limits else {
        return Err(crate::error(format!(
            "{}: limits must be [lowest, highest]",
            record.owner
        )));
    };
    let (Some(max), Some(min), None) = (limits.pop(), limits.pop(), limits.pop()) else {
        return Err(crate::error(format!(
            "{}: limits must be [lowest, highest]",
            record.owner
        )));
    };
    let mut joint = json!({"kind": kind, "position": position, "min": raw(min)?, "max": raw(max)?});
    if record.truth("free")? == Some(true) {
        joint["free"] = json!(true);
    }
    if let Some(friction) = record.raw("friction")? {
        joint["friction"] = friction;
    }
    Ok(Some(joint))
}

/// One constraint: the name of the rule leads to what it holds.
fn rule(number: usize, value: V) -> R<J> {
    let mut record = Record::new(format!("Sketch rule {number}"), value)?;
    const NAMED: &[(&str, &[&str])] = &[
        ("fix", &["point"]),
        ("horizontal", &["a", "b"]),
        ("vertical", &["a", "b"]),
        ("coincident", &["a", "b"]),
        ("distance", &["a", "b"]),
        ("parallel", &["a", "b", "c", "d"]),
        ("perpendicular", &["a", "b", "c", "d"]),
        ("equal_length", &["a", "b", "c", "d"]),
        ("radius", &["circle"]),
        ("concentric", &["a", "b"]),
        ("equal_radius", &["a", "b"]),
        ("point_on_circle", &["point", "circle"]),
        ("tangent_line_circle", &["a", "b", "circle"]),
        ("tangent_circles", &["a", "b"]),
    ];
    let known = |(name, _): &&(&str, &[&str])| record.fields.contains_key(*name);
    let Some((kind, roles)) = NAMED.iter().find(known) else {
        let names: Vec<_> = NAMED.iter().map(|(name, _)| *name).collect();
        return Err(crate::error(format!(
            "{} needs one of {}",
            record.owner,
            names.join(", ")
        )));
    };
    let owner = format!("{} {kind}", record.owner);
    let held = texts(&owner, record.need(kind)?)?;
    if held.len() != roles.len() {
        return Err(crate::error(format!("{owner} holds {} names", roles.len())));
    }
    let id = match record.take("id") {
        Some(id) => text(&owner, id)?,
        None => format!("rule{number}"),
    };
    let mut out = json!({"id": id, "kind": *kind});
    for (role, name) in roles.iter().zip(held) {
        out[*role] = json!(name);
    }
    match *kind {
        "fix" => out["at"] = raw(record.need("at")?)?,
        "distance" | "radius" => out["value"] = raw(record.need("value")?)?,
        "tangent_circles" => out["internal"] = json!(record.truth("internal")? == Some(true)),
        _ => {}
    }
    record.end()?;
    Ok(out)
}

impl Compiler {
    pub(super) fn assembly_operation(
        &mut self,
        name: &str,
        input: Option<String>,
        args: Vec<(Option<String>, V)>,
    ) -> R<V> {
        if input.is_some() {
            return Err(crate::error(format!(
                "{name} does not follow geometry, it starts it"
            )));
        }
        let mut fields = Map::new();
        for (key, value) in args {
            let key = key.ok_or_else(|| crate::error(format!("{name} takes named arguments")))?;
            if fields.insert(key.clone(), value).is_some() {
                return Err(crate::error(format!("{name} has two arguments {key}")));
            }
        }
        let record = Record {
            owner: name.to_owned(),
            fields,
        };
        if name == "sketch" {
            self.sketch(record)
        } else {
            self.assembly(record)
        }
    }

    fn assembly(&mut self, mut record: Record) -> R<V> {
        let close = record.take("close");
        let mut components = Vec::with_capacity(record.fields.len());
        for (id, value) in record.fields {
            components.push(self.component(&id, value)?);
        }
        if components.is_empty() {
            return Err(crate::error("assembly needs components"));
        }
        let mut node = json!({"op": "assembly", "components": components});
        if let Some(close) = close {
            let closures = items("close", close)?
                .into_iter()
                .enumerate()
                .map(|(i, value)| closure(i + 1, value))
                .collect::<R<Vec<_>>>()?;
            node["closures"] = json!(closures);
        }
        self.add(node)
    }

    fn component(&mut self, id: &str, value: V) -> R<J> {
        let mut record = Record::new(format!("Component {id}"), value)?;
        let part = record.need("part")?;
        let input = self.geometry(part)?;
        let anchors = match record.take("anchors") {
            Some(anchors) => Record::new(format!("{} anchors", record.owner), anchors)?
                .fields
                .into_iter()
                .map(|(name, value)| anchor(&record.owner, &name, value))
                .collect::<R<Vec<_>>>()?,
            None => Vec::new(),
        };
        let mut component = json!({"id": id, "input": input, "anchors": anchors});
        let turn = record.raw("turn")?.unwrap_or_else(zero);
        if let Some(on) = record.take("on") {
            let (target, anchor) = place(&format!("{}: on", record.owner), on)?;
            let own_anchor = record.name("by")?;
            let mut mate = json!({
                "component": target, "anchor": anchor,
                "own_anchor": own_anchor,
                "gap": record.raw("gap")?.unwrap_or_else(|| json!(0)), "rotation": turn,
            });
            if let Some(joint) = joint(&mut record)? {
                mate["joint"] = joint;
            }
            component["mate"] = mate;
        } else {
            let origin = record.raw("at")?.unwrap_or_else(zero);
            component["placement"] = json!({"origin": origin, "rotation": turn});
        }
        if let Some(mass) = record.take("mass") {
            component["mass"] = mass_of(&record.owner, mass)?;
        }
        record.end()?;
        Ok(component)
    }

    fn sketch(&mut self, mut record: Record) -> R<V> {
        let mut points = Vec::new();
        for (id, position) in Record::new("sketch points", record.need("points")?)?.fields {
            points.push(json!({"id": id, "position": raw(position)?}));
        }
        let boundary = match record.take("outline") {
            Some(outline) => json!(texts("sketch outline", outline)?),
            None => J::Array(points.iter().map(|p| p["id"].clone()).collect()),
        };
        let rules = match record.take("rules") {
            Some(rules) => items("sketch rules", rules)?,
            None => Vec::new(),
        };
        let constraints = rules
            .into_iter()
            .enumerate()
            .map(|(i, value)| rule(i + 1, value))
            .collect::<R<Vec<_>>>()?;
        let mut node = json!({"op": "sketch", "points": points, "boundary": boundary, "constraints": constraints});
        if let Some(circles) = record.take("circles") {
            let mut out = Vec::new();
            for (id, value) in Record::new("sketch circles", circles)?.fields {
                let mut circle = Record::new(format!("Circle {id}"), value)?;
                let center = circle.name("center")?;
                out.push(
                    json!({"id": id, "center": center, "radius": raw(circle.need("radius")?)?}),
                );
                circle.end()?;
            }
            node["circles"] = json!(out);
        }
        if let Some(arcs) = record.take("arcs") {
            let mut out = Vec::new();
            for (i, value) in items("sketch arcs", arcs)?.into_iter().enumerate() {
                let mut arc = Record::new(format!("Arc {}", i + 1), value)?;
                let from = arc.name("from")?;
                let circle = arc.name("circle")?;
                let clockwise = arc.truth("clockwise")? == Some(true);
                out.push(json!({"from": from, "circle": circle, "ccw": !clockwise}));
                arc.end()?;
            }
            node["arcs"] = json!(out);
        }
        if let Some(holes) = record.take("holes") {
            node["holes"] = json!(texts("sketch holes", holes)?);
        }
        if record.truth("loose")? == Some(true) {
            node["allow_underconstrained"] = json!(true);
        }
        record.end()?;
        self.add(node)
    }
}

/// `{hinge: ["rod.far", "piston.pin"]}`
fn closure(number: usize, value: V) -> R<J> {
    let mut record = Record::new(format!("Closure {number}"), value)?;
    let Some(kind) = ["hinge", "point", "slide"]
        .into_iter()
        .find(|k| record.fields.contains_key(*k))
    else {
        return Err(crate::error(format!(
            "{} needs hinge, point or slide",
            record.owner
        )));
    };
    let ends = record.need(kind)?;
    let ends = items(&record.owner, ends)?;
    let ends: [V; 2] = ends
        .try_into()
        .map_err(|_| crate::error(format!("{} joins two anchors", record.owner)))?;
    let id = match record.take("id") {
        Some(id) => text(&record.owner, id)?,
        None => format!("closure{number}"),
    };
    let [a, b] = ends.map(|end| place(&record.owner, end));
    let ((a, a_anchor), (b, b_anchor)) = (a?, b?);
    record.end()?;
    Ok(json!({
        "id": id, "kind": kind,
        "a": {"component": a, "anchor": a_anchor}, "b": {"component": b, "anchor": b_anchor},
    }))
}
