#!/usr/bin/env node
'use strict';

// Fail when the CLI version in Cargo.toml is outside the CLI range the agent skill declares, so a CLI
// release (a major bump above all) cannot ship while the published skill would refuse to work with it.
//
//   node scripts/check-skill-range.js [cli-version]    the version defaults to [workspace.package] in Cargo.toml
//
// The range is "mcpgrader.cli" in skills/mcpgrader/package.json. CI runs this in the `skill` job.

const fs = require('node:fs');
const path = require('node:path');
const { satisfies } = require('./semver.js');

const root = path.join(__dirname, '..');

function workspaceVersion() {
  const toml = fs.readFileSync(path.join(root, 'Cargo.toml'), 'utf8');
  const section = /^\[workspace\.package\]\s*$([\s\S]*?)(?=^\[|(?![\s\S]))/m.exec(toml);
  const m = section && /^version\s*=\s*"([^"]+)"/m.exec(section[1]);
  if (!m) throw new Error('no version in [workspace.package] of Cargo.toml');
  return m[1];
}

try {
  const version = process.argv[2] || workspaceVersion();
  const pkg = JSON.parse(fs.readFileSync(path.join(root, 'skills/mcpgrader/package.json'), 'utf8'));
  const range = pkg.mcpgrader && pkg.mcpgrader.cli;
  if (!range) throw new Error('skills/mcpgrader/package.json has no mcpgrader.cli range');
  if (!satisfies(version, range)) {
    process.stderr.write(
      `mcpgrader CLI ${version} is outside the range "${range}" the agent skill declares ` +
        '(skills/mcpgrader/package.json, mcpgrader.cli).\n' +
        'Update the range there and in skills/mcpgrader/SKILL.md (frontmatter metadata and the "Supported CLI" line) ' +
        'after checking that the skill still works with this CLI, then run scripts/sync-skill.sh.\n',
    );
    process.exit(1);
  }
  process.stdout.write(`CLI ${version} is within the skill's range "${range}"\n`);
} catch (e) {
  process.stderr.write(`${e.message}\n`);
  process.exit(2);
}
