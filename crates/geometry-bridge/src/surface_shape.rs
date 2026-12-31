//! What the editor shows over a curve or a surface while its control points move: zebra lines, curvature combs
//! and how the edges meet those of the neighbours.
use super::{Result, Value, field, input};
use nurbs_core::{
    analysis::class_a::{self, Limits, SeamEdge},
    curve::Curve,
    surface::{Evaluation, Surface},
};
use value_codec::json;

type Point = [f64; 3];
const EDGES: [(SeamEdge, &str); 4] =
    [(SeamEdge::UMin, "u0"), (SeamEdge::UMax, "u1"), (SeamEdge::VMin, "v0"), (SeamEdge::VMax, "v1")];
/// Places of a comb line and of a compared seam.
const SAMPLES: usize = 48;
/// Limits of a smooth seam unless the request brings its own: the gap in mm, the angle in degrees and the
/// step of the curvature as a part of the larger one.
const LIMITS: [f64; 3] = [0.01, 0.1, 0.05];

fn seam_limits(v: &Value) -> Result<[f64; 3]> {
    let mut limits = LIMITS;
    for (limit, name) in limits.iter_mut().zip(["maxGapMm", "maxAngleDeg", "maxCurvaturePart"]) {
        if let Some(own) = field::<Option<f64>>(v, name)? {
            if !own.is_finite() || own < 0. {
                return Err(input("A limit of a seam must be finite and not negative"));
            }
            *limit = own;
        }
    }
    Ok(limits)
}

fn along(p: Point, q: Point, t: f64) -> Point {
    std::array::from_fn(|k| p[k] + q[k] * t)
}
fn apart(p: Point, q: Point) -> f64 {
    math_core::norm(along(p, q, -1.))
}
fn dot(p: Point, q: Point) -> f64 {
    math_core::dot(p, q)
}

/// A line with the curvature vector at its places.
type Comb = Vec<(Point, Point)>;

fn curve_comb(curve: &Curve) -> Result<Comb> {
    let [a, b] = curve.domain();
    let count = (SAMPLES * curve.control_points.len().saturating_sub(curve.degree)).clamp(SAMPLES, 512);
    let solid = |p: &[f64]| -> Point { std::array::from_fn(|k| p.get(k).copied().unwrap_or(0.)) };
    let mut comb = vec![];
    for i in 0..=count {
        let at = curve.evaluate(a + (b - a) * i as f64 / count as f64)?;
        let bend = match (&at.d1, &at.d2) {
            (Some(first), Some(second)) => {
                let (first, second) = (solid(first), solid(second));
                let size = dot(first, first);
                if size > 1e-24 { along(second, first, -dot(second, first) / size).map(|x| x / size) } else { [0.; 3] }
            }
            _ => [0.; 3],
        };
        comb.push((solid(&at.point), bend));
    }
    Ok(comb)
}
/// Normal curvature of the parameter line through a place.
fn bend(at: &Evaluation, axis: usize) -> Option<Point> {
    let (normal, (u, v), (uu, _, vv)) = (at.unit_normal()?, at.first_derivatives()?, at.second_derivatives()?);
    let (way, second) = if axis == 0 { (u, uu) } else { (v, vv) };
    let size = dot(way, way);
    (size > 1e-24).then(|| normal.map(|x| x * dot(normal, second) / size))
}
fn surface_combs(surface: &Surface) -> Result<Vec<Comb>> {
    let ranges = [
        [surface.knots_u[surface.degree_u], surface.knots_u[surface.control_points.len()]],
        [surface.knots_v[surface.degree_v], surface.knots_v[surface.control_points[0].len()]],
    ];
    let mut combs = vec![];
    for axis in 0..2 {
        for part in [0., 0.5, 1.] {
            let mut comb = vec![];
            for i in 0..=SAMPLES {
                let mut parts = [part; 2];
                parts[axis] = i as f64 / SAMPLES as f64;
                let [u, v]: [f64; 2] = std::array::from_fn(|k| ranges[k][0] + (ranges[k][1] - ranges[k][0]) * parts[k]);
                let at = surface.evaluate(u, v)?;
                comb.push((at.point, bend(&at, axis).unwrap_or([0.; 3])));
            }
            combs.push(comb);
        }
    }
    Ok(combs)
}
fn size<'a>(points: impl Iterator<Item = &'a Point>) -> f64 {
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in points {
        for k in 0..3 {
            low[k] = low[k].min(p[k]);
            high[k] = high[k].max(p[k]);
        }
    }
    apart(low, high)
}

/// How far a seam of the given length holds.
fn continuity([gap, angle, step, part]: class_a::Place, length: f64, limits: [f64; 3]) -> &'static str {
    // Two almost flat edges differ by a large part of nothing.
    let smooth = part <= limits[2] || step * length <= 1e-3;
    match () {
        () if gap > limits[0] => "none",
        () if angle.to_degrees() > limits[1] => "G0",
        () if !smooth => "G1",
        () => "G2",
    }
}

