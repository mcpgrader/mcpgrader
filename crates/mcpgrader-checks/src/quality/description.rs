//! Rules about a tool's `description` text: QUAL001 to QUAL004 and QUAL013.

use mcpgrader_core::{Category, Finding, Severity, Snapshot, excerpt};
use serde_json::Value;

use crate::rubric;
use crate::text::{name_words, words};
use crate::view::{ToolView, tools};
use crate::{Rule, quality::TOOLS_SPEC_URL};

pub const QUAL001: Rule = Rule {
    id: "QUAL001",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Error,
    description: "Tool has a missing or empty description",
    run: missing_description,
};

pub const QUAL002: Rule = Rule {
    id: "QUAL002",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Warn,
    description: "Description is shorter than 20 characters or 4 words",
    run: short_description,
};

pub const QUAL003: Rule = Rule {
    id: "QUAL003",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Warn,
    description: "Description only restates the name or is mostly vague words",
    run: vague_description,
};

pub const QUAL004: Rule = Rule {
    id: "QUAL004",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Warn,
    description: "Description is longer than 1,024 characters",
    run: long_description,
};

pub const QUAL013: Rule = Rule {
    id: "QUAL013",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Info,
    description: "Description does not say what the tool returns",
    run: no_return_info,
};

fn missing_description(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    tools(snapshot)
        .filter(|tool| tool.description().is_none())
        .map(|tool| {
            // Point at the field when it exists but is blank, otherwise at the tool.
            let pointer = if tool.value.get("description").is_some() {
                tool.pointer("/description")
            } else {
                tool.pointer("")
            };
            tool.finding(rule, "Tool has no description")
                .with_fix("Add a `description` saying what the tool does and when to use it")
                .with_spec_url(TOOLS_SPEC_URL)
                .with_pointer(pointer)
                .with_deduction(rubric::MISSING_DESCRIPTION)
        })
        .collect()
}

fn short_description(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    tools(snapshot)
        .filter_map(|tool| {
            let text = tool.description()?.trim();
            let chars = text.chars().count();
            let word_count = words(text).len();
            if chars >= rubric::MIN_DESCRIPTION_CHARS && word_count >= rubric::MIN_DESCRIPTION_WORDS
            {
                return None;
            }
            Some(
                tool.finding(
                    rule,
                    format!("Description is too short ({chars} characters, {word_count} words)"),
                )
                .with_fix("Write at least a full sentence: what the tool does, on what, and what comes back")
                .with_pointer(tool.pointer("/description"))
                .with_deduction(rubric::SHORT_DESCRIPTION),
            )
        })
        .collect()
}

/// A description is vague when it restates the tool name, or when at least
/// half of its words are vague words and none of them is an action word.
fn is_vague(name: Option<&str>, description: &str) -> bool {
    let desc_words = words(description);
    if desc_words.is_empty() {
        return false;
    }
    if name.is_some_and(|name| name_words(name) == desc_words) {
        return true;
    }
    if desc_words.iter().any(|word| is_action_word(word)) {
        return false;
    }
    let vague = desc_words
        .iter()
        .filter(|word| rubric::VAGUE_WORDS.contains(&word.as_str()))
        .count();
    vague as f64 / desc_words.len() as f64 >= rubric::VAGUE_WORD_RATIO
}

/// Exact match, or a match after dropping a trailing `s`/`es` ("lists" -> "list").
fn is_action_word(word: &str) -> bool {
    let known = |w: &str| rubric::ACTION_WORDS.contains(&w);
    known(word)
        || word.strip_suffix("es").is_some_and(known)
        || word.strip_suffix('s').is_some_and(known)
}

fn vague_description(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    tools(snapshot)
        .filter_map(|tool| {
            let text = tool.description()?;
            if !is_vague(tool.name(), text) {
                return None;
            }
            Some(
                tool.finding(rule, "Description is vague: it restates the name or says little")
                    .with_fix("Say what the tool does with a verb and an object, e.g. \"Creates an issue in a repository\"")
                    .with_pointer(tool.pointer("/description"))
                    .with_deduction(rubric::VAGUE),
            )
        })
        .collect()
}

fn long_description(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    tools(snapshot)
        .filter_map(|tool| {
            let chars = tool.description()?.chars().count();
            if chars <= rubric::LONG_DESCRIPTION_CHARS {
                return None;
            }
            let mut deduction = rubric::LONG_DESCRIPTION;
            if chars > rubric::VERY_LONG_DESCRIPTION_CHARS {
                deduction += rubric::VERY_LONG_DESCRIPTION_EXTRA;
            }
            Some(
                tool.finding(rule, format!("Description is {chars} characters long"))
                    .with_fix("Shorten the description to the essentials. Long descriptions cost tokens on every request")
                    .with_pointer(tool.pointer("/description"))
                    .with_deduction(deduction),
            )
        })
        .collect()
}

