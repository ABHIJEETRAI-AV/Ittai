//! Workspace build tasks:
//! `cargo xtask index`, `new-tool`, `check` and `perf`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use ittai_core::index::{INDEX_VERSION, ToolIndex};
use ittai_core::tool::ToolSpec;

const TOOLS_BEGIN: &str = "// xtask: tools begin";
const TOOLS_END: &str = "// xtask: tools end";
const DISPATCH_BEGIN: &str = "// xtask: dispatch begin";
const DISPATCH_END: &str = "// xtask: dispatch end";
const LOGIC_MODULES_BEGIN: &str = "// xtask: logic modules begin";
const LOGIC_MODULES_END: &str = "// xtask: logic modules end";
const LOGIC_SPECS_BEGIN: &str = "// xtask: logic specs begin";
const LOGIC_SPECS_END: &str = "// xtask: logic specs end";

const ALLOWLIST_FILE: &str = "xtask/allowlist.toml";
const PERF_BUDGET_FILE: &str = "perf-budget.toml";
const SHIPPED_DIRS: &[&str] = &["apps", "crates", "tools", "scripts", "packaging"];
const FORBIDDEN_MARKERS: &[&str] = &["TODO", "FIXME", "unimplemented!", "todo!", "coming soon"];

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
        Some("check") if args.len() == 1 => run_check(&root),
        Some("perf") if args.len() == 1 => run_perf(&root),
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
  cargo xtask new-tool <pack> <id>     Scaffold logic and UI modules for a tool
  cargo xtask check                    Run fmt, clippy, tests, cargo deny and marker scan
  cargo xtask perf                     Report performance budget values or \"not measured\""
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

