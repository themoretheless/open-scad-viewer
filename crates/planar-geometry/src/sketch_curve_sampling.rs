#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveKind {
    Circle,
    Arc,
}
pub fn arc_direction(degrees: f64) -> [f64; 2] {
    let a = degrees.rem_euclid(360.);
    match a {
        0. => [1., 0.],
        90. => [0., 1.],
        180. => [-1., 0.],
        270. => [0., -1.],
        _ => {
            let (s, c) = a.to_radians().sin_cos();
            [c, s]
        }
    }
}
pub fn sample(
    kind: CurveKind,
    center: [f64; 2],
    radius: f64,
    start: f64,
    sweep: f64,
) -> Result<Vec<[f64; 2]>, &'static str> {
    if !center
        .into_iter()
        .chain([radius, start, sweep])
        .all(f64::is_finite)
        || !(0.01..=1e6).contains(&radius)
        || !(0.1..=360.).contains(&sweep.abs())
    {
        return Err("Invalid circle or arc parameters.");
    }
    let sweep = if kind == CurveKind::Circle {
        360.
    } else {
        sweep
    };
    let n = (sweep.abs() / 3.).ceil().max(8.) as usize;
    let count = if kind == CurveKind::Circle { n } else { n + 1 };
    let mut points = Vec::with_capacity(count);
    for i in 0..count {
        let [c, s] = arc_direction(if i == n {
            start + sweep
        } else {
            start + sweep * i as f64 / n as f64
        });
        let p = [center[0] + radius * c, center[1] + radius * s];
        if !p.into_iter().all(f64::is_finite) {
            return Err("Sketch geometry exceeds finite numeric range.");
        }
        points.push(p);
    }
    Ok(points)
}

pub fn slot(a: [f64; 2], b: [f64; 2], width: f64) -> Result<Vec<[f64; 2]>, &'static str> {
    if !a
        .into_iter()
        .chain(b)
        .chain([width])
        .all(|x| x.is_finite() && x.abs() <= 1e6)
        || width < 0.02
        || (b[0] - a[0]).hypot(b[1] - a[1]) < 1e-6
    {
        return Err("Slot requires distinct centers and width between 0.02 and 1000000 mm.");
    }
    let angle = (b[1] - a[1]).atan2(b[0] - a[0]);
    let mut points = Vec::with_capacity(66);
    for (center, start) in [
        (b, angle - std::f64::consts::FRAC_PI_2),
        (a, angle + std::f64::consts::FRAC_PI_2),
    ] {
        for i in 0..=32 {
            let t = start + std::f64::consts::PI * i as f64 / 32.;
            let p = [
                center[0] + width * 0.5 * t.cos(),
                center[1] + width * 0.5 * t.sin(),
            ];
            if p.iter().any(|x| !x.is_finite() || x.abs() > 1e6) {
                return Err("Slot exceeds coordinate range.");
            }
            points.push(p);
        }
    }
    Ok(points)
}
