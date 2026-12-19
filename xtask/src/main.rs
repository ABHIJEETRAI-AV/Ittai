//! Workspace build tasks:
//! `cargo xtask index`, `feel`, `smoke`, `check` and `perf`.

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use ittai_core::index::{INDEX_VERSION, ToolIndex};
use ittai_core::tool::ToolSpec;

const ALLOWLIST_FILE: &str = "xtask/allowlist.toml";
const PERF_BUDGET_FILE: &str = "perf-budget.toml";
const SHIPPED_DIRS: &[&str] = &["apps", "crates", "tools", "scripts", "packaging"];
const FORBIDDEN_MARKERS: &[&str] = &["TODO", "FIXME", "unimplemented!", "todo!", "coming soon"];

const FEEL_VISIBLE_BUDGET_MS: u64 = 250;
const FEEL_TIMEOUT: Duration = Duration::from_secs(15);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = workspace_root();
    let result = match args.first().map(String::as_str) {
        Some("index") if args.len() == 1 => run_index(&root),
        Some("feel") if args.len() == 2 => run_feel(&root, Some(&args[1])),
        Some("feel") if args.len() == 1 => run_feel(&root, None),
        Some("smoke") if args.len() == 1 => run_smoke(&root),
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
  cargo xtask index                  Build ittai and write assets/index/tools.json
  cargo xtask feel <tool-id>|all     Run the feel gate on one tool or all tools
  cargo xtask smoke                  Launch every tool in light and dark and check content
  cargo xtask check                  Run fmt, clippy, tests, deny, markers and smoke
  cargo xtask perf                   Report performance budget values or \"not measured\""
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

fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string())
}

fn target_dir(root: &Path) -> Result<PathBuf, String> {
    let metadata = Command::new(cargo())
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(root)
        .output()
        .map_err(|error| format!("cannot run cargo metadata: {error}"))?;
    if !metadata.status.success() {
        return Err("cargo metadata failed".into());
    }
    let value: serde_json::Value = serde_json::from_slice(&metadata.stdout)
        .map_err(|error| format!("invalid cargo metadata: {error}"))?;
    value["target_directory"]
        .as_str()
        .map(PathBuf::from)
        .ok_or_else(|| "cargo metadata has no target_directory".into())
}

fn build_ittai(root: &Path) -> Result<PathBuf, String> {
    run_step(
        root,
        "build: cargo build -p ittai",
        &cargo(),
        &["build", "--package", "ittai"],
    )?;
    Ok(target_dir(root)?.join("debug").join("ittai"))
}

// ------------------------------------------------------------------ index --

struct IndexSummary {
    tools: usize,
    bytes: usize,
}

