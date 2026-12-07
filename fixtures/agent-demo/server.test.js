'use strict';

// Checks that the demo server still works. The agent skill edits tool definitions (descriptions, titles,
// annotations), so this also pins the tool names and parameter names: those must not change.
//   node --test fixtures/agent-demo/server.test.js

const { test, before, after } = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const readline = require('node:readline');
const { spawn } = require('node:child_process');

let child;
let nextId = 1;
const pending = new Map();

function request(method, params) {
  const id = nextId++;
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve, reject });
    child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id, method, params })}\n`);
  });
}

const call = async (name, args) => (await request('tools/call', { name, arguments: args })).result;
const textOf = (result) => result.content[0].text;

before(async () => {
  child = spawn(process.execPath, [path.join(__dirname, 'server.js')], { stdio: ['pipe', 'pipe', 'inherit'] });
  readline.createInterface({ input: child.stdout }).on('line', (line) => {
    const message = JSON.parse(line);
    const waiter = pending.get(message.id);
    if (waiter) {
      pending.delete(message.id);
      waiter.resolve(message);
    }
  });
  await request('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'test', version: '0' } });
  child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' })}\n`);
});

after(() => child.kill());

test('lists the six tools with their parameter names', async () => {
  const { tools } = (await request('tools/list', {})).result;
  const shape = Object.fromEntries(tools.map((tool) => [tool.name, Object.keys(tool.inputSchema.properties).sort()]));
  assert.deepEqual(shape, {
    add_note: ['tag', 'text'],
    api_get: ['path', 'query'],
    convert_temperature: ['from', 'to', 'value'],
    delete_note: ['id'],
    get_note: ['id'],
    search_notes: ['limit', 'query'],
  });
});

test('adds, gets, searches and deletes notes', async () => {
  assert.equal(textOf(await call('add_note', { text: 'Buy milk', tag: 'home' })), 'Added note 1');
  assert.equal(textOf(await call('add_note', { text: 'Write the report' })), 'Added note 2');
  assert.equal(textOf(await call('get_note', { id: 1 })), '1: Buy milk [home]');
  assert.equal(textOf(await call('search_notes', { query: 'REPORT' })), '2: Write the report');
  assert.equal(textOf(await call('search_notes', { query: '', limit: 1 })), '1: Buy milk [home]');
  assert.equal(textOf(await call('delete_note', { id: 2 })), 'Deleted note 2');
  const missing = await call('get_note', { id: 2 });
  assert.equal(missing.isError, true);
});

test('converts temperatures', async () => {
  assert.equal(textOf(await call('convert_temperature', { value: 100, from: 'celsius', to: 'fahrenheit' })), '212');
  assert.equal(textOf(await call('convert_temperature', { value: 32, from: 'fahrenheit', to: 'kelvin' })), '273.15');
  assert.equal((await call('convert_temperature', { value: 1, from: 'celsius', to: 'rankine' })).isError, true);
});

test('api_get reads notes by path', async () => {
  assert.deepEqual(JSON.parse(textOf(await call('api_get', { path: '/notes/1' }))), { id: 1, text: 'Buy milk', tag: 'home' });
  assert.equal(JSON.parse(textOf(await call('api_get', { path: '/notes' }))).length, 1);
  assert.equal((await call('api_get', { path: '/nope' })).isError, true);
});
