//! What a pointer catches. Targets are kept here between moves, so a move sends only its place.
use super::{Result, Value, encode, field, input, optional_field};
use geometry_ops::snapping::{Arc, Curve, Frame, Kind, Path, Query, Snap, Targets, View, resolve};
use planar_geometry::edit::{BBox, drag_align_guides};
use std::{cell::RefCell, collections::BTreeMap};
use value_codec::json;

type Point = [f64; 3];
type Shape = Targets<Nurbs>;

/// Kept targets of all shapes together, about forty bytes each.
const MAX_TARGETS: usize = 4_000_000;
/// Distance from the sketch plane at which a point of the scene still lies in it.
const IN_PLANE: f64 = 1e-5;

struct Nurbs(nurbs_core::curve::Curve);

impl Curve for Nurbs {
    fn at(&self, parameter: f64) -> Option<(Point, Point)> {
        let place = self.0.evaluate(parameter).ok()?;
        Some((
            space(&place.point)?,
            place.d1.as_deref().and_then(space).unwrap_or_default(),
        ))
    }
}

/// A point of a sketch lies at the height of its plane.
fn space(p: &[f64]) -> Option<Point> {
    match *p {
        [x, y] => Some([x, y, 0.]),
        [x, y, z] => Some([x, y, z]),
        _ => None,
    }
}

#[derive(Default)]
struct Registry {
    shapes: BTreeMap<u64, Shape>,
    last: u64,
    targets: usize,
}

thread_local! {
    static REGISTRY: RefCell<Registry> = RefCell::default();
}

fn handle(text: &str) -> Result<u64> {
    text.parse()
        .map_err(|_| input("Invalid handle of snap targets"))
}

fn named_points(v: &Value) -> Result<Vec<(Point, Kind)>> {
    let Some(points) = v.get("points").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    points
        .iter()
        .map(|p| {
            let name: String = field(p, "kind")?;
            let kind = Kind::named(&name).ok_or_else(|| input("Unknown kind of a snap target"))?;
            Ok((field(p, "point")?, kind))
        })
        .collect()
}

fn shape(v: &Value) -> Result<Shape> {
    let list = |name: &str| v[name].as_array().map_or(&[][..], Vec::as_slice);
    let mut targets = Shape::default();
    targets.points = named_points(v)?;
    targets.lines = optional_field(v, "lines")?.unwrap_or_default();
    for arc in list("arcs") {
        targets.arcs.push(Arc {
            center: field(arc, "center")?,
            radius: field(arc, "radius")?,
            start: field(arc, "start")?,
            sweep: field(arc, "sweep")?,
        });
    }
    for item in list("curves") {
        let curve: nurbs_core::curve::Curve = field(item, "curve")?;
        curve.validate()?;
        targets
            .curve(Nurbs(curve), &field::<Vec<f64>>(item, "breaks")?)
            .ok_or_else(|| input("Snap targets leave their curve"))?;
    }
    Ok(targets)
}

/// Keeps the targets of a shape, or lets them go.
pub fn targets(v: Value) -> Result<Value> {
    REGISTRY.with_borrow_mut(|registry| {
        if let Some(text) = optional_field::<String>(&v, "dispose")? {
            if let Some(shape) = registry.shapes.remove(&handle(&text)?) {
                registry.targets -= shape.count();
            }
            return Ok(Value::Null);
        }
        let shape = shape(&v)?;
        let count = shape.count();
        if count > MAX_TARGETS - registry.targets {
            return Err(input("Too many snap targets are kept"));
        }
        registry.last += 1;
        registry.targets += count;
        registry.shapes.insert(registry.last, shape);
        encode(registry.last.to_string())
    })
}

fn frame(v: &Value) -> Result<Frame> {
    Ok(Frame {
        origin: field(v, "origin")?,
        u: field(v, "u")?,
        v: field(v, "v")?,
    })
}

