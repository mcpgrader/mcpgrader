# CLI grading (experimental)

`mcpgrader cli` grades a command-line tool A to F for use by people and coding agents. It reads how the tool behaves when asked for help, a version and an option it does not know, and how big and tidy its help text is. It never runs a real subcommand.

This is **experimental**. The rules, weights, grades and the JSON layout may change between releases. The rubric is called `cli-v2` and is printed in every report.

```bash
mcpgrader cli -- gh
mcpgrader cli -- cargo
mcpgrader cli --format markdown -- git
mcpgrader cli --fail-under B -- rg
mcpgrader cli -- python3 -m pip     # the arguments after the command are a fixed prefix
```

Everything after `--` is the command. `mcpgrader cli -- python3 -m pip` grades `python3 -m pip`: the probe appends its own arguments after `pip`.

The help forms are the probe's job, so a command that ends with `--help`, `-h` or `help` is graded without it: `mcpgrader cli -- gh pr --help` grades `gh pr`, never runs `gh pr --help --help` or `gh pr --help -h`, and reports the probe note "the command ended with `--help`, a help form the probe adds itself, so it was graded as `gh pr`". Every run below (help, version, the unknown flag, no arguments and the subcommands) uses that shorter command, and so does `mcpgrader cli snapshot`, whose snapshot records it. A help form earlier in the command stays part of the prefix.

## What is run

Only these invocations, each with the arguments shown after the command you gave:

| Step | Invocation | Used for |
|---|---|---|
| Warm-up | `--help` once, only when the command runs through a package manager (`npx`, `uvx`, `bunx`, `pipx run`, `pnpm dlx`, `yarn dlx`). It may take up to 60 s, inside the overall limit, and is not graded or timed | lets the package manager download the tool first (see below) |
| Root help | `--help`, then `-h`, then `help` (as an argument), stopping at the first that exits 0 with output. Run once more to time it | CLI001, CLI002, CLI301, CLI303 and the help parser |
| Version | `--version`, then `-V` and `version` only when the root help mentions them | CLI003 (see below) |
| Unknown flag | `--mcpgrader-probe-unknown-flag` | CLI004, CLI005, CLI009 |
| No arguments | nothing, only when the root help lists subcommands | the hang check (CLI007) |
| Subcommand help | `<parent> help <name>` when the parent lists a `help` command, else `<parent> <name> --help`. When the `help` route fails, `<parent> <name> --help` is tried once | per command checks |

A package manager such as `npx` downloads and installs the tool on its first run, which can take longer than the 5 s run limit. Without a warm-up, the first `--help` would time out and cap the grade at F for a tool that answers in a fraction of a second. So for those commands the probe runs `--help` once before anything is graded, and the report adds the probe note "`npx -y tool` runs through a package manager that may download the tool first, so `--help` was run once before grading to fill its cache. That run is not graded or timed". Other commands are not warmed up.

A version form counts when it exits 0 and prints a version on stdout, in any scheme: semver (`1.2.3`), calver (`2024.12`), a build number (`build 4521`), a date (`20241215`) or a commit hash (`a1b2c3d`). The test is that the first non-empty line is at most 200 characters and holds a digit. Output that looks like help does not count: a line that starts with `usage`, or more than 20 non-empty lines. A tool that ignores `--version` and prints its help with exit 0 still gets CLI003.

A command graded through prefix arguments (`mcpgrader cli -- gh pr`, `python3 -m pip`) is still asked `--version` with the prefix, but CLI003 only applies when the prefix's own help offers a version form: a `--version` or `-V` flag, or a `version` command. `gh pr --version` is not expected to work, so CLI003 does not fire and the report adds the probe note "Version not checked: `gh pr` is graded through a prefix whose help does not offer a version flag". `python3 -m pip` is checked, because pip's help lists `-V, --version`. The root program is never asked for its version, because the prefix is fixed. With no prefix nothing changes.

Subcommands are crawled breadth first from the commands the help parser finds. Names must match `^[A-Za-z0-9][A-Za-z0-9_.:-]{0,63}$`, and `help`, `completion`, `completions` and `__complete` are never probed. A help text that was not parsed with confidence is not crawled, so made-up subcommands are never run.

