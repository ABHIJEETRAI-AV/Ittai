//! Search benchmark for 500 and 5,000 tools.
//!
//! Run with: cargo run --release -p ittai-core --example search_bench

use std::collections::HashMap;
use std::time::Instant;

use ittai_core::search::{ToolUsage, search};
use ittai_core::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};

const ITERATIONS: usize = 200;
const QUERIES: [&str; 6] = ["merge", "pdf", "image compress", "convert", "mrege", "zzzz"];

fn synthetic_tools(count: usize) -> Vec<ToolSpec> {
    let verbs = [
        "Merge",
        "Split",
        "Compress",
        "Convert",
        "Scan",
        "Crop",
        "Rotate",
        "Resize",
        "Extract",
        "Archive",
        "Redact",
        "Sign",
        "Stamp",
        "Hash",
        "Translate",
        "Batch",
        "History",
        "Lock",
    ];
    let nouns = [
        "PDF", "Image", "Video", "Audio", "Text", "File", "Document", "Photo", "Clip", "Folder",
        "Table", "Note", "Code", "Color", "Font", "Page", "Sheet", "Record",
    ];
    let categories = ToolCategory::all();

    (0..count)
        .map(|index| {
            let verb = verbs[index % verbs.len()];
            let noun = nouns[(index / verbs.len()) % nouns.len()];
            let category = categories[index % categories.len()];
            let id = format!("{}-{}-{index}", verb.to_lowercase(), noun.to_lowercase());
            ToolSpec {
                id: id.clone(),
                name: format!("{verb} {noun}"),
                short_description: format!("{verb} {noun} files quickly and privately"),
                long_description: String::new(),
                category,
                keywords: vec![
                    verb.to_lowercase(),
                    noun.to_lowercase(),
                    format!("{verb}-{noun}"),
                ],
                icon: "star".into(),
                launch: LaunchTarget {
                    binary: "ittai-tools-core".into(),
                    args: vec!["run".into(), id],
                },
                file_types: vec![],
                quick_actions: vec![],
                capabilities: ToolCapabilities::default(),
                single_instance: false,
                origin: ToolOrigin::Builtin,
            }
        })
        .collect()
}

fn main() {
    for count in [500usize, 5_000] {
        let tools = synthetic_tools(count);
        let mut usage = HashMap::new();
        for tool in tools.iter().step_by(7) {
            usage.insert(
                tool.id.clone(),
                ToolUsage {
                    use_count: 3,
                    last_used_at: 1_700_000_000,
                },
            );
        }

        // Warm up the matcher and allocator before timing.
        for query in QUERIES {
            let _ = search(&tools, query, &usage, 1_700_000_000);
        }

        let mut total_hits = 0usize;
        let started = Instant::now();
        for _ in 0..ITERATIONS {
            for query in QUERIES {
                total_hits += search(&tools, query, &usage, 1_700_000_000).len();
            }
        }
        let elapsed = started.elapsed();
        let runs = ITERATIONS * QUERIES.len();
        println!(
            "{count:>5} tools: {runs} searches in {:.1} ms, {:.3} ms/search, {:.1} us/search, hits {total_hits}",
            elapsed.as_secs_f64() * 1000.0,
            elapsed.as_secs_f64() * 1000.0 / runs as f64,
            elapsed.as_secs_f64() * 1_000_000.0 / runs as f64,
        );
    }
}
