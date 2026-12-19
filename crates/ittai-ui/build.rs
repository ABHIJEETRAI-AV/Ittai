//! Compile the bundled SVG icons into one GResource at build time.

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

    let base_xml = std::fs::read_to_string(&xml).expect("read ittai.gresource.xml");
    let mut extra = String::new();
    let phosphor = icons.join("phosphor");
    println!("cargo:rerun-if-changed={}", phosphor.display());
    if let Ok(entries) = std::fs::read_dir(&phosphor) {
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                (path.extension().and_then(|ext| ext.to_str()) == Some("svg"))
                    .then(|| path.file_name()?.to_str().map(str::to_string))
                    .flatten()
            })
            .collect();
        names.sort();
        for name in names {
            println!("cargo:rerun-if-changed={}", phosphor.join(&name).display());
            extra.push_str(&format!(
                "    <file alias=\"scalable/actions/{name}\">icons/phosphor/{name}</file>\n"
            ));
        }
    }
    let generated = out_dir.join("ittai.gresource.xml");
    let combined = base_xml.replace("</gresource>", &format!("{extra}</gresource>"));
    std::fs::write(&generated, combined).expect("write generated gresource xml");

    let status = Command::new("glib-compile-resources")
        .arg("--sourcedir")
        .arg(&source_dir)
        .arg("--target")
        .arg(&target)
        .arg(&generated)
        .status()
        .expect("glib-compile-resources is required to build ittai-ui");
    if !status.success() {
        panic!("glib-compile-resources failed for {}", xml.display());
    }
}
