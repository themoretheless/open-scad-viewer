//! Exchange files whose edges carry no curve in the charts of their faces, and whose
//! geometry is looser than the kernel: each body was refused by one rule before.
use cad_step::{StepGeometryImport, import_step_geometry};
use std::f64::consts::PI;

/// Numbers entities in the order in which they are written.
#[derive(Default)]
struct File(Vec<String>);

impl File {
    fn put(&mut self, entity: impl Into<String>) -> usize {
        self.0.push(entity.into());
        self.0.len()
    }
    fn triple(&mut self, kind: &str, p: [f64; 3]) -> usize {
        self.put(format!("{kind}('',({:?},{:?},{:?}))", p[0], p[1], p[2]))
    }
    fn vertex(&mut self, p: [f64; 3]) -> usize {
        let p = self.triple("CARTESIAN_POINT", p);
        self.put(format!("VERTEX_POINT('',#{p})"))
    }
    fn frame(&mut self, o: [f64; 3], z: [f64; 3], x: [f64; 3]) -> usize {
        let (o, z, x) = (self.triple("CARTESIAN_POINT", o), self.triple("DIRECTION", z), self.triple("DIRECTION", x));
        self.put(format!("AXIS2_PLACEMENT_3D('',#{o},#{z},#{x})"))
    }
    fn circle(&mut self, vertices: [usize; 2], z: f64, radius: f64) -> usize {
        let frame = self.frame([0., 0., z], [0., 0., 1.], [1., 0., 0.]);
        let circle = self.put(format!("CIRCLE('',#{frame},{radius:?})"));
        self.edge(vertices, circle)
    }
    fn edge(&mut self, [a, b]: [usize; 2], curve: usize) -> usize {
        self.put(format!("EDGE_CURVE('',#{a},#{b},#{curve},.T.)"))
    }
    /// Each bound lists its edges with their directions; the first one is the outer bound.
    fn face(&mut self, surface: usize, same_sense: bool, bounds: &[&[(usize, bool)]]) -> usize {
        let flag = |b: bool| if b { ".T." } else { ".F." };
        let mut list = Vec::new();
        for (i, bound) in bounds.iter().enumerate() {
            let uses = bound
                .iter()
                .map(|&(edge, forward)| {
                    format!("#{}", self.put(format!("ORIENTED_EDGE('',*,*,#{edge},{})", flag(forward))))
                })
                .collect::<Vec<_>>();
            let wire = self.put(format!("EDGE_LOOP('',({}))", uses.join(",")));
            let kind = if i == 0 { "FACE_OUTER_BOUND" } else { "FACE_BOUND" };
            list.push(format!("#{}", self.put(format!("{kind}('',#{wire},.T.)"))));
        }
        self.put(format!("ADVANCED_FACE('',({}),#{surface},{})", list.join(","), flag(same_sense)))
    }
    fn plane(&mut self, z: f64, up: f64) -> usize {
        let frame = self.frame([0., 0., z], [0., 0., up], [1., 0., 0.]);
        self.put(format!("PLANE('',#{frame})"))
    }
    fn import(mut self, faces: &[usize], uncertainty: f64) -> StepGeometryImport {
        let faces = faces.iter().map(|f| format!("#{f}")).collect::<Vec<_>>().join(",");
        let shell = self.put(format!("CLOSED_SHELL('',({faces}))"));
        let solid = self.put(format!("MANIFOLD_SOLID_BREP('part',#{shell})"));
        let mm = self.put("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
        let rad = self.put("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
        let sr = self.put("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())");
        let near = self.put(format!(
            "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({uncertainty:?}),#{mm},'distance_accuracy_value','')"
        ));
        let context = self.put(format!(
            "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{near}))\
             GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{rad},#{sr}))REPRESENTATION_CONTEXT('',''))"
        ));
        let frame = self.frame([0.; 3], [0., 0., 1.], [1., 0., 0.]);
        let shape = self.put(format!("ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{frame},#{solid}),#{context})"));
        let app = self.put("APPLICATION_CONTEXT('managed model based 3d engineering')");
        let product_context = self.put(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
        let product = self.put(format!("PRODUCT('part','part','',(#{product_context}))"));
        let formation = self.put(format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
        let design = self.put(format!("PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"));
        let definition = self.put(format!("PRODUCT_DEFINITION('design','',#{formation},#{design})"));
        let property = self.put(format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
        self.put(format!("SHAPE_DEFINITION_REPRESENTATION(#{property},#{shape})"));
        let data = self.0.iter().enumerate().map(|(i, e)| format!("#{}={e};\n", i + 1)).collect::<String>();
        let text = format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\n\
             FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF {{ 1 0 10303 442 1 1 4 }}'));\n\
             ENDSEC;\nDATA;\n{data}ENDSEC;\nEND-ISO-10303-21;\n"
        );
        import_step_geometry(&text).unwrap_or_else(|e| panic!("{}: {}", e.code, e.message))
    }
}

fn volume(imported: &StepGeometryImport) -> f64 {
    imported.model.validate().unwrap();
    brep_core::analysis::mass_properties(&imported.model, 1e-4, 2_000_000).unwrap().signed_volume_mm3
}

fn repaired(imported: &StepGeometryImport, action: &str) -> bool {
    imported.report.trim_repairs.iter().any(|repair| repair.action == action)
}

/// The rim circles are 0.02 mm wider than the cylinder between them.
#[test]
fn an_edge_that_misses_both_its_faces_is_computed_again_between_them() {
    let mut file = File::default();
    let mut rims = Vec::new();
    for z in [0., 10.] {
        let v = file.vertex([5.02, 0., z]);
        rims.push(file.circle([v, v], z, 5.02));
    }
    let frame = file.frame([0.; 3], [0., 0., 1.], [1., 0., 0.]);
    let cylinder = file.put(format!("CYLINDRICAL_SURFACE('',#{frame},5.)"));
    let (floor, roof) = (file.plane(0., -1.), file.plane(10., 1.));
    let faces = [
        file.face(cylinder, true, &[&[(rims[0], true)], &[(rims[1], false)]]),
        file.face(floor, true, &[&[(rims[0], false)]]),
        file.face(roof, true, &[&[(rims[1], true)]]),
    ];
    let imported = file.import(&faces, 0.005);
    assert!(repaired(&imported, "refitEdge") && repaired(&imported, "refitVertex"));
    for note in ["geometry.edge_refit", "geometry.tolerance_widened"] {
        assert!(imported.report.metadata_loss.iter().any(|loss| loss == note), "{note}");
    }
    assert!((volume(&imported) - PI * 250.).abs() < 0.5, "{}", volume(&imported));
}

/// The rim of the half ball runs through both poles of its sphere.
#[test]
fn a_ball_cut_through_its_poles_opens() {
    let mut file = File::default();
    let v = file.vertex([5., 0., 0.]);
    let rim = file.circle([v, v], 0., 5.);
    let frame = file.frame([0.; 3], [1., 0., 0.], [0., 0., 1.]);
    let sphere = file.put(format!("SPHERICAL_SURFACE('',#{frame},5.)"));
    let floor = file.plane(0., -1.);
    let faces = [file.face(sphere, true, &[&[(rim, true)]]), file.face(floor, true, &[&[(rim, false)]])];
    let imported = file.import(&faces, 1e-5);
    assert!((volume(&imported) - PI * 250. / 3.).abs() < 1e-2, "{}", volume(&imported));
}

/// A ring around a pole says nothing about the pole itself.
#[test]
fn a_cap_with_a_single_ring_gets_its_pole() {
    for up in [1., -1.] {
        let mut file = File::default();
        let v = file.vertex([4., 0., 3.]);
        let rim = file.circle([v, v], 3., 4.);
        let frame = file.frame([0.; 3], [0., 0., up], [1., 0., 0.]);
        let sphere = file.put(format!("SPHERICAL_SURFACE('',#{frame},5.)"));
        let floor = file.plane(3., -1.);
        let faces = [file.face(sphere, true, &[&[(rim, true)]]), file.face(floor, true, &[&[(rim, false)]])];
        let mark = file.plane(20., 1.);
        let mark = file.face(mark, true, &[&[(rim, true)]]);
        file.put(format!("OPEN_SHELL('tolerance mark',(#{mark}))"));
        let imported = file.import(&faces, 1e-5);
        assert!(imported.report.metadata_loss.iter().any(|loss| loss == "geometry.sheet_faces_left_out:1"));
        assert!(repaired(&imported, "capPole"));
        assert!((volume(&imported) - PI * 4. * 13. / 3.).abs() < 1e-2, "{}", volume(&imported));
    }
}

/// The rim follows the knot line at the middle of the sphere.
#[test]
fn a_half_ball_on_its_equator_opens() {
    for up in [1., -1.] {
        let mut file = File::default();
        let v = file.vertex([5., 0., 0.]);
        let rim = file.circle([v, v], 0., 5.);
        let frame = file.frame([0.; 3], [0., 0., up], [1., 0., 0.]);
        let sphere = file.put(format!("SPHERICAL_SURFACE('',#{frame},5.)"));
        let floor = file.plane(0., -1.);
        let faces = [file.face(sphere, true, &[&[(rim, true)]]), file.face(floor, true, &[&[(rim, false)]])];
        let imported = file.import(&faces, 1e-5);
        assert!((volume(&imported) - PI * 250. / 3.).abs() < 1e-2, "{}", volume(&imported));
    }
}

/// The tip of a drilled hole: the file bounds the cone by its ring alone.
#[test]
fn a_cone_with_a_single_ring_runs_on_to_its_tip() {
    let mut file = File::default();
    let v = file.vertex([5., 0., 0.]);
    let rim = file.circle([v, v], 0., 5.);
    let frame = file.frame([0.; 3], [0., 0., -1.], [1., 0., 0.]);
    let cone = file.put(format!("CONICAL_SURFACE('',#{frame},5.,{:?})", PI / 4.));
    let floor = file.plane(0., -1.);
    let faces = [file.face(cone, true, &[&[(rim, true)]]), file.face(floor, true, &[&[(rim, false)]])];
    let imported = file.import(&faces, 1e-5);
    assert!(repaired(&imported, "capPole"));
    assert!((volume(&imported) - PI * 125. / 3.).abs() < 1e-2, "{}", volume(&imported));
}

/// The rings start on different sides, so one of them is cut where the seam meets it.
#[test]
fn a_band_between_two_rings_is_opened_along_one_seam() {
    let mut file = File::default();
    let mut rims = Vec::new();
    for (z, angle) in [(0., 0.7_f64), (10., 2.9)] {
        let v = file.vertex([5. * angle.cos(), 5. * angle.sin(), z]);
        rims.push(file.circle([v, v], z, 5.));
    }
    let frame = file.frame([0.; 3], [0., 0., 1.], [1., 0., 0.]);
    let cylinder = file.put(format!("CYLINDRICAL_SURFACE('',#{frame},5.)"));
    let (floor, roof) = (file.plane(0., -1.), file.plane(10., 1.));
    let faces = [
        file.face(cylinder, true, &[&[(rims[0], true)], &[(rims[1], false)]]),
        file.face(floor, true, &[&[(rims[0], false)]]),
        file.face(roof, true, &[&[(rims[1], true)]]),
    ];
    let imported = file.import(&faces, 1e-5);
    assert!(repaired(&imported, "bandSeam"));
    assert!(imported.model.faces.iter().all(|face| face.holes.is_empty()));
    assert_eq!((imported.model.vertices.len(), imported.model.edges.len()), (3, 4));
    assert!((volume(&imported) - PI * 250.).abs() < 1e-2, "{}", volume(&imported));
}

/// A reader takes two trims of one edge on one surface for a seam, so two halves of a
/// cylinder are written with a surface each.
#[test]
fn halves_of_one_surface_are_written_apart() {
    let mut file = File::default();
    let corner = |x: f64, z: f64| [x, 0., z];
    let ends = [[corner(5., 0.), corner(-5., 0.)], [corner(5., 10.), corner(-5., 10.)]].map(|row| row.map(|p| file.vertex(p)));
    let sides = [5., -5.].map(|x| {
        let origin = file.triple("CARTESIAN_POINT", [x, 0., 0.]);
        let along = file.triple("DIRECTION", [0., 0., 1.]);
        let vector = file.put(format!("VECTOR('',#{along},1.)"));
        file.put(format!("LINE('',#{origin},#{vector})"))
    });
    let sides = [0, 1].map(|i| file.edge([ends[0][i], ends[1][i]], sides[i]));
    let arcs = [0, 1].map(|i| [file.circle(ends[i], 10. * i as f64, 5.), file.circle([ends[i][1], ends[i][0]], 10. * i as f64, 5.)]);
    let frame = file.frame([0.; 3], [0., 0., 1.], [0., 1., 0.]);
    let cylinder = file.put(format!("CYLINDRICAL_SURFACE('',#{frame},5.)"));
    let (floor, roof) = (file.plane(0., -1.), file.plane(10., 1.));
    let faces = [
        file.face(cylinder, true, &[&[(arcs[0][0], true), (sides[1], true), (arcs[1][0], false), (sides[0], false)]]),
        file.face(cylinder, true, &[&[(arcs[0][1], true), (sides[0], true), (arcs[1][1], false), (sides[1], false)]]),
        file.face(floor, true, &[&[(arcs[0][1], false), (arcs[0][0], false)]]),
        file.face(roof, true, &[&[(arcs[1][0], true), (arcs[1][1], true)]]),
    ];
    let imported = file.import(&faces, 1e-5);
    assert!((volume(&imported) - PI * 250.).abs() < 1e-2, "{}", volume(&imported));
    let (text, ..) = cad_step::export_step_v9(&imported.model).unwrap();
    assert!(!text.contains("=SEAM_CURVE("));
    for curve in text.lines().filter(|line| line.contains("=SURFACE_CURVE(")) {
        let uses = curve.split("(#").nth(1).unwrap().split(')').next().unwrap();
        let carriers = uses.split(',').map(|id| {
            let entity = format!("#{}=PCURVE('',", id.trim_start_matches('#'));
            text.split(&entity).nth(1).unwrap().split(',').next().unwrap()
        });
        let carriers = carriers.collect::<Vec<_>>();
        assert!(carriers.len() == 2 && carriers[0] != carriers[1], "{curve}");
    }
    let again = import_step_geometry(&text).unwrap();
    assert!((volume(&again) - PI * 250.).abs() < 1e-2);
}

/// Two half cones; the point of one of them lies across the seam of the chart.
#[test]
fn a_cone_tip_across_the_seam_opens() {
    let mut file = File::default();
    let at = |angle: f64| [5. * angle.cos(), 5. * angle.sin(), 0.];
    let points = [at(0.5), at(0.5 + PI)];
    let tip = file.vertex([0., 0., 5.]);
    let ends = points.map(|p| file.vertex(p));
    let sides: Vec<usize> = (0..2)
        .map(|i| {
            let origin = file.triple("CARTESIAN_POINT", points[i]);
            let along = file.triple("DIRECTION", [-points[i][0], -points[i][1], 5.]);
            let vector = file.put(format!("VECTOR('',#{along},1.)"));
            let line = file.put(format!("LINE('',#{origin},#{vector})"));
            file.edge([ends[i], tip], line)
        })
        .collect();
    let arcs = [file.circle(ends, 0., 5.), file.circle([ends[1], ends[0]], 0., 5.)];
    let frame = file.frame([0., 0., 5.], [0., 0., -1.], [1., 0., 0.]);
    let cone = file.put(format!("CONICAL_SURFACE('',#{frame},0.,{:?})", PI / 4.));
    let floor = file.plane(0., -1.);
    let faces = [
        file.face(cone, true, &[&[(arcs[0], true), (sides[1], true), (sides[0], false)]]),
        file.face(cone, true, &[&[(arcs[1], true), (sides[0], true), (sides[1], false)]]),
        file.face(floor, true, &[&[(arcs[1], false), (arcs[0], false)]]),
    ];
    let imported = file.import(&faces, 1e-5);
    assert!((volume(&imported) - PI * 125. / 3.).abs() < 1e-2, "{}", volume(&imported));
}

/// A patch with three sides on a four-sided spline: the fourth side is one point.
#[test]
fn a_spline_side_that_is_a_point_closes_the_patch() {
    let mut file = File::default();
    let corners = [[0., 0., 0.], [10., 0., 0.], [0., 10., 0.], [0., 0., 10.]];
    let vertices = corners.map(|p| file.vertex(p));
    let mut edges = std::collections::BTreeMap::new();
    for (i, j) in [(0, 1), (0, 2), (0, 3), (1, 2), (2, 3), (1, 3)] {
        let origin = file.triple("CARTESIAN_POINT", corners[i]);
        let along = file.triple("DIRECTION", std::array::from_fn(|k| corners[j][k] - corners[i][k]));
        let vector = file.put(format!("VECTOR('',#{along},1.)"));
        let line = file.put(format!("LINE('',#{origin},#{vector})"));
        edges.insert((i, j), file.edge([vertices[i], vertices[j]], line));
    }
    let side = |i: usize, j: usize| if i < j { (edges[&(i, j)], true) } else { (edges[&(j, i)], false) };
    let walls = [([0., 0., -1.], [0, 2, 1]), ([0., -1., 0.], [0, 1, 3]), ([-1., 0., 0.], [0, 3, 2])];
    let mut faces = Vec::new();
    for (normal, [a, b, c]) in walls {
        let frame = file.frame([0.; 3], normal, [normal[1].abs(), normal[2].abs(), normal[0].abs()]);
        let plane = file.put(format!("PLANE('',#{frame})"));
        faces.push(file.face(plane, true, &[&[side(a, b), side(b, c), side(c, a)]]));
    }
    // Rows from the edge 1-2 to the vertex 3.
    let poles = [corners[1], corners[2], corners[3], corners[3]].map(|p| file.triple("CARTESIAN_POINT", p));
    let slope = file.put(format!(
        "B_SPLINE_SURFACE_WITH_KNOTS('',1,1,((#{},#{}),(#{},#{})),.UNSPECIFIED.,.F.,.F.,.F.,(2,2),(2,2),(0.,1.),(0.,1.),.UNSPECIFIED.)",
        poles[0], poles[2], poles[1], poles[3]
    ));
    faces.push(file.face(slope, true, &[&[side(1, 2), side(2, 3), side(3, 1)]]));
    let imported = file.import(&faces, 1e-5);
    assert!(repaired(&imported, "splinePole"));
    assert!((volume(&imported) - 1000. / 6.).abs() < 1e-2, "{}", volume(&imported));
}
