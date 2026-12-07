//! Spec conformance checks: SPEC002 to SPEC006.
//!
//! Snapshots taken through rmcp normally pass SPEC002, because rmcp's types
//! already insist on a name and a schema. It matters for hand-made
//! `--snapshot` files and for the raw JSON-RPC mode planned for phase 4.

use std::collections::HashMap;

use mcpgrader_core::{Category, Finding, Severity, Snapshot, failed_list_method};
use serde_json::Value;

use crate::view::{ToolView, pointer_escape, tools};
use crate::{Rule, quality::TOOLS_SPEC_URL};

/// Spec page for the base protocol (naming rules and JSON-RPC shapes).
const BASIC_SPEC_URL: &str = "https://modelcontextprotocol.io/specification/2026-07-28/basic";

pub const SPEC002: Rule = Rule {
    id: "SPEC002",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Spec,
    severity: Severity::Error,
    description: "Tool needs a string `name` and an object `inputSchema` with root type object",
    run: tool_shape,
};

pub const SPEC003: Rule = Rule {
    id: "SPEC003",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Spec,
    severity: Severity::Error,
    description: "inputSchema/outputSchema must be valid JSON Schema and use only local `$ref`s",
    run: schema_validity,
};

pub const SPEC004: Rule = Rule {
    id: "SPEC004",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Spec,
    severity: Severity::Error,
    description: "structuredContent from a fixture call must conform to the tool's outputSchema (only with opt-in call fixtures)",
    run: output_conformance,
};

pub const SPEC005: Rule = Rule {
    id: "SPEC005",
    help_uri: Some(crate::quality::TOOLS_SPEC_URL),
    category: Category::Spec,
    severity: Severity::Warn,
    description: "Tool name must be 1 to 128 characters of A-Z a-z 0-9 _ . - and unique",
    run: tool_names,
};

pub const SPEC006: Rule = Rule {
    id: "SPEC006",
    help_uri: None,
    category: Category::Spec,
    severity: Severity::Warn,
    description: "A prompts or resources list failed although the capability is advertised (a failed tools/list fails the grade instead)",
    run: list_failures,
};

/// One warning per failed list other than `tools/list`, which caps the grade at F instead.
fn list_failures(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    snapshot
        .errors
        .iter()
        .filter_map(|error| failed_list_method(error))
        .filter(|method| *method != "tools/list")
        .map(|method| {
            rule.finding(format!(
                "{method} failed although the capability is advertised"
            ))
            .with_fix(
                "Answer the list request with an empty list, or stop advertising the capability.",
            )
        })
        .collect()
}

fn tool_shape(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let mut findings = Vec::new();
    for tool in tools(snapshot) {
        let mut problem = |severity: Severity, message: &str, fix: &str, pointer: String| {
            let mut finding = tool
                .finding(rule, message)
                .with_fix(fix)
                .with_spec_url(TOOLS_SPEC_URL)
                .with_pointer(pointer);
            finding.severity = severity;
            findings.push(finding);
        };

        if !tool.value.is_object() {
            problem(
                Severity::Error,
                "Tool entry is not a JSON object",
                "Return tools as objects",
                tool.pointer(""),
            );
            continue;
        }
        if tool.name().is_none() {
            problem(
                Severity::Error,
                "Tool has no string `name`",
                "Give every tool a unique string `name`",
                tool.pointer(""),
            );
        }
        match tool.value.get("inputSchema") {
            None => problem(
                Severity::Error,
                "Tool has no `inputSchema`",
                "Add an `inputSchema` object, e.g. {\"type\": \"object\"}",
                tool.pointer(""),
            ),
            Some(Value::Object(schema)) => match schema.get("type") {
                None => problem(
                    Severity::Warn,
                    "inputSchema root should declare \"type\": \"object\"",
                    "Set the root of inputSchema to {\"type\": \"object\"}",
                    tool.pointer("/inputSchema"),
                ),
                Some(kind) if kind.as_str() != Some("object") => problem(
                    Severity::Error,
                    &format!("inputSchema root `type` must be \"object\", found {kind}"),
                    "Set the root of inputSchema to {\"type\": \"object\"}",
                    tool.pointer("/inputSchema/type"),
                ),
                Some(_) => {}
            },
            Some(_) => problem(
                Severity::Error,
                "`inputSchema` must be a JSON object",
                "Make inputSchema a JSON Schema object with root type \"object\"",
                tool.pointer("/inputSchema"),
            ),
        }
    }
    findings
}

