# Security policy

## Supported versions

Only the latest release receives security fixes. While mcpgrader is in pre-release (`0.x`), that means the newest version on the [Releases](https://github.com/mcpgrader/mcpgrader/releases) page.

## Reporting a vulnerability

Report privately with GitHub private vulnerability reporting: open the repository's **Security** tab and choose **Report a vulnerability**. Please do not open a public issue or pull request for a vulnerability.

Include the mcpgrader version (`mcpgrader --version`), how you installed it, the command you ran, and steps or a small server that reproduces the problem. Remove real tokens and header values from anything you attach.

## Scope

mcpgrader grades MCP servers by starting or connecting to them. Some behaviour that looks risky is by design.

**By design, not a vulnerability:**

- mcpgrader starts the server command you give it, and `scan --grade` starts the servers configured in your own client files. Running that command is the purpose of the tool. Only grade commands you trust to run.
- A malicious server can send misleading text. mcpgrader reports suspicious patterns as findings. A heuristic that misses something, or flags something harmless, is a false positive or false negative: use the "False positive" issue form for that.

**In scope:**

- A leak of a secret. `--header` values, config header values, `env` values and URL query strings are treated as secrets and must never appear in reports, snapshots, error messages, debug logs or the output of `scan` and `batch`.
- Terminal escape or control-character injection from server text. Every server string that reaches the terminal goes through the sanitizer, and report formats (markdown, SARIF, JUnit, the leaderboard site) escape server text.
- Calling a tool when the user did not configure it. mcpgrader never sends `tools/call` except for fixtures listed in a config file passed with `--config`, and only under the gates described in [AGENTS.md](AGENTS.md).
- Any network traffic during checks. Checks are offline. Only the probe talks to the server you named.
- A pull request or an untrusted `./mcpgrader.toml` that can weaken the checks, read environment variables, or run tool calls through the GitHub Action or the implicit config path.
- Script injection through the GitHub Action inputs.

**Out of scope:** vulnerabilities in the MCP servers you grade, and in third-party dependencies with no effect on mcpgrader (report those upstream).

## What to expect

Maintainers review reports as they come in and reply in the private advisory. A confirmed issue is fixed in a new release, and the reporter is credited in the advisory if they want that. There is no fixed response time.
