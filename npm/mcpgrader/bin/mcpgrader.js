#!/usr/bin/env node
'use strict';

// Finds the prebuilt binary in the installed @mcpgrader/<platform> package and runs it.
// Node built-ins only. No postinstall script and no download.

const { spawn } = require('node:child_process');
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

// A Ctrl-C reaches this process and the binary together. The launcher stays alive until the
// binary has finished its clean-up, and forwards SIGTERM and SIGHUP so a supervisor that
// signals only this process does not leave the binary running.
const child = spawn(binary, process.argv.slice(2), { stdio: 'inherit' });

for (const sig of ['SIGTERM', 'SIGHUP', 'SIGINT']) {
  process.on(sig, () => {
    try {
      child.kill(sig);
    } catch {
      // The child is already gone.
    }
  });
}

child.on('error', (err) => {
  fail(`could not run ${binary}: ${err.message}`);
});

child.on('exit', (code, signal) => {
  if (signal) {
    const number = os.constants.signals[signal];
    try {
      for (const sig of ['SIGTERM', 'SIGHUP', 'SIGINT']) process.removeAllListeners(sig);
      process.kill(process.pid, signal);
    } catch {
      // Fall through to the exit code below.
    }
    process.exit(128 + (number || 0));
  }
  process.exit(code === null ? 1 : code);
});
