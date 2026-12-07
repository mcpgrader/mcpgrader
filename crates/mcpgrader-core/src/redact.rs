use url::Url;

/// The URL as it may appear in reports, snapshots, logs and error messages.
///
/// Keeps scheme, host, port and path. A query string, which may carry a token,
/// becomes `?<redacted>`, and the fragment is dropped. Userinfo is dropped too.
pub fn redact_url(url: &Url) -> String {
    let mut out = format!("{}://", url.scheme());
    if let Some(host) = url.host_str() {
        out.push_str(host);
    }
    if let Some(port) = url.port() {
        out.push(':');
        out.push_str(&port.to_string());
    }
    out.push_str(url.path());
    if url.query().is_some() {
        out.push_str("?<redacted>");
    }
    out
}

const REDACTED: &str = "<redacted>";

/// Whole words that mark a flag or variable name as holding a secret.
const SECRET_WORDS: [&str; 9] = [
    "token",
    "key",
    "secret",
    "password",
    "passwd",
    "pwd",
    "auth",
    "bearer",
    "credential",
];

/// Compound names that are one word, so splitting on `-`, `_` and `.` misses them.
const SECRET_COMPOUNDS: [&str; 3] = ["apikey", "accesskey", "privatekey"];

const URL_SCHEMES: [&str; 12] = [
    "http",
    "https",
    "ws",
    "wss",
    "postgres",
    "postgresql",
    "mysql",
    "mongodb",
    "mongodb+srv",
    "redis",
    "rediss",
    "amqp",
];

const TOKEN_PREFIXES: [&str; 15] = [
    "sk-",
    "sk_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "github_pat_",
    "xoxa-",
    "xoxb-",
    "xoxp-",
    "AKIA",
    "eyJ",
    "glpat-",
    "pk_",
    "rk_",
];

fn secret_name(name: &str) -> bool {
    let name = name.trim_start_matches('-').to_ascii_lowercase();
    name.split(['-', '_', '.'])
        .any(|word| SECRET_WORDS.contains(&word) || SECRET_COMPOUNDS.contains(&word))
}

/// `NAME=VALUE` with an optional `-` or `--` before the name: the name and the value.
fn split_assignment(arg: &str) -> Option<(&str, &str)> {
    let (name, value) = arg.split_once('=')?;
    let bare = name
        .strip_prefix("--")
        .or_else(|| name.strip_prefix('-'))
        .unwrap_or(name);
    let valid = !bare.is_empty()
        && bare
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
    valid.then_some((name, value))
}

/// A URL, or anything else with `://`, without userinfo and query.
fn redact_urlish(arg: &str) -> Option<String> {
    if let Ok(url) = Url::parse(arg)
        && URL_SCHEMES.contains(&url.scheme())
    {
        return Some(redact_url(&url));
    }
    let at = arg.find("://")? + 3;
    let (head, rest) = arg.split_at(at);
    let rest = match rest.find(['/', '@']) {
        Some(i) if rest.as_bytes()[i] == b'@' => &rest[i + 1..],
        _ => rest,
    };
    let rest = rest.split('?').next().unwrap_or_default();
    Some(format!("{head}{rest}"))
}

fn token_like(arg: &str) -> bool {
    arg.len() >= 20
        && !arg.contains('/')
        && !arg.contains(char::is_whitespace)
        && TOKEN_PREFIXES.iter().any(|prefix| arg.starts_with(prefix))
}

/// A URL or token-shaped value, redacted; `None` when it is neither.
fn redact_value(value: &str) -> Option<String> {
    if let Some(url) = redact_urlish(value) {
        return Some(url);
    }
    token_like(value).then(|| REDACTED.to_string())
}

/// A command line as it may appear in reports, snapshots, listings and logs.
///
/// Redacts, in order, per argument: the value after a flag named like a secret
/// (`--api-key VALUE`), the value of `NAME=VALUE` when the name looks secret, URLs
/// (userinfo and query dropped), and values that start with a well-known token
/// prefix. Names are split on `-`, `_` and `.`, so `--keyboard-layout` is kept.
pub fn redact_args(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    for (i, arg) in args.iter().enumerate() {
        let after_secret_flag = i > 0 && {
            let prev = &args[i - 1];
            prev.starts_with('-') && !prev.contains('=') && secret_name(prev)
        };
        if after_secret_flag {
            out.push(REDACTED.to_string());
        } else if let Some((name, value)) = split_assignment(arg) {
            if secret_name(name) {
                out.push(format!("{name}={REDACTED}"));
            } else {
                match redact_value(value) {
                    Some(value) => out.push(format!("{name}={value}")),
                    None => out.push(arg.clone()),
                }
            }
        } else {
            out.push(redact_value(arg).unwrap_or_else(|| arg.clone()));
        }
    }
    out
}

