//! What a report card may show. A server's target, headers, environment, local paths and
//! descriptions must never reach the card, in the SVG or in the data the PNG carries.

use mcpgrader_checks::{run_checks, score_quality};
use mcpgrader_core::Snapshot;
use mcpgrader_report::card::{render_png, svg, verify};
use mcpgrader_report::{CardData, CardOrigin, Provenance, Report, Theme};
use serde_json::{Value, json};

const MARKERS: [&str; 8] = [
    "USERINFOMARK",
    "QUERYMARK",
    "ARGMARK",
    "LOCALPATHMARK",
    "DESCMARK",
    "STDERRMARK",
    "PROMPTMARK",
    "RESOURCEMARK",
];

fn hostile(target: Value) -> Snapshot {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/snapshots/good.json"
    ))
    .unwrap();
    let mut value: Value = serde_json::from_str(&text).unwrap();
    value["target"] = target;
    value["tools"][0]["description"] = json!("Searches things. DESCMARK");
    value["tools"][0]["title"] = json!("Title DESCMARK");
    value["stderrTail"] = json!("log line STDERRMARK");
    value["prompts"] = json!([{"name": "p", "description": "PROMPTMARK"}]);
    value["resources"] = json!([{"name": "r", "uri": "file:///x", "description": "RESOURCEMARK"}]);
    serde_json::from_value(value).unwrap()
}

fn card_of(snapshot: &Snapshot) -> CardData {
    let findings = run_checks(snapshot, &[]);
    let quality = score_quality(snapshot, &findings);
    let report = Report::new(snapshot, findings, quality, &[]);
    CardData::from_report(
        &report,
        CardOrigin {
            date: "2026-12-09".into(),
            provenance: Provenance::SelfGraded,
            snapshot_sha256: Some("sha256:00".into()),
        },
    )
}

fn assert_clean(label: &str, text: &str) {
    for marker in MARKERS {
        assert!(!text.contains(marker), "{label} contains {marker}");
    }
    for part in [
        "user:",
        "@example.com",
        "/mcp?",
        "/Users/",
        "api-key",
        "--token",
    ] {
        assert!(!text.contains(part), "{label} contains {part}");
    }
}

fn check_card(snapshot: &Snapshot) {
    let data = card_of(snapshot);
    for theme in [Theme::Dark, Theme::Light] {
        assert_clean("svg", &svg(&data, theme).unwrap());
        let png = render_png(&data, theme).unwrap();
        assert_clean("png", &String::from_utf8_lossy(&png));
        verify(&png).unwrap();
    }
    assert_clean("card data", &serde_json::to_string(&data).unwrap());
}

#[test]
fn a_url_with_userinfo_and_a_query_does_not_reach_the_card() {
    check_card(&hostile(
        json!({"type": "http", "url": "https://user:USERINFOMARK@example.com/mcp?token=QUERYMARK"}),
    ));
}

#[test]
fn a_local_command_with_a_path_and_secret_arguments_does_not_reach_the_card() {
    check_card(&hostile(json!({
        "type": "stdio",
        "command": ["/Users/LOCALPATHMARK/bin/server", "--api-key", "ARGMARK", "--token=ARGMARK"]
    })));
}

#[test]
fn the_card_data_is_only_what_the_card_shows() {
    let data = card_of(&hostile(
        json!({"type": "stdio", "command": ["node", "s.js"]}),
    ));
    let value = serde_json::to_value(&data).unwrap();
    let mut keys: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "categories",
            "date",
            "errors",
            "grade",
            "infos",
            "kind",
            "name",
            "provenance",
            "rubric",
            "score",
            "snapshotSha256",
            "tokens",
            "version",
            "warnings",
        ]
    );
}

#[test]
fn hostile_server_text_is_cleaned_and_cut_in_the_card_data() {
    let mut snapshot = hostile(json!({"type": "stdio", "command": ["node"]}));
    snapshot.server.name = format!("evil\u{1b}[31m<script>{}", "x".repeat(500));
    snapshot.server.version = "1\u{202e}.0".into();
    let data = card_of(&snapshot);
    assert!(!data.name.contains('\u{1b}'));
    assert!(data.name.chars().count() <= 200);
    assert!(!data.version.as_deref().unwrap().contains('\u{202e}'));
    let svg = svg(&data, Theme::Dark).unwrap();
    assert!(!svg.contains("<script"));
    assert!(!svg.contains('\u{1b}'));
}

#[test]
fn the_snapshot_hash_is_canonical_and_stable() {
    let snapshot = hostile(json!({"type": "stdio", "command": ["node"]}));
    let a = mcpgrader_report::card::snapshot_sha256(&snapshot).unwrap();
    let reordered: Value =
        serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap();
    let b = mcpgrader_report::card::snapshot_sha256(&reordered).unwrap();
    assert_eq!(a, b);
    assert!(a.starts_with("sha256:") && a.len() == 7 + 64);
    let mut other = snapshot.clone();
    other.server.name = "other".into();
    assert_ne!(a, mcpgrader_report::card::snapshot_sha256(&other).unwrap());
}
