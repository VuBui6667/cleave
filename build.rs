use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let clang = env::var("CLANG").unwrap_or_else(|_| "clang".into());
    let arch = env::var("CARGO_CFG_TARGET_ARCH").expect("cargo sets the architecture");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    println!("cargo:rerun-if-changed=bpf");
    for name in ["valve", "far", "edge"] {
        let source = format!("bpf/{name}.bpf.c");
        let status = Command::new(&clang)
            .args([
                "-O2", "-g", "-Wall", "-Werror", "-target", "bpf", "-mcpu=v3",
            ])
            .arg(format!("-I/usr/include/{arch}-linux-gnu"))
            .args(["-c", &source, "-o"])
            .arg(out.join(format!("{name}.bpf.o")))
            .status()
            .unwrap_or_else(|error| panic!("{clang} did not start: {error}"));
        assert!(status.success(), "{clang} could not compile {source}");
    }
}
