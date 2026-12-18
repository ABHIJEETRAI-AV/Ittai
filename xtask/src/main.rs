//! Workspace build tasks: `cargo xtask index` and `cargo xtask new-tool`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use ittai_core::index::{INDEX_VERSION, ToolIndex};
use ittai_core::tool::ToolSpec;

const TOOLS_BEGIN: &str = "// xtask: tools begin";
const TOOLS_END: &str = "// xtask: tools end";
const SPECS_BEGIN: &str = "// xtask: specs begin";
const SPECS_END: &str = "// xtask: specs end";
const DISPATCH_BEGIN: &str = "// xtask: dispatch begin";
const DISPATCH_END: &str = "// xtask: dispatch end";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = workspace_root();
    let result = match args.first().map(String::as_str) {
        Some("index") if args.len() == 1 => run_index(&root),
        Some("new-tool") if args.len() == 3 => scaffold_tool(&root, &args[1], &args[2]).map(
            |paths| {
                for path in paths {
                    println!("created/updated {}", relative(&root, &path));
                }
                println!(
                    "next: add the glyph to scripts/generate-icons.py, run cargo xtask index, then cargo test"
                );
            },
        ),
        Some("--help") | Some("-h") | None => {
            println!("{}", usage());
            return ExitCode::SUCCESS;
        }
        _ => Err(format!("usage error\n\n{}", usage())),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: {error}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> &'static str {
    "Usage:
  cargo xtask index                    Build tool packs and write assets/index/tools.json
  cargo xtask new-tool <pack> <id>     Scaffold a tool in tools/<pack>"
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives one level below the workspace root")
        .to_path_buf()
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

// ------------------------------------------------------------------ index --

struct ToolPackage {
    name: String,
    bins: Vec<String>,
}

struct IndexSummary {
    tools: usize,
    bytes: usize,
}

fn run_index(root: &Path) -> Result<(), String> {
    let (packages, target_dir) = discover_tool_packages(root)?;
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let mut all_specs = Vec::new();

    for package in &packages {
        let status = Command::new(&cargo)
            .args(["build", "--package", &package.name, "--bins"])
            .current_dir(root)
            .status()
            .map_err(|error| format!("cannot run cargo build: {error}"))?;
        if !status.success() {
            return Err(format!("cargo build failed for package `{}`", package.name));
        }
        for bin in &package.bins {
            let print_spec = Command::new(cargo_binary(&target_dir, "debug", bin))
                .arg("--print-spec")
                .current_dir(root)
                .output()
                .map_err(|error| format!("cannot run `{bin} --print-spec`: {error}"))?;
            if !print_spec.status.success() {
                return Err(format!(
                    "`{bin} --print-spec` failed: {}",
                    String::from_utf8_lossy(&print_spec.stderr).trim()
                ));
            }
            let specs: Vec<ToolSpec> = serde_json::from_slice(&print_spec.stdout)
                .map_err(|error| format!("`{bin} --print-spec` returned invalid JSON: {error}"))?;
            for spec in specs {
                if spec.launch.binary != *bin {
                    return Err(format!(
                        "tool `{}` launches `{}` but was found in binary `{bin}`",
                        spec.id, spec.launch.binary
                    ));
                }
                all_specs.push(spec);
            }
        }
    }

    let summary = write_index(root, all_specs)?;
    println!(
        "indexed {} tool(s) -> assets/index/tools.json ({} bytes)",
        summary.tools, summary.bytes
    );
    Ok(())
}

fn cargo_binary(target_dir: &Path, profile: &str, bin: &str) -> PathBuf {
    let extension = if cfg!(windows) { ".exe" } else { "" };
    target_dir.join(profile).join(format!("{bin}{extension}"))
}

fn discover_tool_packages(root: &Path) -> Result<(Vec<ToolPackage>, PathBuf), String> {
    let metadata = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(root)
        .output()
        .map_err(|error| format!("cannot run cargo metadata: {error}"))?;
    if !metadata.status.success() {
        return Err("cargo metadata failed".into());
    }
    let value: serde_json::Value = serde_json::from_slice(&metadata.stdout)
        .map_err(|error| format!("invalid cargo metadata: {error}"))?;
    let target_dir = PathBuf::from(
        value["target_directory"]
            .as_str()
            .ok_or("cargo metadata has no target_directory")?,
    );
    let tools_dir = root.join("tools");
    let mut packages = Vec::new();

    let entries = value["packages"]
        .as_array()
        .ok_or("cargo metadata has no packages")?;
    for package in entries {
        let manifest = PathBuf::from(package["manifest_path"].as_str().unwrap_or_default());
        if !manifest.starts_with(&tools_dir) {
            continue;
        }
        let name = package["name"]
            .as_str()
            .ok_or("package has no name")?
            .to_string();
        let mut bins: Vec<String> = package["targets"]
            .as_array()
            .map(|targets| {
                targets
                    .iter()
                    .filter(|target| {
                        target["kind"]
                            .as_array()
                            .map(|kinds| kinds.iter().any(|kind| kind == "bin"))
                            .unwrap_or(false)
                    })
                    .filter_map(|target| target["name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        bins.sort();
        if !bins.is_empty() {
            packages.push(ToolPackage { name, bins });
        }
    }
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((packages, target_dir))
}

/// Merge spec lists into a validated index and write it atomically.
fn write_index(root: &Path, specs: Vec<ToolSpec>) -> Result<IndexSummary, String> {
    let index = build_index(specs)?;
    let compact = index
        .to_compact_json()
        .map_err(|error| format!("cannot serialize index: {error}"))?;
    let path = root.join("assets/index/tools.json");
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let temp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    fs::write(&temp, compact.as_bytes())
        .map_err(|error| format!("cannot write {}: {error}", temp.display()))?;
    fs::rename(&temp, &path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("cannot replace {}: {error}", path.display())
    })?;
    Ok(IndexSummary {
        tools: index.tools.len(),
        bytes: compact.len(),
    })
}

fn build_index(mut specs: Vec<ToolSpec>) -> Result<ToolIndex, String> {
    specs.sort_by(|a, b| a.id.cmp(&b.id));
    let index = ToolIndex {
        version: INDEX_VERSION,
        tools: specs,
    };
    index
        .validate()
        .map_err(|error| format!("tool index validation failed: {error}"))?;
    Ok(index)
}

// --------------------------------------------------------------- new-tool --

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn to_module(id: &str) -> String {
    id.replace('-', "_")
}

fn to_title(id: &str) -> String {
    id.split('-')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn to_camel(id: &str) -> String {
    id.split('-')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<String>()
}

fn scaffold_tool(root: &Path, pack: &str, id: &str) -> Result<Vec<PathBuf>, String> {
    if !is_valid_id(pack) {
        return Err(format!(
            "invalid pack name `{pack}`: use lowercase letters, digits and single hyphens"
        ));
    }
    if !is_valid_id(id) {
        return Err(format!(
            "invalid tool id `{id}`: use lowercase letters, digits and single hyphens"
        ));
    }

    let pack_dir = root.join("tools").join(pack);
    let src_dir = pack_dir.join("src");
    let module = to_module(id);
    let ident = format!("ittai_tools_{}", to_module(pack));
    let title = to_title(id);
    let app_id = format!(
        "io.github.abhijeet-rai.Ittai.Tools.{}.{}",
        to_camel(pack),
        to_camel(id)
    );

    let mut touched = Vec::new();
    let lib_path = src_dir.join("lib.rs");
    let existing_lib = if lib_path.exists() {
        Some(
            fs::read_to_string(&lib_path)
                .map_err(|error| format!("cannot read {}: {error}", lib_path.display()))?,
        )
    } else {
        None
    };

    // Check for duplicate ids before writing anything.
    if let Some(lib) = &existing_lib {
        let spec_call = format!("{module}::spec()");
        let arm = format!("\"{id}\" =>");
        if lib.contains(&spec_call) || lib.contains(&arm) {
            return Err(format!("tool id `{id}` already exists in pack `{pack}`"));
        }
        for marker in [TOOLS_BEGIN, SPECS_BEGIN, DISPATCH_BEGIN] {
            if !lib.contains(marker) {
                return Err(format!(
                    "{} is missing the marker `{marker}`; cannot scaffold into it",
                    lib_path.display()
                ));
            }
        }
    }

    fs::create_dir_all(&src_dir)
        .map_err(|error| format!("cannot create {}: {error}", src_dir.display()))?;

    if existing_lib.is_none() {
        let cargo_toml = PACK_CARGO_TEMPLATE
            .replace("@PACK@", pack)
            .replace("@IDENT@", &ident);
        write_new(&pack_dir.join("Cargo.toml"), &cargo_toml, &mut touched)?;
        let main_rs = PACK_MAIN_TEMPLATE
            .replace("@PACK@", pack)
            .replace("@IDENT@", &ident);
        write_new(&src_dir.join("main.rs"), &main_rs, &mut touched)?;
        write_new(&lib_path, PACK_LIB_TEMPLATE, &mut touched)?;
    }

    let logic_path = src_dir.join(format!("{module}.rs"));
    let ui_path = src_dir.join(format!("{module}_ui.rs"));
    if logic_path.exists() || ui_path.exists() {
        return Err(format!(
            "source files for `{id}` already exist in pack `{pack}`"
        ));
    }

    let logic = TOOL_LOGIC_TEMPLATE
        .replace("@PACK@", pack)
        .replace("@ID@", id)
        .replace("@MOD@", &module)
        .replace("@NAME@", &title);
    fs::write(&logic_path, logic)
        .map_err(|error| format!("cannot write {}: {error}", logic_path.display()))?;
    touched.push(logic_path);

    let ui = TOOL_UI_TEMPLATE
        .replace("@PACK@", pack)
        .replace("@ID@", id)
        .replace("@MOD@", &module)
        .replace("@NAME@", &title)
        .replace("@APP_ID@", &app_id);
    fs::write(&ui_path, ui)
        .map_err(|error| format!("cannot write {}: {error}", ui_path.display()))?;
    touched.push(ui_path);

    // Glyph placeholder files.
    let glyph = GLYPH_PLACEHOLDER.replace("@ID@", id);
    let glyph_path = root.join("assets/icons/glyphs").join(format!("{id}.svg"));
    write_placeholder(&glyph_path, &glyph, &mut touched)?;
    let symbolic_path = root
        .join("assets/icons/hicolor/scalable/actions")
        .join(format!("ittai-{id}-symbolic.svg"));
    write_placeholder(&symbolic_path, &glyph, &mut touched)?;

    // Register the tool in the pack module list and dispatch table.
    let mut lib = existing_lib.unwrap_or_else(|| PACK_LIB_TEMPLATE.to_string());
    lib = insert_before_marker(
        &lib,
        TOOLS_END,
        &format!("pub mod {module};\npub mod {module}_ui;\n"),
    )?;
    lib = insert_before_marker(&lib, SPECS_END, &format!("        {module}::spec(),\n"))?;
    lib = insert_before_marker(
        &lib,
        DISPATCH_END,
        &format!("        \"{id}\" => {module}::run_request(request),\n"),
    )?;
    fs::write(&lib_path, lib)
        .map_err(|error| format!("cannot write {}: {error}", lib_path.display()))?;
    touched.push(lib_path);

    // Add a TOOL_STATUS.md row.
    let status_path = root.join("PROJECT_HANDOFF/TOOL_STATUS.md");
    if status_path.exists() {
        let status = fs::read_to_string(&status_path)
            .map_err(|error| format!("cannot read {}: {error}", status_path.display()))?;
        let row = format!(
            "| {id} | {pack} | Scaffolded | stub | Created by cargo xtask new-tool; fill in logic, UI and glyph. |\n"
        );
        let updated = if status.contains(&format!("| {id} |")) {
            return Err(format!("TOOL_STATUS.md already has a row for `{id}`"));
        } else if let Some(index) = status.find("\n## External tools") {
            let head = &status[..index];
            let trimmed = head.trim_end_matches('\n');
            let tail = &status[trimmed.len()..];
            format!("{trimmed}\n{row}{tail}")
        } else {
            format!("{status}\n{row}")
        };
        fs::write(&status_path, updated)
            .map_err(|error| format!("cannot write {}: {error}", status_path.display()))?;
        touched.push(status_path);
    }

    Ok(touched)
}

fn write_new(path: &Path, content: &str, touched: &mut Vec<PathBuf>) -> Result<(), String> {
    if path.exists() {
        return Err(format!("{} already exists", path.display()));
    }
    fs::write(path, content)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    touched.push(path.to_path_buf());
    Ok(())
}

fn write_placeholder(path: &Path, content: &str, touched: &mut Vec<PathBuf>) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    fs::write(path, content)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    touched.push(path.to_path_buf());
    Ok(())
}

fn insert_before_marker(text: &str, marker: &str, insertion: &str) -> Result<String, String> {
    let index = text
        .find(marker)
        .ok_or_else(|| format!("missing marker `{marker}`"))?;
    let line_start = text[..index].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let mut out = String::with_capacity(text.len() + insertion.len());
    out.push_str(&text[..line_start]);
    out.push_str(insertion);
    out.push_str(&text[line_start..]);
    Ok(out)
}

const PACK_CARGO_TEMPLATE: &str = r#"[package]
name = "ittai-tools-@PACK@"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
authors.workspace = true
repository.workspace = true

[lib]
name = "@IDENT@"
path = "src/lib.rs"

[[bin]]
name = "ittai-tools-@PACK@"
path = "src/main.rs"

[lints]
workspace = true

[dependencies]
gtk4 = { version = "0.11.5", features = ["v4_22"] }
ittai-plugin-sdk = { path = "../../crates/ittai-plugin-sdk" }
libadwaita = { version = "0.9.2", features = ["v1_9", "gtk_v4_22"] }
serde = { version = "1.0.230", features = ["derive"] }
serde_json = "1.0.157"
"#;

const PACK_MAIN_TEMPLATE: &str = r#"//! Multicall binary for the @PACK@ tool pack.

use std::process::ExitCode;

use ittai_plugin_sdk::{ToolInvocation, parse_invocation, usage};
use @IDENT@ as pack;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_invocation(&args) {
        Ok(ToolInvocation::Help) => {
            print!("{}", usage("ittai-tools-@PACK@"));
            ExitCode::SUCCESS
        }
        Ok(ToolInvocation::PrintSpec) => match serde_json::to_string(&pack::specs()) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ittai-tools-@PACK@: {error}");
                ExitCode::FAILURE
            }
        },
        Ok(ToolInvocation::Run(request)) => pack::run_tool(&request),
        Err(error) => {
            eprintln!("ittai-tools-@PACK@: {error}");
            ExitCode::from(2)
        }
    }
}
"#;

const PACK_LIB_TEMPLATE: &str = r#"//! Tool pack: shared tool specs and handlers.

use std::process::ExitCode;

use ittai_plugin_sdk::{RunRequest, ToolSpec};

// xtask: tools begin
// xtask: tools end

/// Tool specs in this pack. Keep this list in sync with `cargo xtask index`.
pub fn specs() -> Vec<ToolSpec> {
    vec![
        // xtask: specs begin
        // xtask: specs end
    ]
}

/// Dispatch a `run <id>` request to the matching tool module.
pub fn run_tool(request: &RunRequest) -> ExitCode {
    match request.id.as_str() {
        // xtask: dispatch begin
        // xtask: dispatch end
        other => {
            eprintln!("unknown tool `{other}`");
            ExitCode::from(2)
        }
    }
}
"#;

const TOOL_LOGIC_TEMPLATE: &str = r#"//! @NAME@ logic and headless handler.

use std::path::PathBuf;
use std::process::ExitCode;

use ittai_plugin_sdk::{
    LaunchTarget, RunRequest, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec,
};
use serde_json::{json, Value};

/// Tool spec for @NAME@.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "@ID@".into(),
        name: "@NAME@".into(),
        short_description: "TODO: describe @NAME@".into(),
        long_description: "TODO: write a longer description for @NAME@.".into(),
        category: ToolCategory::System,
        keywords: vec![],
        icon: "@ID@".into(),
        launch: LaunchTarget {
            binary: "ittai-tools-@PACK@".into(),
            args: vec!["run".into(), "@ID@".into()],
        },
        file_types: vec![],
        quick_actions: vec![],
        capabilities: ToolCapabilities::default(),
        single_instance: false,
        origin: ToolOrigin::Builtin,
    }
}

