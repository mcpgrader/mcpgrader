//! Shared types for mcpgrader.
//!
//! The probe crate produces a [`Snapshot`]; the checks crate turns a snapshot
//! into [`Finding`]s. Everything here is plain data with serde derives, so a
//! snapshot can be written to disk and graded again later.

mod cli;
mod finding;
mod redact;
mod sanitize;
mod snapshot;

pub use cli::{
    CLI_SNAPSHOT_VERSION, CliSnapshot, CommandProbe, CommandRoute, Confidence, Entry, Invocation,
    MAX_NOTE_BYTES, MAX_RUNS, MAX_SNAPSHOT_BYTES, MAX_SNAPSHOT_COMMANDS, MAX_STREAM_BYTES,
    ParsedHelp, SNAPSHOT_BUDGET_BYTES, cut_text, json_error_text, precheck_json, strip_ansi,
    version_like,
};
pub use finding::{Category, Finding, Severity};
pub use redact::{redact_args, redact_text, redact_url};
pub use sanitize::{EXCERPT_CHARS, clean, clean_multiline, excerpt};
pub use snapshot::{
    CallResult, Era, LIST_BASELINE_CAP_MS, LIST_METHODS, RawProbe, RawReply, RawToolsList,
    ServerInfo, Snapshot, Target, Timings, failed_list_method, list_failure,
};
