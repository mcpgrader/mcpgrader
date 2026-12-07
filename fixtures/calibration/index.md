# mcpgrader calibration set

Captured 2026-12-07 with mcpgrader 0.2.0-alpha.5. Snapshots in `snapshots/<name>.json`. Stdio servers captured with `--no-raw --timeout 90`, remote servers with raw probes on and `--timeout 60`. Package version = registry latest at capture time (npx/uvx may have resolved a cached copy; `server` column is what the server reported).

Paths and usernames in `stderrTail`/args are scrubbed to `~` and `/tmp/example/...`. Only placeholder credentials were used.

## Captured (47)

| name | source | package / url | pkg version | server (reported) | tools | started | protocol |
|---|---|---|---|---|---|---|---|
| server-everything | npm | @modelcontextprotocol/server-everything | 2.4.1 | mcp-servers/everything 1.0.0 | 13 | yes | 2025-11-25 |
| server-memory | npm | @modelcontextprotocol/server-memory | 2.2.3 | memory-server 1.0.0 | 9 | yes | 2025-11-25 |
| server-filesystem | npm | @modelcontextprotocol/server-filesystem | 2.4.2 | secure-filesystem-server 1.0.0 | 14 | yes | 2025-11-25 |
| server-sequential-thinking | npm | @modelcontextprotocol/server-sequential-thinking | 2.2.1 | sequential-thinking-server 1.0.0 | 1 | yes | 2025-11-25 |
| mcp-server-fetch | pypi | mcp-server-fetch | 2026.12.5 | mcp-fetch 2026.12.5 | 1 | yes | 2026-07-28 |
| mcp-server-git | pypi | mcp-server-git | 2026.12.5 | mcp-git 2026.12.5 | 14 | yes | 2026-07-28 |
| mcp-server-time | pypi | mcp-server-time | 2026.12.5 | mcp-time 2026.12.5 | 3 | yes | 2026-07-28 |
| atlassian-jira-aashari | npm | @aashari/mcp-server-atlassian-jira | 3.3.0 | @aashari/mcp-server-atlassian-jira 3.3.0 | 5 | yes | 2025-11-25 |
| atlassian-confluence-aashari | npm | @aashari/mcp-server-atlassian-confluence | 3.3.0 | @aashari/mcp-server-atlassian-confluence 3.3.0 | 5 | yes | 2025-11-25 |
| atlassian-bitbucket-aashari | npm | @aashari/mcp-server-atlassian-bitbucket | 3.1.0 | @aashari/mcp-server-atlassian-bitbucket 3.1.0 | 6 | yes | 2025-11-25 |
| mcp-atlassian | pypi | mcp-atlassian | 0.24.8 | Atlassian MCP 3.4.13 | 98 | yes | 2025-11-25 |
| playwright-mcp | npm | @playwright/mcp | 0.0.86 | Playwright 1.66.0-alpha-2026-11-18 | 25 | yes | 2025-11-25 |
| context7-mcp | npm | @upstash/context7-mcp | 4.9.6 | Context7 4.9.6 | 2 | yes | 2026-07-28 |
| notion-mcp-server | npm | @notionhq/notion-mcp-server | 2.6.1 | Notion API 1.0.0 | 24 | yes | 2025-11-25 |
| supabase-mcp | npm | @supabase/mcp-server-supabase | 0.21.0 | supabase 0.21.0 | 37 | yes | 2026-07-28 |
| server-github | npm | @modelcontextprotocol/server-github | 2025.4.8 | github-mcp-server 0.6.2 | 26 | yes | 2024-11-05 |
| server-puppeteer | npm | @modelcontextprotocol/server-puppeteer | 2025.5.12 | example-servers/puppeteer 0.1.0 | 7 | yes | 2024-11-05 |
| server-brave-search | npm | @modelcontextprotocol/server-brave-search | 0.6.2 | example-servers/brave-search 0.1.0 | 2 | yes | 2024-11-05 |
| server-slack | npm | @modelcontextprotocol/server-slack | 2025.4.25 | Slack MCP Server 1.0.0 | 8 | yes | 2024-11-05 |
| server-postgres | npm | @modelcontextprotocol/server-postgres | 0.6.2 | example-servers/postgres 0.1.0 | 1 | yes | 2024-11-05 |
| firecrawl-mcp | npm | firecrawl-mcp | 3.42.0 | firecrawl-fastmcp 3.42.0 | 34 | yes | 2025-11-25 |
| browserbase-mcp | npm | @browserbasehq/mcp | 3.0.0 | Browserbase MCP Server 3.0.0 | 6 | yes | 2025-11-25 |
| exa-mcp-server | npm | exa-mcp-server | 3.5.1 | exa-search-server 3.5.1 | 3 | yes | 2025-11-25 |
| tavily-mcp | npm | tavily-mcp | 0.2.22 | tavily-mcp 0.2.22 | 5 | yes | 2025-11-25 |
| sentry-mcp | npm | @sentry/mcp-server | 4.6.0 | Sentry MCP 4.6.0 | 79 | yes | 2025-11-25 |
| heroku-mcp | npm | @heroku/mcp-server | 1.2.15 | Heroku MCP Server 1.2.15 | 33 | yes | 2025-11-25 |
| youtube-transcript | npm | @kimtaeyoon83/mcp-server-youtube-transcript | 0.1.1 | mcp-servers-youtube-transcript 0.1.0 | 1 | yes | 2024-11-05 |
| browser-tools-mcp | npm | @agentdeskai/browser-tools-mcp | 2.0.4 | browser-tools-mcp 2.0.0 | 16 | yes | 2025-11-25 |
| mcp-obsidian | pypi | mcp-obsidian | 0.2.3 | mcp-obsidian 1.30.0 | 15 | yes | 2025-11-25 |
| executeautomation-playwright | npm | @executeautomation/playwright-mcp-server | 1.0.12 | playwright-mcp 1.0.11 | 33 | yes | 2025-11-25 |
| desktop-commander | npm | @wonderwhy-er/desktop-commander | 0.3.5 | desktop-commander 0.3.5 | 25 | yes | 2025-11-25 |
| server-gitlab | npm | @modelcontextprotocol/server-gitlab | 2025.4.25 | gitlab-mcp-server 0.5.1 | 9 | yes | 2024-11-05 |
| server-google-maps | npm | @modelcontextprotocol/server-google-maps | 0.6.2 | mcp-server/google-maps 0.1.0 | 7 | yes | 2024-11-05 |
| server-aws-kb-retrieval | npm | @modelcontextprotocol/server-aws-kb-retrieval | 0.6.2 | aws-kb-retrieval-server 0.2.0 | 1 | yes | 2024-11-05 |
| server-everart | npm | @modelcontextprotocol/server-everart | 0.6.2 | example-servers/everart 0.2.0 | 1 | yes | 2024-11-05 |
| mcp-webresearch | npm | @mzxrai/mcp-webresearch | 0.1.7 | webresearch 0.1.7 | 3 | yes | 2024-11-05 |
| hyperbrowser-mcp | npm | hyperbrowser-mcp | 1.0.25 | hyperbrowser 1.0.24 | 10 | yes | 2025-11-25 |
| duckduckgo-mcp | pypi | duckduckgo-mcp-server | 0.7.0 | ddg-search  | 3 | yes | 2026-07-28 |
| aws-documentation-mcp | pypi | awslabs.aws-documentation-mcp-server | 1.2.8 | awslabs.aws-documentation-mcp-server  | 5 | yes | 2026-07-28 |
| remote-deepwiki | remote | https://mcp.deepwiki.com/mcp | - | DeepWiki 4.0.2 | 3 | yes | 2026-07-28 |
| remote-cloudflare-docs | remote | https://docs.mcp.cloudflare.com/mcp | - | docs-ai-search 0.5.0 | 2 | yes | 2026-07-28 |
| remote-gitmcp-servers | remote | https://gitmcp.io/modelcontextprotocol/servers | - | GitMCP 1.1.0 | 4 | yes | 2025-03-26 |
| remote-medusa-docs | remote | https://docs.medusajs.com/mcp | - | medusa 1.0.0 | 8 | yes | 2026-07-28 |
| remote-context7 | remote | https://mcp.context7.com/mcp | - | Context7 4.9.6 | 2 | yes | 2026-07-28 |
| remote-ms-learn | remote | https://learn.microsoft.com/api/mcp | - | Microsoft Learn MCP Server 1.0.0 | 3 | yes | 2025-06-18 |
| remote-huggingface | remote | https://huggingface.co/mcp | - | co.huggingface/mcp 0.5.4 | 3 | yes | 2026-07-28 |
| remote-astro-docs | remote | https://mcp.docs.astro.build/mcp | - | Astro Docs server 1.0.0 | 1 | yes | 2025-06-18 |

