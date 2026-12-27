use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};
fn main() {
    println!("cargo:rerun-if-env-changed=SISR_BUILD_INPUT_SHA256");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=resources.rc");
    if !env::var("TARGET").unwrap().ends_with("windows-gnu") {
        return;
    }
    let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join(".build/tools/w64devkit/lib");
    if tools.is_dir() {
        let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        for n in ["libhid.a", "libcfgmgr32.a", "libwinhttp.a"] {
            std::fs::copy(tools.join(n), dir.join(n)).unwrap();
        }
        println!("cargo:rustc-link-search=native={}", dir.display());
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("app.o");
    let status = Command::new("windres")
        .args(["-i", "resources.rc", "-O", "coff", "-o"])
        .arg(&out)
        .status();
    if status.is_ok_and(|s| s.success()) {
        println!("cargo:rustc-link-arg={}", out.display());
    } else {
        println!("cargo:warning=windres unavailable, building without executable icon");
    }
}
