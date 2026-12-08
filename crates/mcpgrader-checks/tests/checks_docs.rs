//! Keeps the rule tables in `docs/checks.md` in step with the rule registries.
//!
//! Only the blocks between the marker comments are generated: one for the MCP rules and one for
//! the experimental CLI rules. Everything else on the
//! page is hand-written. `UPDATE_CHECKS_DOCS=1 cargo test -p mcpgrader-checks --test
//! checks_docs` rewrites the block.

use mcpgrader_checks::{cli_registry, registry};
use mcpgrader_core::{Category, Severity};

const BEGIN: &str = "<!-- BEGIN GENERATED RULE TABLE (UPDATE_CHECKS_DOCS=1 cargo test -p mcpgrader-checks --test checks_docs) -->";
const END: &str = "<!-- END GENERATED RULE TABLE -->";
const CLI_BEGIN: &str = "<!-- BEGIN GENERATED CLI RULE TABLE (UPDATE_CHECKS_DOCS=1 cargo test -p mcpgrader-checks --test checks_docs) -->";
const CLI_END: &str = "<!-- END GENERATED CLI RULE TABLE -->";

fn group(category: Category) -> &'static str {
    match category {
        Category::Spec => "SPEC",
        Category::Quality => "QUAL",
        Category::Security => "SEC",
        Category::Performance => "PERF",
        Category::Migration => "MIG",
    }
}

fn severity(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warn => "warn",
        Severity::Info => "info",
    }
}

fn cell(text: &str) -> String {
    text.replace('|', "\\|")
}

fn table() -> String {
    let mut out = format!("{BEGIN}\n\n");
    out.push_str(
        "| Rule | Group | Default severity | What it checks | Spec |\n|---|---|---|---|---|\n",
    );
    for check in registry() {
        let spec = check
            .help_uri()
            .map_or_else(String::new, |uri| format!("[link]({uri})"));
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} |\n",
            check.id(),
            group(check.category()),
            severity(check.default_severity()),
            cell(check.description()),
            spec,
        ));
    }
    out.push_str(&format!("\n{END}"));
    out
}

fn cli_table() -> String {
    let mut out = format!("{CLI_BEGIN}\n\n");
    out.push_str(
        "| Rule | Group | Default severity | Basis | What it checks | Reference |\n|---|---|---|---|---|---|\n",
    );
    for rule in cli_registry() {
        let reference = rule
            .help_uri
            .map_or_else(String::new, |uri| format!("[link]({uri})"));
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} | {} |\n",
            rule.id,
            rule.group.code(),
            severity(rule.severity),
            if rule.heuristic {
                "heuristic"
            } else {
                "measured"
            },
            cell(rule.description),
            reference,
        ));
    }
    out.push_str(&format!("\n{CLI_END}"));
    out
}

fn replace_block(page: &str, begin: &str, end: &str, table: String) -> String {
    let start = page
        .find(begin)
        .unwrap_or_else(|| panic!("docs/checks.md has no `{begin}` marker"));
    let stop = page
        .find(end)
        .unwrap_or_else(|| panic!("docs/checks.md has no `{end}` marker"))
        + end.len();
    format!("{}{}{}", &page[..start], table, &page[stop..])
}

fn with_table(page: &str) -> String {
    let page = replace_block(page, BEGIN, END, table());
    replace_block(&page, CLI_BEGIN, CLI_END, cli_table())
}

#[test]
fn docs_are_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/checks.md");
    let page = std::fs::read_to_string(&path).expect("docs/checks.md is missing");
    let expected = with_table(&page);
    if std::env::var_os("UPDATE_CHECKS_DOCS").is_some() {
        std::fs::write(&path, &expected).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        expected,
        "the rule table in docs/checks.md is out of date; run with UPDATE_CHECKS_DOCS=1"
    );
}
