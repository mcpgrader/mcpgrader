#!/usr/bin/env node
'use strict';

// npx @mcpgrader/skill [options]
// Installs the mcpgrader agent skill for the coding agents it finds. Node built-ins only. No postinstall script.

const readline = require('node:readline');
const { run, list, printSkill, loadPackaged, homeDir } = require('../lib/installer.js');

const USAGE = [
  'usage: npx @mcpgrader/skill [options]',
  '',
  'Installs the mcpgrader skill for the coding agents it detects, into a skills directory they read:',
  '  ~/.agents/skills/mcpgrader   Codex, Copilot, OpenCode, Gemini CLI, Goose, Amp, Windsurf, Roo Code, Zed',
  '  ~/.claude/skills/mcpgrader   Claude Code',
  '  ~/.cline/skills/mcpgrader    Cline',
  'With no options it shows what it would do and asks before writing (use --yes in a script).',
  '',
  'options:',
  '  --agent <name>  install for this agent (repeatable, or a comma list). Skips detection and the question',
  '  --all           install into every skills directory above. Skips the question',
  '  --project       use ./.agents/skills, ./.claude/skills and ./.cline/skills under the git root (else the current directory)',
  '  --list          list the supported agents, their paths and whether each is detected here',
  '  --uninstall     remove the skill that this tool installed (a copy you edited needs --force)',
  '  --force         overwrite or remove a copy that was modified after it was installed, and replace symbolic links',
  '  --yes, -y       do not ask before writing',
  '  --print         print SKILL.md to stdout (for agents that take a pasted skill) and install nothing',
  '  --version       print the skill version and the CLI range it supports',
  '  -h, --help      show this help',
].join('\n');

const BOOLEAN = {
  '--project': 'project',
  '--all': 'all',
  '--list': 'list',
  '--uninstall': 'uninstall',
  '--force': 'force',
  '--yes': 'yes',
  '-y': 'yes',
  '--print': 'print',
  '--version': 'version',
  '--help': 'help',
  '-h': 'help',
};

function parse(argv) {
  const opts = { agents: [] };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (BOOLEAN[arg]) {
      opts[BOOLEAN[arg]] = true;
    } else if (arg === '--agent' || arg.startsWith('--agent=')) {
      const value = arg === '--agent' ? argv[++i] : arg.slice('--agent='.length);
      if (!value) throw new Error('--agent needs a name');
      opts.agents.push(...value.split(',').map((v) => v.trim().toLowerCase()).filter(Boolean));
    } else {
      throw new Error(`unknown argument ${arg}`);
    }
  }
  return opts;
}

function ask(planLines) {
  process.stdout.write(`${planLines.join('\n')}\n`);
  const rl = readline.createInterface({ input: process.stdin, output: process.stdout });
  return new Promise((resolve) => {
    rl.question('Proceed? [y/N] ', (answer) => {
      rl.close();
      resolve(/^y(es)?$/i.test(answer.trim()));
    });
    rl.on('close', () => resolve(false));
  });
}

async function main(argv) {
  let opts;
  try {
    opts = parse(argv);
  } catch (err) {
    process.stderr.write(`mcpgrader-skill: ${err.message}\n${USAGE}\n`);
    return 2;
  }
  if (opts.help) {
    process.stdout.write(`${USAGE}\n`);
    return 0;
  }
  if (opts.version) {
    const { manifest } = loadPackaged();
    process.stdout.write(`${manifest.version} (mcpgrader CLI ${manifest.cli}, report schema ${manifest.reportSchema})\n`);
    return 0;
  }
  if (opts.print) {
    process.stdout.write(printSkill());
    return 0;
  }
  if (opts.list) {
    process.stdout.write(`${list({ home: homeDir() }).join('\n')}\n`);
    return 0;
  }
  const result = await run({
    ...opts,
    isTTY: Boolean(process.stdin.isTTY && process.stdout.isTTY),
    confirm: ask,
  });
  if (result.lines.length) process.stdout.write(`${result.lines.join('\n')}\n`);
  if (result.stderr.length) process.stderr.write(`${result.stderr.join('\n')}\n`);
  return result.code;
}

main(process.argv.slice(2)).then(
  (code) => {
    process.exitCode = code;
  },
  (err) => {
    process.stderr.write(`mcpgrader-skill: ${err.message}\n`);
    process.exitCode = 1;
  },
);
