//! Quality rubric v3: every weight, threshold and word list in one place.
//!
//! Changing any value here changes grades, so bump [`RUBRIC_VERSION`] when you do.
//!
//! Quality is share-based (see [`crate::score_quality`]): each rule costs
//! `PENALTY_SCALE * weight * sqrt(share of tools affected)`, using [`quality_weight`].
//! The per-finding point constants below only mark a finding as scored and cap
//! how much one tool contributes to a parameter rule's message; the points a
//! finding displays are the rule penalty, assigned when a report is built.

/// Printed in every report so grades stay comparable over time.
pub const RUBRIC_VERSION: &str = "v3";

/// Multiplier on `weight * sqrt(share)` for a rule that affects tools.
pub const PENALTY_SCALE: f64 = 1.45;
/// A server-level finding (no tool) costs this fraction of its rule weight.
pub const SERVER_LEVEL_FACTOR: f64 = 0.5;

/// A tool's detail score starts here and loses each affecting rule's weight.
pub const MAX_TOOL_SCORE: u32 = 100;

/// Weight of a quality rule: the penalty if it affected every tool, before the scale.
pub fn quality_weight(id: &str) -> f64 {
    match id {
        "QUAL001" => 45.0,
        "QUAL002" => 28.0,
        "QUAL003" => 22.0,
        "QUAL004" => 12.0,
        "QUAL005" => 25.0,
        "QUAL006" => 18.0,
        "QUAL007" => 5.0,
        "QUAL008" => 12.0,
        "QUAL009" => 3.0,
        "QUAL010" => 8.0,
        "QUAL011" => 18.0,
        "QUAL012" => 18.0,
        "QUAL013" => 8.0,
        "QUAL014" => 4.0,
        "QUAL015" => 24.0,
        _ => 0.0,
    }
}

// QUAL015: thin REST-proxy tool. The last word of the name (or the whole name) is
// one of `HTTP_VERBS`, a string param is named one of `PATH_PARAMS`, and the tool
// has a free-form object param or at most `THIN_PROXY_MAX_PARAMS` params.
pub const HTTP_VERBS: &[&str] = &["get", "post", "put", "patch", "delete"];
pub const PATH_PARAMS: &[&str] = &["path", "endpoint", "route", "api_path", "url_path"];
pub const THIN_PROXY_MAX_PARAMS: usize = 3;

/// Warn and info findings of these rules are heuristics: F never rests on them alone.
pub const HEURISTIC_RULES: &[&str] = &[
    "SEC004", "SEC005", "SEC006", "SEC007", "QUAL003", "QUAL007", "QUAL010", "QUAL012", "QUAL013",
    "QUAL015",
];

// QUAL001: missing or empty description.
pub const MISSING_DESCRIPTION: u32 = 40;

// QUAL002: too short.
pub const SHORT_DESCRIPTION: u32 = 20;
pub const MIN_DESCRIPTION_CHARS: usize = 20;
pub const MIN_DESCRIPTION_WORDS: usize = 4;

// QUAL003: vague. It fires when the description only restates the tool name,
// or when at least `VAGUE_WORD_RATIO` of its words are in `VAGUE_WORDS` and it
// contains no word from `ACTION_WORDS` (a crude "has a verb" test). Action
// words match exactly or with a plural/third-person `s` or `es` ("lists").
pub const VAGUE: u32 = 15;
pub const VAGUE_WORD_RATIO: f64 = 0.5;
pub const VAGUE_WORDS: &[&str] = &[
    "helper", "utility", "handles", "stuff", "things", "does", "various", "misc", "tool",
    "function",
];
pub const ACTION_WORDS: &[&str] = &[
    "get",
    "list",
    "create",
    "update",
    "delete",
    "search",
    "fetch",
    "read",
    "write",
    "send",
    "return",
    "compute",
    "convert",
    "run",
    "find",
    "add",
    "remove",
    "set",
    "query",
    "retrieve",
    "generate",
    "calculate",
    "execute",
    "check",
    "validate",
    "download",
    "upload",
    "open",
    "close",
    "show",
    "display",
    "post",
    "modify",
    "save",
    "load",
    "parse",
    "build",
    "echo",
    "lookup",
    "count",
    "sum",
    "stop",
    "start",
    "install",
    "transform",
    "translate",
];

