'use strict';

const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const { stage } = require('../scripts/stage.js');
const { compareVersions, MANIFEST_FILE } = require('../lib/installer.js');

const skillSource = path.join(__dirname, '..', '..', '..', 'skills', 'mcpgrader');
const skillPkg = JSON.parse(fs.readFileSync(path.join(skillSource, 'package.json'), 'utf8'));
const VERSION = skillPkg.version;

function tmp(label) {
  return fs.mkdtempSync(path.join(os.tmpdir(), `mcpgrader-skill-${label}-`));
}

// A staged copy of the package, as it is published, plus a fake home and project directory.
// The fake home has no agent config directories until a test makes them with `agent(...)`.
function setup() {
  const pkg = path.join(tmp('pkg'), 'skill');
  stage(pkg);
  const home = tmp('home');
  const project = tmp('project');
  fs.mkdirSync(path.join(project, '.git'));
  const run = (args, { cwd = project } = {}) =>
    spawnSync(process.execPath, [path.join(pkg, 'bin', 'mcpgrader-skill.js'), ...args], {
      cwd,
      env: { ...process.env, MCPGRADER_SKILL_HOME: home },
      encoding: 'utf8',
    });
  const agent = (...segments) => fs.mkdirSync(path.join(home, ...segments), { recursive: true });
  const dir = (base, root, name = 'mcpgrader') => path.join(base, root, 'skills', name);
  return {
    pkg,
    home,
    project,
    run,
    agent,
    agentsDir: dir(home, '.agents'),
    claudeDir: dir(home, '.claude'),
    clineDir: dir(home, '.cline'),
    installer: () => require(path.join(pkg, 'lib', 'installer.js')),
  };
}

// Makes a symlink, or skips the test where the OS will not allow it (Windows without the privilege).
function symlink(ctx, target, link) {
  try {
    fs.symlinkSync(target, link);
    return true;
  } catch (err) {
    if (err.code === 'EPERM' || err.code === 'EACCES') {
      ctx.skip('symbolic links are not allowed here');
      return false;
    }
    throw err;
  }
}

const exists = (dir) => fs.existsSync(path.join(dir, 'SKILL.md'));

test('stage ships the skill from skills/mcpgrader with its version', () => {
  const { pkg } = setup();
  const shipped = JSON.parse(fs.readFileSync(path.join(pkg, 'package.json'), 'utf8'));
  assert.equal(shipped.name, '@mcpgrader/skill');
  assert.equal(shipped.version, skillPkg.version);
  assert.equal(shipped.private, undefined);
  assert.equal(shipped.scripts, undefined);
  assert.deepEqual(fs.readFileSync(path.join(pkg, 'skill', 'SKILL.md')), fs.readFileSync(path.join(skillSource, 'SKILL.md')));
  const manifest = JSON.parse(fs.readFileSync(path.join(pkg, 'skill.json'), 'utf8'));
  assert.equal(manifest.cli, skillPkg.mcpgrader.cli);
  assert.equal(manifest.reportSchema, skillPkg.mcpgrader.reportSchema);
});

test('the source package is private so it cannot be published unstaged', () => {
  const source = JSON.parse(fs.readFileSync(path.join(__dirname, '..', 'package.json'), 'utf8'));
  assert.equal(source.private, true);
  assert.equal(source.version, '0.0.0-dev');
});

test('no agent detected: refuses and points at --agent and --list', () => {
  const { run, home } = setup();
  const result = run(['--yes']);
  assert.equal(result.status, 3);
  assert.match(result.stderr, /No supported coding agent was detected/);
  assert.deepEqual(fs.readdirSync(home), []);
});

