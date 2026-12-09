//! `mcpgrader.toml`: defaults for grading, read from `--config` or the working directory.
//!
//! Command line flags override these values. Lists such as `disable` are merged.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use mcpgrader_checks::{Grade, SeverityOverrides, default_severity, is_known_rule};
use mcpgrader_core::{Severity, clean};
use mcpgrader_probe::CallFixture;
use mcpgrader_report::FailUnderSource;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::{LockedArgs, OutputArgs, ProbeTarget, is_http_url, reject_userinfo};

/// File looked for in the current directory when `--config` is not given.
pub const DEFAULT_CONFIG: &str = "mcpgrader.toml";

/// How a config file was found. `./mcpgrader.toml` found on its own is less
/// trusted than one named with `--config`: a pull request can change it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ConfigSource {
    #[default]
    Implicit,
    Explicit,
}

/// What a run took from its config file, for the report.
#[derive(Debug, Clone)]
pub struct ConfigUse {
    pub file: String,
    pub fail_under: Option<(Grade, FailUnderSource)>,
}

/// `--config` and `--no-config`. Shared by grading and `check`.
#[derive(Debug, clap::Args)]
pub struct ConfigArgs {
    /// Config file to read (default: ./mcpgrader.toml when it exists). Flags override its values.
    #[arg(long, value_name = "FILE", conflicts_with = "no_config")]
    pub config: Option<PathBuf>,

    /// Do not read mcpgrader.toml.
    #[arg(long)]
    pub no_config: bool,
}

/// A User-Agent is non-empty, ASCII and has no control characters (a tab is fine).
pub fn valid_user_agent(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii() && (!c.is_control() || c == '\t'))
}

/// The server to grade: a command or a URL, with what it needs. Used for `[server]`
/// in `mcpgrader.toml` and for each entry of a batch file.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerSpec {
    pub command: Option<Vec<String>>,
    pub url: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Values are secrets and may hold `${VAR}` placeholders.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// `User-Agent` for an HTTP server. A `User-Agent` in `headers` wins over it.
    pub user_agent: Option<String>,
    /// Overall probe time limit in seconds.
    pub timeout: Option<u64>,
}

impl ServerSpec {
    /// Check the spec is usable. The messages never repeat a header value or a URL.
    pub fn validate(&self) -> Result<(), String> {
        match (&self.command, &self.url) {
            (Some(_), Some(_)) => return Err("`command` and `url` are mutually exclusive".into()),
            (None, None) => return Err("needs a `command` or a `url`".into()),
            (Some(command), None) if command.is_empty() => {
                return Err("`command` must not be empty".into());
            }
            (None, Some(url)) => {
                if !is_http_url(url) {
                    return Err("`url` must be an http:// or https:// URL".into());
                }
                reject_userinfo(url)?;
            }
            _ => {}
        }
        if self.command.is_some() && !self.headers.is_empty() {
            return Err("`headers` only applies to a `url` server".into());
        }
        if self.command.is_some() && self.user_agent.is_some() {
            return Err("`user_agent` only applies to a `url` server".into());
        }
        if let Some(user_agent) = &self.user_agent
            && !valid_user_agent(user_agent)
        {
            return Err("`user_agent` must be a non-empty single-line text".into());
        }
        if self.url.is_some() && !self.env.is_empty() {
            return Err(
                "`env` only applies to a `command` server: an HTTP target has no process to pass variables to"
                    .into(),
            );
        }
        if self.timeout == Some(0) {
            return Err("`timeout` must be at least 1 second".into());
        }
        if let Some(name) = self
            .headers
            .keys()
            .find(|name| name.is_empty() || name.contains(':'))
        {
            return Err(format!("invalid header name `{name}`"));
        }
        if let Some(key) = self
            .env
            .keys()
            .find(|key| key.is_empty() || key.contains('='))
        {
            return Err(format!("invalid environment variable name `{key}`"));
        }
        Ok(())
    }

    pub fn target(&self) -> ProbeTarget {
        match (&self.command, &self.url) {
            (_, Some(url)) => ProbeTarget::Http(url.clone()),
            (command, None) => ProbeTarget::Stdio(command.clone().unwrap_or_default()),
        }
    }

