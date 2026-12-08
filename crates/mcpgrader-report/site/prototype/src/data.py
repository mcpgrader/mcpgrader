"""Sample data for the prototype. Shapes follow data/servers/index.json + report.json
loosely; the build session maps the real fields. Grades follow rubric v2:
A >= 90, B >= 80, C >= 70, D >= 60, else F (F never rests on heuristic warnings alone)."""

UPDATED = "2026-12-08T06:14:00Z"
UPDATED_HUMAN = "8 Dec 2026, 06:14 UTC"
MCPGRADER_VERSION = "0.3.1"
BASE = "https://mcpgrader.github.io/leaderboard/"
REPO = "https://github.com/mcpgrader/mcpgrader"
LB_REPO = "https://github.com/mcpgrader/leaderboard"
ISSUES = LB_REPO + "/issues/new"

CATEGORIES = {
    "docs-knowledge": "Docs & knowledge",
    "dev-tools": "Dev tools",
    "browser-automation": "Browser automation",
    "files-storage": "Files & storage",
    "source-control": "Source control",
    "project-management": "Project management",
    "cloud-infra": "Cloud & infra",
    "payments-commerce": "Payments",
    "productivity": "Productivity",
    "database": "Database",
    "observability": "Observability",
    "search-web": "Search & web",
    "communication": "Communication",
}

# checked: "today" or ISO date of last successful check (stale rows keep last good report up to 7 days)
SERVERS = [
    dict(id="ms-learn", name="Microsoft Learn", vendor="Microsoft", official=True, cat="docs-knowledge", score=95, grade="A", tools=3, tokens=977, version="remote 2026.11", transport="http", changed="2026-11-28", checked="today"),
    dict(id="everything", name="Everything (reference)", vendor="Model Context Protocol", official=True, cat="dev-tools", score=93, grade="A", tools=13, tokens=1603, version="2026.11.20", transport="stdio", changed="2026-11-20", checked="today"),
    dict(id="context7", name="Context7", vendor="Upstash", official=True, cat="docs-knowledge", score=90, grade="A", tools=2, tokens=1227, version="4.9.7", transport="stdio", changed="2026-12-04", checked="today"),
    dict(id="playwright", name="Playwright", vendor="Microsoft", official=True, cat="browser-automation", score=87, grade="B", tools=25, tokens=4621, version="0.0.86", transport="stdio", changed="2026-12-06", checked="today"),
    dict(id="deepwiki", name="DeepWiki", vendor="Cognition", official=True, cat="docs-knowledge", score=87, grade="B", tools=3, tokens=399, version="remote 1.4", transport="http", changed="2026-10-14", checked="today"),
    dict(id="filesystem", name="Filesystem (reference)", vendor="Model Context Protocol", official=True, cat="files-storage", score=84, grade="B", tools=14, tokens=2771, version="2.4.2", transport="stdio", changed="2026-11-20", checked="today"),
    dict(id="chrome-devtools", name="Chrome DevTools", vendor="Google", official=True, cat="browser-automation", score=83, grade="B", tools=26, tokens=7912, version="1.15.0", transport="stdio", changed="2026-12-03", checked="today"),
    dict(id="github", name="GitHub", vendor="GitHub", official=True, cat="source-control", score=80, grade="B", tools=41, tokens=8940, version="1.0.0", transport="stdio", changed="2026-12-02", checked="today"),
    dict(id="mcp-atlassian", name="mcp-atlassian", vendor="sooperset", official=False, cat="project-management", score=77, grade="C", tools=42, tokens=14870, version="0.13.2", transport="stdio", changed="2026-11-25", checked="today"),
    dict(id="heroku", name="Heroku", vendor="Heroku", official=True, cat="cloud-infra", score=75, grade="C", tools=34, tokens=12410, version="1.2.0", transport="stdio", changed="2026-11-08", checked="today"),
    dict(id="stripe", name="Stripe", vendor="Stripe", official=True, cat="payments-commerce", score=72, grade="C", tools=25, tokens=9830, version="0.3.1", transport="stdio", changed="2026-11-30", checked="today"),
    dict(id="notion", name="Notion", vendor="Notion", official=True, cat="productivity", score=67, grade="D", tools=19, tokens=17450, version="2.1.0", transport="stdio", changed="2026-11-18", checked="today"),
    dict(id="supabase", name="Supabase", vendor="Supabase", official=True, cat="database", score=64, grade="D", tools=29, tokens=19880, version="0.6.4", transport="stdio", changed="2026-12-01", checked="today"),
    dict(id="sentry", name="Sentry", vendor="Sentry", official=True, cat="observability", score=59, grade="D", tools=21, tokens=70456, version="0.24.0", transport="stdio", changed="2026-12-05", checked="today", cap="Capped at C: tools/list over 20,000 tokens"),
    dict(id="firecrawl", name="Firecrawl", vendor="Firecrawl", official=True, cat="search-web", score=50, grade="D", tools=8, tokens=12300, version="3.4.1", transport="stdio", changed="2026-11-12", checked="2026-12-05", cap="Raised to D: F never rests on heuristic warnings alone"),
    dict(id="kubernetes", name="Kubernetes", vendor="Flux159", official=False, cat="cloud-infra", score=44, grade="F", tools=48, tokens=26310, version="2.9.1", transport="stdio", changed="2026-11-29", checked="today", cap="F: SEC003 error (control characters in a description)"),
]

