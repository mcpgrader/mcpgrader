#!/usr/bin/env python3
"""Prototype generator: writes index.html, server.html, about.html, og-template.html.

It exists so the prototype pages are built the way `mcpgrader site` will build them
(data in, escaped HTML out). Each function maps to one template/partial in the Rust
port; see DESIGN.md "Porting notes". Run: python3 src/gen.py (from site-design/).
"""
import math
import os
from datetime import date
from html import escape as e

from data import (BASE, CATEGORIES, DETAIL, ISSUES, LB_REPO, LOGIN_REQUIRED,
                  MCPGRADER_VERSION, REPO, SERVERS, UPDATED, UPDATED_HUMAN)

OUT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TODAY = date(2026, 12, 8)

# --------------------------------------------------------------------------- helpers

def grade_of(score):
    return "A" if score >= 90 else "B" if score >= 80 else "C" if score >= 70 else "D" if score >= 60 else "F"


def fmt_int(n):
    return f"{n:,}"


def fmt_tokens(n):
    if n < 1000:
        return str(n)
    s = f"{n / 1000:.1f}".rstrip("0").rstrip(".")
    return s + "k"


def band(n):
    return "lean" if n <= 1500 else "ok" if n <= 5000 else "heavy" if n <= 20000 else "huge"


BAND_LABEL = {"lean": "lean", "ok": "moderate", "heavy": "heavy", "huge": "very heavy"}


def token_width(n):
    # sqrt scale against 80k so 400 and 70k tokens are both readable. Min 4% so tiny lists still show.
    return max(4, min(100, round(math.sqrt(n / 80000) * 100)))


def human_date(iso):
    d = date.fromisoformat(iso)
    return f"{d.day} {d.strftime('%b')}" + ("" if d.year == TODAY.year else f" {d.year}")


def days_ago(iso):
    return (TODAY - date.fromisoformat(iso)).days


# ---- icons (inline SVG, 24 grid, stroke currentColor) ----
def icon(name, cls="size-4"):
    paths = {
        "copy": '<rect x="9" y="9" width="12" height="12" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h10"/>',
        "check": '<path d="M20 6 9 17l-5-5"/>',
        "search": '<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>',
        "sun": '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>',
        "moon": '<path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z"/>',
        "lock": '<rect x="4" y="11" width="16" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/>',
        "arrow-right": '<path d="M5 12h14M13 6l6 6-6 6"/>',
        "arrow-left": '<path d="M19 12H5M11 18l-6-6 6-6"/>',
        "sort": '<path d="m7 10 5 5 5-5"/>',
        "github": '<path d="M9 19c-4.3 1.4-4.3-2.5-6-3m12 5v-3.5c0-1 .1-1.4-.5-2 2.8-.3 5.5-1.4 5.5-6a4.6 4.6 0 0 0-1.3-3.2 4.2 4.2 0 0 0-.1-3.2s-1.1-.3-3.5 1.3a12.3 12.3 0 0 0-6.2 0C6.5 2.8 5.4 3.1 5.4 3.1a4.2 4.2 0 0 0-.1 3.2A4.6 4.6 0 0 0 4 9.5c0 4.6 2.7 5.7 5.5 6-.6.6-.6 1.2-.5 2V21"/>',
        "refresh": '<path d="M21 12a9 9 0 1 1-2.6-6.4L21 8"/><path d="M21 3v5h-5"/>',
        "flag": '<path d="M4 22V4M4 4h13l-2 4 2 4H4"/>',
        "user": '<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>',
        "file": '<path d="M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z"/><path d="M14 3v6h6"/>',
        "alert": '<path d="M12 9v4M12 17h.01"/><path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z"/>',
        "info": '<circle cx="12" cy="12" r="9"/><path d="M12 16v-4M12 8h.01"/>',
        "x": '<circle cx="12" cy="12" r="9"/><path d="m15 9-6 6M9 9l6 6"/>',
        "external": '<path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/>',
        "terminal": '<path d="m4 17 6-5-6-5M12 19h8"/>',
        "clock": '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
    }
    return (f'<svg class="{cls}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" '
            f'stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{paths[name]}</svg>')


MARK = ('<svg class="{cls}" viewBox="6 6 52 52" aria-hidden="true">'
        '<path fill="#059669" d="M16 6H44L58 20V48A10 10 0 0 1 48 58H16A10 10 0 0 1 6 48V16A10 10 0 0 1 16 6Z"/>'
        '<path fill="#fff" fill-opacity=".45" d="M44 6V16A4 4 0 0 0 48 20H58Z"/>'
        '<path fill="#fff" fill-rule="evenodd" d="M27.5 15H36.5L48 50H39.5L37.2 42H26.8L24.5 50H16ZM28.8 35H35.2L32 24.1Z"/></svg>')

FAVICON = ("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='6 6 52 52'%3E%3Cpath fill='%23059669' "
           "d='M16 6H44L58 20V48A10 10 0 0 1 48 58H16A10 10 0 0 1 6 48V16A10 10 0 0 1 16 6Z'/%3E%3Cpath fill='%23fff' "
           "fill-opacity='.45' d='M44 6V16A4 4 0 0 0 48 20H58Z'/%3E%3Cpath fill='%23fff' fill-rule='evenodd' "
           "d='M27.5 15H36.5L48 50H39.5L37.2 42H26.8L24.5 50H16ZM28.8 35H35.2L32 24.1Z'/%3E%3C/svg%3E")


def grade_badge(g, size=""):
    cls = "grade grade-lg" if size == "lg" else "grade"
    return f'<span class="{cls}" data-grade="{g}" aria-label="Grade {g}"><span aria-hidden="true">{g}</span></span>'


def official_tag():
    return ('<span class="inline-flex items-center gap-1 rounded-full bg-accent-soft px-1.5 py-px text-[11px] font-medium text-accent">'
            + icon("check", "size-3") + 'official</span>')


def copy_button(target_id, label="Copy command"):
    return (f'<button type="button" class="js-only inline-flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-md text-faint '
            f'hover:bg-subtle hover:text-ink" data-copy="{target_id}" aria-label="{label}">'
            f'{icon("copy", "size-4 copy-icon")}{icon("check", "size-4 hidden text-accent done-icon")}</button>')


def cmd(cid, text, wrap=False):
    extra = " cmd-wrap" if wrap else ""
    return f'<div class="cmd{extra}"><code id="{cid}">{e(text)}</code>{copy_button(cid)}</div>'


# --------------------------------------------------------------------------- layout

def head(title, desc, canonical, og_image=None):
    og = og_image or BASE + "og/index.png"
    return f'''<!doctype html>
<html lang="en" class="no-js">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{e(title)}</title>
<meta name="description" content="{e(desc)}">
<link rel="canonical" href="{canonical}">
<meta property="og:type" content="website">
<meta property="og:title" content="{e(title)}">
<meta property="og:description" content="{e(desc)}">
<meta property="og:image" content="{og}">
<meta name="twitter:card" content="summary_large_image">
<meta name="theme-color" content="#f7f8fa" media="(prefers-color-scheme: light)">
<meta name="theme-color" content="#0a0f1a" media="(prefers-color-scheme: dark)">
<link rel="icon" href="{FAVICON}">
<link rel="preload" href="fonts/geist-latin.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="site.css">
<script>document.documentElement.classList.remove("no-js");try{{var t=localStorage.getItem("theme");if(t)document.documentElement.dataset.theme=t}}catch(_){{}}</script>
<script src="site.js" defer></script>
</head>
<body class="min-h-dvh font-sans text-[15px] antialiased">
<a href="#main" class="sr-only focus:not-sr-only focus:fixed focus:left-3 focus:top-3 focus:z-50 focus:rounded-md focus:bg-surface focus:px-3 focus:py-2 focus:text-sm focus:shadow">Skip to content</a>
'''