A command whose name contains one of these words (a whole word, split on `-`, `_`, `.` and `:`) is **risky**: `delete`, `remove`, `rm`, `destroy`, `drop`, `purge`, `reset`, `prune`, `kill`, `uninstall`, `install`, `upgrade`, `update`, `login`, `logout`, `auth`, `init`, `apply`, `deploy`, `publish`, `push`, `send`, `exec`, `run`, `start`, `stop`, `restart`. A risky command is only ever read through `<parent> help <name>`. If the parent has no `help` command, the command is recorded as discovered but skipped, and is never run. The JSON report lists it in `skipped` with its `path` and `reason`, adds a probe note naming it (`Skipped 1 listed command (run): ...`), and the Markdown, terminal and interactive reports show it with its reason. The live probe records the same note in the snapshot's `notes`, and a regraded report adds it only when the snapshot lacks it, so it shows once.

Limits: `--max-depth` (default 2, the root is 0), `--max-commands` (default 50, the root included), `--invocation-timeout` (default 5 seconds per run) and `--timeout` (default 120 seconds for the whole probe, after which the remaining commands are skipped). When a limit cuts the crawl short, the report says so and `truncated` is true. A run that the overall `--timeout` stopped, or that it left under 100 ms to start, is marked `cutByBudget` in the snapshot and every rule and cap ignores it, so the tool is not blamed for the probe's own budget. After a run ends, the process group is killed and the output is collected for at most one more second, so a descendant that left the group cannot stall the probe.

## The sandbox, and what it does not protect against

Every run has:

