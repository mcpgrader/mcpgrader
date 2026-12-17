//! Extra pages (`--page <slug>=<file>`): a Markdown file rendered into `<slug>.html`.
//!
//! The Markdown comes from the site operator, but it is still treated as untrusted:
//! raw HTML becomes escaped text, images are dropped (their alt text stays), and a link
//! survives only when it is `http(s)`, a `#anchor` or a relative path.

use std::collections::BTreeSet;

use mcpgrader_core::clean;
use pulldown_cmark::{CowStr, Event, HeadingLevel, LinkType, Options, Parser, Tag, TagEnd, html};

use super::Builder;
use super::html::{Head, Nav, esc};

/// Largest Markdown file, in bytes.
pub const PAGE_MAX_BYTES: usize = 256 * 1024;
/// Longest slug, in characters.
const SLUG_MAX: usize = 40;
/// Slugs that would collide with a file or folder of the site.
const RESERVED: [&str; 6] = ["index", "about", "servers", "assets", "og", "data"];

/// The text of one extra page, before it is rendered.
#[derive(Debug, Clone, Copy)]
pub struct PageSource<'a> {
    pub slug: &'a str,
    pub markdown: &'a str,
}

/// A rendered extra page.
#[derive(Debug, Clone)]
pub(super) struct ExtraPage {
    pub slug: String,
    pub title: String,
    /// Sanitized HTML.
    pub body: String,
}

