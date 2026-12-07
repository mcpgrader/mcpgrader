# Calibration

Rubric v2 graded against 47 real servers (`fixtures/calibration/snapshots`), next to the v1.1 grades (`fixtures/calibration/grades-v1.1.json`). Regenerate with `scripts/calibration-table.sh > docs/calibration.md`.

Distribution: A 7 (15%), B 23 (49%), C 12 (26%), D 5 (11%), F 0 (0%)

| Server | Tools | Tokens | v1.1 | v2 | v2 caps | Why not A |
|---|---|---|---|---|---|---|
| remote-ms-learn | 3 | 977 | A 99 | A 95 | none | none |
| server-everything | 13 | 1,603 | A 99 | A 93 | none | none |
| server-brave-search | 2 | 321 | A 99 | A 92 | none | none |
| server-slack | 8 | 682 | A 99 | A 92 | none | none |
| server-sequential-thinking | 1 | 998 | A 94 | A 91 | none | none |
| context7-mcp | 2 | 1,227 | A 97 | A 90 | none | none |
| server-aws-kb-retrieval | 1 | 104 | A 98 | A 90 | none | none |
| exa-mcp-server | 3 | 1,473 | A 98 | B 89 | none | Quality 79: QUAL005 on agent_run (-21); Tokens: tools/list is 1,473 tokens, 491 per tool; PERF001: Server took 3920 ms to start answering requests |
| mcp-webresearch | 3 | 130 | F 99 | B 89 | none | Quality 65: QUAL011 on search_google, visit_page, take_screenshot (-26), QUAL013 on search_google (-7); Spec 94: SPEC006: resources/templates/list failed although the capability is advertised (-6) |
| remote-astro-docs | 1 | 72 | A 98 | B 89 | none | Quality 62: QUAL011 on search_astro_docs (-26), QUAL013 on search_astro_docs (-12) |
| remote-cloudflare-docs | 2 | 411 | A 99 | B 89 | none | Quality 63: QUAL005 on search_cloudflare_documentation (-26), QUAL013 on migrate_pages_to_workers_guide (-8) |
| remote-gitmcp-servers | 4 | 362 | A 98 | B 89 | none | Quality 62: QUAL011 on 4 of 4 tools (-26), QUAL013 on fetch_servers_documentation, search_servers_documentation, fetch_generic_url_content (-10) |
| server-everart | 1 | 258 | F 98 | B 89 | none | Quality 74: QUAL011 on generate_image (-26); Performance 90: PERF001: Server took 2977 ms to start answering requests; Spec 94: SPEC006: resources/templates/list failed although the capability is advertised (-6) |
| server-memory | 9 | 2,392 | A 99 | B 89 | none | Quality 68: QUAL005 on 4 of 9 tools (-24), QUAL013 on read_graph, search_nodes, open_nodes (-7); Tokens: tools/list is 2,392 tokens |
| tavily-mcp | 5 | 1,666 | A 99 | B 89 | none | Quality 74: QUAL011 on 5 of 5 tools (-26); Tokens: tools/list is 1,666 tokens, 333 per tool |
| remote-context7 | 2 | 1,300 | A 96 | B 88 | none | Tokens: tools/list is 1,300 tokens, 650 per tool; PERF002: tools/list took 666 ms; if the list is built per request, consider caching it; Quality 83: QUAL004 on resolve-library-id, query-docs (-17) |
| server-google-maps | 7 | 551 | A 98 | B 88 | none | Quality 60: QUAL011 on 7 of 7 tools (-26), QUAL012 on maps_geocode, maps_reverse_geocode (-14) |
| mcp-server-time | 3 | 1,051 | A 98 | B 87 | none | Quality 62: QUAL011 on get_current_time, convert_time, get_time_ago (-26), QUAL013 on get_current_time, convert_time, get_time_ago (-12); Tokens: tools/list is 1,051 tokens, 350 per tool |
| playwright-mcp | 25 | 4,621 | A 97 | B 87 | none | Quality 84: QUAL002 on browser_handle_dialog, browser_navigate (-12), QUAL013 on browser_take_screenshot, browser_snapshot, browser_wait_for (-4); Security 85: SEC006 on browser_run_code_unsafe.code (-15); Tokens: tools/list is 4,621 tokens |
| remote-deepwiki | 3 | 399 | A 97 | B 87 | none | Quality 67: QUAL011 on ask_wiki_question, read_wiki_contents, read_wiki_structure (-26), QUAL013 on read_wiki_contents (-7); Performance 90: PERF002: tools/list took 542 ms; if the list is built per request, consider caching it; Spec 99: MIG009: Server advertises `logging`, which is deprecated in 2026-07-28 but not removed (-1) |
| browser-tools-mcp | 16 | 6,129 | A 97 | B 86 | none | Tokens: tools/list is 6,129 tokens, 383 per tool; PERF001: Server took 4557 ms to start answering requests; Quality 90: QUAL013 on 8 of 16 tools (-8), QUAL009 on listBrowserTabs, getPageInfo, getConnectionStatus (-2) |
| mcp-obsidian | 15 | 2,065 | A 98 | B 86 | none | Quality 62: QUAL011 on 15 of 15 tools (-26), QUAL006 on obsidian_complex_search (-7); Tokens: tools/list is 2,065 tokens; Security 97: SEC007 on obsidian_delete_file (-3) |
| youtube-transcript | 1 | 83 | A 97 | B 86 | none | Quality 62: QUAL011 on get_transcript (-26), QUAL013 on get_transcript (-12); Performance 90: PERF001: Server took 2189 ms to start answering requests |
| mcp-server-fetch | 1 | 326 | A 97 | B 84 | none | Quality 62: QUAL011 on fetch (-26), QUAL013 on fetch (-12); Tokens: tools/list is 326 tokens, 326 per tool; PERF001: Server took 3093 ms to start answering requests |
| mcp-server-git | 14 | 2,217 | A 98 | B 84 | none | Quality 50: QUAL011 on 14 of 14 tools (-26), QUAL002 on git_checkout, git_branch (-16); Tokens: tools/list is 2,217 tokens |
| server-filesystem | 14 | 2,771 | A 98 | B 84 | none | Quality 52: QUAL005 on 12 of 14 tools (-34), QUAL012 on list_directory, list_directory_with_sizes (-10); Tokens: tools/list is 2,771 tokens |
| remote-huggingface | 3 | 4,876 | A 97 | B 81 | none | Quality 60: QUAL005 on hf_fs (-21), QUAL004 on hf_fs (-10); Tokens: tools/list is 4,876 tokens, 1,625 per tool |
| server-gitlab | 9 | 337 | B 85 | B 81 | none | Quality 64: QUAL011 on 9 of 9 tools (-26), QUAL013 on search_repositories, get_file_contents (-6); Spec 46: SPEC002 on create_or_update_file, search_repositories, create_repository +6 more (-54) |
| atlassian-bitbucket-aashari | 6 | 3,838 | A 99 | B 80 | none | Quality 58: QUAL015 on 5 of 6 tools (-32), QUAL004 on bb_get, bb_post (-10); Tokens: tools/list is 3,838 tokens, 639 per tool |
| server-github | 26 | 3,565 | A 96 | B 80 | none | Quality 45: QUAL011 on 26 of 26 tools (-26), QUAL005 on 9 of 26 tools (-21); Tokens: tools/list is 3,565 tokens |
| executeautomation-playwright | 33 | 2,926 | F 95 | C 79 | none | Quality 63: QUAL011 on 33 of 33 tools (-26), QUAL002 on playwright_navigate (-7); Security 82: SEC006 on playwright_evaluate.script (-15), SEC007 on playwright_delete (-3); Tokens: tools/list is 2,926 tokens; PERF001: Server took 9717 ms to start answering requests |
| server-puppeteer | 7 | 539 | F 96 | C 79 | none | Quality 49: QUAL011 on 7 of 7 tools (-26), QUAL002 on puppeteer_navigate (-15); Security 85: SEC006 on puppeteer_evaluate.script (-15); Spec 94: SPEC006: resources/templates/list failed although the capability is advertised (-6) |
| mcp-atlassian | 98 | 29,143 | A 96 | C 77 | capped at B: 1 error (PERF004); capped at C: 29,143-token tool list (over 20,000) | Tokens: tools/list is 29,143 tokens; Quality 81: QUAL013 on 36 of 98 tools (-7), QUAL002 on jira_update_sprint (-4) |
| aws-documentation-mcp | 5 | 5,216 | A 93 | C 76 | none | Quality 56: QUAL011 on 5 of 5 tools (-26), QUAL004 on 5 of 5 tools (-18); Tokens: tools/list is 5,216 tokens, 1,043 per tool |
| duckduckgo-mcp | 3 | 1,066 | A 94 | C 76 | none | Quality 28: QUAL005 on search, fetch_content, expand_link (-36), QUAL011 on search, fetch_content, expand_link (-26); Tokens: tools/list is 1,066 tokens, 355 per tool |
| browserbase-mcp | 6 | 311 | A 96 | C 75 | none | Quality 25: QUAL005 on 4 of 6 tools (-30), QUAL011 on 6 of 6 tools (-26); Performance 90: PERF001: Server took 8911 ms to start answering requests |
| heroku-mcp | 33 | 4,586 | A 93 | C 75 | none | Security 67: SEC006 on pg_psql.command, deploy_one_off_dyno.command (-30), SEC007 on pg_kill (-3); Quality 69: QUAL011 on 33 of 33 tools (-26), QUAL013 on 7 of 33 tools (-5); Tokens: tools/list is 4,586 tokens; PERF001: Server took 3880 ms to start answering requests |
| remote-medusa-docs | 8 | 5,220 | A 95 | C 75 | none | Quality 54: QUAL011 on 8 of 8 tools (-26), QUAL004 on 5 of 8 tools (-14); Tokens: tools/list is 5,220 tokens, 652 per tool |
| atlassian-confluence-aashari | 5 | 3,025 | A 98 | C 71 | none | Quality 31: QUAL015 on 5 of 5 tools (-35), QUAL011 on 5 of 5 tools (-26); Tokens: tools/list is 3,025 tokens, 605 per tool; Security 97: SEC007 on conf_delete (-3) |
| atlassian-jira-aashari | 5 | 3,586 | A 97 | C 70 | none | Quality 28: QUAL015 on 5 of 5 tools (-35), QUAL011 on 5 of 5 tools (-26); Tokens: tools/list is 3,586 tokens, 717 per tool; Security 97: SEC007 on jira_delete (-3) |
| hyperbrowser-mcp | 10 | 3,159 | A 96 | C 70 | none | Quality 31: QUAL011 on 10 of 10 tools (-26), QUAL005 on 4 of 10 tools (-23); Tokens: tools/list is 3,159 tokens, 315 per tool; PERF001: Server took 3688 ms to start answering requests; Security 97: SEC007 on delete_profile (-3) |
| server-postgres | 1 | 33 | F 93 | C 70 | none | Quality 22: QUAL005 on query (-36), QUAL011 on query (-26); Security 85: SEC006 on query.sql (-15); Spec 88: SPEC006 x2 (-12) |
| notion-mcp-server | 24 | 17,770 | A 93 | D 67 | none | Tokens: tools/list is 17,770 tokens, 740 per tool; PERF001: Server took 2459 ms to start answering requests; Quality 52: QUAL005 on 12 of 24 tools (-26), QUAL012 on 6 of 24 tools (-13) |
| supabase-mcp | 37 | 8,618 | A 90 | D 64 | none | Quality 55: QUAL005 on 32 of 37 tools (-34), QUAL013 on 14 of 37 tools (-7); Security 55: SEC006 on apply_migration.query, execute_sql.query, query_logs.sql (-30), SEC004 on run_notebook (-15); Tokens: tools/list is 8,618 tokens; PERF001: Server took 2520 ms to start answering requests |
| sentry-mcp | 79 | 70,456 | A 92 | D 59 | capped at B: 1 error (PERF004); capped at C: 70,456-token tool list (over 20,000); floored at D: F would rest on heuristic findings | Tokens: tools/list is 70,456 tokens, 891 per tool; Quality 51: QUAL005 on 73 of 79 tools (-35), QUAL013 on 24 of 79 tools (-6); Security 85: SEC004 on approve_snapshot (-15) |
| desktop-commander | 25 | 10,222 | B 87 | D 56 | floored at D: F would rest on heuristic findings | Tokens: tools/list is 10,222 tokens, 408 per tool; PERF001: Server took 2023 ms to start answering requests; PERF002: tools/list took 775 ms; if the list is built per request, consider caching it; Quality 45: QUAL005 on 20 of 25 tools (-32), QUAL004 on 13 of 25 tools (-13); Security 70: SEC006 on start_process.command, start_process.shell (-30) |
| firecrawl-mcp | 34 | 32,182 | B 87 | D 50 | capped at B: 1 error (PERF004); capped at C: 32,182-token tool list (over 20,000); floored at D: F would rest on heuristic findings | Tokens: tools/list is 32,182 tokens, 946 per tool; PERF001: Server took 2973 ms to start answering requests; Quality 44: QUAL005 on 22 of 34 tools (-29), QUAL004 on 14 of 34 tools (-11); Security 70: SEC006 on alexandria_library_search.command, firecrawl_interact.code (-30) |