test('detects each agent from its config directory and maps it to its skills directory', () => {
  const cases = [
    [['.claude'], 'claude', 'claude'],
    [['.codex'], 'codex', 'agents'],
    [['.copilot'], 'copilot', 'agents'],
    [['.config', 'opencode'], 'opencode', 'agents'],
    [['.gemini'], 'gemini', 'agents'],
    [['.config', 'amp'], 'amp', 'agents'],
    [['.roo'], 'roo', 'agents'],
    [['.cline'], 'cline', 'cline'],
  ];
  for (const [signal, name, target] of cases) {
    const t = setup();
    t.agent(...signal);
    const result = t.run(['--yes']);
    assert.equal(result.status, 0, `${name}: ${result.stderr}`);
    assert.match(result.stdout, new RegExp(`${name}\\s+~/\\.${target}/skills/mcpgrader\\s+install ${VERSION.replace(/\./g, '\\.')}`), name);
    const installed = { agents: t.agentsDir, claude: t.claudeDir, cline: t.clineDir };
    for (const [key, dir] of Object.entries(installed)) assert.equal(exists(dir), key === target, `${name}: ${key}`);
  }
});

test('an unverified signal (goose, windsurf, zed) is not auto-detected', () => {
  const t = setup();
  t.agent('.config', 'goose');
  t.agent('.codeium', 'windsurf');
  t.agent('.config', 'zed');
  const result = t.run(['--yes']);
  assert.equal(result.status, 3);
  assert.ok(!exists(t.agentsDir));
});

test('agents sharing a directory install it once, and the union of targets is installed', () => {
  const t = setup();
  t.agent('.codex');
  t.agent('.gemini');
  t.agent('.claude');
  const result = t.run(['--yes']);
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /codex, gemini\s+~\/\.agents\/skills\/mcpgrader\s+install/);
  assert.match(result.stdout, /claude\s+~\/\.claude\/skills\/mcpgrader\s+install/);
  assert.ok(exists(t.agentsDir) && exists(t.claudeDir) && !exists(t.clineDir));
  assert.deepEqual(fs.readFileSync(path.join(t.agentsDir, 'SKILL.md')), fs.readFileSync(path.join(skillSource, 'SKILL.md')));
  assert.ok(fs.existsSync(path.join(t.agentsDir, MANIFEST_FILE)));
  assert.ok(result.stdout.includes(`Supported mcpgrader CLI: ${skillPkg.mcpgrader.cli}`));
});

test('--agent skips detection, repeats, takes a comma list and installs only what it names', () => {
  const t = setup();
  t.agent('.claude');
  const result = t.run(['--agent', 'goose,zed', '--agent', 'cline']);
  assert.equal(result.status, 0, result.stderr);
  assert.ok(exists(t.agentsDir) && exists(t.clineDir) && !exists(t.claudeDir));
  assert.match(result.stdout, /goose, zed\s+~\/\.agents\/skills\/mcpgrader/);
});

test('--agent accepts a target name and rejects an unknown agent', () => {
  const t = setup();
  assert.equal(t.run(['--agent', 'agents']).status, 0);
  assert.ok(exists(t.agentsDir));
  const bad = t.run(['--agent', 'notanagent']);
  assert.equal(bad.status, 2);
  assert.match(bad.stderr, /unknown agent "notanagent"/);
  assert.equal(t.run(['--agent']).status, 2);
});

test('--all installs every target without asking and without detection', () => {
  const t = setup();
  const result = t.run(['--all']);
  assert.equal(result.status, 0, result.stderr);
  assert.ok(exists(t.agentsDir) && exists(t.claudeDir) && exists(t.clineDir));
});

test('--project installs under the git root, from a subdirectory, and leaves the home alone', () => {
  const t = setup();
  const sub = path.join(t.project, 'packages', 'server');
  fs.mkdirSync(sub, { recursive: true });
  const result = t.run(['--all', '--project'], { cwd: sub });
  assert.equal(result.status, 0, result.stderr);
  for (const root of ['.agents', '.claude', '.cline']) assert.ok(exists(path.join(t.project, root, 'skills', 'mcpgrader')), root);
  assert.ok(!fs.existsSync(path.join(sub, '.agents')));
  assert.match(result.stdout, /\.\/\.agents\/skills\/mcpgrader/);
  assert.deepEqual(fs.readdirSync(t.home), []);
});

