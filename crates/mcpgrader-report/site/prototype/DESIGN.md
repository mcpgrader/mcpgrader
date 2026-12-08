# mcpgrader leaderboard: design

A static prototype of the leaderboard site, to be ported into `mcpgrader site` (v0.3.1).
All numbers are sample data. Rubric facts (weights, letters, caps, token bands, rule IDs)
come from `docs/grading.md`, `docs/checks.md` and `docs/calibration.md` in the mcpgrader repo.

## Files

| File | What it is |
|---|---|
| `index.html` | Leaderboard: hero, grade distribution, sortable/filterable table, "Requires login" section |
| `server.html` | Report card for one server (GitHub, B 80). Generator path: `servers/<id>.html` |
| `about.html` | Methodology and maintainer policy |
| `og-template.html` | Social card preview; the cards themselves are `og-github-dark.svg` / `og-github-light.svg` |
| `input.css` | Tailwind v4 entry file. **This is the Tailwind config** (v4 is CSS-first, no `tailwind.config.js`) |
| `site.css` | Compiled, minified CSS: 36 KB, 8 KB gzip |
| `site.js` | Vanilla JS, 6 KB: theme toggle, copy, sort, filter, search. Optional |
| `fonts/geist-latin.woff2` | Geist variable (100–900), Latin subset, 25 KB, OFL 1.1 |
| `classes.txt` | Every utility class the pages use (the allowlist; see below) |
| `src/data.py`, `src/gen.py` | Prototype generator: sample data in, HTML out. One function per template |
| `build.sh` | `python3 src/gen.py` then `tailwindcss -i input.css -o site.css --minify` |
| `shots/` | Screenshots: each page in light/dark at 1440 px and 375 px, plus the OG PNGs |

Total page weight for the leaderboard: HTML ~69 KB (16 rows) + CSS 36 KB + JS 6 KB + font 25 KB, no external requests.

## Design tokens

Defined in `input.css` under `@theme`. The default Tailwind palette is removed
(`--color-*: initial`), so only these colour utilities exist. Dark mode **redefines the
tokens** (under `prefers-color-scheme: dark` unless `data-theme="light"`, and under
`data-theme="dark"`), so the markup has no `dark:` variants at all.

| Token | Light | Dark | Use |
|---|---|---|---|
| `canvas` | `#F7F8FA` | `#0A0F1A` | page background |
| `surface` | `#FFFFFF` | `#0F1625` | cards, table |
| `subtle` | `#F1F3F6` | `#162033` | hover, insets, bar tracks |
| `line` | `#E3E7EC` | `#1E293B` | hairlines |
| `line-strong` | `#CDD3DA` | `#2D3B52` | inputs, dashed cards |
| `ink` | `#0B1220` | `#E6EDF3` | primary text (brand ink) |
| `muted` | `#475467` | `#A8B4C4` | secondary text |
| `faint` | `#5D6B7E` | `#8A98AB` | tertiary text, table headers |
| `accent` | `#047857` | `#34D399` | links, accent text |
| `accent-solid` | `#059669` | `#10B981` | brand green fills (logo green) |
| `accent-soft` | `#E6F6EF` | `#0B2A22` | "official" tag, pressed chip |
| `warn` | `#B45309` | `#FBBF24` | stale check |

Grade colours are plain custom properties keyed by `data-grade="A|B|C|D|F"`, which sets
`--g` (text/bars), `--g-soft` (badge fill), `--g-solid` (tile fill) and `--g-on` (letter on
tile). Light: A emerald, B lime, C amber, D orange, F red (700-level). Dark: 300-level text
on near-black tints; solid tiles flip to bright fills with dark letters.

Token-cost bands use `data-band`: `lean` ≤1,500 · `ok` ≤5,000 · `heavy` ≤20,000 · `huge` above (the C cap).

Type: Geist for everything, system mono for code/IDs/versions; `tabular-nums` on every number.
Radius: 8–10 px controls, 14 px cards (`--radius-card`). Width: `max-w-6xl` (1152 px).

### Contrast (WCAG AA, worst case across canvas/surface/subtle)

