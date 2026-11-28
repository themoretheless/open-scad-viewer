use rush_runtime::nurbs::compile;
use std::hint::black_box;
use std::time::Instant;
use value_codec::{Value as J, json};

fn document() -> J {
    let mut nodes = vec![json!({"id":"Shape","op":"sdf_sphere","center":[0,0,0],"radius":1})];
    for index in 0..31 {
        let input = if index == 0 {
            "Shape".to_owned()
        } else {
            format!("N{}", index - 1)
        };
        nodes.push(json!({"id":format!("N{index}"),"op":"sdf_offset","input":input,"distance":1}));
    }
    json!({"language":"rush/nurbs-1","units":"mm","parameters":[],"nodes":nodes,"root":"N30"})
}

fn main() {
    let iterations: usize = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "200".into())
        .parse()
        .unwrap();
    let document = document();
    for _ in 0..20 {
        black_box(compile(document.clone()).unwrap());
    }
    let started = Instant::now();
    for _ in 0..iterations {
        black_box(compile(document.clone()).unwrap());
    }
    let elapsed = started.elapsed();
    println!(
        "{{\"iterations\":{iterations},\"nodesPerIteration\":32,\"totalMs\":{:.3},\"microsecondsPerCompile\":{:.3}}}",
        elapsed.as_secs_f64() * 1000.0,
        elapsed.as_secs_f64() * 1_000_000.0 / iterations as f64
    );
}