test('--project without a git root uses the current directory, and detection still reads the home', () => {
  const t = setup();
  const bare = tmp('bare');
  t.agent('.codex');
  const result = t.run(['--project', '--yes'], { cwd: bare });
  assert.equal(result.status, 0, result.stderr);
  assert.ok(exists(path.join(bare, '.agents', 'skills', 'mcpgrader')));
  assert.ok(!exists(t.agentsDir));
});

test('without --yes, --agent or --all a non-TTY run refuses and writes nothing', () => {
  const t = setup();
  t.agent('.codex');
  const result = t.run([]);
  assert.equal(result.status, 2);
  assert.match(result.stderr, /Pass --yes/);
  assert.match(result.stdout, /~\/\.agents\/skills\/mcpgrader\s+install/);
  assert.ok(!exists(t.agentsDir));
});

test('on a TTY the plan is shown and a "y" proceeds, anything else cancels', async () => {
  const t = setup();
  t.agent('.codex');
  const { run } = t.installer();
  const base = { home: t.home, cwd: t.project, isTTY: true };
  let shown = [];
  const no = await run({ ...base, confirm: async (lines) => ((shown = lines), false) });
  assert.equal(no.code, 4);
  assert.match(no.lines[0], /Cancelled/);
  assert.ok(shown.some((l) => l.includes('install')));
  assert.ok(!exists(t.agentsDir));
  const yes = await run({ ...base, confirm: async () => true });
  assert.equal(yes.code, 0);
  assert.ok(exists(t.agentsDir));
});

test('a second run reports unchanged and does not ask', () => {
  const t = setup();
  t.agent('.codex');
  assert.equal(t.run(['--yes']).status, 0);
  const again = t.run([]);
  assert.equal(again.status, 0, again.stderr);
  assert.match(again.stdout, new RegExp(`unchanged \\(${VERSION.replace(/\./g, '\\.')}\\)`));
});

test('an older unmodified copy is updated, reporting old → new', () => {
  const t = setup();
  assert.equal(t.run(['--agent', 'codex']).status, 0);
  const recordPath = path.join(t.agentsDir, MANIFEST_FILE);
  const record = JSON.parse(fs.readFileSync(recordPath, 'utf8'));
  record.version = '0.0.1';
  fs.writeFileSync(recordPath, JSON.stringify(record));
  const result = t.run(['--agent', 'codex']);
  assert.equal(result.status, 0, result.stderr);
  assert.ok(result.stdout.includes(`update 0.0.1 → ${VERSION}`), result.stdout);
  assert.equal(JSON.parse(fs.readFileSync(recordPath, 'utf8')).version, VERSION);
});

test('refuses to overwrite a modified copy without --force, and overwrites with it', () => {
  const t = setup();
  assert.equal(t.run(['--agent', 'codex']).status, 0);
  const file = path.join(t.agentsDir, 'SKILL.md');
  fs.appendFileSync(file, '\nmy own note\n');
  const refused = t.run(['--agent', 'codex']);
  assert.equal(refused.status, 1);
  assert.match(refused.stdout, /skipped: modified/);
  assert.match(fs.readFileSync(file, 'utf8'), /my own note/);
  const forced = t.run(['--agent', 'codex', '--force']);
  assert.equal(forced.status, 0, forced.stderr);
  assert.doesNotMatch(fs.readFileSync(file, 'utf8'), /my own note/);
});

test('a modified target is skipped while the other targets are still installed', () => {
  const t = setup();
  assert.equal(t.run(['--agent', 'codex']).status, 0);
  fs.appendFileSync(path.join(t.agentsDir, 'SKILL.md'), 'edit');
  const result = t.run(['--agent', 'codex,claude']);
  assert.equal(result.status, 1);
  assert.ok(exists(t.claudeDir));
});

