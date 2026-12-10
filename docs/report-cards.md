# Report cards

A report card is a 1200x630 PNG of one grade: the name and version, a big letter and the score, the four category bars, the finding counts, the token cost, the rubric version and the date. It is made to be shared, in a README, a blog post, or a post on X or LinkedIn. The leaderboard's social images are made by the same renderer (see [Leaderboard](leaderboard.md)).

```bash
mcpgrader --card card.png -- node build/index.js          # grade a server and write the card
mcpgrader --card card.png --card-theme light https://example.com/mcp
mcpgrader check --snapshot snap.json --card card.png      # from a saved snapshot, offline
mcpgrader cli --card card.png -- gh                       # a CLI (experimental)
mcpgrader card verify card.png                            # check a card against its embedded data
```

## Flags

| Flag | Meaning |
|---|---|
| `--card <path.png>` | Also write the card. Works with every `--format` and does not change the report output. Parent directories are created. A write error is exit 4, after the report has been printed |
| `--card-theme dark\|light` | Colour scheme (default `dark`). Needs `--card` or the interactive view, where it is the scheme of the card that `s` saves |

They are accepted by `mcpgrader` (server grading), `mcpgrader cli` and `mcpgrader check --snapshot` (a server or a CLI snapshot), after the subcommand like the other output flags. There is no config key. The card date is today in UTC, or the date in `MCPGRADER_CARD_DATE` (`YYYY-MM-DD`) when that is set, so a card can be drawn again byte for byte (the README image uses it). Like the provenance label, the date is whatever the person who made the card chose: `card verify` does not check it.

## Saving a card from the interactive view

