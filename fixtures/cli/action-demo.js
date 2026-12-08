#!/usr/bin/env node
// Fixture CLI for the GitHub Action self-test (cli mode). It follows the conventions and runs
// the same on Linux and Windows. It only prints help, a version and errors.
"use strict";

const rootHelp = `A well behaved example tool for the Action self-test.

Usage: action-demo [OPTIONS] <COMMAND>

Commands:
  list    List the items that are stored
  show    Show one item in detail
  help    Print this message or the help of the given subcommand(s)

Options:
  -h, --help     Print help
  -V, --version  Print version
`;

const subHelp = {
  list: `List the items that are stored

Usage: action-demo list [OPTIONS]

Options:
      --json  Print the items as JSON
  -h, --help  Print help
`,
  show: `Show one item in detail

Usage: action-demo show [OPTIONS] <ID>

Arguments:
  <ID>  The id of the item to show

Options:
  -h, --help  Print help
`,
};

function out(text) {
  process.stdout.write(text);
}

function fail(text) {
  process.stderr.write(text);
  process.exitCode = 2;
}

const [cmd, arg] = process.argv.slice(2);

if (cmd === undefined || cmd === "--help" || cmd === "-h") {
  out(rootHelp);
} else if (cmd === "--version" || cmd === "-V") {
  out("action-demo 1.0.0\n");
} else if (cmd === "help") {
  if (arg === undefined) out(rootHelp);
  else if (subHelp[arg]) out(subHelp[arg]);
  else fail(`error: unrecognized subcommand '${arg}'\n`);
} else if (subHelp[cmd]) {
  if (arg === "--help" || arg === "-h") out(subHelp[cmd]);
  else out(`action-demo: ran ${cmd}\n`);
} else {
  fail(`error: unexpected argument '${cmd}' found\nUsage: action-demo [OPTIONS] <COMMAND>\n`);
}
