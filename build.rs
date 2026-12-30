use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};
#[path = "installer/version.rs"]
mod version;

fn main() {
    let package = env::var("CARGO_PKG_VERSION").unwrap();
    let display = version::display(&package);
    println!("cargo:rustc-env=SISR_DISPLAY_VERSION={display}");
    println!("cargo:rerun-if-changed=installer/version.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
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
    let numbers = ["MAJOR", "MINOR", "PATCH"].map(|part| {
        env::var(format!("CARGO_PKG_VERSION_{part}"))
            .unwrap()
            .parse::<u16>()
            .expect("Windows version components must fit in 16 bits")
    });
    let file_version = format!("{}.{}.{}.0", numbers[0], numbers[1], numbers[2]);
    let info = include_str!("resources.rc")
        .replace("@NUMERIC@", &file_version.replace('.', ","))
        .replace("@FILE_VERSION@", &file_version)
        .replace("@DISPLAY_VERSION@", &display)
        .replace(
            "@FLAGS@",
            if env::var("CARGO_PKG_VERSION_PRE").unwrap().is_empty() {
                "0"
            } else {
                "2"
            },
        )
        .replace("@DESCRIPTION@", "SISR Studio")
        .replace("@INTERNAL@", "sisr-studio")
        .replace("@FILENAME@", "SISR Studio.exe");
    let source = out.with_extension("rc");
    std::fs::write(&source, format!("1 ICON \"assets/app.ico\"\n{info}")).unwrap();
    let status = Command::new("windres")
        .arg("-i")
        .arg(&source)
        .args(["-O", "coff", "-o"])
        .arg(&out)
        .status();
    if status.is_ok_and(|s| s.success()) {
        println!("cargo:rustc-link-arg={}", out.display());
    } else {
        println!("cargo:warning=windres failed, executable icon and version are missing");
    }
}