/// JSON Schema dialects whose meta-schema we can check offline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialect {
    Draft4,
    Draft6,
    Draft7,
    Draft201909,
    Draft202012,
}

impl Dialect {
    fn label(self) -> &'static str {
        match self {
            Dialect::Draft4 => "draft-04",
            Dialect::Draft6 => "draft-06",
            Dialect::Draft7 => "draft-07",
            Dialect::Draft201909 => "2019-09",
            Dialect::Draft202012 => "2020-12",
        }
    }

    /// Dialect named by a `$schema` URI. A trailing `#` and `http`/`https` are ignored.
    fn from_uri(uri: &str) -> Option<Dialect> {
        let uri = uri.trim().trim_end_matches('#');
        let uri = uri
            .strip_prefix("https://")
            .or_else(|| uri.strip_prefix("http://"))?;
        match uri {
            "json-schema.org/draft-04/schema" => Some(Dialect::Draft4),
            "json-schema.org/draft-06/schema" => Some(Dialect::Draft6),
            "json-schema.org/draft-07/schema" => Some(Dialect::Draft7),
            "json-schema.org/draft/2019-09/schema" => Some(Dialect::Draft201909),
            "json-schema.org/draft/2020-12/schema" => Some(Dialect::Draft202012),
            _ => None,
        }
    }

    /// Check `schema` against this dialect's meta-schema. The meta-schemas are
    /// compiled into the `jsonschema` crate, and this crate is built without its
    /// HTTP and file resolvers, so nothing is ever fetched.
    fn validate(self, schema: &Value) -> Result<(), String> {
        let result = match self {
            Dialect::Draft4 => jsonschema::draft4::meta::validate(schema),
            Dialect::Draft6 => jsonschema::draft6::meta::validate(schema),
            Dialect::Draft7 => jsonschema::draft7::meta::validate(schema),
            Dialect::Draft201909 => jsonschema::draft201909::meta::validate(schema),
            Dialect::Draft202012 => jsonschema::draft202012::meta::validate(schema),
        };
        // The error borrows from `schema`, so turn it into an owned String here.
        result.map_err(|error| {
            let location = error.instance_path().to_string();
            if location.is_empty() {
                error.to_string()
            } else {
                format!("{error} (at {location})")
            }
        })
    }
}

impl Dialect {
    /// Where `instance` first fails `schema` under this dialect, as the schema path
    /// and the failing keyword, e.g. `#/properties/items/type (type)`. It never holds
    /// an instance path or value, because the instance is response data. `Ok(None)`
    /// when it conforms, `Err` when the schema cannot be compiled (SPEC003 reports that).
    fn first_violation(self, schema: &Value, instance: &Value) -> Result<Option<String>, ()> {
        let validator = match self {
            Dialect::Draft4 => jsonschema::draft4::new(schema),
            Dialect::Draft6 => jsonschema::draft6::new(schema),
            Dialect::Draft7 => jsonschema::draft7::new(schema),
            Dialect::Draft201909 => jsonschema::draft201909::new(schema),
            Dialect::Draft202012 => jsonschema::draft202012::new(schema),
        }
        .map_err(|_| ())?;
        Ok(validator
            .iter_errors(instance)
            .next()
            .map(|error| format!("#{} ({})", error.schema_path(), error.kind().keyword())))
    }
}