test('refuses to write through a symlinked skill file or directory without --force', (ctx) => {
  const t = setup();
  const outside = tmp('outside');
  fs.mkdirSync(t.claudeDir, { recursive: true });
  const target = path.join(outside, 'target.md');
  fs.writeFileSync(target, 'keep me');
  if (!symlink(ctx, target, path.join(t.claudeDir, 'SKILL.md'))) return;
  const refused = t.run(['--agent', 'claude']);
  assert.equal(refused.status, 1);
  assert.match(refused.stdout, /symbolic link/);
  assert.equal(fs.readFileSync(target, 'utf8'), 'keep me');
  assert.ok(fs.lstatSync(path.join(t.claudeDir, 'SKILL.md')).isSymbolicLink());

  const forced = t.run(['--agent', 'claude', '--force']);
  assert.equal(forced.status, 0, forced.stderr);
  assert.equal(fs.readFileSync(target, 'utf8'), 'keep me');
  assert.ok(!fs.lstatSync(path.join(t.claudeDir, 'SKILL.md')).isSymbolicLink());
  assert.deepEqual(fs.readFileSync(path.join(t.claudeDir, 'SKILL.md')), fs.readFileSync(path.join(skillSource, 'SKILL.md')));
});

test('a symlinked skill directory is refused, and replaced with --force', (ctx) => {
  const t = setup();
  const outside = tmp('outside-dir');
  fs.mkdirSync(path.dirname(t.agentsDir), { recursive: true });
  if (!symlink(ctx, outside, t.agentsDir)) return;
  const refused = t.run(['--agent', 'codex']);
  assert.equal(refused.status, 1);
  assert.deepEqual(fs.readdirSync(outside), []);

  const forced = t.run(['--agent', 'codex', '--force']);
  assert.equal(forced.status, 0, forced.stderr);
  assert.deepEqual(fs.readdirSync(outside), []);
  assert.ok(!fs.lstatSync(t.agentsDir).isSymbolicLink());
  assert.ok(exists(t.agentsDir));
});

test('a hand-copied SKILL.md that differs counts as modified', () => {
  const t = setup();
  fs.mkdirSync(t.agentsDir, { recursive: true });
  fs.writeFileSync(path.join(t.agentsDir, 'SKILL.md'), 'something else\n');
  assert.equal(t.run(['--agent', 'codex']).status, 1);
  assert.equal(t.run(['--agent', 'codex', '--force']).status, 0);
});

test('a hand-copied SKILL.md that is identical is updated without --force', () => {
  const t = setup();
  fs.mkdirSync(t.agentsDir, { recursive: true });
  fs.copyFileSync(path.join(skillSource, 'SKILL.md'), path.join(t.agentsDir, 'SKILL.md'));
  assert.equal(t.run(['--agent', 'codex']).status, 0);
  assert.ok(fs.existsSync(path.join(t.agentsDir, MANIFEST_FILE)));
});

test('--uninstall removes only what this tool installed, and drops the empty directory', () => {
  const t = setup();
  assert.equal(t.run(['--all']).status, 0);
  const other = path.join(path.dirname(t.agentsDir), 'other-skill');
  fs.mkdirSync(other);
  fs.writeFileSync(path.join(other, 'SKILL.md'), 'not ours');
  const result = t.run(['--uninstall', '--yes']);
  assert.equal(result.status, 0, result.stderr);
  assert.ok(!fs.existsSync(t.agentsDir) && !fs.existsSync(t.claudeDir) && !fs.existsSync(t.clineDir));
  assert.equal(fs.readFileSync(path.join(other, 'SKILL.md'), 'utf8'), 'not ours');
});

test('--uninstall without --yes, --agent or --all refuses off a TTY', () => {
  const t = setup();
  assert.equal(t.run(['--all']).status, 0);
  const result = t.run(['--uninstall']);
  assert.equal(result.status, 2);
  assert.ok(exists(t.agentsDir));
});