- stdin closed and no terminal;
- stdout and stderr read on their own threads, each capped at 256 KiB;
- a cleared environment with only `PATH` (and on Windows `SystemRoot`, `PATHEXT`, `windir`, `COMSPEC`), `LANG` and `LC_ALL` from your environment, then `NO_COLOR=1`, `TERM=dumb`, `PAGER=cat`, `MANPAGER=cat`, `GIT_PAGER=cat`, `BROWSER=true` (unix), `DO_NOT_TRACK=1`, `NO_UPDATE_NOTIFIER=1`, `HOMEBREW_NO_AUTO_UPDATE=1` and `COLUMNS=100`, then your `--env KEY=VALUE` values;
- `HOME`, `USERPROFILE`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME` and `TMPDIR` pointing into one fresh temporary directory, and an empty directory inside it as the working directory. The directory is removed when the probe ends;
- its own process group on unix, killed as a whole when the run ends, times out or mcpgrader is interrupted.

Toolchain managers install shims that look for their toolchains in your home directory, so the probe passes on `RUSTUP_HOME`, `CARGO_HOME`, `RUSTUP_TOOLCHAIN`, `PYENV_ROOT`, `ASDF_DATA_DIR`, `MISE_DATA_DIR`, `NVM_DIR` and `VOLTA_HOME` when they are set, and sets `RUSTUP_HOME` and `CARGO_HOME` to `~/.rustup` and `~/.cargo` when those exist and the variables are not set. That is what lets `mcpgrader cli -- cargo` reach cargo through the rustup proxy. Anything else a tool needs to start has to be passed on purpose with `--env KEY=VALUE`.

**`--keep-home`** (or `MCPGRADER_KEEP_HOME` set to anything but empty, `0`, `false`, `no` or `off`) is for a tool that needs its own config, plugins or login, such as a plugin installed under your home directory that a throwaway HOME hides. `HOME` (and `USERPROFILE` on Windows) then take your real value, and `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_HOME` and `XDG_STATE_HOME` take yours when set and stay unset when not, so the tool falls back to `$HOME/.config` and the like. `TMPDIR` and the working directory stay throwaway, and the environment is still scrubbed. `--env` values still win. The tool can read and change your home directory, so the grade is not isolated: the snapshot records `keepHome`, a probe note says so, and the terminal report's sandbox line reads "your real HOME (--keep-home)". Do not use it on a tool you do not trust.

When no root help form works with a throwaway HOME (and `--keep-home` is off), a probe note quotes what the tool printed, if anything, and suggests `--keep-home`. It is only a note: it changes no score, finding or cap.

**This is not a sandbox.** The probe only protects you as far as the tool honours the parser-level invocations. A tool that ignores `--help` and does something else, or that treats an unknown flag as a command, will do it, with your user's permissions and network access. The scrubbed environment and the throwaway HOME only keep your credentials and config out of its reach. Grade tools you do not trust inside a container without a network, for example `docker run --rm --network none -v "$PWD":/work image mcpgrader cli -- tool`.

## How help is parsed

The parser reads stdout, or stderr when stdout is empty, after removing ANSI escapes and backspace overstrikes. It recognises the layout most frameworks share:

- a usage line (`Usage: ...`, `usage: ...`, or a `USAGE` or `Usage:` header and the line under it);
- section headers at column 0 that end with `:` or are upper case, and git style titles above indented entries. Headers containing "command" start a command list, "option" or "flag" an option list, and "argument" an argument list. Under other headers, a bare lowercase word followed by a description counts as a command and a line starting with `-` as an option;
- entries `term  description` (two spaces or more between them), a term followed by a more indented description line, and continuation lines. A first word ending in `:` is also a term (`field-create: Create a field`);
- argparse `{a,b,c}` subcommand groups, oclif topics such as `apps:create` (kept as written), and rich/typer boxes.

It also guesses the framework for the report (cobra, clap, click, argparse, commander, oclif, yargs).

Confidence is **high** when a usage line and at least one command, option or argument section were found, otherwise **low**. A low-confidence parse never costs points: list-based findings (CLI101, CLI102, CLI103) for that command become `info`, CLI105 notes it, and its subcommands are not crawled. The parser never fails on odd input: it returns what it found.

## Rules

The rules are in [Checks](checks.md#cli-rules-experimental). Conventions rules (CLI001 to CLI009) read what the tool did, quality rules (CLI101 to CLI105) read the parsed help, security rules (CLI201 to CLI203) read the help text, performance rules (CLI301 to CLI303) read its size and speed, and agent rules (CLI401 to CLI403) are hints that never cost points. CLI401 looks for JSON output anywhere in the probed help text: a `--json` flag, or `--format`, `--output`, `-o`, `--out-format` or `--output-format` followed by `json` or a list of values that includes it (`--format text|json`, `--format=json`, `--format <text|json>`, `[--format text|json]`, `--format {text,json}`, `[possible values: text, json]`), including in usage lines.

Notes:

- A CLI201 error caps the grade at D, not F: help text of a security tool can legitimately mention things like `<important>` or "exfiltrate".
- CLI201 uses the SEC001 patterns for instructions aimed at a model, but not the patterns about secret files such as `~/.ssh` or `.env`, because help text legitimately documents config files.
- CLI203 ignores ANSI colour sequences (`ESC [ ... m`) and the backspace overstrikes man pages use for bold, which are common in the help of tools that open a manual. CLI006 reports the colour.
- CLI104 looks for the word "usage" or "synopsis" in the help text, whatever the parse confidence.
- Only `--disable` is supported. Severity overrides and `fail_under` from `mcpgrader.toml` are not read by `cli`.

## Scoring (`cli-v2`)

| Part | Weight | How it is scored |
|---|---|---|
| Conventions | 35% | 100 minus 20 per error and 6 per warn. At most 3 findings per rule count |
| Quality | 30% | For each of CLI101 (W 25), CLI102 (15), CLI103 (20) and CLI104 (12): `1.45 x W x sqrt(share of probed commands affected)`. Quality is 100 minus the sum, not below 0. CLI105 and the agent rules cost nothing |
| Security | 15% | 100 minus 40 per error |
| Performance | 20% | Root help tokens (o200k) up to 1,500: 100; up to 3,000: 94; up to 5,000: 86; up to 10,000: 72; more: 52. Minus 8 when the mean help tokens per probed command is over 1,500. Minus 10 for a CLI303 warn, 25 for an error |

The overall score is `0.35 Conventions + 0.30 Quality + 0.20 Performance + 0.15 Security`, rounded, and maps to a letter like the MCP grade: A from 90, B from 80, C from 70, D from 60, otherwise F. `scoreExact` is the score before rounding, to 4 decimals.

Caps: one error caps the grade at B, two or more at C, a CLI201, CLI202 or CLI203 error at D, CLI001 at F, and a root help that timed out at F. If the grade would be F only because of heuristic findings (and none of CLI001, a root help timeout, CLI202 or CLI203 forces it), it is floored at D. A tool that starts but has no working help is graded F, not treated as a failed probe.

Below A, the report gives up to three reasons, biggest first, with rule ids, the commands involved and the points lost.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | OK |
| 1 | Grade below `--fail-under` |
| 2 | The command could not be started at all (not found, not executable), or the temporary directory for the probe could not be created |
| 3 | Usage error (no command, an unknown rule id for `--disable`, `--format junit`, or a snapshot that is refused, see [Snapshots](#snapshots-and-offline-regrade)) |
| 4 | Internal error |
| 130 | Interrupted |

## Output

`--format terminal|json|markdown|sarif`, `--out`, `--report FORMAT=PATH` and `--sarif-file` behave as for the other commands. There is no junit format.

The JSON report (`schemaVersion` `1`, `kind` `cli`, `experimental` true) has these fields:

- `version`, `rubric`, `target.command` (secret-looking arguments redacted) and `cli.name`, `cli.version` (the first line the version form printed);
- `grade`, `score`, `scoreExact`, `caps`, `whyNotA`;
- `scores`: `conventions`, `quality`, `security`, `performance`;
- `metrics`: `rootHelpTokens` and `helpTreeTokens` (each with `o200k_base`, `cl100k_base`, `claude_est`), `rootHelpMs`, `commandsProbed`, `commandsDiscovered`, `commandsSkipped`, `truncated`;
- `findings`: rule id, severity, category (`spec` is Conventions), the command in `tool`, message, `fix`, `specUrl` and the quality `deduction`;
- `commands`: for each probed command `path`, `description`, `tokens`, `framework`, `confidence` and `quality`;
- `skipped`: for each command that was listed but not run, `path` and `reason`;
- `probeErrors` and `probeNotes`;
- `source` (`snapshot`), `snapshotVersion` (the layout version of the file, `1`) and `snapshotMcpgraderVersion` (the mcpgrader version that wrote it), only when the report was regraded from a snapshot.

All text that came from the tool is cleaned before it is written.

`--card <path.png>` (with `--card-theme dark|light`) also writes a shareable 1200x630 report card with an "experimental" tag. It shows the name, version, grade, score, category bars, finding counts and root help tokens, and never the command line, a path or any help text. See [Report cards](report-cards.md).

## Snapshots and offline regrade

`mcpgrader cli snapshot [--out FILE] [--max-depth N] [--max-commands N] [--invocation-timeout SECS] [--timeout SECS] [--env KEY=VALUE] [--keep-home] -- <command> [args...]` probes exactly like `mcpgrader cli` and writes the raw snapshot as JSON, without grading it. Without `--out` it goes to stdout. `mcpgrader cli --snapshot-out FILE -- <command>` grades and saves the snapshot in one run. Exit codes are those of `cli`: 2 when the command cannot be started, 3 for usage errors.

`mcpgrader check --snapshot FILE` reads a snapshot with `"kind": "cli"` and grades it again with this binary's CLI rules, giving the report a live `mcpgrader cli` gives, in every format (terminal, the interactive view, json, markdown, sarif) with `--out`, `--report`, `--disable` and `--fail-under`. The JSON report adds `source: "snapshot"`, `snapshotVersion` and `snapshotMcpgraderVersion`. `--locked`, `--no-locked`, `--lockfile`, `--config` and `--no-config` are refused with a CLI snapshot, since they do not apply. An MCP snapshot (no `kind`, or another kind) is checked as before. `mcpgrader batch --regrade DIR` does the same for every `DIR/<name>/snapshot.json`, in a directory that mixes MCP and CLI snapshots: a CLI directory gets `report.json` (`kind` `cli`) and `report.md`, and its `index.json` row has `kind: "cli"`, `name`, `target`, `grade`, `score`, `scoreExact`, `findingCounts`, `scores`, `toolsCount` (the commands probed) and `tokens` (the root help tokens). MCP rows have `kind: "mcp"`. A snapshot that is refused or cannot be read (not JSON, not UTF-8, too big, a duplicate key, a symbolic link, a failed check) does not stop the run: its directory gets an `error.txt` and a failed row (`kind: "cli"` when the file declared it, `grade` null, a short cleaned `error` that names `snapshot.json`, `errorKind` `invalid_snapshot`), its old reports are removed, the other directories are graded, and the exit code is 2 as for any failed row.

### Trust model

A tool you do not trust should be graded in an isolated job, for example a container without network access, and only the raw snapshot should leave it. The trusted side then regrades the snapshot with a binary it pins, and never uses a `report.json` made in the sandbox. The snapshot is hostile input, so regrading does not take its word for anything derived:

- The parsed help, the route of each command, the skipped commands, the version text and the discovered count are not read from the file. They are rebuilt from the recorded stdout and stderr by the same code the live probe uses, so a live run and a regrade of its snapshot give the same report.
- Every recorded run must be one the probe can make: `--help`, `-h` or `help` for the root, `--version`, `-V` or `version`, the unknown flag, no arguments, and `help <name>` or `<name> --help` under the parent's path (the `help` form only when the parent lists a `help` command, and a risky name never through `<name> --help`). Every command path must be made of names that pass the probe's name check, and each command must be listed by the re-parsed help of a parent that was probed. Otherwise the snapshot is refused with exit 3, so a forged snapshot cannot add findings or claim commands that were never probed.
- Limits (checked on the JSON before it is built into memory): a file over 5 MiB, more than 50 notes or errors (400 bytes each), a name over 200 bytes, more than 64 command arguments (400 bytes each), more than 200 commands, more than 4 runs of one command, a stream over 256 KiB and an unknown `snapshotVersion` (this build writes and reads `"1"`) are refused. The live probe keeps its output within them: it cuts each stream at 256 KiB when it records it, stops crawling near 4.5 MiB (setting `truncated` and adding a note), and, for a snapshot, stops at 200 commands even with a higher `--max-commands`.
- Missing fields take their defaults; a wrong type is a clear error and never a panic. Every string is cleaned before it reaches the terminal, the interactive view or a report.

- A run marked `cutByBudget` is accepted only when the snapshot is `truncated`, the run did not time out, and every later run in probe order was cut too. `rootHelpMs` must be absent unless a root help worked and no larger than the fastest worked run. `noArgs` must be present exactly when the root help lists commands (unless `truncated`), and `-V` and `version` runs only when the root help mentions them.
- `batch --regrade` does not follow symbolic links in the directory it is given: a symlinked directory is skipped, a symlinked `snapshot.json` is a failed row, and a symlink or directory left where `report.json`, `report.md` or `error.txt` go is removed (the link, never its target) before they are written.

A regrade verifies structure, not truth. Exit codes, timings and outputs are taken as recorded, and `name` and `command` are unverified labels, so a consumer should key a result's identity on its own data, such as the directory the snapshot came from.

What a snapshot can still claim is what the tool printed, since nobody can check that offline: the stdout, stderr, exit codes and timings of the allowed runs, and the flags `truncated`, `timedOut` and `cutByBudget`, which the rules just read. A forged snapshot can therefore describe a tool that does not exist, and a pinned binary only guarantees that the grade follows from the recorded runs.

## Interactive view

`mcpgrader cli` opens the same interactive view as an MCP grade, under the same rules: stdin and stdout are terminals, `CI` is not set, `TERM` is not `dumb`, `-v` is not given, and the report goes to the terminal (the `terminal` format, no `--out`). `--interactive` forces it on, and exits with 3 when those do not hold. `--no-interactive` prints the plain report. `--no-mouse` and `MCPGRADER_NO_MOUSE` turn mouse capture off. The tool is probed first and the view opens on the finished report, so it is only a viewer: `--report` files are still written, the plain report is printed after you quit, and the exit code and `--fail-under` do not change. Keys and mouse are listed in [the interactive view](tui.md). While it probes, a [progress spinner](usage.md#progress-spinner) on stderr shows `Probing <tool> help (i/N commands)…`.

The header shows the CLI name and version, `CLI grade` with the letter and score and an `(experimental)` tag, the Conventions, Quality, Security and Performance bars (Performance with the root help tokens, o200k), the `Why not A` and `Caps` lines and the probe notes, such as a truncated probe. The tree has one node per category (Conventions, Quality, Security, Performance, and Agent hints for the `CLI4xx` rules, which are not scored). Under a category are the command paths that have findings, such as `gh issue  · 612 tokens`, with the root named by the CLI's own name, and under each path its findings with the severity, rule id, message and fix. A last node, `Commands (N probed)`, lists every probed command with its help tokens, framework or parse confidence and quality, most tokens first, so the cost of a command is visible even when it has no findings, then one `skipped: <reason>` row for each command that was listed but not run.

## Sample grades

`mcpgrader cli -- <tool>` with default options on macOS, December 2026. Grades depend on the installed version, and the crawl stops at 50 commands. Warn and error rule ids only; every tool also has info findings.

| CLI | Version | Grade | Conventions | Quality | Security | Performance | Root help tokens | Warnings and errors |
|---|---|---|---|---|---|---|---|---|
| `npm` | 10.9.4 | B (91) | 74 | 100 | 100 | 100 | 380 | CLI002, CLI005 |
| `aws` | 2.38.4 | B (89) | 80 | 100 | 100 | 78 | 3,332 | CLI002 |
| `node` | 22.22.0 | B (87) | 100 | 71 | 100 | 78 | 4,324 | CLI103, CLI301 |
| `kubectl` | (no `--version`) | B (89) | 94 | 71 | 100 | 100 | 642 | CLI003, CLI102, CLI103 |
| `docker` | 27.5.1 | A (97) | 100 | 91 | 100 | 100 | 994 | CLI101, CLI102 |
| `uv` | 0.8.15 | A (96) | 100 | 92 | 100 | 92 | 631 | CLI102, CLI103 |
| `gh` | 2.69.0 | A (97) | 100 | 90 | 100 | 100 | 504 | CLI102, CLI104 |
| `git` | 2.54.0 | A (98) | 100 | 100 | 100 | 92 | 553 | none |
| `jq` | 1.7.1 | A (100) | 100 | 100 | 100 | 100 | 653 | none |
| `python3` | 3.9.6 | A (100) | 100 | 100 | 100 | 100 | 1,346 | none |
| `cargo` | 1.93.1 | A (100) | 100 | 100 | 100 | 100 | 445 | none |

- `npm --help` exits 1 and `aws --help` is a usage error (aws wants `aws help`), so both get CLI002, an error that caps the grade at B.
- `node --help` costs over 4,000 tokens (CLI301) and many of its flags have no description (CLI103).
- `kubectl` has no `--version` flag (it uses `kubectl version`), so CLI003 fires.

## Limitations

- Reports show the command as you typed it, with an absolute path to the tool or an argument shown relative to the current directory or by its file name. A path inside an argument such as `--config=/home/me/x` is shown as typed, so avoid such arguments when a report will be public.
- Heuristics read help text only. A tool with unusual help formatting is graded with low confidence, and the report says so.
- Help read through `help <name>` can be a manual page (git does this), which is long, so its token cost is high and the layout is not parsed. Such commands are not crawled further.
- Aliases, hidden commands and commands that only exist after configuration are not seen.
- Interactive tools that start a prompt on no arguments are covered by the timeout and the closed stdin, and are reported as CLI007.
- Windows: the code compiles and kills the child on a timeout, but only unix process groups are exercised by the tests.
