use mcpgrader_core::redact_url;
use url::Url;

/// Characters that end a URL inside free text.
fn ends_url(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ')' | '(' | ',')
}

/// Remove secrets that `url` may carry from `text`: every occurrence of the raw URL
/// becomes its redacted form, and any other URL on the same origin loses its query
/// and fragment. Error strings from reqwest and rmcp embed the full URL.
pub fn scrub(text: &str, url: &Url) -> String {
    let redacted = redact_url(url);
    let mut text = text.replace(url.as_str(), &redacted);
    let origin = url.origin().ascii_serialization();
    let mut out = String::with_capacity(text.len());
    while let Some(start) = text.find(&origin) {
        out.push_str(&text[..start]);
        let rest = &text[start..];
        let end = rest.find(ends_url).unwrap_or(rest.len());
        let (token, tail) = rest.split_at(end);
        match token.find(['?', '#']) {
            Some(cut) => {
                out.push_str(&token[..cut]);
                if token[cut..].starts_with('?') {
                    out.push_str("?<redacted>");
                }
            }
            None => out.push_str(token),
        }
        text = tail.to_string();
    }
    out.push_str(&text);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubs_raw_url_and_same_origin_queries() {
        let url = Url::parse("http://127.0.0.1:1/mcp?token=SECRETQ#f").unwrap();
        let text = "error sending request for url (http://127.0.0.1:1/mcp?token=SECRETQ): refused; \
                    redirect http://127.0.0.1:1/other?token=SECRETQ done";
        let scrubbed = scrub(text, &url);
        assert!(!scrubbed.contains("SECRETQ"), "{scrubbed}");
        assert!(scrubbed.contains("http://127.0.0.1:1/mcp?<redacted>"));
        assert!(scrubbed.contains("http://127.0.0.1:1/other?<redacted> done"));
    }

    #[test]
    fn leaves_other_text_alone() {
        let url = Url::parse("https://h.test/mcp").unwrap();
        assert_eq!(scrub("plain text", &url), "plain text");
    }
}
