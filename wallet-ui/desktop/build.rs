use std::{env, path::PathBuf, process::Command};

fn main() {
    let resource = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest directory"))
        .join("assets/cairn-app.res");
    println!("cargo:rerun-if-changed={}", resource.display());
    println!("cargo:rerun-if-env-changed=WINDRES");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let object = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        let object =
            PathBuf::from(env::var_os("OUT_DIR").expect("output directory")).join("cairn-app.o");
        let tool = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
        let result = Command::new(tool)
            .args(["-J", "res", "-O", "coff", "-i"])
            .arg(&resource)
            .arg("-o")
            .arg(&object)
            .status()
            .expect("Run GNU windres to embed the Cairn app icon");
        assert!(result.success(), "Unable to embed the Cairn app icon");
        object
    } else {
        resource
    };
    for bin in [
        "cairn-wallet-desktop",
        "cairn-node-desktop",
        "cairn-miner-desktop",
    ] {
        println!("cargo:rustc-link-arg-bin={bin}={}", object.display());
    }
}
