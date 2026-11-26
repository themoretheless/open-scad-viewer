use crate::{Result, Value, field, input, require_exact_fields};
use nurbs_core::{ss_intersection as ss, surface::Surface};
use value_codec::json;

pub(super) fn run(v: Value) -> Result<Value> {
    let mut keys = vec!["op", "first", "second", "representation", "stations"];
    let ordered = if v.get("orderedContours").is_some() {
        keys.push("orderedContours");
        field::<bool>(&v, "orderedContours")?
    } else {
        false
    };
    require_exact_fields(&v, &keys, "mixed surface branch census")?;
    let stations: Vec<f64> = field(&v, "stations")?;
    if stations.len() > 64 || stations.iter().any(|t| !(0. ..=1.).contains(t)) {
        return Err(input("Expected at most 64 stations in the unit interval"));
    }
    let first: Surface = field(&v, "first")?;
    let second: Surface = field(&v, "second")?;
    let source = ss::FiberSources::new(&first, &second)?;
    let result = ss::construct_qualified_ss_branches(&source, Default::default())?;
    let ss::QualifiedSurfaceIntersection::SeparatedOpenAndClosed(owner) = result else {
        return Err(input(
            "Surface pair has no qualified separated open and closed branch census",
        ));
    };
    owner.reverify()?;
    let station = |fraction| -> Result<Value> {
        let (uv, world) = owner.open_station(fraction, 48)?;
        let uv = uv.map(|range| range.map(|q| q.to_string()));
        Ok(
            json!({"fraction":fraction,"firstUv":[uv[0],uv[1]],"secondUv":[uv[2],uv[3]],"worldBounds":world}),
        )
    };
    let endpoints = [station(0.)?, station(1.)?];
    let samples = stations
        .into_iter()
        .map(|f| match f {
            0. => Ok(endpoints[0].clone()),
            1. => Ok(endpoints[1].clone()),
            _ => station(f),
        })
        .collect::<Result<Vec<_>>>()?;
    let loops = owner.closed_branches();
    let mut closed = Vec::new();
    for branch in loops.branches() {
        let mut charts = Vec::new();
        for &id in &branch.charts {
            let bounds = loops.root_enclosures()[id];
            let world = owner.root_world_bounds(bounds)?;
            charts.push(json!({"chart":id,"firstUv":[bounds[0],bounds[1]],"secondUv":[bounds[2],bounds[3]],"worldBounds":world}));
        }
        let mut component = json!({"component":branch.component,"charts":charts});
        if ordered {
            let cycle = ss::order_closed_fiber_cycle(loops, branch.component, Default::default())?;
            let wire = cycle.to_root_wire(Default::default())?;
            wire.reverify()?;
            let mut ports = Vec::new();
            for port in cycle.ports() {
                let p = port.parameter_bounds();
                let world = owner.root_world_bounds(p)?;
                ports.push(
                    json!({"firstUv":[p[0],p[1]],"secondUv":[p[2],p[3]],"worldBounds":world}),
                );
            }
            let edges: Vec<_> = cycle
                .arcs()
                .iter()
                .enumerate()
                .map(|(i, arc)| {
                    let fiber = arc.fiber();
                    json!({"start":i,"end":(i+1)%ports.len(),"clock":fiber.free_axis().index(),
                    "forward":arc.forward(),"nativeDomain":fiber.domain()})
                })
                .collect();
            component["contour"] = json!({"ports":ports,"edges":edges});
        }
        closed.push(component);
    }
    Ok(
        json!({"representation":"mixedBranchCensus","coversEntireSurfaces":true,
        "open":[{"endpoints":endpoints,"stations":samples}],"closed":closed}),
    )
}
