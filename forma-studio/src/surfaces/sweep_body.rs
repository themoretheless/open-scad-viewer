#[cfg(not(feature = "web-window"))]
mod wasm_host {
    use serde_json::Value;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(raw_module = "../../forma/solidGeometryHost.mjs")]
    extern "C" {
        #[wasm_bindgen(catch)]
        fn dispatchGeometryJson(request: &str) -> Result<String, JsValue>;
    }

    pub fn geometry(request: Value) -> Result<Value, String> {
        let reply = dispatchGeometryJson(&request.to_string()).map_err(|err| {
            js_sys::Reflect::get(&err, &"message".into())
                .ok()
                .and_then(|v| v.as_string())
                .or_else(|| err.as_string())
                .unwrap_or_else(|| format!("{err:?}"))
        })?;
        serde_json::from_str(&reply).map_err(|e| e.to_string())
    }
}

#[cfg(not(feature = "web-window"))]
pub use wasm_host::geometry;

#[cfg(feature = "web-window")]
mod native_sweep {
    use crate::sweep_frames::{
        add, close_frames, cross, dot, frames, norm, sub, turn_frames, twist_step, unit, Point,
    };
    use nurbs_geometry::curve::Curve;
    use serde_json::{json, Value};

    pub fn geometry(request: Value) -> Result<Value, String> {
        let input = value_codec::from_str(&request.to_string()).map_err(|e| e.to_string())?;
        let result = geometry_bridge::dispatch(input).map_err(|e| e.message)?;
        serde_json::from_str(&result.to_string()).map_err(|e| e.to_string())
    }

    fn lift(p: &[f64]) -> Point {
        std::array::from_fn(|i| p.get(i).copied().unwrap_or_default())
    }
    fn point(curve: &Curve, u: f64) -> Result<Point, String> {
        Ok(lift(
            &curve.evaluate_validated(u).map_err(|e| e.message)?.point,
        ))
    }
    fn normal_axis(t: Point) -> Point {
        let mut axis = [0.; 3];
        let i = (0..3)
            .min_by(|&i, &j| t[i].abs().total_cmp(&t[j].abs()))
            .unwrap();
        axis[i] = 1.;
        unit(cross(t, axis))
    }
    fn sample(path: &Curve, tolerance: f64, step: f64) -> Result<Vec<Point>, String> {
        if !(1e-6..=10.).contains(&tolerance) {
            return Err("Допуск пути должен быть от 0,000001 до 10 мм".into());
        }
        let [a, b] = path.domain();
        let mut stations = Vec::new();
        for i in 0..=16 {
            let u = a + (b - a) * i as f64 / 16.;
            stations.push((u, point(path, u)?));
        }
        loop {
            let mut refined = vec![stations[0]];
            for pair in stations.windows(2) {
                let [(u, p), (v, q)] = [pair[0], pair[1]];
                let mid = (u + v) * 0.5;
                let exact = point(path, mid)?;
                if norm(sub(exact, add(p, sub(q, p), 0.5))) > tolerance || norm(sub(q, p)) > step {
                    refined.push((mid, exact));
                }
                refined.push((v, q));
            }
            if refined.len() > 2001 {
                return Err("Для пути нужно больше 2000 сечений. Увеличьте допуск.".into());
            }
            if refined.len() == stations.len() {
                break;
            }
            stations = refined;
        }
        let mut points: Vec<_> = stations.into_iter().map(|(_, p)| p).collect();
        points.dedup_by(|a, b| norm(sub(*a, *b)) <= 1e-9);
        Ok(points)
    }
    fn segment_distance(a: Point, b: Point, c: Point, d: Point) -> f64 {
        let (u, v, r) = (sub(b, a), sub(d, c), sub(a, c));
        let (aa, ee, uv, ur, vr) = (dot(u, u), dot(v, v), dot(u, v), dot(u, r), dot(v, r));
        let den = aa * ee - uv * uv;
        let mut s = if den > 1e-18 {
            ((uv * vr - ur * ee) / den).clamp(0., 1.)
        } else {
            0.
        };
        let t = (uv * s + vr) / ee;
        if t < 0. {
            s = (-ur / aa).clamp(0., 1.);
        } else if t > 1. {
            s = ((uv - ur) / aa).clamp(0., 1.);
        }
        norm(sub(add(a, u, s), add(c, v, t.clamp(0., 1.))))
    }

