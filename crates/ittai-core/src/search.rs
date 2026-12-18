//! Fuzzy tool search with small-typo fallback and frecency tie-breaking.

use std::cmp::Reverse;
use std::collections::HashMap;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde::{Deserialize, Serialize};

use crate::tool::ToolSpec;

/// Usage counters for one tool, used for frecency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ToolUsage {
    /// Number of times the tool was launched.
    pub use_count: u64,
    /// Unix timestamp of the last launch.
    pub last_used_at: u64,
}

impl ToolUsage {
    /// Frecency score. More launches and recent launches score higher.
    ///
    /// The score halves every 7 days since the last launch. Values are scaled
    /// by 1,000,000 and truncated to integers for stable sorting.
    pub fn frecency(&self, now_unix: u64) -> u64 {
        if self.use_count == 0 {
            return 0;
        }
        let age_secs = now_unix.saturating_sub(self.last_used_at);
        let half_life_secs = 7.0 * 24.0 * 60.0 * 60.0;
        let decay = 0.5_f64.powf(age_secs as f64 / half_life_secs);
        (self.use_count as f64 * decay * 1_000_000.0) as u64
    }
}

/// One ranked search result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit<'a> {
    /// The matched tool.
    pub tool: &'a ToolSpec,
    /// Match quality. Higher is better.
    pub quality: u32,
    /// Frecency score used as the tie-breaker.
    pub frecency: u64,
}

/// Match quality tiers. A stronger field wins, then the matcher score.
const NAME_TIER: u32 = 4_000_000;
const KEYWORD_TIER: u32 = 3_000_000;
const CATEGORY_TIER: u32 = 2_000_000;
const DESCRIPTION_TIER: u32 = 1_000_000;
const TYPO_NAME_TIER: u32 = 3_500_000;
const TYPO_KEYWORD_TIER: u32 = 2_500_000;
const TYPO_CATEGORY_TIER: u32 = 1_500_000;

/// Search tools by match quality, then by frecency.
///
/// An empty query returns every tool ordered by frecency. The function is
/// synchronous and uses one reusable matcher, so callers can run it on small
/// or large indexes without extra setup.
pub fn search<'a>(
    tools: &'a [ToolSpec],
    query: &str,
    usage: &HashMap<String, ToolUsage>,
    now_unix: u64,
) -> Vec<SearchHit<'a>> {
    let query = query.trim();
    let mut matcher = Matcher::new(Config::DEFAULT);
    let pattern = if query.is_empty() {
        None
    } else {
        Some(Pattern::parse(
            query,
            CaseMatching::Ignore,
            Normalization::Smart,
        ))
    };
    let typo = typo_info(query);

    let mut hits = Vec::new();
    for tool in tools {
        let quality = match &pattern {
            None => 0,
            Some(pattern) => {
                let mut quality = fuzzy_quality(tool, pattern, &mut matcher);
                if quality == 0 {
                    quality = typo_quality(tool, typo.as_ref());
                }
                if quality == 0 {
                    continue;
                }
                quality
            }
        };
        let frecency = usage
            .get(&tool.id)
            .map_or(0, |stats| stats.frecency(now_unix));
        hits.push(SearchHit {
            tool,
            quality,
            frecency,
        });
    }

    hits.sort_by_cached_key(|hit| {
        (
            Reverse(hit.quality),
            Reverse(hit.frecency),
            hit.tool.name.to_lowercase(),
            hit.tool.id.clone(),
        )
    });
    hits
}

