//! A sketch wrapped on the cylindrical face of a body as a body of its own, and a cylindrical wall rolled out.
use bridge_codec::{Result, Value, field};
use brep_core::analysis::surface_classify::{SurfaceClass, classify_surface};
use brep_core::{Model, cylinder_unwrap::{Roll, unwrap_wall}, cylinder_wrap::wrap_profile};
use nurbs_core::{Error, curve::Curve};
use value_codec::json;

type V3 = [f64; 3];

struct Carrier {
    point: V3,
    axis: V3,
    radius: f64,
}

fn dot(a: V3, b: V3) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn cross(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
}
fn along(p: V3, d: V3, t: f64) -> V3 {
    std::array::from_fn(|i| p[i] + d[i] * t)
}

/// The sheet touches the cylinder along the line over the axis and keeps its side: directions out of the axis and around.
fn frame(at: &Carrier, origin: V3, normal: V3) -> [V3; 2] {
    let side = if dot(along(origin, at.point, -1.), normal) < 0. { -1. } else { 1. };
    let out = normal.map(|x| x * side);
    [out, cross(at.axis, out)]
}

/// The cylinder that the sheet of paper touches: its axis is parallel to the sheet, its wall is the nearest one.
fn carrier(model: &Model, origin: V3, normal: V3) -> Result<Carrier> {
    let mut best: Option<(f64, Carrier)> = None;
    for face in &model.faces {
        let found = classify_surface(&face.surface, model.tolerance_mm.max(1e-6), &Default::default())?;
        let (SurfaceClass::Cylinder, Some(axis), Some(radius)) = (found.class, found.axis, found.radius) else {
            continue;
        };
        if dot(axis.direction, normal).abs() > 1e-7 {
            continue;
        }
        let away = dot(along(origin, axis.point, -1.), normal).abs();
        let gap = (away - radius).abs();
        if best.as_ref().is_none_or(|b| gap < b.0) {
            best = Some((gap, Carrier { point: axis.point, axis: axis.direction, radius }));
        }
    }
    let none = || Error::new("BREP_WRAP_CARRIER", "The body has no cylindrical face parallel to the sketch plane");
    Ok(best.ok_or_else(none)?.1)
}

pub(super) fn run(v: Value) -> Result<Value> {
    let model: Model = field(&v, "model")?;
    let mut loops: Vec<Vec<Curve>> = field(&v, "loops")?;
    let [origin, u, w]: [V3; 3] = field(&v, "plane")?;
    let height: f64 = field(&v, "height")?;
    let normal = cross(u, w);
    let found = carrier(&model, origin, normal)?;
    let [out, around] = frame(&found, origin, normal);
    let Carrier { point, axis, radius } = found;
    let offset = along(origin, point, -1.);
    let flat = |p: &[f64]| {
        let at = along(along(offset, u, p[0]), w, p[1]);
        vec![dot(at, around), dot(at, axis)]
    };
    for wire in &mut loops {
        wire.iter_mut().flat_map(|c| &mut c.control_points).for_each(|p| *p = flat(p));
        if dot(cross(around, axis), normal) < 0. {
            *wire = wire.iter().rev().map(Curve::reverse).collect::<std::result::Result<_, _>>()?;
        }
    }
    let between = if height < 0. { [radius + height, radius] } else { [radius, radius + height] };
    let wrapped = wrap_profile(&loops, radius, between)?;
    let row = |i: usize| [out[i], around[i], axis[i], point[i]];
    let placed = brep_core::transform::affine(&wrapped.model, [row(0), row(1), row(2), [0., 0., 0., 1.]])?;
    Ok(json!({"brep": placed, "radiusMm": radius, "errorMm": wrapped.error}))
}

