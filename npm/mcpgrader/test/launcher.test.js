'use strict';

const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');

const launcher = path.join(__dirname, '..', 'bin', 'mcpgrader.js');
const platformKey = `${process.platform}-${process.arch}`;
const exeName = process.platform === 'win32' ? 'mcpgrader.exe' : 'mcpgrader';
const supported = ['darwin-arm64', 'darwin-x64', 'linux-arm64', 'linux-x64', 'win32-x64'].includes(platformKey);

// A fake platform package whose "binary" is node itself, so the arguments given to the
// launcher are node's own: `-e <script> <args...>`.
function makeNodePath() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'mcpgrader-launcher-'));
  const bin = path.join(root, 'node_modules', '@mcpgrader', platformKey, 'bin');
  fs.mkdirSync(bin, { recursive: true });
  fs.writeFileSync(
    path.join(bin, '..', 'package.json'),
    JSON.stringify({ name: `@mcpgrader/${platformKey}`, version: '0.0.0' })
  );
  const target = path.join(bin, exeName);
  if (process.platform === 'win32') {
    fs.copyFileSync(process.execPath, target);
  } else {
    fs.symlinkSync(process.execPath, target);
  }
  return { root, nodePath: path.join(root, 'node_modules') };
}

function run(args, nodePath) {
  const env = { ...process.env, NODE_PATH: nodePath };
  return spawnSync(process.execPath, [launcher, ...args], { env, encoding: 'utf8' });
}

test('passes arguments through and returns the exit code', { skip: !supported }, () => {
  const { root, nodePath } = makeNodePath();
  try {
    const script = 'console.log(JSON.stringify(process.argv.slice(1))); process.exit(7)';
    const result = run(['-e', script, 'check', '--fail-under', 'B', 'with space'], nodePath);
    assert.equal(result.status, 7);
    assert.deepEqual(JSON.parse(result.stdout), ['check', '--fail-under', 'B', 'with space']);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('passes stdin and stderr through', { skip: !supported }, () => {
  const { root, nodePath } = makeNodePath();
  try {
    const script = "process.stdin.pipe(process.stdout); console.error('oops')";
    const env = { ...process.env, NODE_PATH: nodePath };
    const result = spawnSync(process.execPath, [launcher, '-e', script], { env, input: 'hello', encoding: 'utf8' });
    assert.equal(result.status, 0);
    assert.equal(result.stdout, 'hello');
    assert.match(result.stderr, /oops/);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('re-raises the signal that ended the binary', { skip: !supported || process.platform === 'win32' }, () => {
  const { root, nodePath } = makeNodePath();
  try {
    const result = run(['-e', "process.kill(process.pid, 'SIGTERM'); setTimeout(() => {}, 10000)"], nodePath);
    assert.equal(result.signal, 'SIGTERM');
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('prints the install help and exits 1 when the platform package is missing', () => {
  const empty = fs.mkdtempSync(path.join(os.tmpdir(), 'mcpgrader-launcher-empty-'));
  try {
    const result = run(['--version'], path.join(empty, 'node_modules'));
    assert.equal(result.status, 1);
    assert.equal(result.stdout, '');
    assert.match(result.stderr, /mcpgrader:/);
    assert.match(result.stderr, /curl -fsSL https:\/\/raw\.githubusercontent\.com\/mcpgrader\/mcpgrader\/main\/install\.sh \| sh/);
    assert.match(result.stderr, /cargo install mcpgrader/);
  } finally {
    fs.rmSync(empty, { recursive: true, force: true });
  }
});