fn pack_lib_template(pack: &str) -> String {
    let logic_ident = format!("ittai_{}_logic", to_module(pack));
    PACK_LIB_TEMPLATE.replace("@LOGIC_IDENT@", &logic_ident)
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
    let pack_src = pack_dir.join("src");
    let logic_dir = root.join("tools").join(format!("{pack}-logic"));
    let logic_src = logic_dir.join("src");
    let module = to_module(id);
    let pack_ident = format!("ittai_tools_{}", to_module(pack));
    let logic_ident = format!("ittai_{}_logic", to_module(pack));
    let title = to_title(id);
    let app_id = format!(
        "io.github.abhijeet-rai.Ittai.Tools.{}.{}",
        to_camel(pack),
        to_camel(id)
    );

    let mut touched = Vec::new();
    let pack_lib_path = pack_src.join("lib.rs");
    let logic_lib_path = logic_src.join("lib.rs");
    let existing_pack_lib = read_optional(&pack_lib_path)?;
    let existing_logic_lib = read_optional(&logic_lib_path)?;

    // Check for duplicate ids before writing anything.
    if let Some(lib) = &existing_logic_lib
        && lib.contains(&format!("{module}::spec()"))
    {
        return Err(format!("tool id `{id}` already exists in pack `{pack}`"));
    }
    if let Some(lib) = &existing_pack_lib
        && (lib.contains(&format!("\"{id}\" =>")) || lib.contains(&format!("pub mod {module}_ui;")))
    {
        return Err(format!("tool id `{id}` already exists in pack `{pack}`"));
    }
    if let Some(lib) = &existing_pack_lib {
        for marker in [TOOLS_BEGIN, TOOLS_END, DISPATCH_BEGIN, DISPATCH_END] {
            if !lib.contains(marker) {
                return Err(format!(
                    "{} is missing the marker `{marker}`; cannot scaffold into it",
                    pack_lib_path.display()
                ));
            }
        }
    }
    if let Some(lib) = &existing_logic_lib {
        for marker in [
            LOGIC_MODULES_BEGIN,
            LOGIC_MODULES_END,
            LOGIC_SPECS_BEGIN,
            LOGIC_SPECS_END,
        ] {
            if !lib.contains(marker) {
                return Err(format!(
                    "{} is missing the marker `{marker}`; cannot scaffold into it",
                    logic_lib_path.display()
                ));
            }
        }
    }

    fs::create_dir_all(&pack_src)
        .map_err(|error| format!("cannot create {}: {error}", pack_src.display()))?;
    fs::create_dir_all(&logic_src)
        .map_err(|error| format!("cannot create {}: {error}", logic_src.display()))?;

    if existing_pack_lib.is_none() {
        let pack_cargo = PACK_CARGO_TEMPLATE
            .replace("@PACK@", pack)
            .replace("@IDENT@", &pack_ident);
        write_new(&pack_dir.join("Cargo.toml"), &pack_cargo, &mut touched)?;
        let main_rs = PACK_MAIN_TEMPLATE
            .replace("@PACK@", pack)
            .replace("@IDENT@", &pack_ident);
        write_new(&pack_src.join("main.rs"), &main_rs, &mut touched)?;
        write_new(&pack_lib_path, &pack_lib_template(pack), &mut touched)?;
    }
    if existing_logic_lib.is_none() {
        let logic_cargo = LOGIC_CARGO_TEMPLATE.replace("@PACK@", pack);
        write_new(&logic_dir.join("Cargo.toml"), &logic_cargo, &mut touched)?;
        write_new(&logic_lib_path, LOGIC_LIB_TEMPLATE, &mut touched)?;
    }

    let logic_path = logic_src.join(format!("{module}.rs"));
    let ui_path = pack_src.join(format!("{module}_ui.rs"));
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
        .replace("@APP_ID@", &app_id)
        .replace("@LOGIC_IDENT@", &logic_ident);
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

    // Register the logic module and spec in the GUI-free logic crate.
    let mut logic_lib = existing_logic_lib.unwrap_or_else(|| LOGIC_LIB_TEMPLATE.to_string());
    logic_lib = insert_before_marker(
        &logic_lib,
        LOGIC_MODULES_END,
        &format!("pub mod {module};\n"),
    )?;
    logic_lib = insert_before_marker(
        &logic_lib,
        LOGIC_SPECS_END,
        &format!("        {module}::spec(),\n"),
    )?;
    fs::write(&logic_lib_path, logic_lib)
        .map_err(|error| format!("cannot write {}: {error}", logic_lib_path.display()))?;
    touched.push(logic_lib_path);

    // Register the UI module and dispatch arm in the pack crate.
    let mut pack_lib = existing_pack_lib.unwrap_or_else(|| pack_lib_template(pack));
    pack_lib = insert_before_marker(&pack_lib, TOOLS_END, &format!("pub mod {module}_ui;\n"))?;
    pack_lib = insert_before_marker(
        &pack_lib,
        DISPATCH_END,
        &format!("        \"{id}\" => {module}_ui::run_request(request),\n"),
    )?;
    fs::write(&pack_lib_path, pack_lib)
        .map_err(|error| format!("cannot write {}: {error}", pack_lib_path.display()))?;
    touched.push(pack_lib_path);

    // Add a TOOL_STATUS.md row.
    let status_path = root.join("PROJECT_HANDOFF/TOOL_STATUS.md");
    if status_path.exists() {
        let status = fs::read_to_string(&status_path)
            .map_err(|error| format!("cannot read {}: {error}", status_path.display()))?;
        let row = format!(
            "| {id} | {pack} | Scaffolded | stub | Created by cargo xtask new-tool; logic in tools/{pack}-logic/src/{module}.rs, UI in tools/{pack}/src/{module}_ui.rs; fill in logic, UI and glyph. |\n"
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

fn read_optional(path: &Path) -> Result<Option<String>, String> {
    if path.exists() {
        fs::read_to_string(path)
            .map(Some)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))
    } else {
        Ok(None)
    }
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
ittai-@PACK@-logic = { path = "../@PACK@-logic" }
ittai-plugin-sdk = { path = "../../crates/ittai-plugin-sdk" }
libadwaita = { version = "0.9.2", features = ["v1_9", "gtk_v4_22"] }
serde_json = "1.0.157"
"#;

const LOGIC_CARGO_TEMPLATE: &str = r#"[package]
name = "ittai-@PACK@-logic"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
authors.workspace = true
repository.workspace = true

[lib]
name = "ittai_@PACK@_logic"
path = "src/lib.rs"

[lints]
workspace = true

[dependencies]
ittai-core = { path = "../../crates/ittai-core" }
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

const PACK_LIB_TEMPLATE: &str = r#"//! Tool pack UI layer: dispatch and window modules. Tool logic lives in the
//! GUI-free logic crate.

use std::process::ExitCode;

use ittai_plugin_sdk::{RunRequest, ToolSpec};

// xtask: tools begin
// xtask: tools end

/// Tool specs in this pack, from the GUI-free logic crate.
pub fn specs() -> Vec<ToolSpec> {
    @LOGIC_IDENT@::specs()
}

/// Dispatch a `run <id>` request to the matching UI module.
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

const LOGIC_LIB_TEMPLATE: &str = r#"//! GUI-free logic for the tool pack. No gtk or adw dependency.

use ittai_core::tool::ToolSpec;

// xtask: logic modules begin
// xtask: logic modules end

/// Tool specs in this pack. Keep this list in sync with `cargo xtask index`.
pub fn specs() -> Vec<ToolSpec> {
    vec![
        // xtask: logic specs begin
        // xtask: logic specs end
    ]
}
"#;

const TOOL_LOGIC_TEMPLATE: &str = r#"//! @NAME@ logic and headless handler. GUI-free: no UI toolkit imports.

use std::path::PathBuf;

use ittai_core::tool::{
    LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec,
};
use serde_json::{json, Value};

/// Tool spec for @NAME@.
pub fn spec() -> ToolSpec {
    ToolSpec {
        id: "@ID@".into(),
        name: "@NAME@".into(),
        short_description: "Describe @NAME@.".into(),
        long_description: "Describe what @NAME@ does.".into(),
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

/// Headless JSON text for `--json`.
pub fn run_json(files: &[PathBuf]) -> Result<String, String> {
    let value = run_headless(files)?;
    serde_json::to_string(&value).map_err(|error| error.to_string())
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
        let text = run_json(&[PathBuf::from("example.txt")]).unwrap();
        assert!(text.contains("\"tool\":\"@ID@\""));
    }
}
"#;

const TOOL_UI_TEMPLATE: &str = r#"//! @NAME@ window. Calls the GUI-free logic crate for tool data.

use std::process::ExitCode;

use gtk4 as gtk;
use ittai_plugin_sdk::{
    RunRequest, ThemeManager, ToolWindow, card, load_theme_state, section_header, tr, watch_theme,
};
use libadwaita as adw;

use gtk::prelude::*;
use @LOGIC_IDENT@::@MOD@ as logic;

/// Build the tool content. Replace with the real UI.
pub fn build_content() -> gtk::Box {
    let spec = logic::spec();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 24);
    content.set_margin_top(24);
    content.set_margin_bottom(24);
    content.set_margin_start(24);
    content.set_margin_end(24);

    content.append(&section_header(
        &tr(&spec.name),
        Some(&tr(&spec.short_description)),
        None,
    ));

    let details = card();
    let label = gtk::Label::new(Some(&tr(
        "Created by cargo xtask new-tool. Edit tools/@PACK@-logic/src/@MOD@.rs and tools/@PACK@/src/@MOD@_ui.rs.",
    )));
    label.set_wrap(true);
    label.set_xalign(0.0);
    details.append(&label);
    content.append(&details);
    content
}

/// Handle `run @ID@`: JSON output from the logic crate when requested, the
/// window otherwise.
pub fn run_request(request: &RunRequest) -> ExitCode {
    if request.json {
        match logic::run_json(&request.files) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("@ID@: {error}");
                ExitCode::from(2)
            }
        }
    } else {
        run_app()
    }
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

// ------------------------------------------------------------------ check --

fn run_step(root: &Path, label: &str, program: &str, args: &[&str]) -> Result<(), String> {
    println!("==> {label}");
    let status = Command::new(program)
        .args(args)
        .current_dir(root)
        .status()
        .map_err(|error| format!("cannot run `{program}`: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{label} failed with status {}",
            status.code().unwrap_or(1)
        ))
    }
}