    fn check_clearance(points: &[Point], closed: bool, radius: f64) -> Result<(), String> {
        let mut triples = points
            .windows(3)
            .map(|p| [p[0], p[1], p[2]])
            .collect::<Vec<_>>();
        if closed {
            triples.push([points[points.len() - 2], points[0], points[1]]);
        }
        for [a, b, c] in triples {
            let (ab, bc, ac) = (sub(b, a), sub(c, b), sub(c, a));
            let area = norm(cross(ab, bc));
            if area > 1e-18 && norm(ab) * norm(bc) * norm(ac) / (2. * area) <= radius * (1. + 1e-6)
            {
                return Err("Радиус изгиба пути слишком мал для профиля".into());
            }
        }
        let mut arc = vec![0.];
        for p in points.windows(2) {
            arc.push(arc.last().unwrap() + norm(sub(p[1], p[0])));
        }
        for i in 0..points.len() - 1 {
            for j in i + 2..points.len() - 1 {
                let mut gap = arc[j] - arc[i + 1];
                if closed {
                    gap = gap.min(arc.last().unwrap() - arc[j + 1] + arc[i]);
                }
                if gap > std::f64::consts::PI * radius
                    && segment_distance(points[i], points[i + 1], points[j], points[j + 1])
                        < 2. * radius
                {
                    return Err("Протянутый профиль пересекает себя".into());
                }
            }
        }
        Ok(())
    }

    /// `twist` turns the profile about the path from start to end, in degrees.
    pub fn build(
        profile: &Curve,
        path: &Curve,
        tolerance: f64,
        twist: f64,
    ) -> Result<Value, String> {
        if twist.is_nan() || twist.abs() > 3600. {
            return Err("Закрутка должна быть от −3600° до 3600°".into());
        }
        profile.validate().map_err(|e| e.message)?;
        path.validate().map_err(|e| e.message)?;
        let controls = &profile.control_points;
        if !profile.periodic && norm(sub(lift(&controls[0]), lift(controls.last().unwrap()))) > 1e-7
        {
            return Err("Для твердотельной протяжки нужен замкнутый профиль".into());
        }
        let curve_json = |c: &Curve| -> Result<Value, String> {
            serde_json::from_str(&value_codec::to_string(c).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())
        };
        if path.degree == 1 && !path.periodic {
            let mut points: Vec<_> = path.control_points.iter().map(|p| lift(p)).collect();
            points.dedup_by(|a, b| norm(sub(*a, *b)) <= 1e-9);
            if points.len() < 2 {
                return Err("Путь должен содержать две различные точки".into());
            }
            let normal = normal_axis(sub(points[1], points[0]));
            if twist != 0. {
                let law = |a: f64, b: f64| json!({"degree":1,"knots":[0,0,1,1],"values":[a,b],"weights":[1,1]});
                let result = geometry(json!({"op":"brep_progressive_miter_body",
                    "loops":[[curve_json(profile)?]],"points":points,"scale":law(1.,1.),"twist":law(0.,twist),
                    "options":{"normal":normal,"miterLimit":4,"maxSteps":1024,"maxDeviation":tolerance}}))?;
                return Ok(result["model"].clone());
            }
            let result = geometry(
                json!({"op":"brep_miter_body","loops":[[curve_json(profile)?]],"points":points,"normal":normal,"miterLimit":4,"closed":false}),
            )?;
            return Ok(result["model"].clone());
        }
        let turn = twist.to_radians();
        let mut points = sample(path, tolerance, f64::INFINITY)?;
        if points.len() < 2 {
            return Err("Путь слишком короткий".into());
        }
        let origin = points[0];
        let radius = profile
            .sample_uniform(64, false)
            .map_err(|e| e.message)?
            .iter()
            .map(|p| norm(sub(lift(p), origin)))
            .fold(0., f64::max);
        if turn != 0. {
            let length = points.windows(2).map(|p| norm(sub(p[1], p[0]))).sum();
            points = sample(path, tolerance, twist_step(turn, length, radius, tolerance))?;
        }
        let closed = path.periodic || norm(sub(origin, *points.last().unwrap())) <= tolerance;
        if closed {
            if norm(sub(origin, *points.last().unwrap())) <= tolerance {
                points.pop();
            }
            if points.len() < 3 {
                return Err("Недостаточно точек замкнутого пути".into());
            }
            points.push(origin);
        }
        if closed && (twist / 360. - (twist / 360.).round()).abs() > 1e-9 {
            return Err("На замкнутом пути закрутка должна быть кратна 360°".into());
        }
        check_clearance(&points, closed, radius)?;
        let [a, b] = path.domain();
        let tangent = |u: f64, sign: f64| -> Result<Point, String> {
            let h = (b - a) * 1e-5 * sign;
            let (q, m, n) = (
                point(path, u)?,
                point(path, u + h)?,
                point(path, u + 2. * h)?,
            );
            Ok(unit(add(sub(m, q), sub(n, q), -0.25)).map(|x| x * sign))
        };
        let start = tangent(a, 1.)?;
        if controls
            .iter()
            .any(|p| dot(sub(lift(p), origin), start).abs() > 1e-6 * radius.max(1.))
        {
            return Err("Профиль должен лежать в плоскости, нормальной к началу пути".into());
        }
        let mut basis = frames(
            &points,
            normal_axis(start),
            closed,
            (!closed).then_some(start),
            (!closed).then_some(tangent(b, -1.)?),
        )?;
        if closed {
            close_frames(&mut basis);
        }
        if turn != 0. {
            turn_frames(&mut basis, turn);
        }
        let first = basis[0];
        let mut sections = Vec::new();
        for (i, f) in basis.iter().enumerate() {
            let mut c = profile.clone();
            if i != 0 && !(closed && i + 1 == basis.len()) {
                c.control_points = controls
                    .iter()
                    .map(|p| {
                        let d = sub(lift(p), origin);
                        add(
                            add(add(f.origin, f.r, dot(d, first.r)), f.s, dot(d, first.s)),
                            f.t,
                            dot(d, first.t),
                        )
                        .to_vec()
                    })
                    .collect();
            }
            sections.push(vec![vec![curve_json(&c)?]]);
        }
        geometry(
            json!({"op":if closed{"brep_nurbs_periodic_section_loft"}else{"brep_nurbs_rational_section_loft"},"sections":sections}),
        )
    }
}

