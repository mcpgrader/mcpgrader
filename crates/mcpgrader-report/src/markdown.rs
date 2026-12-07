//! Markdown output for pull request comments.
//!
//! Every string that comes from a server goes through [`escape`] first, so a
//! hostile tool name cannot add formatting, HTML, links or `@` notifications to
//! the comment.
//!
//! The caps and the "Why not A" reasons come as parts: our words, and the names
//! (tools, parameters) that came from the server. Our words are escaped and each
//! name is written as a code span, or escaped as plain text when it holds a backtick.
//!
//! A fix keeps its Markdown code spans, so `` `inputSchema` `` stays code. A string
//! is only a mix of our words and server words in a few places, and a string cannot
//! say which is which, so two rules keep this safe whatever the text holds:
//!
//! - Outside a code span everything still goes through [`escape_inline`].
//! - A span is only written when its backticks are single and in pairs, and its
//!   content never contains a backtick. Inside a code span GitHub shows text as
//!   it is: no HTML, links, mentions or formatting. Only `|` is escaped, for tables.
//!
//! Messages quote server text, so they stay escaped as before. The one exception
//! is a span whose content is exactly a name this finding already carries (its
//! tool, an affected tool or the parameter in its pointer): that is shown as an
//! escaped code span, the way a name should read.

use std::fmt::Write as _;

use mcpgrader_core::{Category, Era, Finding, Severity, clean};

use crate::{Bucket, Part, Report, findings_noun, severity_word, tools_noun};

/// First line of the comment. The GitHub Action looks for it to find and update its own comment.
///
/// Anyone who can comment on a pull request can paste the marker into their own
/// comment, so the Action must also filter comments by author (the bot account
/// that posts the report), not just by marker, before it edits one.
pub const MARKER: &str = "<!-- mcpgrader-report -->";

/// How many findings the summary table shows before the collapsed full list.
const TOP_FINDINGS: usize = 10;

/// U+200D ZERO WIDTH JOINER, placed after every `@`.
///
/// GitHub notifies a user for `@name`. With the joiner between the `@` and the
/// name the text no longer matches a mention, and it still reads the same.
/// The alternative, a code span, cannot be used inside table cells that may
/// already contain backticks, and an HTML entity may be decoded before GitHub
/// looks for mentions. [`clean`] runs first and turns any joiner sent by the
/// server into visible `\u{200d}` text, so the only joiners in the output are ours.
const ZERO_WIDTH_JOINER: char = '\u{200d}';

/// Make `text` from a server safe to put in a Markdown table cell or line.
///
/// - Control and invisible characters become visible escapes, via [`clean`]
///   (so a newline cannot end a table row).
/// - `|`, `` ` ``, `\`, `*`, `_`, `~`, `[`, `]` get a backslash.
/// - `<`, `>` and `&` become HTML entities, so no tag or entity gets through.
/// - A leading `#`, `>`, `-`, `+` or `1.` style marker gets a backslash.
/// - `@` is followed by a zero width joiner so it cannot mention anyone.
/// - `://` is broken up so bare URLs are not turned into links.
pub fn escape(text: &str) -> String {
    let mut out = escape_inline(text);
    // `&gt;` is already safe at the start of a line; the other block markers need a backslash.
    if out.starts_with(['#', '-', '+']) {
        out.insert(0, '\\');
    } else {
        let digits = out.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && out[digits..].starts_with(['.', ')']) {
            out.insert(digits, '\\');
        }
    }
    out
}

/// [`escape`] without the line-start rules, for text that follows other text on its line.
///
/// GitHub also turns some plain text into links or notifications. The joiner is
/// placed so each of these stops matching:
/// - `#12` and `owner/repo#12` (issue references): after the `#`.
/// - `GH-12`: after `GH`.
/// - `www.` links: after `www`.
/// - `http` and `https` links: after `htt`.
/// - commit hashes, a whole word of 7 to 40 hex characters with at least one digit: after the sixth.
/// - `:emoji:` codes: after the first `:`.
fn escape_inline(text: &str) -> String {
    escape_run(clean(text).trim_start())
}

/// [`escape_inline`] for a piece of a line that follows other text: nothing is trimmed.
fn escape_continued(text: &str) -> String {
    escape_run(&clean(text))
}

