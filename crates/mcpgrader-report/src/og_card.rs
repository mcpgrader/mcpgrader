//! What the social card of one server page shows.

/// The values drawn on the 1200x630 card of a graded server. Text is cleaned of
/// control characters but not HTML-escaped: the renderer places it in an image.
#[derive(Debug, Clone)]
pub struct OgCard {
    pub name: String,
    pub vendor: Option<String>,
    pub grade: char,
    pub score: u32,
    /// A command-line tool: the card says "commands" where an MCP server's says "tools".
    pub cli: bool,
    /// Tools listed, or commands probed for a CLI.
    pub tools: usize,
    pub tokens: Option<u64>,
    pub version: Option<String>,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// Where the site lives, for the card footer, for example `host/path`.
    pub site_label: String,
    /// Category name and score, in display order.
    pub categories: Vec<(String, u32)>,
}
