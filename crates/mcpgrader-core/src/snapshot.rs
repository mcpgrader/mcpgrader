use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Everything the probe learned about one MCP server. Checks work only from this.
///
/// The `tools`, `prompts`, `resources` and `resourceTemplates` lists hold the
/// items as raw JSON so checks do not depend on any SDK's types.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Version of mcpgrader that produced this snapshot.
    pub mcpgrader_version: String,
    pub target: Target,
    pub server: ServerInfo,
    pub era: Era,
    /// Protocol version the connection settled on, e.g. `2026-07-28`.
    pub protocol_version: String,
    /// Server capabilities exactly as advertised.
    pub capabilities: Value,
    pub tools: Vec<Value>,
    /// A second, separate `tools/list` pass, taken right after the first. Only
    /// present when that pass fully succeeded; SEC009 compares it with `tools`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools_second_list: Option<Vec<Value>>,
    pub prompts: Vec<Value>,
    pub resources: Vec<Value>,
    pub resource_templates: Vec<Value>,
    pub timings: Timings,
    /// Last 64 KiB of the server's stderr (lossy UTF-8).
    pub stderr_tail: String,
    /// Fatal or important probe failures, e.g. `prompts/list failed: ...`. Build
    /// list failures with [`list_failure`] so grading can recognise them.
    pub errors: Vec<String>,
    /// Harmless remarks about the probe, e.g. a skipped second `tools/list`
    /// pass. They never affect the grade or the exit code.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// What the raw JSON-RPC probes saw. Absent for snapshots taken with
    /// `--no-raw`, or before raw probing existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<RawProbe>,
    /// What the opt-in tool-call fixtures measured. Empty unless the config file
    /// listed `[[probe.fixture]]` entries and the probe ran them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<CallResult>,
}

/// The outcome of the fixture calls for one tool. It never holds the arguments
/// or the text content of a result: both can carry secrets or user data.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallResult {
    pub tool: String,
    /// Wall-clock time of each call that got a result (`isError: true` included), in
    /// call order. The warm-up call, JSON-RPC errors, timeouts and calls cut short by
    /// the deadline are not samples.
    pub durations_ms: Vec<u64>,
    /// How many of the sampled calls returned a result with `isError: true`.
    pub is_error_count: u32,
    /// How many calls returned a JSON-RPC error.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rpc_error_count: u32,
    /// `structuredContent` of the first sampled call that returned one, kept in memory
    /// for SPEC004 only. It is never serialized, so `check --snapshot` cannot re-run SPEC004.
    #[serde(skip_serializing, default)]
    pub structured_content: Option<Value>,
    /// The first `structuredContent` was over 64 KiB and was dropped. Not serialized either.
    #[serde(skip_serializing, default)]
    pub structured_content_truncated: bool,
    /// JSON-RPC error codes the calls returned, in order, without repeats.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub error_codes: Vec<i64>,
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

/// The raw JSON-RPC probes sent in a short second session, after the normal
/// collection. Strings from the server are stored as received.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawProbe {
    /// The reply to a raw `server/discover`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discover: Option<RawReply>,
    /// One entry per raw `tools/list` call, in call order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools_lists: Vec<RawToolsList>,
    /// The reply to a `tools/list` sent without the required `_meta`. Modern servers only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_meta: Option<RawReply>,
    /// The reply to a `tools/list` POST whose `Mcp-Method` header named another method.
    /// Modern HTTP servers only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method_header_mismatch: Option<RawReply>,
    /// The reply to a `tools/list` POST sent without an `Mcp-Method` header.
    /// Modern HTTP servers only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method_header_missing: Option<RawReply>,
    /// The method of the raw request that was in flight when each `notifications/message`
    /// arrived, one entry per notification (none of the requests carried
    /// `io.modelcontextprotocol/logLevel`). Only method names, never notification content.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notifications_message: Vec<String>,
    /// The `error` object of a `resources/read` for a URI that does not exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_read_error: Option<Value>,
    /// Every JSON-RPC error code seen in the raw replies, in order, without repeats.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub error_codes: Vec<i64>,
}

/// One JSON-RPC reply: either a `result` or an `error`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawReply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
    /// HTTP status, for HTTP targets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
}

impl RawReply {
    /// The JSON-RPC error code, if the reply is an error with an integer code.
    pub fn error_code(&self) -> Option<i64> {
        self.error.as_ref()?.get("code")?.as_i64()
    }
}