/// All seams between the faces of a body or between its unsewn sheets.
pub fn body_seams(v: Value) -> Result<Value> {
    let model: brep_core::Model = field(&v, "model")?;
    let limits = seam_limits(&v)?;
    let seams = brep_core::seams::face_seams(&model, field(&v, "reachMm")?, field(&v, "maxSeams")?)?;
    let found = seams.iter().map(|seam| {
        let [gap, angle, step, part] = seam.worst;
        json!({
            "faces": seam.faces, "edges": seam.edges, "continuity": continuity(seam.worst, seam.length, limits),
            "maxGapMm": gap, "maxAngleDeg": angle.to_degrees(), "maxCurvatureStep": step, "maxCurvaturePart": part,
            "places": seam.places, "line": seam.line,
        })
    });
    Ok(json!({"seams": found.collect::<Vec<_>>()}))
}

/// Curvature and slope of the faces of a body at given points, each beside its face.
pub fn body_values(v: Value) -> Result<Value> {
    let model: brep_core::Model = field(&v, "model")?;
    let (faces, points): (Vec<usize>, Vec<Point>) = (field(&v, "faces")?, field(&v, "points")?);
    if faces.len() != points.len() {
        return Err(input("Every point needs its face"));
    }
    let asked: Vec<_> = faces.into_iter().zip(points).collect();
    let found = brep_core::surface_values::surface_values(&model, &asked, field(&v, "direction")?)?;
    let low: Vec<_> = found.iter().map(|at| at.curvatures.map(|k| k[0])).collect();
    let high: Vec<_> = found.iter().map(|at| at.curvatures.map(|k| k[1])).collect();
    let slopes: Vec<_> = found.iter().map(|at| at.slope.map(f64::to_degrees)).collect();
    let feet: Vec<_> = found.iter().map(|at| at.point).collect();
    let off: Vec<_> = found.iter().map(|at| at.off).collect();
    Ok(json!({"low": low, "high": high, "slopesDeg": slopes, "points": feet, "offMm": off}))
}

/// Every edge of `surface` that lies next to an edge of another one, with the continuity between them.
fn seams(surface: &Surface, others: &[Surface], limits: [f64; 3]) -> Result<Vec<Value>> {
    let trio = |s: &Surface, edge| -> Result<[Point; 3]> {
        let at = |t| Ok::<_, crate::Error>(class_a::edge_place(s, edge, t)?.0.point);
        Ok([at(0.)?, at(0.5)?, at(1.)?])
    };
    let own = EDGES.iter().map(|(edge, _)| trio(surface, *edge)).collect::<Result<Vec<_>>>()?;
    let mut found = vec![];
    for (index, other) in others.iter().enumerate() {
        other.validate()?;
        for (edge_b, name_b) in EDGES {
            let theirs = trio(other, edge_b)?;
            for ((edge_a, name_a), ours) in EDGES.iter().zip(&own) {
                // An edge that shrank to a point meets everything there.
                let length = apart(ours[0], ours[1]) + apart(ours[1], ours[2]);
                if length <= 1e-9 {
                    continue;
                }
                let near = |reverse: bool| (0..3).all(|k| apart(ours[k], theirs[if reverse { 2 - k } else { k }]) <= 0.05 * length);
                let reverse = !near(false);
                if reverse && !near(true) {
                    continue;
                }
                let seam = class_a::seam_match((surface, *edge_a), (other, edge_b), reverse, SAMPLES + 1)?;
                let reached = continuity([seam.max_gap, seam.max_angle, seam.max_step, seam.max_part], length, limits);
                found.push(json!({
                    "other": index, "edge": name_a, "otherEdge": name_b, "reverse": reverse, "continuity": reached,
                    "maxGapMm": seam.max_gap, "maxAngleDeg": seam.max_angle.to_degrees(),
                    "maxCurvatureStep": seam.max_step, "maxCurvaturePart": seam.max_part, "line": seam.points,
                }));
            }
        }
    }
    Ok(found)
}

