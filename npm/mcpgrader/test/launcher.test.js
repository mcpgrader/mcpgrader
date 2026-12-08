'use strict';

const { test } = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawn, spawnSync } = require('node:child_process');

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

test(
  'forwards SIGTERM to the binary instead of orphaning it',
  { skip: !supported || process.platform === 'win32' },
  async () => {
    const { root, nodePath } = makeNodePath();
    const pidFile = path.join(root, 'child.pid');
    try {
      const script = `require('fs').writeFileSync(${JSON.stringify(pidFile)}, String(process.pid)); setTimeout(() => {}, 60000)`;
      const env = { ...process.env, NODE_PATH: nodePath };
      const launcherProcess = spawn(process.execPath, [launcher, '-e', script], { env, stdio: 'ignore' });
      const closed = new Promise((resolve) => launcherProcess.on('close', (code, signal) => resolve({ code, signal })));

      const deadline = Date.now() + 10000;
      while (!fs.existsSync(pidFile) || fs.readFileSync(pidFile, 'utf8') === '') {
        assert.ok(Date.now() < deadline, 'the binary did not start');
        await new Promise((r) => setTimeout(r, 50));
      }
      const childPid = Number(fs.readFileSync(pidFile, 'utf8'));

      launcherProcess.kill('SIGTERM');
      const { signal } = await closed;
      assert.equal(signal, 'SIGTERM');

      let alive = true;
      for (let i = 0; i < 50 && alive; i++) {
        try {
          process.kill(childPid, 0);
          await new Promise((r) => setTimeout(r, 50));
        } catch {
          alive = false;
        }
      }
      if (alive) process.kill(childPid, 'SIGKILL');
      assert.equal(alive, false, 'the binary is still running after the launcher was terminated');
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  }
);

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

// --- platform resolution, unsupported platforms and spawn errors -------------------------------------
//
// These run the launcher with test-support/mock-env.js preloaded, so process.platform and process.arch
// report another system and spawn is a fake that prints the binary path the launcher resolved. They
// need no real binary and work on every host.

const mockEnv = path.join(__dirname, '..', 'test-support', 'mock-env.js');

// A node_modules with a package for every given key; each holds bin/<exe> (a plain file, never run).
function makePackages(keys) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'mcpgrader-platforms-'));
  for (const key of keys) {
    const bin = path.join(root, 'node_modules', '@mcpgrader', key, 'bin');
    fs.mkdirSync(bin, { recursive: true });
    fs.writeFileSync(path.join(bin, '..', 'package.json'), JSON.stringify({ name: `@mcpgrader/${key}`, version: '0.0.0' }));
    fs.writeFileSync(path.join(bin, key.startsWith('win32') ? 'mcpgrader.exe' : 'mcpgrader'), 'fake');
  }
  return { root, nodePath: path.join(root, 'node_modules') };
}

function runMocked({ platform, arch, spawn, nodePath, args = ['--version'] }) {
  const env = { ...process.env, NODE_PATH: nodePath, MCPGRADER_MOCK_PLATFORM: platform, MCPGRADER_MOCK_ARCH: arch };
  if (spawn) env.MCPGRADER_MOCK_SPAWN = spawn;
  return spawnSync(process.execPath, ['--require', mockEnv, launcher, ...args], { env, encoding: 'utf8' });
}

const ALL_KEYS = ['darwin-arm64', 'darwin-x64', 'linux-arm64', 'linux-x64', 'win32-x64'];