/// The escaping of [`escape_inline`] for text that is already cleaned.
fn escape_run(cleaned: &str) -> String {
    let chars: Vec<char> = cleaned.chars().collect();
    let at = |i: usize, expected: &str| {
        expected
            .chars()
            .enumerate()
            .all(|(k, e)| chars.get(i + k).is_some_and(|c| c.eq_ignore_ascii_case(&e)))
    };
    let mut out = String::with_capacity(cleaned.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' | '|' | '`' | '*' | '_' | '~' | '[' | ']' => {
                out.push('\\');
                out.push(c);
            }
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '@' => {
                out.push('@');
                out.push(ZERO_WIDTH_JOINER);
            }
            '#' if chars.get(i + 1).is_some_and(char::is_ascii_digit) => {
                out.push('#');
                out.push(ZERO_WIDTH_JOINER);
            }
            ':' if chars.get(i + 1) == Some(&'/') => out.push_str(":\\"),
            ':' if is_emoji_code(&chars[i..]) => {
                out.push(':');
                out.push(ZERO_WIDTH_JOINER);
            }
            'G' | 'g' if at(i, "gh-") => {
                out.push(c);
                out.push(chars[i + 1]);
                out.push(ZERO_WIDTH_JOINER);
                i += 2;
                continue;
            }
            'w' | 'W' if at(i, "www") => {
                out.extend(&chars[i..i + 3]);
                out.push(ZERO_WIDTH_JOINER);
                i += 3;
                continue;
            }
            'h' | 'H' if at(i, "http") => {
                out.extend(&chars[i..i + 3]);
                out.push(ZERO_WIDTH_JOINER);
                i += 3;
                continue;
            }
            _ if c.is_ascii_hexdigit() && (i == 0 || !chars[i - 1].is_ascii_alphanumeric()) => {
                let run = chars[i..]
                    .iter()
                    .take_while(|c| c.is_ascii_hexdigit())
                    .count();
                let ends_word = chars
                    .get(i + run)
                    .is_none_or(|c| !c.is_ascii_alphanumeric());
                let looks_like_hash = ends_word
                    && (7..=40).contains(&run)
                    && chars[i..i + run].iter().any(char::is_ascii_digit);
                if looks_like_hash {
                    out.extend(&chars[i..i + 6]);
                    out.push(ZERO_WIDTH_JOINER);
                    out.extend(&chars[i + 6..i + run]);
                } else {
                    out.extend(&chars[i..i + run]);
                }
                i += run;
                continue;
            }
            _ => out.push(c),
        }
        i += 1;
    }
    out
}

/// Whether `chars` starts with `:word:`, the shape of an emoji code.
fn is_emoji_code(chars: &[char]) -> bool {
    let name = chars[1..]
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
        .count();
    name > 0 && chars.get(name + 1) == Some(&':')
}

/// Longest a message, fix or name may be in the report, in characters.
const MAX_CELL_CHARS: usize = 300;

/// `text` as an inline code span, for text of any kind: the fence is longer than any
/// backtick run inside, and `|` is escaped so a table cell cannot end early.
fn code_span(text: &str) -> String {
    let content = clean(text).replace('|', "\\|");
    let longest = content
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat(longest + 1);
    let pad = if content.starts_with('`') || content.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{content}{pad}{fence}")
}

/// `text` with every pair of single backticks turned into whatever `span` makes of what
/// is between them (`None` keeps the backticks, escaped, as plain text). Everything else is
/// escaped. A lone backtick, or a double one, is plain text.
fn render_spans(text: &str, span: impl Fn(&str) -> Option<String>) -> String {
    if text.contains("``") {
        return escape(text);
    }
    let parts: Vec<&str> = text.split('`').collect();
    let mut out = String::new();
    let mut i = 0;
    while i < parts.len() {
        out.push_str(&if i == 0 {
            escape(parts[i])
        } else {
            escape_continued(parts[i])
        });
        i += 1;
        if i >= parts.len() {
            break;
        }
        if i + 1 < parts.len() {
            match span(parts[i]) {
                Some(rendered) => out.push_str(&rendered),
                None => {
                    out.push_str("\\`");
                    out.push_str(&escape_continued(parts[i]));
                    out.push_str("\\`");
                }
            }
            i += 1;
        } else {
            out.push_str("\\`");
        }
    }
    out
}

/// Text mcpgrader wrote (a fix, a cap, a reason), cut to [`MAX_CELL_CHARS`], with its code spans kept.
fn rich(text: &str) -> String {
    render_spans(&cut(text), |inner| {
        (!inner.is_empty()).then(|| code_span(inner))
    })
}

/// A cap or reason made of parts: our words escaped, each server name a code span.
/// A name with a backtick in it is escaped as plain text instead of wrapped.
fn parts_line(line: &[Part]) -> String {
    let mut out = String::new();
    for part in line {
        match part {
            Part::Text(text) if out.is_empty() => out.push_str(&escape(text)),
            Part::Text(text) => out.push_str(&escape_continued(text)),
            Part::Name(name) if name.is_empty() => {}
            Part::Name(name) if name.contains('`') => out.push_str(&if out.is_empty() {
                escape(name)
            } else {
                escape_continued(name)
            }),
            Part::Name(name) => out.push_str(&code_span(name)),
        }
    }
    out
}

/// The parameter a finding's JSON pointer points into, e.g. `query` for `/tools/0/inputSchema/properties/query`.
fn pointer_param(pointer: &str) -> Option<String> {
    let mut segments = pointer.split('/');
    segments.find(|segment| *segment == "properties")?;
    let name = segments.next()?;
    Some(name.replace("~1", "/").replace("~0", "~"))
}

/// A message, escaped. A span whose content is a name the finding carries is a code span.
fn message_cell(finding: &Finding) -> String {
    let mut names: Vec<String> = finding.tool.iter().cloned().collect();
    names.extend(finding.affected_tool_names.iter().cloned());
    names.extend(finding.json_pointer.as_deref().and_then(pointer_param));
    render_spans(&cut(&finding.message), |inner| {
        names
            .iter()
            .any(|name| name == inner)
            .then(|| code_span(inner))
    })
}

/// `text` cut to [`MAX_CELL_CHARS`] characters, with an ellipsis if anything was cut.
/// Cutting comes before escaping so an escape sequence is never split in half.
fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_CELL_CHARS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_string(),
    }
}