/// Best-effort redaction of one line of free text, such as a child's stderr.
///
/// Redacts the value of `KEY=value` and `KEY: value` when the key looks secret
/// (same word rule as [`redact_args`]), the word after `Bearer`, and the
/// `user:pass` of `scheme://user:pass@host`. A heuristic: it cannot find every secret.
pub fn redact_text(line: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut redact_next = false;
    for word in line.split_whitespace() {
        if redact_next {
            redact_next = false;
            out.push(REDACTED.to_string());
            continue;
        }
        let word = redact_userinfo(word);
        if word.eq_ignore_ascii_case("bearer") {
            redact_next = true;
            out.push(word);
        } else if let Some((name, _)) = split_assignment(&word)
            && secret_name(name)
        {
            out.push(format!("{name}={REDACTED}"));
        } else if let Some(name) = word.strip_suffix(':')
            && split_assignment(&format!("{name}=")).is_some()
            && secret_name(name)
        {
            redact_next = true;
            out.push(word);
        } else if let Some((name, value)) = word.split_once(':')
            && !value.is_empty()
            && !value.starts_with("//")
            && split_assignment(&format!("{name}=")).is_some()
            && secret_name(name)
        {
            out.push(format!("{name}:{REDACTED}"));
        } else {
            out.push(word);
        }
    }
    out.join(" ")
}

/// `scheme://user:pass@host` becomes `scheme://<redacted>@host`.
fn redact_userinfo(word: &str) -> String {
    let Some(at) = word.find("://").map(|i| i + 3) else {
        return word.to_string();
    };
    let (head, rest) = word.split_at(at);
    let authority_end = rest.find('/').unwrap_or(rest.len());
    match rest[..authority_end].rfind('@') {
        Some(i) => format!("{head}{REDACTED}{}", &rest[i..]),
        None => word.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redact(raw: &str) -> String {
        redact_url(&Url::parse(raw).unwrap())
    }

    #[test]
    fn keeps_scheme_host_port_and_path() {
        assert_eq!(redact("https://h.test:8443/a/b"), "https://h.test:8443/a/b");
        assert_eq!(redact("http://127.0.0.1:3000"), "http://127.0.0.1:3000/");
    }

    #[test]
    fn redacts_query_and_drops_fragment_and_userinfo() {
        assert_eq!(
            redact("https://u:pw@h.test/p?token=SECRET#frag"),
            "https://h.test/p?<redacted>"
        );
        assert_eq!(redact("https://h.test/p#frag"), "https://h.test/p");
    }

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn redacts_the_value_after_a_secret_flag() {
        assert_eq!(
            redact_args(&args(&["srv", "--api-key", "abc", "--port", "1"])),
            args(&["srv", "--api-key", "<redacted>", "--port", "1"])
        );
        assert_eq!(
            redact_args(&args(&["-p", "x", "--client_secret", "y", "--apikey", "z"])),
            args(&[
                "-p",
                "x",
                "--client_secret",
                "<redacted>",
                "--apikey",
                "<redacted>"
            ])
        );
    }

    #[test]
    fn redacts_the_value_of_a_secret_assignment() {
        assert_eq!(
            redact_args(&args(&["--token=abc", "DB_PASSWORD=p=q", "auth.key=k"])),
            args(&[
                "--token=<redacted>",
                "DB_PASSWORD=<redacted>",
                "auth.key=<redacted>"
            ])
        );
    }

    #[test]
    fn redacts_urls() {
        assert_eq!(
            redact_args(&args(&[
                "https://u:pw@h.test/mcp?key=S",
                "postgres://u:pw@db:5432/x",
                "--url=https://h.test/a?t=S",
            ])),
            args(&[
                "https://h.test/mcp?<redacted>",
                "postgres://db:5432/x?<redacted>"
                    .replace("?<redacted>", "")
                    .as_str(),
                "--url=https://h.test/a?<redacted>",
            ])
        );
    }

    #[test]
    fn redacts_urls_that_do_not_parse() {
        assert_eq!(
            redact_args(&args(&["redis://u:p@[bad/x?a=b"])),
            args(&["redis://[bad/x"])
        );
    }

    #[test]
    fn redacts_known_token_prefixes() {
        assert_eq!(
            redact_args(&args(&["ghp_abcdefghijklmnopqrstuvwxyz", "sk-short"])),
            args(&["<redacted>", "sk-short"])
        );
    }

    #[test]
    fn leaves_ordinary_arguments_alone() {
        let plain = args(&[
            "npx",
            "-y",
            "@scope/pkg@1.2.3",
            "/path/to/file",
            "--port",
            "8080",
            "--keyboard-layout",
            "us",
            "--monkey=banana",
        ]);
        assert_eq!(redact_args(&plain), plain);
    }

    #[test]
    fn redact_text_hides_assignments_bearer_and_userinfo() {
        assert_eq!(
            redact_text(
                "API_KEY=abc123 PORT=80 token: xyz password:hunter2 Authorization: Bearer q1w2"
            ),
            "API_KEY=<redacted> PORT=80 token: <redacted> password:<redacted> Authorization: Bearer <redacted>"
        );
        assert_eq!(
            redact_text("connect postgres://bob:pw@db.test:5432/x failed"),
            "connect postgres://<redacted>@db.test:5432/x failed"
        );
        assert_eq!(
            redact_text("listening on http://h.test:80/a"),
            "listening on http://h.test:80/a"
        );
        assert_eq!(redact_text("keyboard-layout=us"), "keyboard-layout=us");
    }
}
