use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=AV33_EMBEDDED_BACKEND_PATH");
    println!("cargo:rerun-if-env-changed=AV33_EMBEDDED_CORE_PATH");
    println!("cargo:rerun-if-env-changed=AV33_EMBEDDED_XRAY_PATH");
    println!("cargo:rerun-if-env-changed=AV33_EMBEDDED_WINTUN_PATH");
    println!("cargo:rerun-if-env-changed=AV33_ICON_ICO_PATH");
    println!("cargo:rerun-if-env-changed=AV33_RC_PATH");

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is required"));
    let backend_out = out.join("av33-embedded-backend.exe");
    let core_out = out.join("av33-embedded-sing-box.exe");
    let xray_out = out.join("av33-embedded-xray.exe");
    let wintun_out = out.join("av33-embedded-wintun.dll");
    let backend = env::var_os("AV33_EMBEDDED_BACKEND_PATH").map(PathBuf::from);
    let core = env::var_os("AV33_EMBEDDED_CORE_PATH").map(PathBuf::from);
    let xray = env::var_os("AV33_EMBEDDED_XRAY_PATH").map(PathBuf::from);
    let wintun = env::var_os("AV33_EMBEDDED_WINTUN_PATH").map(PathBuf::from);

    match (backend, core, xray, wintun) {
        (Some(backend), Some(core), Some(xray), Some(wintun)) => {
            println!("cargo:rerun-if-changed={}", backend.display());
            println!("cargo:rerun-if-changed={}", core.display());
            println!("cargo:rerun-if-changed={}", xray.display());
            println!("cargo:rerun-if-changed={}", wintun.display());
            fs::copy(&backend, &backend_out)
                .unwrap_or_else(|err| panic!("copy embedded backend {}: {err}", backend.display()));
            fs::copy(&core, &core_out)
                .unwrap_or_else(|err| panic!("copy embedded core {}: {err}", core.display()));
            fs::copy(&xray, &xray_out)
                .unwrap_or_else(|err| panic!("copy embedded Xray {}: {err}", xray.display()));
            fs::copy(&wintun, &wintun_out)
                .unwrap_or_else(|err| panic!("copy embedded Wintun {}: {err}", wintun.display()));
            println!("cargo:rustc-env=AV33_EMBEDDED_RUNTIME=1");
        }
        (None, None, None, None) => {
            fs::write(&backend_out, []).expect("write empty backend placeholder");
            fs::write(&core_out, []).expect("write empty core placeholder");
            fs::write(&xray_out, []).expect("write empty Xray placeholder");
            fs::write(&wintun_out, []).expect("write empty Wintun placeholder");
        }
        _ => panic!("AV33 embedded backend, sing-box, Xray and Wintun paths are all required"),
    }

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        compile_windows_icon(&out);
    }
}

fn compile_windows_icon(out: &Path) {
    let Some(icon) = env::var_os("AV33_ICON_ICO_PATH").map(PathBuf::from) else {
        return;
    };
    let rc = env::var_os("AV33_RC_PATH")
        .map(PathBuf::from)
        .expect("AV33_RC_PATH is required when AV33_ICON_ICO_PATH is set");
    let resource_script = out.join("av33-icon.rc");
    let resource = out.join("av33-icon.res");
    let icon_path = icon.display().to_string().replace('\\', "/");
    fs::write(&resource_script, format!("1 ICON \"{icon_path}\"\n"))
        .expect("write Windows icon resource script");
    let output = Command::new(&rc)
        .arg("/nologo")
        .arg(format!("/fo{}", resource.display()))
        .arg(&resource_script)
        .output()
        .unwrap_or_else(|err| panic!("run Windows resource compiler {}: {err}", rc.display()));
    if !output.status.success() {
        panic!(
            "Windows icon resource compilation failed: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    println!("cargo:rustc-link-arg={}", resource.display());
}
