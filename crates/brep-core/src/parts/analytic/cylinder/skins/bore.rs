//! Tensor product of the circular station and a meridian. The two arc
//! directions share their exact endpoint rings with the adjacent patches.
use super::*;

#[derive(Clone, Copy)]
pub(crate) struct MeridianSpan {
    pub start: [f64; 2],
    pub end: [f64; 2],
    /// The middle pole of a rational quarter circle, or None for a line.
    pub corner: Option<[f64; 2]>,
}

fn quarter(b: &mut Builder, a: &Rim, d: &Rim, span: MeridianSpan, pole: [f64; 2]) {
    let [p, q] = [span.start, span.end];
    let seam = |k: usize| Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: [p, pole, q]
            .iter()
            .map(|[r, z]| vec![QUADRANTS[k][0] * r, QUADRANTS[k][1] * r, *z])
            .collect(),
        weights: vec![1., WEIGHT, 1.],
        periodic: false,
    };
    for i in 0..4 {
        let j = (i + 1) % 4;
        let [x, y, z] = [p, pole, q].map(|[r, h]| arc(r, h, i));
        let surface = Surface {
            degree_u: 2,
            degree_v: 2,
            knots_u: x.knots.clone(),
            knots_v: x.knots.clone(),
            control_points: (0..3)
                .map(|k| {
                    vec![
                        x.control_points[k].clone(),
                        y.control_points[k].clone(),
                        z.control_points[k].clone(),
                    ]
                })
                .collect(),
            weights: x.weights.iter().map(|w| vec![*w, w * WEIGHT, *w]).collect(),
            periodic_u: false,
            periodic_v: false,
        };
        b.rectangular_patch(
            surface,
            [a.vertices[i], a.vertices[j], d.vertices[j], d.vertices[i]],
            [x, seam(j), reversed(z), reversed(seam(i))],
        );
    }
}

pub(crate) fn bore_tool(spans: &[MeridianSpan], tol: f64) -> Result<Model> {
    let first = spans
        .first()
        .ok_or_else(|| Error::new("BREP_BORE_FINISH_REFUSED", "Empty bore meridian"))?;
    let mut b = Builder::new();
    b.model.tolerance_mm = tol;
    let [r, z] = first.start;
    let mut rim = Rim::build(&mut b, r, z);
    rim.cover(&mut b, z, None, true);
    let mut p = first.start;
    for &span in spans {
        if span.start != p || span.end == p {
            return Err(Error::new(
                "BREP_BORE_FINISH_REFUSED",
                "Noncontiguous bore meridian",
            ));
        }
        let [s, h] = span.end;
        let next = Rim::build(&mut b, s, h);
        if let Some(pole) = span.corner {
            quarter(&mut b, &rim, &next, span, pole);
        } else {
            b.band(rim.vertices, next.vertices, p, span.end, false);
        }
        rim = next;
        p = span.end;
    }
    rim.cover(&mut b, p[1], None, false);
    b.finish()
}

pub(crate) fn annular_channel(r: [f64; 2], z: [f64; 2], tol: f64) -> Result<Model> {
    let mut b = Builder::new();
    b.model.tolerance_mm = tol;
    let [inner, outer] = r;
    let cavity = wall(
        &mut b,
        AxialProfile {
            r: [outer; 2],
            z,
            bore: Some(inner),
        },
        false,
    );
    let inside = cavity.inner.as_ref().expect("through channel");
    for i in 0..2 {
        cavity.sides[i].cover(&mut b, z[i], Some(&inside[i]), i == 0);
    }
    b.finish()
}
