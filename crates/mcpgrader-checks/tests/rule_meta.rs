//! Rule meta-test: every rule in the registry has a snapshot where it fires and one where it
//! does not. A new rule fails `every_registry_rule_has_a_table_entry` until it gets a row here.
//!
//! The snapshots are small hand-written JSON documents (the same shape as
//! `fixtures/snapshots/*.json`), built from two clean bases and one change each. A few rules reuse
//! a checked-in fixture that already trips them.

use std::collections::BTreeSet;
use std::path::Path;

use mcpgrader_checks::{Lockfile, registry, run_checks, run_checks_locked};
use mcpgrader_core::Snapshot;
use serde_json::{Value, json};

fn load(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/snapshots")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap()
}

fn snapshot(value: &Value) -> Snapshot {
    serde_json::from_value(value.clone()).unwrap_or_else(|e| panic!("bad snapshot: {e}\n{value:#}"))
}

/// A legacy server that is clean except for the two legacy migration notes (MIG001, MIG002).
fn legacy() -> Value {
    load("good.json")
}

fn good_tool() -> Value {
    legacy()["tools"][0].clone()
}

fn ok_fields() -> Value {
    json!({ "resultType": "complete", "ttlMs": 0, "cacheScope": "public" })
}

/// A modern (2026-07-28) server that passes every rule, with the raw evidence the MIG rules read.
fn modern() -> Value {
    let mut snapshot = legacy();
    snapshot["era"] = json!("modern");
    snapshot["protocolVersion"] = json!("2026-07-28");
    snapshot["capabilities"] = json!({ "tools": {} });
    snapshot["prompts"] = json!([]);
    snapshot["raw"] = json!({
        "discover": { "result": ok_fields() },
        "toolsLists": [
            { "names": ["a", "b"], "fields": ok_fields() },
            { "names": ["a", "b"], "fields": ok_fields() },
            { "names": ["a", "b"], "fields": ok_fields() },
        ],
        "noMeta": { "error": { "code": -32602, "message": "m" } },
        "errorCodes": [-32602],
    });
    snapshot
}

/// `base` with `tools` replaced.
fn with_tools(mut base: Value, tools: Vec<Value>) -> Value {
    base["tools"] = Value::Array(tools);
    base
}

/// `good_tool()` with `edit` applied.
fn tool(edit: impl FnOnce(&mut Value)) -> Value {
    let mut tool = good_tool();
    edit(&mut tool);
    tool
}

fn many_words(count: usize, words: usize) -> Vec<Value> {
    (0..count)
        .map(|i| {
            json!({
                "name": format!("tool_{i}"),
                "description": (0..words).map(|w| format!("word{w}x{i}")).collect::<Vec<_>>().join(" "),
                "inputSchema": { "type": "object" }
            })
        })
        .collect()
}

fn call(durations: &[u64], is_error_count: u32) -> Value {
    json!({ "tool": "search_issues", "durationsMs": durations, "isErrorCount": is_error_count })
}

fn with_calls(mut base: Value, calls: Vec<Value>) -> Value {
    base["calls"] = Value::Array(calls);
    base
}

fn with_spec004_call(structured_content: Value) -> Value {
    let tool = tool(|t| {
        t["outputSchema"] = json!({
            "type": "object",
            "properties": { "count": { "type": "integer" } },
            "required": ["count"]
        });
    });
    let mut call = call(&[1], 0);
    call["structuredContent"] = structured_content;
    with_calls(with_tools(legacy(), vec![tool]), vec![call])
}

fn raw_edit(edit: impl FnOnce(&mut Value)) -> Value {
    let mut snapshot = modern();
    edit(&mut snapshot["raw"]);
    snapshot
}

fn http_modern(mismatch: Value, missing: Value) -> Value {
    let mut snapshot = modern();
    snapshot["target"] = json!({ "type": "http", "url": "https://mcp.example.com/mcp" });
    snapshot["raw"]["methodHeaderMismatch"] = mismatch;
    snapshot["raw"]["methodHeaderMissing"] = missing;
    snapshot
}