/// Lines over one curve or surface. All parts are optional, so that a drag pays only for what is shown.
pub fn lines(v: Value) -> Result<Value> {
    let curve: Option<Curve> = field(&v, "curve")?;
    let surface: Option<Surface> = field(&v, "surface")?;
    if curve.is_some() == surface.is_some() {
        return Err(input("Shape lines need one curve or one surface"));
    }
    let stripes: usize = field(&v, "stripes")?;
    let mut zebra = vec![];
    let mut met = vec![];
    let mut combs = vec![];
    let combed: bool = field(&v, "combs")?;
    if let Some(curve) = &curve {
        curve.validate()?;
        if combed {
            combs.push(curve_comb(curve)?);
        }
    }
    if let Some(surface) = &surface {
        surface.validate()?;
        if stripes > 0 {
            let grid = [&surface.control_points.len(), &surface.control_points[0].len()].map(|n| (n * 12).clamp(48, 128));
            zebra = class_a::zebra_lines(surface, field(&v, "view")?, field(&v, "across")?, stripes, grid, &Limits::default())?;
        }
        if combed {
            combs = surface_combs(surface)?;
        }
        let others: Vec<Surface> = field(&v, "others")?;
        if others.len() > 64 {
            return Err(input("Shape lines compare at most 64 neighbouring surfaces"));
        }
        met = seams(surface, &others, seam_limits(&v)?)?;
    }
    let sharpest = combs.iter().flatten().map(|(_, bend)| math_core::norm(*bend)).fold(0., f64::max);
    let reach = size(combs.iter().flatten().map(|(p, _)| p));
    // The longest tooth takes a tenth of the shape. The editor keeps the scale while a point is dragged.
    let own = if sharpest * reach > 1e-9 { reach / 10. / sharpest } else { 0. };
    let scale = field::<Option<f64>>(&v, "combScale")?.filter(|s| s.is_finite() && *s > 0.).unwrap_or(own);
    let tip = |(p, bend): &(Point, Point)| along(*p, *bend, -scale);
    let teeth: Vec<[Point; 2]> = combs.iter().flat_map(|comb| comb.iter().step_by(2)).filter(|(_, bend)| math_core::norm(*bend) * scale > 1e-9).map(|tooth| [tooth.0, tip(tooth)]).collect();
    let tips: Vec<Vec<Point>> = combs.iter().filter(|c| c.iter().any(|(_, bend)| math_core::norm(*bend) * scale > 1e-9)).map(|comb| comb.iter().map(tip).collect()).collect();
    Ok(json!({
        "zebra": zebra, "teeth": teeth, "tips": tips, "combScale": scale, "seams": met,
        "minRadiusMm": (sharpest * reach > 1e-9).then_some(1. / sharpest),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A quarter of a cylinder of radius 5 about the y axis, from the direction `from` in quarter turns.
    fn wall(from: f64, radius: f64, lift: f64) -> Value {
        let turn = std::f64::consts::FRAC_PI_2;
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let row = |angle: f64, r: f64| {
            let (x, z) = (r * angle.cos(), r * angle.sin() + lift);
            json!([[x, 0., z], [x, 20., z]])
        };
        json!({
            "degreeU": 2, "degreeV": 1, "knotsU": [0., 0., 0., 1., 1., 1.], "knotsV": [0., 0., 1., 1.],
            "controlPoints": [row(from * turn, radius), row((from + 0.5) * turn, radius / half), row((from + 1.) * turn, radius)],
            "weights": [[1., 1.], [half, half], [1., 1.]], "periodicU": false, "periodicV": false,
        })
    }
    fn ask(surface: Value, others: Value, stripes: usize) -> Value {
        lines(json!({"surface": surface, "others": others, "view": [0., 0., 1.], "across": [1., 0., 0.], "stripes": stripes, "combs": true})).unwrap()
    }
    #[test]
    fn a_smooth_seam_a_crease_a_gap_and_a_change_of_radius_are_told_apart() {
        let reached = |other: Value| {
            let seams = ask(wall(0., 5., 0.), json!([other]), 0)["seams"].as_array().unwrap().clone();
            assert_eq!(seams.len(), 1, "{seams:?}");
            seams[0].clone()
        };
        let same = reached(wall(1., 5., 0.));
        assert_eq!((same["continuity"].as_str(), same["edge"].as_str(), same["otherEdge"].as_str()), (Some("G2"), Some("u1"), Some("u0")));
        // The next quarter of a smaller cylinder touches at the top with the same normal.
        let tighter = reached(wall(1., 4., 1.));
        assert_eq!(tighter["continuity"].as_str(), Some("G1"));
        assert!((tighter["maxCurvatureStep"].as_f64().unwrap() - 0.05).abs() < 1e-9, "{tighter:?}");
        assert_eq!(reached(wall(1., 5., 0.1))["continuity"].as_str(), Some("none"));
        // A flat sheet that goes up from the top of the wall.
        let sheet = json!({
            "degreeU": 1, "degreeV": 1, "knotsU": [0., 0., 1., 1.], "knotsV": [0., 0., 1., 1.],
            "controlPoints": [[[0., 20., 5.], [0., 0., 5.]], [[-3., 20., 8.], [-3., 0., 8.]]],
            "weights": [[1., 1.], [1., 1.]], "periodicU": false, "periodicV": false,
        });
        let crease = reached(sheet);
        assert_eq!((crease["continuity"].as_str(), crease["reverse"].as_bool()), (Some("G0"), Some(true)));
        assert!((crease["maxAngleDeg"].as_f64().unwrap() - 45.).abs() < 1e-9);
    }
    #[test]
    fn a_narrow_peak_is_found_and_the_limits_belong_to_the_request() {
        // The far edge of the sheet leaves the straight one by a bump much narrower than the step of the samples.
        let (middle, half) = (0.4871, 0.004);
        let edge = |bump: f64| [0., middle - half, middle, middle + half, 1.].map(|y| if y == middle { [0., y * 100., bump] } else { [0., y * 100., 0.] });
        let sheet = |bump: f64, side: f64| {
            let far = edge(0.).map(|p| [side, p[1], 0.]);
            json!({
                "degreeU": 1, "degreeV": 1, "knotsU": [0., 0., 1., 1.], "knotsV": [0., 0., middle - half, middle, middle + half, 1., 1.],
                "controlPoints": [edge(bump), far], "weights": vec![vec![1.; 5]; 2], "periodicU": false, "periodicV": false,
            })
        };
        let ask = |bump: f64, gap: Value| {
            lines(json!({"surface": sheet(bump, -20.), "others": [sheet(0., 20.)], "view": [0., 0., 1.], "across": [1., 0., 0.], "stripes": 0, "combs": false, "maxGapMm": gap})).unwrap()["seams"][0].clone()
        };
        let seam = ask(0.5, Value::Null);
        assert!((seam["maxGapMm"].as_f64().unwrap() - 0.5).abs() < 1e-3, "{seam:?}");
        assert_eq!(seam["continuity"].as_str(), Some("none"));
        assert_ne!(ask(0.5, json!(0.6))["continuity"].as_str(), Some("none"));
        // Edges that run at different speeds still lie on each other.
        let mut slow = sheet(0., 20.);
        slow["knotsV"] = json!([0., 0., 0.2, 0.3, 0.4, 1., 1.]);
        let even = lines(json!({"surface": sheet(0., -20.), "others": [slow], "view": [0., 0., 1.], "across": [1., 0., 0.], "stripes": 0, "combs": false})).unwrap()["seams"].clone();
        assert!(even.as_array().unwrap().iter().all(|s| s["maxGapMm"].as_f64().unwrap() < 1e-6), "{even:?}");
    }
    #[test]
    fn combs_know_the_radius_and_zebra_follows_the_wall() {
        let shown = ask(wall(0., 5., 0.), json!([]), 8);
        assert!((shown["minRadiusMm"].as_f64().unwrap() - 5.).abs() < 1e-9);
        let zebra: Vec<Vec<Point>> = value_codec::from_value(shown["zebra"].clone()).unwrap();
        // The reflection turns by a half: from below to the side over four of the eight stripes and up again.
        assert_eq!(zebra.len(), 8, "{zebra:?}");
        for line in &zebra {
            for p in line {
                assert!((p[0].hypot(p[2]) - 5.).abs() < 1e-9);
                assert!((p[0] - line[0][0]).abs() < 0.02, "a stripe runs along the wall");
            }
            assert!((line[0][1] - line[line.len() - 1][1]).abs() > 19.99, "and to both of its ends");
        }
        let teeth: Vec<[Point; 2]> = value_codec::from_value(shown["teeth"].clone()).unwrap();
        assert!(teeth.iter().all(|[p, q]| q[0].hypot(q[2]) > p[0].hypot(p[2])), "teeth point away from the axis");
    }
    #[test]
    fn a_curve_has_a_comb_and_a_flat_sheet_has_none() {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let arc = json!({"degree": 2, "knots": [0., 0., 0., 1., 1., 1.], "controlPoints": [[3., 0.], [3., 3.], [0., 3.]], "weights": [1., half, 1.], "periodic": false});
        let shown = lines(json!({"curve": arc, "stripes": 0, "combs": true})).unwrap();
        assert!((shown["minRadiusMm"].as_f64().unwrap() - 3.).abs() < 1e-9);
        let flat = json!({
            "degreeU": 1, "degreeV": 1, "knotsU": [0., 0., 1., 1.], "knotsV": [0., 0., 1., 1.],
            "controlPoints": [[[0., 0., 0.], [0., 9., 0.]], [[9., 0., 0.], [9., 9., 0.]]],
            "weights": [[1., 1.], [1., 1.]], "periodicU": false, "periodicV": false,
        });
        let shown = ask(flat, json!([]), 8);
        for part in ["zebra", "teeth", "tips", "seams"] {
            assert_eq!(shown[part].as_array().unwrap().len(), 0, "{part}");
        }
        assert!(shown["minRadiusMm"].is_null());
    }
}
