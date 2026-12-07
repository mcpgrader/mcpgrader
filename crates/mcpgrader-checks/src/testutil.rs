//! Helpers for unit tests: tiny inline snapshots.

use std::collections::BTreeMap;

use mcpgrader_core::{Era, Finding, ServerInfo, Snapshot, Target, Timings};
use serde_json::{Value, json};

pub fn snapshot_with_tools(tools: Vec<Value>) -> Snapshot {
    Snapshot {
        mcpgrader_version: "0.0.0".into(),
        target: Target::Stdio {
            command: vec!["test".into()],
        },
        server: ServerInfo {
            name: "test".into(),
            version: "1.0.0".into(),
            title: None,
        },
        era: Era::Legacy,
        protocol_version: "2025-11-25".into(),
        capabilities: json!({}),
        tools,
        tools_second_list: None,
        prompts: vec![],
        resources: vec![],
        resource_templates: vec![],
        timings: Timings {
            startup_ms: 0,
            list_ms: BTreeMap::new(),
            ..Timings::default()
        },
        stderr_tail: String::new(),
        errors: vec![],
        notes: vec![],
        raw: None,
        calls: Vec::new(),
    }
}

pub fn snapshot_with_prompts(prompts: Vec<Value>) -> Snapshot {
    Snapshot {
        prompts,
        ..snapshot_with_tools(vec![])
    }
}

/// A tool that is clean under every quality rule.
pub fn good_tool(name: &str) -> Value {
    json!({
        "name": name,
        "title": "Good tool",
        "description": "Searches the issue tracker for matching issues and returns a list of titles.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "Text to search for." }
            },
            "required": ["query"]
        },
        "annotations": { "readOnlyHint": true }
    })
}

/// The findings of one rule, e.g. `only(&findings, "QUAL001")`.
pub fn only<'a>(findings: &'a [Finding], id: &str) -> Vec<&'a Finding> {
    findings.iter().filter(|f| f.id == id).collect()
}