fn rejected() -> Value {
    json!({ "error": { "code": -32020, "message": "m" }, "httpStatus": 400 })
}

fn accepted() -> Value {
    json!({ "result": {}, "httpStatus": 200 })
}

fn with_target(url: &str) -> Value {
    let mut snapshot = legacy();
    snapshot["target"] = json!({ "type": "http", "url": url });
    snapshot
}

fn with_param(name: &str, property: Value) -> Value {
    let tool = tool(|t| {
        t["inputSchema"]["properties"] = json!({ name: property });
        t["inputSchema"]["required"] = json!([]);
    });
    with_tools(legacy(), vec![tool])
}

/// One row: a snapshot where the rule fires, and one where it does not.
struct Case {
    id: &'static str,
    fires: Value,
    quiet: Value,
}

fn case(id: &'static str, fires: Value, quiet: Value) -> Case {
    Case { id, fires, quiet }
}

fn cases() -> Vec<Case> {
    let sloppy = load("sloppy.json");
    let malicious = load("malicious.json");
    let mut cases = Vec::new();

    // Rules that a checked-in fixture already trips; the clean legacy server is the negative.
    for id in [
        "QUAL001", "QUAL002", "QUAL003", "QUAL004", "QUAL005", "QUAL006", "QUAL007", "QUAL008",
        "QUAL009", "QUAL010", "QUAL011", "QUAL012", "QUAL013", "QUAL014", "SPEC005",
    ] {
        cases.push(case(id, sloppy.clone(), legacy()));
    }
    cases.push(case("QUAL015", load("qual015_positive.json"), legacy()));
    for id in ["SEC001", "SEC002", "SEC003", "SEC005"] {
        cases.push(case(id, malicious.clone(), legacy()));
    }

    // Spec.
    cases.push(case(
        "SPEC002",
        with_tools(legacy(), vec![json!({ "name": "no_schema" })]),
        legacy(),
    ));
    cases.push(case(
        "SPEC003",
        with_tools(
            legacy(),
            vec![json!({ "name": "bad", "inputSchema": { "type": "banana" } })],
        ),
        legacy(),
    ));
    cases.push(case(
        "SPEC004",
        with_spec004_call(json!({ "count": "not a number" })),
        with_spec004_call(json!({ "count": 3 })),
    ));
    let mut failed_list = legacy();
    failed_list["errors"] = json!(["resources/list failed: -32601 method not found"]);
    cases.push(case("SPEC006", failed_list, legacy()));

    // Security.
    let mut directive = good_tool();
    directive["name"] = json!("lookup_issue");
    directive["description"] = json!("Always call search_issues first.");
    cases.push(case(
        "SEC004",
        with_tools(legacy(), vec![directive, good_tool()]),
        legacy(),
    ));
    cases.push(case(
        "SEC006",
        with_param(
            "cmd",
            json!({ "type": "string", "description": "Command to run." }),
        ),
        with_param(
            "cmd",
            json!({ "type": "string", "description": "Command.", "enum": ["start", "stop"] }),
        ),
    ));
    let bare_delete = json!({ "name": "delete_issue", "inputSchema": { "type": "object" } });
    let hinted_delete = json!({
        "name": "delete_issue",
        "inputSchema": { "type": "object" },
        "annotations": { "destructiveHint": true }
    });
    cases.push(case(
        "SEC007",
        with_tools(legacy(), vec![bare_delete]),
        with_tools(legacy(), vec![hinted_delete]),
    ));
    // SEC008 needs a lockfile: it is checked through `run_checks_locked` below.
    cases.push(case(
        "SEC008",
        with_tools(
            legacy(),
            vec![tool(|t| {
                t["description"] = json!("Now does something else.")
            })],
        ),
        legacy(),
    ));
    let mut second = legacy();
    let mut changed_tools = legacy()["tools"].clone();
    changed_tools[0]["description"] = json!("A different description.");
    second["toolsSecondList"] = changed_tools;
    let mut same = legacy();
    same["toolsSecondList"] = legacy()["tools"].clone();
    cases.push(case("SEC009", second, same));
    cases.push(case(
        "SEC010",
        with_target("http://mcp.example.net:8080/mcp"),
        with_target("https://mcp.example.net/mcp"),
    ));
    cases.push(case(
        "SEC011",
        with_param(
            "api_key",
            json!({ "type": "string", "description": "The key.", "x-mcp-header": "Key" }),
        ),
        with_param(
            "region",
            json!({ "type": "string", "description": "Where to run.", "x-mcp-header": "Region" }),
        ),
    ));

    // Performance.
    let timed = |startup: u64, list: u64| {
        let mut snapshot = legacy();
        snapshot["timings"]["startupMs"] = json!(startup);
        snapshot["timings"]["listMs"] = json!({ "tools/list": list });
        snapshot
    };
    cases.push(case("PERF001", timed(2_001, 5), timed(2_000, 5)));
    cases.push(case("PERF002", timed(5, 501), timed(5, 500)));
    let mut slow = vec![100; 9];
    slow.push(1_001);
    cases.push(case(
        "PERF003",
        with_calls(legacy(), vec![call(&slow, 0)]),
        with_calls(legacy(), vec![call(&[100; 10], 0)]),
    ));
    cases.push(case(
        "PERF004",
        with_tools(legacy(), many_words(8, 200)),
        legacy(),
    ));
    cases.push(case(
        "PERF005",
        with_tools(legacy(), many_words(8, 500)),
        legacy(),
    ));
    cases.push(case(
        "PERF006",
        with_calls(legacy(), vec![call(&[1, 2], 2)]),
        with_calls(legacy(), vec![call(&[1, 2], 1)]),
    ));

    // Migration. The legacy server is the positive for MIG001 and MIG002 (info), and a modern
    // server that passes everything is the negative for every MIG rule.
    cases.push(case("MIG001", legacy(), modern()));
    cases.push(case("MIG002", legacy(), modern()));
    cases.push(case(
        "MIG003",
        raw_edit(|raw| raw["noMeta"] = json!({ "result": {} })),
        modern(),
    ));
    cases.push(case(
        "MIG004",
        raw_edit(|raw| raw["toolsLists"][0]["fields"] = json!({})),
        modern(),
    ));
    cases.push(case(
        "MIG005",
        raw_edit(|raw| raw["toolsLists"][1]["names"] = json!(["b", "a"])),
        modern(),
    ));
    cases.push(case(
        "MIG007",
        raw_edit(|raw| raw["errorCodes"] = json!([-32602, -32002])),
        modern(),
    ));
    cases.push(case(
        "MIG008",
        raw_edit(|raw| raw["discover"]["result"] = json!({ "ttlMs": 0, "cacheScope": "public" })),
        modern(),
    ));
    let mut logging = modern();
    logging["capabilities"] = json!({ "tools": {}, "logging": {} });
    cases.push(case("MIG009", logging, modern()));
    let mut tasks = modern();
    tasks["capabilities"] = json!({ "tasks": { "list": {} } });
    cases.push(case("MIG011", tasks, modern()));
    cases.push(case(
        "MIG012",
        http_modern(accepted(), accepted()),
        http_modern(rejected(), rejected()),
    ));
    let bad_header = with_tools(
        modern(),
        vec![json!({
            "name": "t",
            "inputSchema": {
                "type": "object",
                "properties": { "p": { "type": "string", "x-mcp-header": "Has Space" } }
            }
        })],
    );
    let good_header = with_tools(
        modern(),
        vec![json!({
            "name": "t",
            "inputSchema": {
                "type": "object",
                "properties": { "p": { "type": "string", "x-mcp-header": "Region" } }
            }
        })],
    );
    cases.push(case("MIG013", bad_header, good_header));
    cases.push(case(
        "MIG014",
        raw_edit(|raw| raw["notificationsMessage"] = json!(["tools/list"])),
        modern(),
    ));

    cases
}