fn run_index(root: &Path) -> Result<(), String> {
    let binary = build_ittai(root)?;
    let output = Command::new(&binary)
        .arg("--print-spec")
        .current_dir(root)
        .output()
        .map_err(|error| format!("cannot run `ittai --print-spec`: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "`ittai --print-spec` failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let specs: Vec<ToolSpec> = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("`ittai --print-spec` returned invalid JSON: {error}"))?;
    if specs.is_empty() {
        return Err("`ittai --print-spec` returned no tools".into());
    }
    for spec in &specs {
        if spec.launch.binary != "ittai" {
            return Err(format!(
                "tool `{}` launches `{}`, but every tool must launch `ittai`",
                spec.id, spec.launch.binary
            ));
        }
        let expected = ["tool", spec.id.as_str()];
        if spec.launch.args.len() < 2
            || spec.launch.args[0] != expected[0]
            || spec.launch.args[1] != expected[1]
        {
            return Err(format!(
                "tool `{}` launch args must start with {:?}",
                spec.id, expected
            ));
        }
    }
    let summary = write_index(root, specs)?;
    println!(
        "indexed {} tool(s) -> assets/index/tools.json ({} bytes)",
        summary.tools, summary.bytes
    );
    Ok(())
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

// ------------------------------------------------------------------- feel --

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct FeelReport {
    visible_ms: Option<u64>,
    stalls: Vec<u64>,
    script_done: bool,
}

fn parse_feel_log(text: &str) -> FeelReport {
    let mut report = FeelReport::default();
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("ittai: window-visible ms=") {
            if let Ok(ms) = value.trim().parse::<u64>() {
                report.visible_ms = Some(ms);
            }
        } else if let Some(value) = line.strip_prefix("ittai: stall main-loop ms=") {
            if let Some(ms) = value
                .split_whitespace()
                .next()
                .and_then(|first| first.parse::<u64>().ok())
            {
                report.stalls.push(ms);
            }
        } else if line.trim() == "ittai: feel-script done" {
            report.script_done = true;
        }
    }
    report
}

/// Pass when the window becomes visible in budget, no stall is logged and the
/// scripted interaction ran to completion.
fn feel_verdict(report: &FeelReport) -> Result<(), String> {
    let visible_ms = report
        .visible_ms
        .ok_or_else(|| "no `window-visible ms=` log line".to_string())?;
    if visible_ms > FEEL_VISIBLE_BUDGET_MS {
        return Err(format!(
            "window visible after {visible_ms} ms (budget {FEEL_VISIBLE_BUDGET_MS} ms)"
        ));
    }
    if !report.stalls.is_empty() {
        let list: Vec<String> = report.stalls.iter().map(u64::to_string).collect();
        return Err(format!(
            "{} main-loop stall(s) over 50 ms: {} ms",
            report.stalls.len(),
            list.join(", ")
        ));
    }
    if !report.script_done {
        return Err("feel script did not finish".into());
    }
    Ok(())
}

fn run_one_feel(binary: &Path, root: &Path, spec: &ToolSpec) -> Result<FeelReport, String> {
    let log_path =
        std::env::temp_dir().join(format!("ittai-feel-{}-{}.log", std::process::id(), spec.id));
    let log_file = fs::File::create(&log_path)
        .map_err(|error| format!("cannot create {}: {error}", log_path.display()))?;
    let log_err = log_file
        .try_clone()
        .map_err(|error| format!("cannot clone log file: {error}"))?;
    let args = [
        vec!["tool".to_string(), spec.id.clone()],
        spec.launch.args[2..].to_vec(),
    ]
    .concat();
    let mut child = Command::new(binary)
        .args(&args)
        .current_dir(root)
        .env("ITTAI_LOG", "debug")
        .env("ITTAI_FEEL", "1")
        .env("GSK_RENDERER", "cairo")
        .env_remove("ITTAI_OPEN_PAGE")
        .env_remove("ITTAI_LAUNCHER_MODE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_err))
        .spawn()
        .map_err(|error| format!("cannot start `ittai {}`: {error}", args.join(" ")))?;

    let started = Instant::now();
    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if started.elapsed() > FEEL_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = fs::remove_file(&log_path);
                return Err(format!(
                    "cannot wait for `ittai {}`: {error}",
                    args.join(" ")
                ));
            }
        }
    }
    let text = fs::read_to_string(&log_path).unwrap_or_default();
    let _ = fs::remove_file(&log_path);
    let report = parse_feel_log(&text);
    if timed_out {
        return Err(format!(
            "timed out after {} s (the window did not exit from the feel script)",
            FEEL_TIMEOUT.as_secs()
        ));
    }
    feel_verdict(&report)?;
    Ok(report)
}

fn run_feel(root: &Path, target: Option<&str>) -> Result<(), String> {
    let binary = build_ittai(root)?;
    let index_text = fs::read_to_string(root.join("assets/index/tools.json"))
        .map_err(|error| format!("cannot read assets/index/tools.json: {error}"))?;
    let index = ToolIndex::from_json(&index_text)
        .map_err(|error| format!("invalid assets/index/tools.json: {error}"))?;
    let specs: Vec<ToolSpec> = match target {
        None | Some("all") => index.tools.clone(),
        Some(id) => {
            let found: Vec<ToolSpec> = index
                .tools
                .iter()
                .filter(|spec| spec.id == id)
                .cloned()
                .collect();
            if found.is_empty() {
                return Err(format!("tool `{id}` is not in assets/index/tools.json"));
            }
            found
        }
    };
    println!(
        "feel gate: renderer cairo, visible budget <= {FEEL_VISIBLE_BUDGET_MS} ms, zero main-loop stalls > 50 ms"
    );
    println!("| Tool id | Window visible ms | Stalls | Result |");
    println!("|---|---|---|---|");
    let mut failures = Vec::new();
    for spec in &specs {
        match run_one_feel(&binary, root, spec) {
            Ok(report) => {
                println!(
                    "| {} | {} | {} | pass |",
                    spec.id,
                    report.visible_ms.unwrap_or(0),
                    report.stalls.len()
                );
            }
            Err(error) => {
                println!("| {} | - | - | fail: {} |", spec.id, error);
                failures.push(format!("{}: {error}", spec.id));
            }
        }
    }
    if failures.is_empty() {
        println!("feel: all {} tool(s) passed", specs.len());
        Ok(())
    } else {
        Err(format!(
            "feel gate failed for {} tool(s):\n{}",
            failures.len(),
            failures.join("\n")
        ))
    }
}

