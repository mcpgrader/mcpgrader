//! Rules about a tool's parameters: QUAL005 to QUAL009 and QUAL015.
//!
//! Only the top-level `inputSchema.properties` are inspected in rubric v1;
//! nested objects and array items are not walked.

use std::sync::LazyLock;

use mcpgrader_core::{Category, Finding, Severity, Snapshot};
use regex::Regex;
use serde_json::{Map, Value};

use crate::rubric;
use crate::text::{name_words, words};
use crate::view::{pointer_escape, tools};
use crate::{Rule, quality::TOOLS_SPEC_URL};

pub const QUAL005: Rule = Rule {
    id: "QUAL005",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Warn,
    description: "Parameter has no description",
    run: param_no_description,
};

pub const QUAL006: Rule = Rule {
    id: "QUAL006",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Warn,
    description: "Parameter has no type, or is an untyped object with no properties",
    run: param_no_type,
};

pub const QUAL007: Rule = Rule {
    id: "QUAL007",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Info,
    description: "Parameter lists its options in text instead of using `enum`",
    run: enum_like_param,
};

pub const QUAL008: Rule = Rule {
    id: "QUAL008",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Warn,
    description: "`required` names unknown properties, or is missing though a description says \"required\"",
    run: required_mismatch,
};

pub const QUAL009: Rule = Rule {
    id: "QUAL009",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Info,
    description: "Tool with no parameters does not use `additionalProperties: false`",
    run: loose_empty_schema,
};

pub const QUAL015: Rule = Rule {
    id: "QUAL015",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Quality,
    severity: Severity::Warn,
    description: "Thin REST-proxy tool: an HTTP verb name with a `path` param and free-form or few params",
    run: thin_rest_proxy,
};

/// Properties whose value is a schema object. Boolean schemas (`true`/`false`) are skipped.
fn param_schemas(
    properties: &Map<String, Value>,
) -> impl Iterator<Item = (&String, &Map<String, Value>)> {
    properties
        .iter()
        .filter_map(|(name, schema)| Some((name, schema.as_object()?)))
}

fn param_description(schema: &Map<String, Value>) -> Option<&str> {
    let text = schema.get("description")?.as_str()?;
    (!text.trim().is_empty()).then_some(text)
}