/// Keys whose values are data, not schemas, so `$ref` inside them is not a reference.
const DATA_KEYWORDS: &[&str] = &["enum", "const", "default", "examples"];

/// Keywords whose value is an object of schemas keyed by user-chosen names, so
/// a key there such as `default` is a name, not the keyword.
const NAMED_SCHEMA_MAPS: &[&str] = &["properties", "$defs", "definitions", "patternProperties"];

/// Collect pointers (relative to `schema`) of every `$ref` that is not local.
///
/// `keys_are_names` is true when `schema` is one of the `NAMED_SCHEMA_MAPS`
/// objects: its keys are names, so none of them is a keyword.
fn remote_refs(
    schema: &Value,
    path: &str,
    keys_are_names: bool,
    found: &mut Vec<(String, String)>,
) {
    match schema {
        Value::Object(map) => {
            if !keys_are_names
                && let Some(target) = map.get("$ref").and_then(Value::as_str)
                && !target.starts_with('#')
            {
                found.push((format!("{path}/$ref"), target.to_string()));
            }
            for (key, value) in map {
                if !keys_are_names && DATA_KEYWORDS.contains(&key.as_str()) {
                    continue;
                }
                let child_keys_are_names =
                    !keys_are_names && NAMED_SCHEMA_MAPS.contains(&key.as_str());
                let child_path = format!("{path}/{}", pointer_escape(key));
                remote_refs(value, &child_path, child_keys_are_names, found);
            }
        }
        Value::Array(items) => {
            for (index, value) in items.iter().enumerate() {
                remote_refs(value, &format!("{path}/{index}"), false, found);
            }
        }
        _ => {}
    }
}

fn check_schema(rule: &Rule, tool: &ToolView, field: &str, schema: &Value) -> Vec<Finding> {
    let base = tool.pointer(&format!("/{field}"));
    let mut findings = Vec::new();

    let declared = schema.get("$schema").and_then(Value::as_str);
    let dialect = match declared {
        None => Some(Dialect::Draft202012),
        Some(uri) => Dialect::from_uri(uri),
    };
    match (dialect, declared) {
        (Some(dialect), _) => {
            if let Err(message) = dialect.validate(schema) {
                findings.push(
                    tool.finding(
                        rule,
                        format!(
                            "{field} is not valid JSON Schema {}: {message}",
                            dialect.label()
                        ),
                    )
                    .with_fix(
                        "Fix the schema so it validates against its declared `$schema` dialect",
                    )
                    .with_spec_url(TOOLS_SPEC_URL)
                    .with_pointer(base.clone()),
                );
            }
        }
        (None, uri) => {
            let mut finding = tool
                .finding(
                    rule,
                    format!(
                        "{field} declares an unsupported `$schema` dialect ({}), so it was not validated",
                        uri.unwrap_or_default()
                    ),
                )
                .with_fix("Use JSON Schema draft-07, 2019-09 or 2020-12 (the MCP default)")
                .with_spec_url(TOOLS_SPEC_URL)
                .with_pointer(format!("{base}/$schema"));
            finding.severity = Severity::Warn;
            findings.push(finding);
        }
    }

    let mut refs = Vec::new();
    remote_refs(schema, "", false, &mut refs);
    for (relative, target) in refs {
        findings.push(
            tool.finding(
                rule,
                format!("{field} uses a non-local `$ref` ({target}); mcpgrader never fetches remote schemas"),
            )
            .with_fix("Inline the referenced schema or use a local `#/$defs/...` reference")
            .with_spec_url(TOOLS_SPEC_URL)
            .with_pointer(format!("{base}{relative}")),
        );
    }
    findings
}

