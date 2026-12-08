'use strict';

// Where each coding agent reads Agent Skills (a folder holding SKILL.md). Node built-ins only.
//
// An install target is a skills directory. Several agents share one, so agents map to targets.
// Sources and caveats are in docs/agent-skill.md.

// Target name -> the skills directory under the home directory (user install) or the project root.
const TARGETS = {
  agents: ['.agents', 'skills'],
  claude: ['.claude', 'skills'],
  cline: ['.cline', 'skills'],
};

// signal: a path under the home directory whose existence says the agent is installed. verified is true
// (inferred: the docs name the directory, but not as the place the agent's config lives)
// when the agent's own docs name that path. An unverified signal is never used to detect the agent, but
// the agent can still be installed for with --agent.
const AGENTS = [
  { name: 'claude', label: 'Claude Code', target: 'claude', signal: ['.claude'], verified: true },
  { name: 'codex', label: 'Codex CLI', target: 'agents', signal: ['.codex'], verified: true, inferred: true },
  { name: 'copilot', label: 'GitHub Copilot', target: 'agents', signal: ['.copilot'], verified: true, inferred: true },
  { name: 'opencode', label: 'OpenCode', target: 'agents', signal: ['.config', 'opencode'], verified: true },
  { name: 'gemini', label: 'Gemini CLI', target: 'agents', signal: ['.gemini'], verified: true },
  { name: 'amp', label: 'Amp', target: 'agents', signal: ['.config', 'amp'], verified: true },
  { name: 'roo', label: 'Roo Code', target: 'agents', signal: ['.roo'], verified: true },
  { name: 'cursor', label: 'Cursor', target: 'agents', signal: ['.cursor'], verified: true },
  { name: 'rovodev', label: 'Rovo Dev', target: 'agents', signal: ['.rovodev'], verified: true },
  { name: 'cline', label: 'Cline', target: 'cline', signal: ['.cline'], verified: true },
  { name: 'goose', label: 'Goose', target: 'agents', signal: ['.config', 'goose'], verified: false },
  { name: 'windsurf', label: 'Windsurf', target: 'agents', signal: ['.codeium', 'windsurf'], verified: false },
  { name: 'zed', label: 'Zed', target: 'agents', signal: ['.config', 'zed'], verified: false },
];

const posix = (segments) => segments.join('/');

module.exports = { TARGETS, AGENTS, posix };