/// The outline of the cylindrical wall under a facet of the displayed body, in the coordinates of the sketch plane.
pub(super) fn unwrap(v: Value) -> Result<Value> {
    let model: Model = field(&v, "model")?;
    let facet: [V3; 3] = field(&v, "facet")?;
    let [origin, u, w]: [V3; 3] = field(&v, "plane")?;
    let normal = cross(u, w);
    let mut walls: Vec<(f64, Carrier, Vec<usize>)> = Vec::new();
    for (i, face) in model.faces.iter().enumerate() {
        let found = classify_surface(&face.surface, model.tolerance_mm.max(1e-6), &Default::default())?;
        let (SurfaceClass::Cylinder, Some(axis), Some(radius)) = (found.class, found.axis, found.radius) else {
            continue;
        };
        let away = |p: V3| {
            let q = along(p, axis.point, -1.);
            let far = along(q, axis.direction, -dot(q, axis.direction));
            dot(far, far).sqrt()
        };
        let same = |c: &Carrier| {
            (c.radius - radius).abs() < 1e-6
                && away(c.point) < 1e-6
                && dot(cross(c.axis, axis.direction), cross(c.axis, axis.direction)) < 1e-14
        };
        if let Some(wall) = walls.iter_mut().find(|w| same(&w.1)) {
            wall.2.push(i);
            continue;
        }
        let gap = facet.iter().map(|p| (away(*p) - radius).abs()).fold(0., f64::max);
        walls.push((gap, Carrier { point: axis.point, axis: axis.direction, radius }, vec![i]));
    }
    let (_, wall, faces) = walls
        .into_iter()
        .filter(|w| w.0 < 1e-3 && dot(w.1.axis, normal).abs() < 1e-7)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .ok_or_else(|| Error::new("BREP_UNWRAP_REFUSED", "The face is not a cylinder along the sketch plane"))?;
    let [out, around] = frame(&wall, origin, normal);
    let Carrier { point, axis, radius } = wall;
    let seen = std::array::from_fn(|i| facet.iter().map(|p| p[i]).sum::<f64>() / 3.);
    let mut flat = unwrap_wall(&model, &Roll { point, axis, out, radius }, &faces, seen)?;
    let from = along(point, origin, -1.);
    for p in flat.loops.iter_mut().flatten().flat_map(|c| &mut c.control_points) {
        let at = along(along(from, around, p[0]), axis, p[1]);
        *p = vec![dot(at, u), dot(at, w)];
    }
    Ok(json!({"loops": flat.loops, "radiusMm": radius, "errorMm": flat.error}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use brep_core::{sketch::polygon_wire, transform};

    fn request(plane: [V3; 3], height: f64) -> Result<Value> {
        // A cylinder along Y with the axis through (0, 0, 5).
        let turned = [[0., 1., 0., 0.], [0., 0., 1., 0.], [1., 0., 0., 5.], [0., 0., 0., 1.]];
        let model = transform::affine(&brep_core::cylinder(10., 20.).unwrap(), turned).unwrap();
        let wire = polygon_wire(vec![[1., 2.], [9., 2.], [9., 6.], [1., 6.]]).unwrap();
        run(json!({"model": model, "loops": [wire], "plane": plane, "height": height}))
    }

    #[test]
    fn the_drawing_keeps_its_side_and_its_direction() {
        for (z, height, reach) in [(30., 2., [10., 12.]), (-20., 2., [10., 12.]), (30., -1., [9., 10.])] {
            let result = request([[0., 0., z], [1., 0., 0.], [0., 1., 0.]], height).unwrap();
            assert_eq!(result["radiusMm"].as_f64().map(|r| (r * 1e6).round()), Some(1e7));
            let model: Model = field(&result, "brep").unwrap();
            for v in &model.vertices {
                let [x, y, h] = v.point;
                let far = x.hypot(h - 5.);
                assert!(reach.iter().any(|r| (r - far).abs() < 1e-6), "{far}");
                assert!((y - 2.).abs() < 1e-9 || (y - 6.).abs() < 1e-9, "{y}");
                // An arc as long as the abscissa of the sketch.
                let arc = 10. * x.atan2((h - 5.) * f64::signum(z));
                assert!((arc - 1.).abs() < 1e-6 || (arc - 9.).abs() < 1e-6 || (1.0..9.0).contains(&arc), "{arc}");
            }
            let volume = brep_core::analysis::mass_properties(&model, 1e-7, 1_000_000).unwrap().signed_volume_mm3;
            assert!((volume - 32. * (reach[1].powi(2) - reach[0].powi(2)) / 20.).abs() < 1e-4, "{volume}");
        }
    }

    fn unrolled(model: &Model, facet: [V3; 3], plane: [V3; 3]) -> Result<Vec<Vec<Curve>>> {
        let result = unwrap(json!({"model": model, "facet": facet, "plane": plane}))?;
        assert!(result["errorMm"].as_f64().unwrap() <= 1e-6);
        field(&result, "loops")
    }

    fn area(wire: &[Curve]) -> f64 {
        let points = wire.iter().flat_map(|c| (0..200).map(|i| c.evaluate(f64::from(i) / 200.).unwrap().point));
        let points: Vec<_> = points.collect();
        let n = points.len();
        (0..n).map(|i| points[i][0] * points[(i + 1) % n][1] - points[i][1] * points[(i + 1) % n][0]).sum::<f64>() / 2.
    }

    #[test]
    fn a_whole_wall_with_a_hole_rolls_out_with_its_lengths() {
        // Holes on the line of contact, across a seam between two faces and on the far side.
        for turn in [0., 45., 100., 180., 270.] {
            let wire = vec![polygon_wire(vec![[-3., 8.], [3., 8.], [3., 12.], [-3., 12.]]).unwrap()];
            let body = brep_core::cylinder(10., 20.).unwrap();
            let (sin, cos) = f64::to_radians(turn).sin_cos();
            // A box through one side of the wall.
            let tool = brep_core::prism::extrude(&wire, 1., 20.).unwrap();
            let row = |a: f64, b: f64| [a, 0., b, 0.];
            let tool = transform::affine(&tool, [row(-sin, cos), row(cos, sin), [0., 1., 0., 0.], [0., 0., 0., 1.]]).unwrap();
            let model = brep_core::boolean(&body, &tool, "difference").unwrap();
            let facet = [[9.6, 2.8, 1.], [10., 0., 1.], [10., 0., 2.]];
            let loops = unrolled(&model, facet, [[30., 0., 0.], [0., 1., 0.], [0., 0., 1.]]).unwrap();
            assert_eq!(loops.len(), 2, "{turn}");
            let turned = std::f64::consts::TAU * 10.;
            assert!((area(&loops[0]).abs() - 20. * turned).abs() < 1e-3, "{}", area(&loops[0]));
            let hole = 4. * 20. * 0.3_f64.asin();
            assert_eq!(loops.iter().map(Vec::len).collect::<Vec<_>>(), [4, 4]);
            assert!((area(&loops[1]).abs() - hole).abs() < 1e-3, "{turn}: {} {hole}", area(&loops[1]));
        }
    }

    #[test]
    fn a_drilled_wall_keeps_the_area_of_its_mouths() {
        let body = brep_core::cylinder(10., 20.).unwrap();
        let tool = transform::affine(&brep_core::cylinder(3., 60.).unwrap(), [[1., 0., 0., 4.], [0., 0., 1., -30.], [0., -1., 0., 10.], [0., 0., 0., 1.]]).unwrap();
        let model = brep_core::boolean(&body, &tool, "difference").unwrap();
        let loops = unrolled(&model, [[9.6, 2.8, 1.], [10., 0., 1.], [10., 0., 2.]], [[0., -30., 0.], [1., 0., 0.], [0., 0., 1.]]).unwrap();
        // The width of a mouth at the height 3 sin t of the drill.
        let steps = 400;
        let mouth: f64 = (0..steps)
            .map(|i| 3. * ((f64::from(i) + 0.5) * std::f64::consts::PI / f64::from(steps)).sin())
            .map(|half| 10. * ((0.4 + half / 10.).asin() - (0.4 - half / 10.).asin()) * half * std::f64::consts::PI / f64::from(steps))
            .sum();
        assert_eq!(loops.len(), 3);
        assert!((area(&loops[0]).abs() - 400. * std::f64::consts::PI).abs() < 1e-6);
        for hole in &loops[1..] {
            assert!((area(hole).abs() - mouth).abs() < 1e-4, "{} {mouth}", area(hole));
        }
        assert_eq!(brep_core::bezier_profile::orient_even_odd(&loops, 1e-7).unwrap().len(), 3);
    }

    #[test]
    fn a_sheet_across_the_axis_is_refused() {
        let error = request([[0., 0., 0.], [1., 0., 0.], [0., 0., 1.]], 1.).unwrap_err();
        assert!(error.to_string().contains("no cylindrical face"), "{error}");
        assert!(request([[0., 0., 30.], [1., 0., 0.], [0., 1., 0.]], -10.).is_err());
    }
}