/// A raw `tools/list` result, cut down to what the checks need.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawToolsList {
    /// Tool names in the order the server returned them.
    pub names: Vec<String>,
    /// Every top-level field of the result except `tools`.
    pub fields: Value,
}

/// The list methods the probe walks, as they appear in [`Snapshot::errors`].
pub const LIST_METHODS: [&str; 4] = [
    "tools/list",
    "prompts/list",
    "resources/list",
    "resources/templates/list",
];

/// The error string for a list method that failed: `<method> failed: <detail>`.
/// `detail` may be server-controlled text.
pub fn list_failure(method: &str, detail: &str) -> String {
    format!("{method} failed: {detail}")
}

/// The method of an error built by [`list_failure`]. Only a known method name at
/// the very start counts, so text a server controls (which only ever appears
/// after the prefix) cannot pass for a failed list.
pub fn failed_list_method(error: &str) -> Option<&'static str> {
    LIST_METHODS.into_iter().find(|method| {
        error
            .strip_prefix(method)
            .is_some_and(|rest| rest.starts_with(" failed: "))
    })
}

/// What was probed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Target {
    /// A local command speaking MCP over stdin/stdout.
    Stdio { command: Vec<String> },
    /// A Streamable HTTP endpoint.
    Http { url: String },
}

/// Name and version the server reported about itself.
///
/// Empty strings mean the server did not report them (see `Snapshot::errors`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub name: String,
    pub version: String,
    pub title: Option<String>,
}

/// Which protocol lifecycle the server answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Era {
    /// 2026-07-28 and later: `server/discover`, no `initialize`.
    Modern,
    /// Pre-2026-07-28: `initialize` handshake.
    Legacy,
    /// Server answers both lifecycles. Not detected yet.
    Dual,
}

/// The most the HTTP network baseline can be, in milliseconds. A slower `OPTIONS` answer may
/// be a server that is slow on every request, so it is not all taken as network distance.
pub const LIST_BASELINE_CAP_MS: u64 = 1_000;

