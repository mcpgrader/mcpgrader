#!/usr/bin/env bash
# Checks every relative link and in-repo anchor in README.md and docs/*.md, and every absolute
# github.com/mcpgrader/mcpgrader/blob/main/<path> or raw.githubusercontent.com/.../main/<path>
# link, against the working tree. Anchors use GitHub's heading slugs. No network, no dependencies
# beyond node (already used by the npm jobs).
set -euo pipefail
cd "$(dirname "$0")/.."
exec node - README.md docs/*.md <<'JS'
const fs = require('fs');
const path = require('path');

const ABSOLUTE = [
  /^https:\/\/github\.com\/mcpgrader\/mcpgrader\/(?:blob|tree)\/main\/?(.*)$/,
  /^https:\/\/raw\.githubusercontent\.com\/mcpgrader\/mcpgrader\/main\/(.*)$/,
];

const slug = (heading) =>
  heading
    .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/[`*]/g, '')
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}_ -]/gu, '')
    .replace(/ /g, '-');

// Lines outside fenced code blocks.
const prose = (text) => {
  let fenced = false;
  return text.split('\n').map((line) => {
    if (/^\s*(```|~~~)/.test(line)) {
      fenced = !fenced;
      return '';
    }
    return fenced ? '' : line;
  });
};

const anchorCache = new Map();
const anchors = (file) => {
  if (!anchorCache.has(file)) {
    const seen = new Map();
    const set = new Set();
    for (const line of prose(fs.readFileSync(file, 'utf8'))) {
      const m = /^#{1,6}\s+(.*?)\s*#*\s*$/.exec(line);
      if (!m) continue;
      const base = slug(m[1]);
      const n = seen.get(base) || 0;
      seen.set(base, n + 1);
      set.add(n ? `${base}-${n}` : base);
    }
    anchorCache.set(file, set);
  }
  return anchorCache.get(file);
};

let failures = 0;
const fail = (file, lineNo, target, why) => {
  console.error(`${file}:${lineNo}: ${target}: ${why}`);
  failures += 1;
};

const check = (file, lineNo, target) => {
  let rest = target.split(/\s+/)[0].replace(/^<|>$/g, '');
  let resolved = null;
  for (const re of ABSOLUTE) {
    const m = re.exec(rest);
    if (m) resolved = m[1];
  }
  let file_part;
  let anchor = '';
  if (resolved !== null) {
    const i = resolved.search(/[#?]/);
    file_part = i < 0 ? resolved : resolved.slice(0, i);
    if (i >= 0 && resolved[i] === '#') anchor = resolved.slice(i + 1);
    file_part = file_part.replace(/\/$/, '');
  } else if (/^[a-z][a-z0-9+.-]*:/i.test(rest)) {
    return;
  } else {
    const i = rest.indexOf('#');
    if (i >= 0) {
      anchor = rest.slice(i + 1);
      rest = rest.slice(0, i);
    }
    file_part = rest === '' ? file : path.normalize(path.join(path.dirname(file), rest.split('?')[0]));
  }
  if (file_part !== '' && !fs.existsSync(file_part)) {
    return fail(file, lineNo, target, 'file does not exist');
  }
  if (anchor) {
    const dest = file_part === '' ? null : file_part;
    if (!dest || !fs.statSync(dest).isFile() || !dest.endsWith('.md')) return;
    if (!anchors(dest).has(decodeURIComponent(anchor).toLowerCase())) {
      fail(file, lineNo, target, `no heading with anchor #${anchor} in ${dest}`);
    }
  }
};

for (const file of process.argv.slice(2)) {
  prose(fs.readFileSync(file, 'utf8')).forEach((line, i) => {
    const text = line.replace(/`[^`]*`/g, '');
    for (const m of text.matchAll(/\]\(([^)\s]+(?:\s+"[^"]*")?)\)/g)) check(file, i + 1, m[1]);
  });
}

if (failures) {
  console.error(`${failures} broken link(s)`);
  process.exit(1);
}
console.log('links ok');
JS
