# Testing

How mcpgrader is tested, what the tests cover today, and what is missing. The numbers are from a measured run on 2026-12-08 (see [Coverage numbers](#coverage-numbers)). Read [AGENTS.md](../AGENTS.md) for the rules the tests protect, and [CONTRIBUTING.md](../CONTRIBUTING.md) for the gates a pull request must pass.

## Running the suites

| Suite | Command | Needs | Runs in CI |
|---|---|---|---|
| Rust unit and integration tests | `cargo test --workspace` | nothing (the test-only `mcpgrader-fixture-server` is built by cargo) | `ci.yml` `check`, Ubuntu and macOS |
| Rust tests that need `npx` and network | `cargo test --workspace -- --ignored` | `npx`, network | no |
| One crate, one test | `cargo test -p mcpgrader-checks sec001` | | |
| Formatting and lints | `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings` | | yes |
| Generated rule table in `docs/checks.md` | `UPDATE_CHECKS_DOCS=1 cargo test -p mcpgrader-checks --test checks_docs` rewrites it; without the variable the test fails when the table is stale | | yes (as part of `cargo test`) |
| `insta` snapshots | `cargo insta review`, or `INSTA_UPDATE=always cargo test --workspace`. Read the diff of every `.snap` file before you accept it | `cargo-insta` for `review` | yes |
| Calibration | `cargo test -p mcpgrader-report --test calibration` (grade table and anchors, see [Calibration](calibration.md)) | | yes |
| npm launcher | `cd npm/mcpgrader && node --test` | Node 22 | yes, Ubuntu, Windows |
| Skill installer | `cd npm/skill && node --test` | Node 22 | yes, Ubuntu, Windows |
| Agent demo server | `node --test fixtures/agent-demo/server.test.js` | Node 22 | yes |
| Version helper | `node --test scripts/semver.test.js` | Node 22 | yes |
| `npm_move_next` helper | `node --test scripts/npm-lib.test.js` | Node 22, bash | **no** (see gap 16) |
| npm packaging smoke test | build, then the steps in the `npm packages` job of `ci.yml` (`scripts/npm-stage.sh`, `npm pack`, `scripts/npm-smoke.sh <version> <tarball-dir>`) | Node, npm, a release build | yes, Ubuntu |
| Skill tarball smoke test | `node npm/skill/scripts/stage.js npm-dist/skill`, `npm pack`, then `scripts/skill-smoke.sh <tarball>` | Node, npm | yes, Ubuntu |
| Skill copy in sync | `scripts/sync-skill.sh --check` | | yes |
| Leaderboard demo | `scripts/leaderboard-demo.sh <dir>` | | yes |
| mcpgrader's own CLI grades A | `cargo build --release -p mcpgrader`, then `target/release/mcpgrader cli --fail-under A -- target/release/mcpgrader` (the `self-grade CLI` job of `ci.yml`) | a release build | yes, Ubuntu |
| Links in README and docs | `scripts/check-links.sh` | Node | yes |
| Action runtime table | `scripts/check-action-runtimes.sh` | | yes |
| Shell scripts | `shellcheck scripts/*.sh install.sh` | `shellcheck` | no |
| Workflows | `actionlint .github/workflows/*.yml` | `actionlint` (it runs `shellcheck` on `run:` blocks when that is installed) | no |
| The composite Action | `.github/workflows/action-test.yml`, on every pull request and push to `main`. It builds mcpgrader from the checkout and passes it in with `binary:`; only the `version` job installs real releases | GitHub Actions | yes |
| Rule by test table | `python3 -I scripts/rule-coverage.py` (add `--md` for a Markdown table) | Python 3 | no |

### Action self-tests on macOS

`.github/workflows/action-test.yml` runs on Linux and Windows for every pull request and push to `main`. The macOS cases (command mode against the stdio fixture server, and installing the latest release) run only in the nightly run (05:17 UTC), on `workflow_dispatch` and on `v*` release tags, because public repositories get few macOS runners and a queued job would block the required `test` check. A macOS failure fails that run, so check the nightly in the Actions tab. Run it by hand with `gh workflow run action-test.yml`.

## Coverage commands

Rust, with [`cargo-llvm-cov`](https://github.com/taiki-e/cargo-llvm-cov):

```bash
rustup component add llvm-tools-preview
cargo install cargo-llvm-cov --locked
cargo llvm-cov --workspace --summary-only                 # table per file
cargo llvm-cov report --show-missing-lines                # after a run: the uncovered lines of each file
cargo llvm-cov --workspace --html --open                  # browsable report
```

A run leaves `default_*.profraw` files in `crates/mcpgrader/` and `crates/mcpgrader-probe/` (tests that start the binary with a crate directory as the working directory write them there). `.gitignore` lists `*.profraw`, and `find crates -maxdepth 2 -name '*.profraw' -delete` cleans them up. It runs the integration tests too, including the CLI tests that start the real binary. The numbers include the inline `#[cfg(test)]` modules, which are almost fully covered by definition, so they are a little higher than the production code alone.

Node:

```bash
(cd npm/mcpgrader && node --test --experimental-test-coverage)
(cd npm/skill && node --test --experimental-test-coverage)
node --test --experimental-test-coverage scripts/semver.test.js scripts/npm-lib.test.js
```

The `npm/skill` tests start the installer as a child process, and the built-in reporter lists each copy of the package it staged in a temporary directory as its own file, so its "all files" figure is a lower bound, not a real percentage. Use [`c8`](https://github.com/bcoe/c8) (`npx c8 node --test`) to merge the child processes. The shell scripts have no coverage tool; the inventory below lists which ones are exercised at all.

### Where the tests live

| Area | Tests |
|---|---|
| Rules, scoring, grading, caps | inline `#[cfg(test)]` modules in `crates/mcpgrader-checks/src/` |
| Report formats | `crates/mcpgrader-report/src/{lib,markdown,sarif,junit,og}.rs` (inline), `crates/mcpgrader-report/tests/` (`fixtures.rs` with `insta` snapshots, `calibration.rs`, `clarity.rs`, `site.rs`) |
| Probe, over stdio and HTTP | `crates/mcpgrader-probe/tests/` (`http.rs`, `failures.rs`, `raw.rs`, `calls.rs`, `warmup.rs`, `process_safety.rs`, `server_everything.rs`) |
| `mcpgrader cli` (experimental) | `crates/mcpgrader-probe/tests/{cli_help,cli_probe}.rs` (help parser on `fixtures/cli-help/`, probe against the `sh` tools in `fixtures/cli/`, unix only), `crates/mcpgrader-checks/tests/cli_rules.rs` (rules, scoring, caps), inline tests in `crates/mcpgrader-report/src/cli.rs`, `crates/mcpgrader/tests/cli_grading.rs` (binary, exit codes, formats, a `git` and `cargo` smoke test that skips when they are missing), `crates/mcpgrader/tests/cli_snapshot.rs` (`cli snapshot`, regrade equal to the live report, forged and oversize snapshots, hostile strings, `batch --regrade` with CLI snapshots) |
| CLI end to end | `crates/mcpgrader/tests/` (`cli.rs`, `config_batch.rs`, `errors.rs`, `http.rs`, `scan.rs`, `site.rs`, `calls.rs`), plus inline tests in `main.rs`, `config.rs`, `render.rs`, `batch.rs`, `scan.rs` |
| TUI | `crates/mcpgrader/src/tui/tests.rs` (rendered to a ratatui test backend and snapshotted) and `model.rs` |
| Server under test | `crates/mcpgrader-fixture-server` serves tools from a JSON file over stdio or, with `--http <port>`, Streamable HTTP. `fixtures/snapshots/` holds hand-written and real-server snapshots, `fixtures/calibration/` the calibration set |

## Coverage

### How it is measured

The `coverage` job in `ci.yml` (Ubuntu only, not a required check) runs `cargo llvm-cov --workspace` with [`cargo-llvm-cov`](https://github.com/taiki-e/cargo-llvm-cov). That is the default `cargo test` selection: unit tests, integration tests and the CLI tests that start the real binary are in, and the tests marked `#[ignore]` (the ones that need `npx` and network) are out. The job then runs the Node tests of `npm/mcpgrader` and `npm/skill` with `node --test --experimental-test-coverage` through `scripts/js-coverage.sh`, which writes an lcov file with paths relative to the repository root and drops the test files. The `npm/skill` tests start the installer as a child process that the built-in reporter does not merge, so its figure is a lower bound. Shell scripts and workflows are not measured.

### Where to see it

- The job summary of the `coverage` run has a table per crate (lines, functions, regions) and per Node package, made by `scripts/coverage-summary.sh`.
- [Codecov](https://codecov.io/gh/mcpgrader/mcpgrader) has the per-file view and the history, with the flags `rust` and `js`. The README badge links there. It shows "unknown" until the first upload from `main`.
- Pull requests from forks run the job but skip the upload, because they get no OIDC token.

### Run it locally

```bash
cargo llvm-cov --workspace --summary-only     # table per file
cargo llvm-cov --workspace --html             # then open target/llvm-cov/html/index.html
scripts/js-coverage.sh npm/mcpgrader js-mcpgrader.lcov
```

More commands are under [Coverage commands](#coverage-commands). `lcov.info` and `*.lcov` are in `.gitignore`.

### Policy

`codecov.yml` makes both the `project` and the `patch` status `informational: true`, so coverage never fails or blocks a pull request, and sets `comment: false` so Codecov does not post on pull requests. The `rust` and `js` flags carry forward when one of them is not uploaded, with `crates/` and `npm/` as their paths. Ignored: the test-only `crates/mcpgrader-fixture-server`, test directories, `fixtures/`, `snapshots/`, `scripts/` and `docs/`. The upload steps use `fail_ci_if_error: false`, so a Codecov outage does not turn the job red. To make coverage a gate later, remove `informational` and set a `target`.

### Codecov setup

The mcpgrader org has the Codecov GitHub app installed for this repository. Uploads use OIDC (`use_oidc: true`, with `id-token: write` on the `coverage` job only), so there is no token secret.

## Coverage numbers

Measured 2026-12-08 on macOS (arm64) with `cargo llvm-cov --workspace --summary-only`: `cargo-llvm-cov` 0.9.4, `rustc` 1.93.1, Node v22.22.0, `shellcheck` 0.12.0, `actionlint` 1.7.12. The run executed 714 tests, all passed, and 2 ignored tests were not run. The branch coverage column of the tool is empty on stable, so only line, function and region numbers exist.

### Rust, per crate

Lines and functions are summed over the files of each crate.

| Crate | Lines | Functions | Regions |
|---|---|---|---|
| `mcpgrader-core` | 100.0% (545/545) | 100.0% | 99.4% |
| `mcpgrader-checks` | 99.1% (6265/6319) | 98.8% | 99.1% |
| `mcpgrader-report` | 98.2% (4072/4148) | 97.0% | 97.2% |
| `mcpgrader-tokens` | 95.9% (93/97) | 100.0% | 99.4% |
| `mcpgrader` (the binary) | 93.3% (5336/5717) | 91.5% | 92.4% |
| `mcpgrader-probe` | 91.6% (2364/2582) | 91.0% | 91.1% |
| `mcpgrader-fixture-server` (test-only) | 58.3% (236/405) | 70.0% | 59.5% |
| **Workspace** | **95.45% (19813 lines, 902 missed)** | **94.97%** | **94.92%** |

### Rust, lowest files

| File | Lines | Functions | What is not covered |
|---|---|---|---|
| `mcpgrader/src/tui/mod.rs` | 48.5% | 39.1% | The whole terminal lifecycle and both event loops: `TerminalGuard` (raw mode, alternate screen, panic hook, lines 116-160), the single-report key loop (279-300) and the `scan` view (357-467), including quitting a running scan |
| `mcpgrader-fixture-server/src/main.rs` | 58.3% | 70.0% | Test helper. It has no pagination, prompts, resources or redirects, which is why the probe code that needs them is uncovered |
| `mcpgrader-probe/src/signals.rs` | 80.0% | 85.7% | `request_shutdown` (used by the TUI) and the SIGTERM path |
| `mcpgrader-probe/src/collect.rs` | 84.9% | 79.2% | `prompts/list` from a live server (240-246), pagination and the 100-page cap (359-394), a server that sends no name or version (185-191) |
| `mcpgrader-probe/src/classify.rs` | 87.3% | 89.3% | Connect failures classified from the text of their causes (153-198) |
| `mcpgrader-probe/src/http.rs` | 89.2% | 89.7% | The whole redirect policy (130-150) |
| `mcpgrader-probe/src/options.rs` | 91.3% | 90.0% | The redacting `Debug` of `CallFixture` (15-21) |
| `mcpgrader/src/site.rs` | 91.4% | 68.8% | Error paths (86, 146-147, 177) |
| `mcpgrader-probe/src/error.rs` | 91.8% | 97.6% | A few error texts |
| `mcpgrader-probe/src/raw.rs` | 92.1% | 86.2% | Raw HTTP body size cap (305) and error paths (456-468) |
| `mcpgrader/src/scan.rs` | 92.5% | 90.5% | I/O error branches of the client config readers (494-522, 560-660), a few warnings |
| `mcpgrader/src/main.rs` | 93.3% | 91.1% | Usage-error branches of `check` (1150-1169, 1272-1280) |

Everything else is at 94% or more.

### Node

| Package | Tests | Line coverage |
|---|---|---|
| `npm/mcpgrader` (launcher) | 5, all pass | `bin/mcpgrader.js` 91.5% lines, 58.3% branches, 80.0% functions. Uncovered: lines 34-35 (no binary for this platform), 61-62 (spawn error), 67 and 77-78 (signal edge cases) |
| `npm/skill` (installer) | 40, all pass | Not measurable with the built-in reporter (see above). The reporter shows `lib/agents.js` at 100%, and the parent process at 25.9% for `lib/installer.js` only because the tests drive it through child processes |
| `scripts/semver.js` | 12 tests with `npm-lib.test.js`, all pass | 88.3% lines, 92.4% branches. Uncovered: the command line entry point (lines 93, 106-119), which `tag-release.yml` and `bump.sh` use |
| `scripts/npm-lib.sh` | tested by `npm-lib.test.js` through a fake `npm` | the script is not instrumented |

### Static checks

`shellcheck` and `actionlint` findings are listed under [Findings from shellcheck and actionlint](#findings-from-shellcheck-and-actionlint).

## Feature to tests

Gaps are marked **GAP**. "Unit" means an inline module in the crate's `src/`.

### Grading and rules

Rule ids come from the `RULES` list in `crates/mcpgrader-checks/src/lib.rs`. `SPEC001`, `MIG006` and `MIG010` do not exist. Each rule below has tests named after it in the module that implements it (for example `sec006_flags_unconstrained_commands_code_and_sql` in `security.rs`), and appears in at least two `insta` snapshots or documentation outputs, so it is exercised by the fixtures end to end. "Positive" means a test that expects a finding, "negative" one that expects none.

| Rule | Positive | Negative | Note |
|---|---|---|---|
| SPEC002 | `spec002_flags_missing_name_and_bad_schemas`, `spec002_warns_when_the_root_type_is_missing` | `spec002_accepts_valid_tools` | |
| SPEC003 | `spec003_flags_invalid_schemas`, `..._remote_refs_but_not_local_ones`, `..._validates_output_schemas_too`, `..._warns_on_unsupported_dialects_instead_of_failing` | `spec003_accepts_valid_schemas_and_ignores_non_object_input_schemas` | |
| SPEC004 | `spec004_flags_structured_content_that_breaks_the_output_schema`; CLI: `bad_structured_content_gets_spec004_and_good_content_does_not` | the same CLI test, `spec004_honours_the_declared_dialect_and_skips_unknown_ones` | `spec004_and_the_reports_never_print_response_data` guards the no-leak rule |
| SPEC005 | `spec005_flags_bad_names_and_duplicates` | `spec005_accepts_kebab_snake_and_dotted_names` | |
| SPEC006 | `spec006_warns_for_failed_lists_other_than_tools` | only indirectly (`a_failed_resources_list_costs_a_spec_warning_not_the_grade`) | **GAP** minor: no test that an unadvertised or successful list gives no SPEC006 |
| QUAL001 to QUAL004 | `qual001_flags_missing_and_blank_descriptions`, `qual002_flags_short_descriptions`, `qual003_flags_restated_names_and_vague_words`, `qual004_scales_with_length` | the matching `qualNNN_accepts_*` | |
| QUAL005 to QUAL009 | `qual005_flags_params_without_description_with_a_cap` and one `qualNNN_flags_*` each | `qualNNN_accepts_*`, plus `qual007_ignores_*` (three tests) | |
| QUAL010 to QUAL014 | `qual010_flags_mixed_conventions_generic_and_near_duplicate_names` (and typo tests), `qual011_flags_missing_title_and_annotations`, `qual012_flags_both_tools_once`, `qual013_flags_read_style_tools_in_one_finding`, `qual014_flags_undescribed_prompt_arguments_with_a_shared_cap` | `qual010_accepts_*`, `qual010_ignores_*` (three tests), `qual011_accepts_*`, `qual012_ignores_*`, `qual013_skips_actions_and_accepts_return_phrases`, `qual014_accepts_*` | |
| QUAL015 | `qual015_flags_a_thin_rest_proxy`, `qual015_flags_thin_rest_proxies` (in `fixtures/snapshots/qual015_positive.json`) | `false_positives_fixture_has_no_thin_rest_proxy_findings` | |
| SEC001 | `sec001_flags_hidden_instructions`, `sec001_covers_every_pattern_and_prompts`, `sec001_scans_param_descriptions_and_enum_values` | `sec001_ignores_ordinary_text`, `sec001_warns_on_system_prompt_only_with_a_revealing_verb` | |
| SEC002 | `sec002_flags_invisible_characters_and_lookalike_names`, `..._any_invisible_character_in_a_name_is_an_error` | `sec002_ignores_plain_text` | |
| SEC003 | `sec003_flags_c0_del_and_c1_controls_but_allows_whitespace_controls`, `sec003_mentions_esc_specifically` | the whitespace half of the first test | no separate "plain text is quiet" test |
| SEC004 | `sec004_flags_directives_about_other_tools` | `sec004_needs_a_directive_about_an_identifier_like_name` | |
| SEC005 | `sec005_flags_places_to_send_data` | `sec005_ignores_bare_links_exempt_hosts_and_paths` | |
| SEC006 | `sec006_flags_unconstrained_commands_code_and_sql` | `sec006_accepts_constrained_or_unrelated_params`, `sec006_does_not_flag_the_everything_servers_gzip_tool` | |
| SEC007 | `sec007_flags_destructive_names_without_hints` | `sec007_accepts_hinted_or_harmless_names` | |
| SEC008 | `changed_description_is_a_sec008_error_naming_the_field`, `added_and_removed_tools_are_reported`; CLI `a_changed_snapshot_gets_sec008_errors_and_a_grade_of_c_or_worse` | `unchanged_tools_match_the_lockfile`, CLI `lock_from_a_snapshot_then_locked_check_has_no_findings` | registry entry is a no-op by design |
| SEC009 | `sec009_warns_on_changed_added_and_removed_tools`, `sec009_flags_duplicates_in_either_pass_and_a_swapped_duplicate` | `sec009_is_quiet_for_identical_lists_and_old_snapshots`, `sec009_ignores_order_alone` | |
| SEC010 | `sec010_flags_plain_http_to_a_remote_host`, `sec010_still_flags_the_unspecified_address` | `sec010_allows_https_and_loopback`, `sec010_ignores_stdio_targets`, `sec010_treats_ipv4_mapped_loopback_as_local` | |
| SEC011 | `sec011_flags_secret_looking_params_mirrored_into_headers` | `sec011_ignores_innocent_params_and_params_without_a_header` | |
| PERF001 | `startup_warns_then_errors`, `startup_says_when_package_manager_time_is_included` | the under-threshold half of `startup_warns_then_errors` | |
| PERF002 | `list_latency_warns_over_500_ms`, `a_slow_options_answer_is_capped_so_perf002_still_fires` (probe) | `a_constant_network_delay_does_not_trigger_perf002` (probe and unit) | |
| PERF003 | `call_latency_warns_when_p95_is_over_1_s`, CLI `a_slow_tool_gets_perf003` | `call_latency_needs_ten_samples`, `one_slow_call_in_twenty_does_not_move_p95` | |
| PERF004, PERF005 | `token_cost_warns_then_errors_and_names_the_top_five`, `large_payload_reports_the_split` | `small_tool_lists_are_quiet` | |
| PERF006 | CLI `calls_that_always_return_is_error_get_the_info_finding` | `fixture_errors_need_every_call_to_fail` | |
| MIG001 | `mig001_flags_a_modern_server_whose_raw_discover_was_rejected`, `..._got_no_usable_reply`, `mig001_and_mig002_flag_legacy_as_info` | `a_good_modern_server_passes_everything` | |
| MIG002 | `mig001_and_mig002_flag_legacy_as_info` | `a_good_modern_server_passes_everything` | **GAP** minor: no dedicated test for the modern, failing case |
| MIG003 to MIG005 | `mig003_flags_accepted_or_wrongly_rejected_requests_without_meta`, `mig004_flags_missing_or_invalid_cache_fields`, `mig005_flags_the_same_tools_in_a_different_order` | `mig003_skips_*`, `mig004_accepts_*`, `mig005_ignores_a_changing_tool_set` | |
| MIG007 | `mig007_flags_the_reserved_code_and_undefined_codes_in_the_range` | `mig007_is_info_for_legacy_and_skips_without_raw` | |
| MIG008 | `mig008_warns_when_absent_and_errors_when_unknown` | only `a_good_modern_server_passes_everything` | **GAP** minor |
| MIG009, MIG011 | `mig009_flags_logging_only`, `mig011_flags_a_top_level_tasks_capability` | only `a_good_modern_server_passes_everything` | **GAP** minor: no dedicated negative |
| MIG012 | `mig012_flags_an_accepted_mismatch_and_an_accepted_missing_header`; probe `http_server_that_accepts_a_wrong_or_missing_method_header_gets_mig012` | `mig012_passes_rejections_and_skips_stdio_legacy_and_missing_evidence`, `mig012_stays_quiet_for_a_non_400_rejection_and_a_json_rpc_error_with_200` | |
| MIG013 | `mig013_flags_*` (five tests) | `mig013_passes_valid_annotations`, `mig013_ignores_tools_without_annotations_and_is_info_for_legacy` | |
| MIG014 | `mig014_flags_log_notifications_sent_without_a_log_level`; probe `stdio_server_that_logs_without_a_log_level_gets_mig014` | `mig014_skips_legacy_servers_and_snapshots_without_raw`, `a_start_up_log_notification_on_stdio_does_not_fire_mig014`, `legacy_server_that_logs_is_not_held_to_mig014` | |

Cross-cutting grading behaviour:

| Behaviour | Tests |
|---|---|
| Letter bands, overall weights and rounding | `letter_bands`, `overall_uses_the_weights_and_rescales_without_quality`, `overall_rounds_a_tie_up_in_integers` (`grading.rs`, `scoring.rs`) |
| Caps: one error caps at B, two at C, security error at D, SEC001 at F, tokens over 20k at C, SEC008 label, worst cap wins | `one_error_caps_at_b_and_two_at_c`, `a_security_error_caps_at_d_and_sec001_at_f`, `a_token_list_over_20k_caps_at_c`, `a_sec008_error_caps_the_grade_with_its_own_label`, `the_worst_cap_wins_and_never_raises_a_grade` |
| Failed `tools/list` is F, other failed lists are not | `a_failed_tools_list_gives_f_but_other_failed_lists_do_not`, `server_text_cannot_fake_a_failed_list`, `other_probe_errors_do_not_cap` |
| Token bands | `token_bands_and_the_per_tool_average`, `a_big_tool_list_sets_the_performance_band` |
| Heuristic floor | `heuristic_floor_applies_when_the_score_alone_would_be_f`, `f_stands_when_measured_facts_drive_it`, calibration `no_server_is_f_on_heuristics_alone`, `a_floored_report_is_graded_d` |
| `whyNotA` | `why_not_a_names_rules_tools_and_params_and_is_ranked`, `why_not_a_caps_at_three_reasons`, `why_not_a_points_to_the_binding_cap_without_repeating_it`, calibration `every_server_below_a_says_why` |
| Quality scoring | `a_rule_costs_its_weight_times_1_45_times_the_root_of_its_share`, `penalties_beyond_100_floor_at_zero`, `displayed_deductions_add_up_to_what_quality_lost` (also in `clarity.rs`) |
| Severity overrides and `disable` | `overrides.rs` tests, CLI `a_severity_override_changes_the_grade_and_is_reported`, `disable_drops_a_rule`, `rules_that_differ_only_in_case_are_a_usage_error` |
| Calibration | `crates/mcpgrader-report/tests/calibration.rs` (anchors, spread, grade table) |
| JSON report, `schemaVersion` 2 | `lib.rs` test asserting `schemaVersion == "2"`, `insta` snapshots `fixtures__*.snap` of the full JSON for seven fixtures, CLI `reports_carry_a_grade_and_caps` |
| Popular servers are not misgraded | `real_filesystem_server_grades_a_or_b_without_false_positives`, `real_memory_server_grades_a_or_b`, `false_positives_fixture_has_no_*` |

### Probe

| Feature | Tests |
|---|---|
| stdio probe of a live server | `crates/mcpgrader/tests/cli.rs::live_probe_of_the_fixture_server_reports_quality_findings`, `..._modern_fixture_server_...`; `process_safety.rs`; `raw.rs::stdio_*` |
| Real server through npx | `server_everything.rs::probes_server_everything` (`#[ignore]`, needs npx and network) |
| Streamable HTTP | `http.rs::legacy_fixture_is_probed_over_http`, `modern_fixture_is_probed_over_http`, `raw.rs::http_*`, CLI `http.rs` |
| Timeouts | `a_server_that_never_answers_hits_the_timeout`, `failures.rs::a_server_that_never_answers_times_out_in_seconds`, CLI `a_zero_timeout_is_a_usage_error`, `errors.rs::a_hanging_server_times_out_with_the_number_of_seconds` |
| HTTP baseline for PERF002 | `http_timings_record_the_median_samples_and_baseline`, `an_options_request_that_hangs_does_not_stall_the_probe`, `a_slow_options_answer_is_capped_so_perf002_still_fires` |
| 401, 403, 404, 405, TLS, refused | `failures.rs` (`a_401_without_headers_asks_for_credentials`, `a_401_with_headers_says_the_credentials_were_rejected`, `a_bearer_challenge_with_parameters_mentions_oauth`, `a_403_with_a_scope_says_the_scope_is_missing`, and the rest) |
| Custom headers, never printed | `custom_headers_are_sent_and_tools_are_never_called`, CLI `the_header_value_never_appears_in_any_output`, `a_literal_header_value_stays_out_of_error_output` |
| User-Agent | `the_transport_sends_the_default_user_agent_a_custom_one_or_the_header`, CLI `user_agent_does_not_apply_to_a_command`, `a_bad_user_agent_is_a_usage_error` |
| Snapshot size cap (64 MiB) | CLI `an_oversized_snapshot_is_a_usage_error`, `main.rs::a_snapshot_over_the_limit_is_refused_before_it_is_parsed` |
| Raw read-only probes | `raw.rs::raw_probes_only_send_safe_read_only_methods`, `method_header_probes_never_call_tools`, `no_raw_option_skips_the_raw_probes`, `silent_discover_costs_the_raw_session_one_short_timeout` |
| Warm-up and mcp-remote | `warmup.rs` (`npx_startup_is_measured_after_a_warm_up_start`, `mcp_remote_is_never_warmed_up`, `mcp_remote_gets_no_raw_probe_session`, `the_warm_up_counts_toward_the_total_timeout`, ...) |
| Process group kill, Ctrl-C | `process_safety.rs`, CLI `sigint_kills_the_server_group_and_exits_130`, `calls.rs::sigint_during_calls_exits_130_and_kills_the_server` |
| Call fixtures and their gates | probe `calls.rs` (ten tests), CLI `calls.rs` (eleven tests) |
| Redirects (same origin, 307 and 308 only, at most 3) | **GAP** (`http.rs` 130-150 never runs) |
| Pagination and the 100-page cap | **GAP** (`collect.rs` 359-394) |
| Response size caps (10 MiB HTTP, 64 KiB structured content) | **GAP** |
| `prompts/list` and `resources/list` from a live server | **GAP** (only snapshots cover QUAL014 and SPEC006) |
| SIGTERM | **GAP** (only SIGINT is tested) |

### CLI, formats, config

| Feature | Tests |
|---|---|
| Exit codes 0, 1, 2, 3, 130 | CLI `fail_under_exits_1_only_when_the_grade_is_below_the_threshold`, `unreachable_server_exits_with_2`, `usage_errors_exit_with_3`, the `sigint_*` tests. Exit 4 (internal error): **GAP**, not asserted anywhere |
| Formats terminal, json, markdown, sarif, junit | unit tests in `render.rs` (35, with four `insta` snapshots), `markdown.rs` (16), `sarif.rs` (6), `junit.rs` (4); CLI `errors.rs::check_with_huge_error_text_stays_short_in_every_format` runs all five; `fixtures.rs::sarif_has_the_required_fields`, `markdown_starts_with_the_marker_and_has_a_footer` |
| `--out`, `--report FORMAT=PATH` | `out_creates_missing_parent_directories`, `report_flags_write_every_file_alongside_stdout_even_below_fail_under`, `report_flag_works_for_a_live_run`, `bad_report_values_are_usage_errors`, `out_and_report_confirm_each_file_on_stderr` |
| `--color`, no colour when piped | `terminal_output_has_no_colour_when_piped`, `color_flag_forces_or_removes_colour` |
| `--no-config` and the config file | `config.rs` (12 unit tests), `config_batch.rs` (`bad_config_is_a_usage_error_with_the_key_path`, `an_implicit_config_cannot_read_the_environment`, `an_implicit_config_cannot_lower_a_sec_rule_but_can_raise_one`, `config_header_values_never_appear_in_errors`, ...), `calls.rs::no_config_never_calls_tools` |
| `--disable`, `--fail-under`, `--sarif-file`, `--user-agent`, `--timeout`, `--env`, `--header`, `--no-raw` | in the test files above; `--sarif-file` and `--no-warmup` only by unit tests (`sarif_file_flag_wins_and_the_default_is_a_candidate`, `no_warmup_reaches_the_probe_request`) |
| `--allow-destructive`, `--allow-side-effects` | probe `calls.rs::the_allow_flags_lift_their_refusals_only`; **GAP** at CLI level (one reference in `crates/mcpgrader/tests/calls.rs`, none for `--allow-destructive`) |
| `--verbose` | **GAP**: no test asserts what `-v` adds or that `-v` does not leak a secret in the logs, though AGENTS.md makes that a rule |
| `lock` and `--locked` | CLI `cli.rs` (about fifteen tests: determinism, missing or unreadable lockfile, version mismatch, duplicates, `lock_leaves_no_temporary_file_behind`) |
| `batch` | `config_batch.rs` (`batch_writes_files_and_a_sorted_index_and_exits_2_for_a_broken_server`, `regrade_keeps_the_rows_of_servers_that_never_produced_a_snapshot`, `a_rerun_that_fails_leaves_no_files_from_the_earlier_run`, `sigint_stops_the_batch_and_writes_the_index_of_finished_servers`), `errors.rs`, `batch.rs` unit tests |
| `scan` | `crates/mcpgrader/tests/scan.rs` (sixteen tests: listing without values, project trust level, secrets in args, symlinks, FIFOs, size cap) |
| `site` (`--page`, `--notice`, escaping, pruning) | CLI `site.rs` (`extra_pages_and_the_notice_are_written_in_order`, `hostile_server_text_is_escaped`, `stale_pages_are_removed_only_from_a_previous_site`, `a_symlinked_servers_directory_is_not_pruned`, ...), report `tests/site.rs` (about twenty-five) |
| Terminal report layout | `render.rs` snapshots (`sloppy_compact`, `sloppy_verbose`, `big_*`) |

### TUI

| Feature | Tests |
|---|---|
| Keys on the report view (move, expand, collapse, filter, search, help, quit, `q`/Esc/Ctrl-C) | `tui/model.rs` (eleven tests, for example `enter_expands_and_left_collapses_or_goes_to_the_parent`, `keys_typed_into_the_search_do_not_act_as_commands`, `q_escape_and_ctrl_c_quit_and_help_swallows_one_key`) |
| Drawing | `tui/tests.rs` snapshots: single server collapsed, expanded, filtered, search, help; scan list mixed, expanded, failures only, before anything finished; ASCII terminals; tiny terminal |
| Safety of what is drawn | `control_characters_from_a_server_never_reach_a_row`, `a_failure_detail_never_shows_a_url_query_or_a_header_value`, `emoji_and_cjk_rows_stay_within_the_table` |
| When it opens | `auto_mode_needs_a_terminal_and_a_plain_environment`, `the_flags_force_it_on_or_off`, CLI `interactive_errors_without_a_terminal_and_the_flags_conflict` |
| Mouse | There is no mouse handling in the code (`tui/mod.rs` reads only key events), so nothing to test. Add tests with the feature |
| Terminal setup and restore, panic hook, the real event loop, quitting a running scan | **GAP** (`tui/mod.rs` is at 48%) |

### Install paths, npm and the skill

| Feature | Tests |
|---|---|
| npm launcher: runs the binary, passes args, stdin and stderr, re-raises the signal, forwards SIGTERM, missing platform package | `npm/mcpgrader/test/launcher.test.js` (5) |
| Launcher: platform key resolution (`darwin-arm64` and the rest, `win32-x64` using `mcpgrader.exe`), an unsupported platform, a spawn error | **GAP** (lines 34-35, 61-62) |
| `scripts/npm-stage.sh` and the package set | CI `npm packages` job (stage, pack, install, `npx mcpgrader --version`) on Ubuntu only. Windows and macOS packages get placeholder binaries |
| `install.sh` | **GAP**: no test, no CI step runs it. `release.yml` only uploads it |
| Skill installer: detection of each agent, `--agent`, `--all`, `--project`, `--uninstall`, `--list`, `--print`, `--force`, symlink refusal, update of an old copy, exit codes | `npm/skill/test/installer.test.js` (40), run on Ubuntu, macOS and Windows |
| Packed skill tarball | `scripts/skill-smoke.sh` (CI, not Windows) |
| Plugin copy of `SKILL.md` | `scripts/sync-skill.sh --check` |
| Agent demo server | `fixtures/agent-demo/server.test.js` |

### Release tooling and workflows

| Feature | Tests |
|---|---|
| `scripts/semver.js` (`gt`, `valid`, `max`, `bump`) | `scripts/semver.test.js` (7 tests; the CLI entry point is not run by them) |
| `scripts/npm-lib.sh` (`npm_move_next`) | `scripts/npm-lib.test.js` (5 tests), **not run in CI** |
| `scripts/bump.sh` | **GAP**: nothing |
| `tag-release.yml` decision logic (new version, tag exists and a run exists, tag exists and no run, version not higher, pre-release order, skill stream) | **GAP**: shell inside the workflow, nothing runs it |
| `scripts/check-action-runtimes.sh` | runs on every CI build against the real workflows; its own failure branches (old major, unknown action, no `@version`) are **GAP** |
| `scripts/homebrew-formula.sh` | **GAP**: first run is at release time |
| `scripts/check-links.sh` | runs in CI over the real docs; no test of its checks (anchors, absolute links) |
| `scripts/first-publish-npm.sh`, `calibration-table.sh`, `build-site-css.sh`, `demo.sh` | manual, no tests (`calibration-table.sh` output is checked by `calibration.rs` against `docs/calibration.md`) |
| The Action (`action.yml`) | `action-test.yml`: snapshot mode and `fail-under` pass and fail, command mode, URL mode with `headers`, `locked` and `lockfile`, `sarif`, `sarif-upload`, `sarif-file`, PR `comment` and its push no-op, `version` (`latest`, `v0.3.0` and `0.3.0`, on Ubuntu, macOS and Windows). Inputs with no case: `working-directory`, and `github-token` is never set explicitly. `args` and `url` have one case each |
| Release, publish and tag workflows | not testable before a release. They reuse the scripts above; `release.yml` runs `scripts/npm-smoke.sh` before it publishes |

## Gaps, in order of what would hurt users first

Each group below maps to one pull request. "Slow" means the test needs network, `npx`, Docker or a pseudo terminal and should be gated behind `#[ignore]` (run by `cargo test -- --ignored`) or a nightly workflow. Everything not marked slow is a few seconds at most and belongs in the normal gates.

### 1. Grading and rules

1. **Rules without a negative (or modern-positive) test: MIG002, MIG008, MIG009, MIG011, SPEC006.** A rule that always fires would still pass. Add one test each with a clean modern snapshot (or an unadvertised capability) asserting no finding of that id, and a modern server with a failing `discover` for MIG002. Fast.
2. **No test that every registered rule fires somewhere and stays quiet somewhere.** `scripts/rule-coverage.py` lists this, but nothing enforces it. Add a test in `mcpgrader-checks` that, for every id in `registry()`, finds it in at least one `.snap` of the checked-in fixtures and in `false_positives.json`'s clean run, and fails with the rule id when a new rule has neither. Fast.
3. **No test for the exit code 4 (internal error).** Any error that `run` returns instead of a code ends at `main.rs:407-412` as exit 4 with `error: <chain>`. Add a CLI test that forces one (find an I/O path that returns `Err` rather than a usage code) and asserts the code and the message. Fast.

### 2. Probe

4. **Redirect policy (`mcpgrader-probe/src/http.rs:128-150`) is never run.** It decides whether headers (including `Authorization`) follow a redirect. Test with a small in-process HTTP stub: 307 and 308 on the same origin are followed with the headers and the body, 301, 302 and 303 are not followed, a different origin is not followed and sends no headers there, a fourth redirect is an error, and no redirect target appears unredacted in output. Fast.
5. **Pagination and the 100-page cap (`collect.rs:359-394`).** Add `--page-size` and `nextCursor` support to the fixture server. Test that 250 tools come back whole, that an endless cursor stops after 100 pages with a note rather than hanging, and that a repeated cursor is handled. Fast.
6. **Response size caps (`http.rs:17`, `raw.rs:304`, `call.rs:41`).** Serve a response over 10 MiB (HTTP), and structured content over 64 KiB from a fixture call. Assert a short error, no huge text in the report and bounded memory. Fast, but allocates 10 MiB.
7. **Live `prompts/list` and `resources/list` (`collect.rs:240-246`).** Give the fixture server prompts and resources, and test that QUAL014 and SPEC006 come out of a live probe, not just a snapshot. Fast.
8. **SIGTERM and `request_shutdown` (`signals.rs`).** Send SIGTERM to a CLI run (the `sigint_*` tests show how) and assert the exit code and that the server group is gone. Fast on Unix.

### 3. CLI

9. **`--allow-destructive` and `--allow-side-effects` end to end.** A config fixture for a destructive tool and an idempotent-less tool: without the flag the refusal text and no call, with it exactly one call plus warm-up. Fast. The security gates in AGENTS.md depend on it.
10. **`-v` and secrets.** Run with `-vv` against an HTTP target with a header and a query string and assert neither value reaches stderr (AGENTS.md requires `redact_url` and `scrub` in debug logs). `-vvv` is documented to print full URLs, so assert only up to `-vv`. Fast.
11. **`CallFixture` redacting `Debug` (`options.rs:15-21`).** One unit test: `format!("{:?}", fixture)` contains `(redacted)` and not the argument values. Fast.

### 4. TUI and site

12. **The real terminal loop (`tui/mod.rs`, 48%).** Run `mcpgrader --interactive check --snapshot ...` in a pseudo terminal (for example the `portable-pty` or `expectrl` crate, Unix only), send `j`, `?`, `q`, and assert exit 0 and that the output ends with the leave-alternate-screen sequence. Add a case for `scan --grade` where `q` stops a running scan and kills its servers (`request_shutdown`), and one where a panic still restores the terminal. Needs a pty: gate with `#[cfg(unix)]`; medium speed, not network. Run in normal CI if stable, otherwise `#[ignore]`.
13. **`site` error paths (`mcpgrader/src/site.rs:86,146-147,177`, 68.8% of functions).** Unwritable output directory, unreadable `report.json`, an index entry whose report is missing. Fast.

### 5. Install paths and npm

14. **`install.sh` has no test.** Run it under `sh` with a fake `uname`, `curl`, `gh` and `shasum` on `PATH` and a local tarball. Cases: arch and OS mapping (`arm64`, `aarch64`, `x86_64`, `amd64`, Darwin, Linux), unsupported OS or arch (exit 1), `--version`, `--dir`, `latest` skips `skill-v*` tags and drafts, checksum mismatch (exit 1 and nothing installed), missing `curl` and `gh`, `PATH` note, `--help`, an unknown option (exit 2). Fast, no network. Run on Ubuntu and macOS. A second, slow, `workflow_dispatch` or nightly job can run the real `curl | sh` against the latest release.
15. **Launcher platform resolution (`npm/mcpgrader/bin/mcpgrader.js:34-35,61-62`).** Preload a script with `node -r` that redefines `process.platform` and `process.arch`; assert the message lists the five supported keys and exits 1, and that `win32-x64` asks for `mcpgrader.exe`. Add a test where the binary is not executable (spawn error, exit 1 and a message). Fast.
16. **`npm-lib.test.js` is not run in CI.** `ci.yml` (lines 99-101) runs only `semver.test.js`, yet `release.yml` and `release-skill.yml` call `npm_move_next`. Add `node --test scripts/npm-lib.test.js` to the `npm launcher` job (it needs bash, so exclude Windows or run it only on Ubuntu and macOS). One line, fast.

### 6. Release tooling and workflows

17. **`scripts/bump.sh` (222 lines, creates a branch, edits `Cargo.toml`, `Cargo.lock`, changelogs, pushes and opens a PR) has no test.** Build a temporary git repository with a bare `origin`, a stub `gh` and `cargo` on `PATH`, and run `--dry-run` and `--yes` for `cli` and `skill`: the edited files, the `=` pins of the internal crates, the changelog section move, refusal on a dirty tree, an existing tag, an explicit version that is not higher, and the `recovery_hint` output after a failure. Fast, no network.
18. **`tag-release.yml` logic is inside YAML.** Move `release_stream` into `scripts/tag-release.sh` and test it with a stub `git` and `gh`: a new version tags and starts the release, an existing tag with no run starts it, an existing tag with a run does nothing, a lower version does nothing, a pre-release orders correctly against a final one, an empty tag list works. Fast. The cost of a bug here is a missed or doubled release.
19. **The Action's `working-directory` and `github-token` inputs have no case in `action-test.yml`.** Add a job with `working-directory: sub` (a `mcpgrader.toml` there) and one with a missing directory (expects exit 3). Fast, runs on pull requests.
20. **`check-action-runtimes.sh` and `homebrew-formula.sh` failure branches.** Run each against a temporary tree: a workflow with `actions/checkout@v4` must fail with its file and line, an unknown action must fail, a missing `@version` must fail; the formula script must reject a bad sha and an unfilled placeholder. Fast.

### Gating

| Test | Needs | Where |
|---|---|---|
| Rule negatives, rule meta test, exit 4, redirects, pagination, size caps, prompts and resources, SIGTERM, fixture flags, `-v`, site errors, launcher, `install.sh` stubs, `bump.sh`, tag script, action cases, script failure branches | nothing external | normal gates |
| Pty test of the TUI | a pseudo terminal | normal gates on Unix if it is stable, else `#[ignore]` |
| `server_everything` and any new real-server probe (`@modelcontextprotocol/server-everything`, `server-memory`, `server-filesystem`) | `npx`, network | `#[ignore]`, and a scheduled workflow once a night that runs `cargo test --workspace -- --ignored`. There is none today |
| Real `install.sh` against the latest release, `npm view` and `npx @mcpgrader/...` after a release | network | nightly or after `release.yml` |
| Docker-based `docker run` servers (no timing warm-up, see AGENTS.md) | Docker | nightly only, if added |

## Findings from shellcheck and actionlint

Run on 2026-12-08 with `shellcheck scripts/*.sh install.sh` and `actionlint .github/workflows/*.yml`. `install.sh` and nine of the 14 scripts in `scripts/` are clean at shellcheck's default severity, and every finding below is `info` or `warning`. None of them was fixed.

| Where | Code | Finding | Verdict |
|---|---|---|---|
| `scripts/bump.sh:135` | SC2329 (info) | `recovery_hint` "is never invoked" | False positive: it is the `trap recovery_hint EXIT` on line 146. Add a `# shellcheck disable=SC2329` |
| `scripts/first-publish-npm.sh:33` | SC1091 (info) | `npm-lib.sh` not followed | The `# shellcheck source=npm-lib.sh` directive is on line 32 but the path is relative to the script's directory; run `shellcheck -x`, or write `source=scripts/npm-lib.sh` and `-P` |
| `scripts/homebrew-formula.sh:37`, `:45` | SC2337 (warning) | `printf ... \| grep -q` under `pipefail` | Latent. `grep -q` exits at the first match and `printf` may then die of SIGPIPE, which `pipefail` turns into a failure. On line 45 that makes the "unfilled placeholder" check take the "no placeholder" branch. It only happens when the formula is larger than the 64 KiB pipe buffer, and today it is about 1 KiB, so it cannot fire. Use `grep -q ... <<<"$formula"` |
| `scripts/npm-stage.sh:136` | SC2016 (info) | `$` inside single quotes | Intentional: JavaScript for `node -e` |
| `scripts/skill-smoke.sh:29` | SC2115 (warning) | `rm -rf "$smoke/home"` could expand to `/home` | `smoke` is set by `mktemp -d` four lines earlier, so it cannot be empty. Harmless; `"${smoke:?}/home"` silences it |
| `scripts/skill-smoke.sh:53` | SC2088 (warning) | tilde in quotes | It is only in an error message |
| `.github/workflows/release-skill.yml:62` (step at line 55) | SC2337 (warning) | `unzip -Z1 ... \| grep -qx 'mcpgrader/SKILL.md'` | Same SIGPIPE pattern as above. The output is two lines, so it cannot fire today, but it would be a spurious release failure, not a false pass. Use `grep -qx ... <<<"$(unzip -Z1 ...)"` |
| `.github/workflows/release-skill.yml:166` and `release.yml:243` | SC2016 (info) | `$` inside single quotes | Intentional: Markdown with a backtick written to `$GITHUB_STEP_SUMMARY` |

`actionlint` found nothing else: no expression errors, no unknown inputs, no bad `needs`.

### Suspected real problems

No bug in mcpgrader's behaviour turned up in this audit, and all 714 tests pass. The problems that matter are holes in what is checked:

- `.github/workflows/ci.yml:99-101`: `scripts/npm-lib.test.js` is never run by any workflow, although `scripts/npm-lib.sh` (`npm_move_next`) moves the `next` dist-tag in `release.yml:216-244` and `release-skill.yml:148-172`. A broken helper would be found at release time. See gap 16.
- `crates/mcpgrader-probe/src/http.rs:128-150`: the redirect policy is security relevant (it decides whether a redirect carries the user's `Authorization` header to another host) and no test runs it. The code reads as correct (it follows only 307 and 308 on the same origin and stops after three), so this is missing proof, not a known defect. See gap 4.
- `.github/workflows/tag-release.yml:44-85` and `scripts/bump.sh` hold the whole release decision logic and run only for real. I read both and found no defect, but they are the most expensive place for a mistake.
- Tests in `ci.yml` run the `skill` job on Windows but skip the tarball smoke test there, and the `npm packages` job runs only on Ubuntu with placeholder binaries for the other four platforms, so the `win32-x64` and the macOS package layouts are first exercised by users.

## Keeping this page current

When you add a rule, add its positive and negative test under the rule's module and run `python3 -I scripts/rule-coverage.py` to confirm it appears in both columns. When a gap above is closed, remove it from the list and update the inventory row. Re-measure with the commands in [Coverage commands](#coverage-commands) before you change the numbers, and keep the date and tool versions next to them.
