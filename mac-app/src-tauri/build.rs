use std::path::{Path, PathBuf};
use std::process::Command;

/// Compiles the Swift voice helper (Bluetooth hands-free + call audio) as one universal binary
/// and places it where Tauri's `externalBin` expects it, under every macOS target name.
fn build_voice_helper() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("set by cargo"));
    let helper = manifest.join("../voice-helper");
    let sources: Vec<PathBuf> = ["HelperProtocol.swift", "AudioBridge.swift", "HandsFree.swift", "main.swift"]
        .iter()
        .map(|f| helper.join("Sources").join(f))
        .collect();
    let plist = helper.join("Info.plist");
    for path in sources.iter().chain(std::iter::once(&plist)) {
        println!("cargo:rerun-if-changed={}", path.display());
    }

    let out_dir = manifest.join("binaries");
    std::fs::create_dir_all(&out_dir).expect("create binaries dir");
    let work = PathBuf::from(std::env::var("OUT_DIR").expect("set by cargo"));

    let mut slices = Vec::new();
    for (arch, target) in [("arm64", "arm64-apple-macos11"), ("x86_64", "x86_64-apple-macos11")] {
        let slice = work.join(format!("voice-helper-{arch}"));
        let status = Command::new("xcrun")
            .args(["swiftc", "-O", "-target", target])
            .args(["-Xlinker", "-sectcreate", "-Xlinker", "__TEXT", "-Xlinker", "__info_plist", "-Xlinker"])
            .arg(&plist)
            .arg("-o")
            .arg(&slice)
            .args(&sources)
            .status()
            .expect("run swiftc (install Xcode command line tools)");
        assert!(status.success(), "swiftc failed for {arch}");
        slices.push(slice);
    }

    let universal = work.join("voice-helper-universal");
    let status = Command::new("lipo")
        .arg("-create")
        .args(&slices)
        .arg("-output")
        .arg(&universal)
        .status()
        .expect("run lipo");
    assert!(status.success(), "lipo failed");

    for triple in ["aarch64-apple-darwin", "x86_64-apple-darwin", "universal-apple-darwin"] {
        copy(&universal, &out_dir.join(format!("voice-helper-{triple}")));
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::copy(from, to).unwrap_or_else(|e| panic!("copy {} -> {}: {e}", from.display(), to.display()));
}

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        build_voice_helper();
    }
    tauri_build::build()
}