/// Headless JSON handler. Replace this placeholder with the real logic.
/// Reads stdin only if the tool needs it.
pub fn run_headless(files: &[PathBuf]) -> Result<Value, String> {
    Ok(json!({
        "tool": "@ID@",
        "name": "@NAME@",
        "files": files
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>(),
    }))
}

/// Handle `run @ID@`: JSON output when requested, the window otherwise.
pub fn run_request(request: &RunRequest) -> ExitCode {
    if request.json {
        match run_headless(&request.files) {
            Ok(value) => match serde_json::to_string(&value) {
                Ok(text) => {
                    println!("{text}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("@ID@: {error}");
                    ExitCode::FAILURE
                }
            },
            Err(error) => {
                eprintln!("@ID@: {error}");
                ExitCode::from(2)
            }
        }
    } else {
        crate::@MOD@_ui::run_app()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_is_valid() {
        let spec = spec();
        spec.validate().unwrap();
        assert_eq!(spec.id, "@ID@");
    }

    #[test]
    fn headless_returns_tool_json() {
        let value = run_headless(&[PathBuf::from("example.txt")]).unwrap();
        assert_eq!(value["tool"], "@ID@");
        assert_eq!(value["files"][0], "example.txt");
    }
}
"#;

const TOOL_UI_TEMPLATE: &str = r#"//! @NAME@ window.

use std::process::ExitCode;

use gtk4 as gtk;
use ittai_plugin_sdk::{
    ThemeManager, ToolWindow, card, load_theme_state, section_header, tr, watch_theme,
};
use libadwaita as adw;

use gtk::prelude::*;

/// Build the tool content. Replace with the real UI.
pub fn build_content() -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 24);
    content.set_margin_top(24);
    content.set_margin_bottom(24);
    content.set_margin_start(24);
    content.set_margin_end(24);

    content.append(&section_header(
        &tr("@NAME@"),
        Some(&tr("Scaffolded tool: replace this placeholder with the real UI.")),
        None,
    ));

    let details = card();
    let label = gtk::Label::new(Some(&tr(
        "Created by cargo xtask new-tool. Edit src/@MOD@_ui.rs and src/@MOD@.rs.",
    )));
    label.set_wrap(true);
    label.set_xalign(0.0);
    details.append(&label);
    content.append(&details);
    content
}

