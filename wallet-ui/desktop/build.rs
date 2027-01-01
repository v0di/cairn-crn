use std::{env, fs, path::PathBuf, process::Command};

fn resource_compiler() -> PathBuf {
    if let Some(path) = env::var_os("RC") {
        return path.into();
    }
    // MSVC builds outside a Developer Prompt need the installed SDK's rc.exe.
    if let Some(programs) = env::var_os("ProgramFiles(x86)") {
        let sdk = PathBuf::from(programs).join("Windows Kits/10/bin");
        if let Ok(entries) = fs::read_dir(sdk) {
            if let Some(compiler) = entries
                .flatten()
                .map(|entry| entry.path().join("x64/rc.exe"))
                .filter(|path| path.is_file())
                .max()
            {
                return compiler;
            }
        }
    }
    PathBuf::from("rc.exe")
}

fn main() {
    println!("cargo:rerun-if-env-changed=WINDRES");
    println!("cargo:rerun-if-env-changed=RC");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let assets = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("manifest directory"))
        .join("assets");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("output directory"));
    let gnu = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    let version = env!("CARGO_PKG_VERSION");
    let numbers = version.replace('.', ",");
    for (app, name) in [("wallet", "Wallet"), ("node", "Node"), ("miner", "Miner")] {
        println!("cargo:rerun-if-changed=assets/cairn-{app}.ico");
        let script = out.join(format!("cairn-{app}.rc"));
        fs::write(
            &script,
            format!(
                r#"1 ICON "cairn-{app}.ico"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Cairn {name}"
      VALUE "ProductName", "Cairn {name}"
      VALUE "OriginalFilename", "cairn-{app}-desktop.exe"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
            ),
        )
        .expect("Write Windows application resources");
        let object = if gnu {
            let object = out.join(format!("cairn-{app}.o"));
            let tool = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
            let result = Command::new(tool)
                .current_dir(&assets)
                .args(["-J", "rc", "-O", "coff", "-i"])
                .arg(&script)
                .arg("-o")
                .arg(&object)
                .status()
                .expect("Run GNU windres to embed Cairn resources");
            assert!(
                result.success(),
                "Unable to embed the Cairn {app} resources"
            );
            object
        } else {
            let resource = out.join(format!("cairn-{app}.res"));
            let result = Command::new(resource_compiler())
                .current_dir(&assets)
                .args(["/nologo", "/fo"])
                .arg(&resource)
                .arg(&script)
                .status()
                .expect("Run Windows SDK rc.exe to embed Cairn resources");
            assert!(
                result.success(),
                "Unable to embed the Cairn {app} resources"
            );
            resource
        };
        println!(
            "cargo:rustc-link-arg-bin=cairn-{app}-desktop={}",
            object.display()
        );
    }
}