fn fuzzy_quality(tool: &ToolSpec, pattern: &Pattern, matcher: &mut Matcher) -> u32 {
    let mut best = 0;
    let mut buf = Vec::new();

    let score = |text: &str, buf: &mut Vec<char>, matcher: &mut Matcher| -> Option<u32> {
        pattern.score(Utf32Str::new(text, buf), matcher)
    };

    let slug = tool.id.replace('-', " ");
    for text in [tool.name.as_str(), slug.as_str()] {
        if let Some(value) = score(text, &mut buf, matcher) {
            best = best.max(NAME_TIER + value);
        }
    }

    if !tool.keywords.is_empty() {
        let joined = tool.keywords.join(" ");
        if let Some(value) = score(&joined, &mut buf, matcher) {
            best = best.max(KEYWORD_TIER + value);
        }
    }

    if let Some(value) = score(tool.category.label(), &mut buf, matcher) {
        best = best.max(CATEGORY_TIER + value);
    }

    if let Some(value) = score(&tool.short_description, &mut buf, matcher) {
        best = best.max(DESCRIPTION_TIER + value);
    }

    if !tool.long_description.is_empty()
        && let Some(value) = score(&tool.long_description, &mut buf, matcher)
    {
        best = best.max(DESCRIPTION_TIER.saturating_sub(100_000) + value);
    }

    best
}

struct TypoInfo {
    token: String,
    max_distance: usize,
}

fn typo_info(query: &str) -> Option<TypoInfo> {
    let tokens = tokens(query);
    if tokens.len() != 1 {
        return None;
    }
    let token = tokens.into_iter().next()?;
    let len = token.chars().count();
    let max_distance = if len >= 6 {
        2
    } else if len >= 3 {
        1
    } else {
        return None;
    };
    Some(TypoInfo {
        token,
        max_distance,
    })
}

fn typo_quality(tool: &ToolSpec, typo: Option<&TypoInfo>) -> u32 {
    let Some(typo) = typo else {
        return 0;
    };
    let mut best = 0;

    let check = |text: &str, tier: u32, best: &mut u32| {
        for candidate in tokens(text) {
            let distance = damerau_levenshtein(&typo.token, &candidate);
            if distance <= typo.max_distance {
                let penalty = distance as u32 * 100_000;
                *best = (*best).max(tier.saturating_sub(penalty));
            }
        }
    };

    check(&tool.name, TYPO_NAME_TIER, &mut best);
    check(&tool.id, TYPO_NAME_TIER, &mut best);
    check(&tool.keywords.join(" "), TYPO_KEYWORD_TIER, &mut best);
    check(tool.category.label(), TYPO_CATEGORY_TIER, &mut best);
    best
}