/// Run the window for this tool.
pub fn run_app() -> ExitCode {
    let app = adw::Application::builder()
        .application_id("@APP_ID@")
        .flags(adw::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(move |app| {
        let manager = ThemeManager::new();
        manager.apply(load_theme_state());
        let content = build_content();
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
        scroller.set_child(Some(&content));
        let window = ToolWindow::new(app, &tr("@NAME@"), &scroller);
        manager.attach_window(window.window().upcast_ref::<gtk::Window>());
        let watch = watch_theme({
            let manager = manager.clone();
            move |state| manager.apply(state)
        });
        if let Some(watch) = watch {
            window.window().connect_close_request(move |_| {
                let _held = &watch;
                gtk::glib::Propagation::Proceed
            });
        }
        window.present();
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}
"#;

const GLYPH_PLACEHOLDER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">
  <!-- Placeholder glyph for @ID@. Add the real glyph to scripts/generate-icons.py and regenerate. -->
  <rect x="4" y="4" width="16" height="16" rx="4"/>
  <circle cx="12" cy="12" r="2.5"/>
</svg>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("ittai-xtask-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("tools")).unwrap();
        fs::create_dir_all(root.join("PROJECT_HANDOFF")).unwrap();
        fs::write(
            root.join("PROJECT_HANDOFF/TOOL_STATUS.md"),
            "# Tool status\n\n| Tool id | Pack | Status | Tests | Platform notes |\n|---|---|---|---|---|\n| sample | core | Done | yes | sample |\n\n## External tools on this machine\n",
        )
        .unwrap();
        root
    }

    #[test]
    fn validates_ids_and_names() {
        assert!(is_valid_id("pdf-merge"));
        assert!(is_valid_id("about"));
        assert!(!is_valid_id(""));
        assert!(!is_valid_id("Bad"));
        assert!(!is_valid_id("-x"));
        assert!(!is_valid_id("x-"));
        assert!(!is_valid_id("x--y"));
        assert_eq!(to_title("pdf-merge"), "Pdf Merge");
        assert_eq!(to_module("pdf-merge"), "pdf_merge");
        assert_eq!(to_camel("pdf-merge"), "PdfMerge");
    }

    #[test]
    fn inserts_before_markers() {
        let text = "a\n    // marker begin\n    // marker end\nb\n";
        let out = insert_before_marker(text, "// marker end", "    item,\n").unwrap();
        assert_eq!(
            out,
            "a\n    // marker begin\n    item,\n    // marker end\nb\n"
        );
        assert!(insert_before_marker(text, "// missing", "x").is_err());
    }

    #[test]
    fn scaffolds_new_pack_and_tool() {
        let root = temp_root("new-pack");
        let touched = scaffold_tool(&root, "docs", "pdf-merge").unwrap();
        assert!(!touched.is_empty());

        let pack = root.join("tools/docs");
        assert!(pack.join("Cargo.toml").exists());
        assert!(pack.join("src/main.rs").exists());
        let lib = fs::read_to_string(pack.join("src/lib.rs")).unwrap();
        assert!(lib.contains("pub mod pdf_merge;"));
        assert!(lib.contains("pdf_merge::spec(),"));
        assert!(lib.contains("\"pdf-merge\" => pdf_merge::run_request(request),"));

        let logic = fs::read_to_string(pack.join("src/pdf_merge.rs")).unwrap();
        assert!(logic.contains("id: \"pdf-merge\".into()"));
        assert!(logic.contains("fn headless_returns_tool_json()"));
        assert!(logic.contains("fn spec_is_valid()"));
        let ui = fs::read_to_string(pack.join("src/pdf_merge_ui.rs")).unwrap();
        assert!(ui.contains("ToolWindow"));
        assert!(ui.contains("ThemeManager"));
        assert!(ui.contains("ittai_plugin_sdk"));
        assert!(ui.contains("watch_theme"));
        assert!(ui.contains("io.github.abhijeet-rai.Ittai.Tools.Docs.PdfMerge"));

        assert!(root.join("assets/icons/glyphs/pdf-merge.svg").exists());
        assert!(
            root.join("assets/icons/hicolor/scalable/actions/ittai-pdf-merge-symbolic.svg")
                .exists()
        );
        let status = fs::read_to_string(root.join("PROJECT_HANDOFF/TOOL_STATUS.md")).unwrap();
        assert!(status.contains("| pdf-merge | docs | Scaffolded |"));
        assert!(status.find("| pdf-merge |").unwrap() < status.find("## External tools").unwrap());

        // A second tool in the existing pack adds one entry and keeps the first.
        scaffold_tool(&root, "docs", "pdf-split").unwrap();
        let lib = fs::read_to_string(pack.join("src/lib.rs")).unwrap();
        assert!(lib.contains("pub mod pdf_merge;"));
        assert!(lib.contains("pub mod pdf_split;"));
        assert!(lib.contains("pdf_merge::spec(),"));
        assert!(lib.contains("pdf_split::spec(),"));
        assert!(lib.contains("\"pdf-merge\" => pdf_merge::run_request(request),"));
        assert!(lib.contains("\"pdf-split\" => pdf_split::run_request(request),"));

        // Duplicate tool ids are rejected.
        assert!(scaffold_tool(&root, "docs", "pdf-merge").is_err());
        // Invalid ids are rejected.
        assert!(scaffold_tool(&root, "docs", "Bad Id").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scaffolds_existing_about_pack() {
        let root = temp_root("existing-pack");
        let pack = root.join("tools/core");
        fs::create_dir_all(pack.join("src")).unwrap();
        fs::write(pack.join("src/lib.rs"), PACK_LIB_TEMPLATE).unwrap();
        scaffold_tool(&root, "core", "about").unwrap();
        let lib = fs::read_to_string(pack.join("src/lib.rs")).unwrap();
        assert!(lib.contains("pub mod about;"));
        assert!(lib.contains("about::spec(),"));
        assert!(scaffold_tool(&root, "core", "about").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn indexes_validate_and_detect_duplicates() {
        let spec = |id: &str| ToolSpec {
            id: id.into(),
            name: "Demo".into(),
            short_description: "Demo tool".into(),
            long_description: String::new(),
            category: ittai_core::tool::ToolCategory::System,
            keywords: vec![],
            icon: "star".into(),
            launch: ittai_core::tool::LaunchTarget {
                binary: "ittai-tools-core".into(),
                args: vec!["run".into(), id.into()],
            },
            file_types: vec![],
            quick_actions: vec![],
            capabilities: ittai_core::tool::ToolCapabilities::default(),
            single_instance: false,
            origin: ittai_core::tool::ToolOrigin::Builtin,
        };
        let index = build_index(vec![spec("b-tool"), spec("a-tool")]).unwrap();
        assert_eq!(index.tools[0].id, "a-tool");
        assert_eq!(index.tools[1].id, "b-tool");

        assert!(build_index(vec![spec("same"), spec("same")]).is_err());

        let root = temp_root("write-index");
        let summary = write_index(&root, vec![spec("a-tool")]).unwrap();
        assert_eq!(summary.tools, 1);
        let text = fs::read_to_string(root.join("assets/index/tools.json")).unwrap();
        assert!(!text.contains('\n'));
        let loaded = ToolIndex::from_json(&text).unwrap();
        assert_eq!(loaded.tools.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }
}