test('--uninstall leaves a folder with no record alone, and a modified copy without --force', () => {
  const t = setup();
  fs.mkdirSync(t.agentsDir, { recursive: true });
  fs.writeFileSync(path.join(t.agentsDir, 'SKILL.md'), 'hand made\n');
  const unrecorded = t.run(['--uninstall', '--agent', 'codex']);
  assert.equal(unrecorded.status, 1);
  assert.match(unrecorded.stdout, /not installed by mcpgrader-skill/);
  assert.ok(exists(t.agentsDir));

  assert.equal(t.run(['--agent', 'claude']).status, 0);
  fs.appendFileSync(path.join(t.claudeDir, 'SKILL.md'), 'edit');
  const refused = t.run(['--uninstall', '--agent', 'claude']);
  assert.equal(refused.status, 1);
  assert.match(refused.stdout, /skipped: modified/);
  assert.ok(exists(t.claudeDir));
  const forced = t.run(['--uninstall', '--agent', 'claude', '--force']);
  assert.equal(forced.status, 0, forced.stderr);
  assert.ok(!fs.existsSync(t.claudeDir));
});

test('--uninstall keeps files it did not install, and unlinks a symlinked directory only with --force', (ctx) => {
  const t = setup();
  assert.equal(t.run(['--agent', 'cline']).status, 0);
  fs.writeFileSync(path.join(t.clineDir, 'notes.txt'), 'mine');
  assert.equal(t.run(['--uninstall', '--agent', 'cline']).status, 0);
  assert.ok(!exists(t.clineDir));
  assert.equal(fs.readFileSync(path.join(t.clineDir, 'notes.txt'), 'utf8'), 'mine');

  const outside = tmp('outside-uninstall');
  assert.equal(t.run(['--agent', 'claude']).status, 0);
  fs.cpSync(t.claudeDir, outside, { recursive: true });
  fs.rmSync(t.claudeDir, { recursive: true });
  if (!symlink(ctx, outside, t.claudeDir)) return;
  assert.equal(t.run(['--uninstall', '--agent', 'claude']).status, 1);
  assert.ok(fs.existsSync(path.join(outside, 'SKILL.md')));
  assert.equal(t.run(['--uninstall', '--agent', 'claude', '--force']).status, 0);
  assert.ok(!fs.existsSync(t.claudeDir));
  assert.ok(fs.existsSync(path.join(outside, 'SKILL.md')));
});

test('--uninstall of something never installed says so and succeeds', () => {
  const t = setup();
  const result = t.run(['--uninstall', '--agent', 'codex']);
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /not installed/);
});

test('--list shows every agent with its paths, signal, and detection', () => {
  const t = setup();
  t.agent('.codex');
  const result = t.run(['--list']);
  assert.equal(result.status, 0, result.stderr);
  const rows = Object.fromEntries(result.stdout.split('\n').map((l) => [l.split(/\s+/)[0], l]));
  for (const name of ['claude', 'codex', 'copilot', 'cursor', 'rovodev', 'opencode', 'gemini', 'amp', 'roo', 'cline', 'goose', 'windsurf', 'zed']) assert.ok(rows[name], name);
  assert.match(rows.codex, /~\/\.agents\/skills\/mcpgrader\s+\.\/\.agents\/skills\/mcpgrader\s+~\/\.codex\s+inferred\s+yes/);
  assert.match(rows.claude, /~\/\.claude\/skills\/mcpgrader\s+\.\/\.claude\/skills\/mcpgrader\s+~\/\.claude\s+verified\s+no/);
  assert.match(rows.goose, /~\/\.config\/goose\s+unverified\s+not checked/);
  assert.match(rows.cursor, /~\/\.agents\/skills\/mcpgrader\s+\.\/\.agents\/skills\/mcpgrader\s+~\/\.cursor\s+verified\s+no/);
  assert.match(rows.rovodev, /~\/\.agents\/skills\/mcpgrader\s+\.\/\.agents\/skills\/mcpgrader\s+~\/\.rovodev\s+verified\s+no/);
  assert.ok(!exists(t.agentsDir));
});

test('Cursor and Rovo Dev are detected from their config directories and install into ~/.agents/skills', () => {
  for (const [dir, name] of [['.cursor', 'cursor'], ['.rovodev', 'rovodev']]) {
    const t = setup();
    t.agent(dir);
    const result = t.run(['--yes']);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, new RegExp(name));
    assert.ok(exists(t.agentsDir), name);
    assert.ok(!exists(t.claudeDir) && !exists(t.clineDir), name);
    const explicit = setup();
    assert.equal(explicit.run(['--agent', name]).status, 0, name);
    assert.ok(exists(explicit.agentsDir), name);
  }
});