fn join_names(names: &[&String]) -> String {
    names
        .iter()
        .map(|name| name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn param_no_description(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    tools(snapshot)
        .filter_map(|tool| {
            let missing: Vec<&String> = param_schemas(tool.properties()?)
                .filter(|(_, schema)| param_description(schema).is_none())
                .map(|(name, _)| name)
                .collect();
            if missing.is_empty() {
                return None;
            }
            let deduction = (rubric::PARAM_NO_DESCRIPTION * missing.len() as u32)
                .min(rubric::PARAM_NO_DESCRIPTION_CAP);
            Some(
                tool.finding(
                    rule,
                    format!(
                        "{} param(s) without description ({})",
                        missing.len(),
                        join_names(&missing)
                    ),
                )
                .with_fix("Add a \"description\" to each property in inputSchema")
                .with_spec_url(TOOLS_SPEC_URL)
                .with_pointer(tool.pointer("/inputSchema/properties"))
                .with_deduction(deduction),
            )
        })
        .collect()
}

/// Keywords that give a schema a type without a `type` field.
const TYPE_SUBSTITUTES: &[&str] = &["$ref", "anyOf", "oneOf", "allOf", "enum", "const"];

/// No `type`, or `type: object` with neither `properties` nor a typed `additionalProperties`.
fn is_untyped(schema: &Map<String, Value>) -> bool {
    match schema.get("type") {
        None => !TYPE_SUBSTITUTES.iter().any(|key| schema.contains_key(*key)),
        Some(Value::String(kind)) if kind == "object" => {
            !schema.contains_key("properties")
                && !schema
                    .get("additionalProperties")
                    .is_some_and(Value::is_object)
        }
        Some(_) => false,
    }
}

fn param_no_type(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    tools(snapshot)
        .filter_map(|tool| {
            let untyped: Vec<&String> = param_schemas(tool.properties()?)
                .filter(|(_, schema)| is_untyped(schema))
                .map(|(name, _)| name)
                .collect();
            if untyped.is_empty() {
                return None;
            }
            let deduction =
                (rubric::PARAM_NO_TYPE * untyped.len() as u32).min(rubric::PARAM_NO_TYPE_CAP);
            Some(
                tool.finding(
                    rule,
                    format!(
                        "{} param(s) without a usable type ({})",
                        untyped.len(),
                        join_names(&untyped)
                    ),
                )
                .with_fix(
                    "Give each property a \"type\", and list \"properties\" for object params",
                )
                .with_spec_url(TOOLS_SPEC_URL)
                .with_pointer(tool.pointer("/inputSchema/properties"))
                .with_deduction(deduction),
            )
        })
        .collect()
}

/// One option: a quoted or backticked value, or a short bare word.
const OPTION: &str = r#"["'`]?[\w.\-]{1,32}["'`]?"#;
/// Separator between options.
const SEP: &str = r"\s*(?:,|/|\||\bor\b)\s*";

/// A description that states a closed set of values: "one of: a, b", "options: x | y",
/// "possible values: ...", "either X or Y", "must be 'X' or 'Y'", or two quoted values
/// joined by a separator. The first group needs no further evidence; the weaker ones are
/// ignored when the text also gives examples.
static CLOSED_SET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"(?i)\bone of(?:\s+the following)?\s*:?\s*{OPTION}{SEP}{OPTION}|\b(?:possible|allowed|valid|accepted|supported) values\b(?:\s+are|\s+include)?\s*:?\s*{OPTION}{SEP}{OPTION}|\boptions\s*(?::|\bare\b)\s*{OPTION}{SEP}{OPTION}"#
    ))
    .expect("CLOSED_SET is a valid regex")
});

static CLOSED_SET_WEAK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"(?i)\beither\s+{OPTION}\s+or\s+{OPTION}|\bmust be\s+["'`][\w.\-]{{1,32}}["'`]\s+or\s+["'`][\w.\-]{{1,32}}["'`]"#
    ))
    .expect("CLOSED_SET_WEAK is a valid regex")
});

/// Two quoted values joined by a separator. Not trusted inside text with a `{`, which is
/// usually a JSON blob.
static QUOTED_PAIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"["'`][\w.\-]{{1,32}}["'`]{SEP}["'`][\w.\-]{{1,32}}["'`]"#
    ))
    .expect("QUOTED_PAIR is a valid regex")
});

/// Wording that gives examples rather than a closed set.
static EXAMPLE_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\be\.?g\b|\bi\.e\b|\bfor example\b|\bsuch as\b|\blike\b|\bexamples?\s*:")
        .expect("EXAMPLE_MARKER is a valid regex")
});

static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\w.\-]+").expect("WORD is a valid regex"));

/// Only this much of a description is read, so a pasted document cannot match by chance.
const MAX_SCANNED_CHARS: usize = 2_000;

/// Wording that says the values are not a closed set, or that the choice is between
/// parameters rather than values.
const NOT_A_CLOSED_SET: &[&str] = &["not exhaustive", "common values", "provide either"];

/// `either X or Y` style text is about other params when a token is a sibling property name.
fn names_other_params(matched: &str, siblings: &[&str]) -> bool {
    WORD.find_iter(matched).any(|word| {
        let word = word.as_str().to_lowercase();
        !matches!(word.as_str(), "either" | "or" | "must" | "be")
            && siblings.contains(&word.as_str())
    })
}

