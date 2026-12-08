#!/usr/bin/env node
// Fixture CLI for the GitHub Action self-test (cli mode) that breaks a convention: it has no
// version form and accepts an unknown flag. Runs the same on Linux and Windows.
"use strict";

const help = `A small example tool for the Action self-test.

Usage: action-demo-sloppy [OPTIONS]

Options:
  -h, --help  Print help
`;

const [cmd] = process.argv.slice(2);

if (cmd === undefined || cmd === "--help" || cmd === "-h" || cmd === "help") {
  process.stdout.write(help);
} else {
  process.stdout.write(`action-demo-sloppy: ignoring ${cmd}\n`);
}
