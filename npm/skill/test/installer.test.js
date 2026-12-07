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

function tmp(label) {
  return fs.mkdtempSync(path.join(os.tmpdir(), `mcpgrader-skill-${label}-`));
}

// A staged copy of the package, as it is published, plus a fake home and project directory.
function setup() {
  const pkg = path.join(tmp('pkg'), 'skill');
  stage(pkg);
  const home = tmp('home');
  const project = tmp('project');
  const run = (args, { cwd = project } = {}) =>
    spawnSync(process.execPath, [path.join(pkg, 'bin', 'mcpgrader-skill.js'), ...args], {
      cwd,
      env: { ...process.env, HOME: home, USERPROFILE: home },
      encoding: 'utf8',
    });
  return { pkg, home, project, run, user: path.join(home, '.claude', 'skills', 'mcpgrader') };
}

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

test('installs to the user skills directory and reports version and CLI range', () => {
  const { run, user } = setup();
  const result = run([]);
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(fs.readFileSync(path.join(user, 'SKILL.md')), fs.readFileSync(path.join(skillSource, 'SKILL.md')));
  assert.ok(fs.existsSync(path.join(user, MANIFEST_FILE)));
  assert.match(result.stdout, new RegExp(`Installed version: ${skillPkg.version.replace(/\./g, '\\.')}`));
  assert.ok(result.stdout.includes(`Supported mcpgrader CLI: ${skillPkg.mcpgrader.cli}`));
});

test('--project installs to ./.claude/skills/mcpgrader and leaves the home alone', () => {
  const { run, project, user } = setup();
  const result = run(['--project']);
  assert.equal(result.status, 0, result.stderr);
  assert.ok(fs.existsSync(path.join(project, '.claude', 'skills', 'mcpgrader', 'SKILL.md')));
  assert.ok(!fs.existsSync(user));
});

test('a second run is a no-op that says it is up to date', () => {
  const { run } = setup();
  assert.equal(run([]).status, 0);
  const again = run([]);
  assert.equal(again.status, 0);
  assert.match(again.stdout, /already installed/);
});

test('refuses to overwrite a modified copy without --force, and overwrites with it', () => {
  const { run, user } = setup();
  assert.equal(run([]).status, 0);
  const file = path.join(user, 'SKILL.md');
  fs.appendFileSync(file, '\nmy own note\n');
  const refused = run([]);
  assert.equal(refused.status, 1);
  assert.match(refused.stderr, /modified/);
  assert.match(fs.readFileSync(file, 'utf8'), /my own note/);
  const forced = run(['--force']);
  assert.equal(forced.status, 0, forced.stderr);
  assert.doesNotMatch(fs.readFileSync(file, 'utf8'), /my own note/);
});

test('refuses to write through a symlinked skill file or directory without --force', () => {
  const { run, user } = setup();
  const outside = tmp('outside');
  fs.mkdirSync(user, { recursive: true });
  const target = path.join(outside, 'target.md');
  fs.writeFileSync(target, 'keep me');
  fs.symlinkSync(target, path.join(user, 'SKILL.md'));
  const refused = run([]);
  assert.equal(refused.status, 1);
  assert.match(refused.stdout + refused.stderr, /symbolic link/);
  assert.equal(fs.readFileSync(target, 'utf8'), 'keep me');
  assert.ok(fs.lstatSync(path.join(user, 'SKILL.md')).isSymbolicLink());

  const forced = run(['--force']);
  assert.equal(forced.status, 0, forced.stderr);
  assert.equal(fs.readFileSync(target, 'utf8'), 'keep me');
  assert.ok(!fs.lstatSync(path.join(user, 'SKILL.md')).isSymbolicLink());
  assert.deepEqual(fs.readFileSync(path.join(user, 'SKILL.md')), fs.readFileSync(path.join(skillSource, 'SKILL.md')));
});

test('a symlinked skill directory is refused, and replaced with --force', () => {
  const { run, user } = setup();
  const outside = tmp('outside-dir');
  fs.mkdirSync(path.dirname(user), { recursive: true });
  fs.symlinkSync(outside, user);
  const refused = run([]);
  assert.equal(refused.status, 1);
  assert.deepEqual(fs.readdirSync(outside), []);

  const forced = run(['--force']);
  assert.equal(forced.status, 0, forced.stderr);
  assert.deepEqual(fs.readdirSync(outside), []);
  assert.ok(!fs.lstatSync(user).isSymbolicLink());
  assert.ok(fs.existsSync(path.join(user, 'SKILL.md')));
});

test('a hand-copied SKILL.md that differs counts as modified', () => {
  const { run, user } = setup();
  fs.mkdirSync(user, { recursive: true });
  fs.writeFileSync(path.join(user, 'SKILL.md'), 'something else\n');
  assert.equal(run([]).status, 1);
  assert.equal(run(['--force']).status, 0);
});

test('a hand-copied SKILL.md that is identical is updated without --force', () => {
  const { run, user } = setup();
  fs.mkdirSync(user, { recursive: true });
  fs.copyFileSync(path.join(skillSource, 'SKILL.md'), path.join(user, 'SKILL.md'));
  assert.equal(run([]).status, 0);
  assert.ok(fs.existsSync(path.join(user, MANIFEST_FILE)));
});

test('prints "Updating X → Y" over an older unmodified copy', () => {
  const { run, user } = setup();
  assert.equal(run([]).status, 0);
  const recordPath = path.join(user, MANIFEST_FILE);
  const record = JSON.parse(fs.readFileSync(recordPath, 'utf8'));
  record.version = '0.0.1';
  fs.writeFileSync(recordPath, JSON.stringify(record));
  const result = run([]);
  assert.equal(result.status, 0, result.stderr);
  assert.ok(result.stdout.includes(`Updating mcpgrader skill 0.0.1 → ${skillPkg.version}`), result.stdout);
});

test('--print writes SKILL.md and installs nothing', () => {
  const { run, user } = setup();
  const result = run(['--print']);
  assert.equal(result.status, 0);
  assert.equal(result.stdout, fs.readFileSync(path.join(skillSource, 'SKILL.md'), 'utf8'));
  assert.ok(!fs.existsSync(user));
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
  const result = run([]);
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
