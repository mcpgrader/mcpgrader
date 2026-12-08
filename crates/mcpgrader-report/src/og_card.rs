//! Data for one server's social card (OG image).

/// What the social card shows. Every string is server-supplied or user-supplied and untrusted.
#[derive(Debug, Clone)]
pub struct OgCard {
    pub name: String,
    pub vendor: Option<String>,
    pub grade: char,
    pub score: u32,
    pub tools: usize,
    pub tokens: Option<u64>,
    pub version: Option<String>,
    /// YYYY-MM-DD
    pub date: String,
    /// e.g. "mcpgrader.github.io/leaderboard"
    pub site_label: String,
    pub categories: Vec<(String, u32)>,
}