/// How long things took, in milliseconds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Timings {
    /// From spawning the server to its first successful response. After a warm-up start
    /// when `startup_warm` is set.
    pub startup_ms: u64,
    /// Total time per list method (all pages), keyed by method, e.g. `tools/list`.
    /// For `tools/list` it is the median of `list_samples` runs.
    pub list_ms: BTreeMap<String, u64>,
    /// A warm-up start ran first, so `startup_ms` leaves out package-manager download time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub startup_warm: bool,
    /// The command is run through a package manager and `startup_ms` was not measured warm,
    /// so it includes the package-manager time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub startup_includes_package_manager: bool,
    /// HTTP only: fastest round trip of a request that costs the server nothing, in
    /// milliseconds, capped at `LIST_BASELINE_CAP_MS`. It is network distance, subtracted
    /// before PERF002 judges `tools/list`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_baseline_ms: Option<u64>,
    /// How many `tools/list` runs `list_ms["tools/list"]` is the median of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_samples: Option<u32>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sample() -> Snapshot {
        Snapshot {
            mcpgrader_version: "0.1.0".into(),
            target: Target::Stdio {
                command: vec!["node".into(), "server.js".into()],
            },
            server: ServerInfo {
                name: "demo".into(),
                version: "1.2.3".into(),
                title: Some("Demo".into()),
            },
            era: Era::Modern,
            protocol_version: "2026-07-28".into(),
            capabilities: json!({ "tools": {} }),
            tools: vec![json!({ "name": "echo", "inputSchema": { "type": "object" } })],
            tools_second_list: None,
            prompts: vec![],
            resources: vec![],
            resource_templates: vec![],
            timings: Timings {
                startup_ms: 120,
                list_ms: BTreeMap::from([("tools/list".to_string(), 8)]),
                ..Timings::default()
            },
            stderr_tail: "hello\n".into(),
            errors: vec!["prompts/list failed: boom".into()],
            notes: vec![],
            raw: None,
            calls: Vec::new(),
        }
    }

    #[test]
    fn structured_content_is_never_serialized() {
        let mut snapshot = sample();
        snapshot.calls.push(CallResult {
            tool: "echo".into(),
            durations_ms: vec![5],
            structured_content: Some(json!({ "secret": "SENTINEL" })),
            structured_content_truncated: true,
            ..CallResult::default()
        });
        let text = serde_json::to_string(&snapshot).unwrap();
        assert!(!text.contains("SENTINEL"), "{text}");
        assert!(!text.contains("tructuredContent"), "{text}");
        let back: Snapshot = serde_json::from_str(&text).unwrap();
        assert_eq!(back.calls[0].structured_content, None);
        assert!(!back.calls[0].structured_content_truncated);
    }

    #[test]
    fn round_trips_through_json() {
        let snapshot = sample();
        let text = serde_json::to_string(&snapshot).unwrap();
        let back: Snapshot = serde_json::from_str(&text).unwrap();
        assert_eq!(back, snapshot);
    }

    #[test]
    fn uses_camel_case_keys() {
        let value = serde_json::to_value(sample()).unwrap();
        assert_eq!(value["mcpgraderVersion"], "0.1.0");
        assert_eq!(value["protocolVersion"], "2026-07-28");
        assert_eq!(value["era"], "modern");
        assert_eq!(value["timings"]["startupMs"], 120);
        assert_eq!(value["timings"]["listMs"]["tools/list"], 8);
        assert_eq!(value["resourceTemplates"], json!([]));
        assert_eq!(value["stderrTail"], "hello\n");
        assert_eq!(
            value["target"],
            json!({ "type": "stdio", "command": ["node", "server.js"] })
        );
    }

    #[test]
    fn second_list_is_skipped_when_absent_and_camel_case_when_present() {
        let mut snapshot = sample();
        let value = serde_json::to_value(&snapshot).unwrap();
        assert!(value.get("toolsSecondList").is_none());
        // An old snapshot without the field still loads.
        let back: Snapshot = serde_json::from_value(value).unwrap();
        assert_eq!(back.tools_second_list, None);

        snapshot.tools_second_list = Some(vec![json!({ "name": "echo" })]);
        let value = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(value["toolsSecondList"], json!([{ "name": "echo" }]));
    }

    #[test]
    fn notes_are_skipped_when_empty_and_load_from_old_snapshots() {
        let mut snapshot = sample();
        let value = serde_json::to_value(&snapshot).unwrap();
        assert!(value.get("notes").is_none());
        let back: Snapshot = serde_json::from_value(value).unwrap();
        assert!(back.notes.is_empty());

        snapshot.notes = vec!["second pass skipped".into()];
        let value = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(value["notes"], json!(["second pass skipped"]));
    }

    #[test]
    fn raw_is_skipped_when_absent_and_camel_case_when_present() {
        let mut snapshot = sample();
        let value = serde_json::to_value(&snapshot).unwrap();
        assert!(value.get("raw").is_none());
        let back: Snapshot = serde_json::from_value(value).unwrap();
        assert_eq!(back.raw, None);

        snapshot.raw = Some(RawProbe {
            tools_lists: vec![RawToolsList {
                names: vec!["a".into()],
                fields: json!({ "ttlMs": 0 }),
            }],
            no_meta: Some(RawReply {
                error: Some(json!({ "code": -32602 })),
                http_status: Some(400),
                ..RawReply::default()
            }),
            error_codes: vec![-32602],
            ..RawProbe::default()
        });
        let value = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(value["raw"]["toolsLists"][0]["names"], json!(["a"]));
        assert_eq!(value["raw"]["noMeta"]["httpStatus"], 400);
        assert_eq!(value["raw"]["errorCodes"], json!([-32602]));
        assert!(value["raw"].get("discover").is_none());
        let back: Snapshot = serde_json::from_value(value).unwrap();
        assert_eq!(back, snapshot);
        assert_eq!(
            back.raw.unwrap().no_meta.unwrap().error_code(),
            Some(-32602)
        );
    }

    #[test]
    fn list_failures_are_recognised_by_their_method_prefix_only() {
        let error = list_failure("resources/templates/list", "timed out");
        assert_eq!(error, "resources/templates/list failed: timed out");
        assert_eq!(failed_list_method(&error), Some("resources/templates/list"));
        assert_eq!(
            failed_list_method("tools/list failed: x"),
            Some("tools/list")
        );
        // Server text after the prefix, or a lookalike prefix, does not count.
        assert_eq!(
            failed_list_method("server said: tools/list failed: x"),
            None
        );
        assert_eq!(failed_list_method("evil/list failed: x"), None);
        assert_eq!(failed_list_method("tools/list failed"), None);
        assert_eq!(failed_list_method("tools/listing failed: x"), None);
        assert_eq!(
            failed_list_method("second tools/list pass skipped: x"),
            None
        );
    }

    #[test]
    fn http_target_round_trips() {
        let target = Target::Http {
            url: "https://example.com/mcp".into(),
        };
        let back: Target = serde_json::from_value(serde_json::to_value(&target).unwrap()).unwrap();
        assert_eq!(back, target);
    }
}
