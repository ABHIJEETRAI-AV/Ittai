//! Compile the Lucide SVG icons into one GResource at build time.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("ittai-ui lives at crates/ittai-ui")
        .to_path_buf();
    let source_dir = root.join("assets");
    let xml = source_dir.join("ittai.gresource.xml");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let target = out_dir.join("ittai.gresource");
    println!("cargo:rerun-if-changed={}", xml.display());
    let icons = source_dir.join("icons");
    if let Ok(entries) = std::fs::read_dir(&icons) {
        for entry in entries.flatten() {
            println!("cargo:rerun-if-changed={}", entry.path().display());
        }
    }
    let status = Command::new("glib-compile-resources")
        .arg("--sourcedir")
        .arg(&source_dir)
        .arg("--target")
        .arg(&target)
        .arg(&xml)
        .status()
        .expect("glib-compile-resources is required to build ittai-ui");
    if !status.success() {
        panic!("glib-compile-resources failed for {}", xml.display());
    }
}
