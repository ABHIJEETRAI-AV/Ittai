//! Result providers for the launcher.
//!
//! A provider must answer quickly. A query that takes longer than 5 ms returns
//! nothing. Recency ranking for slow sources belongs in the launcher, not in a
//! blocking provider; slow sources must cache results and refresh them
//! asynchronously. The tool index is the first provider.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::i18n::tr;
use crate::index::{IndexError, ToolIndex};
use crate::search::{ToolUsage, search};
use crate::tool::ToolOrigin;

/// Maximum time a provider may spend on one query.
pub const PROVIDER_BUDGET: Duration = Duration::from_millis(5);

/// One action offered on a launcher result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherAction {
    /// Stable action id, unique inside the result.
    pub id: String,
    /// Label shown for the action.
    pub label: String,
    /// Extra arguments appended to the tool launch command.
    #[serde(default)]
    pub arguments: Vec<String>,
}

/// Group a launcher result belongs to. Results are shown grouped in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ResultGroup {
    /// Built-in and plugin tools.
    #[default]
    Tools,
    /// Desktop applications and their actions.
    Apps,
    /// Desktop settings panels and ittai settings.
    Settings,
    /// Indexed files and folders.
    Files,
    /// Instant answers and system actions.
    Answers,
}

impl ResultGroup {
    /// Stable lower-case group name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tools => "tools",
            Self::Apps => "apps",
            Self::Settings => "settings",
            Self::Files => "files",
            Self::Answers => "answers",
        }
    }

    /// Group heading shown in the launcher.
    pub fn label(self) -> &'static str {
        match self {
            Self::Tools => "Tools",
            Self::Apps => "Apps",
            Self::Settings => "Settings",
            Self::Files => "Files",
            Self::Answers => "Answers",
        }
    }
}

/// One launcher result shown in the search list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherResult {
    /// Result group.
    #[serde(default)]
    pub group: ResultGroup,
    /// Stable tool or item id.
    pub id: String,
    /// Main line shown in the list.
    pub title: String,
    /// Secondary line shown under the title.
    pub subtitle: String,
    /// Glyph name from the ittai glyph set.
    pub icon: String,
    /// Badge that names where the result comes from.
    pub origin_badge: String,
    /// Action run when the result is activated.
    pub primary_action: LauncherAction,
    /// Extra actions offered for this result.
    #[serde(default)]
    pub quick_actions: Vec<LauncherAction>,
    /// Match score. Higher ranks first.
    pub score: u32,
}

/// A launcher result source.
///
/// Rule: a provider answers within [`PROVIDER_BUDGET`] or returns nothing.
/// Slow sources must cache their results and update the cache asynchronously.
pub trait ResultProvider {
    /// Query with text and limit. Return an empty list when the answer cannot
    /// be produced within the provider budget.
    fn query(&self, text: &str, limit: usize) -> Vec<LauncherResult>;
}

/// Run a provider query under the shared 5 ms budget.
///
/// Returns nothing when the provider overruns the budget or `limit` is zero.
/// Results are truncated to `limit`.
pub fn query_within_budget(
    provider: &dyn ResultProvider,
    text: &str,
    limit: usize,
) -> Vec<LauncherResult> {
    if limit == 0 {
        return Vec::new();
    }
    let started = Instant::now();
    let mut results = provider.query(text, limit);
    if started.elapsed() > PROVIDER_BUDGET {
        return Vec::new();
    }
    results.truncate(limit);
    results
}

/// The tool index as a launcher result provider.
#[derive(Debug, Clone)]
pub struct ToolIndexProvider {
    index: ToolIndex,
    usage: HashMap<String, ToolUsage>,
    now_unix: u64,
}

impl ToolIndexProvider {
    /// Build a provider from an index, usage counters and the current Unix time.
    pub fn new(index: ToolIndex, usage: HashMap<String, ToolUsage>, now_unix: u64) -> Self {
        Self {
            index,
            usage,
            now_unix,
        }
    }

    /// Build a provider from the index embedded in the binary.
    pub fn from_embedded(
        usage: HashMap<String, ToolUsage>,
        now_unix: u64,
    ) -> Result<Self, IndexError> {
        Ok(Self::new(ToolIndex::embedded()?, usage, now_unix))
    }

    /// Replace the cached usage counters. Callers can refresh these off the
    /// GTK main thread and swap them in.
    pub fn update_usage(&mut self, usage: HashMap<String, ToolUsage>, now_unix: u64) {
        self.usage = usage;
        self.now_unix = now_unix;
    }

    /// The wrapped index.
    pub fn index(&self) -> &ToolIndex {
        &self.index
    }
}

