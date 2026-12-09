#!/usr/bin/env node
'use strict';

// Tiny semver helper for the release scripts, no dependencies.
//
//   node scripts/semver.js gt <a> <b>        exit 0 if a > b, else 1
//   node scripts/semver.js valid <version>   exit 0 if it is a semver version, else 1
//   node scripts/semver.js satisfies <version> <range>   exit 0 if version is in the range, else 1
//   node scripts/semver.js max               newest valid version among stdin lines (empty if none)
//   node scripts/semver.js bump <version> <patch|minor|major|pre>
//
// Ordering follows semver 2.0.0 section 11, pre-releases included. Build metadata is ignored.

const RE = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*))?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;

function parse(text) {
  const m = RE.exec(String(text).trim());
  if (!m) return null;
  return { major: BigInt(m[1]), minor: BigInt(m[2]), patch: BigInt(m[3]), pre: m[4] ? m[4].split('.') : [] };
}

const isNumeric = (id) => /^\d+$/.test(id);

function compareIds(a, b) {
  const an = isNumeric(a);
  const bn = isNumeric(b);
  if (an && bn) return BigInt(a) < BigInt(b) ? -1 : BigInt(a) > BigInt(b) ? 1 : 0;
  if (an) return -1; // numeric identifiers sort before alphanumeric ones
  if (bn) return 1;
  return a < b ? -1 : a > b ? 1 : 0;
}

function compare(a, b) {
  const x = parse(a);
  const y = parse(b);
  if (!x || !y) throw new Error(`not a semver version: ${x ? b : a}`);
  for (const k of ['major', 'minor', 'patch']) {
    if (x[k] !== y[k]) return x[k] < y[k] ? -1 : 1;
  }
  if (!x.pre.length && !y.pre.length) return 0;
  if (!x.pre.length) return 1; // a release is newer than its pre-releases
  if (!y.pre.length) return -1;
  for (let i = 0; i < Math.min(x.pre.length, y.pre.length); i++) {
    const c = compareIds(x.pre[i], y.pre[i]);
    if (c) return c;
  }
  return Math.sign(x.pre.length - y.pre.length);
}

function max(versions) {
  let best = '';
  for (const v of versions) {
    if (!parse(v)) continue;
    if (!best || compare(v, best) > 0) best = v.trim();
  }
  return best;
}

// A range is comparators separated by whitespace, all of which must hold: ">=0.2.0-alpha.7 <1.0.0".
// Operators: >=, >, <=, <, = (or none). No ||, ^, ~ or x-ranges.
function satisfies(version, range) {
  if (!parse(version)) throw new Error(`not a semver version: ${version}`);
  const comparators = String(range).trim().split(/\s+/).filter(Boolean);
  if (!comparators.length) throw new Error('empty range');
  return comparators.every((c) => {
    const m = /^(>=|<=|>|<|=)?(.+)$/.exec(c);
    if (!parse(m[2])) throw new Error(`not a supported range comparator: ${c}`);
    const d = compare(version, m[2]);
    switch (m[1] || '=') {
      case '>=': return d >= 0;
      case '>': return d > 0;
      case '<=': return d <= 0;
      case '<': return d < 0;
      default: return d === 0;
    }
  });
}

function bump(version, kind) {
  const v = parse(version);
  if (!v) throw new Error(`not a semver version: ${version}`);
  const wasPre = v.pre.length > 0;
  let { major, minor, patch } = v;
  let pre = [];
  switch (kind) {
    case 'patch':
      if (!wasPre) patch += 1n;
      break;
    case 'minor':
      if (!(wasPre && patch === 0n)) {
        minor += 1n;
        patch = 0n;
      }
      break;
    case 'major':
      if (!(wasPre && minor === 0n && patch === 0n)) {
        major += 1n;
        minor = 0n;
        patch = 0n;
      }
      break;
    case 'pre':
      if (wasPre) {
        pre = v.pre.slice();
        const last = pre.length - 1;
        if (isNumeric(pre[last])) pre[last] = String(BigInt(pre[last]) + 1n);
        else pre.push('1');
      } else {
        patch += 1n;
        pre = ['alpha', '1'];
      }
      break;
    default:
      throw new Error(`unknown bump: ${kind}`);
  }
  return `${major}.${minor}.${patch}${pre.length ? `-${pre.join('.')}` : ''}`;
}

module.exports = { parse, compare, max, bump, satisfies };

if (require.main === module) {
  const [cmd, ...args] = process.argv.slice(2);
  try {
    if (cmd === 'gt' && args.length === 2) {
      process.exit(compare(args[0], args[1]) > 0 ? 0 : 1);
    } else if (cmd === 'valid' && args.length === 1) {
      process.exit(parse(args[0]) ? 0 : 1);
    } else if (cmd === 'satisfies' && args.length === 2) {
      process.exit(satisfies(args[0], args[1]) ? 0 : 1);
    } else if (cmd === 'max') {
      const input = require('node:fs').readFileSync(0, 'utf8').split('\n');
      process.stdout.write(`${max(input)}\n`);
    } else if (cmd === 'bump' && args.length === 2) {
      process.stdout.write(`${bump(args[0], args[1])}\n`);
    } else {
      process.stderr.write('usage: semver.js gt <a> <b> | valid <version> | satisfies <version> <range> | max | bump <version> <patch|minor|major|pre>\n');
      process.exit(2);
    }
  } catch (e) {
    process.stderr.write(`${e.message}\n`);
    process.exit(2);
  }
}