fn run_check(root: &Path) -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    run_step(
        root,
        "fmt: cargo fmt --all -- --check",
        &cargo,
        &["fmt", "--all", "--", "--check"],
    )?;
    run_step(
        root,
        "clippy: cargo clippy --workspace --all-targets -- -D warnings",
        &cargo,
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run_step(
        root,
        "test: cargo test --workspace",
        &cargo,
        &["test", "--workspace"],
    )?;
    run_step(root, "deny: cargo deny check", &cargo, &["deny", "check"])?;
    check_forbidden_markers(root)?;
    println!("markers: no unallowlisted forbidden markers");
    println!("check: all steps passed");
    Ok(())
}

struct AllowEntry {
    path: String,
    pattern: String,
    reason: String,
}

fn load_allowlist(root: &Path) -> Result<Vec<AllowEntry>, String> {
    let path = root.join(ALLOWLIST_FILE);
    if !path.exists() {
        return Err(format!("missing allowlist file {}", path.display()));
    }
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let value: toml::Value =
        toml::from_str(&text).map_err(|error| format!("invalid {}: {error}", path.display()))?;
    let mut entries = Vec::new();
    if let Some(items) = value.get("allow") {
        let items = items
            .as_array()
            .ok_or_else(|| format!("{}: `allow` must be an array of tables", path.display()))?;
        for item in items {
            let table = item
                .as_table()
                .ok_or_else(|| format!("{}: allow entry must be a table", path.display()))?;
            let field = |name: &str| -> Result<String, String> {
                table
                    .get(name)
                    .and_then(|value| value.as_str())
                    .map(str::to_string)
                    .ok_or_else(|| format!("{}: allow entry needs `{name}`", path.display()))
            };
            let entry = AllowEntry {
                path: field("path")?,
                pattern: field("pattern")?,
                reason: field("reason")?,
            };
            if entry.path.trim().is_empty()
                || entry.pattern.trim().is_empty()
                || entry.reason.trim().is_empty()
            {
                return Err(format!(
                    "{}: allow entry needs path, pattern and a non-empty reason",
                    path.display()
                ));
            }
            entries.push(entry);
        }
    }
    Ok(entries)
}