/// [`escape`] of `text` cut to [`MAX_CELL_CHARS`] characters.
fn short(text: &str) -> String {
    escape(&cut(text))
}

/// [`escape_inline`] of `text` cut to [`MAX_CELL_CHARS`] characters.
fn short_inline(text: &str) -> String {
    escape_inline(&cut(text))
}

/// The severity of a finding, with the default in brackets when an override changed it: `info (was error)`.
fn severity_cell(finding: &Finding) -> String {
    match finding.default_severity {
        Some(default) => format!(
            "{} (was {})",
            severity_word(finding.severity),
            severity_word(default)
        ),
        None => severity_word(finding.severity).to_string(),
    }
}

fn category_name(bucket: Bucket) -> &'static str {
    match bucket {
        Bucket::Spec => "Spec",
        Bucket::Quality => "Quality",
        Bucket::Security => "Security",
        Bucket::Performance => "Performance",
        Bucket::Migration => "Migration",
    }
}

/// How many tool names of one grouped finding the details list, at most.
const LISTED_TOOLS: usize = 100;

/// `names` without repeats, in the order they first appear.
fn distinct(names: &[String]) -> Vec<&str> {
    let mut seen: Vec<&str> = Vec::new();
    for name in names {
        if !seen.contains(&name.as_str()) {
            seen.push(name);
        }
    }
    seen
}

/// The Tool cell: the tool's name, or `× N tools` for a grouped finding.
fn tool_cell(finding: &Finding) -> String {
    match distinct(&finding.affected_tool_names).len() {
        0 => finding.tool.as_deref().map(short).unwrap_or_default(),
        n => format!("\u{d7} {}", tools_noun(n)),
    }
}