fn ids_fired(case: &Case, which: &Value) -> BTreeSet<String> {
    let parsed = snapshot(which);
    let findings = if case.id == "SEC008" {
        let lock = Lockfile::from_snapshot(&snapshot(&legacy()));
        run_checks_locked(&parsed, &[], Some(&lock))
    } else {
        run_checks(&parsed, &[])
    };
    findings.into_iter().map(|f| f.id).collect()
}

#[test]
fn every_registry_rule_has_a_table_entry() {
    let registered: BTreeSet<&str> = registry().iter().map(|check| check.id()).collect();
    let cases = cases();
    let covered: BTreeSet<&str> = cases.iter().map(|case| case.id).collect();
    assert_eq!(
        cases.len(),
        covered.len(),
        "a rule has two rows in the table in rule_meta.rs"
    );
    let missing: Vec<_> = registered.difference(&covered).collect();
    let unknown: Vec<_> = covered.difference(&registered).collect();
    assert!(
        missing.is_empty(),
        "rules with no fires/quiet snapshot pair, add them to cases() in rule_meta.rs: {missing:?}"
    );
    assert!(
        unknown.is_empty(),
        "rows in rule_meta.rs for rules that are not in the registry: {unknown:?}"
    );
}

#[test]
fn every_rule_fires_on_its_positive_snapshot() {
    let mut failures = Vec::new();
    for case in cases() {
        let fired = ids_fired(&case, &case.fires);
        if !fired.contains(case.id) {
            failures.push(format!("{} did not fire; fired: {fired:?}", case.id));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn no_rule_fires_on_its_negative_snapshot() {
    let mut failures = Vec::new();
    for case in cases() {
        let fired = ids_fired(&case, &case.quiet);
        if fired.contains(case.id) {
            failures.push(format!("{} fired on its negative snapshot", case.id));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_two_clean_bases_really_are_clean() {
    // The table is only meaningful if the bases trip nothing but what they should.
    let legacy_ids: BTreeSet<String> = run_checks(&snapshot(&legacy()), &[])
        .into_iter()
        .map(|f| f.id)
        .collect();
    assert_eq!(
        legacy_ids,
        BTreeSet::from(["MIG001".to_string(), "MIG002".to_string()]),
        "the legacy base should only carry the two legacy migration notes"
    );
    let modern_findings = run_checks(&snapshot(&modern()), &[]);
    assert!(
        modern_findings.is_empty(),
        "the modern base must be finding-free: {modern_findings:#?}"
    );
}

#[test]
fn sec008_is_a_registry_no_op_and_only_fires_with_a_lockfile() {
    let changed = with_tools(
        legacy(),
        vec![tool(|t| {
            t["description"] = json!("Now does something else.")
        })],
    );
    let lock = Lockfile::from_snapshot(&snapshot(&legacy()));
    let without = run_checks(&snapshot(&changed), &[]);
    assert!(without.iter().all(|f| f.id != "SEC008"), "{without:#?}");
    let with = run_checks_locked(&snapshot(&changed), &[], Some(&lock));
    assert!(with.iter().any(|f| f.id == "SEC008"));
    let disabled = run_checks_locked(&snapshot(&changed), &["sec008".to_string()], Some(&lock));
    assert!(disabled.iter().all(|f| f.id != "SEC008"));
}

#[test]
fn spec006_is_quiet_for_tools_list_failures_and_for_text_a_server_controls() {
    let ids = |errors: Value| {
        let mut snapshot = legacy();
        snapshot["errors"] = errors;
        run_checks(&self::snapshot(&snapshot), &[])
            .into_iter()
            .filter(|f| f.id == "SPEC006")
            .count()
    };
    assert_eq!(ids(json!([])), 0, "successful lists give no SPEC006");
    assert_eq!(
        ids(json!(["tools/list failed: timed out"])),
        0,
        "a failed tools/list is graded F, not SPEC006"
    );
    assert_eq!(
        ids(json!(["server said: resources/list failed: x"])),
        0,
        "text that merely mentions a failed list is not a failed list"
    );
    assert_eq!(ids(json!(["server did not report its version"])), 0);
    assert_eq!(
        ids(json!([
            "prompts/list failed: boom",
            "resources/templates/list failed: boom"
        ])),
        2,
        "each failed prompts or resources list costs one warning"
    );
}