fn collect_files(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    if !dir.exists() {
        return Ok(());
    }
    let entries =
        fs::read_dir(dir).map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
        let path = entry.path();
        let name = entry.file_name();
        if name == "target" || name == ".git" {
            continue;
        }
        if path.is_dir() {
            collect_files(&path, files)?;
        } else if path.is_file() {
            files.push(path);
        }
    }
    Ok(())
}

fn marker_allowed(allowlist: &[AllowEntry], relative_path: &str, marker: &str) -> bool {
    allowlist.iter().any(|entry| {
        entry.path == relative_path
            && entry.pattern.eq_ignore_ascii_case(marker)
            && !entry.reason.trim().is_empty()
    })
}

fn check_forbidden_markers(root: &Path) -> Result<(), String> {
    let allowlist = load_allowlist(root)?;
    let mut files = Vec::new();
    for dir in SHIPPED_DIRS {
        collect_files(&root.join(dir), &mut files)?;
    }
    files.sort();
    let mut hits = Vec::new();
    for path in files {
        let bytes =
            fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let text = String::from_utf8_lossy(&bytes);
        let rel = relative(root, &path);
        for (line_index, line) in text.lines().enumerate() {
            let lower = line.to_ascii_lowercase();
            for marker in FORBIDDEN_MARKERS {
                if lower.contains(&marker.to_ascii_lowercase())
                    && !marker_allowed(&allowlist, &rel, marker)
                {
                    hits.push(format!(
                        "{rel}:{}: forbidden marker `{marker}`",
                        line_index + 1
                    ));
                }
            }
        }
    }
    if hits.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "forbidden markers found (add an allowlist entry with a reason only when needed):\n{}",
            hits.join("\n")
        ))
    }
}

// ------------------------------------------------------------------- perf --

fn collect_perf_lines(prefix: &str, table: &toml::Table, lines: &mut Vec<String>) {
    for (key, value) in table {
        let full_key = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            toml::Value::Table(child) => collect_perf_lines(&full_key, child, lines),
            toml::Value::String(text) if text.trim().is_empty() => {
                lines.push(format!("{full_key}: not measured"));
            }
            toml::Value::String(text) => lines.push(format!("{full_key}: {text}")),
            toml::Value::Integer(number) => lines.push(format!("{full_key}: {number}")),
            toml::Value::Float(number) => lines.push(format!("{full_key}: {number}")),
            toml::Value::Boolean(flag) => lines.push(format!("{full_key}: {flag}")),
            _ => lines.push(format!("{full_key}: not measured")),
        }
    }
}

