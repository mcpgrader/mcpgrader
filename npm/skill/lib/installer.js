'use strict';

// Copies the packaged skill into a skills directory. Node built-ins only.

const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const { TARGETS, AGENTS, posix } = require('./agents.js');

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

// The home directory. MCPGRADER_SKILL_HOME overrides it (tests; os.homedir() ignores HOME on Windows).
function homeDir() {
  return process.env.MCPGRADER_SKILL_HOME || os.homedir();
}

// The nearest ancestor of cwd holding a .git entry, else cwd itself.
function projectRoot(cwd) {
  let dir = path.resolve(cwd);
  for (;;) {
    if (fs.existsSync(path.join(dir, '.git'))) return dir;
    const parent = path.dirname(dir);
    if (parent === dir) return path.resolve(cwd);
    dir = parent;
  }
}

function targetDir({ target, project, cwd, home }) {
  const base = project ? projectRoot(cwd) : home;
  return path.join(base, ...TARGETS[target], SKILL_NAME);
}

function shownPath({ target, project }) {
  return posix([project ? '.' : '~', ...TARGETS[target], SKILL_NAME]);
}

function detected(agent, home) {
  return agent.verified && fs.existsSync(path.join(home, ...agent.signal));
}

const AGENT_NAMES = AGENTS.map((a) => a.name);
const TARGET_NAMES = Object.keys(TARGETS);

// Turns --agent values and --all into [{ target, labels }]. Throws a usage error on an unknown name.
// source is 'agents' (named), 'all' or 'detected'. Targets come out in the order of TARGETS.
function selectTargets({ agents = [], all = false, home }) {
  const labels = new Map(TARGET_NAMES.map((t) => [t, []]));
  const add = (target, label) => {
    if (!labels.get(target).includes(label)) labels.get(target).push(label);
  };
  let source = 'detected';
  if (all) {
    source = 'all';
    for (const a of AGENTS) add(a.target, a.name);
  } else if (agents.length) {
    source = 'agents';
    for (const name of agents) {
      const agent = AGENTS.find((a) => a.name === name);
      if (agent) add(agent.target, agent.name);
      else if (TARGETS[name]) add(name, name);
      else {
        const err = new Error(`unknown agent "${name}". Known agents: ${AGENT_NAMES.join(', ')}. Targets: ${TARGET_NAMES.join(', ')}.`);
        err.usage = true;
        throw err;
      }
    }
  } else {
    for (const a of AGENTS) if (detected(a, home)) add(a.target, a.name);
  }
  const selected = TARGET_NAMES.filter((t) => labels.get(t).length).map((t) => ({ target: t, labels: labels.get(t) }));
  return { source, selected };
}

function readRecord(dir) {
  try {
    return JSON.parse(fs.readFileSync(path.join(dir, MANIFEST_FILE), 'utf8'));
  } catch {
    return null;
  }
}

// One entry per selected target: where, what is there, and what an install would do.
function planInstall({ selected, project, force, cwd, home, packaged }) {
  const { manifest } = packaged;
  const names = [...Object.keys(packaged.files), MANIFEST_FILE];
  return selected.map(({ target, labels }) => {
    const dir = targetDir({ target, project, cwd, home });
    const entry = { target, labels, dir, shown: shownPath({ target, project }) };
    const found = inspectInstalled(dir, packaged);
    entry.links = [dir, ...names.map((name) => path.join(dir, name))].filter(symlinkAt);
    if (entry.links.length && !force) return { ...entry, action: 'skipped', text: 'skipped: contains a symbolic link (use --force to replace it)' };
    if (found.state === 'modified' && !force) return { ...entry, action: 'skipped', text: 'skipped: modified after install (use --force to overwrite)' };
    if (found.state === 'none') return { ...entry, action: 'install', text: `install ${manifest.version}` };
    const from = found.version || 'an unversioned copy';
    const order = found.version ? compareVersions(found.version, manifest.version) : null;
    if (order === 0 && found.state === 'unmodified') return { ...entry, action: 'unchanged', text: `unchanged (${manifest.version})` };
    const note = found.state === 'modified' ? ', modified copy overwritten' : '';
    if (order === 1) return { ...entry, action: 'update', text: `replace newer ${from} with ${manifest.version}${note}` };
    return { ...entry, action: 'update', text: `update ${from} → ${manifest.version}${note}` };
  });
}

function writeTarget(entry, packaged) {
  for (const link of entry.links) fs.rmSync(link, { force: true });
  fs.mkdirSync(entry.dir, { recursive: true });
  for (const [name, content] of Object.entries(packaged.files)) {
    fs.writeFileSync(path.join(entry.dir, name), content);
  }
  fs.writeFileSync(path.join(entry.dir, MANIFEST_FILE), JSON.stringify(packaged.manifest, null, 2) + '\n');
}

// One entry per selected target for an uninstall. Only a folder with our record is ever removed.
function planUninstall({ selected, project, force, cwd, home }) {
  return selected.map(({ target, labels }) => {
    const dir = targetDir({ target, project, cwd, home });
    const entry = { target, labels, dir, shown: shownPath({ target, project }) };
    if (!fs.existsSync(dir) && !symlinkAt(dir)) return { ...entry, action: 'absent', text: 'not installed' };
    const record = readRecord(dir);
    if (!record || !record.files) return { ...entry, action: 'skipped', text: 'skipped: not installed by mcpgrader-skill (no record), left alone' };
    entry.record = record;
    const names = [...Object.keys(record.files), MANIFEST_FILE];
    entry.links = [dir, ...names.map((name) => path.join(dir, name))].filter(symlinkAt);
    if (entry.links.length && !force) return { ...entry, action: 'skipped', text: 'skipped: contains a symbolic link (use --force)' };
    let modified = false;
    for (const [name, hash] of Object.entries(record.files)) {
      const file = path.join(dir, name);
      if (!fs.existsSync(file) || sha256(fs.readFileSync(file)) !== hash) modified = true;
    }
    if (modified && !force) return { ...entry, action: 'skipped', text: 'skipped: modified after install (use --force to remove it)' };
    return { ...entry, action: 'remove', text: `remove ${record.version || 'unversioned copy'}${modified ? ', modified copy' : ''}` };
  });
}