LOGIN_REQUIRED = [
    dict(id="linear", name="Linear", vendor="Linear", cat="project-management", url="https://mcp.linear.app/mcp"),
    dict(id="notion-remote", name="Notion (remote)", vendor="Notion", cat="productivity", url="https://mcp.notion.com/mcp"),
    dict(id="slack", name="Slack", vendor="Slack", cat="communication", url="https://mcp.slack.com/mcp"),
    dict(id="atlassian-remote", name="Atlassian Rovo", vendor="Atlassian", cat="project-management", url="https://mcp.atlassian.com/v1/mcp"),
    dict(id="asana", name="Asana", vendor="Asana", cat="project-management", url="https://mcp.asana.com/sse"),
]

# Detail page sample: GitHub. Overall = 30% Sec + 30% Qual + 25% Perf + 15% Spec.
# 0.30*85 + 0.30*71 + 0.25*72 + 0.15*100 = 79.8 -> 80 (B)
DETAIL = dict(
    id="github",
    package="ghcr.io/github/github-mcp-server",
    repo="github.com/github/github-mcp-server",
    categories=[
        ("Spec", 100, "15%", "Tool names and schemas"),
        ("Quality", 71, "30%", "Descriptions and parameters"),
        ("Security", 85, "30%", "Injection and exfiltration heuristics"),
        ("Performance", 72, "25%", "Token cost and latency"),
    ],
    cap="No cap applied",
    why_not_a=[
        ("Quality", 71, "QUAL005", "Parameters without a description on 14 of 41 tools", -17),
        ("Performance", 72, "PERF004", "tools/list is 8,940 tokens, in the 5,000–10,000 band", -28),
        ("Security", 85, "SEC006", "Free-form code string in create_or_update_file.content", -15),
    ],
    findings=[
        dict(sev="warn", rule="SEC006", title="Unconstrained string parameter that looks like code",
             tools=["create_or_update_file.content", "push_files.files[].content"],
             fix="Describe what the parameter accepts and add a maxLength or contentEncoding, so clients can tell file content from a command."),
        dict(sev="warn", rule="QUAL005", title="Parameter has no description",
             tools=["list_issues.state", "list_issues.labels", "search_code.q", "get_commit.sha", "list_branches.page", "update_issue.milestone"], more=8,
             fix="Add a one-line description to every parameter. Say the format for ids, dates and enums."),
        dict(sev="warn", rule="PERF004", title="tools/list costs 8,940 tokens (o200k_base)",
             tools=["create_pull_request (612)", "search_issues (548)", "update_issue (531)", "create_issue (497)", "list_issues (462)"],
             fix="Trim repeated schema text, move long examples into docs, or let clients load toolsets on demand."),
        dict(sev="info", rule="QUAL013", title="Description does not say what the tool returns",
             tools=["get_me", "list_tags", "get_tag", "list_branches", "get_file_contents"], more=4,
             fix="End each read tool’s description with what it returns, for example “Returns the file content and its SHA.”"),
        dict(sev="info", rule="QUAL011", title="Tool is missing a title or annotations",
             tools=["fork_repository", "create_branch", "merge_pull_request"], more=3,
             fix="Add a human-readable title and readOnlyHint / destructiveHint annotations."),
    ],
    finding_counts=dict(error=0, warn=3, info=6),
    # 30 daily points, oldest first
    history=[74]*6 + [74, 75, 75, 75, 75, 77, 77, 77, 77, 77, 77, 77, 77, 77, 77, 77, 77, 77, 80, 80, 80, 80, 80, 80],
    changes=[
        ("2026-12-02", "C 77", "B 80", "v0.33.1 → v1.0.0, 6 tools changed"),
        ("2026-11-20", "C 75", "C 77", "v0.32.0 → v0.33.1"),
        ("2026-11-15", "C 74", "C 75", "mcpgrader 0.3.0 regrade"),
    ],
    top_tools=[("create_pull_request", 612), ("search_issues", 548), ("update_issue", 531), ("create_issue", 497), ("list_issues", 462)],
    claude_est=9830,
)
