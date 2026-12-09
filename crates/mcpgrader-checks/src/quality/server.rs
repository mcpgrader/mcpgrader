//! Rules that look across tools or at other parts of the server:
//! QUAL010 (naming), QUAL011 (metadata), QUAL012 (similar tools), QUAL014 (prompt arguments).

use std::collections::HashSet;

use mcpgrader_core::{Category, Finding, Severity, Snapshot};
use serde_json::Value;

use crate::rubric;
use crate::text::{jaccard, name_words, within_distance, words};
use crate::view::tools;
use crate::{Rule, quality::TOOLS_SPEC_URL};

pub const QUAL010: Rule = Rule {
    id: "QUAL010",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Info,
    description: "Mixed naming conventions, generic names or near-duplicate names across tools",
    run: naming,
};

pub const QUAL011: Rule = Rule {
    id: "QUAL011",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Info,
    description: "Tool is missing a `title` or `annotations`",
    run: missing_metadata,
};

pub const QUAL012: Rule = Rule {
    id: "QUAL012",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Warn,
    description: "Two tools have nearly identical descriptions",
    run: similar_descriptions,
};

pub const QUAL014: Rule = Rule {
    id: "QUAL014",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Info,
    description: "Prompt argument has no description",
    run: prompt_args_no_description,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Convention {
    Snake,
    Kebab,
    Camel,
}

impl Convention {
    fn label(self) -> &'static str {
        match self {
            Convention::Snake => "snake_case",
            Convention::Kebab => "kebab-case",
            Convention::Camel => "camelCase",
        }
    }
}

/// Single-word names and names mixing separators have no convention (`None`).
fn convention(name: &str) -> Option<Convention> {
    match (name.contains('_'), name.contains('-')) {
        (true, false) => Some(Convention::Snake),
        (false, true) => Some(Convention::Kebab),
        (false, false) => {
            let chars: Vec<char> = name.chars().collect();
            chars
                .windows(2)
                .any(|pair| pair[0].is_lowercase() && pair[1].is_uppercase())
                .then_some(Convention::Camel)
        }
        (true, true) => None,
    }
}

/// One finding per server (deducted once) listing every naming problem found.
fn naming(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let names: Vec<&str> = tools(snapshot).filter_map(|tool| tool.name()).collect();
    let mut problems = Vec::new();

    // A BTreeSet keeps the labels sorted so the message is deterministic.
    let conventions: std::collections::BTreeSet<Convention> =
        names.iter().filter_map(|name| convention(name)).collect();
    if conventions.len() > 1 {
        let labels: Vec<_> = conventions.iter().map(|c| c.label()).collect();
        problems.push(format!("mixed conventions ({})", labels.join(", ")));
    }

    let generic: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| rubric::GENERIC_NAMES.contains(&name.to_lowercase().as_str()))
        .collect();
    if !generic.is_empty() {
        problems.push(format!("generic names ({})", generic.join(", ")));
    }

    let mut findings = Vec::new();
    if names.len() > rubric::PAIRWISE_MAX_TOOLS {
        findings.push(pairwise_skipped(
            rule,
            "near-duplicate name check",
            names.len(),
        ));
    } else {
        let mut near = Vec::new();
        // Count characters once per name instead of once per pair.
        let sized: Vec<(&str, usize)> = names
            .iter()
            .map(|name| (*name, name.chars().count()))
            .collect();
        for (i, (a, a_len)) in sized.iter().enumerate() {
            for (b, b_len) in &sized[i + 1..] {
                // Cheap rejections first: these pairs can never be within the
                // allowed distance, so the edit-distance work is skipped.
                let too_long = *a_len.max(b_len) > rubric::NEAR_DUPLICATE_MAX_CHARS;
                let too_different = a_len.abs_diff(*b_len) > rubric::NEAR_DUPLICATE_DISTANCE;
                let too_short = *a_len.min(b_len) < rubric::NEAR_DUPLICATE_MIN_CHARS;
                // Identical names are SPEC005's job.
                if too_long || too_different || too_short || a == b {
                    continue;
                }
                if within_distance(a, b, rubric::NEAR_DUPLICATE_DISTANCE)
                    && !is_verb_variant(a, b)
                    && !is_plural_pair(a, b)
                    && !is_distinct_word_pair(a, b)
                {
                    near.push(format!("{a} / {b}"));
                }
            }
        }
        if !near.is_empty() {
            near.truncate(3);
            problems.push(format!("near-duplicate names ({})", near.join("; ")));
        }
    }

    if !problems.is_empty() {
        findings.insert(
            0,
            rule.finding(format!("Naming: {}", problems.join("; ")))
                .with_fix("Pick one naming convention, prefix generic names with the product or domain they belong to, and make similar names clearly different")
                .with_pointer("/tools")
                .with_deduction(rubric::NAMING),
        );
    }
    findings
}

