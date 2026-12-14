//! Single bounded stdin request, one JSON envelope on stdout, then exit.
use bridge_codec::{Result, Value, input, response};
use std::io::{self, Read};

const MAX_INPUT: u64 = 4 * 1024 * 1024;
const MAX_OUTPUT: usize = 16 * 1024 * 1024;

fn run() -> Result<Value> {
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| input("Cannot read CAD request"))?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err(input("CAD request exceeds 4 MiB"));
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| input("CAD request must be UTF-8"))?;
    let value =
        value_codec::from_str_strict(text).map_err(|_| input("Invalid CAD request JSON"))?;
    bridge_cad::request(value)
}

fn main() {
    let output = response(run());
    if output.len() >= MAX_OUTPUT {
        println!("{}", response(Err(input("CAD response exceeds 16 MiB"))));
    } else {
        println!("{output}");
    }
}
