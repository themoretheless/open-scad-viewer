use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rustc-check-cfg=cfg(solid_palette_kernel)");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=project");
    validate_ui(std::path::Path::new("project"));
    println!("cargo:rerun-if-changed=project/commands/actions.json");
    let actions: serde_json::Value =
        serde_json::from_str(include_str!("project/commands/actions.json")).unwrap();
    let names = actions.as_object().unwrap().keys().collect::<Vec<_>>();
    fs::write(out.join("actions.rs"), format!("&{names:?}")).unwrap();
}

fn validate_ui(dir: &std::path::Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let file = entry.path();
        if entry.file_type().unwrap().is_dir() {
            validate_ui(&file);
            continue;
        }
        if file.extension().and_then(|s| s.to_str()) == Some("ui") {
            let source = fs::read_to_string(&file).unwrap();
            themoretheless_tokenizer_forma::parse(&source)
                .unwrap_or_else(|err| panic!("{}: {err:?}", file.display()));
        }
    }
}