/// Same name apart from one verb from [`rubric::NAME_VERBS`]: `jira_get` and `jira_put`.
fn is_verb_variant(a: &str, b: &str) -> bool {
    let (a, b) = (name_words(a), name_words(b));
    if a.len() != b.len() {
        return false;
    }
    let mut differing = a.iter().zip(&b).filter(|(x, y)| x != y);
    match (differing.next(), differing.next()) {
        (Some((x, y)), None) => {
            rubric::NAME_VERBS.contains(&x.as_str()) && rubric::NAME_VERBS.contains(&y.as_str())
        }
        _ => false,
    }
}

/// Names whose words match one for one, where every differing word is the singular and
/// plural of the same word: `get_issue_x` and `get_issues_x`.
fn is_plural_pair(a: &str, b: &str) -> bool {
    let (a, b) = (name_words(a), name_words(b));
    if a.len() != b.len() {
        return false;
    }
    let plural = |short: &str, long: &str| {
        long.strip_prefix(short)
            .is_some_and(|rest| rest == "s" || rest == "es")
    };
    let mut differing = a.iter().zip(&b).filter(|(x, y)| x != y).peekable();
    differing.peek().is_some() && differing.all(|(x, y)| plural(x, y) || plural(y, x))
}

/// Names that differ in one whole word that is clearly a different word rather than a
/// typo: the words start with different letters (`search_logs` / `search_docs`), or one is
/// the other with an `un`/`re` prefix (`link_issue` / `unlink_issue`, `git_diff_staged` /
/// `git_diff_unstaged`, `tavily_search` / `tavily_research`). A typo such as `get_isue`
/// keeps its first letter, so it is still flagged.
fn is_distinct_word_pair(a: &str, b: &str) -> bool {
    let (a, b) = (name_words(a), name_words(b));
    if a.len() != b.len() {
        return false;
    }
    let mut differing = a.iter().zip(&b).filter(|(x, y)| x != y);
    let (Some((x, y)), None) = (differing.next(), differing.next()) else {
        return false;
    };
    let prefixed = |short: &str, long: &str| {
        ["un", "re"]
            .iter()
            .any(|p| long.strip_prefix(p) == Some(short))
    };
    x.chars().next() != y.chars().next() || prefixed(x, y) || prefixed(y, x)
}

/// An info note (no deduction) saying a pairwise check was skipped for a large server.
fn pairwise_skipped(rule: &Rule, what: &str, tools: usize) -> Finding {
    let mut finding = rule.finding(format!(
        "Skipped the {what}: {tools} tools is more than the {} it compares",
        rubric::PAIRWISE_MAX_TOOLS
    ));
    finding.severity = Severity::Info;
    finding.with_pointer("/tools")
}

/// The first protocol version that defines tool `annotations`.
const ANNOTATIONS_SINCE: (u32, u32, u32) = (2025, 3, 26);
/// The first protocol version that defines tool `title`.
const TITLE_SINCE: (u32, u32, u32) = (2025, 6, 18);

const HINT_NAMES: &str = "readOnlyHint, destructiveHint, idempotentHint, openWorldHint";

/// A `YYYY-MM-DD` protocol version as a comparable date.
fn protocol_date(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version.split('-');
    let date = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    parts.next().is_none().then_some(date)
}

/// A tool field counts only when the negotiated protocol defines it. A version that
/// cannot be read as a date counts as defining it, so no finding is dropped.
fn defined_since(version: &str, since: (u32, u32, u32)) -> bool {
    protocol_date(version).is_none_or(|date| date >= since)
}

