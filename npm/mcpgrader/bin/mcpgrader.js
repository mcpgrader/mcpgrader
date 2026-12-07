#!/usr/bin/env node
'use strict';

// Finds the prebuilt binary in the installed @mcpgrader/<platform> package and runs it.
// Node built-ins only. No postinstall script and no download.

const { spawnSync } = require('node:child_process');
const os = require('node:os');

const PLATFORMS = {
  'darwin-arm64': '@mcpgrader/darwin-arm64',
  'darwin-x64': '@mcpgrader/darwin-x64',
  'linux-arm64': '@mcpgrader/linux-arm64',
  'linux-x64': '@mcpgrader/linux-x64',
  'win32-x64': '@mcpgrader/win32-x64',
};

const INSTALL_HINT = [
  'Install the binary another way:',
  '  curl -fsSL https://raw.githubusercontent.com/mcpgrader/mcpgrader/main/install.sh | sh   (macOS and Linux, glibc)',
  '  cargo install mcpgrader --locked',
  '  or download a release: https://github.com/mcpgrader/mcpgrader/releases',
].join('\n');

function fail(message) {
  process.stderr.write(`mcpgrader: ${message}\n${INSTALL_HINT}\n`);
  process.exit(1);
}

function findBinary() {
  const key = `${process.platform}-${process.arch}`;
  const pkg = PLATFORMS[key];
  if (!pkg) {
    fail(`no prebuilt binary for ${key}. Supported: ${Object.keys(PLATFORMS).join(', ')}.`);
  }
  const exe = process.platform === 'win32' ? 'mcpgrader.exe' : 'mcpgrader';
  try {
    return require.resolve(`${pkg}/bin/${exe}`);
  } catch {
    fail(
      `the platform package ${pkg} is not installed. ` +
        'It is an optional dependency, so it is missing when npm runs with --no-optional ' +
        '(or --omit=optional), when the lockfile was made on another platform, or on Linux ' +
        'without glibc (for example Alpine).'
    );
  }
}

const binary = findBinary();

// A Ctrl-C reaches this process and the binary together. Without a handler this process
// would die at once and leave the binary to finish its clean-up after the shell prompt is back.
process.on('SIGINT', () => {});

const result = spawnSync(binary, process.argv.slice(2), { stdio: 'inherit' });

if (result.error) {
  fail(`could not run ${binary}: ${result.error.message}`);
}

if (result.signal) {
  const number = os.constants.signals[result.signal];
  try {
    process.removeAllListeners(result.signal);
    process.kill(process.pid, result.signal);
  } catch {
    // Fall through to the exit code below.
  }
  process.exit(128 + (number || 0));
}

process.exit(result.status === null ? 1 : result.status);