Pressing `s` in the [interactive view](tui.md#saving-a-report-card) saves a card of the report on screen (the selected server in a `scan --grade` list) to `./mcpgrader-card-<name>-<YYYYMMDD-HHMMSS>.png` in the current directory, with the time in UTC and a `-2`, `-3`, ... suffix instead of overwriting a file. It is the same card as `--card` draws, `self-graded` and accepted by `mcpgrader card verify`, in the scheme of `--card-theme` (dark in `scan` and `batch`).

## What is on the card

- The server or CLI name and version, as the target reports them. They are cleaned of control characters and escape sequences, cut to fit, and drawn only with the font built into mcpgrader (Geist). A character the font lacks shows as `?`.
- The grade letter and the score out of 100.
- Four category bars: Spec, Quality, Security and Performance for a server (Quality is left out for a server with no tools), Conventions, Quality, Security and Performance for a CLI.
- Finding counts: errors, warnings and info.
- Token cost: the `tools/list` tokens of a server, or the root help tokens of a CLI (`o200k_base`).
- The rubric version (`rubric v3`, or `CLI rubric v1` on a CLI card) and the grading date.
- The mcpgrader logo, and for a CLI card an "experimental" tag, since [CLI grading](cli-grading.md) is experimental.
- A provenance label: `self-graded`, `CI-attested` or `leaderboard` (see [Verification levels](#verification-levels)).

## What is never on the card

- The target: no URL (so no userinfo, query string or host), no command, no argument and no local path. The only name on the card is the one the server or tool reports about itself.
- Header values, environment values, and any secret.
- Tool or command descriptions, help text, prompts, resources and stderr.

The card is drawn from a small data structure that holds nothing of this, so it cannot leak by accident. Tests check that markers placed in a URL's userinfo and query, in headers, in the environment, in a local path and in descriptions appear neither in the SVG source nor in anything the PNG embeds.

## Embedded data

The PNG carries `iTXt` text chunks before the image data:

| Chunk | Value |
|---|---|
| `mcpgrader:report` | The card data as canonical JSON ([RFC 8785](https://www.rfc-editor.org/rfc/rfc8785)), with the theme |
| `mcpgrader:version` | The mcpgrader version that drew the card |
| `mcpgrader:rubric` | The rubric version on the card |
| `mcpgrader:provenance` | `self-graded`, `ci-attested` or `leaderboard` |
| `mcpgrader:snapshot-sha256` | `sha256:<hex>` of the canonical JSON of the snapshot that was graded (a leaderboard card has none) |

`mcpgrader:report` is not the JSON report. The JSON report carries the target command and tool descriptions, which a card must not, so the card embeds only what it shows (`kind`, `name`, `version`, `grade`, `score`, `categories`, `errors`, `warnings`, `infos`, `tokens`, `rubric`, `date`, `provenance` and `snapshotSha256`) plus the theme: the minimum to draw the card again. The other chunks repeat values from it, and `card verify` fails when they disagree.

## Verifying a card

`mcpgrader card verify <card.png>` reads the chunks, draws the embedded data again with the same renderer and theme, and compares every pixel with the image.

```text
$ mcpgrader card verify card.png
matches its embedded report (grade D, score 68, sloppy-server 0.3.1, rubric v3, graded 2026-12-09)
self-graded: anyone can make this card; it proves only that the image matches its embedded data, not that the grade is real
```

| Exit code | Meaning |
|---|---|
| 0 | The image matches its embedded data |
| 1 | The pixels differ, a chunk is missing (the message names it) or invalid, or the file is not a report card PNG |
| 3 | Usage error, such as a file that cannot be read |
| 4 | Internal error |

A one-pixel edit, a changed grade in the metadata and a stripped chunk all fail. Only chunks written before the image data count, so a tool that re-saves the PNG and drops its text chunks makes the card unverifiable (many image hosts and social networks do this, so verify the file you published, not the downloaded copy).

Verification compares pixels exactly, so verify a card with the same mcpgrader version that made it. A different version may draw the card differently and fail even when nothing was edited.

A card never carries compressed text chunks, and `card verify` refuses a file that has one, any `mcpgrader:*` chunk over its limit (64 KiB for the report, 128 bytes for the snapshot hash, 64 bytes for the version, rubric and provenance), a file with more than 16 text chunks, and a file larger than 2 MiB, instead of inflating or reading it. Error messages strip control characters from anything they quote from the file.

If a card was made by another mcpgrader version and its pixels differ, the message says so and names the version to verify it with, since the renderer may have changed between releases. The renderer uses only the embedded font, never the fonts of the machine, so a card does not depend on where it was drawn.

Verifying shows that the image was not edited after it was made. It is not a signature: anyone can write a card for any grade, and `card verify` never claims the grade is real.

### Verification levels

| Label | What it claims | How to check it |
|---|---|---|
| `self-graded` | Someone ran `--card` and published the result. The default | Nothing beyond `card verify`: it only proves the image matches its embedded data |
| `CI-attested` | The card was made by a CI job and attested there. Set by the [GitHub Action](github-action.md#share-a-report-card) with `attest: true`, through `MCPGRADER_CARD_PROVENANCE=ci-attested` | `gh attestation verify <card.png> --repo <owner/repo>`. The label alone proves nothing, because anyone can set that variable |
| `leaderboard` | The card is a social image of the [leaderboard](leaderboard.md), made by `mcpgrader site` | Compare it with <https://mcpgrader.github.io/leaderboard/> |

`MCPGRADER_CARD_PROVENANCE` accepts `self-graded` and `ci-attested`. Any other value is a usage error (exit 3) when `--card` is given. `leaderboard` is only written by `mcpgrader site`.

## In the GitHub Action

The [Action](github-action.md#share-a-report-card) writes the card with the `card` input, passes
`--card` and `--card-theme` for every target, and uploads the PNG as an artifact (`card-artifact-name`).

```yaml
permissions:
  contents: read
  id-token: write
  attestations: write

steps:
  - uses: mcpgrader/mcpgrader@v0
    with:
      command: node dist/index.js
      card: card.png
      attest: true
```

With `attest: true` the card says `CI-attested` and the Action attests the PNG with
`actions/attest-build-provenance`. Check it on any machine with the PNG you published:

```bash
gh attestation verify card.png --repo <owner>/<repo>
mcpgrader card verify card.png
```

`gh attestation verify` shows that a workflow in that repository produced exactly these bytes.
It says nothing about whether the grade is good or the card is the latest one. Because the
attestation covers the file's bytes, a re-saved PNG fails it, so publish the original.

## Sharing

- 1200x630 is the link-preview size used by X and LinkedIn (and most chat apps), so the card fills the preview. For a post, attach the PNG directly.
- Add alt text. For example: "mcpgrader report card for sloppy-server 0.3.1: grade D, score 68 out of 100. Spec 88, Quality 0, Security 100, Performance 100. 1 error, 18 warnings, 18 info findings." The card is an image, so the alt text is the only way a screen reader gets the grade.
- Link to the report or the run that made it. A card shows a grade; the findings behind it are in the JSON or Markdown report.
- X and LinkedIn re-encode images and drop the embedded data. Keep the original PNG (in your repository or release assets) as the file to verify.
- The `dark` card suits dark pages and social feeds, `light` suits a README on a white page.
