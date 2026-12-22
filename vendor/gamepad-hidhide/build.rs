// Portable GNU builds need the same Windows import library as Studio.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") {
        return;
    }
    let lib = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.build/tools/w64devkit/lib/libcfgmgr32.a");
    println!("cargo:rerun-if-changed={}", lib.display());
    if lib.is_file() {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        std::fs::copy(lib, out.join("libcfgmgr32.a")).unwrap();
        println!("cargo:rustc-link-search=native={}", out.display());
    }
}