fn missing_metadata(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let version = snapshot.protocol_version.as_str();
    let title_defined = defined_since(version, TITLE_SINCE);
    let annotations_defined = defined_since(version, ANNOTATIONS_SINCE);
    tools(snapshot)
        .filter_map(|tool| {
            // MCP puts the display name in `title`; `annotations.title` is the older spot.
            let has_title = tool.value.get("title").is_some_and(Value::is_string)
                || tool
                    .value
                    .pointer("/annotations/title")
                    .is_some_and(Value::is_string);
            let has_annotations = tool.value.get("annotations").is_some_and(Value::is_object);
            let title_missing = !has_title;
            let annotations_missing = !has_annotations;
            if !title_missing && !annotations_missing {
                return None;
            }
            let counted_title = title_missing && title_defined;
            let counted_annotations = annotations_missing && annotations_defined;
            let labels = |title: bool, annotations: bool| {
                [(title, "title"), (annotations, "annotations")]
                    .into_iter()
                    .filter_map(|(on, label)| on.then_some(label))
                    .collect::<Vec<_>>()
                    .join(" and ")
            };
            let finding = if counted_title || counted_annotations {
                // The fields the negotiated version does not define are not asked for yet.
                let message = format!(
                    "Tool is missing {}",
                    labels(counted_title, counted_annotations)
                );
                let fix = if title_defined {
                    format!("Add a `title` and `annotations` ({HINT_NAMES})")
                } else if title_missing {
                    format!(
                        "Add `annotations` ({HINT_NAMES}). A `title` needs protocol 2025-06-18 or later, which defines it"
                    )
                } else {
                    format!("Add `annotations` ({HINT_NAMES})")
                };
                tool.finding(rule, message)
                    .with_fix(fix)
                    .with_deduction(rubric::MISSING_METADATA)
            } else {
                let missing = labels(title_missing, annotations_missing);
                let fix = if annotations_missing {
                    format!(
                        "Negotiate protocol 2025-06-18 or later, which defines `title` and `annotations`, then add them ({HINT_NAMES})"
                    )
                } else {
                    "Negotiate protocol 2025-06-18 or later, which defines `title`, then add it"
                        .to_string()
                };
                tool.finding(
                    rule,
                    format!("Tool is missing {missing}, which protocol {version} does not define"),
                )
                .with_fix(fix)
            };
            Some(
                finding
                    .with_spec_url(TOOLS_SPEC_URL)
                    .with_pointer(tool.pointer("")),
            )
        })
        .collect()
}

fn similar_descriptions(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    // (tool, word set) for tools whose description has enough words to compare.
    let candidates: Vec<_> = tools(snapshot)
        .filter_map(|tool| {
            let set: HashSet<String> = words(tool.description()?).into_iter().collect();
            (set.len() >= rubric::SIMILARITY_MIN_WORDS).then_some((tool, set))
        })
        .collect();
    if candidates.len() > rubric::PAIRWISE_MAX_TOOLS {
        return vec![pairwise_skipped(
            rule,
            "similar description check",
            candidates.len(),
        )];
    }

    // For each tool, the first other tool it is too similar to.
    let mut partner: Vec<Option<usize>> = vec![None; candidates.len()];
    for i in 0..candidates.len() {
        for j in (i + 1)..candidates.len() {
            if jaccard(&candidates[i].1, &candidates[j].1) > rubric::SIMILARITY_THRESHOLD {
                partner[i].get_or_insert(j);
                partner[j].get_or_insert(i);
            }
        }
    }

    candidates
        .iter()
        .zip(&partner)
        .filter_map(|((tool, _), other)| {
            let other = &candidates[(*other)?].0;
            Some(
                tool.finding(
                    rule,
                    format!(
                        "Description is nearly identical to `{}`, so agents cannot tell them apart",
                        other.display_name()
                    ),
                )
                .with_fix("Say what makes this tool different, or merge the two tools")
                .with_pointer(tool.pointer("/description"))
                .with_deduction(rubric::SIMILAR_DESCRIPTION),
            )
        })
        .collect()
}