/// The target of a move among kept shapes, each in its own plane, and loose points.
pub fn snap(v: Value) -> Result<Value> {
    let anchor: Option<Point> = optional_field(&v, "anchor")?;
    let point: Point = field(&v, "point")?;
    let axis: Option<usize> = optional_field(&v, "axis")?;
    let level = Frame {
        origin: point,
        ..Frame::WORLD
    };
    let path = match (anchor, axis, optional_field(&v, "line")?) {
        (Some(from), _, Some(along)) => Path::Line(from, along),
        (Some(from), Some(axis @ 0..=2), None) => Path::Axis(from, axis),
        _ if v["level"] == true => Path::Plane(level),
        _ => Path::Free,
    };
    let rows: Vec<f64> = field(&v, "view")?;
    let (rows, []) = rows.as_chunks::<4>() else {
        return Err(input("Invalid view of a move"));
    };
    let grid: f64 = field(&v, "grid")?;
    let axes: Vec<usize> = field(&v, "gridAxes")?;
    let query = Query {
        point,
        view: View(
            rows.try_into()
                .map_err(|_| input("Invalid view of a move"))?,
        ),
        radius: field(&v, "radius")?,
        path,
        reach: 1e-6,
        anchor,
        grid: if grid.is_finite() { grid.max(0.) } else { 0. },
        grid_axes: std::array::from_fn(|k| axes.contains(&k)),
        geometry: field(&v, "geometry")?,
        construction: field(&v, "keypoints")?,
        relations: field(&v, "relations")?,
        guides: field(&v, "guides")?,
    };
    let mut loose = Shape::default();
    loose.points = named_points(&v)?;
    let snap = resolve_kept(&v["shapes"], &loose, &query)?;
    Ok(json!({"point": snap.point, "kind": snap.kind.map(Kind::name), "guide": snap.guide}))
}

fn resolve_kept(list: &Value, loose: &Shape, query: &Query) -> Result<Snap> {
    let list = list.as_array().map_or(&[][..], Vec::as_slice);
    REGISTRY.with_borrow(|registry| {
        let mut shapes = list
            .iter()
            .map(|item| {
                let id = handle(&field::<String>(item, "targets")?)?;
                let targets = registry.shapes.get(&id);
                let plane = item.get("plane").filter(|v| !v.is_null());
                Ok((
                    targets.ok_or_else(|| input("Snap targets are no longer kept"))?,
                    plane.map_or(Ok(Frame::WORLD), frame)?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        shapes.push((loose, Frame::WORLD));
        Ok(resolve(&shapes, query))
    })
}

/// The place of a sketch plane under the pointer of the scene: level with points of the sketches
/// first, then on a target that lies in the plane.
pub fn sketch_pointer(v: Value) -> Result<Value> {
    let matrix: Vec<f64> = field(&v, "matrix")?;
    let matrix = matrix
        .try_into()
        .map_err(|_| input("Invalid matrix of a scene"))?;
    let view = View::of_scene(&matrix, field(&v, "size")?);
    let plane = frame(&v["plane"])?;
    let radius: f64 = field(&v, "radius")?;
    let mut cursor: [f64; 2] = field(&v, "cursor")?;

    let level: Vec<Point> = optional_field(&v, "level")?.unwrap_or_default();
    let boxes: Vec<_> = level
        .iter()
        .filter_map(|&p| view.see(p))
        .map(|p| BBox { min: p, max: p })
        .collect();
    let aligned = drag_align_guides(
        BBox {
            min: cursor,
            max: cursor,
        },
        &boxes,
        field(&v, "levelRadius")?,
    )?;
    cursor[0] += aligned.delta[0];
    cursor[1] += aligned.delta[1];
    let guides: Vec<_> = aligned
        .guides
        .iter()
        .map(|g| json!({"vertical": g.vertical, "position": g.position}))
        .collect();

    let Some(point) = view.onto(&plane, cursor) else {
        return Ok(json!({"point": null, "caught": false, "guides": guides}));
    };
    let query = Query {
        point,
        view,
        radius,
        path: Path::Plane(plane),
        reach: IN_PLANE,
        anchor: None,
        grid: 0.,
        grid_axes: [false; 3],
        geometry: true,
        construction: true,
        relations: true,
        guides: false,
    };
    let snap = resolve_kept(&v["shapes"], &Shape::default(), &query)?;
    let [x, y, _] = plane.local(snap.point);
    Ok(json!({"point": [x, y], "caught": snap.kind.is_some(), "guides": guides}))
}

#[cfg(test)]
mod tests;