fn schema_validity(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let mut findings = Vec::new();
    for tool in tools(snapshot) {
        // A missing or non-object inputSchema is SPEC002's problem.
        if let Some(schema) = tool.value.get("inputSchema").filter(|s| s.is_object()) {
            findings.extend(check_schema(rule, &tool, "inputSchema", schema));
        }
        if let Some(schema) = tool.value.get("outputSchema").filter(|s| !s.is_null()) {
            findings.extend(check_schema(rule, &tool, "outputSchema", schema));
        }
    }
    findings
}

fn output_conformance(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (index, call) in snapshot.calls.iter().enumerate() {
        let Some(content) = &call.structured_content else {
            continue;
        };
        let Some(tool) = tools(snapshot).find(|tool| tool.name() == Some(call.tool.as_str()))
        else {
            continue;
        };
        let Some(schema) = tool.value.get("outputSchema").filter(|s| s.is_object()) else {
            continue;
        };
        // An unsupported dialect is SPEC003's warning, so there is nothing to validate against.
        let dialect = match schema.get("$schema").and_then(Value::as_str) {
            None => Dialect::Draft202012,
            Some(uri) => match Dialect::from_uri(uri) {
                Some(dialect) => dialect,
                None => continue,
            },
        };
        if let Ok(Some(location)) = dialect.first_violation(schema, content) {
            findings.push(
                tool.finding(
                    rule,
                    format!(
                        "structuredContent from a fixture call fails outputSchema (JSON Schema {}) at {location}",
                        dialect.label()
                    ),
                )
                .with_fix("Make the tool's structuredContent conform to its outputSchema, or correct the schema")
                .with_spec_url(TOOLS_SPEC_URL)
                .with_pointer(format!("/calls/{index}")),
            );
        }
    }
    findings
}