/// Whether `slug` is `a-z0-9` words joined by single hyphens, at most [`SLUG_MAX`] long.
pub fn valid_page_slug(slug: &str) -> bool {
    slug.len() <= SLUG_MAX
        && slug.split('-').all(|word| {
            !word.is_empty()
                && word
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// Validate the sources and render them, in order. The error is a usage message.
pub(super) fn render_pages(sources: &[PageSource<'_>]) -> Result<Vec<ExtraPage>, String> {
    let mut seen = BTreeSet::new();
    let mut pages = Vec::new();
    for source in sources {
        let slug = source.slug;
        if !valid_page_slug(slug) {
            return Err(format!(
                "page slug `{}` must be lowercase words joined by hyphens (a-z, 0-9, at most {SLUG_MAX} characters)",
                clean(slug)
            ));
        }
        if RESERVED.contains(&slug) {
            return Err(format!("page slug `{slug}` is reserved"));
        }
        if !seen.insert(slug) {
            return Err(format!("page slug `{slug}` is given twice"));
        }
        if source.markdown.len() > PAGE_MAX_BYTES {
            return Err(format!(
                "page `{slug}` is larger than {} KiB",
                PAGE_MAX_BYTES / 1024
            ));
        }
        let (title, body) = render_markdown(&strip_invisible(source.markdown))
            .ok_or_else(|| format!("page `{slug}` needs a `# ` heading to use as its title"))?;
        pages.push(ExtraPage {
            slug: slug.to_string(),
            title,
            body,
        });
    }
    Ok(pages)
}

/// `text` without control characters (but newlines and tabs), bidi and zero-width characters.
fn strip_invisible(text: &str) -> String {
    text.chars()
        .filter(|&c| {
            c == '\n'
                || c == '\t'
                || !(c.is_control()
                    || super::is_format_char(c)
                    || matches!(c, '\u{2028}' | '\u{2029}'))
        })
        .collect()
}

/// Whether a link target may stay a link.
fn link_allowed(dest: &str) -> bool {
    let dest = dest.trim();
    if dest.is_empty() || dest.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    // Browsers read `\` as `/`, and a root-relative link breaks under a sub-path.
    if dest.starts_with('/') || dest.contains('\\') || dest.to_ascii_lowercase().contains("%5c") {
        return false;
    }
    let scheme_end = dest.find(|c: char| !(c.is_ascii_alphanumeric() || "+-.".contains(c)));
    match scheme_end {
        Some(end) if end > 0 && dest[end..].starts_with(':') => {
            let scheme = dest[..end].to_ascii_lowercase();
            (scheme == "http" || scheme == "https")
                && dest[end..].starts_with("://")
                && dest.len() > end + 3
        }
        _ => !dest.contains(':') || dest.starts_with('#'),
    }
}

/// Text of the events of a heading, without markup.
fn plain_text(events: &[Event<'_>]) -> String {
    let mut text = String::new();
    for event in events {
        if let Event::Text(t) | Event::Code(t) = event {
            text.push_str(t);
        } else if matches!(event, Event::SoftBreak | Event::HardBreak) {
            text.push(' ');
        }
    }
    text
}

fn heading_slug(text: &str) -> String {
    let mut slug = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "section".to_string()
    } else {
        slug.chars().take(60).collect()
    }
}

/// The title (the first `# ` heading) and the sanitized HTML of the rest. `None`
/// without a title.
fn render_markdown(markdown: &str) -> Option<(String, String)> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut events: Vec<Event<'_>> = Vec::new();
    let mut links: Vec<bool> = Vec::new();
    for event in Parser::new_ext(markdown, options) {
        let event = match event {
            Event::Html(text) | Event::InlineHtml(text) => Event::Text(text),
            Event::Start(Tag::HtmlBlock) => Event::Start(Tag::Paragraph),
            Event::End(TagEnd::HtmlBlock) => Event::End(TagEnd::Paragraph),
            Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => continue,
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let keep = link_type != LinkType::Email && link_allowed(&dest_url);
                links.push(keep);
                if !keep {
                    continue;
                }
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                })
            }
            Event::End(TagEnd::Link) => {
                if links.pop() == Some(false) {
                    continue;
                }
                Event::End(TagEnd::Link)
            }
            other => other,
        };
        events.push(event);
    }

    let first = events.iter().position(|e| {
        matches!(
            e,
            Event::Start(Tag::Heading {
                level: HeadingLevel::H1,
                ..
            })
        )
    })?;
    let last = first
        + events[first..]
            .iter()
            .position(|e| matches!(e, Event::End(TagEnd::Heading(_))))?;
    let title = clean(&plain_text(&events[first + 1..last]));
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return None;
    }
    events.drain(first..=last);

    // `main` is the id of the page's own landmark.
    let mut used: BTreeSet<String> = BTreeSet::from(["main".to_string()]);
    let mut i = 0;
    while i < events.len() {
        if matches!(events[i], Event::Start(Tag::Heading { .. })) {
            let end = i + events[i..]
                .iter()
                .position(|e| matches!(e, Event::End(TagEnd::Heading(_))))
                .unwrap_or(events.len() - i - 1);
            let base = heading_slug(&plain_text(&events[i + 1..end]));
            let mut id = base.clone();
            let mut n = 2;
            while !used.insert(id.clone()) {
                id = format!("{base}-{n}");
                n += 1;
            }
            if let Event::Start(Tag::Heading {
                level,
                id: slot,
                classes,
                attrs,
            }) = &mut events[i]
            {
                if *level == HeadingLevel::H1 {
                    *level = HeadingLevel::H2;
                }
                *slot = Some(CowStr::from(id.clone()));
                classes.clear();
                attrs.clear();
            }
            if let Event::End(TagEnd::Heading(level)) = &mut events[end]
                && *level == HeadingLevel::H1
            {
                *level = HeadingLevel::H2;
            }
            // The heading links to itself so a section can be shared by URL. A heading that
            // already holds a link is left alone: links cannot nest.
            let has_link = events[i + 1..end]
                .iter()
                .any(|e| matches!(e, Event::Start(Tag::Link { .. })));
            let mut end = end;
            if !has_link {
                events.insert(end, Event::Html(CowStr::from("</a>")));
                events.insert(
                    i + 1,
                    Event::Html(CowStr::from(format!(
                        "<a href=\"#{id}\" class=\"heading-anchor\">"
                    ))),
                );
                end += 2;
            }
            i = end;
        }
        i += 1;
    }

    let mut body = String::new();
    html::push_html(&mut body, events.into_iter());
    Some((title, body))
}

