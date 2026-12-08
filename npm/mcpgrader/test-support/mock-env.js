'use strict';

// Preloaded with `node --require` to run bin/mcpgrader.js as if on another platform, and optionally
// without starting a real process. Test support only: it is not in the package's "files".
//
//   MCPGRADER_MOCK_PLATFORM   process.platform to report (darwin, linux, win32, freebsd, ...)
//   MCPGRADER_MOCK_ARCH       process.arch to report
//   MCPGRADER_MOCK_SPAWN      "ok"   a fake child that exits 0 at once
//                             "error:<CODE>"  a fake child that emits an 'error' event with that code
//
// With MCPGRADER_MOCK_SPAWN set, child_process.spawn is replaced and prints one JSON line to stdout,
// {"binary": <path the launcher resolved>, "args": [...]}, instead of running anything.

const { EventEmitter } = require('node:events');
const childProcess = require('node:child_process');

if (process.env.MCPGRADER_MOCK_PLATFORM) {
  Object.defineProperty(process, 'platform', { value: process.env.MCPGRADER_MOCK_PLATFORM });
}
if (process.env.MCPGRADER_MOCK_ARCH) {
  Object.defineProperty(process, 'arch', { value: process.env.MCPGRADER_MOCK_ARCH });
}

const mode = process.env.MCPGRADER_MOCK_SPAWN;
if (mode) {
  childProcess.spawn = (binary, args) => {
    process.stdout.write(`${JSON.stringify({ binary, args })}\n`);
    const child = new EventEmitter();
    child.kill = () => true;
    setImmediate(() => {
      if (mode.startsWith('error:')) {
        const err = new Error(`spawn ${binary} ${mode.slice(6)}`);
        err.code = mode.slice(6);
        child.emit('error', err);
      } else {
        child.emit('exit', 0, null);
      }
    });
    return child;
  };
}
