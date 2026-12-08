//! Keeps the rule table in `docs/checks.md` in step with the rule registry.
//!
//! Only the block between the two marker comments is generated. Everything else on the
//! page is hand-written. `UPDATE_CHECKS_DOCS=1 cargo test -p mcpgrader-checks --test
//! checks_docs` rewrites the block.

use mcpgrader_checks::registry;
use mcpgrader_core::{Category, Severity};

const BEGIN: &str = "<!-- BEGIN GENERATED RULE TABLE (UPDATE_CHECKS_DOCS=1 cargo test -p mcpgrader-checks --test checks_docs) -->";
const END: &str = "<!-- END GENERATED RULE TABLE -->";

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

fn with_table(page: &str) -> String {
    let start = page
        .find(BEGIN)
        .expect("docs/checks.md has no BEGIN GENERATED RULE TABLE marker");
    let end = page
        .find(END)
        .expect("docs/checks.md has no END GENERATED RULE TABLE marker")
        + END.len();
    format!("{}{}{}", &page[..start], table(), &page[end..])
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