def header(active):
    def link(href, label, key):
        cur = ' aria-current="page"' if key == active else ""
        return (f'<a href="{href}"{cur} class="rounded-md px-2.5 py-1.5 text-muted hover:bg-subtle hover:text-ink '
                f'aria-[current=page]:text-ink aria-[current=page]:font-medium">{label}</a>')
    return f'''<header class="sticky top-0 z-30 border-b border-line bg-canvas/80 backdrop-blur-md">
  <div class="mx-auto flex h-14 max-w-6xl items-center gap-3 px-4 sm:px-6">
    <a href="index.html" class="flex items-center gap-2 text-[17px] font-semibold tracking-tight" aria-label="mcpgrader leaderboard, home">{MARK.format(cls="size-7")}<span>mcpgrader</span></a>
    <span class="hidden rounded-full border border-line px-2 py-0.5 text-xs text-faint sm:inline">leaderboard</span>
    <nav class="ml-auto flex items-center gap-0.5 text-sm" aria-label="Main">
      <span class="hidden sm:contents">{link("index.html", "Leaderboard", "index")}</span>
      {link("about.html", "Methodology", "about")}
      <a href="{REPO}" class="hidden items-center gap-1.5 rounded-md px-2.5 py-1.5 text-muted hover:bg-subtle hover:text-ink sm:inline-flex">{icon("github")}<span>GitHub</span></a>
      <button type="button" id="theme-toggle" class="js-only ml-1 inline-flex size-8 cursor-pointer items-center justify-center rounded-md border border-line text-muted hover:bg-subtle hover:text-ink" aria-label="Switch colour theme">
        {icon("moon", "size-4 theme-dark-icon")}{icon("sun", "size-4 theme-light-icon hidden")}
      </button>
    </nav>
  </div>
</header>
'''


def footer():
    return f'''<footer class="border-t border-line">
  <div class="mx-auto flex max-w-6xl flex-col gap-6 px-4 py-10 text-sm text-muted sm:px-6 md:flex-row md:items-start md:justify-between">
    <div class="max-w-sm">
      <div class="flex items-center gap-2 font-semibold text-ink">{MARK.format(cls="size-5")} mcpgrader</div>
      <p class="mt-2 text-faint">Grades are heuristics from what a server advertises. They are not a security audit, and a finding says &ldquo;suspicious&rdquo;, never &ldquo;malicious&rdquo;.</p>
    </div>
    <nav aria-label="Footer" class="grid grid-cols-2 gap-x-10 gap-y-2 sm:grid-cols-3">
      <a class="hover:text-ink" href="about.html">Methodology</a>
      <a class="hover:text-ink" href="about.html#policy">Maintainer policy</a>
      <a class="hover:text-ink" href="{REPO}/blob/main/docs/calibration.md">Calibration</a>
      <a class="hover:text-ink" href="{LB_REPO}">Leaderboard repo</a>
      <a class="hover:text-ink" href="data/index.json">index.json</a>
      <a class="hover:text-ink" href="{REPO}">mcpgrader on GitHub</a>
    </nav>
  </div>
  <div class="mx-auto max-w-6xl px-4 pb-8 text-xs text-faint sm:px-6">Generated {UPDATED_HUMAN} by mcpgrader {MCPGRADER_VERSION} &middot; rubric v2 &middot; Prototype with sample data.</div>
</footer>
</body>
</html>
'''


# --------------------------------------------------------------------------- index

