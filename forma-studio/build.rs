use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rustc-check-cfg=cfg(solid_palette_kernel)");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=project");
    for entry in fs::read_dir("project").unwrap() {
        let file = entry.unwrap().path();
        if file.extension().and_then(|s| s.to_str()) == Some("ui") {
            let source = fs::read_to_string(&file).unwrap();
            themoretheless_tokenizer_forma::parse(&source)
                .unwrap_or_else(|err| panic!("{}: {err:?}", file.display()));
        }
    }
    println!("cargo:rerun-if-changed=src/actions.json");
    let actions: serde_json::Value =
        serde_json::from_str(include_str!("src/actions.json")).unwrap();
    let names = actions.as_object().unwrap().keys().collect::<Vec<_>>();
    fs::write(out.join("actions.rs"), format!("&{names:?}")).unwrap();
}
