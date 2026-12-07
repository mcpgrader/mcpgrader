#!/usr/bin/env node
'use strict';

// Builds the publishable @mcpgrader/skill package from the skill in skills/mcpgrader/.
//
//   node npm/skill/scripts/stage.js <out-dir>
//
// SKILL.md and the version come from skills/mcpgrader (the single source), never from this directory.
// Writes <out-dir> (replaced): bin/, lib/, skill/SKILL.md, skill.json (version, supported CLI range, file
// hashes), package.json with the version stamped and `private` removed, README.md and the licences.
// Node built-ins only.

const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');

const here = path.join(__dirname, '..');
const repo = path.join(here, '..', '..');
const skillDir = path.join(repo, 'skills', 'mcpgrader');

function stage(out) {
  const skillPkg = JSON.parse(fs.readFileSync(path.join(skillDir, 'package.json'), 'utf8'));
  const pkg = JSON.parse(fs.readFileSync(path.join(here, 'package.json'), 'utf8'));
  const { cli, reportSchema } = skillPkg.mcpgrader || {};
  if (!skillPkg.version || !cli || !reportSchema) throw new Error('skills/mcpgrader/package.json needs version and mcpgrader.cli, mcpgrader.reportSchema');

  fs.rmSync(out, { recursive: true, force: true });
  fs.mkdirSync(path.join(out, 'skill'), { recursive: true });
  fs.cpSync(path.join(here, 'bin'), path.join(out, 'bin'), { recursive: true });
  fs.cpSync(path.join(here, 'lib'), path.join(out, 'lib'), { recursive: true });
  for (const file of ['LICENSE-MIT', 'LICENSE-APACHE']) fs.copyFileSync(path.join(repo, file), path.join(out, file));
  if (fs.existsSync(path.join(here, 'README.md'))) fs.copyFileSync(path.join(here, 'README.md'), path.join(out, 'README.md'));

  const skill = fs.readFileSync(path.join(skillDir, 'SKILL.md'));
  fs.writeFileSync(path.join(out, 'skill', 'SKILL.md'), skill);
  const manifest = {
    name: 'mcpgrader',
    version: skillPkg.version,
    cli,
    reportSchema,
    files: { 'SKILL.md': crypto.createHash('sha256').update(skill).digest('hex') },
  };
  fs.writeFileSync(path.join(out, 'skill.json'), JSON.stringify(manifest, null, 2) + '\n');

  delete pkg.private;
  pkg.version = skillPkg.version;
  fs.writeFileSync(path.join(out, 'package.json'), JSON.stringify(pkg, null, 2) + '\n');
  return manifest;
}

if (require.main === module) {
  if (process.argv.length !== 3) {
    process.stderr.write('usage: node npm/skill/scripts/stage.js <out-dir>\n');
    process.exit(2);
  }
  const manifest = stage(path.resolve(process.argv[2]));
  process.stdout.write(`staged @mcpgrader/skill ${manifest.version}\n`);
}

module.exports = { stage };