def distribution(servers):
    counts = {g: 0 for g in "ABCDF"}
    for s in servers:
        counts[s["grade"]] += 1
    total = len(servers)
    seg = []
    for g in "ABCDF":
        if counts[g]:
            pct = counts[g] / total * 100
            seg.append(f'<span data-grade="{g}" class="flex items-center justify-center bg-(--g-solid) text-[11px] font-semibold text-(--g-on)" style="width:{pct:.2f}%">{g}</span>')
    labels = {"A": "90 and up", "B": "80 to 89", "C": "70 to 79", "D": "60 to 69", "F": "below 60"}
    rows = []
    for g in "ABCDF":
        pct = round(counts[g] / total * 100)
        rows.append(f'''<li class="flex items-center gap-3">
          {grade_badge(g)}
          <span class="flex-1 text-sm text-muted">{labels[g]}</span>
          <span class="w-24"><span class="meter" data-grade="{g}"><span style="width:{max(pct, 2)}%"></span></span></span>
          <span class="w-14 text-right text-sm tabular-nums"><strong class="font-semibold">{counts[g]}</strong> <span class="text-faint">{pct}%</span></span>
        </li>''')
    scores = sorted(s["score"] for s in servers)
    toks = sorted(s["tokens"] for s in servers)
    median = scores[len(scores) // 2]
    med_tok = toks[len(toks) // 2]
    return f'''<div class="rounded-(--radius-card) border border-line bg-surface p-5 shadow-[0_1px_0_0_var(--color-line),0_12px_32px_-16px_rgb(11_18_32/0.18)] sm:p-6">
      <div class="flex items-baseline justify-between gap-4">
        <h2 class="text-sm font-semibold">Grade distribution</h2>
        <span class="text-xs text-faint">{total} graded &middot; {len(LOGIN_REQUIRED)} need login</span>
      </div>
      <div class="mt-4 flex h-7 overflow-hidden rounded-md" aria-hidden="true">{''.join(seg)}</div>
      <ul class="mt-5 space-y-2.5" aria-label="Servers per grade">{''.join(rows)}</ul>
      <dl class="mt-5 grid grid-cols-3 gap-3 border-t border-line pt-4 text-center">
        <div><dt class="text-xs text-faint">Median score</dt><dd class="mt-0.5 text-lg font-semibold tabular-nums">{median}</dd></div>
        <div><dt class="text-xs text-faint">Median tokens</dt><dd class="mt-0.5 text-lg font-semibold tabular-nums">{fmt_tokens(med_tok)}</dd></div>
        <div><dt class="text-xs text-faint">Calibrated on</dt><dd class="mt-0.5 text-lg font-semibold tabular-nums">47</dd></div>
      </dl>
    </div>'''


def table_row(rank, s):
    cat = CATEGORIES[s["cat"]]
    w = token_width(s["tokens"])
    b = band(s["tokens"])
    if s["checked"] == "today":
        checked = f'<time datetime="{UPDATED}" title="{UPDATED_HUMAN}">today</time>'
    else:
        n = days_ago(s["checked"])
        checked = (f'<span class="inline-flex items-center gap-1 text-warn" title="Last check failed. Showing the last good result.">'
                   f'{icon("alert", "size-3.5")}<time datetime="{s["checked"]}">{n}d ago</time>'
                   f'<span class="sr-only">, last successful check</span></span>')
    changed = f'<time datetime="{s["changed"]}">{human_date(s["changed"])}</time>'
    off = official_tag() if s["official"] else '<span class="rounded-full border border-line px-1.5 py-px text-[11px] text-faint">community</span>'
    search = f'{s["name"]} {s["vendor"]} {cat} {s["id"]}'.lower()
    return f'''<tr class="group border-t border-line hover:bg-subtle/60" data-cat="{s["cat"]}" data-official="{str(s["official"]).lower()}" data-search="{e(search)}"
        data-rank="{rank}" data-score="{s["score"]}" data-name="{e(s["name"].lower())}" data-tools="{s["tools"]}" data-tokens="{s["tokens"]}" data-changed="{s["changed"]}">
      <td class="py-3 pl-4 pr-1 text-right text-xs tabular-nums text-faint sm:pl-5">{rank}</td>
      <td class="px-2 py-3">{grade_badge(s["grade"])}</td>
      <td class="min-w-0 px-2 py-3">
        <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
          <a href="server.html" class="font-medium text-ink decoration-line-strong underline-offset-4 hover:underline">{e(s["name"])}</a>
          {off}
        </div>
        <div class="mt-0.5 text-xs text-faint">{e(s["vendor"])}<span class="md:hidden"> &middot; {fmt_tokens(s["tokens"])} tok</span></div>
      </td>
      <td class="hidden px-2 py-3 text-sm text-muted lg:table-cell">{cat}</td>
      <td class="px-2 py-3 text-right">
        <span class="text-base font-semibold tabular-nums">{s["score"]}</span>
      </td>
      <td class="hidden px-2 py-3 text-right text-sm tabular-nums text-muted md:table-cell">{s["tools"]}</td>
      <td class="hidden px-2 py-3 md:table-cell">
        <div class="flex items-center justify-end gap-2" title="{fmt_int(s["tokens"])} tokens (o200k_base), {BAND_LABEL[b]}">
          <span class="text-sm tabular-nums text-muted">{fmt_tokens(s["tokens"])}</span>
          <span class="meter w-16" aria-hidden="true"><span data-band="{b}" style="width:{w}%"></span></span>
        </div>
      </td>
      <td class="hidden px-2 py-3 font-mono text-xs text-muted lg:table-cell">{e(s["version"])}</td>
      <td class="hidden px-2 py-3 text-sm text-muted xl:table-cell">{checked}</td>
      <td class="hidden py-3 pl-2 pr-4 text-sm text-muted sm:pr-5 lg:table-cell">{changed}</td>
    </tr>'''


def th(label, key=None, cls="", align="left", sorted_dir=None):
    a = "text-right" if align == "right" else "text-left"
    sort = f' aria-sort="{sorted_dir}"' if sorted_dir else ""
    inner = label
    if key:
        just = " justify-end w-full" if align == "right" else ""
        inner = f'<button type="button" class="sort-btn{just}" data-sort="{key}">{label}{icon("sort", "size-3.5")}</button>'
    return f'<th scope="col" class="px-2 py-2.5 text-xs font-medium uppercase tracking-wide text-faint {a} {cls}"{sort}>{inner}</th>'


def index_page():
    servers = SERVERS
    cats = {}
    for s in servers:
        cats[s["cat"]] = cats.get(s["cat"], 0) + 1
    chip = ('<button type="button" class="shrink-0 cursor-pointer rounded-full border border-line bg-surface px-3 py-1 text-sm text-muted '
            'hover:border-line-strong hover:text-ink aria-pressed:border-ink aria-pressed:bg-ink aria-pressed:text-canvas" ')
    chips = [chip + f'data-filter-cat="" aria-pressed="true">All <span class="opacity-60 tabular-nums">{len(servers)}</span></button>']
    for k, n in sorted(cats.items(), key=lambda kv: (-kv[1], CATEGORIES[kv[0]])):
        chips.append(chip + f'data-filter-cat="{k}" aria-pressed="false">{CATEGORIES[k]} <span class="opacity-60 tabular-nums">{n}</span></button>')
    rows = "\n".join(table_row(i + 1, s) for i, s in enumerate(servers))

    login_cards = []
    for s in LOGIN_REQUIRED:
        login_cards.append(f'''<li class="flex items-start gap-3 rounded-xl border border-dashed border-line-strong bg-surface p-4">
          <span class="grid size-8 shrink-0 place-items-center rounded-lg bg-subtle text-faint">{icon("lock")}</span>
          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-baseline gap-x-2"><span class="font-medium">{e(s["name"])}</span><span class="text-xs text-faint">{e(s["vendor"])}</span></div>
            <div class="mt-0.5 text-xs text-faint">{CATEGORIES[s["cat"]]} &middot; remote &middot; OAuth only &middot; <span class="font-medium">unranked</span></div>
            <a class="mt-2 inline-flex items-center gap-1 text-sm font-medium text-accent hover:underline underline-offset-4" href="{ISSUES}?template=snapshot.yml&amp;server={s["id"]}">Submit a snapshot {icon("arrow-right", "size-3.5")}</a>
          </div>
        </li>''')

    body = f'''{head("MCP server leaderboard · mcpgrader", "Report cards for popular MCP servers: spec conformance, tool-description quality, security heuristics and token cost, graded A to F and re-checked daily.", BASE)}
{header("index")}
<main id="main">
  <section class="relative overflow-hidden border-b border-line">
    <div class="glow pointer-events-none absolute inset-0" aria-hidden="true"></div>
    <div class="hero-grid pointer-events-none absolute inset-0" aria-hidden="true"></div>
    <div class="relative mx-auto grid max-w-6xl grid-cols-[minmax(0,1fr)] items-center gap-10 px-4 py-12 sm:px-6 sm:py-16 lg:grid-cols-[1.1fr_1fr] lg:gap-14 lg:py-20">
      <div class="min-w-0">
        <p class="inline-flex items-center gap-2 rounded-full border border-line bg-surface px-3 py-1 text-xs text-muted">
          <span class="live-dot size-1.5 rounded-full bg-accent-solid"></span>Re-checked daily &middot; {len(servers) + len(LOGIN_REQUIRED)} servers tracked
        </p>
        <h1 class="mt-5 text-4xl font-semibold tracking-[-0.035em] text-balance sm:text-5xl lg:text-[3.5rem] lg:leading-[1.05]">Report cards for MCP&nbsp;servers</h1>
        <p class="mt-4 max-w-xl text-lg text-pretty text-muted">Spec conformance, tool-description quality, security heuristics and token cost. Graded A to F with rubric v2, every finding with a fix.</p>
        <div class="mt-7 max-w-xl">
          <p class="mb-2 text-xs font-medium text-faint">Grade your own server</p>
          {cmd("cmd-install", "npx -y mcpgrader -- npx -y @your/mcp-server")}
          <p class="mt-2 text-xs text-faint">or <code class="code">cargo install mcpgrader</code> &middot; works on stdio and HTTP servers</p>
        </div>
        <p class="mt-7 flex items-center gap-2 text-sm text-faint">{icon("clock", "size-4")}Last updated <time datetime="{UPDATED}" class="font-medium text-muted">{UPDATED_HUMAN}</time></p>
      </div>
      {distribution(servers)}
    </div>
  </section>

  <section id="leaderboard" class="mx-auto max-w-6xl px-4 py-10 sm:px-6 sm:py-14" aria-labelledby="lb-title">
    <div class="flex flex-wrap items-end justify-between gap-4">
      <div>
        <h2 id="lb-title" class="text-2xl font-semibold tracking-tight">Leaderboard</h2>
        <p class="mt-1 text-sm text-muted"><span id="lb-count">{len(servers)} servers</span>, ranked by score. Open a server for its full report card.</p>
      </div>
      <div class="js-only flex w-full items-center gap-2 sm:w-auto">
        <label class="relative flex-1 sm:w-72 sm:flex-none">
          <span class="sr-only">Search servers</span>
          <span class="pointer-events-none absolute inset-y-0 left-3 flex items-center text-faint">{icon("search")}</span>
          <input id="lb-search" type="search" autocomplete="off" spellcheck="false" placeholder="Search servers or vendors"
            class="h-10 w-full rounded-lg border border-line-strong bg-surface pl-9 pr-10 text-sm placeholder:text-faint focus:border-accent-solid focus:outline-none">
          <kbd class="pointer-events-none absolute inset-y-0 right-2 my-auto hidden h-5 items-center rounded border border-line px-1.5 font-mono text-[11px] text-faint sm:flex">/</kbd>
        </label>
        <button type="button" data-filter-official aria-pressed="false" class="h-10 shrink-0 cursor-pointer rounded-lg border border-line-strong bg-surface px-3 text-sm text-muted hover:text-ink aria-pressed:border-accent-solid aria-pressed:bg-accent-soft aria-pressed:text-accent">Official only</button>
      </div>
    </div>
    <div class="js-only -mx-4 mt-5 flex gap-2 overflow-x-auto px-4 pb-1 [scrollbar-width:none] sm:mx-0 sm:flex-wrap sm:px-0" role="group" aria-label="Filter by category">
      {"".join(chips)}
    </div>

    <div class="mt-5 overflow-x-auto rounded-(--radius-card) border border-line bg-surface">
      <table id="lb-table" class="w-full border-collapse text-left">
        <caption class="sr-only">MCP servers ranked by mcpgrader score. Column headers sort the table.</caption>
        <thead class="bg-subtle/50">
          <tr>
            <th scope="col" class="w-10 py-2.5 pl-4 pr-1 text-right text-xs font-medium text-faint sm:pl-5"><span class="sr-only">Rank</span>#</th>
            <th scope="col" class="w-12 px-2 py-2.5 text-left text-xs font-medium uppercase tracking-wide text-faint">Grade</th>
            {th("Server", "name")}
            {th("Category", None, "hidden lg:table-cell")}
            {th("Score", "score", "w-16", "right", "descending")}
            {th("Tools", "tools", "hidden md:table-cell w-16", "right")}
            {th("Token cost", "tokens", "hidden md:table-cell w-36", "right")}
            {th("Version", None, "hidden lg:table-cell")}
            {th("Checked", None, "hidden xl:table-cell")}
            {th("Changed", "changed", "hidden lg:table-cell pr-4 sm:pr-5")}
          </tr>
        </thead>
        <tbody>
{rows}
        </tbody>
      </table>
      <p id="lb-empty" class="hidden border-t border-line px-5 py-10 text-center text-sm text-muted">No servers match. <button type="button" data-reset class="cursor-pointer font-medium text-accent underline underline-offset-4">Clear filters</button></p>
    </div>
    <p class="mt-3 text-xs text-faint">Token cost is the <code class="code">tools/list</code> array in o200k_base tokens: what a client puts in the model&rsquo;s context before any work. Bar scale is square-root. <a class="text-accent hover:underline" href="about.html#tokens">Token bands</a></p>
  </section>

  <section id="requires-login" class="border-t border-line bg-subtle/40" aria-labelledby="login-title">
    <div class="mx-auto max-w-6xl px-4 py-12 sm:px-6 sm:py-14">
      <div class="grid gap-8 lg:grid-cols-[1fr_1.6fr]">
        <div>
          <p class="inline-flex items-center gap-1.5 text-xs font-medium uppercase tracking-wide text-faint">{icon("lock", "size-3.5")} Unranked</p>
          <h2 id="login-title" class="mt-2 text-2xl font-semibold tracking-tight">Requires login: submit a snapshot</h2>
          <p class="mt-3 text-sm text-muted">These servers only accept an OAuth sign-in, so the daily run cannot grade them without credentials. They stay here, unranked, until someone with access submits a snapshot. A snapshot holds the tool definitions only: no tokens, no data.</p>
          <div class="mt-5">
            <p class="mb-2 text-xs font-medium text-faint">Log in once with mcp-remote, then:</p>
            {cmd("cmd-snapshot", "mcpgrader snapshot --out linear.json -- npx -y mcp-remote https://mcp.linear.app/mcp", wrap=True)}
          </div>
        </div>
        <ul class="grid content-start gap-3 sm:grid-cols-2">
          {"".join(login_cards)}
        </ul>
      </div>
    </div>
  </section>
</main>
{footer()}'''
    return body


# --------------------------------------------------------------------------- server

def sparkline(points):
    w, h, pad = 320, 96, 6
    lo, hi = min(points) - 8, max(points) + 6
    n = len(points)

    def xy(i, v):
        x = pad + (w - 2 * pad) * i / (n - 1)
        y = pad + (h - 2 * pad) * (hi - v) / (hi - lo)
        return x, y
    pts = [xy(i, v) for i, v in enumerate(points)]
    line = " ".join(f"{x:.1f},{y:.1f}" for x, y in pts)
    area = f"M{pts[0][0]:.1f},{h - pad} L" + " L".join(f"{x:.1f},{y:.1f}" for x, y in pts) + f" L{pts[-1][0]:.1f},{h - pad} Z"
    guides = []
    for v, g in ((90, "A"), (80, "B"), (70, "C"), (60, "D")):
        if not lo < v < hi:
            continue
        _, y = xy(0, v)
        guides.append(f'<line x1="{pad}" x2="{w - pad}" y1="{y:.1f}" y2="{y:.1f}" stroke="var(--color-line)" stroke-dasharray="3 4"/>'
                      f'<text x="{pad}" y="{y - 4:.1f}" text-anchor="start" font-size="10" fill="var(--color-faint)">{g} {v}</text>')
    dots = []
    for i in range(1, n):
        if grade_of(points[i]) != grade_of(points[i - 1]):
            x, y = pts[i]
            dots.append(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="3.5" fill="var(--color-surface)" stroke="var(--color-accent-solid)" stroke-width="2"/>')
    lx, ly = pts[-1]
    return f'''<svg viewBox="0 0 {w} {h}" class="h-auto w-full" role="img" aria-label="Score over the last {n} days: from {points[0]} to {points[-1]}">
      <defs><linearGradient id="spark-fill" x1="0" x2="0" y1="0" y2="1"><stop offset="0" style="stop-color:var(--color-accent-solid);stop-opacity:.22"/><stop offset="1" style="stop-color:var(--color-accent-solid);stop-opacity:0"/></linearGradient></defs>
      {"".join(guides)}
      <path d="{area}" fill="url(#spark-fill)"/>
      <polyline points="{line}" fill="none" stroke="var(--color-accent-solid)" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"/>
      {"".join(dots)}
      <circle cx="{lx:.1f}" cy="{ly:.1f}" r="4" fill="var(--color-accent-solid)"/>
    </svg>'''


def sev_pill(sev):
    m = {"error": ("x", "F", "Error"), "warn": ("alert", "D", "Warning"), "info": ("info", None, "Info")}
    ic, g, label = m[sev]
    if g:
        return (f'<span data-grade="{g}" class="inline-flex items-center gap-1 rounded-md bg-(--g-soft) px-1.5 py-0.5 text-xs font-medium text-(--g)">'
                f'{icon(ic, "size-3.5")}{label}</span>')
    return (f'<span class="inline-flex items-center gap-1 rounded-md bg-subtle px-1.5 py-0.5 text-xs font-medium text-muted">'
            f'{icon(ic, "size-3.5")}{label}</span>')


def server_page():
    s = next(x for x in SERVERS if x["id"] == "github")
    d = DETAIL
    cat_bars = []
    for name, score, weight, what in d["categories"]:
        g = grade_of(score)
        cat_bars.append(f'''<li>
          <div class="flex items-baseline justify-between gap-3 text-sm">
            <span class="font-medium">{name} <span class="text-xs font-normal text-faint">{weight}</span></span>
            <span class="tabular-nums"><span class="font-semibold">{score}</span><span class="text-faint"> /100</span> <span data-grade="{g}" class="ml-1 text-xs font-semibold text-(--g)">{g}</span></span>
          </div>
          <span class="meter meter-lg mt-1.5" data-grade="{g}" aria-hidden="true"><span style="width:{score}%"></span></span>
          <p class="mt-1 text-xs text-faint">{what}</p>
        </li>''')

    why = []
    for cat, score, rule, text, delta in d["why_not_a"]:
        why.append(f'''<li class="flex items-start gap-3 py-3">
          <span class="mt-0.5 w-20 shrink-0 text-xs font-medium text-faint sm:w-24">{cat} <span class="tabular-nums text-muted">{score}</span></span>
          <span class="min-w-0 flex-1 text-sm [overflow-wrap:anywhere]"><code class="code">{rule}</code> {e(text)}</span>
          <span class="shrink-0 font-mono text-sm tabular-nums text-(--g)" data-grade="D">{delta}</span>
        </li>''')

    findings = []
    for i, f in enumerate(d["findings"]):
        tools = "".join(f'<li><code class="code text-xs">{e(t)}</code></li>' for t in f["tools"])
        if f.get("more"):
            tools += f'<li class="text-xs text-faint">+{f["more"]} more</li>'
        opened = " open" if i < 3 else ""
        findings.append(f'''<details class="group border-t border-line first:border-t-0"{opened}>
          <summary class="flex cursor-pointer list-none items-center gap-3 px-5 py-3.5 hover:bg-subtle/50 [&::-webkit-details-marker]:hidden">
            {sev_pill(f["sev"])}
            <a href="about.html#rules" class="font-mono text-xs font-medium text-accent hover:underline">{f["rule"]}</a>
            <span class="min-w-0 flex-1 text-sm font-medium">{e(f["title"])}</span>
            <span class="text-faint transition-transform group-open:rotate-180">{icon("sort", "size-4")}</span>
          </summary>
          <div class="space-y-3 px-5 pb-4 pl-5 sm:pl-[6.75rem]">
            <div><h4 class="text-xs font-medium text-faint">Tools</h4><ul class="mt-1.5 flex flex-wrap gap-1.5">{tools}</ul></div>
            <div><h4 class="text-xs font-medium text-faint">Fix</h4><p class="mt-1 text-sm text-muted">{e(f["fix"])}</p></div>
          </div>
        </details>''')

    changes = "".join(f'''<li class="flex items-start gap-3 py-2 text-sm">
          <time class="w-14 shrink-0 text-xs text-faint" datetime="{c[0]}">{human_date(c[0])}</time>
          <span class="flex-1"><span class="tabular-nums text-muted">{c[1]}</span> <span class="text-faint">&rarr;</span> <span class="font-medium tabular-nums">{c[2]}</span><span class="block text-xs text-faint">{e(c[3])}</span></span>
        </li>''' for c in d["changes"])

    max_t = d["top_tools"][0][1]
    top_tools = "".join(f'''<li class="grid grid-cols-[1fr_auto] items-center gap-x-3 gap-y-1 text-sm">
          <code class="truncate font-mono text-xs">{t}</code><span class="text-xs tabular-nums text-muted">{n}</span>
          <span class="meter col-span-2" aria-hidden="true"><span data-band="heavy" style="width:{round(n / max_t * 100)}%"></span></span>
        </li>''' for t, n in d["top_tools"])

    # Token band ruler
    bands = [("1.5k", 1500, "lean"), ("5k", 5000, "ok"), ("10k", 10000, "heavy"), ("20k", 20000, "heavy"), ("", 30000, "huge")]
    ruler, prev = [], 0
    for label, hi, b in bands:
        ruler.append(f'<span data-band="{b}" class="h-full bg-(--band) opacity-80" style="flex:{hi - prev}"></span>')
        prev = hi
    pos = s["tokens"] / 30000 * 100

    reproduce = f"npx -y mcpgrader@{MCPGRADER_VERSION} -- docker run -i --rm -e GITHUB_PERSONAL_ACCESS_TOKEN=mcpgrader-no-credentials {d['package']}:v{s['version']}"

    def action(href, ic, title, sub):
        return f'''<a href="{href}" class="group flex items-start gap-3 rounded-lg p-2.5 -mx-2.5 hover:bg-subtle">
          <span class="grid size-8 shrink-0 place-items-center rounded-lg border border-line bg-surface text-muted group-hover:text-accent">{icon(ic)}</span>
          <span><span class="block text-sm font-medium">{title}</span><span class="block text-xs text-faint">{sub}</span></span>
        </a>'''

    card = "rounded-(--radius-card) border border-line bg-surface"
    body = f'''{head(f"{s['name']} MCP server: {s['grade']} ({s['score']}) · mcpgrader", f"{s['name']} MCP server report card: grade {s['grade']}, score {s['score']}/100. Findings, fixes and grade history, re-checked daily.", BASE + "servers/github.html", BASE + "og/github.png")}
{header("server")}
<main id="main" class="mx-auto max-w-6xl px-4 pb-16 pt-6 sm:px-6">
  <nav aria-label="Breadcrumb" class="text-sm">
    <ol class="flex items-center gap-1.5 text-faint">
      <li><a href="index.html" class="inline-flex items-center gap-1 hover:text-ink">{icon("arrow-left", "size-3.5")} Leaderboard</a></li>
      <li aria-hidden="true">/</li>
      <li>{CATEGORIES[s["cat"]]}</li>
      <li aria-hidden="true">/</li>
      <li aria-current="page" class="text-muted">{e(s["name"])}</li>
    </ol>
  </nav>

  <section class="relative mt-4 overflow-hidden {card}" aria-labelledby="server-title">
    <div class="glow pointer-events-none absolute inset-0" aria-hidden="true"></div>
    <div class="relative grid gap-8 p-5 sm:p-8 lg:grid-cols-[auto_1fr_minmax(0,22rem)] lg:items-center lg:gap-10">
      <div class="flex items-center gap-5 lg:flex-col lg:items-center lg:gap-3">
        <div class="grade-tile size-24 rounded-2xl text-6xl sm:size-28 sm:text-7xl" data-grade="{s["grade"]}" role="img" aria-label="Grade {s["grade"]}"><span aria-hidden="true">{s["grade"]}</span></div>
        <div class="lg:text-center"><div class="text-3xl font-semibold tabular-nums tracking-tight">{s["score"]}<span class="text-base font-normal text-faint"> / 100</span></div><div class="text-xs text-faint">rubric v2</div></div>
      </div>
      <div class="min-w-0">
        <div class="flex flex-wrap items-center gap-2">
          <h1 id="server-title" class="text-3xl font-semibold tracking-tight sm:text-4xl">{e(s["name"])}</h1>
          {official_tag()}
        </div>
        <p class="mt-1 text-muted">by {e(s["vendor"])} &middot; <a class="text-accent hover:underline underline-offset-4" href="https://{d["repo"]}">{d["repo"]}</a></p>
        <dl class="mt-5 grid grid-cols-2 gap-x-6 gap-y-3 text-sm sm:grid-cols-4">
          <div><dt class="text-xs text-faint">Version</dt><dd class="mt-0.5 font-mono text-[13px]">{s["version"]}</dd></div>
          <div><dt class="text-xs text-faint">Last checked</dt><dd class="mt-0.5"><time datetime="{UPDATED}">Today, 06:09</time></dd></div>
          <div><dt class="text-xs text-faint">Last changed</dt><dd class="mt-0.5"><time datetime="{s["changed"]}">{human_date(s["changed"])}</time></dd></div>
          <div><dt class="text-xs text-faint">Transport</dt><dd class="mt-0.5">{s["transport"]}</dd></div>
          <div><dt class="text-xs text-faint">Tools</dt><dd class="mt-0.5 tabular-nums">{s["tools"]}</dd></div>
          <div><dt class="text-xs text-faint">Token cost</dt><dd class="mt-0.5 tabular-nums">{fmt_int(s["tokens"])}</dd></div>
          <div><dt class="text-xs text-faint">Rank</dt><dd class="mt-0.5 tabular-nums">8 of {len(SERVERS)}</dd></div>
          <div><dt class="text-xs text-faint">Cap</dt><dd class="mt-0.5 text-muted">none</dd></div>
        </dl>
      </div>
      <ul class="space-y-4 lg:border-l lg:border-line lg:pl-10" aria-label="Category scores">
        {"".join(cat_bars)}
      </ul>
    </div>
  </section>

  <div class="mt-6 grid grid-cols-[minmax(0,1fr)] gap-6 lg:grid-cols-[minmax(0,1fr)_22rem]">
    <div class="min-w-0 space-y-6">
      <section class="{card} p-5 sm:p-6" aria-labelledby="why-title">
        <div class="flex items-baseline justify-between gap-3">
          <h2 id="why-title" class="text-lg font-semibold tracking-tight">Why not A</h2>
          <span class="text-xs text-faint">Biggest point costs</span>
        </div>
        <ol class="mt-2 divide-y divide-line">{"".join(why)}</ol>
      </section>

      <section class="{card} overflow-hidden" aria-labelledby="findings-title">
        <div class="flex flex-wrap items-baseline justify-between gap-3 px-5 pb-3 pt-5 sm:px-6">
          <h2 id="findings-title" class="text-lg font-semibold tracking-tight">Top findings</h2>
          <p class="text-xs text-faint"><span class="tabular-nums">{d["finding_counts"]["error"]}</span> errors &middot; <span class="tabular-nums">{d["finding_counts"]["warn"]}</span> warnings &middot; <span class="tabular-nums">{d["finding_counts"]["info"]}</span> info</p>
        </div>
        <div class="border-t border-line">{"".join(findings)}</div>
        <div class="flex flex-wrap gap-x-5 gap-y-2 border-t border-line px-5 py-3 text-sm sm:px-6">
          <a class="inline-flex items-center gap-1.5 text-accent hover:underline underline-offset-4" href="servers/github/report.json">{icon("file", "size-3.5")} report.json</a>
          <a class="inline-flex items-center gap-1.5 text-accent hover:underline underline-offset-4" href="servers/github/report.md">{icon("file", "size-3.5")} report.md</a>
        </div>
      </section>

      <section class="{card} p-5 sm:p-6" aria-labelledby="repro-title">
        <h2 id="repro-title" class="flex items-center gap-2 text-lg font-semibold tracking-tight">{icon("terminal", "size-5 text-faint")} Reproduce</h2>
        <p class="mt-1 text-sm text-muted">Same binary, same server version. No credentials: tools are listed, never called.</p>
        <div class="mt-4">{cmd("cmd-repro", reproduce, wrap=True)}</div>
      </section>
    </div>

    <aside class="space-y-6">
      <section class="{card} p-5" aria-labelledby="hist-title">
        <div class="flex items-baseline justify-between"><h2 id="hist-title" class="font-semibold">Grade history</h2><span class="text-xs text-faint">30 days</span></div>
        <div class="mt-3">{sparkline(d["history"])}</div>
        <ol class="mt-2 divide-y divide-line border-t border-line">{changes}</ol>
      </section>

      <section class="{card} p-5" aria-labelledby="tok-title">
        <div class="flex items-baseline justify-between"><h2 id="tok-title" class="font-semibold">Token cost</h2><a href="about.html#tokens" class="text-xs text-accent hover:underline">bands</a></div>
        <p class="mt-2 text-2xl font-semibold tabular-nums tracking-tight">{fmt_int(s["tokens"])} <span class="text-sm font-normal text-faint">o200k tokens</span></p>
        <p class="text-xs text-faint">&asymp; {fmt_int(d["claude_est"])} Claude (est.) &middot; {round(s["tokens"] / s["tools"])} per tool</p>
        <div class="relative mt-4" aria-hidden="true">
          <div class="flex h-2 gap-0.5 overflow-hidden rounded-full">{"".join(ruler)}</div>
          <span class="absolute -top-1 h-4 w-0.5 rounded bg-ink" style="left:{pos:.1f}%"></span>
          <div class="relative mt-1.5 h-3 text-[10px] tabular-nums text-faint"><span class="absolute left-0">0</span><span class="absolute -translate-x-1/2" style="left:16.7%">5k</span><span class="absolute -translate-x-1/2" style="left:33.3%">10k</span><span class="absolute -translate-x-1/2" style="left:66.7%">20k</span><span class="absolute right-0">30k+</span></div>
        </div>
        <h3 class="mt-5 text-xs font-medium text-faint">Most expensive tools</h3>
        <ul class="mt-2 space-y-2.5">{top_tools}</ul>
      </section>

      <section class="{card} p-5" aria-labelledby="maint-title">
        <h2 id="maint-title" class="font-semibold">Something wrong?</h2>
        <p class="mt-1 text-xs text-faint">Maintainers get a reply within 7 days.</p>
        <div class="mt-3 space-y-1">
          {action(f"{ISSUES}?template=regrade.yml&amp;server=github", "refresh", "Request a re-grade", "After a release, or if the check looks stale")}
          {action(f"{ISSUES}?template=false-positive.yml&amp;server=github", "flag", "Dispute a finding", "Tell us which rule misfired and why")}
          {action(f"{ISSUES}?template=maintainer.yml&amp;server=github", "user", "I maintain this", "Claim the listing, fix details or opt out")}
        </div>
      </section>
    </aside>
  </div>
</main>
{footer()}'''
    return body


# --------------------------------------------------------------------------- about

def about_page():
    cats = [
        ("Security", "30%", "SEC", "Hidden instructions, suspicious Unicode, control characters, tool shadowing, exfiltration hints, command-like parameters, plain HTTP, rug pulls."),
        ("Quality", "30%", "QUAL", "Descriptions, parameters, naming and annotations. Share-based: a problem on every tool costs far more than one on a single tool."),
        ("Performance", "25%", "PERF", "A band on the tools/list token count, minus points for heavy tools and slow responses."),
        ("Spec", "15%", "SPEC, MIG", "Tool names and input/output schemas. MIG findings count only for servers that claim 2026-07-28."),
    ]
    cat_cards = "".join(f'''<li class="rounded-xl border border-line bg-surface p-4">
        <div class="flex items-baseline justify-between"><h3 class="font-semibold">{n}</h3><span class="text-2xl font-semibold tabular-nums tracking-tight text-accent">{w}</span></div>
        <p class="mt-1 font-mono text-xs text-faint">{g} rules</p>
        <p class="mt-2 text-sm text-muted">{t}</p>
      </li>''' for n, w, g, t in cats)

    letters = [("A", "90 and up"), ("B", "80 to 89"), ("C", "70 to 79"), ("D", "60 to 69"), ("F", "below 60")]
    letter_row = "".join(f'<li class="flex items-center gap-2.5 rounded-lg border border-line bg-surface px-3 py-2">{grade_badge(g)}<span class="text-sm text-muted">{r}</span></li>' for g, r in letters)

    bands = [("up to 1,500", 100, "lean"), ("up to 3,000", 94, "ok"), ("up to 5,000", 86, "ok"), ("up to 10,000", 72, "heavy"), ("up to 20,000", 52, "heavy"), ("over 20,000", 30, "huge")]
    band_rows = "".join(f'''<tr class="border-t border-line">
        <td class="py-2.5 pr-4 text-sm tabular-nums">{r}</td>
        <td class="py-2.5 pr-4"><span class="meter w-32" aria-hidden="true"><span data-band="{b}" style="width:{p}%"></span></span></td>
        <td class="py-2.5 text-right text-sm font-semibold tabular-nums">{p}</td>
      </tr>''' for r, p, b in bands)

    toc = [("how", "How grading works"), ("letters", "Letters and caps"), ("tokens", "Token cost"), ("calibration", "Calibration"), ("daily", "The daily run"), ("policy", "Maintainer policy")]
    toc_html = "".join(f'<li><a href="#{a}" class="block rounded-md px-2 py-1 text-muted hover:bg-subtle hover:text-ink">{t}</a></li>' for a, t in toc)

    h2 = "scroll-mt-20 text-2xl font-semibold tracking-tight"
    body = f'''{head("Methodology · mcpgrader leaderboard", "How mcpgrader grades MCP servers: rubric v2 weights, caps, token bands, calibration on 47 real servers, and the maintainer policy.", BASE + "about.html")}
{header("about")}
<main id="main" class="mx-auto max-w-6xl px-4 pb-20 pt-10 sm:px-6 sm:pt-14">
  <div class="max-w-2xl">
    <p class="text-sm font-medium text-accent">Methodology</p>
    <h1 class="mt-2 text-4xl font-semibold tracking-[-0.03em] text-balance sm:text-5xl">How the grades work</h1>
    <p class="mt-4 text-lg text-muted text-pretty">mcpgrader connects to a server, lists what it advertises, and scores that against rubric v2. It never calls a tool. Every number on this site can be reproduced with one command.</p>
  </div>

  <div class="mt-12 grid gap-12 lg:grid-cols-[12rem_minmax(0,1fr)]">
    <nav aria-label="On this page" class="hidden lg:block">
      <ul class="sticky top-20 space-y-0.5 text-sm">{toc_html}</ul>
    </nav>

    <div class="prose min-w-0 max-w-3xl space-y-16">
      <section id="how" aria-labelledby="how-h">
        <h2 id="how-h" class="{h2}">How grading works</h2>
        <p class="mt-3">The overall score is a weighted mean of four categories, rounded. Each finding names a rule, the tools it affects, and a fix.</p>
        <ul class="mt-6 grid gap-3 sm:grid-cols-2">{cat_cards}</ul>
        <div class="mt-6 rounded-xl border border-line bg-subtle/60 px-4 py-3 font-mono text-[13px] text-ink">score = 0.30&thinsp;&times;&thinsp;Security + 0.30&thinsp;&times;&thinsp;Quality + 0.25&thinsp;&times;&thinsp;Performance + 0.15&thinsp;&times;&thinsp;Spec</div>
      </section>

      <section id="letters" aria-labelledby="letters-h">
        <h2 id="letters-h" class="{h2}">Letters and caps</h2>
        <ul class="mt-5 grid grid-cols-2 gap-2 sm:grid-cols-5">{letter_row}</ul>
        <p class="mt-6">Caps stop a high average from hiding a serious problem. The cap that set a grade is always listed under the score bars and in &ldquo;Why not A&rdquo;.</p>
        <ul class="mt-4 space-y-2 [&>li]:flex [&>li]:gap-3">
          <li>{icon("arrow-right", "mt-1.5 size-3.5 shrink-0 text-faint")}<span>One error caps the grade at <strong>B</strong>, two at <strong>C</strong>.</span></li>
          <li>{icon("arrow-right", "mt-1.5 size-3.5 shrink-0 text-faint")}<span>Any security error caps it at <strong>D</strong>; an <code>SEC001</code> error (hidden instructions) at <strong>F</strong>.</span></li>
          <li>{icon("arrow-right", "mt-1.5 size-3.5 shrink-0 text-faint")}<span>A tool list over 20,000 tokens caps it at <strong>C</strong>. A failed <code>tools/list</code> is an <strong>F</strong>.</span></li>
          <li>{icon("arrow-right", "mt-1.5 size-3.5 shrink-0 text-faint")}<span>An F never rests on heuristic warnings alone: such a server gets a <strong>D</strong>.</span></li>
        </ul>
      </section>

      <section id="tokens" aria-labelledby="tokens-h">
        <h2 id="tokens-h" class="{h2}">Token cost</h2>
        <p class="mt-3">We serialise the <code>tools/list</code> array the way a client injects it into the model&rsquo;s context and count it with <code>o200k_base</code>. The Performance score starts from this band, then loses 16 points if the average tool costs over 600 tokens (8 over 300).</p>
        <div class="mt-6 overflow-hidden rounded-xl border border-line bg-surface px-4">
          <table class="w-full">
            <caption class="sr-only">Performance starting score by tools/list token count</caption>
            <thead><tr><th scope="col" class="py-2.5 text-left text-xs font-medium uppercase tracking-wide text-faint">tools/list tokens</th><th scope="col" class="py-2.5 text-left text-xs font-medium uppercase tracking-wide text-faint"><span class="sr-only">Band</span></th><th scope="col" class="py-2.5 text-right text-xs font-medium uppercase tracking-wide text-faint">Starts at</th></tr></thead>
            <tbody>{band_rows}</tbody>
          </table>
        </div>
      </section>

      <section id="calibration" aria-labelledby="cal-h">
        <h2 id="cal-h" class="{h2}">Calibration</h2>
        <p class="mt-3">Rubric v2 was tuned against <strong>47 real servers</strong> before this leaderboard existed: A 7, B 23, C 12, D 5, F 0. The full table, with every server&rsquo;s caps and &ldquo;Why not A&rdquo;, is in <a href="{REPO}/blob/main/docs/calibration.md">docs/calibration.md</a>. Rule changes are re-run against that set and the grade diff is reviewed before it reaches this site.</p>
      </section>

      <section id="daily" aria-labelledby="daily-h">
        <h2 id="daily-h" class="{h2}">The daily run</h2>
        <p class="mt-3">Every server that can be graded without credentials is re-checked daily, each in its own sandboxed VM, with no secrets and no network for stdio servers. A server&rsquo;s page changes only when something material changes: a new version, a new tool list, a new grade, or a new mcpgrader release.</p>
        <p>If a check fails, the last good result stays up for 7 days, marked with the date of the last successful check. Servers that need an OAuth login are listed separately, unranked, until someone submits a snapshot.</p>
      </section>

      <section id="policy" aria-labelledby="policy-h">
        <h2 id="policy-h" class="{h2}">Maintainer policy</h2>
        <div class="mt-5 grid gap-3 sm:grid-cols-3">
          <div class="rounded-xl border border-line bg-surface p-4"><p class="text-ink text-3xl font-semibold tracking-tight tabular-nums">7 days</p><p class="mt-1 text-sm">to reply to every dispute, re-grade request or maintainer claim.</p></div>
          <div class="rounded-xl border border-line bg-surface p-4"><p class="text-ink text-3xl font-semibold tracking-tight">Opt-out</p><p class="mt-1 text-sm">honoured. Ask and your server is removed at the next run.</p></div>
          <div class="rounded-xl border border-line bg-surface p-4"><p class="text-ink text-3xl font-semibold tracking-tight">Public</p><p class="mt-1 text-sm">rules, data and history, in the leaderboard repo.</p></div>
        </div>
        <p class="mt-6">If you maintain a listed server, open an issue with the <strong>I maintain this</strong> form. We will fix the listing, link your repo, and tell you before a new rule changes your grade. Findings are heuristics and say &ldquo;suspicious&rdquo;, never &ldquo;malicious&rdquo;. If one is wrong, <a href="{ISSUES}?template=false-positive.yml">dispute it</a> and we will fix the rule or record an exception.</p>
        <p>Grades are only published after the maintainers of a server have had a chance to see their results.</p>
      </section>
    </div>
  </div>
</main>
{footer()}'''
    return body


# --------------------------------------------------------------------------- OG

def og_svg(s, cats, theme="dark"):
    """1200x630 card as pure SVG so the Rust port can rasterise it with resvg (no browser)."""
    if theme == "dark":
        bg, ink, muted, line, track = "#0A0F1A", "#E6EDF3", "#8A98AB", "#1E293B", "#162033"
        gsolid = {"A": "#34D399", "B": "#A3E635", "C": "#FACC15", "D": "#FB923C", "F": "#F87171"}
        gon = {"A": "#04130D", "B": "#111A04", "C": "#1C1500", "D": "#1F0D02", "F": "#200505"}
    else:
        bg, ink, muted, line, track = "#FFFFFF", "#0B1220", "#5D6B7E", "#E3E7EC", "#F1F3F6"
        gsolid = {"A": "#047857", "B": "#4D7C0F", "C": "#A16207", "D": "#C2410C", "F": "#B91C1C"}
        gon = {k: "#FFFFFF" for k in gsolid}
    g = s["grade"]
    bars = []
    for i, (name, score, _w, _t) in enumerate(cats):
        y = 300 + i * 52
        cg = grade_of(score)
        bars.append(f'''<text x="560" y="{y}" font-size="22" fill="{muted}">{name}</text>
    <text x="1100" y="{y}" font-size="22" font-weight="600" fill="{ink}" text-anchor="end">{score}</text>
    <rect x="560" y="{y + 12}" width="540" height="10" rx="5" fill="{track}"/>
    <rect x="560" y="{y + 12}" width="{540 * score / 100:.0f}" height="10" rx="5" fill="{gsolid[cg]}"/>''')
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630" viewBox="0 0 1200 630" font-family="Geist, ui-sans-serif, system-ui, sans-serif">
  <defs>
    <radialGradient id="og-glow-{theme}" cx="0.15" cy="0" r="0.8"><stop offset="0" stop-color="#10B981" stop-opacity="0.22"/><stop offset="1" stop-color="#10B981" stop-opacity="0"/></radialGradient>
    <pattern id="og-grid-{theme}" width="40" height="40" patternUnits="userSpaceOnUse"><path d="M40 0H0V40" fill="none" stroke="{line}" stroke-width="1"/></pattern>
    <linearGradient id="og-fade-{theme}" x1="0" x2="0" y1="0" y2="1"><stop offset="0" stop-color="{bg}" stop-opacity="0"/><stop offset="0.7" stop-color="{bg}" stop-opacity="1"/></linearGradient>
  </defs>
  <rect width="1200" height="630" fill="{bg}"/>
  <rect width="1200" height="630" fill="url(#og-grid-{theme})" opacity="0.6"/>
  <rect width="1200" height="630" fill="url(#og-fade-{theme})"/>
  <rect width="1200" height="630" fill="url(#og-glow-{theme})"/>
  <g transform="translate(80 64) scale(0.75)">
    <path fill="#059669" d="M16 6H44L58 20V48A10 10 0 0 1 48 58H16A10 10 0 0 1 6 48V16A10 10 0 0 1 16 6Z"/>
    <path fill="#fff" fill-opacity=".45" d="M44 6V16A4 4 0 0 0 48 20H58Z"/>
    <path fill="#fff" fill-rule="evenodd" d="M27.5 15H36.5L48 50H39.5L37.2 42H26.8L24.5 50H16ZM28.8 35H35.2L32 24.1Z"/>
  </g>
  <text x="136" y="104" font-size="30" font-weight="600" fill="{ink}" letter-spacing="-0.5">mcpgrader</text>
  <text x="1120" y="104" font-size="22" fill="{muted}" text-anchor="end">MCP server report card</text>

  <g transform="translate(80 196)">
    <path d="M0 24A24 24 0 0 1 24 0H222L300 78V276A24 24 0 0 1 276 300H24A24 24 0 0 1 0 276Z" fill="{gsolid[g]}"/>
    <path d="M222 0V54A24 24 0 0 0 246 78H300Z" fill="#fff" fill-opacity="0.42"/>
    <text x="150" y="232" font-size="230" font-weight="700" fill="{gon[g]}" text-anchor="middle" letter-spacing="-8">{g}</text>
  </g>

  <text x="560" y="214" font-size="60" font-weight="600" fill="{ink}" letter-spacing="-1.8">{e(s["og_name"])}</text>
  <text x="560" y="254" font-size="26" fill="{muted}">{e(s["vendor"])} &#183; <tspan fill="{ink}" font-weight="600">{s["score"]}</tspan>/100 &#183; {s["tools"]} tools &#183; {fmt_int(s["tokens"])} tokens</text>
  {"".join(bars)}

  <line x1="80" y1="548" x2="1120" y2="548" stroke="{line}"/>
  <text x="80" y="586" font-size="22" fill="{muted}">Re-checked daily &#183; v{s["version"]} &#183; 8 Dec 2026</text>
  <text x="1120" y="586" font-size="22" font-weight="600" fill="{ink}" text-anchor="end">mcpgrader.github.io/leaderboard</text>
</svg>'''


def og_page():
    s = dict(next(x for x in SERVERS if x["id"] == "github"))
    s["og_name"] = "github-mcp-server"
    dark = og_svg(s, DETAIL["categories"], "dark")
    light = og_svg(s, DETAIL["categories"], "light")
    with open(os.path.join(OUT, "og-github-dark.svg"), "w") as f:
        f.write(dark)
    with open(os.path.join(OUT, "og-github-light.svg"), "w") as f:
        f.write(light)
    return f'''{head("OG image template · mcpgrader", "Social card template for a server report card, 1200x630.", BASE + "og-template.html")}
{header("og")}
<main id="main" class="mx-auto max-w-6xl px-4 pb-16 pt-10 sm:px-6">
  <h1 class="text-2xl font-semibold tracking-tight">Social card template</h1>
  <p class="mt-2 max-w-2xl text-sm text-muted">1200&times;630, one per server at <code class="code">og/&lt;id&gt;.png</code>. Built as plain SVG (no HTML, no CSS) so <code class="code">mcpgrader site</code> can rasterise it with resvg and the embedded Geist font, without a browser. Dark is the default for X; light is the alternative.</p>
  <figure class="mt-8">
    <div id="og-card" class="overflow-hidden rounded-xl border border-line shadow-[0_20px_50px_-24px_rgb(0_0_0/0.45)] [&>svg]:block [&>svg]:h-auto [&>svg]:w-full">{dark}</div>
    <figcaption class="mt-2 text-xs text-faint">Dark (default) &middot; <code class="code">og-github-dark.svg</code></figcaption>
  </figure>
  <figure class="mt-10">
    <div class="overflow-hidden rounded-xl border border-line [&>svg]:block [&>svg]:h-auto [&>svg]:w-full">{light}</div>
    <figcaption class="mt-2 text-xs text-faint">Light &middot; <code class="code">og-github-light.svg</code></figcaption>
  </figure>
</main>
{footer()}'''


if __name__ == "__main__":
    pages = {"index.html": index_page(), "server.html": server_page(), "about.html": about_page(), "og-template.html": og_page()}
    for name, html in pages.items():
        with open(os.path.join(OUT, name), "w") as f:
            f.write(html)
        print("wrote", name, len(html), "bytes")