fn prompt_args_no_description(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut remaining = rubric::PROMPT_ARG_NO_DESCRIPTION_CAP;
    let mut not_counted = 0;
    for (index, prompt) in snapshot.prompts.iter().enumerate() {
        let Some(arguments) = prompt.get("arguments").and_then(Value::as_array) else {
            continue;
        };
        let missing: Vec<&str> = arguments
            .iter()
            .filter(|arg| {
                arg.get("description")
                    .and_then(Value::as_str)
                    .is_none_or(|text| text.trim().is_empty())
            })
            .map(|arg| arg.get("name").and_then(Value::as_str).unwrap_or("?"))
            .collect();
        if missing.is_empty() {
            continue;
        }
        // The cap is shared by the whole server. Once it is used up, later
        // prompts would cost nothing, so they are only counted, not reported.
        if remaining == 0 {
            not_counted += 1;
            continue;
        }
        let deduction = (rubric::PROMPT_ARG_NO_DESCRIPTION * missing.len() as u32).min(remaining);
        remaining -= deduction;
        let prompt_name = prompt.get("name").and_then(Value::as_str);
        let mut finding = rule
            .finding(format!(
                "Prompt `{}` has {} argument(s) without description ({})",
                prompt_name.unwrap_or("?"),
                missing.len(),
                missing.join(", ")
            ))
            .with_fix("Add a \"description\" to each prompt argument")
            .with_pointer(format!("/prompts/{index}/arguments"))
            .with_deduction(deduction);
        finding.tool = prompt_name.map(str::to_string);
        findings.push(finding);
    }
    if not_counted > 0
        && let Some(last) = findings.last_mut()
    {
        last.message.push_str(&format!(
            " ({not_counted} more prompts not counted: cap reached)"
        ));
    }
    findings
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Check;
    use crate::testutil::{good_tool, snapshot_with_prompts, snapshot_with_tools};

    fn named(names: &[&str]) -> Snapshot {
        snapshot_with_tools(names.iter().map(|n| json!({ "name": n })).collect())
    }

    #[test]
    fn qual010_flags_mixed_conventions_generic_and_near_duplicate_names() {
        let findings = QUAL010.run(&named(&[
            "get_user",
            "list-users",
            "run",
            "fetch_order",
            "fetch_ordre",
        ]));
        assert_eq!(findings.len(), 1);
        let message = &findings[0].message;
        assert!(
            message.contains("mixed conventions (snake_case, kebab-case)"),
            "{message}"
        );
        assert!(message.contains("generic names (run)"), "{message}");
        assert!(message.contains("fetch_order / fetch_ordre"), "{message}");
        assert_eq!(findings[0].deduction, Some(5));
        assert!(findings[0].tool.is_none());
    }

    #[test]
    fn qual010_accepts_consistent_distinct_names() {
        assert!(
            QUAL010
                .run(&named(&["get-sum", "echo", "get-env", "list-files"]))
                .is_empty()
        );
        assert!(QUAL010.run(&named(&["get_a", "get_b"])).is_empty());
    }

    #[test]
    fn qual011_flags_missing_title_and_annotations() {
        let both = QUAL011.run(&snapshot_with_tools(vec![json!({ "name": "a" })]));
        assert_eq!(both.len(), 1);
        assert!(both[0].message.contains("title and annotations"));
        assert_eq!(both[0].deduction, Some(3));
        let only_annotations = QUAL011.run(&snapshot_with_tools(vec![
            json!({ "name": "a", "title": "A" }),
        ]));
        assert!(only_annotations[0].message.ends_with("annotations"));
    }

    fn qual011_at(version: &str, tool: Value) -> Vec<Finding> {
        let mut snapshot = snapshot_with_tools(vec![tool]);
        snapshot.protocol_version = version.into();
        QUAL011.run(&snapshot)
    }

    #[test]
    fn qual011_is_readiness_only_before_annotations_exist() {
        let found = qual011_at("2024-11-05", json!({ "name": "a" }));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].severity, Severity::Info);
        assert_eq!(found[0].deduction, None);
        assert!(found[0].message.contains("2024-11-05 does not define"));
        assert!(found[0].fix.as_deref().unwrap().contains("2025-06-18"));
    }

    #[test]
    fn qual011_counts_annotations_but_not_title_from_2025_03_26() {
        let title_only = qual011_at("2025-03-26", json!({ "name": "a", "annotations": {} }));
        assert_eq!(title_only[0].deduction, None);
        assert!(title_only[0].fix.as_deref().unwrap().contains("2025-06-18"));
        let annotations_only = qual011_at("2025-03-26", json!({ "name": "a", "title": "A" }));
        assert_eq!(annotations_only[0].deduction, Some(3));
        let both = qual011_at("2025-03-26", json!({ "name": "a" }));
        assert_eq!(both[0].deduction, Some(3));
        assert_eq!(both[0].message, "Tool is missing annotations");
        assert!(both[0].fix.as_deref().unwrap().contains("2025-06-18"));
    }

    #[test]
    fn qual011_counts_everything_from_2025_06_18_and_for_unknown_versions() {
        for version in [
            "2025-06-18",
            "2025-11-25",
            "2026-07-28",
            "",
            "latest",
            "2024-11",
        ] {
            let found = qual011_at(version, json!({ "name": "a" }));
            assert_eq!(found[0].deduction, Some(3), "{version}");
            assert_eq!(found[0].message, "Tool is missing title and annotations");
        }
    }

    #[test]
    fn qual011_accepts_title_and_annotations() {
        assert!(
            QUAL011
                .run(&snapshot_with_tools(vec![good_tool("a")]))
                .is_empty()
        );
        let annotation_title =
            json!({ "name": "a", "annotations": { "title": "A", "readOnlyHint": true } });
        assert!(
            QUAL011
                .run(&snapshot_with_tools(vec![annotation_title]))
                .is_empty()
        );
    }

    #[test]
    fn qual012_flags_both_tools_once() {
        let description = "Searches the issue tracker for matching issues and returns titles";
        let snapshot = snapshot_with_tools(vec![
            json!({ "name": "a", "description": description }),
            json!({ "name": "b", "description": description }),
            json!({ "name": "c", "description": "Sends an email message to a recipient" }),
        ]);
        let findings = QUAL012.run(&snapshot);
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].tool.as_deref(), Some("a"));
        assert_eq!(findings[1].tool.as_deref(), Some("b"));
        assert!(findings.iter().all(|f| f.deduction == Some(10)));
    }

    #[test]
    fn qual012_ignores_short_or_different_descriptions() {
        let short = snapshot_with_tools(vec![
            json!({ "name": "a", "description": "Gets one" }),
            json!({ "name": "b", "description": "Gets one" }),
        ]);
        assert!(QUAL012.run(&short).is_empty());
        let different = snapshot_with_tools(vec![
            good_tool("a"),
            json!({
            "name": "b", "description": "Sends an email message to a recipient" }),
        ]);
        assert!(QUAL012.run(&different).is_empty());
    }

    #[test]
    fn qual014_flags_undescribed_prompt_arguments_with_a_shared_cap() {
        let args = |n: usize| -> Vec<Value> {
            (0..n).map(|i| json!({ "name": format!("a{i}") })).collect()
        };
        let snapshot = snapshot_with_prompts(vec![
            json!({ "name": "p1", "arguments": args(4) }),
            json!({ "name": "p2", "arguments": args(3) }),
        ]);
        let findings = QUAL014.run(&snapshot);
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].deduction, Some(8));
        assert_eq!(findings[1].deduction, Some(2));
        assert!(!findings[1].message.contains("not counted"));
        assert_eq!(findings[0].tool.as_deref(), Some("p1"));
        assert_eq!(
            findings[0].json_pointer.as_deref(),
            Some("/prompts/0/arguments")
        );
    }

    #[test]
    fn qual014_accepts_described_arguments() {
        let snapshot = snapshot_with_prompts(vec![json!({
            "name": "p", "arguments": [{ "name": "a", "description": "An argument." }] })]);
        assert!(QUAL014.run(&snapshot).is_empty());
        assert!(
            QUAL014
                .run(&snapshot_with_prompts(vec![json!({ "name": "p" })]))
                .is_empty()
        );
    }

    #[test]
    fn qual014_does_not_report_prompts_past_the_cap() {
        let arguments = vec![json!({ "name": "a" }); 3];
        let prompts = (0..4)
            .map(|i| json!({ "name": format!("p{i}"), "arguments": arguments }))
            .collect();
        let findings = QUAL014.run(&snapshot_with_prompts(prompts));
        // p0 costs 6, p1 costs the remaining 4, p2 and p3 are not reported.
        assert_eq!(findings.len(), 2);
        assert!(findings.iter().all(|f| f.deduction.is_some_and(|d| d > 0)));
        assert!(
            findings[1]
                .message
                .ends_with("(2 more prompts not counted: cap reached)"),
            "{}",
            findings[1].message
        );
    }

    #[test]
    fn pairwise_checks_are_skipped_on_huge_servers() {
        let count = rubric::PAIRWISE_MAX_TOOLS + 1;
        let tools = (0..count)
            .map(|i| {
                json!({
                    "name": format!("tool_number_{i}"),
                    "description": format!("Searches the issue tracker for matching issues and returns titles {i}"),
                })
            })
            .collect();
        let snapshot = snapshot_with_tools(tools);
        for rule in [&QUAL010, &QUAL012] {
            let findings = rule.run(&snapshot);
            assert_eq!(findings.len(), 1, "{findings:?}");
            assert_eq!(findings[0].severity, Severity::Info);
            assert_eq!(findings[0].deduction, None);
            assert!(findings[0].message.starts_with("Skipped"));
        }
    }

    #[test]
    fn qual010_skips_pairs_that_cannot_be_near_duplicates() {
        // Different lengths (by more than 2) and over-long names are never compared.
        let long = "a".repeat(rubric::NEAR_DUPLICATE_MAX_CHARS + 1);
        let longer = format!("{long}b");
        assert!(
            QUAL010
                .run(&named(&["fetch_order", "fetch_order_all"]))
                .is_empty()
        );
        assert!(QUAL010.run(&named(&[&long, &longer])).is_empty());
    }
}

