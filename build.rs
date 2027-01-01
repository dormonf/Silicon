use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=Silicon.rc");
    println!("cargo:rerun-if-changed=assets/Silicon.ico");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("silicon.res");
    let kits = PathBuf::from(env::var_os("ProgramFiles(x86)").unwrap()).join("Windows Kits/10/bin");
    let rc = kits
        .read_dir()
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path().join("x64/rc.exe"))
        .filter(|p| p.is_file())
        .max()
        .unwrap_or_else(|| "rc.exe".into());
    if !std::path::Path::new("assets/Silicon.ico").exists() {
        panic!("Missing assets/Silicon.ico - run Icon.ps1 first");
    }
    let version = format!("{}.0", env!("CARGO_PKG_VERSION"));
    let include = output.parent().unwrap();
    std::fs::write(
        include.join("silicon_version.h"),
        format!(
            "#define SILICON_VERSION {}\n#define SILICON_VERSION_STRING \"{version}\"\n",
            version.replace('.', ",")
        ),
    )
    .expect("Write version header");
    let status = Command::new(rc)
        .arg("/nologo")
        .arg("/i")
        .arg(include)
        .arg("/fo")
        .arg(&output)
        .arg("Silicon.rc")
        .status()
        .expect("Windows SDK resource compiler");
    assert!(
        status.success(),
        "Failed to embed Silicon's icon and DPI manifest"
    );
    println!("cargo:rustc-link-arg-bin=Silicon={}", output.display());
    println!("cargo:rustc-link-arg-bin=Silicon=/MANIFEST:NO");
    println!(
        "cargo:rustc-link-arg-bin=SiliconStudio={}",
        output.display()
    );
    println!("cargo:rustc-link-arg-bin=SiliconStudio=/MANIFEST:NO");
}