Notes: `@modelcontextprotocol/server-github`, `-puppeteer`, `-brave-search`, `-slack`, `-postgres`, `-gitlab`, `-google-maps`, `-aws-kb-retrieval`, `-everart` are archived/deprecated reference servers (GitHub's current server is the Go `github-mcp-server`, not on npm). `server-puppeteer` and `mcp-webresearch` timed out on first run while npx installed; the retry with a warm cache succeeded. `server-postgres` lists its tool without connecting (points at an unused local port). The three `@aashari` servers write log files to `~/.mcp/data/` at startup.

## Skipped (8)

| name | source | package / url | pkg version | reason |
|---|---|---|---|---|
| mcp-server-sqlite | pypi | mcp-server-sqlite | 2025.4.25 | Crashes at import: archived package with unpinned `mcp` dep (AttributeError: 'Server' object has no attribute 'list_resources'). Pinning `--with mcp==1.2.0` then fails on a pydantic import; pinning pydantic<2.10 still fails. |
| cloudflare-mcp-server | npm | @cloudflare/mcp-server-cloudflare | 0.2.0 | Exits before answering: requires a wrangler login config (~/Library/Preferences/.wrangler/config/default.toml). Needs real credentials. Cloudflare's docs server captured as a remote instead. |
| stripe-mcp | npm | @stripe/mcp | 0.3.4 | Package is now a stdio proxy to Stripe's remote MCP; the remote rejects the placeholder key with 401 invalid_api_key, so tools/list never answers. Needs a real key. |
| server-redis | npm | @modelcontextprotocol/server-redis | 2025.4.25 | Never answers initialize without a reachable Redis (timed out). Docker not running, so no throwaway Redis. |
| mcp-server-kubernetes | npm | mcp-server-kubernetes | 4.2.5 | Node process exits (code 1) at startup without a valid kubeconfig. |
| mysql-mcp | npm | @benborla29/mcp-server-mysql | 2.0.9 | Exits before initialize without a reachable MySQL. |
| remote-semgrep | remote | https://mcp.semgrep.ai/mcp | - | Now requires auth (401, advertises OAuth). |
| remote-mcpservers-fetch | remote | https://remote.mcpservers.org/fetch/mcp | - | DNS does not resolve. |

Not attempted: anything needing Docker (Docker daemon not running).
