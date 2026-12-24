use std::env;
use std::path::PathBuf;
use std::process::Command;

fn find_tool(name: &str) -> PathBuf {
    let local = PathBuf::from(r"d:\Games\Grand Theft Auto VI\dev\toolchain\llvm\bin").join(name);
    if local.is_file() {
        local
    } else {
        PathBuf::from(name)
    }
}

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/vice8.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_dir = manifest_dir.join("assets");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let res_file = out_dir.join("app.res");
    let obj_file = out_dir.join("app.res.obj");

    let llvm_rc = find_tool("llvm-rc.exe");
    let status = Command::new(&llvm_rc)
        .current_dir(&assets_dir)
        .args(["/FO", res_file.to_str().unwrap(), "app.rc"])
        .status()
        .expect("failed to run llvm-rc.exe");
    assert!(status.success(), "llvm-rc.exe failed with status: {status}");

    let llvm_cvtres = find_tool("llvm-cvtres.exe");
    let status = Command::new(&llvm_cvtres)
        .args([
            "/MACHINE:X64",
            &format!("/OUT:{}", obj_file.to_str().unwrap()),
            res_file.to_str().unwrap(),
        ])
        .status()
        .expect("failed to run llvm-cvtres.exe");
    assert!(status.success(), "llvm-cvtres.exe failed with status: {status}");

    println!("cargo:rustc-link-arg={}", obj_file.display());
    // Delay-load WebView2Loader.dll on MSVC so standalone single-file VICE8.exe can extract and load it at startup.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/DELAYLOAD:WebView2Loader.dll");
        println!("cargo:rustc-link-lib=delayimp");
    }
}
