# Fonts

Static Latin subsets of Geist (weights 400, 600 and 700), embedded in the binary
by `src/og.rs` so the social cards render the same everywhere without system fonts.

Geist is licensed under the SIL Open Font License 1.1.
Copyright 2024 The Geist Project Authors.

They were made from the variable woff2 used by the site, `../prototype/fonts/geist-latin.woff2`,
with Python fontTools (`pip install fonttools brotli`):

```sh
for w in 400 600 700; do
  fonttools varLib.instancer ../prototype/fonts/geist-latin.woff2 wght=$w \
    --update-name-table -o inst-$w.ttf
  pyftsubset inst-$w.ttf \
    --unicodes="U+0020-007E,U+00A0-00FF,U+00B7,U+2018,U+2019,U+201C,U+201D,U+2026,U+2013,U+2014" \
    --layout-features= --no-hinting --desubroutinize --name-IDs='*' \
    --output-file=geist-$w.ttf
done
```
