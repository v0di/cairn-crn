use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-env-changed=WINDRES");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let assets = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest directory"))
        .join("assets");
    let gnu = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    for app in ["wallet", "node", "miner"] {
        let resource = assets.join(format!("cairn-{app}.res"));
        println!("cargo:rerun-if-changed={}", resource.display());
        let object = if gnu {
            let object = PathBuf::from(env::var_os("OUT_DIR").expect("output directory"))
                .join(format!("cairn-{app}.o"));
            let tool = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
            let result = Command::new(tool)
                .args(["-J", "res", "-O", "coff", "-i"])
                .arg(&resource)
                .arg("-o")
                .arg(&object)
                .status()
                .expect("Run GNU windres to embed the Cairn icon");
            assert!(result.success(), "Unable to embed the Cairn {app} icon");
            object
        } else {
            resource
        };
        println!(
            "cargo:rustc-link-arg-bin=cairn-{app}-desktop={}",
            object.display()
        );
    }
}