test('--help documents every flag', () => {
  const result = setup().run(['--help']);
  assert.equal(result.status, 0);
  for (const flag of ['--agent', '--all', '--project', '--list', '--uninstall', '--force', '--yes', '--print', '--version']) {
    assert.ok(result.stdout.includes(flag), flag);
  }
});

test('--version prints the version and the CLI range', () => {
  const result = setup().run(['--version']);
  assert.equal(result.status, 0);
  assert.ok(result.stdout.includes(`${VERSION} (mcpgrader CLI ${skillPkg.mcpgrader.cli}`));
});


test('--print writes SKILL.md and installs nothing', () => {
  const { run, agentsDir, claudeDir } = setup();
  const result = run(['--print']);
  assert.equal(result.status, 0);
  assert.equal(result.stdout, fs.readFileSync(path.join(skillSource, 'SKILL.md'), 'utf8'));
  assert.ok(!fs.existsSync(agentsDir) && !fs.existsSync(claudeDir));
});

test('rejects an unknown argument', () => {
  const { run } = setup();
  const result = run(['--nope']);
  assert.equal(result.status, 2);
  assert.match(result.stderr, /unknown argument/);
});

test('an unstaged package says so instead of installing nothing', () => {
  const { run, pkg } = setup();
  fs.rmSync(path.join(pkg, 'skill.json'));
  const result = run(['--all']);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /not staged/);
});

test('compareVersions follows semver order', () => {
  assert.equal(compareVersions('0.1.0', '0.1.0'), 0);
  assert.equal(compareVersions('0.1.0', '0.2.0'), -1);
  assert.equal(compareVersions('1.0.0', '1.0.0-alpha.1'), 1);
  assert.equal(compareVersions('1.0.0-alpha.2', '1.0.0-alpha.10'), -1);
  assert.equal(compareVersions('x', '1.0.0'), null);
});

// A record on disk is not trusted: its file names are checked before anything is written or removed.
function plant(dir, files, extra = {}) {
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, MANIFEST_FILE), JSON.stringify({ name: 'mcpgrader', version: '0.0.1', files, ...extra }));
}

const sha = (text) => require('node:crypto').createHash('sha256').update(text).digest('hex');

test('uninstall ignores a record naming a file outside its folder', () => {
  const t = setup();
  const victim = path.join(path.dirname(t.agentsDir), 'victim.txt');
  fs.mkdirSync(path.dirname(t.agentsDir), { recursive: true });
  fs.writeFileSync(victim, 'keep');
  plant(t.agentsDir, { '../victim.txt': sha('keep') });
  const result = t.run(['--uninstall', '--agent', 'codex']);
  assert.equal(result.status, 1);
  assert.match(result.stdout, /not installed by mcpgrader-skill/);
  assert.equal(fs.readFileSync(victim, 'utf8'), 'keep');
  assert.ok(fs.existsSync(path.join(t.agentsDir, MANIFEST_FILE)));
});

test('uninstall and install ignore an absolute name, an unknown sibling and an empty files record', () => {
  const outside = path.join(tmp('abs'), 'abs.txt');
  fs.writeFileSync(outside, 'keep');
  const records = [{ [outside]: sha('keep') }, { 'notes.txt': sha('mine') }, { 'SKILL.md': sha('x'), 'notes.txt': sha('mine') }, {}];
  for (const files of records) {
    const t = setup();
    plant(t.agentsDir, files);
    fs.writeFileSync(path.join(t.agentsDir, 'notes.txt'), 'mine');
    fs.writeFileSync(path.join(t.agentsDir, 'SKILL.md'), 'user file');
    for (const args of [['--uninstall', '--agent', 'codex', '--force'], ['--agent', 'codex', '--force']]) {
      const result = t.run(args);
      assert.equal(result.status, 1, JSON.stringify(files) + args);
      assert.match(result.stdout, /not installed by mcpgrader-skill/);
    }
    assert.equal(fs.readFileSync(path.join(t.agentsDir, 'SKILL.md'), 'utf8'), 'user file');
    assert.equal(fs.readFileSync(path.join(t.agentsDir, 'notes.txt'), 'utf8'), 'mine');
    assert.equal(fs.readFileSync(outside, 'utf8'), 'keep');
  }
});

