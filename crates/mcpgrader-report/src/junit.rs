//! JUnit XML output for CI test reporters.
//!
//! One `<testsuite>` per category. Every finding is its own `<testcase>`, named
//! `<rule> <tool>` (or `<rule>` for the server) with ` #2`, ` #3` added when a name
//! repeats, and each check that ran without findings gets one passing `<testcase>`.
//! Errors become `<failure>`, warnings `<failure type="warning">`, and infos `<system-out>`.

use std::collections::HashSet;
use std::fmt::Write as _;

use mcpgrader_checks::registry;
use mcpgrader_core::{Category, Finding, Severity, clean, clean_multiline};

use crate::Report;

const CATEGORIES: [(Category, &str); 5] = [
    (Category::Spec, "spec"),
    (Category::Quality, "quality"),
    (Category::Security, "security"),
    (Category::Performance, "performance"),
    (Category::Migration, "migration"),
];

/// Escape text for an XML attribute or element body.
///
/// Server text goes through [`clean`] first, which makes control and invisible
/// characters visible, so nothing illegal in XML 1.0 is left apart from the
/// non-characters U+FFFE and U+FFFF, which are dropped.
pub fn escape(text: &str) -> String {
    xml_escape(&clean(text))
}

/// [`escape`] for an element body, where a newline stays a real line break.
fn escape_body(text: &str) -> String {
    xml_escape(&clean_multiline(text))
}

fn xml_escape(cleaned: &str) -> String {
    let mut out = String::with_capacity(cleaned.len());
    for c in cleaned.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\u{fffe}' | '\u{ffff}' => {}
            _ => out.push(c),
        }
    }
    out
}

/// `base`, or `base #2`, `base #3` and so on, whichever is not in `used` yet. Records the result.
fn unique_name(used: &mut HashSet<String>, base: String) -> String {
    let mut name = base.clone();
    let mut n = 1;
    while !used.insert(name.clone()) {
        n += 1;
        name = format!("{base} #{n}");
    }
    name
}

/// One `<testcase>`: a passing one when `finding` is `None`, else one with exactly one result element.
fn write_case(out: &mut String, classname: &str, name: &str, finding: Option<&Finding>) {
    let _ = write!(
        out,
        "    <testcase classname=\"{}\" name=\"{}\"",
        escape(classname),
        escape(name)
    );
    let Some(finding) = finding else {
        let _ = writeln!(out, "/>");
        return;
    };
    let _ = writeln!(out, ">");
    let mut text = finding.message.clone();
    if !finding.affected_tool_names.is_empty() {
        text.push_str("\naffected tools: ");
        text.push_str(&finding.affected_tool_names.join(", "));
    }
    if let Some(fix) = &finding.fix {
        text.push_str("\nfix: ");
        text.push_str(fix);
    }
    match finding.severity {
        Severity::Error | Severity::Warn => {
            let kind = if finding.severity == Severity::Error {
                "error"
            } else {
                "warning"
            };
            let _ = writeln!(
                out,
                "      <failure message=\"{}\" type=\"{kind}\">{}</failure>",
                escape(&finding.message),
                escape_body(&text)
            );
        }
        Severity::Info => {
            let _ = writeln!(out, "      <system-out>{}</system-out>", escape_body(&text));
        }
    }
    let _ = writeln!(out, "    </testcase>");
}

