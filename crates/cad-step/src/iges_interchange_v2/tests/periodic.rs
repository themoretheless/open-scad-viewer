use super::*;

fn periodic_patch(v: bool) -> Surface {
    let p = [(0., 0.), (2., 0.), (2., 2.), (0., 2.), (0., 0.)];
    let net: Vec<Vec<Vec<f64>>> = p
        .into_iter()
        .map(|(x, y)| vec![vec![x, y, 0.], vec![x, y, 2.]])
        .collect();
    let mut s = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4., 5.],
        knots_v: vec![0., 0., 1., 1.],
        weights: vec![vec![1.; 2]; 5],
        control_points: net,
        periodic_u: true,
        periodic_v: false,
    };
    if v {
        std::mem::swap(&mut s.knots_u, &mut s.knots_v);
        std::mem::swap(&mut s.periodic_u, &mut s.periodic_v);
        s.weights = vec![vec![1.; 5]; 2];
        s.control_points = (0..2)
            .map(|j| s.control_points.iter().map(|row| row[j].clone()).collect())
            .collect();
    }
    s.validate().unwrap();
    s
}

fn periodic_face(v: bool, bad: bool, split: bool) -> String {
    let s = periodic_patch(v);
    let mut w = Writer::new();
    let geom = w.emit(128, surface_values(&s).unwrap());
    let uv = |x: f64, y: f64| if v { [1. - y, x] } else { [x, y] };
    let mut parameters = vec![141, 1, 3, geom, 4];
    for (i, parts) in [
        vec![[uv(3.5, 0.25), uv(4., 0.25)], [uv(0., 0.25), uv(0.5, 0.25)]],
        vec![[uv(0.5, 0.25), uv(0.5, 0.75)]],
        vec![[uv(0.5, 0.75), uv(0., 0.75)], [uv(4., 0.75), uv(3.5, 0.75)]],
        vec![[uv(3.5, 0.75), uv(3.5, 0.25)]],
    ]
    .into_iter()
    .enumerate()
    {
        let mut xyz = vec![parts[0][0]];
        xyz.extend(parts.iter().map(|p| p[1]));
        let mut world = xyz
            .iter()
            .map(|p| s.evaluate(p[0], p[1]).unwrap().point.to_vec())
            .collect::<Vec<_>>();
        if bad && i == 0 {
            world[1][2] += 0.125;
        }
        if i == 2 {
            world.reverse();
        }
        let edge = emit(&mut w, world, 3);
        parameters.push(edge);
        parameters.push(if i == 2 { 2 } else { 1 });
        if split {
            parameters.push(parts.len());
            for piece in parts {
                parameters.push(emit(&mut w, piece.map(|p| p.to_vec()).to_vec(), 2));
            }
        } else {
            for p in &mut xyz {
                if p[usize::from(v)] < 2. {
                    p[usize::from(v)] += 4.;
                }
            }
            parameters.extend([
                1,
                emit(&mut w, xyz.into_iter().map(|p| p.to_vec()).collect(), 2),
            ]);
        }
    }
    let ring = w.emit(141, parameters.iter().map(usize::to_string).collect());
    w.emit(143, [143, 1, geom, 1, ring].map(|x| x.to_string()).to_vec());
    render(w).unwrap()
}
fn emit(w: &mut Writer, points: Vec<Vec<f64>>, dim: usize) -> usize {
    w.emit(
        126,
        curve_values(&Curve::from_polyline(points).unwrap(), dim).unwrap(),
    )
}

#[test]
fn bounded_iges_replays_both_periodic_axes_with_audited_joins() {
    for v in [false, true] {
        let mut cases = Vec::new();
        for split in [true, false] {
            let (model, _, report) = import_iges_v2(&periodic_face(v, false, split))
                .unwrap_or_else(|e| panic!("{v} {split}: {e:?}"));
            assert_eq!(model.edges.len(), 4);
            model.validate_continuous(100_000).unwrap();
            let repairs = &report.trim_repairs;
            assert_eq!(
                repairs
                    .iter()
                    .filter(|r| r.action == "joinSeamPolylines")
                    .count(),
                if split { 2 } else { 0 }
            );
            if split {
                let relocation = repairs.last().unwrap();
                assert_eq!(
                    relocation.action,
                    if v { "relocateSeamV" } else { "relocateSeamU" }
                );
                assert_eq!(relocation.chart_origin, Some(2.));
                assert!(relocation.agreement_cells > 0);
            }
            for c in &model.loops[0].coedges {
                for xy in &c.pcurve.control_points {
                    assert!((3.5..=4.5).contains(&xy[usize::from(v)]));
                }
            }
            cases.push(model.0);
        }
        assert_eq!(cases[0], cases[1]);
    }
}

#[test]
fn joining_uv_branches_never_masks_a_wrong_space_curve() {
    for v in [false, true] {
        let e = import_iges_v2(&periodic_face(v, true, true)).unwrap_err();
        assert!(e.message.contains("continuous agreement"), "{e:?}");
    }
}