/// A list of the tools of every grouped finding, for the details. Empty when there are none.
fn grouped_details(findings: &[&Finding]) -> String {
    let mut out = String::new();
    for finding in findings
        .iter()
        .filter(|f| !f.affected_tool_names.is_empty())
    {
        let names = distinct(&finding.affected_tool_names);
        let listed = names
            .iter()
            .take(LISTED_TOOLS)
            .map(|name| short(name))
            .collect::<Vec<_>>()
            .join(", ");
        let more = match names.len().saturating_sub(LISTED_TOOLS) {
            0 => String::new(),
            n => format!(", +{n} more"),
        };
        let _ = writeln!(
            out,
            "- {} ({}): {listed}{more}",
            escape(&finding.id),
            tools_noun(names.len())
        );
    }
    if out.is_empty() {
        out
    } else {
        format!("\n**Affected tools**\n\n{out}")
    }
}

fn finding_row(finding: &Finding) -> String {
    format!(
        "| {} | {} | {} | {} | {} |\n",
        severity_cell(finding),
        escape(&finding.id),
        tool_cell(finding),
        message_cell(finding),
        finding.fix.as_deref().map(rich).unwrap_or_default(),
    )
}

const TABLE_HEADER: &str = "| Severity | Id | Tool | Message | Fix |\n|---|---|---|---|---|\n";

fn findings_table(out: &mut String, findings: &[&Finding]) {
    out.push_str(TABLE_HEADER);
    for finding in findings {
        out.push_str(&finding_row(finding));
    }
}