fn tool_names(rule: &Rule, snapshot: &Snapshot) -> Vec<Finding> {
    let mut findings = Vec::new();
    // First position of each name, to report duplicates.
    let mut first_seen: HashMap<&str, usize> = HashMap::new();
    for tool in tools(snapshot) {
        // A missing name is SPEC002's problem.
        let Some(name) = tool.name() else { continue };
        let pointer = tool.pointer("/name");
        let chars = name.chars().count();
        if !(1..=128).contains(&chars) {
            findings.push(
                tool.finding(
                    rule,
                    format!("Tool name is {chars} characters long, allowed is 1 to 128"),
                )
                .with_fix("Use a name of 1 to 128 characters")
                .with_spec_url(BASIC_SPEC_URL)
                .with_pointer(pointer.clone()),
            );
        }
        if !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
        {
            findings.push(
                tool.finding(
                    rule,
                    format!("Tool name `{name}` has characters outside A-Z a-z 0-9 _ . -"),
                )
                .with_fix("Remove spaces, commas and other special characters from the name")
                .with_spec_url(BASIC_SPEC_URL)
                .with_pointer(pointer.clone()),
            );
        }
        match first_seen.get(name) {
            Some(first) => findings.push(
                tool.finding(
                    rule,
                    format!("Tool name `{name}` is also used by tools[{first}]"),
                )
                .with_fix("Give every tool a unique name")
                .with_spec_url(BASIC_SPEC_URL)
                .with_pointer(pointer),
            ),
            None => {
                first_seen.insert(name, tool.index);
            }
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Check;
    use crate::testutil::snapshot_with_tools;

    fn run(rule: &Rule, tools: Vec<Value>) -> Vec<Finding> {
        rule.run(&snapshot_with_tools(tools))
    }

    fn with_call(output_schema: Value, content: Option<Value>) -> Snapshot {
        let mut snapshot = snapshot_with_tools(vec![json!({
            "name": "search",
            "inputSchema": { "type": "object" },
            "outputSchema": output_schema
        })]);
        snapshot.calls.push(mcpgrader_core::CallResult {
            tool: "search".into(),
            durations_ms: vec![1],
            structured_content: content,
            ..Default::default()
        });
        snapshot
    }

    #[test]
    fn spec004_flags_structured_content_that_breaks_the_output_schema() {
        let schema = json!({
            "type": "object",
            "properties": { "count": { "type": "integer" } },
            "required": ["count"]
        });
        let bad = with_call(schema.clone(), Some(json!({ "count": "SENTINEL" })));
        let found = SPEC004.run(&bad);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].severity, Severity::Error);
        assert!(
            found[0]
                .message
                .contains("at #/properties/count/type (type)"),
            "{}",
            found[0].message
        );
        assert!(!found[0].message.contains("SENTINEL"));
        assert!(!found[0].message.contains("/count)"));
        assert!(
            SPEC004
                .run(&with_call(schema.clone(), Some(json!({ "count": 3 }))))
                .is_empty()
        );
        assert!(SPEC004.run(&with_call(schema, None)).is_empty());
    }

    #[test]
    fn spec004_never_prints_object_keys_from_the_response() {
        let schema = json!({ "type": "object", "additionalProperties": false });
        let bad = with_call(
            schema,
            Some(json!({ "SENTINEL-KEY": { "SENTINEL-VALUE": 1 } })),
        );
        let found = SPEC004.run(&bad);
        assert_eq!(found.len(), 1);
        assert!(
            found[0]
                .message
                .contains("#/additionalProperties (additionalProperties)")
        );
        assert!(!found[0].message.contains("SENTINEL"));
    }

    #[test]
    fn spec004_honours_the_declared_dialect_and_skips_unknown_ones() {
        let draft4 = json!({ "$schema": "http://json-schema.org/draft-04/schema#", "type": "object", "required": ["a"] });
        assert_eq!(SPEC004.run(&with_call(draft4, Some(json!({})))).len(), 1);
        let unknown = json!({ "$schema": "https://example.com/custom", "type": "string" });
        assert!(SPEC004.run(&with_call(unknown, Some(json!({})))).is_empty());
    }

    #[test]
    fn spec002_flags_missing_name_and_bad_schemas() {
        let findings = run(
            &SPEC002,
            vec![
                json!({ "inputSchema": { "type": "object" } }),
                json!({ "name": "no_schema" }),
                json!({ "name": "null_schema", "inputSchema": null }),
                json!({ "name": "bad_root", "inputSchema": { "type": "array" } }),
                json!("not an object"),
            ],
        );
        assert_eq!(findings.len(), 5);
        assert!(findings.iter().all(|f| f.severity == Severity::Error));
        assert_eq!(
            findings[3].json_pointer.as_deref(),
            Some("/tools/3/inputSchema/type")
        );
    }

    #[test]
    fn spec002_accepts_valid_tools() {
        let findings = run(
            &SPEC002,
            vec![json!({ "name": "a", "inputSchema": { "type": "object" } })],
        );
        assert!(findings.is_empty());
    }

    #[test]
    fn spec002_warns_when_the_root_type_is_missing() {
        let findings = run(
            &SPEC002,
            vec![json!({ "name": "b", "inputSchema": { "properties": {} } })],
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, Severity::Warn);
        assert!(findings[0].message.contains("\"type\": \"object\""));
        assert_eq!(
            findings[0].json_pointer.as_deref(),
            Some("/tools/0/inputSchema")
        );
    }

    #[test]
    fn spec003_flags_invalid_schemas() {
        let findings = run(
            &SPEC003,
            vec![json!({ "name": "a", "inputSchema": { "type": "banana" } })],
        );
        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.contains("2020-12"));
        let draft7 = run(
            &SPEC003,
            vec![json!({ "name": "a", "inputSchema": {
                "$schema": "http://json-schema.org/draft-07/schema#", "type": 5 } })],
        );
        assert_eq!(draft7.len(), 1);
        assert!(draft7[0].message.contains("draft-07"));
    }

    #[test]
    fn spec003_validates_output_schemas_too() {
        let findings = run(
            &SPEC003,
            vec![json!({ "name": "a", "inputSchema": { "type": "object" },
                "outputSchema": { "type": "banana" } })],
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(
            findings[0].json_pointer.as_deref(),
            Some("/tools/0/outputSchema")
        );
    }

    #[test]
    fn spec003_flags_remote_refs_but_not_local_ones() {
        let schema = json!({
            "type": "object",
            "$defs": { "id": { "type": "string" } },
            "properties": {
                "a": { "$ref": "#/$defs/id" },
                "b": { "$ref": "https://example.com/schemas/b.json" },
                "c": { "type": "string", "default": { "$ref": "https://example.com/not-a-ref" } }
            }
        });
        let findings = run(
            &SPEC003,
            vec![json!({ "name": "a", "inputSchema": schema })],
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(
            findings[0].json_pointer.as_deref(),
            Some("/tools/0/inputSchema/properties/b/$ref")
        );
    }

    #[test]
    fn spec003_finds_remote_refs_under_properties_named_like_keywords() {
        let schema = json!({
            "type": "object",
            "properties": {
                "default": { "$ref": "https://example.com/a.json" },
                "enum": { "type": "string" },
                "const": { "type": "object", "properties": {
                    "examples": { "$ref": "https://example.com/b.json" } } }
            },
            "$defs": { "enum": { "$ref": "https://example.com/c.json" } },
            "definitions": { "default": { "$ref": "https://example.com/d.json" } },
            "patternProperties": { "^x": { "$ref": "https://example.com/e.json" } }
        });
        let findings = run(
            &SPEC003,
            vec![json!({ "name": "a", "inputSchema": schema })],
        );
        assert_eq!(findings.len(), 5, "{findings:?}");
    }

    #[test]
    fn spec003_warns_on_unsupported_dialects_instead_of_failing() {
        let findings = run(
            &SPEC003,
            vec![json!({ "name": "a", "inputSchema": {
                "$schema": "https://example.com/my-dialect", "type": "object" } })],
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].severity, Severity::Warn);
    }

    #[test]
    fn spec003_accepts_valid_schemas_and_ignores_non_object_input_schemas() {
        let ok = json!({ "name": "a", "inputSchema": {
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object", "properties": { "q": { "type": "string" } } } });
        assert!(run(&SPEC003, vec![ok]).is_empty());
        assert!(run(&SPEC003, vec![json!({ "name": "a", "inputSchema": null })]).is_empty());
    }

    #[test]
    fn spec005_flags_bad_names_and_duplicates() {
        let findings = run(
            &SPEC005,
            vec![
                json!({ "name": "has space" }),
                json!({ "name": "a,b" }),
                json!({ "name": "" }),
                json!({ "name": "x".repeat(129) }),
                json!({ "name": "dup" }),
                json!({ "name": "dup" }),
            ],
        );
        // "" is only too short; the 129 chars name is only too long.
        assert_eq!(findings.len(), 5);
        assert!(findings.iter().all(|f| f.severity == Severity::Warn));
        assert!(findings[4].message.contains("tools[4]"));
    }

    #[test]
    fn spec005_accepts_kebab_snake_and_dotted_names() {
        let findings = run(
            &SPEC005,
            vec![
                json!({ "name": "get-sum" }),
                json!({ "name": "get_sum.v2" }),
                json!({ "name": "A1" }),
            ],
        );
        assert!(findings.is_empty());
    }

    #[test]
    fn spec006_warns_for_failed_lists_other_than_tools() {
        let mut snapshot = snapshot_with_tools(vec![]);
        snapshot.errors = vec![
            "resources/list failed: -32601 method not found".into(),
            "tools/list failed: timed out".into(),
            "prompts/list failed: boom".into(),
        ];
        let findings = SPEC006.run(&snapshot);
        let messages: Vec<_> = findings.iter().map(|f| f.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "resources/list failed although the capability is advertised",
                "prompts/list failed although the capability is advertised"
            ]
        );
        assert!(findings.iter().all(|f| f.severity == Severity::Warn));
    }
}
