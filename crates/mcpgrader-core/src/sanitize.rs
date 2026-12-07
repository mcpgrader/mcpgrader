//! Making server-controlled text safe to print on a terminal.

/// Replace characters that could change what the terminal shows, so text from a
/// server cannot move the cursor, recolour the screen or reorder what you read.
///
/// - Control characters (such as ESC) become `\x1b`.
/// - Invisible Unicode "format" characters become `\u{202e}`: bidi overrides
///   that make text read backwards, zero-width characters, the byte order mark,
///   soft hyphens, line and paragraph separators and tag characters.
pub fn clean(text: &str) -> String {
    clean_with(text, false)
}

/// [`clean`], except that a newline stays a newline. For output formats that
/// can show line breaks safely, such as the body of an XML element.
pub fn clean_multiline(text: &str) -> String {
    clean_with(text, true)
}

/// Default length cap for server text placed in one line of output.
pub const EXCERPT_CHARS: usize = 200;

/// A one-line, bounded, terminal-safe version of server text: [`clean`]ed,
/// whitespace runs collapsed to single spaces, and cut to `max_chars`
/// characters (at a char boundary) with a trailing `…`.
pub fn excerpt(text: &str, max_chars: usize) -> String {
    let flattened = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect::<String>();
    let collapsed = flattened.split_whitespace().collect::<Vec<_>>().join(" ");
    // Cut before cleaning so a huge body is never expanded; escapes can grow
    // each char by a few more, so clean first only on the bounded prefix.
    let bounded: String = collapsed.chars().take(max_chars + 1).collect();
    let cleaned = clean(&bounded);
    if cleaned.chars().count() <= max_chars {
        return cleaned;
    }
    let mut out: String = cleaned.chars().take(max_chars.saturating_sub(1)).collect();
    // Do not leave half an escape such as `\x1` at the cut.
    if let Some(at) = out.rfind('\\')
        && out[at..].chars().count() < 9
        && !out[at..].contains(' ')
    {
        out.truncate(at);
    }
    out.push('…');
    out
}

fn clean_with(text: &str, keep_newlines: bool) -> String {
    text.chars()
        .map(|c| {
            if keep_newlines && c == '\n' {
                "\n".to_string()
            } else if c.is_control() {
                format!("\\x{:02x}", u32::from(c))
            } else if is_format_char(c) {
                format!("\\u{{{:04x}}}", u32::from(c))
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// Invisible characters that are not control characters but can still deceive.
fn is_format_char(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'                // soft hyphen
        | '\u{061C}'              // Arabic letter mark
        | '\u{180E}'              // Mongolian vowel separator
        | '\u{200B}'..='\u{200F}' // zero-width space and joiners, left-to-right and right-to-left marks
        | '\u{2028}'..='\u{202E}' // line and paragraph separators, bidi embeddings and overrides
        | '\u{115F}' | '\u{1160}' // Hangul fillers
        | '\u{2060}'..='\u{2064}' // word joiner and invisible operators
        | '\u{2066}'..='\u{206F}' // bidi isolates and deprecated format controls
        | '\u{3164}' | '\u{FFA0}' // Hangul filler variants
        | '\u{FE00}'..='\u{FE0F}' // variation selectors
        | '\u{FEFF}'              // byte order mark / zero-width no-break space
        | '\u{FFF9}'..='\u{FFFB}' // interlinear annotation
        | '\u{E0000}'..='\u{E007F}' // tag characters
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_control_characters() {
        assert_eq!(clean("a\u{1b}[31mb"), "a\\x1b[31mb");
        assert_eq!(clean("a\u{7}b\nc"), "a\\x07b\\x0ac");
    }

    #[test]
    fn multiline_keeps_newlines_only() {
        assert_eq!(clean_multiline("a\nb\r\u{1b}c"), "a\nb\\x0d\\x1bc");
    }

    #[test]
    fn escapes_invisible_format_characters() {
        assert_eq!(clean("a\u{202e}b"), "a\\u{202e}b");
        assert_eq!(
            clean("\u{200b}\u{2066}\u{feff}\u{e0041}"),
            "\\u{200b}\\u{2066}\\u{feff}\\u{e0041}"
        );
        assert_eq!(clean("\u{2060}"), "\\u{2060}");
        assert_eq!(
            clean("\u{2028}\u{2029}\u{61c}\u{ad}\u{180e}\u{206a}\u{206f}\u{fff9}\u{fffb}"),
            "\\u{2028}\\u{2029}\\u{061c}\\u{00ad}\\u{180e}\\u{206a}\\u{206f}\\u{fff9}\\u{fffb}"
        );
    }

    #[test]
    fn escapes_invisible_operators_selectors_and_fillers() {
        assert_eq!(
            clean("\u{2061}\u{2064}\u{fe00}\u{fe0f}\u{115f}\u{1160}\u{3164}\u{ffa0}"),
            "\\u{2061}\\u{2064}\\u{fe00}\\u{fe0f}\\u{115f}\\u{1160}\\u{3164}\\u{ffa0}"
        );
    }

    #[test]
    fn excerpt_caps_a_huge_html_body() {
        let body = format!(
            "<!DOCTYPE html>\n<html>{}</html>",
            "<p>hello</p>\n".repeat(10_000)
        );
        assert!(body.len() > 130_000);
        let out = excerpt(&body, 200);
        assert!(out.chars().count() <= 200, "{}", out.chars().count());
        assert!(out.ends_with('…'));
        assert!(!out.contains('\n'));
    }

    #[test]
    fn excerpt_strips_escapes_and_stays_on_one_line() {
        let out = excerpt(
            "a\u{1b}[31mred\u{1b}]0;title\u{7}\r\n\r\n  b\tc\u{202e}",
            200,
        );
        assert!(!out.contains('\u{1b}') && !out.contains('\n') && !out.contains('\r'));
        assert!(out.contains("\\x1b[31mred"));
        assert!(out.contains(" b c"));
    }

    #[test]
    fn excerpt_cuts_at_a_char_boundary_and_keeps_short_text() {
        assert_eq!(excerpt("short  text", 200), "short text");
        let out = excerpt(&"é\u{1b}".repeat(300), 50);
        assert!(out.chars().count() <= 50);
        assert!(out.ends_with('…'));
    }

    #[test]
    fn leaves_ordinary_text_alone() {
        assert_eq!(
            clean("plain \u{e9} \u{1f600} \u{4e2d}"),
            "plain \u{e9} \u{1f600} \u{4e2d}"
        );
    }
}
