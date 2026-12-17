use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let out_res = out_dir.join("app.res");

    let status = Command::new("rc.exe")
        .args(["/nologo", "/fo"])
        .arg(&out_res)
        .arg("assets/app.rc")
        .status()
        .expect("failed to execute rc.exe (ensure MSVC/Windows SDK environment is active)");

    if !status.success() {
        panic!("rc.exe failed with status: {status}");
    }

    println!("cargo:rustc-link-arg={}", out_res.display());
}
