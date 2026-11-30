// Builds the native Remote Play shim (native/) via MSYS2 on Windows or Homebrew/CMake on macOS.
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    for f in ["native/nagito_rp.c", "native/nagito_rp.h", "native/vsr.c", "native/vsr.h", "native/CMakeLists.txt", "native/build.sh"] {
        println!("cargo:rerun-if-changed={f}");
    }
    println!("cargo:rerun-if-env-changed=NAGITO_MSYS");
    println!("cargo:rerun-if-env-changed=NAGITO_SKIP_NATIVE");
    println!("cargo:rerun-if-env-changed=HOMEBREW_PREFIX");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let host_os = std::env::consts::OS;
    if target_os != host_os || std::env::var_os("NAGITO_SKIP_NATIVE").is_some() {
        println!("cargo:warning=Skipping native Remote Play C build (target={target_os}, host={host_os})");
        return;
    }

    // OUT_DIR is target/<profile>/build/<pkg>/out; shared libs must sit next to the exe in target/<profile>.
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let exe_dir = out.ancestors().nth(3).unwrap().to_path_buf();
    let build_dir = root.join("native/build");

    if target_os == "windows" {
        let msys = std::env::var("NAGITO_MSYS").map(PathBuf::from).unwrap_or_else(|_| root.join(".toolchain/msys64"));
        let bash = msys.join("usr/bin/bash.exe");
        let to_msys = |p: &std::path::Path| {
            let s = p.to_string_lossy().replace('\\', "/");
            format!("/{}{}", s[..1].to_lowercase(), &s[2..])
        };
        let status = Command::new(&bash)
            .args(["-lc", &format!("bash '{}' '{}'", to_msys(&root.join("native/build.sh")), to_msys(&exe_dir))])
            .status()
            .unwrap_or_else(|e| panic!("MSYS2 bash not found at {} ({e}). Set NAGITO_MSYS to your msys64 folder.", bash.display()));
        assert!(status.success(), "native Remote Play build failed");
    } else {
        let status = Command::new("bash")
            .arg(root.join("native/build.sh"))
            .arg(&exe_dir)
            .status()
            .unwrap_or_else(|e| panic!("Failed to run native/build.sh ({e})"));
        assert!(status.success(), "native Remote Play build failed");
        if target_os == "macos" {
            // Find libnagito_rp.dylib next to the binary, inside a .app bundle, or in native/build (for cargo test).
            println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path");
            println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", build_dir.display());
        } else {
            println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", build_dir.display());
        }
    }
    println!("cargo:rustc-link-search=native={}", build_dir.display());
}
