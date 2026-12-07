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
        | '\u{2060}'              // word joiner
        | '\u{2066}'..='\u{206F}' // bidi isolates and deprecated format controls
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
    fn leaves_ordinary_text_alone() {
        assert_eq!(
            clean("plain \u{e9} \u{1f600} \u{4e2d}"),
            "plain \u{e9} \u{1f600} \u{4e2d}"
        );
    }
}