| Theme | Pair | Ratio |
|---|---|---|
| light | ink / muted / faint / accent / warn | 16.8 / 6.9 / 4.9 / 4.9 / 4.5 |
| dark | ink / muted / faint / accent / warn | 13.8 / 7.8 / 5.6 / 8.5 / 9.8 |
| light | grade text on its soft badge, A–F | 4.8, 6.3, 6.2, 4.5, 5.3 |
| light | white letter on solid tile, A–F | 5.5, 5.0, 4.9, 5.2, 6.5 |
| dark | grade text on its soft badge, A–F | 9.6, 11.5, 11.4, 9.6, 8.7 |
| dark | letter on solid tile, A–F | 9.9, 11.9, 11.9, 8.3, 7.0 |
| both | "official" tag text on its fill | 4.9 / 8.0 |

Grade colour is never the only signal: every badge, tile, bar label and distribution
segment prints the letter, and badges carry `aria-label="Grade B"`.

## Components

Custom CSS lives in `@layer components` in `input.css`; everything else is utilities.

| Component | Markup | Notes |
|---|---|---|
| Grade badge | `<span class="grade" data-grade="B" aria-label="Grade B"><span aria-hidden="true">B</span></span>` | 32 px, folded corner echoing the logo (`clip-path` + `::after`) |
| Grade tile | `<div class="grade-tile size-28 rounded-2xl text-7xl" data-grade="B" role="img" aria-label="Grade B">` | Report card hero; also the shape used in the OG card |
| Meter | `<span class="meter"><span style="width:71%"></span></span>` on an element with `data-grade`, or inner `data-band` | `meter-lg` = 8 px. Width is the only inline style the generator emits |
| Command | `<div class="cmd"><code id="x">…</code>{copy button}</div>` | `$ ` prompt via CSS; `cmd-wrap` wraps long commands |
| Copy button | `<button class="js-only …" data-copy="x">` with `.copy-icon` and `.done-icon` SVGs | Hidden without JS |
| Sortable header | `<th aria-sort="descending"><button class="sort-btn" data-sort="score">Score <svg/></button></th>` | `aria-sort` drives the arrow |
| Category chip | `<button data-filter-cat="database" aria-pressed="false">` | `aria-pressed:` variant styles the active chip |
| Finding | `<details open><summary>{severity pill}{rule}{title}</summary>{tools}{fix}</details>` | First three open; works without JS |
| Sparkline | inline SVG, generated server-side | Grade guide lines, circles where the letter changed |
| Login card | dashed `li` with lock icon and "Submit a snapshot" link | Unranked, separate section |
| Hero decoration | `.glow` + `.hero-grid` | Pure CSS gradients, `aria-hidden` |
| Prose | `.prose` on the methodology column, `.code` for inline code anywhere | |

### No-JS behaviour

`<html class="no-js">` and an inline head script removes it and applies a stored theme
before paint. `.no-js .js-only { display: none }` hides search, chips, the official toggle,
copy buttons and the theme toggle. Without JS the table shows in score order, findings
expand with `<details>`, and dark mode still follows the system. Filters are reflected in
the URL (`?cat=database&q=git&official=1`) so filtered views can be shared.

## Class set

`classes.txt` is the complete list of utility classes (328) used by the four pages, plus
the component classes above. Grouped:

- Layout: `mx-auto max-w-6xl px-4 sm:px-6`, `grid`, `flex`, gap 0.5–14, the arbitrary grid
  templates `lg:grid-cols-[1.1fr_1fr]`, `lg:grid-cols-[minmax(0,1fr)_22rem]`,
  `lg:grid-cols-[auto_1fr_minmax(0,22rem)]`, `lg:grid-cols-[12rem_minmax(0,1fr)]`, `grid-cols-[minmax(0,1fr)]`.
- Responsive visibility: `hidden sm:inline md:table-cell lg:table-cell xl:table-cell md:hidden sm:contents`.
- Colour: only token colours (`bg-surface`, `text-muted`, `border-line`, …), opacity
  modifiers `bg-canvas/80`, `bg-subtle/40|50|60`, and grade-var utilities
  `bg-(--g-soft) text-(--g) bg-(--g-solid) text-(--g-on) bg-(--band)`.
- Type: `text-xs…text-5xl`, `text-[10px] text-[11px] text-[13px] text-[15px] text-[17px] lg:text-[3.5rem]`,
  `tracking-tight tracking-[-0.03em] tracking-[-0.035em]`, `tabular-nums`, `font-mono`.