function removeTarget(entry) {
  if (symlinkAt(entry.dir)) {
    fs.rmSync(entry.dir, { force: true });
    return;
  }
  for (const name of [...Object.keys(entry.record.files), MANIFEST_FILE]) fs.rmSync(path.join(entry.dir, name), { force: true });
  if (fs.readdirSync(entry.dir).length === 0) fs.rmdirSync(entry.dir);
}

function describePlan(plan) {
  const labelWidth = Math.max(...plan.map((e) => e.labels.join(', ').length));
  const pathWidth = Math.max(...plan.map((e) => e.shown.length));
  return plan.map((e) => `  ${e.labels.join(', ').padEnd(labelWidth)}  ${e.shown.padEnd(pathWidth)}  ${e.text}`);
}

const WRITES = new Set(['install', 'update', 'remove']);

// Installs or uninstalls. Returns { code, lines, stderr } (stderr lines are errors). Writes nothing when
// it refuses or when the user does not confirm. isTTY and confirm (async, shows the plan lines and asks
// "Proceed?") are injected. Without a named agent, --all or --yes, a TTY is asked first and anything else refuses.
async function run({
  agents = [],
  all = false,
  project = false,
  force = false,
  yes = false,
  uninstall = false,
  cwd = process.cwd(),
  home = homeDir(),
  root = PACKAGE_ROOT,
  isTTY = false,
  confirm = async () => false,
} = {}) {
  const packaged = loadPackaged(root);
  const { manifest } = packaged;
  let selection;
  try {
    // An uninstall without a named agent looks at every target for our record.
    selection = selectTargets({ agents, all: all || (uninstall && !agents.length), home });
  } catch (err) {
    if (err.usage) return { code: 2, lines: [], stderr: [`mcpgrader-skill: ${err.message}`] };
    throw err;
  }
  if (!selection.selected.length) {
    return {
      code: 1,
      lines: [],
      stderr: [
        'No supported coding agent was detected (looked for the config directories listed by --list).',
        'Name one with --agent <name> (repeatable), or use --all. See --list.',
      ],
    };
  }

  const plan = uninstall ? planUninstall({ ...selection, project, force, cwd, home }) : planInstall({ selected: selection.selected, project, force, cwd, home, packaged });
  const lines = [uninstall ? 'mcpgrader skill uninstall' : `mcpgrader skill ${manifest.version}`, ...describePlan(plan)];
  const skipped = plan.filter((e) => e.action === 'skipped');
  const todo = plan.filter((e) => WRITES.has(e.action));

  let shown = lines;
  if (todo.length && !agents.length && !all && !yes) {
    if (!isTTY) {
      return { code: 2, lines, stderr: ['Nothing was changed. Pass --yes to proceed without asking, or name the agents with --agent or --all.'] };
    }
    if (!(await confirm(lines))) return { code: 1, lines: ['Cancelled. Nothing was changed.'], stderr: [] };
    shown = [];
  }

  const out = [];
  for (const entry of todo) {
    if (uninstall) removeTarget(entry);
    else writeTarget(entry, packaged);
  }
  if (!uninstall && todo.length) {
    out.push(`Installed version: ${manifest.version}`);
    out.push(`Supported mcpgrader CLI: ${manifest.cli} (report schema ${manifest.reportSchema})`);
    out.push('Start a new agent session and ask it to grade your MCP server.');
  }
  return { code: skipped.length ? 1 : 0, lines: [...shown, ...out], stderr: [] };
}

// The supported agents, where each reads skills, and whether it is detected here.
function list({ home = homeDir() } = {}) {
  const rows = AGENTS.map((a) => ({
    agent: a.name,
    user: shownPath({ target: a.target, project: false }),
    project: shownPath({ target: a.target, project: true }),
    signal: `~/${posix(a.signal)}`,
    verified: a.verified ? 'verified' : 'unverified',
    detected: a.verified ? (detected(a, home) ? 'yes' : 'no') : 'not checked',
  }));
  const head = { agent: 'agent', user: 'user path', project: 'project path', signal: 'detected by', verified: 'signal', detected: 'detected' };
  const all = [head, ...rows];
  const width = (key) => Math.max(...all.map((r) => r[key].length));
  const fmt = (r) => Object.keys(head).map((k) => r[k].padEnd(width(k))).join('  ').trimEnd();
  return [
    ...all.map(fmt),
    '',
    'An unverified signal is not used to detect the agent. Install for it with --agent <name> or --all.',
    'Cursor has no target of its own: it reportedly reads ~/.agents/skills (unverified), so --agent codex (or any agent that shares it) covers it.',
  ];
}

// The text of SKILL.md, for agents that take a pasted skill.
function printSkill(root = PACKAGE_ROOT) {
  return loadPackaged(root).files['SKILL.md'].toString('utf8');
}

module.exports = { run, list, printSkill, loadPackaged, inspectInstalled, compareVersions, targetDir, projectRoot, homeDir, sha256, MANIFEST_FILE };