## Servers graded D or F

Every reason is a rule id, the tools or parameters it names, a count or a token figure, so it can be reproduced with `mcpgrader check --snapshot <file>`.

### notion-mcp-server: D (67)

Spec 100, Quality 52, Security 100, Performance 26

- Tokens: tools/list is 17,770 tokens, 740 per tool; PERF001: Server took 2459 ms to start answering requests
- Quality 52: QUAL005 on 12 of 24 tools (-26), QUAL012 on 6 of 24 tools (-13)

### supabase-mcp: D (64)

Spec 100, Quality 55, Security 55, Performance 62

- Quality 55: QUAL005 on 32 of 37 tools (-34), QUAL013 on 14 of 37 tools (-7)
- Security 55: SEC006 on apply_migration.query, execute_sql.query, query_logs.sql (-30), SEC004 on run_notebook (-15)
- Tokens: tools/list is 8,618 tokens; PERF001: Server took 2520 ms to start answering requests

### sentry-mcp: D (59)

Spec 100, Quality 51, Security 85, Performance 14

- capped at B: 1 error (PERF004)
- capped at C: 70,456-token tool list (over 20,000)
- floored at D: F would rest on heuristic findings
- Tokens: tools/list is 70,456 tokens, 891 per tool
- Quality 51: QUAL005 on 73 of 79 tools (-35), QUAL013 on 24 of 79 tools (-6)
- Security 85: SEC004 on approve_snapshot (-15)

### desktop-commander: D (56)

Spec 100, Quality 45, Security 70, Performance 24

- floored at D: F would rest on heuristic findings
- Tokens: tools/list is 10,222 tokens, 408 per tool; PERF001: Server took 2023 ms to start answering requests; PERF002: tools/list took 775 ms; if the list is built per request, consider caching it
- Quality 45: QUAL005 on 20 of 25 tools (-32), QUAL004 on 13 of 25 tools (-13)
- Security 70: SEC006 on start_process.command, start_process.shell (-30)

### firecrawl-mcp: D (50)

Spec 100, Quality 44, Security 70, Performance 4

- capped at B: 1 error (PERF004)
- capped at C: 32,182-token tool list (over 20,000)
- floored at D: F would rest on heuristic findings
- Tokens: tools/list is 32,182 tokens, 946 per tool; PERF001: Server took 2973 ms to start answering requests
- Quality 44: QUAL005 on 22 of 34 tools (-29), QUAL004 on 14 of 34 tools (-11)
- Security 70: SEC006 on alexandria_library_search.command, firecrawl_interact.code (-30)