test('an update deletes a legacy file the old record listed and the new package no longer ships', async () => {
  const t = setup();
  const installer = t.installer();
  installer.LEGACY_FILES.push('OLD.md');
  try {
    plant(t.agentsDir, { 'SKILL.md': sha('old skill'), 'OLD.md': sha('old') });
    fs.writeFileSync(path.join(t.agentsDir, 'SKILL.md'), 'old skill');
    fs.writeFileSync(path.join(t.agentsDir, 'OLD.md'), 'old');
    fs.writeFileSync(path.join(t.agentsDir, 'mine.txt'), 'mine');
    const result = await installer.run({ home: t.home, cwd: t.project, agents: ['codex'] });
    assert.equal(result.code, 0, result.lines.join('\n'));
    assert.ok(!fs.existsSync(path.join(t.agentsDir, 'OLD.md')));
    assert.ok(fs.existsSync(path.join(t.agentsDir, 'mine.txt')));
    assert.deepEqual(fs.readFileSync(path.join(t.agentsDir, 'SKILL.md')), fs.readFileSync(path.join(skillSource, 'SKILL.md')));
  } finally {
    installer.LEGACY_FILES.pop();
  }
});

test('usage errors: empty --agent, --all with --agent, --list or --print with --uninstall, --force or --project', () => {
  const t = setup();
  for (const args of [['--agent', ','], ['--agent', ' '], ['--agent='], ['--all', '--agent', 'codex'], ['--list', '--uninstall'], ['--list', '--force'], ['--print', '--project'], ['--print', '--uninstall']]) {
    const result = t.run(args);
    assert.equal(result.status, 2, args.join(' '));
  }
  assert.deepEqual(fs.readdirSync(t.home), []);
});

test('exit codes: 0 nothing to do, 1 skipped, 2 refusal, 3 none detected, 4 cancelled, and --help lists them', () => {
  const t = setup();
  assert.equal(t.run(['--agent', 'codex']).status, 0);
  assert.equal(t.run(['--agent', 'codex']).status, 0);
  fs.appendFileSync(path.join(t.agentsDir, 'SKILL.md'), 'x');
  assert.equal(t.run(['--agent', 'codex']).status, 1);
  const bare = setup();
  assert.equal(bare.run(['--yes']).status, 3);
  bare.agent('.codex');
  assert.equal(bare.run([]).status, 2);
  assert.match(t.run(['--help']).stdout, /exit codes: 0 .*1 .*2 .*3 .*4 /s);
});

test('a target that fails to write is reported, the others still install, and the exit code is 1', () => {
  const t = setup();
  fs.mkdirSync(path.join(t.home, '.claude'));
  fs.writeFileSync(path.dirname(t.claudeDir), 'a file where the skills folder should go');
  const result = t.run(['--agent', 'claude,cline']);
  assert.equal(result.status, 1);
  assert.match(result.stdout, /claude .*failed:/);
  assert.ok(exists(t.clineDir));
});

test('--project never treats the home directory as the project root', () => {
  const t = setup();
  fs.mkdirSync(path.join(t.home, '.git'));
  const work = path.join(t.home, 'work');
  fs.mkdirSync(work);
  const result = t.run(['--project', '--agent', 'codex'], { cwd: work });
  assert.equal(result.status, 0, result.stderr);
  assert.ok(exists(path.join(work, '.agents', 'skills', 'mcpgrader')));
  assert.ok(!exists(t.agentsDir));
  const home = t.run(['--project', '--agent', 'codex'], { cwd: t.home });
  assert.equal(home.status, 2);
  assert.ok(!exists(t.agentsDir));
});