    pub fn env_pairs(&self) -> Vec<(String, String)> {
        self.env
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }

    /// Headers as `Name: Value` lines, the form `--header` takes, still holding `${VAR}`.
    pub fn header_lines(&self) -> Vec<String> {
        self.headers
            .iter()
            .map(|(name, value)| format!("{name}: {value}"))
            .collect()
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    server: Option<ServerSpec>,
    #[serde(default)]
    grading: RawGrading,
    #[serde(default)]
    lock: RawLock,
    #[serde(default)]
    output: RawOutput,
    #[serde(default)]
    probe: RawProbeSection,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProbeSection {
    #[serde(default)]
    fixture: Vec<RawFixture>,
}

/// One `[[probe.fixture]]`. `args` may hold secrets, so errors never echo it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFixture {
    tool: String,
    #[serde(default)]
    args: toml::Table,
    calls: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGrading {
    fail_under: Option<String>,
    #[serde(default)]
    disable: Vec<String>,
    #[serde(default)]
    severity: BTreeMap<String, Severity>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLock {
    #[serde(default)]
    locked: bool,
    lockfile: Option<PathBuf>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOutput {
    sarif_file: Option<String>,
}

/// A checked `mcpgrader.toml`.
#[derive(Debug, Default)]
pub struct Config {
    pub source: ConfigSource,
    /// The path as the user gave it, or `./mcpgrader.toml`.
    pub path: String,
    pub server: Option<ServerSpec>,
    pub fail_under: Option<Grade>,
    /// Rule ids, upper case.
    pub disable: Vec<String>,
    pub severity: SeverityOverrides,
    pub locked: bool,
    pub lockfile: Option<PathBuf>,
    pub sarif_file: Option<String>,
    /// Tools to call to measure latency. Needs an explicit `--config`.
    pub fixtures: Vec<CallFixture>,
}

/// Measured calls per fixture when `calls` is not set (one more, unmeasured, warms the tool up).
pub const DEFAULT_FIXTURE_CALLS: u32 = 20;
/// The most measured calls one fixture may ask for.
pub const MAX_FIXTURE_CALLS: u32 = 50;

/// An id that appears twice differing only in case, upper cased.
fn duplicate_ignoring_case<'a>(ids: impl Iterator<Item = &'a String>) -> Option<String> {
    let mut seen: Vec<&str> = Vec::new();
    for id in ids {
        if seen
            .iter()
            .any(|earlier| earlier.eq_ignore_ascii_case(id) && *earlier != id.as_str())
        {
            return Some(id.to_ascii_uppercase());
        }
        seen.push(id);
    }
    None
}

/// Parse TOML into `T`. Errors name the key path and line, and never echo a value
/// (the file can hold header values and tokens); a bad value under `headers` or
/// `env` gets a fixed message.
pub fn parse_toml<T: DeserializeOwned>(text: &str) -> Result<T, String> {
    let line_of = |offset: usize| text[..offset.min(text.len())].matches('\n').count() + 1;
    let deserializer = toml::de::Deserializer::parse(text).map_err(|error| {
        let line = error.span().map_or(0, |span| line_of(span.start));
        format!("line {line}: {}", error.message())
    })?;
    serde_path_to_error::deserialize(deserializer).map_err(|error| {
        let path = error.path().to_string();
        let inner = error.inner();
        let line = inner.span().map_or(0, |span| line_of(span.start));
        let message = if path.contains("headers") || path.contains("env") || path.contains("args") {
            "invalid value (not shown, it may be a secret)"
        } else {
            inner.message()
        };
        if path == "." {
            format!("line {line}: {message}")
        } else {
            format!("`{path}` (line {line}): {message}")
        }
    })
}

impl Config {
    /// Read and check the config named by the args. `Ok(None)` when there is none.
    /// The error is a message for the user; callers exit with the usage code.
    pub fn load(args: &ConfigArgs) -> Result<Option<Self>, String> {
        if args.no_config {
            return Ok(None);
        }
        let (path, source) = match &args.config {
            Some(path) => (path.clone(), ConfigSource::Explicit),
            None if Path::new(DEFAULT_CONFIG).is_file() => {
                (Path::new(".").join(DEFAULT_CONFIG), ConfigSource::Implicit)
            }
            None => return Ok(None),
        };
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let mut config =
            Self::parse(&text).map_err(|message| format!("{}: {message}", path.display()))?;
        config.source = source;
        config.path = path.display().to_string();
        config.check_trust()?;
        Ok(Some(config))
    }

    /// The fixtures a probe run may use. They run only against this config's own
    /// `[server]`, never against a target from the command line, and only when the
    /// config was named with `--config`. Commands that never probe ignore them.
    pub fn fixtures_for_probe(&self, has_cli_target: bool) -> Result<Vec<CallFixture>, String> {
        if self.fixtures.is_empty() {
            return Ok(Vec::new());
        }
        if has_cli_target {
            return Err(format!(
                "fixtures in {} only run against its [server]; remove the target or use --no-config",
                self.path
            ));
        }
        if self.source != ConfigSource::Explicit {
            return Err(format!(
                "[[probe.fixture]] in {} makes mcpgrader call tools on the server, which needs an explicit --config; pass --config mcpgrader.toml to allow it",
                self.path
            ));
        }
        Ok(self.fixtures.clone())
    }

    /// An implicit config may not read the environment or weaken a SEC rule.
    fn check_trust(&self) -> Result<(), String> {
        if self.source == ConfigSource::Explicit {
            return Ok(());
        }
        if let Some(server) = &self.server
            && server
                .headers
                .values()
                .chain(server.env.values())
                .any(|value| value.contains("${"))
        {
            return Err(format!(
                "`${{VAR}}` in {} needs an explicit --config (it would read your environment); pass --config mcpgrader.toml to allow it",
                self.path
            ));
        }
        let rank = |severity: Severity| match severity {
            Severity::Info => 0,
            Severity::Warn => 1,
            Severity::Error => 2,
        };
        for (id, &severity) in &self.severity {
            if id.starts_with("SEC")
                && default_severity(id).is_some_and(|default| rank(severity) < rank(default))
            {
                return Err(format!(
                    "{}: grading.severity lowers {id}, which needs an explicit --config (pass --config mcpgrader.toml to allow it)",
                    self.path
                ));
            }
        }
        Ok(())
    }

    /// Where the `--fail-under` threshold of the run came from, given the flag.
    pub fn usage(&self, flag: Option<Grade>) -> ConfigUse {
        ConfigUse {
            file: self.path.clone(),
            fail_under: flag.map(|grade| (grade, FailUnderSource::Cli)).or(self
                .fail_under
                .map(|grade| (grade, FailUnderSource::Config))),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let raw: RawConfig = parse_toml(text)?;
        if let Some(server) = &raw.server {
            server
                .validate()
                .map_err(|message| format!("[server] {message}"))?;
        }
        if let Some(tool) = raw
            .probe
            .fixture
            .iter()
            .enumerate()
            .find_map(|(index, fixture)| {
                raw.probe.fixture[..index]
                    .iter()
                    .any(|earlier| earlier.tool == fixture.tool)
                    .then(|| clean(&fixture.tool))
            })
        {
            return Err(format!("probe.fixture: two fixtures for tool `{tool}`"));
        }
        let fail_under = raw
            .grading
            .fail_under
            .map(|text| {
                Grade::from_str(&text).map_err(|message| format!("grading.fail_under: {message}"))
            })
            .transpose()?;
        if let Some(id) = raw.grading.disable.iter().find(|id| !is_known_rule(id)) {
            return Err(format!("grading.disable: unknown rule id `{id}`"));
        }
        if let Some(id) = raw.grading.severity.keys().find(|id| !is_known_rule(id)) {
            return Err(format!("grading.severity: unknown rule id `{id}`"));
        }
        if let Some(id) = duplicate_ignoring_case(raw.grading.severity.keys()) {
            return Err(format!(
                "grading.severity: `{id}` is set twice with different case"
            ));
        }
        if let Some(id) = duplicate_ignoring_case(raw.grading.disable.iter()) {
            return Err(format!(
                "grading.disable: `{id}` is listed twice with different case"
            ));
        }
        Ok(Self {
            source: ConfigSource::Explicit,
            path: String::new(),
            server: raw.server,
            fail_under,
            disable: raw
                .grading
                .disable
                .iter()
                .map(|id| id.to_ascii_uppercase())
                .collect(),
            severity: raw
                .grading
                .severity
                .into_iter()
                .map(|(id, severity)| (id.to_ascii_uppercase(), severity))
                .collect(),
            locked: raw.lock.locked,
            lockfile: raw.lock.lockfile,
            sarif_file: raw.output.sarif_file,
            fixtures: raw
                .probe
                .fixture
                .into_iter()
                .map(Self::fixture)
                .collect::<Result<_, _>>()?,
        })
    }

    fn fixture(raw: RawFixture) -> Result<CallFixture, String> {
        if raw.tool.is_empty() {
            return Err("probe.fixture: `tool` must not be empty".into());
        }
        let calls = raw.calls.unwrap_or(DEFAULT_FIXTURE_CALLS);
        if !(1..=MAX_FIXTURE_CALLS).contains(&calls) {
            return Err(format!(
                "probe.fixture `{}`: `calls` must be 1 to {MAX_FIXTURE_CALLS}",
                clean(&raw.tool)
            ));
        }
        let args = match serde_json::to_value(raw.args) {
            Ok(serde_json::Value::Object(args)) => args,
            _ => {
                return Err(format!(
                    "probe.fixture `{}`: `args` cannot be converted to JSON",
                    clean(&raw.tool)
                ));
            }
        };
        Ok(CallFixture {
            tool: raw.tool,
            args,
            calls,
        })
    }

    /// Fill in what the command line left unset. A flag always wins; `disable` is
    /// the union; the config's lockfile only counts when the run is locked.
    pub fn apply(&self, output: &mut OutputArgs, locked: &mut LockedArgs) {
        let mut disable = self.disable.clone();
        disable.append(&mut output.disable);
        output.disable = disable;
        output.fail_under = output.fail_under.or(self.fail_under);
        if output.sarif_file.is_none() {
            output.sarif_file.clone_from(&self.sarif_file);
        }
        locked.locked = if locked.no_locked {
            false
        } else {
            locked.locked || self.locked
        };
        if locked.locked && locked.lockfile.is_none() {
            locked.lockfile.clone_from(&self.lockfile);
        }
    }
}

/// Config environment variables followed by the `--env` ones; a flag replaces the config's value for the same key.
pub fn merge_env(
    config: Vec<(String, String)>,
    flags: Vec<(String, String)>,
) -> Vec<(String, String)> {
    let mut merged: Vec<_> = config
        .into_iter()
        .filter(|(key, _)| flags.iter().all(|(flag, _)| flag != key))
        .collect();
    merged.extend(flags);
    merged
}

/// Config header lines followed by the `--header` ones; a flag replaces the config's header of the same name.
pub fn merge_headers(config: Vec<String>, flags: Vec<String>) -> Vec<String> {
    let name_of = |line: &str| {
        line.split(':')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
    };
    let mut merged: Vec<_> = config
        .into_iter()
        .filter(|line| flags.iter().all(|flag| name_of(flag) != name_of(line)))
        .collect();
    merged.extend(flags);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fixtures_with_defaults_and_converts_args_to_json() {
        let config = Config::parse(
            "[[probe.fixture]]\ntool = \"search\"\nargs = { query = \"bug\", limit = 5, nested = { a = [1, 2] } }\n\n[[probe.fixture]]\ntool = \"ping\"\ncalls = 50\n",
        )
        .unwrap();
        assert_eq!(config.fixtures.len(), 2);
        let search = &config.fixtures[0];
        assert_eq!(search.calls, 20);
        assert_eq!(
            serde_json::Value::Object(search.args.clone()),
            serde_json::json!({ "query": "bug", "limit": 5, "nested": { "a": [1, 2] } })
        );
        assert_eq!(config.fixtures[1].calls, 50);
        assert!(config.fixtures[1].args.is_empty());
    }

    #[test]
    fn rejects_bad_fixtures_without_echoing_arguments() {
        for text in [
            "[[probe.fixture]]\ntool = \"\"\n",
            "[[probe.fixture]]\ntool = \"a\"\ncalls = 0\n",
            "[[probe.fixture]]\ntool = \"a\"\ncalls = 51\n",
            "[[probe.fixture]]\ntool = \"a\"\n[[probe.fixture]]\ntool = \"a\"\n",
            "[[probe.fixture]]\ntool = \"a\"\nargs = \"SECRET\"\n",
            "[[probe.fixture]]\ntool = \"a\"\nargs = { x = 1 }\nextra = 1\n",
        ] {
            let error = Config::parse(text).unwrap_err();
            assert!(!error.contains("SECRET"), "{error}");
        }
    }

    #[test]
    fn fixtures_run_only_from_an_explicit_config_without_a_cli_target() {
        let mut config = Config::parse("[[probe.fixture]]\ntool = \"a\"\n").unwrap();
        config.path = "mcpgrader.toml".into();
        assert_eq!(config.fixtures_for_probe(false).unwrap().len(), 1);
        let error = config.fixtures_for_probe(true).unwrap_err();
        assert_eq!(
            error,
            "fixtures in mcpgrader.toml only run against its [server]; remove the target or use --no-config"
        );
        config.source = ConfigSource::Implicit;
        assert!(config.check_trust().is_ok());
        let error = config.fixtures_for_probe(false).unwrap_err();
        assert!(error.contains("--config"), "{error}");
    }

    const FULL: &str = r#"
[server]
command = ["node", "build/index.js"]
env = { API_BASE = "http://localhost:9999" }
timeout = 60

[grading]
fail_under = "b"
disable = ["qual011"]
severity = { PERF004 = "info", sec001 = "warn" }

[lock]
locked = true
lockfile = "my.lock"

[output]
sarif_file = "mcpgrader.toml"
"#;

    #[test]
    fn parses_every_section() {
        let config = Config::parse(FULL).unwrap();
        let server = config.server.unwrap();
        assert_eq!(server.command.unwrap(), ["node", "build/index.js"]);
        assert_eq!(server.timeout, Some(60));
        assert_eq!(server.env["API_BASE"], "http://localhost:9999");
        assert_eq!(config.fail_under, Some(Grade::B));
        assert_eq!(config.disable, ["QUAL011"]);
        assert_eq!(config.severity["PERF004"], Severity::Info);
        assert_eq!(config.severity["SEC001"], Severity::Warn);
        assert!(config.locked);
        assert_eq!(config.lockfile, Some(PathBuf::from("my.lock")));
        assert_eq!(config.sarif_file.as_deref(), Some("mcpgrader.toml"));
    }

    #[test]
    fn an_empty_file_is_a_valid_config() {
        let config = Config::parse("").unwrap();
        assert!(config.server.is_none() && config.disable.is_empty() && !config.locked);
    }

    #[test]
    fn unknown_keys_name_their_path() {
        let error = Config::parse("[grading]\nfail_unnder = \"B\"\n").unwrap_err();
        assert!(
            error.contains("grading") && error.contains("fail_unnder"),
            "{error}"
        );
        let error = Config::parse("[nope]\nx = 1\n").unwrap_err();
        assert!(error.contains("nope"), "{error}");
        let error = Config::parse("[server]\ncommand = [\"a\"]\nextra = 1\n").unwrap_err();
        assert!(error.contains("extra"), "{error}");
    }

    #[test]
    fn bad_values_are_rejected() {
        for text in [
            "[grading]\nfail_under = \"E\"\n",
            "[grading]\nseverity = { PERF004 = \"loud\" }\n",
            "[grading]\nseverity = { NOPE001 = \"info\" }\n",
            "[grading]\ndisable = [\"NOPE001\"]\n",
            "[server]\ncommand = [\"a\"]\nurl = \"https://h/mcp\"\n",
            "[server]\nenv = { A = \"b\" }\n",
            "[server]\nurl = \"ftp://h\"\n",
            "[server]\nurl = \"https://u:pw@h/mcp\"\n",
            "[server]\ncommand = [\"a\"]\nheaders = { A = \"b\" }\n",
            "[server]\ncommand = [\"a\"]\ntimeout = 0\n",
        ] {
            assert!(Config::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn user_agent_is_for_url_servers_and_must_be_one_clean_line() {
        let ok =
            Config::parse("[server]\nurl = \"https://h/mcp\"\nuser_agent = \"me/1\"\n").unwrap();
        assert_eq!(ok.server.unwrap().user_agent.as_deref(), Some("me/1"));
        assert!(Config::parse("[server]\ncommand = [\"a\"]\nuser_agent = \"me\"\n").is_err());
        assert!(Config::parse("[server]\nurl = \"https://h/mcp\"\nuser_agent = \"\"\n").is_err());
        assert!(
            Config::parse("[server]\nurl = \"https://h/mcp\"\nuser_agent = \"a\\nb\"\n").is_err()
        );
    }

    #[test]
    fn errors_do_not_echo_header_values() {
        let error = Config::parse("[server]\nurl = \"https://h/mcp\"\nheaders = { A = 12345 }\n")
            .unwrap_err();
        assert!(!error.contains("12345"), "{error}");
        let error =
            Config::parse("[server]\nurl = \"https://h/mcp\"\nheaders = \"Bearer sekrit\"\n")
                .unwrap_err();
        assert!(!error.contains("sekrit"), "{error}");
        let error = Config::parse("[server]\nurl = \"https://u:sekrit@h/mcp\"\n").unwrap_err();
        assert!(!error.contains("sekrit"), "{error}");
    }

    fn args() -> (OutputArgs, LockedArgs) {
        let output = OutputArgs {
            format: crate::Format::Terminal,
            out: None,
            sarif_file: None,
            report: Vec::new(),
            card: crate::card::CardFlags::default(),
            disable: Vec::new(),
            fail_under: None,
        };
        let locked = LockedArgs {
            locked: false,
            no_locked: false,
            lockfile: None,
        };
        (output, locked)
    }

    #[test]
    fn flags_override_the_config_and_lists_are_merged() {
        let config = Config::parse(FULL).unwrap();
        let (mut output, mut locked) = args();
        output.disable = vec!["SEC009".into()];
        output.fail_under = Some(Grade::D);
        output.sarif_file = Some("x.md".into());
        locked.lockfile = Some(PathBuf::from("flag.lock"));
        config.apply(&mut output, &mut locked);
        assert_eq!(output.disable, ["QUAL011", "SEC009"]);
        assert_eq!(output.fail_under, Some(Grade::D));
        assert_eq!(output.sarif_file.as_deref(), Some("x.md"));
        assert!(locked.locked);
        assert_eq!(locked.lockfile, Some(PathBuf::from("flag.lock")));

        let (mut output, mut locked) = args();
        config.apply(&mut output, &mut locked);
        assert_eq!(output.fail_under, Some(Grade::B));
        assert_eq!(output.sarif_file.as_deref(), Some("mcpgrader.toml"));
        assert_eq!(locked.lockfile, Some(PathBuf::from("my.lock")));
    }

    #[test]
    fn a_config_lockfile_is_ignored_when_not_locked() {
        let config = Config::parse("[lock]\nlockfile = \"x.lock\"\n").unwrap();
        let (mut output, mut locked) = args();
        config.apply(&mut output, &mut locked);
        assert!(!locked.locked && locked.lockfile.is_none());
    }

    #[test]
    fn env_and_headers_merge_by_key() {
        let env = merge_env(
            vec![("A".into(), "1".into()), ("B".into(), "2".into())],
            vec![("A".into(), "9".into())],
        );
        assert_eq!(env, [("B".into(), "2".into()), ("A".into(), "9".into())]);
        let headers = merge_headers(
            vec!["Authorization: a".into(), "X-One: 1".into()],
            vec!["authorization: b".into()],
        );
        assert_eq!(headers, ["X-One: 1", "authorization: b"]);
    }
}