fn tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Optimal string alignment distance (Damerau-Levenshtein with adjacent swaps).
fn damerau_levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let rows = a.len() + 1;
    let cols = b.len() + 1;
    let mut dp = vec![vec![0usize; cols]; rows];

    for (i, row) in dp.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in dp[0].iter_mut().enumerate() {
        *cell = j;
    }

    for i in 1..rows {
        for j in 1..cols {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut value = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                value = value.min(dp[i - 2][j - 2] + 1);
            }
            dp[i][j] = value;
        }
    }
    dp[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::{LaunchTarget, ToolCapabilities, ToolCategory, ToolOrigin, ToolSpec};

    fn tool(
        id: &str,
        name: &str,
        description: &str,
        category: ToolCategory,
        keywords: &[&str],
    ) -> ToolSpec {
        ToolSpec {
            id: id.into(),
            name: name.into(),
            short_description: description.into(),
            long_description: String::new(),
            category,
            keywords: keywords.iter().map(|k| (*k).to_string()).collect(),
            icon: "star".into(),
            launch: LaunchTarget {
                binary: "ittai-tools-core".into(),
                args: vec!["run".into(), id.into()],
            },
            file_types: vec![],
            quick_actions: vec![],
            capabilities: ToolCapabilities::default(),
            single_instance: false,
            origin: ToolOrigin::Builtin,
        }
    }

    fn sample_tools() -> Vec<ToolSpec> {
        vec![
            tool(
                "pdf-merge",
                "PDF Merge",
                "Merge PDF files into one document",
                ToolCategory::Documents,
                &["combine", "join"],
            ),
            tool(
                "image-compress",
                "Image Compress",
                "Shrink image files",
                ToolCategory::Images,
                &["resize", "optimize"],
            ),
            tool(
                "about",
                "About ittai",
                "Version, license and credits",
                ToolCategory::System,
                &["version", "license"],
            ),
        ]
    }

    #[test]
    fn finds_by_name_keyword_and_category() {
        let tools = sample_tools();
        let usage = HashMap::new();

        let hits = search(&tools, "merge", &usage, 0);
        assert_eq!(hits[0].tool.id, "pdf-merge");

        let hits = search(&tools, "join", &usage, 0);
        assert_eq!(hits[0].tool.id, "pdf-merge");

        let hits = search(&tools, "images", &usage, 0);
        assert_eq!(hits[0].tool.id, "image-compress");

        let hits = search(&tools, "license", &usage, 0);
        assert_eq!(hits[0].tool.id, "about");

        assert!(search(&tools, "zzzzzz", &usage, 0).is_empty());
    }

    #[test]
    fn handles_small_typos() {
        let tools = sample_tools();
        let usage = HashMap::new();

        // Adjacent swap.
        let hits = search(&tools, "mrege", &usage, 0);
        assert_eq!(hits[0].tool.id, "pdf-merge");

        // Substitution.
        let hits = search(&tools, "comprses", &usage, 0);
        assert_eq!(hits[0].tool.id, "image-compress");

        // Two edits on a long word.
        let hits = search(&tools, "abotu", &usage, 0);
        assert_eq!(hits[0].tool.id, "about");

        // Too short or too far away.
        assert!(search(&tools, "x", &usage, 0).is_empty());
        assert!(search(&tools, "zzzzzz", &usage, 0).is_empty());
    }

    #[test]
    fn match_quality_beats_frecency() {
        let tools = sample_tools();
        let mut usage = HashMap::new();
        usage.insert(
            "pdf-merge".to_string(),
            ToolUsage {
                use_count: 500,
                last_used_at: 1_000,
            },
        );
        let hits = search(&tools, "about", &usage, 1_000);
        assert_eq!(hits[0].tool.id, "about");
    }

    #[test]
    fn equal_quality_uses_frecency() {
        let tools = vec![
            tool("alpha", "Alpha", "First", ToolCategory::Files, &["convert"]),
            tool("beta", "Beta", "Second", ToolCategory::Files, &["convert"]),
        ];
        let mut usage = HashMap::new();
        usage.insert(
            "beta".to_string(),
            ToolUsage {
                use_count: 4,
                last_used_at: 10_000,
            },
        );
        usage.insert(
            "alpha".to_string(),
            ToolUsage {
                use_count: 1,
                last_used_at: 10_000,
            },
        );
        let hits = search(&tools, "convert", &usage, 10_000);
        assert_eq!(hits[0].quality, hits[1].quality);
        assert_eq!(hits[0].tool.id, "beta");

        let hits = search(&tools, "convert", &HashMap::new(), 10_000);
        assert_eq!(hits[0].tool.id, "alpha");
    }

    #[test]
    fn empty_query_orders_by_frecency() {
        let tools = sample_tools();
        let mut usage = HashMap::new();
        usage.insert(
            "about".to_string(),
            ToolUsage {
                use_count: 3,
                last_used_at: 50_000,
            },
        );
        let hits = search(&tools, "   ", &usage, 50_000);
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].tool.id, "about");
    }

    #[test]
    fn frecency_decays_with_age() {
        let recent = ToolUsage {
            use_count: 4,
            last_used_at: 100_000,
        };
        let old = ToolUsage {
            use_count: 4,
            last_used_at: 0,
        };
        assert!(recent.frecency(100_000) > old.frecency(100_000));
        assert_eq!(ToolUsage::default().frecency(100_000), 0);

        let rare = ToolUsage {
            use_count: 1,
            last_used_at: 100_000,
        };
        assert!(recent.frecency(100_000) > rare.frecency(100_000));
    }

    #[test]
    fn damerau_distance_handles_transpositions() {
        assert_eq!(damerau_levenshtein("merge", "merge"), 0);
        assert_eq!(damerau_levenshtein("merge", "mrege"), 1);
        assert_eq!(damerau_levenshtein("compress", "comprses"), 1);
        assert_eq!(damerau_levenshtein("compress", "komprese"), 2);
    }
}