/// `siblings` are the lowercased names of the other properties of the same tool.
fn states_closed_set(text: &str, siblings: &[&str]) -> bool {
    let text: String = text.chars().take(MAX_SCANNED_CHARS).collect();
    let lower = text.to_lowercase();
    if NOT_A_CLOSED_SET.iter().any(|phrase| lower.contains(phrase)) {
        return false;
    }
    if CLOSED_SET.is_match(&text) {
        return true;
    }
    if EXAMPLE_MARKER.is_match(&text) {
        return false;
    }
    let weak = CLOSED_SET_WEAK
        .find_iter(&text)
        .any(|found| !names_other_params(found.as_str(), siblings));
    let pair = !text.contains('{')
        && QUOTED_PAIR
            .find_iter(&text)
            .any(|found| !names_other_params(found.as_str(), siblings));
    weak || pair
}

/// Only plain scalar params can be an enum: object, array and untyped params are skipped.
fn is_scalar_param(schema: &Map<String, Value>) -> bool {
    let scalar = |kind: &Value| {
        kind.as_str()
            .is_some_and(|kind| matches!(kind, "string" | "integer" | "number"))
    };
    match schema.get("type") {
        Some(Value::Array(kinds)) => {
            kinds.iter().any(scalar)
                && kinds
                    .iter()
                    .all(|kind| scalar(kind) || kind.as_str() == Some("null"))
        }
        Some(kind) => scalar(kind),
        None => false,
    }
}

