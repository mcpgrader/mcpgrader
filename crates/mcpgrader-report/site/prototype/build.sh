#!/bin/sh
# Rebuild the prototype: pages from sample data, then the CSS.
# Needs python3 and the Tailwind v4 standalone CLI (https://github.com/tailwindlabs/tailwindcss/releases)
# on PATH as `tailwindcss`, or pass its path as TAILWIND=/path/to/tailwindcss.
set -e
cd "$(dirname "$0")"
python3 src/gen.py
"${TAILWIND:-tailwindcss}" -i input.css -o site.css --minify
