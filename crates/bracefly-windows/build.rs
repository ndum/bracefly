//! Compiles the shaders of the Direct3D 11 renderer with fxc from the newest
//! Windows SDK at build time, so that nothing is compiled when the editor
//! starts. Nothing happens when the target is not Windows, for example when the
//! macOS code is checked on Windows.

mod sdk;

use std::env;
use std::path::PathBuf;
use std::process::Command;

/// The shader source and its two entry points with their profiles.
const SHADER: &str = "shaders/quad.hlsl";
const STAGES: [(&str, &str, &str); 2] = [
    ("vs_main", "vs_4_0", "quad_vs.cso"),
    ("ps_main", "ps_4_0", "quad_ps.cso"),
];

fn main() {
    println!("cargo::rerun-if-changed={SHADER}");
    println!("cargo::rerun-if-env-changed=WindowsSdkDir");
    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let fxc = sdk::tool("fxc.exe");
    for (entry, profile, output) in STAGES {
        let status = Command::new(&fxc)
            .args(["/nologo", "/O3", "/WX", "/T", profile, "/E", entry, "/Fo"])
            .arg(out_dir.join(output))
            .arg(SHADER)
            .status()
            .expect("fxc.exe runs");
        assert!(status.success(), "fxc.exe failed on {entry} of {SHADER}");
    }
}
