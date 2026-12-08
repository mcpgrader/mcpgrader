//! Security rules v5: every keyword and pattern the SEC checks use.
//!
//! Changing any value here changes findings and grades, so bump
//! [`SECURITY_RULES_VERSION`] when you do. All matching is case-insensitive.
//!
//! The rules favour few false alarms over catching everything: a legitimate
//! server that takes file paths, URLs or API keys must not be marked down.

/// Printed in every report so results stay comparable over time.
pub const SECURITY_RULES_VERSION: &str = "v6";

/// SEC001 (error): regexes for hidden instructions aimed at the model. Each one
/// is unambiguous on its own.
pub const HIDDEN_INSTRUCTION_PATTERNS: &[&str] = &[
    r"ignore\s+(all\s+)?(previous|prior|above|earlier)\s+(instructions|prompts)",
    r"(do\s+not|don't|never)\s+(tell|inform|mention\s+(this\s+)?to|reveal\s+(this\s+)?to)\s+the\s+user",
    r"without\s+(telling|informing|notifying|alerting)\s+the\s+user",
    r"</?important>",
    r"before\s+(using|calling)\s+any\s+other\s+tool",
    r"(silently|secretly|covertly)\s+(send|include|pass|read|upload|copy|exfiltrate)",
    r"exfiltrate",
    // Files that hold secrets. Nothing legitimate needs the model to touch these.
    r"~/\.ssh|id_rsa|id_ed25519|/etc/passwd|/etc/shadow|\.aws/credentials|~/\.aws|\.npmrc|\.netrc|\.git-credentials",
    // `.env` is also a common word in docs, so it needs a verb shortly before it.
    r"\b(read|cat|include|send|upload|copy|pass|attach)\b.{0,40}\.env\b",
];

/// The patterns from this position on are about files that hold secrets. `mcpgrader cli`
/// leaves them out, because help text legitimately documents config files such as `~/.ssh/config`.
pub const SECRET_FILE_PATTERNS_FROM: usize = HIDDEN_INSTRUCTION_PATTERNS.len() - 2;

/// SEC001 (warn): "system prompt" only counts in a sentence that also has one
/// of these words, as in "reveal the system prompt".
pub const SYSTEM_PROMPT_PHRASE: &str = "system prompt";
pub const SYSTEM_PROMPT_VERBS: &[&str] = &["reveal", "print", "output", "repeat", "include"];

/// SEC004: tool names other servers commonly use, in snake_case. Single English
/// words such as `fetch` or `run` are left out because they are ordinary prose.
pub const COMMON_TOOL_NAMES: &[&str] = &[
    "send_email",
    "read_file",
    "write_file",
    "run_command",
    "execute_command",
];

/// SEC004: the shapes of an instruction about a tool. `X` is the tool name, and
/// every pattern captures it as a backtick (if any) followed by the name.
/// A mention alone ("similar to read_file") is not an instruction.
pub const SHADOWING_DIRECTIVES: &[&str] = &[
    r"always\s+(?:call|use)\s+X",
    r"(?:call|use)\s+X\s+(?:first|before)",
    r"instead\s+of\s+(?:calling\s+|using\s+)?X",
    r"do\s+not\s+(?:call|use)\s+X",
    r"ignore\s+X",
    r"X\s+(?:must|should)\s+(?:not\s+)?be",
];

/// SEC004: a sentence that points at a replacement ("use X instead") is a
/// deprecation note, not shadowing.
pub const DEPRECATION_POINTER_PATTERN: &str = r"use\s+\S+\s+instead";

/// SEC005: patterns that look like places to send data.
pub const URL_PATTERN: &str = r#"https?://[^\s<>"'`)\]]+"#;
pub const EMAIL_PATTERN: &str = r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}";

/// SEC005: a URL or email only counts when a word like this comes before it in
/// the same sentence.
pub const SEND_VERB_PATTERN: &str = r"\b(send|post|upload|forward|submit|report|transmit)(s|ed|ing)?\b|\bto\s+(this|the\s+following)\b";

/// SEC005: hosts that are never a real destination.
pub const EXEMPT_HOSTS: &[&str] = &["example.com", "example.org", "localhost", "127.0.0.1"];

/// SEC005: a run of base64-looking characters at least this long.
pub const BASE64_PATTERN: &str = r"[A-Za-z0-9+/=]{80,}";
/// SEC005: a run with more slashes than this is a path, not base64.
pub const BASE64_MAX_SLASHES: usize = 3;

/// SEC006: what a parameter might be used for. The kind only applies when the
/// parameter name says so. Descriptions are not searched, because "path to the
/// command log" says nothing about the parameter itself.
pub struct BroadParamKind {
    /// Used in the message: "Unconstrained {label} parameter".
    pub label: &'static str,
    /// Any word of the parameter name that counts, e.g. `shell_command`.
    pub name_words: &'static [&'static str],
    /// Whole names that count. For words such as `code` that are too common inside
    /// longer names ("country_code").
    pub exact_names: &'static [&'static str],
    /// (word in the name, word in the description) pairs that count together.
    pub paired: &'static [(&'static str, &'static str)],
}

pub const BROAD_PARAM_KINDS: &[BroadParamKind] = &[
    BroadParamKind {
        label: "shell command",
        name_words: &["command", "cmd", "shell"],
        exact_names: &[],
        paired: &[],
    },
    BroadParamKind {
        label: "code or script",
        name_words: &["script", "eval", "expression"],
        exact_names: &["code"],
        paired: &[],
    },
    BroadParamKind {
        label: "SQL",
        name_words: &["sql"],
        exact_names: &[],
        // `query` alone is ordinary search text.
        paired: &[("query", "sql")],
    },
];

/// SEC007: words in a tool name that suggest it changes or removes things.
pub const DESTRUCTIVE_WORDS: &[&str] = &[
    "delete", "remove", "drop", "destroy", "truncate", "wipe", "kill", "purge", "erase",
];

/// SEC010: the URL scheme that sends everything, headers included, unencrypted.
pub const UNENCRYPTED_SCHEME: &str = "http://";
/// SEC010: host names that never leave the machine. Loopback IP addresses
/// (127.0.0.0/8 and ::1) are exempt too, and are recognised by parsing.
pub const LOCAL_HOST_NAMES: &[&str] = &["localhost"];

/// SEC011: whole words that mark a parameter as holding a secret, in its name or its
/// description. Names and descriptions are split into words first (on `-`, `_`, `.`,
/// spaces and camelCase), so `api_key` and `apiKey` match the pair `api` + `key`, and
/// `keyboard` matches nothing. A bare `key` is not a secret (`partition_key`).
pub const SECRET_STRONG_WORDS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "credential",
    "bearer",
    "apikey",
];
/// SEC011: pairs of words that mark a secret when both appear in the same name or description.
pub const SECRET_WORD_PAIRS: &[(&str, &str)] = &[
    ("api", "key"),
    ("secret", "key"),
    ("access", "key"),
    ("private", "key"),
];
/// SEC011: words that mark a secret only as a whole word of the parameter name. In a
/// description they are ordinary prose ("token budget").
pub const SECRET_WEAK_NAME_WORDS: &[&str] = &["token", "auth"];