fn enum_like_param(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    tools(snapshot)
        .flat_map(|tool| {
            let Some(properties) = tool.properties() else {
                return Vec::new();
            };
            param_schemas(properties)
                .filter(|(name, schema)| {
                    let expressed = ["enum", "const", "oneOf", "anyOf"]
                        .iter()
                        .any(|key| schema.contains_key(*key));
                    let siblings: Vec<String> = param_schemas(properties)
                        .map(|(other, _)| other.to_lowercase())
                        .filter(|other| *other != name.to_lowercase())
                        .collect();
                    let siblings: Vec<&str> = siblings.iter().map(String::as_str).collect();
                    !expressed
                        && is_scalar_param(schema)
                        && param_description(schema)
                            .is_some_and(|text| states_closed_set(text, &siblings))
                })
                .map(|(name, _)| {
                    tool.finding(rule, format!("Param `{name}` lists its options in text"))
                        .with_fix("Declare the allowed values with \"enum\" in the property schema")
                        .with_pointer(
                            tool.pointer(&format!(
                                "/inputSchema/properties/{}",
                                pointer_escape(name)
                            )),
                        )
                        .with_deduction(rubric::ENUM_LIKE_PARAM)
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn required_mismatch(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    tools(snapshot)
        .filter_map(|tool| {
            let schema = tool.input_schema()?;
            let properties = tool.properties();
            let required = schema.get("required").and_then(Value::as_array);

            let unknown: Vec<&str> = required
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|name| !properties.is_some_and(|props| props.contains_key(*name)))
                .collect();
            if !unknown.is_empty() {
                return Some(
                    tool.finding(
                        rule,
                        format!(
                            "`required` lists unknown properties ({})",
                            unknown.join(", ")
                        ),
                    )
                    .with_fix("Remove the names from `required` or add them to `properties`")
                    .with_spec_url(TOOLS_SPEC_URL)
                    .with_pointer(tool.pointer("/inputSchema/required"))
                    .with_deduction(rubric::REQUIRED_MISMATCH),
                );
            }

            let has_required = required.is_some_and(|list| !list.is_empty());
            let says_required = properties.is_some_and(|props| {
                param_schemas(props).any(|(_, schema)| {
                    param_description(schema)
                        .is_some_and(|text| words(text).iter().any(|word| word == "required"))
                })
            });
            (!has_required && says_required).then(|| {
                tool.finding(
                    rule,
                    "A param description says \"required\" but the schema has no `required` list",
                )
                .with_fix("List the mandatory params in `required` in inputSchema")
                .with_spec_url(TOOLS_SPEC_URL)
                .with_pointer(tool.pointer("/inputSchema"))
                .with_deduction(rubric::REQUIRED_MISMATCH)
            })
        })
        .collect()
}

fn loose_empty_schema(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    tools(snapshot)
        .filter_map(|tool| {
            let schema = tool.input_schema()?;
            if tool.properties().is_some_and(|props| !props.is_empty()) {
                return None;
            }
            let strict = schema.get("type").and_then(Value::as_str) == Some("object")
                && schema.get("additionalProperties") == Some(&Value::Bool(false));
            (!strict).then(|| {
                tool.finding(rule, "Tool takes no params but its schema allows any")
                    .with_fix("Use {\"type\": \"object\", \"additionalProperties\": false} as inputSchema")
                    .with_spec_url(TOOLS_SPEC_URL)
                    .with_pointer(tool.pointer("/inputSchema"))
                    .with_deduction(rubric::LOOSE_EMPTY_SCHEMA)
            })
        })
        .collect()
}

/// A tool named after an HTTP verb (`jira_get`, `post`) that takes the API path as a
/// string param plus a free-form object or at most three params in all.
fn thin_rest_proxy(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    tools(snapshot)
        .filter_map(|tool| {
            let name = tool.name()?;
            let last_word = name_words(name).pop()?;
            if !rubric::HTTP_VERBS.contains(&last_word.as_str()) {
                return None;
            }
            let props = tool.properties()?;
            let has_path = props.iter().any(|(key, schema)| {
                rubric::PATH_PARAMS.contains(&key.to_lowercase().as_str())
                    && schema.get("type").and_then(Value::as_str) == Some("string")
            });
            let free_form = param_schemas(props).any(|(_, schema)| {
                schema.get("type").and_then(Value::as_str) == Some("object")
                    && !schema.contains_key("properties")
            });
            (has_path && (free_form || props.len() <= rubric::THIN_PROXY_MAX_PARAMS)).then(|| {
                tool.finding(
                    rule,
                    "Generic REST-proxy tool: agents must know the API's paths and bodies",
                )
                .with_fix("Replace it with task-shaped tools (one per job, such as `get_issue` or `create_comment`) that take typed params")
                .with_spec_url(TOOLS_SPEC_URL)
                .with_pointer(tool.pointer("/inputSchema/properties"))
                .with_deduction(0)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Check;
    use crate::testutil::snapshot_with_tools;

    fn run(rule: &Rule, input_schema: Value) -> Vec<Finding> {
        rule.run(&snapshot_with_tools(vec![
            json!({ "name": "t", "inputSchema": input_schema }),
        ]))
    }

    #[test]
    fn qual005_flags_params_without_description_with_a_cap() {
        let props: Map<String, Value> = (0..8)
            .map(|i| (format!("p{i}"), json!({ "type": "string" })))
            .collect();
        let findings = run(&QUAL005, json!({ "type": "object", "properties": props }));
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].deduction, Some(25));
        let one = run(
            &QUAL005,
            json!({ "properties": { "a": { "type": "string" } } }),
        );
        assert_eq!(one[0].deduction, Some(5));
    }

    #[test]
    fn qual005_accepts_described_params() {
        let schema =
            json!({ "properties": { "a": { "type": "string", "description": "A thing." } } });
        assert!(run(&QUAL005, schema).is_empty());
    }

    #[test]
    fn qual006_flags_untyped_params_and_bare_objects() {
        let schema = json!({ "properties": {
            "a": { "description": "no type" },
            "b": { "type": "object" },
            "c": { "type": "string" }
        }});
        let findings = run(&QUAL006, schema);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].deduction, Some(10));
        assert!(findings[0].message.contains("a, b"));
    }

    #[test]
    fn qual006_accepts_typed_params_and_type_substitutes() {
        let schema = json!({ "properties": {
            "a": { "type": "object", "properties": { "x": { "type": "string" } } },
            "b": { "enum": ["x", "y"] },
            "c": { "anyOf": [{ "type": "string" }, { "type": "number" }] },
            "d": { "type": "object", "additionalProperties": { "type": "string" } }
        }});
        assert!(run(&QUAL006, schema).is_empty());
    }

    #[test]
    fn qual007_flags_closed_sets() {
        for text in [
            "One of: a, b, c",
            "Either fast or slow.",
            "Mode, 'read', 'write' or 'append'",
            "Use \"asc\" / \"desc\"",
            "Sort order, one of: asc, desc",
            "Status: 'open' or 'closed'",
            "Allowed values: draft | published | archived",
            "Pick one of a, b or c",
            "Options: x | y",
            "Options are x, y",
            "Possible values: low, high",
            "Valid values: `a`, `b`",
            "Must be 'json' or 'xml'",
        ] {
            let schema =
                json!({ "properties": { "m": { "type": "string", "description": text } } });
            assert_eq!(run(&QUAL007, schema).len(), 1, "should flag: {text}");
        }
    }

    #[test]
    fn qual007_ignores_examples_and_non_scalar_params() {
        for (kind, text) in [
            ("string", "Jira issue key (e.g., 'PROJ-123')"),
            ("string", "The project key, e.g. PROJ"),
            ("string", "Path to the file, for example ./docs/a.md"),
            ("string", "The content of the page in Markdown format"),
            ("string", "Base64-encoded file content"),
            ("string", "Display name such as 'My Board'"),
            ("string", "A label like 'a' or 'b'"),
            ("string", "Example: 'a', 'b'"),
            ("string", "Use the 'main' branch"),
            ("object", "Request body as JSON"),
            ("object", "Query parameters, e.g. {\"limit\": 10}"),
            ("object", "Optional extra fields such as priority"),
            ("object", "One of: a, b"),
            ("array", "One of: a, b"),
        ] {
            let schema = json!({ "properties": { "m": { "type": kind, "description": text } } });
            assert!(run(&QUAL007, schema).is_empty(), "should not flag: {text}");
        }
        let untyped = json!({ "properties": { "m": { "description": "One of: a, b" } } });
        assert!(run(&QUAL007, untyped).is_empty());
        let bare = json!({ "properties": { "request_field_values": { "type": "object" } } });
        assert!(run(&QUAL007, bare).is_empty());
    }

    #[test]
    fn qual007_ignores_choices_between_params_and_open_lists() {
        let siblings = json!({ "properties": {
            "content": { "type": "string", "description": "Either 'content' or 'content_file' must be provided" },
            "content_file": { "type": "string", "description": "Path of a file." },
            "text": { "type": "string", "description": "Provide either text or regex, not both" },
            "regex": { "type": "string", "description": "A pattern." },
        }});
        assert!(run(&QUAL007, siblings).is_empty());
        for text in [
            "common values include 'a', 'b', but this list is not exhaustive",
            "One of: a, b. The list is not exhaustive",
            "Provide either 'a' or 'b'",
            r#"JSON body {"mode": "fast", "kind": 'x' or 'y'}"#,
        ] {
            let schema =
                json!({ "properties": { "m": { "type": "string", "description": text } } });
            assert!(run(&QUAL007, schema).is_empty(), "should not flag: {text}");
        }
        // Only names of other properties excuse an either/or.
        let unrelated = json!({ "properties": {
            "m": { "type": "string", "description": "Either 'fast' or 'slow'" },
            "other": { "type": "string", "description": "Another param." },
        }});
        assert_eq!(run(&QUAL007, unrelated).len(), 1);
    }

    #[test]
    fn qual007_reads_only_the_start_of_a_description() {
        let padded = format!("{} One of: a, b", "x ".repeat(1_100));
        let schema = json!({ "properties": { "m": { "type": "string", "description": padded } } });
        assert!(run(&QUAL007, schema).is_empty());
    }

    #[test]
    fn qual007_accepts_real_enums_and_plain_text() {
        let with_enum = json!({ "properties": { "m": {
            "type": "string", "description": "One of: a, b", "enum": ["a", "b"] } } });
        assert!(run(&QUAL007, with_enum).is_empty());
        let plain = json!({ "properties": { "m": { "type": "string", "description": "The user's name" } } });
        assert!(run(&QUAL007, plain).is_empty());
    }

    #[test]
    fn qual008_flags_unknown_required_names() {
        let schema =
            json!({ "properties": { "a": { "type": "string" } }, "required": ["a", "ghost"] });
        let findings = run(&QUAL008, schema);
        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.contains("ghost"));
        assert_eq!(findings[0].deduction, Some(10));
    }

    #[test]
    fn qual008_flags_required_in_text_without_a_list() {
        let schema = json!({ "properties": { "a": { "type": "string", "description": "Required. The id." } } });
        assert_eq!(run(&QUAL008, schema).len(), 1);
    }

    #[test]
    fn qual008_accepts_consistent_schemas() {
        let schema = json!({ "properties": { "a": { "type": "string", "description": "Required. The id." } },
            "required": ["a"] });
        assert!(run(&QUAL008, schema).is_empty());
        let plain =
            json!({ "properties": { "a": { "type": "string", "description": "The id." } } });
        assert!(run(&QUAL008, plain).is_empty());
    }

    #[test]
    fn qual009_flags_loose_empty_schemas() {
        assert_eq!(run(&QUAL009, json!({ "type": "object" })).len(), 1);
        assert_eq!(
            run(&QUAL009, json!({ "type": "object", "properties": {} })).len(),
            1
        );
    }

    #[test]
    fn qual009_accepts_strict_empty_and_non_empty_schemas() {
        let strict = json!({ "type": "object", "additionalProperties": false });
        assert!(run(&QUAL009, strict).is_empty());
        let with_params = json!({ "type": "object", "properties": { "a": { "type": "string" } } });
        assert!(run(&QUAL009, with_params).is_empty());
    }

    #[test]
    fn qual015_flags_thin_rest_proxies() {
        let proxy = |name: &str, schema: Value| {
            QUAL015.run(&snapshot_with_tools(vec![
                json!({ "name": name, "inputSchema": schema }),
            ]))
        };
        let jira = json!({ "type": "object", "properties": {
            "path": { "type": "string" },
            "queryParams": { "type": "object" },
            "body": { "type": "object" },
            "jq": { "type": "string" }
        }});
        assert_eq!(proxy("jira_get", jira.clone()).len(), 1);
        assert_eq!(proxy("get", jira).len(), 1);
        let few = json!({ "properties": {
            "endpoint": { "type": "string" }, "id": { "type": "string" }
        }});
        assert_eq!(proxy("api-delete", few.clone()).len(), 1);
        assert_eq!(proxy("jiraPost", few.clone()).len(), 1);
        // The verb must be the last word.
        assert!(proxy("get_transcript", few).is_empty());
        // Many typed params and no free-form object.
        let wide = json!({ "properties": {
            "path": { "type": "string" }, "a": { "type": "string" },
            "b": { "type": "string" }, "c": { "type": "string" }
        }});
        assert!(proxy("jira_get", wide).is_empty());
        // Not a path param.
        assert!(
            proxy(
                "get_transcript",
                json!({ "properties": { "url": { "type": "string" } } })
            )
            .is_empty()
        );
        assert!(
            proxy(
                "read_file",
                json!({ "properties": { "path": { "type": "string" } } })
            )
            .is_empty()
        );
        assert!(
            proxy(
                "http_get",
                json!({ "properties": { "url": { "type": "string" } } })
            )
            .is_empty()
        );
    }
}
