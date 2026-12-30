use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .expect("rune-app sits inside save-land-3d workspace");
    let build_dir = workspace_root.join("build");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    println!(
        "cargo:rerun-if-changed={}",
        workspace_root.join("blood-core/src").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        workspace_root.join("blood-core/package.blood").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        workspace_root.join("workspace.blood").display()
    );

    std::fs::create_dir_all(&build_dir).expect("create build/");

    let blood_bin = env::var("BLOOD_BIN").unwrap_or_else(|_| {
        if let Ok(home) = env::var("HOME") {
            let candidate = PathBuf::from(home).join(".blood/bin/blood");
            if candidate.exists() {
                return candidate.to_string_lossy().into_owned();
            }
        }
        "blood".to_string()
    });

    if target_os == "windows" {
        let dll_path = build_dir.join("save_land_core.dll");
        if !dll_path.exists() {
            let status = Command::new(&blood_bin)
                .current_dir(workspace_root)
                .args([
                    "build",
                    "save_land_core",
                    "--release",
                    "--emit",
                    "cdylib",
                    "-o",
                    dll_path.to_str().unwrap(),
                ])
                .status()
                .expect("run blood build for Windows cdylib");
            assert!(status.success(), "blood build save_land_core (Windows cdylib) failed");
        }
        println!("cargo:rustc-link-search=native={}", build_dir.display());
        println!("cargo:rustc-link-lib=dylib=save_land_core");
    } else {
        // On Linux & macOS, prefer staticlib for a single self-contained native binary.
        let lib_path = build_dir.join("libsave_land_core_embed.a");
        let status = Command::new(&blood_bin)
            .current_dir(workspace_root)
            .args([
                "build",
                "save_land_core",
                "--release",
                "--emit",
                "staticlib",
                "-o",
                lib_path.to_str().unwrap(),
            ])
            .status()
            .expect("run blood build for staticlib");
        assert!(status.success(), "blood build save_land_core (staticlib) failed");

        println!("cargo:rustc-link-search=native={}", build_dir.display());
        println!("cargo:rustc-link-lib=static=save_land_core_embed");
        if target_os == "linux" {
            println!("cargo:rustc-link-lib=m");
            println!("cargo:rustc-link-lib=pthread");
            println!("cargo:rustc-link-lib=dl");
        }
    }
}