#[cfg(test)]
mod naming_tests {
    use serde_json::json;

    use super::*;
    use crate::Check;
    use crate::testutil::snapshot_with_tools;

    fn near_duplicates(names: &[&str]) -> bool {
        let tools = names.iter().map(|name| json!({ "name": name })).collect();
        QUAL010
            .run(&snapshot_with_tools(tools))
            .iter()
            .any(|finding| finding.message.contains("near-duplicate"))
    }

    #[test]
    fn qual010_ignores_verb_families_and_plurals() {
        assert!(!near_duplicates(&["jira_get", "jira_put", "jira_post"]));
        assert!(!near_duplicates(&["conf_get", "conf_put"]));
        assert!(!near_duplicates(&["get_issue", "get_issues"]));
        assert!(!near_duplicates(&["add_label", "add_labels"]));
        assert!(!near_duplicates(&["getIssue", "putIssue"]));
    }

    #[test]
    fn qual010_ignores_distinct_words_but_keeps_typos() {
        assert!(!near_duplicates(&["search_logs", "search_docs"]));
        assert!(!near_duplicates(&["tavily_search", "tavily_research"]));
        assert!(!near_duplicates(&["link_issue", "unlink_issue"]));
        assert!(!near_duplicates(&["git_diff_staged", "git_diff_unstaged"]));
        assert!(near_duplicates(&["get_issue", "get_isue"]));
        assert!(near_duplicates(&["search_items", "serach_items"]));
    }