#[cfg(feature = "web-window")]
pub use native_sweep::{build, geometry};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use serde_json::json;

    #[test]
    fn sweep_boolean_updates_multiple_targets_in_one_undo_step() {
        let mut model = Model::new();
        let w = std::f64::consts::FRAC_1_SQRT_2;
        for (name, r, z, end) in [("outer", 3., 0., 10.), ("inner", 1., -1., 11.)] {
            let points = [
                [1., 0.],
                [1., 1.],
                [0., 1.],
                [-1., 1.],
                [-1., 0.],
                [-1., -1.],
                [0., -1.],
                [1., -1.],
                [1., 0.],
            ]
            .map(|[x, y]| [r * x, r * y, z]);
            let curve = json!({"degree":2,"knots":[0,0,0,0.25,0.25,0.5,0.5,0.75,0.75,1,1,1],"weights":[1,w,1,w,1,w,1,w,1],"controlPoints":points});
            let path = json!({"degree":1,"knots":[0,0,1,1],"weights":[1,1],"controlPoints":[[0,0,z],[0,0,end]]});
            for (id, item) in [(name.to_owned(), curve), (format!("{name}-path"), path)] {
                model
                    .dispatch(
                        "insertNurbsCurve",
                        &[json!({"id":id,"name":id,"curve":item})],
                    )
                    .unwrap();
            }
        }
        let begin = |m: &mut Model, profile: &str, mode: &str| {
            m.dispatch("clearSelection", &[]).unwrap();
            m.dispatch("beginSweep", &[]).unwrap();
            for id in [profile.to_owned(), format!("{profile}-path")] {
                m.dispatch("toggleLoftSection", &[json!(id)]).unwrap();
            }
            m.dispatch("setSweepResult", &[json!(mode)]).unwrap();
        };
        for _ in 0..2 {
            begin(&mut model, "outer", "new");
            model.dispatch("applySweep", &[]).unwrap();
        }
        let initial = model.groups.clone();
        let ids: Vec<_> = initial
            .nurbs
            .iter()
            .filter(|(_, o)| o.definition.get("brep").is_some())
            .map(|(_, o)| o.definition["id"].clone())
            .collect();
        for op in ["difference", "intersection", "union"] {
            begin(&mut model, "inner", op);
            model
                .dispatch("toggleSweepTarget", std::slice::from_ref(&ids[1]))
                .unwrap();
            model.dispatch("applySweep", &[]).unwrap();
            let expected = match op {
                "difference" => 80.,
                "intersection" => 10.,
                _ => 92.,
            } * std::f64::consts::PI;
            let bodies: Vec<_> = model.brep_bodies().collect();
            assert_eq!(bodies.len(), 2);
            for (_, mesh) in bodies {
                assert!((mesh.volume().abs() / expected - 1.).abs() < 0.02);
            }
            for id in &ids {
                assert!(model
                    .groups
                    .nurbs
                    .iter()
                    .any(|(_, o)| o.definition["id"] == *id));
            }
            model.dispatch("undo", &[]).unwrap();
            assert!(std::sync::Arc::ptr_eq(&initial, &model.groups));
        }
    }

    #[test]
    fn a_twist_turns_the_body_and_a_ring_takes_whole_turns_only() {
        use crate::sweep_body::build;
        use serde_json::Value;
        let curve = |degree: usize, knots: Value, weights: Value, points: Value| {
            value_codec::from_str::<nurbs_geometry::curve::Curve>(
                &json!({"degree":degree,"knots":knots,"weights":weights,"controlPoints":points})
                    .to_string(),
            )
            .unwrap()
        };
        let rectangle = |points: Value| {
            curve(1, json!([0, 0, 1, 2, 3, 4, 4]), json!([1, 1, 1, 1, 1]), points)
        };
        let flat = rectangle(json!([[-2,-1,0],[2,-1,0],[2,1,0],[-2,1,0],[-2,-1,0]]));
        let line = curve(1, json!([0, 0, 1, 1]), json!([1, 1]), json!([[0,0,0],[0,0,20]]));
        let smooth = curve(2, json!([0,0,0,1,1,1]), json!([1,1,1]), json!([[0,0,0],[0,0,10],[0,0,20]]));
        let angle = 0.5f64.atan() + std::f64::consts::FRAC_PI_6;
        let (s, c) = angle.sin_cos();
        let corner = [5f64.sqrt() * c, 5f64.sqrt() * s, 20.];
        for path in [&line, &smooth] {
            let brep = build(&flat, path, 0.01, 30.).unwrap();
            let mesh = crate::nurbs::body_mesh(&brep, 4).unwrap();
            assert!((mesh.volume().abs() / 160. - 1.).abs() < 0.01);
            assert!(mesh.positions.chunks(3).any(|p| {
                (0..3).map(|i| (p[i] - corner[i]).abs()).fold(0., f64::max) < 1e-9
            }));
        }
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let ring = curve(
            2,
            json!([0,0,0,0.25,0.25,0.5,0.5,0.75,0.75,1,1,1]),
            json!([1,w,1,w,1,w,1,w,1]),
            json!([[20,0,0],[20,20,0],[0,20,0],[-20,20,0],[-20,0,0],[-20,-20,0],[0,-20,0],[20,-20,0],[20,0,0]]),
        );
        let radial = rectangle(json!([[18,0,-1],[22,0,-1],[22,0,1],[18,0,1],[18,0,-1]]));
        let brep = build(&radial, &ring, 0.01, 360.).unwrap();
        let object = crate::nurbs::Object::from_definition("brep", json!({"id":"r","name":"r","brep":brep})).unwrap();
        assert!(object.retained_bytes() > 0);
        assert!(build(&radial, &ring, 0.01, 90.).unwrap_err().contains("360°"));
        assert!(build(&flat, &line, 0.01, f64::NAN).is_err());
    }

    #[test]
    fn quarter_circle_sweep_creates_closed_body_keeps_curves_and_exports() {
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let mut model = Model::new();
        let profile = json!({"degree":2,"knots":[0,0,0,0.25,0.25,0.5,0.5,0.75,0.75,1,1,1],
            "weights":[1,w,1,w,1,w,1,w,1],"controlPoints":[[22,0,0],[22,0,2],[20,0,2],[18,0,2],[18,0,0],[18,0,-2],[20,0,-2],[22,0,-2],[22,0,0]]});
        let path = json!({"degree":2,"knots":[0,0,0,1,1,1],"weights":[1,w,1],"controlPoints":[[20,0,0],[20,20,0],[0,20,0]]});
        for (id, curve) in [("profile", profile), ("path", path)] {
            model
                .dispatch(
                    "insertNurbsCurve",
                    &[json!({"id":id,"name":id,"curve":curve})],
                )
                .unwrap();
        }
        let before = model.groups.clone();
        model
            .dispatch("executeCommand", &[json!("nurbs-sweep")])
            .unwrap();
        model
            .dispatch("toggleLoftSection", &[json!("profile")])
            .unwrap();
        model.dispatch("reverseSectionOrder", &[]).unwrap();
        model.dispatch("setSweepResult", &[json!("new")]).unwrap();
        model.dispatch("applySweep", &[]).unwrap();
        let (brep, mesh) = model.brep_bodies().next().unwrap();
        let report = geometry(json!({"op":"brep_nurbs_inspect","model":brep})).unwrap();
        assert_eq!(report["topologyValid"], true);
        assert_eq!(report["boundaryEdgeCount"], 0);
        let expected = 40. * std::f64::consts::PI.powi(2);
        assert!((mesh.volume().abs() / expected - 1.).abs() < 0.02);
        assert!(model.dispatch("exportStl", &[]).unwrap()["stl"]
            .as_str()
            .unwrap()
            .contains("facet normal"));
        model
            .dispatch("setExportFormat", &[json!("stl_binary")])
            .unwrap();
        let files = crate::export::artifacts(&model).unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].data.len() > 84);
        model.dispatch("undo", &[]).unwrap();
        assert!(std::sync::Arc::ptr_eq(&before, &model.groups));
    }
}
