//! Shared ranking helpers: prefix filters, typo tolerance and frecency.

use std::collections::HashMap;

use ittai_core::provider::{LauncherResult, ResultGroup};

/// Parsed launcher query with an optional group prefix filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedQuery<'a> {
    /// Restricted group, or None for all sources.
    pub group: Option<ResultGroup>,
    /// Query text after the prefix.
    pub text: &'a str,
}

/// Parse `f `, `a `, `s ` (files, apps, settings) and `t ` (tools).
pub fn parse_query(text: &str) -> ParsedQuery<'_> {
    let trimmed = text.trim_start();
    if let Some(rest) = trimmed.strip_prefix("f ")
        && !rest.trim().is_empty()
    {
        return ParsedQuery {
            group: Some(ResultGroup::Files),
            text: rest.trim(),
        };
    }
    if let Some(rest) = trimmed.strip_prefix("a ")
        && !rest.trim().is_empty()
    {
        return ParsedQuery {
            group: Some(ResultGroup::Apps),
            text: rest.trim(),
        };
    }
    if let Some(rest) = trimmed.strip_prefix("s ")
        && !rest.trim().is_empty()
    {
        return ParsedQuery {
            group: Some(ResultGroup::Settings),
            text: rest.trim(),
        };
    }
    if let Some(rest) = trimmed.strip_prefix("t ")
        && !rest.trim().is_empty()
    {
        return ParsedQuery {
            group: Some(ResultGroup::Tools),
            text: rest.trim(),
        };
    }
    ParsedQuery {
        group: None,
        text: trimmed.trim(),
    }
}

/// Pair of letters that were swapped.
fn transposition_distance(a: &str, b: &str) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len() != b.len() {
        return None;
    }
    let diffs: Vec<usize> = a
        .iter()
        .zip(b.iter())
        .enumerate()
        .filter(|(_, (left, right))| left != right)
        .map(|(index, _)| index)
        .collect();
    if diffs.len() == 2
        && diffs[1] == diffs[0] + 1
        && a[diffs[0]] == b[diffs[1]]
        && a[diffs[1]] == b[diffs[0]]
    {
        Some(1)
    } else {
        None
    }
}

/// Levenshtein edit distance capped at `max`.
pub fn edit_distance_within(a: &str, b: &str, max: usize) -> Option<usize> {
    if a == b {
        return Some(0);
    }
    if let Some(1) = transposition_distance(a, b) {
        return Some(1);
    }
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        let mut row_min = current[0];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + cost);
            row_min = row_min.min(current[j + 1]);
        }
        if row_min > max {
            return None;
        }
        std::mem::swap(&mut previous, &mut current);
    }
    let distance = previous[b.len()];
    (distance <= max).then_some(distance)
}