// ------------------------------------------------------------------ smoke --

struct XvfbServer {
    child: Child,
}

impl Drop for XvfbServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start_display() -> Result<(String, Option<XvfbServer>), String> {
    if let Ok(display) = std::env::var("ITTAI_SMOKE_DISPLAY")
        && !display.trim().is_empty()
    {
        return Ok((display, None));
    }
    if which("Xvfb") {
        let mut number = 97;
        loop {
            let lock = PathBuf::from(format!("/tmp/.X{number}-lock"));
            let socket = PathBuf::from(format!("/tmp/.X11-unix/X{number}"));
            if !lock.exists() && !socket.exists() {
                break;
            }
            number += 1;
        }
        let display = format!(":{number}");
        let child = Command::new("Xvfb")
            .args([
                display.as_str(),
                "-screen",
                "0",
                "1600x1200x24",
                "-nolisten",
                "tcp",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| format!("cannot start Xvfb: {error}"))?;
        let socket = PathBuf::from(format!("/tmp/.X11-unix/X{number}"));
        let started = Instant::now();
        while !socket.exists() {
            if started.elapsed() > Duration::from_secs(5) {
                return Err("Xvfb did not create its display socket".into());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        return Ok((display, Some(XvfbServer { child })));
    }
    if let Ok(display) = std::env::var("DISPLAY")
        && !display.trim().is_empty()
    {
        eprintln!("smoke: Xvfb not found, using the current DISPLAY ({display})");
        return Ok((display, None));
    }
    Err("Xvfb not found; install it with `sudo apt install xvfb`".into())
}

fn which(program: &str) -> bool {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
        .unwrap_or(false)
}

struct SmokeImage {
    unique_colors: usize,
    variance: f64,
}

/// Decode a PNG screenshot and measure the content area below the header.
fn analyze_screenshot(path: &Path) -> Result<SmokeImage, String> {
    let file =
        fs::File::open(path).map_err(|error| format!("cannot open {}: {error}", path.display()))?;
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder
        .read_info()
        .map_err(|error| format!("cannot read PNG {}: {error}", path.display()))?;
    let mut buffer = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let frame = reader
        .next_frame(&mut buffer)
        .map_err(|error| format!("cannot decode PNG {}: {error}", path.display()))?;
    let width = frame.width as usize;
    let height = frame.height as usize;
    if width == 0 || height == 0 {
        return Err(format!("{} is empty", path.display()));
    }
    let data = &buffer[..frame.buffer_size()];
    let rgb = |index: usize| -> [u8; 3] {
        match frame.color_type {
            png::ColorType::Rgb => [data[index * 3], data[index * 3 + 1], data[index * 3 + 2]],
            png::ColorType::Rgba => [data[index * 4], data[index * 4 + 1], data[index * 4 + 2]],
            png::ColorType::Grayscale => [data[index], data[index], data[index]],
            png::ColorType::GrayscaleAlpha => {
                let value = data[index * 2];
                [value, value, value]
            }
            png::ColorType::Indexed => [0, 0, 0],
        }
    };
    if frame.color_type == png::ColorType::Indexed {
        return Err(format!(
            "{} uses an indexed PNG color table",
            path.display()
        ));
    }
    let margin_x = (width / 20).clamp(8, 32);
    let top = (height / 3).min(60);
    let margin_bottom = (height / 30).clamp(8, 24);
    if width <= margin_x * 2 || height <= top + margin_bottom {
        return Err(format!("{} is too small to analyze", path.display()));
    }
    let mut colors = HashSet::new();
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut count = 0usize;
    for y in top..(height - margin_bottom) {
        for x in margin_x..(width - margin_x) {
            let [r, g, b] = rgb(y * width + x);
            colors.insert(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b));
            let luma = f64::from(r) * 0.2126 + f64::from(g) * 0.7152 + f64::from(b) * 0.0722;
            sum += luma;
            sum_sq += luma * luma;
            count += 1;
        }
    }
    let mean = if count > 0 { sum / count as f64 } else { 0.0 };
    let variance = if count > 0 {
        (sum_sq / count as f64 - mean * mean).max(0.0)
    } else {
        0.0
    };
    Ok(SmokeImage {
        unique_colors: colors.len(),
        variance,
    })
}

fn parse_visible_content(stdout: &str) -> Option<usize> {
    stdout.lines().find_map(|line| {
        if !line.starts_with("ittai: dump-widgets") {
            return None;
        }
        line.split_whitespace().find_map(|part| {
            part.strip_prefix("visible_content=")
                .and_then(|value| value.parse::<usize>().ok())
        })
    })
}

fn run_one_smoke(
    binary: &Path,
    root: &Path,
    display: &str,
    spec: &ToolSpec,
    theme: &str,
) -> Result<(usize, SmokeImage), String> {
    let base = std::env::temp_dir().join(format!(
        "ittai-smoke-{}-{}-{theme}",
        std::process::id(),
        spec.id
    ));
    let _ = fs::remove_dir_all(&base);
    let config = base.join("config");
    let data = base.join("data");
    let state = base.join("state");
    let cache = base.join("cache");
    let settings_dir = config.join("ittai");
    fs::create_dir_all(&settings_dir)
        .map_err(|error| format!("cannot create {}: {error}", settings_dir.display()))?;
    fs::write(
        settings_dir.join("settings.toml"),
        format!("theme = \"{theme}\"\n"),
    )
    .map_err(|error| format!("cannot write settings.toml: {error}"))?;
    let shot = root
        .join("docs/screenshots")
        .join(format!("tool-{}-{theme}.png", spec.id));
    if let Some(parent) = shot.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let _ = fs::remove_file(&shot);

    let stdout_path = base.join("stdout.log");
    let stderr_path = base.join("stderr.log");
    let stdout_file = fs::File::create(&stdout_path)
        .map_err(|error| format!("cannot create {}: {error}", stdout_path.display()))?;
    let stderr_file = fs::File::create(&stderr_path)
        .map_err(|error| format!("cannot create {}: {error}", stderr_path.display()))?;
    let mut args = vec!["tool".to_string(), spec.id.clone()];
    args.extend(spec.launch.args[2..].to_vec());
    args.push("--dump-widgets".to_string());
    let mut child = Command::new(binary)
        .args(&args)
        .current_dir(root)
        .env("DISPLAY", display)
        .env("GDK_BACKEND", "x11")
        .env("GSK_RENDERER", "cairo")
        .env("ITTAI_LOG", "debug")
        .env("ITTAI_SMOKE_SHOT", &shot)
        .env("XDG_CONFIG_HOME", &config)
        .env("XDG_DATA_HOME", &data)
        .env("XDG_STATE_HOME", &state)
        .env("XDG_CACHE_HOME", &cache)
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("ITTAI_FEEL")
        .env_remove("ITTAI_OPEN_PAGE")
        .env_remove("ITTAI_LAUNCHER_MODE")
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .map_err(|error| format!("cannot start `ittai {}`: {error}", args.join(" ")))?;
    let started = Instant::now();
    let mut timed_out = false;
    let mut status = None;
    loop {
        match child.try_wait() {
            Ok(Some(exit)) => {
                status = Some(exit);
                break;
            }
            Ok(None) => {
                if started.elapsed() > FEEL_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => {
                let _ = fs::remove_dir_all(&base);
                return Err(format!(
                    "cannot wait for `ittai {}`: {error}",
                    args.join(" ")
                ));
            }
        }
    }
    let stdout = fs::read_to_string(&stdout_path).unwrap_or_default();
    let stderr = fs::read_to_string(&stderr_path).unwrap_or_default();
    let result = (|| -> Result<(usize, SmokeImage), String> {
        if timed_out {
            return Err(format!("timed out after {} s", FEEL_TIMEOUT.as_secs()));
        }
        if let Some(status) = status
            && !status.success()
        {
            return Err(format!(
                "exit status {} (stderr: {})",
                status.code().unwrap_or(1),
                stderr.trim().replace('\n', " | ")
            ));
        }
        let visible_content = parse_visible_content(&stdout)
            .ok_or_else(|| "no `ittai: dump-widgets` output".to_string())?;
        if visible_content < 5 {
            return Err(format!("only {visible_content} visible content widget(s)"));
        }
        if stderr.contains("CRITICAL") || stderr.contains("Gtk-CRITICAL") {
            return Err(format!(
                "GTK critical: {}",
                stderr.trim().replace('\n', " | ")
            ));
        }
        if !shot.exists() {
            return Err(format!("missing screenshot {}", shot.display()));
        }
        let image = analyze_screenshot(&shot)?;
        if image.unique_colors < 2 || image.variance <= 0.01 {
            return Err(format!(
                "content area is a flat color (unique colors {}, variance {:.2})",
                image.unique_colors, image.variance
            ));
        }
        Ok((visible_content, image))
    })();
    let _ = fs::remove_dir_all(&base);
    result
}

fn run_smoke(root: &Path) -> Result<(), String> {
    let binary = build_ittai(root)?;
    let index_text = fs::read_to_string(root.join("assets/index/tools.json"))
        .map_err(|error| format!("cannot read assets/index/tools.json: {error}"))?;
    let index = ToolIndex::from_json(&index_text)
        .map_err(|error| format!("invalid assets/index/tools.json: {error}"))?;
    let (display, _server) = start_display()?;
    println!(
        "smoke: display {display}, renderer cairo, themes light and dark, screenshots in docs/screenshots"
    );
    println!(
        "| Tool id | Theme | Visible content widgets | Content variance | Screenshot | Result |"
    );
    println!("|---|---|---|---|---|---|");
    let mut failures = Vec::new();
    for spec in &index.tools {
        for theme in ["light", "dark"] {
            let shot = format!("docs/screenshots/tool-{}-{theme}.png", spec.id);
            match run_one_smoke(&binary, root, &display, spec, theme) {
                Ok((visible_content, image)) => {
                    println!(
                        "| {} | {theme} | {visible_content} | {:.2} | {shot} | pass |",
                        spec.id, image.variance
                    );
                }
                Err(error) => {
                    println!("| {} | {theme} | - | - | {shot} | fail: {error} |", spec.id);
                    failures.push(format!("{} ({theme}): {error}", spec.id));
                }
            }
        }
    }
    if failures.is_empty() {
        println!(
            "smoke: all {} tool(s) passed in light and dark",
            index.tools.len()
        );
        Ok(())
    } else {
        Err(format!(
            "smoke failed for {} case(s):\n{}",
            failures.len(),
            failures.join("\n")
        ))
    }
}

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
    let cargo = cargo();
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
    run_step(
        root,
        "smoke: cargo xtask smoke",
        &cargo,
        &["xtask", "smoke"],
    )?;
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
    let _ = std::io::stdout().flush();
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
        fs::write(root.join(ALLOWLIST_FILE), "# no entries\n").unwrap();
        root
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
                binary: "ittai".into(),
                args: vec!["tool".into(), id.into()],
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
    fn feel_log_parser_reads_visible_stalls_and_done() {
        let log =
            "ittai: window-visible ms=81\nittai: stall main-loop ms=64\nittai: feel-script done\n";
        let report = parse_feel_log(log);
        assert_eq!(report.visible_ms, Some(81));
        assert_eq!(report.stalls, vec![64]);
        assert!(report.script_done);
        assert!(feel_verdict(&report).is_err());

        let fast = parse_feel_log("ittai: window-visible ms=120\nittai: feel-script done\n");
        assert!(feel_verdict(&fast).is_ok());

        let slow = parse_feel_log("ittai: window-visible ms=251\nittai: feel-script done\n");
        assert!(feel_verdict(&slow).is_err());

        let missing_done = parse_feel_log("ittai: window-visible ms=100\n");
        assert!(feel_verdict(&missing_done).is_err());

        let empty = parse_feel_log("");
        assert!(feel_verdict(&empty).is_err());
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
daemon_idle_pss_mib = ""
launcher_toggle_latency_ms = ""
tool_cold_start_ms = ""

[binary_sizes_bytes]
ittai = ""

[install_size_bytes]
total = ""
"#;
        let lines = perf_lines(unset).unwrap();
        assert!(
            lines
                .iter()
                .any(|line| line == "daemon_idle_pss_mib: not measured")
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
                .any(|line| line == "binary_sizes_bytes.ittai: not measured")
        );
        assert!(
            lines
                .iter()
                .any(|line| line == "install_size_bytes.total: not measured")
        );
        assert!(lines.iter().all(|line| line.ends_with("not measured")));

        let measured = "[binary_sizes_bytes]\nittai = 123\n";
        let lines = perf_lines(measured).unwrap();
        assert_eq!(lines, vec!["binary_sizes_bytes.ittai: 123"]);

        let workspace = fs::read_to_string(workspace_root().join(PERF_BUDGET_FILE)).unwrap();
        let lines = perf_lines(&workspace).unwrap();
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("binary_sizes_bytes.ittai: "))
        );
        assert!(!lines.iter().any(|line| line.is_empty()));
    }
}