impl ResultProvider for ToolIndexProvider {
    fn query(&self, text: &str, limit: usize) -> Vec<LauncherResult> {
        if limit == 0 {
            return Vec::new();
        }
        search(&self.index.tools, text, &self.usage, self.now_unix)
            .into_iter()
            .take(limit)
            .map(|hit| {
                let spec = hit.tool;
                LauncherResult {
                    group: ResultGroup::Tools,
                    id: spec.id.clone(),
                    title: spec.name.clone(),
                    subtitle: spec.short_description.clone(),
                    icon: spec.icon.clone(),
                    origin_badge: match spec.origin {
                        ToolOrigin::Builtin => tr("Built-in"),
                        ToolOrigin::Plugin => tr("Plugin"),
                    },
                    primary_action: LauncherAction {
                        id: "open".into(),
                        label: tr("Open"),
                        arguments: Vec::new(),
                    },
                    quick_actions: spec
                        .quick_actions
                        .iter()
                        .map(|action| LauncherAction {
                            id: action.id.clone(),
                            label: action.label.clone(),
                            arguments: action.arguments.clone(),
                        })
                        .collect(),
                    score: hit.quality,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::INDEX_VERSION;
    use crate::tool::{LaunchTarget, QuickAction, ToolCapabilities, ToolCategory, ToolSpec};
    use std::thread;
    use std::time::Duration;

    fn tool(id: &str, name: &str, origin: ToolOrigin) -> ToolSpec {
        ToolSpec {
            id: id.into(),
            name: name.into(),
            short_description: format!("{name} description"),
            long_description: String::new(),
            category: ToolCategory::System,
            keywords: vec![],
            icon: "star".into(),
            launch: LaunchTarget {
                binary: "ittai".into(),
                args: vec!["run".into(), id.into()],
            },
            file_types: vec![],
            quick_actions: vec![QuickAction {
                id: "fast".into(),
                label: "Fast mode".into(),
                arguments: vec!["--fast".into()],
            }],
            capabilities: ToolCapabilities::default(),
            single_instance: false,
            origin,
        }
    }

    fn provider() -> ToolIndexProvider {
        let index = ToolIndex {
            version: INDEX_VERSION,
            tools: vec![
                tool("alpha", "Alpha Tool", ToolOrigin::Builtin),
                tool("plugin-beta", "Beta Plugin", ToolOrigin::Plugin),
            ],
        };
        let mut usage = HashMap::new();
        usage.insert(
            "alpha".to_string(),
            ToolUsage {
                use_count: 2,
                last_used_at: 1_000,
            },
        );
        ToolIndexProvider::new(index, usage, 1_000)
    }

    #[test]
    fn tool_index_provider_maps_result_fields() {
        let provider = provider();
        let results = query_within_budget(&provider, "alpha", 5);
        assert_eq!(results.len(), 1);
        let result = &results[0];
        assert_eq!(result.id, "alpha");
        assert_eq!(result.title, "Alpha Tool");
        assert_eq!(result.subtitle, "Alpha Tool description");
        assert_eq!(result.icon, "star");
        assert_eq!(result.origin_badge, "Built-in");
        assert_eq!(result.primary_action.id, "open");
        assert_eq!(result.primary_action.arguments, Vec::<String>::new());
        assert_eq!(result.quick_actions.len(), 1);
        assert_eq!(result.quick_actions[0].id, "fast");
        assert_eq!(result.quick_actions[0].arguments, vec!["--fast"]);
        assert!(result.score > 0);

        let plugin = provider.query("beta", 5);
        assert_eq!(plugin[0].id, "plugin-beta");
        assert_eq!(plugin[0].origin_badge, "Plugin");
    }

    #[test]
    fn tool_index_provider_respects_limit_and_frecency() {
        let provider = provider();
        let all = query_within_budget(&provider, "", 10);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, "alpha");

        assert_eq!(provider.query("", 1).len(), 1);
        assert!(provider.query("", 0).is_empty());
        assert!(query_within_budget(&provider, "", 0).is_empty());
        assert!(provider.query("zzzzzz", 5).is_empty());
    }

    #[test]
    fn slow_provider_returns_nothing() {
        struct SlowProvider;

        impl ResultProvider for SlowProvider {
            fn query(&self, _text: &str, _limit: usize) -> Vec<LauncherResult> {
                thread::sleep(Duration::from_millis(10));
                vec![LauncherResult {
                    group: ResultGroup::Tools,
                    id: "late".into(),
                    title: "Late".into(),
                    subtitle: "Too slow".into(),
                    icon: "star".into(),
                    origin_badge: "Plugin".into(),
                    primary_action: LauncherAction {
                        id: "open".into(),
                        label: "Open".into(),
                        arguments: vec![],
                    },
                    quick_actions: vec![],
                    score: 1,
                }]
            }
        }

        let results = query_within_budget(&SlowProvider, "late", 5);
        assert!(results.is_empty());
    }

    #[test]
    fn fast_provider_is_truncated_to_limit() {
        struct FastProvider;

        impl ResultProvider for FastProvider {
            fn query(&self, _text: &str, _limit: usize) -> Vec<LauncherResult> {
                (0..3)
                    .map(|index| LauncherResult {
                        group: ResultGroup::Tools,
                        id: format!("item-{index}"),
                        title: "Item".into(),
                        subtitle: "Fast".into(),
                        icon: "star".into(),
                        origin_badge: "Built-in".into(),
                        primary_action: LauncherAction {
                            id: "open".into(),
                            label: "Open".into(),
                            arguments: vec![],
                        },
                        quick_actions: vec![],
                        score: 1,
                    })
                    .collect()
            }
        }

        let results = query_within_budget(&FastProvider, "", 2);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].id, "item-0");
    }
}