// QUAL004: overlong, measured in characters (token counts arrive in phase 4).
pub const LONG_DESCRIPTION_CHARS: usize = 1024;
pub const VERY_LONG_DESCRIPTION_CHARS: usize = 2048;
pub const LONG_DESCRIPTION: u32 = 10;
pub const VERY_LONG_DESCRIPTION_EXTRA: u32 = 10;

// QUAL005/006: only top-level `inputSchema.properties` are inspected.
pub const PARAM_NO_DESCRIPTION: u32 = 5;
pub const PARAM_NO_DESCRIPTION_CAP: u32 = 25;
pub const PARAM_NO_TYPE: u32 = 5;
pub const PARAM_NO_TYPE_CAP: u32 = 15;

// QUAL007: enum-like text without an `enum`. Per param.
pub const ENUM_LIKE_PARAM: u32 = 3;

// QUAL008: `required` mismatch.
pub const REQUIRED_MISMATCH: u32 = 10;

// QUAL009: no-param tool without `additionalProperties: false`.
pub const LOOSE_EMPTY_SCHEMA: u32 = 2;

// QUAL010: naming. Server level, deducted once.
pub const NAMING: u32 = 5;
pub const GENERIC_NAMES: &[&str] = &["run", "execute", "query", "call", "do", "process", "handle"];
pub const NEAR_DUPLICATE_DISTANCE: usize = 2;
/// Shorter names are skipped: `get_a` and `get_b` are one edit apart on purpose.
pub const NEAR_DUPLICATE_MIN_CHARS: usize = 6;
/// Names that differ only in one of these verbs (`jira_get` / `jira_put`) are a
/// deliberate family, not near-duplicates.
pub const NAME_VERBS: &[&str] = &[
    "get", "list", "post", "put", "patch", "delete", "create", "update", "set", "add", "remove",
    "read", "write", "search", "fetch", "start", "stop", "enable", "disable", "on", "off", "open",
    "close", "drop", "drag", "show", "hide", "lock", "unlock", "attach", "detach",
];
/// Names longer than this are not compared for near-duplicates (spec names are at most 128).
pub const NEAR_DUPLICATE_MAX_CHARS: usize = 128;
/// The pairwise checks (QUAL010 near-duplicate names, QUAL012) compare every pair
/// of tools, so above this many tools they are skipped to bound the run time.
pub const PAIRWISE_MAX_TOOLS: usize = 500;

// QUAL011: missing `title` or `annotations`.
pub const MISSING_METADATA: u32 = 3;

// QUAL012: near-identical descriptions. Applied once to each affected tool.
pub const SIMILAR_DESCRIPTION: u32 = 10;
pub const SIMILARITY_THRESHOLD: f64 = 0.8;
/// Both descriptions need at least this many distinct words to be compared.
pub const SIMILARITY_MIN_WORDS: usize = 4;

// QUAL013: description does not say what is returned. Matched as substrings of
// the lowercased description, so "return" also covers "returns" and "returned".
// Only read-style tools are checked: `readOnlyHint: true`, or a name whose first
// word is one of `READ_VERBS`. One finding per server lists the tools; each flagged
// tool still loses `NO_RETURN_INFO` from its own score.
pub const NO_RETURN_INFO: u32 = 3;
/// How many tool names the QUAL013 message lists before saying "+N more".
pub const NO_RETURN_LISTED_TOOLS: usize = 10;
/// Listed names stop at this many characters in all, so the "+N more" suffix fits in a report line.
pub const NO_RETURN_LISTED_CHARS: usize = 110;
/// A single listed name is cut to this many characters.
pub const NO_RETURN_NAME_CHARS: usize = 60;
pub const READ_VERBS: &[&str] = &[
    "get", "list", "search", "find", "fetch", "read", "query", "describe", "show", "lookup",
    "count", "check",
];
pub const RETURN_PHRASES: &[&str] = &[
    "return", "output", "gives", "yields", "responds", "result", "list of", "provides",
];

// QUAL014: prompt arguments without a description. Server level.
pub const PROMPT_ARG_NO_DESCRIPTION: u32 = 2;
pub const PROMPT_ARG_NO_DESCRIPTION_CAP: u32 = 10;