for (const key of ALL_KEYS) {
  const [platform, arch] = key.split('-');
  test(`resolves ${key} to @mcpgrader/${key}`, () => {
    // Every package is installed, so only the right key can produce the right path.
    const { root, nodePath } = makePackages(ALL_KEYS);
    try {
      const result = runMocked({ platform, arch, spawn: 'ok', nodePath, args: ['check', '--fail-under', 'B'] });
      assert.equal(result.status, 0, result.stderr);
      const { binary, args } = JSON.parse(result.stdout);
      const exe = platform === 'win32' ? 'mcpgrader.exe' : 'mcpgrader';
      assert.equal(fs.realpathSync(binary), fs.realpathSync(path.join(nodePath, '@mcpgrader', key, 'bin', exe)));
      assert.deepEqual(args, ['check', '--fail-under', 'B']);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
}

test('on win32 the launcher looks for mcpgrader.exe, elsewhere for mcpgrader', () => {
  // A win32 package that only has `mcpgrader` and a linux package that only has `mcpgrader.exe`.
  const { root, nodePath } = makePackages([]);
  try {
    for (const [key, wrongExe] of [['win32-x64', 'mcpgrader'], ['linux-x64', 'mcpgrader.exe']]) {
      const bin = path.join(nodePath, '@mcpgrader', key, 'bin');
      fs.mkdirSync(bin, { recursive: true });
      fs.writeFileSync(path.join(bin, wrongExe), 'fake');
      const [platform, arch] = key.split('-');
      const result = runMocked({ platform, arch, spawn: 'ok', nodePath });
      assert.equal(result.status, 1, `${key} must not resolve ${wrongExe}`);
      assert.match(result.stderr, new RegExp(`the platform package @mcpgrader/${key} is not installed`));
    }
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

for (const [platform, arch] of [
  ['win32', 'arm64'],
  ['win32', 'ia32'],
  ['linux', 'ia32'],
  ['linux', 's390x'],
  ['linux', 'ppc64'],
  ['freebsd', 'x64'],
  ['darwin', 'ia32'],
  ['aix', 'ppc64'],
]) {
  test(`${platform}-${arch} is reported as unsupported, with the supported list and the install help`, () => {
    // Even with every package present, an unknown key must fail, and must not start anything.
    const { root, nodePath } = makePackages(ALL_KEYS);
    try {
      const result = runMocked({ platform, arch, spawn: 'ok', nodePath });
      assert.equal(result.status, 1);
      assert.equal(result.stdout, '', 'nothing may be started on an unsupported platform');
      assert.match(result.stderr, new RegExp(`^mcpgrader: no prebuilt binary for ${platform}-${arch}\\. Supported: ${ALL_KEYS.join(', ')}\\.`));
      assert.match(result.stderr, /install\.sh \| sh/);
      assert.match(result.stderr, /cargo install mcpgrader --locked/);
      assert.match(result.stderr, /github\.com\/mcpgrader\/mcpgrader\/releases/);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
}

for (const key of ALL_KEYS) {
  const [platform, arch] = key.split('-');
  test(`${key} without its package says which package is missing and why`, () => {
    // The other four packages are installed: only the matching one counts.
    const { root, nodePath } = makePackages(ALL_KEYS.filter((k) => k !== key));
    try {
      const result = runMocked({ platform, arch, spawn: 'ok', nodePath });
      assert.equal(result.status, 1);
      assert.equal(result.stdout, '');
      assert.match(result.stderr, new RegExp(`^mcpgrader: the platform package @mcpgrader/${key} is not installed\\. `));
      assert.match(result.stderr, /--omit=optional/);
      assert.match(result.stderr, /Alpine/);
      assert.match(result.stderr, /cargo install mcpgrader --locked/);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
}

for (const code of ['ENOENT', 'EACCES']) {
  test(`a spawn error (${code}) names the binary, prints the install help and exits 1`, () => {
    const { root, nodePath } = makePackages(['linux-x64']);
    try {
      const result = runMocked({ platform: 'linux', arch: 'x64', spawn: `error:${code}`, nodePath });
      assert.equal(result.status, 1);
      const { binary } = JSON.parse(result.stdout);
      assert.ok(result.stderr.includes(`mcpgrader: could not run ${binary}: spawn ${binary} ${code}`), result.stderr);
      assert.match(result.stderr, /cargo install mcpgrader --locked/);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
}

test(
  'a binary that is not executable fails with the launcher message, not a stack trace',
  { skip: !supported || process.platform === 'win32' },
  () => {
    // Real spawn, real EACCES: the package is found, but the file has no execute bit.
    const { root, nodePath } = makePackages([platformKey]);
    try {
      fs.chmodSync(path.join(nodePath, '@mcpgrader', platformKey, 'bin', exeName), 0o644);
      const result = run(['--version'], nodePath);
      assert.equal(result.status, 1);
      assert.match(result.stderr, /^mcpgrader: could not run .*EACCES/);
      assert.doesNotMatch(result.stderr, /at .*\.js:\d+/, 'no stack trace');
      assert.match(result.stderr, /cargo install mcpgrader --locked/);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  }
);
