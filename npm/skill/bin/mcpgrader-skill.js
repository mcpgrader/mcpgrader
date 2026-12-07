#!/usr/bin/env node
'use strict';

// npx @mcpgrader/skill [--project] [--force] [--print]
// Installs the mcpgrader agent skill. Node built-ins only. No postinstall script.

const { install, printSkill, loadPackaged } = require('../lib/installer.js');

const USAGE = [
  'usage: npx @mcpgrader/skill [options]',
  '',
  'Copies the mcpgrader skill to ~/.claude/skills/mcpgrader/.',
  '',
  'options:',
  '  --project   install to ./.claude/skills/mcpgrader/ instead',
  '  --force     overwrite a copy that was modified after it was installed',
  '  --print     print SKILL.md to stdout (for agents that take a pasted skill) and install nothing',
  '  --version   print the skill version and the CLI range it supports',
  '  -h, --help  show this help',
].join('\n');

function main(argv) {
  const flags = new Set();
  for (const arg of argv) {
    if (['--project', '--force', '--print', '--version', '--help', '-h'].includes(arg)) {
      flags.add(arg === '-h' ? '--help' : arg);
    } else {
      process.stderr.write(`mcpgrader-skill: unknown argument ${arg}\n${USAGE}\n`);
      return 2;
    }
  }
  if (flags.has('--help')) {
    process.stdout.write(`${USAGE}\n`);
    return 0;
  }
  if (flags.has('--version')) {
    const { manifest } = loadPackaged();
    process.stdout.write(`${manifest.version} (mcpgrader CLI ${manifest.cli}, report schema ${manifest.reportSchema})\n`);
    return 0;
  }
  if (flags.has('--print')) {
    process.stdout.write(printSkill());
    return 0;
  }
  const result = install({ project: flags.has('--project'), force: flags.has('--force') });
  const out = result.code === 0 ? process.stdout : process.stderr;
  out.write(`${result.lines.join('\n')}\n`);
  return result.code;
}

try {
  process.exitCode = main(process.argv.slice(2));
} catch (err) {
  process.stderr.write(`mcpgrader-skill: ${err.message}\n`);
  process.exitCode = 1;
}