- State: `hover:`, `focus:`, `aria-pressed:`, `aria-[current=page]:`, `group-hover:`, `group-open:`, `placeholder:`.

**Rule for the port:** the generator may only emit classes in `classes.txt` (or the
component list). Add a test that scans every template for `class="…"` and fails on any
class not in that file. To add a class: use it in a template, add it to `classes.txt`,
recompile `site.css` with the standalone CLI and commit both. `input.css` can list extra
classes with `@source inline("…")` if a template builds one at runtime (none do today).

## Porting notes for `mcpgrader site`

1. **Embed the assets.** `include_bytes!`/`include_str!` the compiled `site.css`, `site.js`
   and `fonts/geist-latin.woff2`; write them to `assets/` in the output. Keep `input.css`,
   `classes.txt` and a pinned Tailwind CLI version in the repo for rebuilding; CI can check
   that recompiling gives the committed `site.css`. The binary never runs Tailwind.
2. **Paths.** The prototype is flat; the generator writes `index.html`, `about.html`,
   `servers/<id>.html`, `assets/site.css`, `assets/site.js`, `assets/fonts/…`, `og/<id>.png`
   and `data/index.json`. Prefix asset links with `--base-url` (or `../` on server pages).
   Update the font `src: url(...)` in `input.css` to `fonts/…` relative to `assets/site.css`.
3. **Templates.** One Rust function per `src/gen.py` function: `head`, `header`, `footer`,
   `distribution`, `table_row`, `th`, `server_page`, `sparkline`, `sev_pill`, `about_page`,
   `og_svg`. Escape every server-supplied string (names, vendors, tool names, fix text);
   the prototype uses `html.escape` in the same places.
4. **Data the templates need** (beyond today's batch index): `vendor`, `official`,
   `category`, `detected_version`, `last_checked`, `last_changed`, `transport`, tool count,
   `toolsListTokens.o200k_base` (+ `claude_est`), category scores, `whyNotA` (with point
   deltas), applied cap text, findings grouped by rule with tool lists, and
   `history.jsonl` (score per day, plus version/regrade notes for changes). Stale rows need
   the last successful check date (shown as "3d ago" with a warning icon, ops.md rule 7).
5. **Rank** is position by score, ties broken by name; the sort JS keeps that as the tiebreak.
6. **Token bar width** = `max(4, min(100, round(sqrt(tokens / 80000) * 100)))` %, colour by band.
7. **Sparkline** y-range = `min(score) - 8 … max(score) + 6`; draw guide lines only for the
   letter thresholds inside that range; mark points where the letter changed.
8. **OG images** are plain SVG with no CSS, so render them in Rust with `resvg` + `usvg`
   loading the embedded Geist TTF into its `fontdb` (the woff2 subset is for browsers;
   embed the TTF or a TTF subset for resvg). Dark is the default card for X. Long names:
   shrink the 60 px title to fit 560 px, then ellipsise. Set `og:image` per server page.
9. **Issue links** use `--issues-url` with `?template=<form>.yml&server=<id>`: forms
   needed are `regrade.yml`, `false-positive.yml` (exists), `maintainer.yml`, `snapshot.yml`.
10. **Determinism.** Everything is derived from data + `--date`; no timestamps from the
    clock in the HTML, so identical inputs give identical files (as today).
11. **Copy is a draft.** Methodology text follows `docs/grading.md`; policy wording (7-day
    replies, opt-out honoured, publish after maintainers have seen results) should be
    checked against the final policy URL.

## Accessibility checklist

- Semantic `<table>` with `<caption>`, `scope="col"`, `aria-sort` on the sorted column.
- Skip link, visible `:focus-visible` ring in brand green, all controls are buttons/links.
- `/` focuses search, `Esc` clears it. Filter buttons expose `aria-pressed`.
- Charts (`sparkline`, distribution bar) have text equivalents (`aria-label`, legend list).
- `prefers-reduced-motion` stops the "live" dot pulse.
- No horizontal page scroll at 360 px on any page (checked in headless Chrome); the table
  hides secondary columns below `md` and shows them in a meta line under the name.
