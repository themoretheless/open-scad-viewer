//! Public dispatch smoke tests. Native and WASM share the same STEP payload.
#[cfg(test)]
use bridge_cad::step_lod0::SOURCE;
pub(crate) use bridge_cad::step_lod0::{hausdorff_estimate, import};

#[cfg(test)]
mod tests {
    use super::SOURCE;
    use value_codec::json;

    const HEADER: &str = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('x'),'2;1');\nFILE_NAME('x','1970-01-01T00:00:00',(''),(''),'','','');\nFILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));\nENDSEC;\nDATA;\n";
    const FOOTER: &str = "ENDSEC;\nEND-ISO-10303-21;\n";

    fn document(extra: &str) -> String {
        format!(
            "{HEADER}#1=COORDINATES_LIST('',((0.,0.,0.),(2.,0.,0.),(0.,3.,0.)));\n#2=TRIANGULATED_FACE('lod',#1,((1,2,3)));\n#3=TESSELLATED_SHELL('shell',(#2));\n{extra}{FOOTER}"
        )
    }

    #[test]
    fn public_dispatch_reaches_lod0_import() {
        let output = crate::dispatch(json!({
            "op":"brep_nurbs_import_step_lod0",
            "text":document("")
        }))
        .unwrap();
        assert_eq!(output["source"], json!(SOURCE));
        assert_eq!(output["requiresRetessellation"], json!(false));
    }

    #[test]
    fn sampled_hausdorff_is_two_sided_bvh_and_explicitly_uncertified() {
        let output = crate::dispatch(json!({
            "op":"brep_nurbs_step_lod0_hausdorff_estimate",
            "exactMesh":{"positions":[0.,0.,0.,1.,0.,0.,0.,1.,0.],"indices":[0,1,2]},
            "lod0Mesh":{"positions":[0.,0.,0.25,1.,0.,0.25,0.,1.,0.25],"indices":[0,1,2]}
        }))
        .unwrap();
        assert_eq!(
            output["method"],
            json!("two-sided-bvh-sampled-hausdorff-estimate")
        );
        assert_eq!(output["sampleCount"], json!(14));
        assert_eq!(output["certified"], json!(false));
        assert!((output["max"].as_f64().unwrap() - 0.25).abs() < 1e-12);
        assert!(
            crate::dispatch(json!({
                "op":"brep_nurbs_step_lod0_hausdorff_estimate",
                "exactMesh":{"positions":[0.,0.,0.,1.,0.,0.,0.,1.,0.],"indices":[0,1,2]},
                "lod0Mesh":{"positions":[0.,0.,0.,1.,0.,0.,0.,1.,0.],"indices":[0,1,2]},
                "extra":true
            }))
            .is_err()
        );
    }
}
