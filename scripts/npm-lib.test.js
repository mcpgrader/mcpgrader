'use strict';

const { test } = require('node:test');
const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

// A fake npm on PATH: `view` prints $FAKE_NEXT (exit 0) or fails with $FAKE_VIEW_ERR, and `dist-tag add`
// appends its arguments to $FAKE_LOG or fails when $FAKE_ADD_FAIL is set.
function run(version, env) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'npm-lib-'));
  const log = path.join(dir, 'log');
  fs.writeFileSync(
    path.join(dir, 'npm'),
    `#!/usr/bin/env bash
case "$1" in
  view) [ -n "$FAKE_VIEW_ERR" ] && { echo "$FAKE_VIEW_ERR" >&2; exit 1; }; echo "$FAKE_NEXT"; exit 0 ;;
  dist-tag) [ -n "$FAKE_ADD_FAIL" ] && { echo "npm error 403" >&2; exit 1; }; echo "$*" >>"$FAKE_LOG"; exit 0 ;;
esac
exit 1
`,
    { mode: 0o755 },
  );
  const res = spawnSync(
    'bash',
    ['-c', `. "${path.join(__dirname, 'npm-lib.sh')}"; npm_move_next @mcpgrader/x "$VERSION"; echo "rc=$?"`],
    {
      env: { ...process.env, PATH: `${dir}:${process.env.PATH}`, FAKE_LOG: log, VERSION: version, ...env },
      encoding: 'utf8',
    },
  );
  const added = fs.existsSync(log) ? fs.readFileSync(log, 'utf8').trim() : '';
  return { out: res.stdout, added };
}

test('moves next when it is missing', () => {
  const r = run('0.3.0', { FAKE_NEXT: '' });
  assert.equal(r.added, 'dist-tag add @mcpgrader/x@0.3.0 next');
  assert.match(r.out, /rc=0/);
});

test('moves next when it is lower', () => {
  const r = run('0.3.0', { FAKE_NEXT: '0.3.0-rc.1' });
  assert.equal(r.added, 'dist-tag add @mcpgrader/x@0.3.0 next');
});

test('leaves next alone when it is equal or higher', () => {
  assert.equal(run('0.3.0', { FAKE_NEXT: '0.3.0' }).added, '');
  assert.equal(run('0.3.0', { FAKE_NEXT: '0.4.0-alpha.1' }).added, '');
});

test('leaves next alone for a pre-release', () => {
  assert.equal(run('0.4.0-alpha.1', { FAKE_NEXT: '' }).added, '');
});

test('a failing dist-tag add is a warning and returns 0', () => {
  const r = run('0.3.0', { FAKE_NEXT: '', FAKE_ADD_FAIL: '1' });
  assert.match(r.out, /::warning::could not move next for @mcpgrader\/x/);
  assert.match(r.out, /rc=0/);
});

test('a failing registry read is a warning and returns 0', () => {
  const r = run('0.3.0', { FAKE_VIEW_ERR: 'npm error network' });
  assert.match(r.out, /::warning::could not move next for @mcpgrader\/x/);
  assert.equal(r.added, '');
  assert.match(r.out, /rc=0/);
});
