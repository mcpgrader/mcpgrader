# mcpgrader logo

"light" and "dark" name the colour scheme an asset is designed for: `light` is dark ink on a light background, `dark` is light ink for a dark background. The `mono` files are one flat colour (black), and `mono-white` is white, for single-colour printing and overlays.

| File | Use |
|---|---|
| `mark-light.svg`, `mark-dark.svg` | The square mark (64x64). The two are identical: green with a white glyph works on both backgrounds |
| `mark-mono.svg`, `mark-mono-white.svg` | The mark in one colour (black, white) |
| `lockup-light.svg`, `lockup-dark.svg` | Mark and "mcpgrader" wordmark. Light has ink `#0B1220`, dark has ink `#E6EDF3` |
| `lockup-card.svg` | The light lockup on a white rounded card with a hairline border, readable on light and dark pages |
| `lockup-mono.svg`, `lockup-mono-white.svg` | The lockup in one colour (black, white) |
| `mark-*-512.png` | 512 px PNG of each mark, for places that do not take SVG |
| `lockup-*-1024w.png` | 1024 px wide PNG of each lockup |
| `favicon-light-32.png`, `favicon-dark-32.png` | 32 px favicons |
| `social-preview.svg` | Source of the social preview image |
| `social-preview-1280x640.png` | The repository social preview. Upload it by hand in the repository's Settings, Social preview |

The README header is `assets/readme/hero.png` (the light lockup, the tagline and three report cards on a rounded light panel, drawn by `scripts/readme-cards.sh`), and the skill installer's README uses `lockup-card.svg`. Both go through absolute raw URLs, so they also render on crates.io and npm. Each is one image on its own light background rather than a `<picture>` with light and dark sources, because browsers pick a `<picture>` source by the system colour scheme, not the page's: a dark-mode visitor on npm, crates.io or GitHub's light theme would get light text on a white page. The `site` command embeds a copy of `mark-light.svg` as the favicon (`crates/mcpgrader-report/assets/favicon.svg`, kept in sync by a unit test).

## Palette

| Colour | Light | Dark |
|---|---|---|
| Ink | `#0B1220` | `#E6EDF3` |
| Green | `#059669` | `#10B981` |

## Credits and licence

The wordmark is Geist SemiBold, outlined to paths. Geist is licensed under the SIL Open Font License 1.1 (https://github.com/vercel/geist-font).

The logo itself is under the repository's licence, MIT OR Apache-2.0.