impl Builder<'_> {
    /// `<slug>.html`, in the order the pages were given.
    pub(super) fn extra_page(&self, page: &ExtraPage) -> String {
        let main = format!(
            "<main id=\"main\" class=\"mx-auto max-w-6xl px-4 pb-20 pt-10 sm:px-6 sm:pt-14\">\n  \
             <div class=\"max-w-2xl\">\n    <h1 class=\"text-4xl font-semibold tracking-[-0.03em] text-balance sm:text-5xl\">{}</h1>\n  </div>\n  \
             <div class=\"prose prose-md mt-10 min-w-0 max-w-3xl\">\n{}  </div>\n</main>\n",
            esc(&page.title),
            page.body,
        );
        let head = Head {
            title: format!("{} \u{b7} {}", page.title, self.options.title),
            description: page.title.clone(),
            path: format!("{}.html", page.slug),
            og_image: None,
            crumbs: Vec::new(),
        };
        let nav = if self.is_methodology(page) {
            Nav::About
        } else {
            Nav::Page
        };
        self.page(0, &head, nav, &main)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(md: &str) -> String {
        render_markdown(md).unwrap().1
    }

    #[test]
    fn links_are_filtered() {
        for ok in [
            "https://h.io/x",
            "HTTP://h.io",
            "#top",
            "other.html",
            "docs/a.html#x",
        ] {
            assert!(link_allowed(ok), "{ok}");
        }
        for bad in [
            "javascript:alert(1)",
            "JaVaScript:x",
            "data:text/html,x",
            "mailto:a@b.io",
            "//evil.io",
            "/abs",
            "/\\evil.io",
            "/%5cevil.io",
            "/%5Cevil.io",
            "a%5Cb",
            "/%2fevil.io",
            "\\\\evil.io",
            "ftp://h.io",
            "https:",
            "https:foo",
            "",
            "a b",
            "java\tscript:x",
        ] {
            assert!(!link_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn control_bidi_and_zero_width_characters_are_stripped() {
        let md = "# Ti\u{1b}[31mtle\u{202e}\n\nA\u{0}B\u{200b}C\u{2066}D\r\n\n\tkeep\n";
        let pages = render_pages(&[PageSource {
            slug: "p",
            markdown: md,
        }])
        .unwrap();
        assert_eq!(pages[0].title, "Ti[31mtle");
        assert!(pages[0].body.contains("ABCD"));
        assert!(pages[0].body.contains("keep"));
        for page in [&pages[0].title, &pages[0].body] {
            assert!(
                !page
                    .chars()
                    .any(|c| c.is_control() && c != '\n' && c != '\t'),
                "{page:?}"
            );
            assert!(!page.contains(['\u{202e}', '\u{200b}', '\u{2066}']));
        }
    }

    #[test]
    fn title_is_required() {
        assert!(render_markdown("no heading").is_none());
        assert!(render_markdown("## only h2").is_none());
        assert_eq!(
            render_markdown("# Hi *there*\n\ntext").unwrap().0,
            "Hi there"
        );
    }

    #[test]
    fn raw_html_and_images_are_neutralized() {
        let out = body(
            "# T\n\n<script>alert(1)</script>\n\nx <b onclick=1>y</b> ![alt text](http://h.io/i.png)",
        );
        assert!(!out.contains("<script"));
        assert!(!out.contains("<b "));
        assert!(!out.contains("<img"));
        assert!(out.contains("&lt;script&gt;"));
        assert!(out.contains("alt text"));
    }

    #[test]
    fn heading_ids_are_unique_and_stable() {
        let out = body("# T\n\n## Same\n\n## Same\n\n# Main\n\n## !!!");
        assert!(out.contains("<h2 id=\"same\">"));
        assert!(out.contains("<h2 id=\"same-2\">"));
        assert!(out.contains("<h2 id=\"main-2\">"));
        assert!(out.contains("<h2 id=\"section\">"));
    }

    #[test]
    fn headings_link_to_themselves() {
        let out = body("# T\n\n## Rank *order*\n\n### See [docs](https://h.io)");
        assert!(
            out.contains("<h2 id=\"rank-order\"><a href=\"#rank-order\" class=\"heading-anchor\">Rank <em>order</em></a></h2>"),
            "{out}"
        );
        assert!(
            out.contains("<h3 id=\"see-docs\">See <a href=\"https://h.io\">docs</a></h3>"),
            "{out}"
        );
    }
}
