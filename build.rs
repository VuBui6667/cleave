use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let source = "bpf/valve.bpf.c";
    println!("cargo:rerun-if-changed={source}");
    let object =
        PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR")).join("valve.bpf.o");
    let clang = env::var("CLANG").unwrap_or_else(|_| "clang".into());
    let arch = env::var("CARGO_CFG_TARGET_ARCH").expect("cargo sets the architecture");
    let status = Command::new(&clang)
        .args([
            "-O2", "-g", "-Wall", "-Werror", "-target", "bpf", "-mcpu=v3",
        ])
        .arg(format!("-I/usr/include/{arch}-linux-gnu"))
        .args(["-c", source, "-o"])
        .arg(&object)
        .status()
        .unwrap_or_else(|error| panic!("{clang} did not start: {error}"));
    assert!(status.success(), "{clang} could not compile {source}");
}