fn perf_lines(text: &str) -> Result<Vec<String>, String> {
    let value: toml::Table =
        toml::from_str(text).map_err(|error| format!("invalid {PERF_BUDGET_FILE}: {error}"))?;
    let mut lines = Vec::new();
    collect_perf_lines("", &value, &mut lines);
    Ok(lines)
}

fn run_perf(root: &Path) -> Result<(), String> {
    let path = root.join(PERF_BUDGET_FILE);
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    println!("perf budget ({PERF_BUDGET_FILE})");
    for line in perf_lines(&text)? {
        println!("{line}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("ittai-xtask-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("tools")).unwrap();
        fs::create_dir_all(root.join("xtask")).unwrap();
        fs::create_dir_all(root.join("PROJECT_HANDOFF")).unwrap();
        fs::write(root.join(ALLOWLIST_FILE), "# no entries\n").unwrap();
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
        let logic_crate = root.join("tools/docs-logic");
        assert!(pack.join("Cargo.toml").exists());
        assert!(pack.join("src/main.rs").exists());
        assert!(logic_crate.join("Cargo.toml").exists());
        let logic_cargo = fs::read_to_string(logic_crate.join("Cargo.toml")).unwrap();
        assert!(logic_cargo.contains("name = \"ittai-docs-logic\""));
        assert!(!logic_cargo.contains("gtk4"));
        assert!(!logic_cargo.contains("libadwaita"));
        let pack_cargo = fs::read_to_string(pack.join("Cargo.toml")).unwrap();
        assert!(pack_cargo.contains("ittai-docs-logic"));
        assert!(pack_cargo.contains("ittai-plugin-sdk"));

        let logic_lib = fs::read_to_string(logic_crate.join("src/lib.rs")).unwrap();
        assert!(logic_lib.contains("pub mod pdf_merge;"));
        assert!(logic_lib.contains("pdf_merge::spec(),"));
        let lib = fs::read_to_string(pack.join("src/lib.rs")).unwrap();
        assert!(lib.contains("ittai_docs_logic::specs()"));
        assert!(!lib.contains("pub mod pdf_merge;"));
        assert!(lib.contains("pub mod pdf_merge_ui;"));
        assert!(lib.contains("\"pdf-merge\" => pdf_merge_ui::run_request(request),"));

        let logic = fs::read_to_string(logic_crate.join("src/pdf_merge.rs")).unwrap();
        assert!(logic.contains("id: \"pdf-merge\".into()"));
        assert!(!logic.contains("gtk"));
        assert!(logic.contains("fn headless_returns_tool_json()"));
        assert!(logic.contains("fn spec_is_valid()"));
        let ui = fs::read_to_string(pack.join("src/pdf_merge_ui.rs")).unwrap();
        assert!(ui.contains("ToolWindow"));
        assert!(ui.contains("ThemeManager"));
        assert!(ui.contains("ittai_plugin_sdk"));
        assert!(ui.contains("watch_theme"));
        assert!(ui.contains("ittai_docs_logic::pdf_merge"));
        assert!(ui.contains("pub fn run_request"));
        assert!(ui.contains("io.github.abhijeet-rai.Ittai.Tools.Docs.PdfMerge"));

        assert!(root.join("assets/icons/glyphs/pdf-merge.svg").exists());
        assert!(
            root.join("assets/icons/hicolor/scalable/actions/ittai-pdf-merge-symbolic.svg")
                .exists()
        );
        let status = fs::read_to_string(root.join("PROJECT_HANDOFF/TOOL_STATUS.md")).unwrap();
        assert!(status.contains("| pdf-merge | docs | Scaffolded |"));
        assert!(status.find("| pdf-merge |").unwrap() < status.find("## External tools").unwrap());

        // A second tool in the existing pack adds one entry to each crate.
        scaffold_tool(&root, "docs", "pdf-split").unwrap();
        let lib = fs::read_to_string(pack.join("src/lib.rs")).unwrap();
        let logic_lib = fs::read_to_string(logic_crate.join("src/lib.rs")).unwrap();
        assert!(logic_lib.contains("pub mod pdf_split;"));
        assert!(logic_lib.contains("pdf_split::spec(),"));
        assert!(lib.contains("pub mod pdf_split_ui;"));
        assert!(lib.contains("\"pdf-split\" => pdf_split_ui::run_request(request),"));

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
        let logic_crate = root.join("tools/core-logic");
        fs::create_dir_all(pack.join("src")).unwrap();
        fs::create_dir_all(logic_crate.join("src")).unwrap();
        fs::write(pack.join("src/lib.rs"), pack_lib_template("core")).unwrap();
        fs::write(logic_crate.join("src/lib.rs"), LOGIC_LIB_TEMPLATE).unwrap();
        scaffold_tool(&root, "core", "about").unwrap();
        let lib = fs::read_to_string(pack.join("src/lib.rs")).unwrap();
        let logic_lib = fs::read_to_string(logic_crate.join("src/lib.rs")).unwrap();
        assert!(lib.contains("pub mod about_ui;"));
        assert!(lib.contains("\"about\" => about_ui::run_request(request),"));
        assert!(logic_lib.contains("pub mod about;"));
        assert!(logic_lib.contains("about::spec(),"));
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

    #[test]
    fn marker_scan_rejects_todos_and_honors_allowlist_with_reason() {
        let root = temp_root("markers");
        let file = root.join("tools/example/src/lib.rs");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "// TODO: finish\n// FIXME: check\n").unwrap();

        let error = check_forbidden_markers(&root).unwrap_err();
        assert!(error.contains("tools/example/src/lib.rs:1"));
        assert!(error.contains("TODO"));
        assert!(error.contains("FIXME"));

        // An allowlist entry without a reason is rejected.
        fs::write(
            root.join(ALLOWLIST_FILE),
            "[[allow]]\npath = \"tools/example/src/lib.rs\"\npattern = \"TODO\"\nreason = \"\"\n",
        )
        .unwrap();
        assert!(check_forbidden_markers(&root).is_err());

        // Allowlist both markers with reasons.
        fs::write(
            root.join(ALLOWLIST_FILE),
            "[[allow]]\npath = \"tools/example/src/lib.rs\"\npattern = \"TODO\"\nreason = \"test reason\"\n\n[[allow]]\npath = \"tools/example/src/lib.rs\"\npattern = \"FIXME\"\nreason = \"test reason\"\n",
        )
        .unwrap();
        check_forbidden_markers(&root).unwrap();

        // A different file is still rejected.
        let other = root.join("tools/example/src/other.rs");
        fs::write(&other, "// coming soon\n").unwrap();
        assert!(check_forbidden_markers(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn perf_reports_not_measured_for_unset_values() {
        let unset = r#"
host_idle_pss_mib = ""
launcher_toggle_latency_ms = ""
tool_cold_start_ms = ""

[binary_sizes_bytes]
ittai-dashboard = ""
ittai-tools-core = ""

[install_size_bytes]
total = ""
"#;
        let lines = perf_lines(unset).unwrap();
        assert!(
            lines
                .iter()
                .any(|line| line == "host_idle_pss_mib: not measured")
        );
        assert!(
            lines
                .iter()
                .any(|line| line == "launcher_toggle_latency_ms: not measured")
        );
        assert!(
            lines
                .iter()
                .any(|line| line == "tool_cold_start_ms: not measured")
        );
        assert!(
            lines
                .iter()
                .any(|line| line == "binary_sizes_bytes.ittai-dashboard: not measured")
        );
        assert!(
            lines
                .iter()
                .any(|line| line == "install_size_bytes.total: not measured")
        );
        assert!(lines.iter().all(|line| line.ends_with("not measured")));

        let measured = "[binary_sizes_bytes]\nittai-dashboard = 123\n";
        let lines = perf_lines(measured).unwrap();
        assert_eq!(lines, vec!["binary_sizes_bytes.ittai-dashboard: 123"]);

        let workspace = fs::read_to_string(workspace_root().join(PERF_BUDGET_FILE)).unwrap();
        let lines = perf_lines(&workspace).unwrap();
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("binary_sizes_bytes.ittai-dashboard: "))
        );
        assert!(!lines.iter().any(|line| line.is_empty()));
    }
}
