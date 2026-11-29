//! Produce the two-solid crossing regression as a replayable geometry request.
#[path = "../tests/support/nested_graph_body.rs"]
mod graph;
#[path = "../tests/common/full_periodic_cylinder.rs"]
mod cylinders;
#[path = "../tests/support/ruled_roof.rs"]
mod ruled_roof;
#[path = "../tests/support/two_hole_prism.rs"]
mod two_hole_prism;
#[path = "../tests/support/open_patch.rs"]
mod patch_fixture;
#[path = "../../nurbs-core/tests/support/mixed_open_closed.rs"]
mod mixed_fixture;
#[path = "support/fiber_cut_fixture.rs"]
mod sheets;
#[path = "../tests/support/mixed_graph_solid.rs"]
mod mixed_graph_solid;
fn main() {
    let fixture = std::env::args().nth(1);
    if matches!(fixture.as_deref(), Some("cap-contact-order" | "end-cut-pockets" |
        "two-wall-box" | "two-wall-edges" | "two-wall-clear-cap" | "two-wall-crossing-cap" | "two-wall-face-uv" | "two-wall-nested" | "two-wall-overrun" | "two-wall-containing-box" | "two-wall-middle-cut" | "two-wall-middle-replay" | "two-wall-component" | "two-wall-partial-xor")) {
        let requests=[-29.75,-29.625,-29.5].map(|z|{
            let [a,b]=cylinders::tangent_cap_pair(z);
            value_codec::json!({"op":"brep_nurbs_profile_cap_contacts","a":a,"b":b})
        });
        let [a,b]=cylinders::tangent_cap_pair_with_depth(-29.625,59.375);
        let flipped=brep_core::transform::affine(&b,[
            [-1.,0.,0.,0.],[0.,1.,0.,0.],[0.,0.,-1.,0.],[0.,0.,0.,1.]
        ]).unwrap();
        let reversed=value_codec::json!({"op":"brep_nurbs_profile_cap_contacts","a":a,"b":flipped});
        let mixed=value_codec::json!({"op":"brep_nurbs_profile_cap_contacts","a":a,"b":b});
        let cutters=[[-3.,4.],[0.,60.]].map(|[lo,hi]|brep_core::cuboid([-50.,-50.,lo],[50.,50.,hi]).unwrap());
        println!("{}",value_codec::to_string(&value_codec::json!({"requests":requests,"mixed":mixed,"reversed":reversed,"slabs":cutters,"roundSlab":cylinders::round_slab(80.,-3.,4.)})).unwrap());
        return;
    }
    if fixture.as_deref()==Some("exact-pocket-level") {
        let [a,b]=cylinders::exact_pocket_pair();
        let cutters=[(2.2265625,2.5),(2.,2.2265625)].map(|(lo,hi)|brep_core::cuboid([4.921875,-7.,lo],[7.,7.,hi]).unwrap());
        let request=value_codec::json!({"op":"brep_nurbs_boolean","a":a,"b":b,"operation":"intersection","representation":"algebraicTrim","volumeErrorMm3":0.75});
        println!("{}",value_codec::to_string(&value_codec::json!({"request":request,"cutters":cutters})).unwrap());
        return;
    }
    let axial=fixture.as_deref()==Some("steinmetz-independent-axial");
    let fixture=if axial {Some("steinmetz-independent".to_string())}else{fixture};
    if fixture.as_deref()==Some("mixed-annular-component") {
        let (a,_)=mixed_fixture::curved_arc_and_oval();
        let target=brep_core::cuboid([0.,0.,-1.],[3.,3.,0.]).unwrap();
        let request=value_codec::json!({"op":"brep_mixed_annular_component","source":sheets::sheet(a),"target":target,
            "sourceFace":0,"primaryFace":1,"axis":0,"stations":[0.125,0.5,0.875]});
        println!("{}",value_codec::to_string(&request).unwrap());
        return;
    }
    if fixture.as_deref()==Some("mixed-face-contours") {
        let (a,mut b)=mixed_fixture::rational_arc_and_oval();
        b.control_points.reverse();
        b.weights.reverse();
        let request=value_codec::json!({"op":"brep_intersect_surface_surface","representation":"mixedFaceContours","faces":[0,0],"first":sheets::sheet(a),"second":sheets::sheet(b)});
        println!("{}",value_codec::to_string(&request).unwrap());
        return;
    }
    if matches!(fixture.as_deref(), Some("mixed-open-closed" | "mixed-open-closed-rational")) {
        let (first, second) = if fixture.as_deref() == Some("mixed-open-closed-rational") {
            mixed_fixture::rational_arc_and_oval()
        } else {
            mixed_fixture::curved_arc_and_oval()
        };
        let request = value_codec::json!({"op":"brep_intersect_surface_surface",
            "representation":"mixedBranchCensus","first":first,"second":second,"orderedContours":true,
            "stations":[0.,0.25,0.5,0.75,1.]});
        println!("{}", value_codec::to_string(&request).unwrap());
        return;
    }
    if matches!(fixture.as_deref(), Some("half-cylinder" | "half-cylinder-shifted" | "capped-half-cylinder" | "capped-half-cylinder-shifted")) {
        let mut cylinder = cylinders::source();
        if matches!(fixture.as_deref(), Some("half-cylinder-shifted" | "capped-half-cylinder-shifted")) {
            cylinder = brep_core::transform::affine(&cylinder, [
                [-1.,0.,0.,0.], [0.,-1.,0.,0.], [0.,0.,1.,0.], [0.,0.,0.,1.],
            ]).unwrap();
        }
        let top = if fixture.as_deref().unwrap().starts_with("capped-") { 1. } else { 3. };
        let cutter = brep_core::cuboid([0.,-2.,-1.], [2.,2.,top]).unwrap();
        let operation = std::env::args().nth(2).unwrap_or_else(|| "intersection".into());
        let request = value_codec::json!({"op":"brep_nurbs_boolean","operation":operation,"a":cylinder,"b":cutter});
        println!("{}", value_codec::to_string(&request).unwrap());
        return;
    }
    if fixture.as_deref() == Some("sew-cylinder") {
        let cylinder = cylinders::source();
        let patches = [0, 1, 2].map(|face| patch_fixture::open_patch(&cylinder, &[face]));
        let request = value_codec::json!({"op":"brep_sew_exact_patches",
            "patches":patches,"maxPairs":64,"toleranceUv":1e-8});
        println!("{}", value_codec::to_string(&request).unwrap());
        return;
    }
    if matches!(fixture.as_deref(),Some("ruled-roof" | "two-hole-prism" | "legacy-two-hole-prism")) {
        let (source, height) = match fixture.as_deref() {
            Some("legacy-two-hole-prism") => (two_hole_prism::legacy_source(), 0.25),
            Some("two-hole-prism") => (two_hole_prism::source(5., 3., 4.), 0.25),
            _ => (ruled_roof::source(), 2.25),
        };
        let plane = brep_core::cuboid([-3.; 3], [6., 6., height]).unwrap();
        let request = value_codec::json!({"op":"brep_ruled_plane_regions","source":source,
            "plane":plane.faces[1].surface,"above":true});
        println!("{}", value_codec::to_string(&request).unwrap());
        return;
    }
    if fixture.as_deref()==Some("steinmetz-exact-wall") {
        let [a,b]=cylinders::exact_ridge_pair();
        let stock=brep_core::cuboid([-3.,0.,-3.],[3.,3.,3.]).unwrap();
        let cutter=brep_core::cuboid([-3.,9./64.,-3.],[3.,3.,3.]).unwrap();
        let tilted=[-0.125,0.125].map(|k|brep_core::transform::affine(&stock,
            [[1.,0.,0.,0.],[k,1.,0.,0.],[0.,0.,1.,0.],[0.,0.,0.,1.]]).unwrap());
        let union=value_codec::json!({"op":"brep_nurbs_boolean","operation":"union","a":a,"b":b,
            "representation":"algebraicTrim","volumeErrorMm3":0.005});
        println!("{}",value_codec::to_string(&value_codec::json!({"union":union,"cutter":cutter,"tilted":tilted})).unwrap());
        return;
    }
    let cylinders = matches!(fixture.as_deref(), Some("steinmetz" | "steinmetz-half" | "steinmetz-offset-cap" | "steinmetz-unequal-cap" | "steinmetz-independent" | "steinmetz-skew" | "steinmetz-oblique" | "steinmetz-placed" | "steinmetz-third-cutter"));
    let (a, b, operation) = if cylinders {
        let [a,b] = cylinders::orthogonal_cylinders();
        let a = if fixture.as_deref() != Some("steinmetz") {
            // A cap at zero bisects the volume. Raising it cuts the cap profile as well.
            let shift = if fixture.as_deref() == Some("steinmetz-half") { 1. } else { 1.25 };
            brep_core::transform::affine(&a, [
                [1.,0.,0.,0.], [0.,1.,0.,0.], [0.,0.,0.5,shift], [0.,0.,0.,1.],
            ]).unwrap()
        } else { a };
        let b = if matches!(fixture.as_deref(), Some("steinmetz-unequal-cap" | "steinmetz-independent" | "steinmetz-skew" | "steinmetz-oblique" | "steinmetz-placed" | "steinmetz-third-cutter")) {
            brep_core::transform::affine(&b, [
                [1.,0.,0.,0.], [0.,0.75,0.,0.], [0.,0.,0.75,0.], [0.,0.,0.,1.],
            ]).unwrap()
        } else { b };
        if fixture.as_deref()==Some("steinmetz-independent") {
            // Equal uniform scales preserve both circular profiles; rotate only B.
            let scale=[[5.,0.,0.,0.],[0.,5.,0.,0.],[0.,0.,5.,0.],[0.,0.,0.,1.]];
            let rotated=[[4.,0.,-3.,0.],[0.,5.,0.,0.],[3.,0.,4.,0.],[0.,0.,0.,1.]];
            (brep_core::transform::affine(&a,scale).unwrap(),brep_core::transform::affine(&b,rotated).unwrap(),"intersection")
        } else if matches!(fixture.as_deref(),Some("steinmetz-skew"|"steinmetz-oblique"|"steinmetz-placed")) {
            let frame=if fixture.as_deref()==Some("steinmetz-skew") {
                [[1.,0.,1.,8.],[0.,1.,0.,-4.],[0.,0.,2.,2.],[0.,0.,0.,1.]]
            } else if fixture.as_deref()==Some("steinmetz-oblique") {
                [[3.,0.,4.,8.],[0.,5.,0.,-4.],[-4.,0.,3.,2.],[0.,0.,0.,1.]]
            } else {[[0.,0.,1.,8.],[-1.,0.,0.,-4.],[0.,-1.,0.,2.],[0.,0.,0.,1.]]};
            (brep_core::transform::affine(&a,frame).unwrap(),brep_core::transform::affine(&b,frame).unwrap(),"intersection")
        } else { (a,b,"intersection") }
    } else if matches!(fixture.as_deref(), Some("mixed-closed-operands" | "mixed-trim-intersection" | "mixed-wall-partition" | "mixed-opposite-cap")) {
        let (roof, _) = mixed_fixture::curved_arc_and_oval();
        (mixed_graph_solid::below(&roof), brep_core::cuboid([0.,0.,-1.],[3.,3.,0.]).unwrap(), "intersection")
    } else if fixture.as_deref() == Some("shell-forest") {
        let cube = |lo,hi| brep_core::cuboid([lo; 3], [hi; 3]).unwrap();
        let boolean = brep_core::operations::boolean;
        (boolean(&cube(0.,5.), &cube(1.,4.), "difference").unwrap(),
            boolean(&cube(2.,3.), &cube(5.,6.), "union").unwrap(), "union")
    } else if fixture.as_deref() == Some("shared-stock") {
        let first = graph::above_graph(true);
        let second = brep_core::transform::affine(&first, [
            [1., 0., 0., 1.5], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
        ]).unwrap();
        (brep_core::operations::boolean(&first, &second, "union").unwrap(),
            brep_core::cuboid([-1., -1., -10.], [3., 2., 0.]).unwrap(), "intersection")
    } else {
        (brep_core::cuboid([-1., -1., -10.], [2., 2., 0.]).unwrap(), graph::above_graph(true), "intersection")
    };
    let error = if fixture.as_deref() == Some("shared-stock") { 0.03 } else { 0.01 };
    let operation = std::env::args().nth(2).unwrap_or_else(|| operation.into());
    let (a,b) = match std::env::args().nth(3).as_deref() {
        None => (a,b),
        Some("--swap") => (b,a),
        Some(flag) => panic!("Unknown operand-order flag {flag}"),
    };
    if matches!(fixture.as_deref(),Some("mixed-wall-partition" | "mixed-opposite-cap")) {
        let mut request = value_codec::json!({"op":"brep_mixed_wall_partition",
            "source":a,"target":b,"toleranceMm":1e-7});
        if fixture.as_deref()==Some("mixed-opposite-cap") {request["oppositeCap"]=value_codec::json!(true);}
        println!("{}",value_codec::to_string(&request).unwrap());
        return;
    }
    if matches!(fixture.as_deref(), Some("steinmetz-offset-cap" | "steinmetz-unequal-cap" | "steinmetz-independent" | "steinmetz-skew" | "steinmetz-oblique" | "steinmetz-placed" | "steinmetz-third-cutter")) {
        if fixture.as_deref() == Some("steinmetz-third-cutter") {
            let cutter = brep_core::cuboid([-3., 0., -3.], [3., 3., 3.]).unwrap();
            let union = value_codec::json!({"op":"brep_nurbs_boolean","operation":"union",
                "a":a,"b":b,"representation":"algebraicTrim","volumeErrorMm3":0.005});
            let offsets=[-0.25,0.25].map(|y| brep_core::cuboid([-3.,y,-3.],[3.,3.,3.]).unwrap());
            let moved=[-0.0625,0.0625,-0.1875,0.1875].map(|y|brep_core::cuboid([-3.,y,-3.],[3.,3.,3.]).unwrap());
            let inclined=|k| brep_core::transform::affine(&cutter,
                [[1.,0.,0.,0.],[k,1.,0.,0.],[0.,0.,1.,0.],[0.,0.,0.,1.]]).unwrap();
            let tilted=[-0.125,0.125].map(inclined);
            let shallow=[-0.0625,0.0625].map(inclined);
            println!("{}", value_codec::to_string(&value_codec::json!({"union":union,"cutter":cutter,"offsets":offsets,"tilted":tilted,"moved":moved,"shallow":shallow})).unwrap());
            return;
        }
        let request=value_codec::json!({"op":"brep_nurbs_boolean","operation":operation,"a":a,"b":b,
            "representation":"algebraicTrim","volumeErrorMm3":0.06});
        if axial {
            let below=brep_core::cuboid([-6.,-6.,-12.],[6.,6.,1.5]).unwrap();
            let above=brep_core::cuboid([-6.,-6.,1.5],[6.,6.,12.]).unwrap();
            println!("{}",value_codec::to_string(&value_codec::json!({"request":request,"below":below,"above":above,"leftOverlap":brep_core::cuboid([-6.,-6.,1.375],[6.,6.,1.75]).unwrap(),"rightOverlap":brep_core::cuboid([-7.,-7.,1.875],[7.,7.,2.125]).unwrap(),"crossingSide":brep_core::cuboid([3.375,-6.,1.5],[6.,6.,2.]).unwrap(),"deepSide":brep_core::cuboid([3.,-6.,1.5],[6.,6.,2.]).unwrap(),"expandedSide":brep_core::cuboid([4.,-6.,1.375],[6.,6.,2.125]).unwrap(),"side":brep_core::cuboid([4.,-6.,1.5],[6.,6.,2.]).unwrap(),"upperSlot":brep_core::cuboid([-6.,-6.,2.125],[6.,6.,2.25]).unwrap(),"wider":brep_core::cuboid([-7.,-8.,1.375],[8.,7.,2.125]).unwrap(),"middle":brep_core::cuboid([-6.,-6.,1.5],[6.,6.,2.]).unwrap()})).unwrap());
            return;
        }
        println!("{}",value_codec::to_string(&request).unwrap());
        return;
    }
    if cylinders {
        let request = value_codec::json!({"op":"brep_nurbs_boolean","operation":operation,"a":a,"b":b});
        println!("{}", value_codec::to_string(&request).unwrap());
        return;
    }
    let mut request = value_codec::json!({
        "op": "brep_boolean_from_models", "operation": operation,
        "a": a, "b": b, "toleranceMm": 1e-9,
        "toleranceUv": 1e-8, "volumeErrorMm3": error
    });
    if fixture.as_deref() == Some("mixed-trim-intersection") {
        request["representation"] = value_codec::json!("mixedTrim");
    }
    println!("{}", value_codec::to_string(&request).unwrap());
}