// Foreign AP242 data, without a topology identity payload or an authored-chart
// marker. Only the single-entity spline encoders are shared with the writer.
fn foreign_step(v: bool, bad: bool) -> String {
    use crate::step_v3_export::{
        Writer as Part21, emit_curve_source, emit_surface_source, refs_text,
    };
    let s = periodic_patch(v);
    let mut w = Part21::new();
    let geom = emit_surface_source(&mut w, &s);
    let chart =
        w.emit("(GEOMETRIC_REPRESENTATION_CONTEXT(2)REPRESENTATION_CONTEXT('','2D'))".into());
    let uv = |x: f64, y: f64| if v { vec![1. - y, x] } else { vec![x, y] };
    let paths = [
        vec![uv(3.5, 0.25), uv(4., 0.25), uv(4.5, 0.25)],
        vec![uv(0.5, 0.25), uv(0.5, 0.75)],
        vec![uv(0.5, 0.75), uv(0., 0.75), uv(-0.5, 0.75)],
        vec![uv(3.5, 0.75), uv(3.5, 0.25)],
    ];
    let at = |p: &Vec<f64>| {
        let mut a = [p[0], p[1]];
        let k = usize::from(v);
        a[k] = a[k].rem_euclid(4.);
        s.evaluate(a[0], a[1]).unwrap().point.to_vec()
    };
    let vertices = paths
        .iter()
        .map(|path| {
            let p = w.point(&at(&path[0]));
            w.emit(format!("VERTEX_POINT('',#{p})"))
        })
        .collect::<Vec<_>>();
    let mut uses = Vec::new();
    for (i, path) in paths.into_iter().enumerate() {
        let mut xyz = path.iter().map(&at).collect::<Vec<_>>();
        if bad && i == 0 {
            xyz[1][2] += 0.125;
        }
        let world = emit_curve_source(&mut w, &Curve::from_polyline(xyz).unwrap());
        let p = emit_curve_source(&mut w, &Curve::from_polyline(path).unwrap());
        let dr = w.emit(format!("DEFINITIONAL_REPRESENTATION('',(#{p}),#{chart})"));
        let pc = w.emit(format!("PCURVE('',#{geom},#{dr})"));
        let sc = w.emit(format!("SURFACE_CURVE('',#{world},(#{pc}),.PCURVE_S1.)"));
        let edge = w.emit(format!(
            "EDGE_CURVE('',#{},#{},#{sc},.T.)",
            vertices[i],
            vertices[(i + 1) % 4]
        ));
        uses.push(w.emit(format!("ORIENTED_EDGE('',*,*,#{edge},.T.)")));
    }
    let wire = w.emit(format!("EDGE_LOOP('',({}))", refs_text(&uses)));
    let outer = w.emit(format!("FACE_OUTER_BOUND('',#{wire},.T.)"));
    let face = w.emit(format!("ADVANCED_FACE('',(#{outer}),#{geom},.T.)"));
    let shell = w.emit(format!("OPEN_SHELL('',(#{face}))"));
    let sheet = w.emit(format!("SHELL_BASED_SURFACE_MODEL('',(#{shell}))"));
    let unit = w.emit("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".into());
    let context=w.emit(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#{unit}))REPRESENTATION_CONTEXT('','3D'))"));
    let representation = w.emit(format!(
        "MANIFOLD_SURFACE_SHAPE_REPRESENTATION('',(#{sheet}),#{context})"
    ));
    let app = w.emit("APPLICATION_CONTEXT('managed model based 3d engineering')".into());
    let product_context = w.emit(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let product = w.emit(format!("PRODUCT('sheet','sheet','',(#{product_context}))"));
    let formation = w.emit(format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
    let context = w.emit(format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"
    ));
    let definition = w.emit(format!(
        "PRODUCT_DEFINITION('design','',#{formation},#{context})"
    ));
    let shape = w.emit(format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
    w.emit(format!(
        "SHAPE_DEFINITION_REPRESENTATION(#{shape},#{representation})"
    ));
    let lines = w
        .rows
        .iter()
        .enumerate()
        .map(|(i, s)| format!("#{}={s};", i + 1))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Periodic sheet'),'2;1');\nFILE_NAME('sheet.step','',(''),(''),'fixture','fixture','');\nFILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING'));\nENDSEC;\nDATA;\n{lines}\nENDSEC;\nEND-ISO-10303-21;\n"
    )
}

#[test]
fn foreign_step_replays_unconnected_periodic_charts_and_preserves_reexport() {
    for v in [false, true] {
        let text = foreign_step(v, false);
        let (model, _, r) = crate::import_step_v9(&text).unwrap();
        assert_eq!(r.trim_repairs.len(), 1);
        assert_eq!(
            r.trim_repairs[0].action,
            if v { "relocateSeamV" } else { "relocateSeamU" }
        );
        assert_eq!(r.trim_repairs[0].chart_origin, Some(2.));
        model.validate_continuous(100_000).unwrap();
        let (text, _, _) = crate::export_step_v9(&model).unwrap();
        let (again, _, r) = crate::import_step_v9(&text).unwrap();
        assert!(r.trim_repairs.is_empty());
        assert_eq!(again.0, model.0);
        let e = crate::import_step_v9(&foreign_step(v, true)).unwrap_err();
        assert!(e.message.contains("correspondence"), "{e:?}");
    }
}
