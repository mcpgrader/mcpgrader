//! Quality rubric v3 (QUAL001 to QUAL015). Weights live in [`crate::rubric`].

pub mod description;
pub mod params;
pub mod server;

/// Spec page that describes tool definitions.
pub const TOOLS_SPEC_URL: &str =
    "https://modelcontextprotocol.io/specification/2026-07-28/server/tools";