/// Render the report in at most `max_chars` characters where it can.
///
/// The summary (header, scores, caps, readiness, tokens, top findings) is
/// always written in full. Rows of the full findings table are then added while
/// they fit with room left for the closing tags and the footer, and the rest are
/// counted in a closing line.
pub fn render(report: &Report, max_chars: usize) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{MARKER}");
    let _ = writeln!(
        out,
        "## mcpgrader: grade {} ({}/100)",
        report.grade, report.score
    );
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "{} {} · protocol {}",
        short(&report.server.name),
        short_inline(&report.server.version),
        short_inline(&report.protocol_version),
    );
    let _ = writeln!(out);

    let _ = writeln!(out, "| Category | Score | Findings |");
    let _ = writeln!(out, "|---|---|---|");
    let rows = [
        (Bucket::Spec, Some(report.scores.spec)),
        (Bucket::Quality, report.scores.quality),
        (Bucket::Security, Some(report.scores.security)),
        (Bucket::Performance, Some(report.scores.performance)),
        (Bucket::Migration, None),
    ];
    for (bucket, score) in rows {
        // Migration findings only get a row of their own when no score counts them.
        if bucket == Bucket::Migration && report.era != Era::Legacy {
            continue;
        }
        let score = score.map_or_else(|| "n/a".to_string(), |s| s.to_string());
        let _ = writeln!(
            out,
            "| {} | {score} | {} |",
            category_name(bucket),
            report.bucket_summary(bucket)
        );
    }
    let _ = writeln!(out);

    if let Some(summary) = report.override_summary() {
        let file = report.config_file.as_deref().unwrap_or("the config");
        let _ = writeln!(
            out,
            "**Severity overrides from {}:** {}",
            short_inline(file),
            short_inline(&summary)
        );
        let _ = writeln!(out);
    }
    if let Some(summary) = report.fail_under_summary() {
        let _ = writeln!(out, "**{}**", short_inline(&summary));
        let _ = writeln!(out);
    }

    for cap in &report.caps_parts {
        let _ = writeln!(out, "- {}", parts_line(cap));
    }
    if !report.caps_parts.is_empty() {
        let _ = writeln!(out);
    }
    if !report.why_not_a_parts.is_empty() {
        let _ = writeln!(out, "**Why not A**");
        let _ = writeln!(out);
        for reason in &report.why_not_a_parts {
            let _ = writeln!(out, "- {}", parts_line(reason));
        }
        let _ = writeln!(out);
    }
    let _ = writeln!(
        out,
        "Migration readiness for {}: {}/{}. {}",
        report.migration.target,
        report.migration.passed,
        report.migration.total,
        report.migration_note(),
    );
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "tools/list = {} tokens (o200k){}, {} (cl100k), about {} (Claude, approximate), {} bytes",
        report.metrics.tools_list_tokens.o200k_base,
        if report.metrics.tools_list_tokens.approximate {
            " (approximate)"
        } else {
            ""
        },
        report.metrics.tools_list_tokens.cl100k_base,
        report.metrics.tools_list_tokens.claude_est,
        report.metrics.tools_list_bytes,
    );
    let _ = writeln!(out);

    for error in &report.probe_errors {
        let _ = writeln!(out, "> Probe error: {}", short(error));
    }
    if !report.probe_errors.is_empty() {
        let _ = writeln!(out);
    }

    // Worst first. For a legacy server the MIG findings are readiness notes, so they stay out of the top list.
    let mut ranked: Vec<&Finding> = report.findings.iter().collect();
    ranked.sort_by_key(|f| match f.severity {
        Severity::Error => 0,
        Severity::Warn => 1,
        Severity::Info => 2,
    });
    let top: Vec<&Finding> = ranked
        .iter()
        .copied()
        .filter(|f| !(report.era == Era::Legacy && f.category == Category::Migration))
        .take(TOP_FINDINGS)
        .collect();
    if top.is_empty() {
        let _ = writeln!(out, "No findings.");
        let _ = writeln!(out);
    } else {
        let _ = writeln!(out, "### Top findings");
        let _ = writeln!(out);
        findings_table(&mut out, &top);
        let _ = writeln!(out);
    }

    let footer = format!(
        "<sub>mcpgrader {} · rubric {} · security rules {} · migration rules {} · performance rules {}</sub>\n",
        report.version,
        report.rubric,
        report.security_rules,
        report.migration_rules,
        report.performance_rules,
    );

    if !ranked.is_empty() {
        let _ = writeln!(out, "<details>");
        let _ = writeln!(
            out,
            "<summary>All {} ({})</summary>",
            findings_noun(report.findings.len()),
            report.breakdown(&ranked)
        );
        let _ = writeln!(out);
        out.push_str(TABLE_HEADER);

        // Room kept for what follows the rows: the omitted-count line, the closing tag and the footer.
        let omitted =
            |n: usize| format!("\n… {n} more findings omitted; see the JSON or SARIF output\n");
        let closing = "\n</details>\n\n";
        let grouped = grouped_details(&ranked);
        let reserved = omitted(ranked.len()).chars().count()
            + grouped.chars().count()
            + closing.chars().count()
            + footer.chars().count();
        let mut used = out.chars().count();
        let mut written = 0;
        for finding in &ranked {
            let row = finding_row(finding);
            let row_chars = row.chars().count();
            if used + row_chars + reserved > max_chars {
                break;
            }
            out.push_str(&row);
            used += row_chars;
            written += 1;
        }
        if written < ranked.len() {
            out.push_str(&omitted(ranked.len() - written));
        }
        out.push_str(&grouped);
        out.push_str(closing);
    }

    out.push_str(&footer);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_and_a_config_threshold_are_impossible_to_miss() {
        let text = crate::tests::overridden_report().to_markdown();
        assert!(
            text.contains("**Severity overrides from .")
                && text.contains("SEC001 error\u{2192}info"),
            "{text}"
        );
        assert!(text.contains("fail-under B (from "), "{text}");
        assert!(text.contains("| info (was error) | SEC001 |"), "{text}");
        let plain = crate::tests::report_for(crate::tests::GOOD).to_markdown();
        assert!(
            !plain.contains("overrides") && !plain.contains("was "),
            "{plain}"
        );
    }

    #[test]
    fn a_grouped_finding_shows_a_count_and_lists_its_tools_in_the_details() {
        let mut grouped = Finding::new(
            "QUAL013",
            Severity::Warn,
            Category::Quality,
            "2 tools do not say what they return: a, b",
        );
        grouped.affected_tool_names = vec!["alpha".into(), "be|ta @all".into()];
        let mut report = crate::tests::report_for(crate::tests::GOOD);
        report.findings = vec![grouped];
        let text = report.to_markdown();
        assert!(
            text.contains("| warn | QUAL013 | \u{d7} 2 tools |"),
            "{text}"
        );
        let details = text.split("**Affected tools**").nth(1).expect("details");
        assert!(
            details.contains("QUAL013 (2 tools): alpha, be\\|ta @\u{200d}all"),
            "{details}"
        );
        assert!(!details.contains("@all"), "{details}");
    }

    #[test]
    fn escape_neutralises_markdown_html_and_mentions() {
        let hostile = "x|y `z` <script>alert(1)</script> @everyone @octocat https://evil.example";
        let text = escape(hostile);
        assert!(!text.contains('<') && !text.contains('>'), "{text}");
        assert!(text.contains("&lt;script&gt;"), "{text}");
        assert!(text.contains("x\\|y"), "{text}");
        assert!(text.contains("\\`z\\`"), "{text}");
        assert!(
            !text.contains("@everyone") && !text.contains("@octocat"),
            "{text}"
        );
        assert!(text.contains("@\u{200d}everyone"), "{text}");
        assert!(!text.contains("https://"), "{text}");
    }

    #[test]
    fn escape_handles_leading_markers_and_control_characters() {
        assert_eq!(escape("# Heading"), "\\# Heading");
        assert_eq!(escape("> quote"), "&gt; quote");
        assert_eq!(escape("- item"), "\\- item");
        assert_eq!(escape("1. item"), "1\\. item");
        assert_eq!(escape("a\nb\u{1b}[31m"), "a\\\\x0ab\\\\x1b\\[31m");
        // A joiner sent by the server is made visible, not passed through.
        assert_eq!(escape("@\u{200d}x"), "@\u{200d}\\\\u{200d}x");
    }

    #[test]
    fn hostile_tool_name_cannot_break_the_report() {
        let name = "evil|`<script>` @everyone\n# pwn";
        let finding = Finding::new("QUAL001", Severity::Warn, Category::Quality, "bad @here")
            .with_tool(name)
            .with_fix("fix | it");
        let mut out = String::new();
        findings_table(&mut out, &[&finding]);
        let row = out.lines().nth(2).unwrap();
        assert!(!row.contains("<script>") && !row.contains("@everyone") && !row.contains("@here"));
        // The only unescaped pipes are the six cell separators.
        let separators = row
            .match_indices('|')
            .filter(|(i, _)| !row[..*i].ends_with('\\'))
            .count();
        assert_eq!(separators, 6, "{row}");
        assert_eq!(out.lines().count(), 3, "{out}");
    }

    #[test]
    fn escape_breaks_autolinks_and_references() {
        let zwj = '\u{200d}';
        let text = escape_inline(
            "see #123 and owner/repo#7, GH-45 gh-9, www.example.com, http://a https://b, \
             commit deadbeef1 and 1a2b3c4d5e6f1a2b3c4d, :+1: :tada:",
        );
        for linking in [
            "#1",
            "#7",
            "GH-",
            "gh-",
            "www.",
            "http",
            "deadbeef",
            "0123456789",
            ":+1:",
            ":tada:",
        ] {
            assert!(!text.contains(linking), "{linking} survives in {text}");
        }
        for joined in [
            format!("#{zwj}123"),
            format!("repo#{zwj}7"),
            format!("GH{zwj}-45"),
            format!("gh{zwj}-9"),
            format!("www{zwj}."),
            format!("htt{zwj}p"),
            format!("deadbe{zwj}ef1"),
            format!("1a2b3c{zwj}4d5e6f"),
            format!(":{zwj}+1:"),
            format!(":{zwj}tada:"),
        ] {
            assert!(text.contains(&joined), "{joined} missing from {text}");
        }
    }

    #[test]
    fn escape_leaves_ordinary_words_and_short_numbers_alone() {
        for plain in [
            "defaced",
            "decade",
            "facade bad cafe",
            "abcdef",
            "12345",
            "a 1: b",
            "item #x and #",
            "ghost 10:30",
        ] {
            let text = escape_inline(plain);
            assert!(!text.contains('\u{200d}'), "{plain}: {text}");
        }
        assert_eq!(escape_inline("defaced decade"), "defaced decade");
        // 41 hex characters are not a commit hash.
        let long = format!("1{}", "a".repeat(40));
        assert_eq!(escape_inline(&long), long);
    }

    fn big_report(count: usize) -> Report {
        let mut report = crate::tests::report_for(crate::tests::GOOD);
        report.findings = (0..count)
            .map(|i| {
                Finding::new(
                    "QUAL001",
                    if i % 3 == 0 {
                        Severity::Warn
                    } else {
                        Severity::Info
                    },
                    Category::Quality,
                    format!("finding {i} {}", "word ".repeat(100)),
                )
                .with_tool(format!("tool_{}", i % 1000))
                .with_fix("x".repeat(500))
            })
            .collect();
        report
    }

    #[test]
    fn thousands_of_findings_stay_under_the_comment_limit() {
        let text = big_report(5_000).to_markdown();
        assert!(text.chars().count() < 65_536, "{}", text.chars().count());
        assert_eq!(
            text.matches("<details>").count(),
            text.matches("</details>").count()
        );
        assert_eq!(text.matches("<details>").count(), 1);
        assert!(
            text.contains("more findings omitted; see the JSON or SARIF output"),
            "{}",
            &text[text.len() - 600..]
        );
        assert!(text.starts_with(MARKER));
        assert!(text.trim_end().ends_with("</sub>"));
        assert!(text.contains("### Top findings"));
        // Messages and fixes are cut to 300 characters plus the ellipsis.
        assert!(text.contains(&format!("{}…", "x".repeat(300))));
        assert!(!text.contains(&"x".repeat(301)));
    }

    #[test]
    fn a_small_limit_keeps_the_summary_and_the_closing_tags() {
        let report = big_report(50);
        let text = report.to_markdown_with_limit(100);
        assert!(text.contains("### Top findings"));
        assert!(text.contains("</details>"));
        assert!(text.contains("50 more findings omitted"));
        assert!(text.trim_end().ends_with("</sub>"));
        // With room for everything nothing is omitted.
        let full = big_report(5).to_markdown();
        assert!(!full.contains("omitted"));
    }

    #[test]
    fn our_own_fix_text_keeps_its_code_spans() {
        let finding = Finding::new("QUAL001", Severity::Warn, Category::Quality, "m")
            .with_fix("Add a `description` | and `x|y` to `inputSchema` @everyone");
        let row = finding_row(&finding);
        assert!(
            row.contains("Add a `description` \\| and `x\\|y` to `inputSchema`"),
            "{row}"
        );
        assert!(!row.contains("@everyone"), "{row}");
        // An odd number of backticks, or a double one, is plain text.
        assert_eq!(rich("a ` b"), "a \\` b");
        assert_eq!(rich("a `` b"), "a \\`\\` b");
        assert_eq!(rich("<b>`<i>`"), "&lt;b&gt;`<i>`");
    }

    fn names(lead: &str, names: &[&str], tail: &str) -> Vec<Part> {
        let mut line = vec![Part::Text(format!("{lead} "))];
        for (i, name) in names.iter().enumerate() {
            if i > 0 {
                line.push(Part::Text(", ".into()));
            }
            line.push(Part::Name((*name).into()));
        }
        line.push(Part::Text(tail.into()));
        line
    }

    #[test]
    fn why_not_a_and_caps_wrap_server_names_in_code_spans_and_escape_the_rest() {
        let mut report = crate::tests::report_for(crate::tests::GOOD);
        report.why_not_a_parts = vec![names(
            "Quality 0: QUAL002 on @everyone",
            &["getData", "[x](https://evil.example)"],
            "",
        )];
        report.caps_parts = vec![names("capped at B: 1 error (QUAL001 on", &["a|b"], ")")];
        let text = report.to_markdown();
        assert!(
            text.contains(
                "- Quality 0: QUAL002 on @\u{200d}everyone `getData`, `[x](https://evil.example)`"
            ),
            "{text}"
        );
        assert!(
            text.contains("- capped at B: 1 error (QUAL001 on `a\\|b`)"),
            "{text}"
        );
    }

    #[test]
    fn a_backtick_in_a_name_is_escaped_not_wrapped_and_leaves_its_neighbours_alone() {
        let mut report = crate::tests::report_for(crate::tests::GOOD);
        report.why_not_a_parts = vec![
            names("Spec 40: SPEC005 on", &["a`b", "`", "ok", "x``y"], ""),
            names("Quality 0: QUAL002 on", &["`", "a`b", "ok"], ""),
        ];
        let text = report.to_markdown();
        assert!(
            text.contains("- Spec 40: SPEC005 on a\\`b, \\`, `ok`, x\\`\\`y"),
            "{text}"
        );
        assert!(
            text.contains("- Quality 0: QUAL002 on \\`, a\\`b, `ok`"),
            "{text}"
        );
    }

    #[test]
    fn a_tool_or_param_name_in_a_message_is_an_escaped_code_span() {
        let finding = Finding::new(
            "QUAL014",
            Severity::Info,
            Category::Quality,
            "Prompt `ar|gs` has `@everyone` without description (`state`)",
        )
        .with_tool("ar|gs")
        .with_pointer("/tools/0/inputSchema/properties/state");
        let cell = message_cell(&finding);
        assert!(cell.starts_with("Prompt `ar\\|gs` has "), "{cell}");
        // A quoted span that is not a name of this finding is server text, so it stays escaped.
        assert!(cell.contains("\\`@\u{200d}everyone\\`"), "{cell}");
        assert!(cell.contains("(`state`)"), "{cell}");
        // A name with a backtick in it can never match a span, so it is never made into one.
        let hostile = Finding::new(
            "QUAL001",
            Severity::Warn,
            Category::Quality,
            "bad `a`b` name",
        )
        .with_tool("a`b");
        let cell = message_cell(&hostile);
        assert!(cell.contains("\\`a\\`") && cell.contains("b\\`"), "{cell}");
        assert_eq!(cell.matches("\\`").count(), 3, "{cell}");
    }

    #[test]
    fn code_spans_fence_around_backticks_and_hide_a_pipe() {
        assert_eq!(code_span("a|b"), "`a\\|b`");
        assert_eq!(code_span("a`b"), "``a`b``");
        assert_eq!(code_span("`a"), "`` `a ``");
    }

    #[test]
    fn counts_in_the_table_the_summary_and_the_details_agree() {
        for text in [
            crate::tests::EVERYTHING,
            crate::tests::MODERN_MIGRATION,
            crate::tests::GOOD,
        ] {
            let report = crate::tests::report_for(text);
            let markdown = report.to_markdown();
            let in_table: usize = markdown
                .lines()
                .skip_while(|line| !line.starts_with("| Category"))
                .skip(2)
                .take_while(|line| line.starts_with('|'))
                .map(|line| {
                    let cell = line.split('|').nth(3).unwrap().trim();
                    cell.split_whitespace()
                        .next()
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0)
                })
                .sum();
            assert_eq!(in_table, report.findings.len(), "{markdown}");
            let summary = format!("<summary>All {} (", findings_noun(report.findings.len()));
            assert!(markdown.contains(&summary), "{markdown}");
            let rows = markdown
                .lines()
                .skip_while(|line| !line.starts_with("<details>"))
                .filter(|line| line.starts_with("| ") && !line.starts_with("| Severity"))
                .count();
            assert_eq!(rows, report.findings.len(), "{markdown}");
        }
    }

    #[test]
    fn migration_findings_have_their_own_row_for_a_legacy_server_and_count_as_spec_for_a_modern_one()
     {
        let legacy = crate::tests::report_for(crate::tests::EVERYTHING).to_markdown();
        assert!(
            legacy.contains("| Migration | n/a | 4 findings: 4 info |"),
            "{legacy}"
        );
        assert!(legacy.contains("| Spec | 100 | no findings |"), "{legacy}");
        assert!(
            legacy.contains(
                "Migration readiness is tracked separately and does not affect the grade."
            ),
            "{legacy}"
        );
        assert!(
            legacy.contains("(7 quality, 1 performance, 4 migration)</summary>"),
            "{legacy}"
        );
        let modern = crate::tests::report_for(crate::tests::MODERN_MIGRATION).to_markdown();
        assert!(!modern.contains("| Migration |"), "{modern}");
        assert!(
            modern.contains("| Spec | 80 | 1 finding: 1 error (incl. 1 migration) |"),
            "{modern}"
        );
        assert!(
            modern.contains("(1 spec incl. 1 migration)</summary>"),
            "{modern}"
        );
        assert!(!modern.contains("does not affect the grade"), "{modern}");
        assert!(modern.contains("so they affect the grade"), "{modern}");
        // The grouped finding is listed per rule with its tools, not once per tool.
        assert!(legacy.contains("| \u{d7} 3 tools |"), "{legacy}");
        assert!(
            legacy.contains("- QUAL013 (3 tools): echo, get-annotated-message,"),
            "{legacy}"
        );
    }
}