    #[test]
    fn qual010_compares_names_word_by_word() {
        assert!(!near_duplicates(&[
            "jira_get_issue_development_info",
            "jira_get_issues_development_info"
        ]));
        assert!(!near_duplicates(&["getIssueInfo", "getIssuesInfo"]));
        assert!(!near_duplicates(&["list_user_groups", "list_users_groups"]));
        // A plural pair next to another change is still a typo.
        assert!(near_duplicates(&["get_issue_info", "get_issues_inf"]));
    }

    #[test]
    fn qual010_ignores_opposite_verbs() {
        for pair in [
            ["maintenance_on", "maintenance_off"],
            ["browser_open", "browser_close"],
            ["browser_drop", "browser_drag"],
            ["window_show", "window_hide"],
            ["screen_lock", "screen_unlock"],
            ["volume_attach", "volume_detach"],
            ["job_start", "job_stop"],
            ["feature_enable", "feature_disable"],
        ] {
            assert!(!near_duplicates(&pair), "{pair:?}");
        }
    }

    #[test]
    fn qual010_still_flags_typos() {
        assert!(near_duplicates(&["get_issue", "get_isue"]));
        assert!(near_duplicates(&["search_items", "serach_items"]));
        assert!(
            near_duplicates(&["search", "serach", "searchh"])
                || near_duplicates(&["searchx", "serachx"])
        );
    }
}