fn mentions_return(tool: &ToolView) -> bool {
    tool.description().is_some_and(|text| {
        let lower = text.to_lowercase();
        rubric::RETURN_PHRASES
            .iter()
            .any(|phrase| lower.contains(phrase))
    })
}

/// Read-style tools: `readOnlyHint: true`, or a name that starts with a read verb.
fn is_read_style(tool: &ToolView) -> bool {
    let read_only = tool
        .value
        .pointer("/annotations/readOnlyHint")
        .and_then(Value::as_bool)
        == Some(true);
    read_only
        || tool
            .name()
            .and_then(|name| name_words(name).into_iter().next())
            .is_some_and(|verb| rubric::READ_VERBS.contains(&verb.as_str()))
}

/// One finding per server. Each flagged tool still loses `NO_RETURN_INFO` points from
/// its own quality score, as when there was one finding per tool.
fn no_return_info(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let flagged: Vec<(usize, String)> = tools(snapshot)
        // Tools with no description at all are already covered by QUAL001.
        .filter(|tool| tool.description().is_some() && !mentions_return(tool))
        .filter(is_read_style)
        .map(|tool| (tool.index, tool.display_name()))
        .collect();
    if flagged.is_empty() {
        return Vec::new();
    }
    // The names come first in the message and the "+N more" suffix last, so the report's
    // length cap can never cut the suffix off: names stop at a character budget.
    let mut listed = String::new();
    let mut shown = 0;
    for (_, name) in flagged.iter().take(rubric::NO_RETURN_LISTED_TOOLS) {
        let name = excerpt(name, rubric::NO_RETURN_NAME_CHARS);
        let separator = if shown == 0 { 0 } else { 2 };
        if shown > 0
            && listed.chars().count() + separator + name.chars().count()
                > rubric::NO_RETURN_LISTED_CHARS
        {
            break;
        }
        if shown > 0 {
            listed.push_str(", ");
        }
        listed.push_str(&name);
        shown += 1;
    }
    let more = flagged.len() - shown;
    let suffix = if more > 0 {
        format!(", +{more} more")
    } else {
        String::new()
    };
    vec![
        rule.finding(format!(
            "{} tools do not say what they return: {listed}{suffix}",
            flagged.len()
        ))
        .with_fix("Say what the tool returns, e.g. the fields or the shape of the result")
        .with_pointer("/tools")
        .with_deduction(rubric::NO_RETURN_INFO)
        .with_affected_tools(flagged.iter().map(|(index, _)| *index).collect()),
    ]
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Check;
    use crate::testutil::{only, snapshot_with_tools};

    fn run(rule: &Rule, tool: serde_json::Value) -> Vec<Finding> {
        rule.run(&snapshot_with_tools(vec![tool]))
    }

    #[test]
    fn qual001_flags_missing_and_blank_descriptions() {
        let findings = run(&QUAL001, json!({ "name": "a" }));
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].deduction, Some(40));
        assert_eq!(findings[0].json_pointer.as_deref(), Some("/tools/0"));
        let blank = run(&QUAL001, json!({ "name": "a", "description": "  " }));
        assert_eq!(
            blank[0].json_pointer.as_deref(),
            Some("/tools/0/description")
        );
    }

    #[test]
    fn qual001_accepts_a_description() {
        assert!(
            run(
                &QUAL001,
                json!({ "name": "a", "description": "Does a thing." })
            )
            .is_empty()
        );
    }

    #[test]
    fn qual002_flags_short_descriptions() {
        let findings = run(
            &QUAL002,
            json!({ "name": "a", "description": "Echoes input" }),
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].deduction, Some(20));
        // Long enough in characters but fewer than 4 words.
        let few_words = run(
            &QUAL002,
            json!({ "name": "a", "description": "Supercalifragilisticexpialidocious stuff" }),
        );
        assert_eq!(few_words.len(), 1);
    }

    #[test]
    fn qual002_accepts_a_full_sentence_and_ignores_missing() {
        let ok = json!({ "name": "a", "description": "Searches issues and returns matches." });
        assert!(run(&QUAL002, ok).is_empty());
        assert!(run(&QUAL002, json!({ "name": "a" })).is_empty());
    }

    #[test]
    fn qual003_flags_restated_names_and_vague_words() {
        let restated = run(
            &QUAL003,
            json!({ "name": "get_user", "description": "Get user." }),
        );
        assert_eq!(restated.len(), 1);
        let camel = run(
            &QUAL003,
            json!({ "name": "getUser", "description": "get user" }),
        );
        assert_eq!(camel.len(), 1);
        let vague = run(
            &QUAL003,
            json!({ "name": "x", "description": "A helper utility for various things" }),
        );
        assert_eq!(vague.len(), 1);
        assert_eq!(vague[0].deduction, Some(15));
    }

    #[test]
    fn qual003_accepts_descriptions_with_an_action() {
        let fine = run(
            &QUAL003,
            json!({ "name": "x", "description": "Handles stuff and fetches things" }),
        );
        assert!(
            fine.is_empty(),
            "an action word exempts the vague-word rule"
        );
        let real = run(
            &QUAL003,
            json!({ "name": "get_user", "description": "Fetches a user profile by id." }),
        );
        assert!(real.is_empty());
    }

    #[test]
    fn qual004_scales_with_length() {
        let long = "a ".repeat(600);
        let findings = run(&QUAL004, json!({ "name": "a", "description": long }));
        assert_eq!(findings[0].deduction, Some(10));
        let very_long = "a ".repeat(1100);
        let findings = run(&QUAL004, json!({ "name": "a", "description": very_long }));
        assert_eq!(findings[0].deduction, Some(20));
    }

    #[test]
    fn qual004_accepts_a_normal_description() {
        assert!(run(&QUAL004, json!({ "name": "a", "description": "Short." })).is_empty());
    }

    #[test]
    fn qual013_message_keeps_its_more_suffix_within_a_report_line() {
        let tools = (0..30)
            .map(|i| {
                let name = format!("get_a_rather_long_tool_name_number_{i}_{}", "x".repeat(40));
                json!({ "name": name, "description": "Echoes the message" })
            })
            .collect();
        let findings = QUAL013.run(&snapshot_with_tools(tools));
        let message = &findings[0].message;
        assert!(
            message.chars().count() <= mcpgrader_core::EXCERPT_CHARS,
            "{message}"
        );
        assert_eq!(excerpt(message, mcpgrader_core::EXCERPT_CHARS), *message);
        assert!(
            message.starts_with("30 tools do not say what they return: "),
            "{message}"
        );
        let more: usize = message
            .rsplit(", +")
            .next()
            .and_then(|tail| tail.strip_suffix(" more"))
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("no suffix in {message}"));
        let shown = message.matches("get_a_rather").count();
        assert_eq!(shown + more, 30);
        assert_eq!(findings[0].affected_tools.len(), 30);
    }

    #[test]
    fn qual013_flags_read_style_tools_in_one_finding() {
        let snapshot = snapshot_with_tools(vec![
            json!({ "name": "get_thing", "description": "Echoes the message" }),
            json!({ "name": "x", "description": "Echoes the message",
                "annotations": { "readOnlyHint": true } }),
            json!({ "name": "delete_page", "description": "Echoes the message" }),
            json!({ "name": "add_watcher", "description": "Echoes the message" }),
        ]);
        let findings = QUAL013.run(&snapshot);
        assert_eq!(only(&findings, "QUAL013").len(), 1);
        assert_eq!(findings[0].severity, Severity::Info);
        assert!(
            findings[0]
                .message
                .contains("2 tools do not say what they return: get_thing, x")
        );
        assert_eq!(findings[0].deduction, Some(3));
        assert_eq!(findings[0].affected_tools, vec![0, 1]);
        assert_eq!(findings[0].json_pointer.as_deref(), Some("/tools"));
        assert!(
            !findings[0]
                .fix
                .as_deref()
                .unwrap()
                .contains("matching issues")
        );
    }

    #[test]
    fn qual013_lists_ten_names_then_more() {
        let tools = (0..13)
            .map(|i| json!({ "name": format!("get_{i}"), "description": "Echoes the message" }))
            .collect();
        let findings = QUAL013.run(&snapshot_with_tools(tools));
        assert_eq!(findings.len(), 1);
        assert!(
            findings[0]
                .message
                .contains("13 tools do not say what they return: get_0")
        );
        assert!(findings[0].message.ends_with("get_9, +3 more"));
    }

    #[test]
    fn qual013_skips_actions_and_accepts_return_phrases() {
        for name in ["add_watcher", "delete_page", "move_issue"] {
            let tool = json!({ "name": name, "description": "Echoes the message" });
            assert!(run(&QUAL013, tool).is_empty(), "{name}");
        }
        let ok =
            json!({ "name": "get_a", "description": "Fetches an issue and returns its fields" });
        assert!(run(&QUAL013, ok).is_empty());
        let list = json!({ "name": "get_b", "description": "Gets a list of open issues" });
        assert!(run(&QUAL013, list).is_empty());
    }
}