pub fn render(report: &Report) -> String {
    let checks = registry();
    let mut used = HashSet::new();
    // The suites are built first so the headers can carry the real counts.
    let mut body = String::new();
    let (mut all_tests, mut all_failures) = (0, 0);
    for (category, label) in CATEGORIES {
        let classname = format!("mcpgrader.{label}");
        let mut cases = String::new();
        let (mut tests, mut failures) = (0, 0);
        for check in checks.iter().filter(|c| c.category() == category) {
            let id = check.id();
            if report
                .disabled_rules
                .iter()
                .any(|d| d.eq_ignore_ascii_case(id))
            {
                continue;
            }
            let mut found = false;
            for finding in report.findings.iter().filter(|f| f.id == id) {
                found = true;
                let base = match &finding.tool {
                    Some(tool) => format!("{id} {tool}"),
                    None => id.to_string(),
                };
                let name = unique_name(&mut used, base);
                write_case(&mut cases, &classname, &name, Some(finding));
                tests += 1;
                if finding.severity != Severity::Info {
                    failures += 1;
                }
            }
            // SEC008 only runs with a lockfile, so it has no passing case of its own.
            if !found && id != "SEC008" {
                let name = unique_name(&mut used, id.to_string());
                write_case(&mut cases, &classname, &name, None);
                tests += 1;
            }
        }
        all_tests += tests;
        all_failures += failures;
        let _ = writeln!(
            body,
            "  <testsuite name=\"{label}\" tests=\"{tests}\" failures=\"{failures}\">"
        );
        body.push_str(&cases);
        let _ = writeln!(body, "  </testsuite>");
    }
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        out,
        "<testsuites name=\"mcpgrader\" tests=\"{all_tests}\" failures=\"{all_failures}\">"
    );
    out.push_str(&body);
    let _ = writeln!(out, "</testsuites>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_covers_the_five_xml_characters_and_controls() {
        assert_eq!(escape("a&b<c>d\"e'f"), "a&amp;b&lt;c&gt;d&quot;e&apos;f");
        assert_eq!(escape("x\u{0}y\u{1b}"), "x\\x00y\\x1b");
        assert_eq!(escape("a\u{ffff}b"), "ab");
        assert_eq!(escape("]]></testcase>"), "]]&gt;&lt;/testcase&gt;");
    }

    #[test]
    fn newlines_in_messages_are_real_line_breaks() {
        assert_eq!(escape_body("a\nb"), "a\nb");
        assert_eq!(escape("a\nb"), "a\\x0ab");
    }

    fn report_with(findings: Vec<Finding>) -> Report {
        let mut report = crate::tests::report_for(crate::tests::GOOD);
        report.findings = findings;
        report
    }

    #[test]
    fn counts_are_real_even_for_a_tool_named_like_a_placeholder() {
        let findings = vec![
            Finding::new("QUAL001", Severity::Warn, Category::Quality, "one\ntwo")
                .with_tool("{TESTS}"),
            Finding::new("QUAL001", Severity::Warn, Category::Quality, "again")
                .with_tool("{TESTS}"),
            Finding::new("QUAL001", Severity::Info, Category::Quality, "note")
                .with_tool("{FAILURES}"),
        ];
        let xml = render(&report_with(findings));
        let header = xml.lines().nth(1).unwrap();
        assert!(!header.contains('{'), "{header}");
        assert!(header.contains("failures=\"2\""), "{header}");
        assert!(xml.contains("name=\"QUAL001 {TESTS}\""), "{xml}");
        assert!(xml.contains("name=\"QUAL001 {TESTS} #2\""), "{xml}");
        assert!(xml.contains("name=\"QUAL001 {FAILURES}\""), "{xml}");
        assert!(xml.contains("one\ntwo"), "{xml}");
        let cases = xml.matches("<testcase").count();
        let results = xml.matches("<failure ").count() + xml.matches("<system-out>").count();
        let tests: usize = header
            .split("tests=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .and_then(|n| n.parse().ok())
            .unwrap();
        assert_eq!(tests, cases);
        assert_eq!(results, 3);
    }

    #[test]
    fn a_grouped_finding_lists_its_tools_in_the_failure_text() {
        let mut grouped = Finding::new(
            "QUAL013",
            Severity::Warn,
            Category::Quality,
            "2 tools do not say what they return: a, b",
        );
        grouped.affected_tool_names = vec!["a".into(), "b<c>".into()];
        let xml = render(&report_with(vec![grouped]));
        assert!(xml.contains("affected tools: a, b&lt;c&gt;"), "{xml}");
    }
}
