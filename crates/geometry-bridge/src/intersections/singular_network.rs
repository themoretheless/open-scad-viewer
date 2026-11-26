//! Expose original-span rational arcs shared by a singular pair of carriers.
use crate::{Result, Value, field, input, require_exact_fields};
use nurbs_core::{ss_intersection as ss, surface::Surface};
use std::collections::BTreeSet;
use value_codec::{Serialize,json};

pub(super) fn run(v: Value) -> Result<Value> {
    require_exact_fields(&v,&["op","first","second","representation"],"singular arc network")?;
    let surfaces: [Surface;2] = [field(&v,"first")?,field(&v,"second")?];
    let source=ss::FiberSources::new(&surfaces[0],&surfaces[1])?;
    let coverage=ss::discover_stratified_ss_coverage(&source,Default::default(),64)?;
    let mut visited=BTreeSet::new();
    let mut networks=Vec::new();
    for part in &coverage {
        let (ideal,graph,factored)=match part {
            ss::SsCoveragePart::CurvedDiameterSection{ideal,graph,..}=>{
                if !visited.insert(ideal.spans()){continue;}
                (ideal.as_ref(),graph.clone(),true)
            }
            ss::SsCoveragePart::Node{neighborhood,..}=>{
                let system=neighborhood.node().source();
                let ideal=system.original().original();
                if !visited.insert(ideal.spans()){continue;}
                let strata=ss::qualify_ss_rank_strata(system,Default::default())?;
                let graph=strata.rational_arc_graph(Default::default())?
                    .ok_or_else(||input("Singular span has no verified rational arc graph"))?;
                (ideal,graph,false)
            }
            _=>continue,
        };
        let spans=ideal.spans();
        let mut edges=Vec::with_capacity(graph.edges.len());
        for (ends,poles) in &graph.edges {
            if !ideal.contains_rational_bezier(poles,Default::default())? {
                return Err(input("Arc fails the joint original surface identity"));
            }
            let controls:Vec<_>=poles.iter().map(|p|p.each_ref().map(ToString::to_string)).collect();
            edges.push(json!({"vertices":ends,"homogeneousParameters":controls}));
        }
        let vertices:Vec<_>=graph.vertices.iter().map(|p|p.each_ref().map(ToString::to_string)).collect();
        let intervals=std::array::from_fn::<_,4,_>(|k|{
            let s=&surfaces[k/2];
            let knots=if k%2==0 {&s.knots_u} else {&s.knots_v};
            [knots[spans[k]], knots[spans[k]+1]]
        });
        networks.push(json!({"spans":spans,"nativeIntervals":intervals,"vertices":vertices,"edges":edges,"heightGapIsDiameterLineTimesCircle":factored}));
    }
    if networks.is_empty(){return Err(input("No singular rational span was discovered"));}
    Ok(json!({"networks":networks,"surfaces":surfaces.to_value(),"representation":"singularArcNetwork","permitsTopologyChange":false}))
}