/// Match quality of a query against a title and optional extra keywords.
/// Tolerates one typo in tokens of four or more letters.
pub fn fuzzy_match(title: &str, extra: &str, query: &str) -> Option<u32> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return Some(1);
    }
    let title_lower = title.to_ascii_lowercase();
    let extra_lower = extra.to_ascii_lowercase();
    let haystack = format!("{title_lower} {extra_lower}");
    if title_lower == query {
        return Some(1000);
    }
    if title_lower.starts_with(&query) {
        return Some(760);
    }
    if title_lower.contains(&query) {
        return Some(620);
    }
    if haystack.contains(&query) {
        return Some(460);
    }
    let tokens: Vec<&str> = query.split_whitespace().collect();
    let words: Vec<&str> = haystack.split_whitespace().collect();
    let mut total = 0u32;
    let mut matched = 0u32;
    for token in &tokens {
        let mut best = 0u32;
        for word in &words {
            if word == token {
                best = best.max(500);
            } else if word.starts_with(token) {
                best = best.max(420);
            } else if word.contains(token) {
                best = best.max(320);
            } else if token.chars().count() >= 4 && word.chars().count() >= 3 {
                let max_edits = if token.chars().count() >= 6 { 2 } else { 1 };
                if let Some(distance) = edit_distance_within(token, word, max_edits) {
                    best = best.max(300 - 70 * distance as u32);
                } else if word.chars().count() > token.chars().count()
                    && let Some(prefix) = word.get(..token.len())
                    && let Some(distance) = edit_distance_within(token, prefix, 1)
                {
                    best = best.max(220 - 60 * distance as u32);
                }
            }
        }
        if best == 0 {
            // Try a typo-tolerant scan over the full title for short tokens.
            if token.chars().count() < 4 {
                return None;
            }
            let mut found = 0u32;
            for start in 0..title_lower
                .chars()
                .count()
                .saturating_sub(token.chars().count())
                + 1
            {
                let candidate: String = title_lower
                    .chars()
                    .skip(start)
                    .take(token.chars().count())
                    .collect();
                if let Some(distance) = edit_distance_within(token, &candidate, 1) {
                    found = found.max(200 - 50 * distance as u32);
                }
            }
            if found == 0 {
                return None;
            }
            best = found;
        }
        total += best;
        matched += 1;
    }
    if matched as usize == tokens.len() {
        Some(total)
    } else {
        None
    }
}

/// Frecency bonus: use count with a 7-day half-life. 1.0 means one recent use.
pub fn frecency_bonus(use_count: u32, last_used_at: u64, now_unix: u64) -> u32 {
    if use_count == 0 || last_used_at == 0 {
        return 0;
    }
    let age = now_unix.saturating_sub(last_used_at) as f64;
    let decay = 0.5_f64.powf(age / 604_800.0);
    (use_count as f64 * decay * 240.0).min(1200.0) as u32
}

/// Key used in the local search usage map.
pub fn usage_key(group: ResultGroup, id: &str) -> String {
    format!("{}:{id}", group.as_str())
}

/// Borrow a usage map as `(key -> (count, last_used_unix))`.
pub type UsageMap = HashMap<String, (u32, u64)>;

/// Add frecency to result scores and sort each group by score.
pub fn apply_ranking(results: &mut [LauncherResult], usage: &UsageMap, now_unix: u64) {
    for result in results.iter_mut() {
        let key = usage_key(result.group, &result.id);
        if let Some((count, last)) = usage.get(&key) {
            result.score = result
                .score
                .saturating_add(frecency_bonus(*count, *last, now_unix));
        }
    }
    results.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_filters_parse() {
        assert_eq!(
            parse_query("f report"),
            ParsedQuery {
                group: Some(ResultGroup::Files),
                text: "report"
            }
        );
        assert_eq!(
            parse_query("a fire"),
            ParsedQuery {
                group: Some(ResultGroup::Apps),
                text: "fire"
            }
        );
        assert_eq!(
            parse_query("s display"),
            ParsedQuery {
                group: Some(ResultGroup::Settings),
                text: "display"
            }
        );
        assert_eq!(
            parse_query("calculator"),
            ParsedQuery {
                group: None,
                text: "calculator"
            }
        );
        assert_eq!(
            parse_query("f "),
            ParsedQuery {
                group: None,
                text: "f"
            }
        );
    }

    #[test]
    fn typo_tolerance_and_ranking() {
        assert!(fuzzy_match("Firefox", "browser", "firefox").unwrap() > 900);
        assert!(fuzzy_match("Firefox", "", "firfox").unwrap() > 200);
        assert!(fuzzy_match("Firefox", "", "fire fox").unwrap() > 0);
        assert!(fuzzy_match("Display", "screen", "dispaly").unwrap() > 200);
        assert!(fuzzy_match("Display", "screen", "zzzz").is_none());
        assert_eq!(frecency_bonus(0, 0, 100), 0);
        assert!(frecency_bonus(5, 1000, 1000) > frecency_bonus(5, 1000, 1000 + 30 * 86400));
    }
}
