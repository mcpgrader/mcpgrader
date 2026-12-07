'use strict';

// Copies the packaged skill into a skills directory. Node built-ins only.

const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const SKILL_NAME = 'mcpgrader';
const MANIFEST_FILE = '.mcpgrader-skill.json';
const PACKAGE_ROOT = path.join(__dirname, '..');

function sha256(buffer) {
  return crypto.createHash('sha256').update(buffer).digest('hex');
}

// The shipped skill: skill.json (version, supported CLI range, file hashes) and the files in skill/.
function loadPackaged(root = PACKAGE_ROOT) {
  const manifestPath = path.join(root, 'skill.json');
  if (!fs.existsSync(manifestPath)) {
    throw new Error(`${manifestPath} is missing: this copy of the package was not staged (see npm/skill/scripts/stage.js)`);
  }
  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
  const files = {};
  for (const [name, hash] of Object.entries(manifest.files)) {
    const content = fs.readFileSync(path.join(root, 'skill', name));
    if (sha256(content) !== hash) throw new Error(`skill/${name} does not match its hash in skill.json`);
    files[name] = content;
  }
  return { manifest, files };
}

function targetDir({ project, cwd, home }) {
  const base = project ? cwd : home;
  return path.join(base, '.claude', 'skills', SKILL_NAME);
}

// 'none' (nothing installed), 'unmodified' or 'modified', plus the installed version when known.
// An installed copy is unmodified when every file it recorded still has its recorded hash. A copy
// with no record (installed by hand) is unmodified only when it is byte for byte what is packaged.
function inspectInstalled(dir, packaged) {
  if (!fs.existsSync(dir)) return { state: 'none' };
  const recordPath = path.join(dir, MANIFEST_FILE);
  let record = null;
  if (fs.existsSync(recordPath)) {
    try {
      record = JSON.parse(fs.readFileSync(recordPath, 'utf8'));
    } catch {
      record = null;
    }
  }
  const expected = record && record.files ? record.files : packaged.manifest.files;
  let modified = false;
  for (const [name, hash] of Object.entries(expected)) {
    const file = path.join(dir, name);
    if (!fs.existsSync(file) || sha256(fs.readFileSync(file)) !== hash) modified = true;
  }
  return { state: modified ? 'modified' : 'unmodified', version: record ? record.version : undefined };
}

function parseVersion(text) {
  const m = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?/.exec(String(text));
  return m ? { nums: [Number(m[1]), Number(m[2]), Number(m[3])], pre: m[4] ? m[4].split('.') : [] } : null;
}

// -1, 0 or 1 (semver order, pre-releases before their release), or null when either is not a version.
function compareVersions(a, b) {
  const x = parseVersion(a);
  const y = parseVersion(b);
  if (!x || !y) return null;
  for (let i = 0; i < 3; i++) if (x.nums[i] !== y.nums[i]) return x.nums[i] < y.nums[i] ? -1 : 1;
  if (!x.pre.length || !y.pre.length) return x.pre.length === y.pre.length ? 0 : x.pre.length ? -1 : 1;
  for (let i = 0; i < Math.min(x.pre.length, y.pre.length); i++) {
    const p = x.pre[i];
    const q = y.pre[i];
    if (p === q) continue;
    const pn = /^\d+$/.test(p);
    const qn = /^\d+$/.test(q);
    if (pn && qn) return Number(p) < Number(q) ? -1 : 1;
    if (pn) return -1;
    if (qn) return 1;
    return p < q ? -1 : 1;
  }
  return Math.sign(x.pre.length - y.pre.length);
}

// The path itself when it is a symlink (not followed), else null.
function symlinkAt(file) {
  try {
    return fs.lstatSync(file).isSymbolicLink() ? file : null;
  } catch {
    return null;
  }
}

// Returns { code, lines }. Writes nothing when it refuses.
function install({ project = false, force = false, cwd = process.cwd(), home = os.homedir(), root = PACKAGE_ROOT } = {}) {
  const packaged = loadPackaged(root);
  const { manifest } = packaged;
  const dir = targetDir({ project, cwd, home });
  const shown = project ? path.join('.claude', 'skills', SKILL_NAME) : path.join('~', '.claude', 'skills', SKILL_NAME);
  const found = inspectInstalled(dir, packaged);

  const names = [...Object.keys(packaged.files), MANIFEST_FILE];
  const links = [dir, ...names.map((name) => path.join(dir, name))].filter(symlinkAt);
  if (links.length && !force) {
    return {
      code: 1,
      lines: [
        `${shown} contains a symbolic link, so nothing was written (it could write outside the skills directory).`,
        'Remove the link, or run again with --force to replace it with a real file or directory.',
      ],
    };
  }

  if (found.state === 'modified' && !force) {
    return {
      code: 1,
      lines: [
        `${shown} has been modified, so it was left alone.`,
        'Run again with --force to overwrite it (your edits are lost), or move your copy aside first.',
      ],
    };
  }

  const lines = [];
  if (found.state === 'none') {
    lines.push(`Installing mcpgrader skill ${manifest.version} to ${shown}`);
  } else {
    const order = found.version ? compareVersions(found.version, manifest.version) : null;
    const from = found.version || 'an unversioned copy';
    if (order === 0 && found.state === 'unmodified') {
      lines.push(`mcpgrader skill ${manifest.version} is already installed in ${shown}, up to date`);
    } else if (order === 1) {
      lines.push(`Replacing newer mcpgrader skill ${from} with ${manifest.version} in ${shown}`);
    } else {
      lines.push(`Updating mcpgrader skill ${from} → ${manifest.version} in ${shown}`);
    }
    if (found.state === 'modified') lines.push('The modified copy was overwritten because of --force.');
  }

  for (const link of links) fs.rmSync(link, { force: true });
  fs.mkdirSync(dir, { recursive: true });
  for (const [name, content] of Object.entries(packaged.files)) {
    fs.writeFileSync(path.join(dir, name), content);
  }
  fs.writeFileSync(path.join(dir, MANIFEST_FILE), JSON.stringify(manifest, null, 2) + '\n');

  lines.push(`Installed version: ${manifest.version}`);
  lines.push(`Supported mcpgrader CLI: ${manifest.cli} (report schema ${manifest.reportSchema})`);
  lines.push('Start a new agent session and ask it to grade your MCP server.');
  return { code: 0, lines };
}

// The text of SKILL.md, for agents that take a pasted skill.
function printSkill(root = PACKAGE_ROOT) {
  return loadPackaged(root).files['SKILL.md'].toString('utf8');
}

module.exports = { install, printSkill, loadPackaged, inspectInstalled, compareVersions, targetDir, sha256, MANIFEST_FILE };
