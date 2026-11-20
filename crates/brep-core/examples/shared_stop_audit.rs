//! Audit exact strip/stop pairs before a binary64 storage conversion.
use brep_core::{Model, region_replacement::exact_shared_stop};
use num_rational::BigRational as Q;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("Expected sewn corner model")?;
    let m: Model = value_codec::from_str(&std::fs::read_to_string(path)?)?;
    let n = m.faces.len() / 6;
    if n == 0 || m.faces.len() != 6 * n {
        return Err("Expected a six-face-per-arm convex corner".into());
    }
    let mut rows = Vec::new();
    for i in 0..n {
        let f = 2 * n + 2 * i;
        let s = &m.faces[f].surface;
        let stop = &m.faces[f + 1].surface;
        let apex = &stop.control_points[0][1];
        let pair = exact_shared_stop(s, apex.as_slice().try_into()?, m.tolerance_mm)?;
        let tol = Q::from_float(m.tolerance_mm).unwrap();
        assert!(pair.deviation_upper_mm <= tol);
        for (u, row) in pair.strip.iter().enumerate() {
            assert_eq!(row[4], pair.stop[u][0]);
            for k in 0..3 {
                let a = Q::from_float(s.control_points[u][0][k]).unwrap();
                let b = Q::from_float(s.control_points[u][1][k]).unwrap();
                assert_eq!(row[0][k], a);
                assert_eq!(
                    (&row[1][k] - &row[0][k]) * Q::from_integer(4.into()),
                    &b - &a
                );
                assert_eq!(&row[2][k] + &row[0][k], &row[1][k] + &row[1][k]);
                if u == 0 || u == 5 {
                    for (j, p) in row.iter().enumerate() {
                        assert_eq!(p[k], &a + (&b - &a) * Q::new(j.into(), 4.into()));
                    }
                }
            }
        }
        if let Some(dir) = std::env::args().nth(2) {
            let strip: Vec<_> = pair
                .strip
                .iter()
                .map(|r| r.each_ref().map(|p| p.each_ref().map(ToString::to_string)))
                .collect();
            let stop: Vec<_> = pair
                .stop
                .iter()
                .map(|r| r.each_ref().map(|p| p.each_ref().map(ToString::to_string)))
                .collect();
            std::fs::write(
                std::path::Path::new(&dir).join(format!("{f}.json")),
                value_codec::to_string(&strip)?,
            )?;
            std::fs::write(
                std::path::Path::new(&dir).join(format!("{}.json", f + 1)),
                value_codec::to_string(&stop)?,
            )?;
        }
        rows.push(value_codec::json!({"strip":f,"stop":f+1,"deviationL1UpperMmExact":pair.deviation_upper_mm.to_string()}));
    }
    println!("{}", value_codec::to_string_pretty(&rows)?);
    Ok(())
}
