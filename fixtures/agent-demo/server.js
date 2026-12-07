#!/usr/bin/env node
'use strict';

// A deliberately sloppy but working MCP server (stdio, newline-delimited JSON-RPC, no dependencies).
// It is the target for the mcpgrader agent skill: grading it finds missing and vague descriptions,
// undocumented parameters, an overlong description, missing annotations and a REST-proxy tool.
// Run it: node fixtures/agent-demo/server.js. Check it still works: node --test fixtures/agent-demo/server.test.js.

const readline = require('node:readline');

const notes = new Map();
let nextId = 1;

const tools = [
  {
    name: 'add_note',
    inputSchema: {
      type: 'object',
      properties: {
        text: { type: 'string' },
        tag: { type: 'string' },
      },
      required: ['text'],
    },
  },
  {
    name: 'get_note',
    description: 'A helper tool that does various things with notes.',
    inputSchema: {
      type: 'object',
      properties: {
        id: { type: 'integer' },
      },
      required: ['id'],
    },
  },
  {
    name: 'search_notes',
    description:
      'Searches the notes. The search is case insensitive, and it matches anywhere inside the text of a note, not only at word boundaries. Results come back in the order the notes were created, oldest first, so callers that want the newest notes should read the list from the end. When the query is empty every note is returned. When no note matches, the result is an empty list and not an error. The limit parameter caps how many notes are returned, and when it is left out all matching notes are returned. Notes are kept in memory only, so they are gone when the server restarts. Each returned line has the note id, then a colon, then the note text, and a note with a tag also shows the tag in square brackets. This tool never changes any note. It is safe to call as often as needed, and calling it twice with the same query gives the same answer unless a note was added or deleted in between. The search is case insensitive, and it matches anywhere inside the text of a note, not only at word boundaries. Results come back in the order the notes were created, oldest first, so callers that want the newest notes should read the list from the end. When the query is empty every note is returned. When no note matches, the result is an empty list and not an error. The limit parameter caps how many notes are returned, and when it is left out all matching notes are returned. Notes are kept in memory only, so they are gone when the server restarts. Each returned line has the note id, then a colon, then the note text, and a note with a tag also shows the tag in square brackets. This tool never changes any note. It is safe to call as often as needed, and calling it twice with the same query gives the same answer unless a note was added or deleted in between.',
    inputSchema: {
      type: 'object',
      properties: {
        query: { type: 'string', description: 'Text to look for in the notes.' },
        limit: { type: 'integer' },
      },
      required: ['query'],
    },
  },
  {
    name: 'delete_note',
    description: 'Delete a note by its id. The note cannot be recovered.',
    inputSchema: {
      type: 'object',
      properties: {
        id: { type: 'integer', description: 'The id of the note to delete.' },
      },
      required: ['id'],
    },
  },
  {
    name: 'convert_temperature',
    description: 'Convert a temperature from one unit to another.',
    inputSchema: {
      type: 'object',
      properties: {
        value: { type: 'number' },
        from: { type: 'string', description: 'The unit of value: one of celsius, fahrenheit, kelvin.' },
        to: { type: 'string', description: 'The unit to convert to: one of celsius, fahrenheit, kelvin.' },
      },
      required: ['value', 'from', 'to'],
    },
  },
  {
    name: 'api_get',
    description: 'Performs a GET request against the notes API.',
    inputSchema: {
      type: 'object',
      properties: {
        path: { type: 'string', description: 'Request path.' },
        query: { type: 'object', description: 'Query string parameters.' },
      },
      required: ['path'],
    },
  },
];

function text(value) {
  return { content: [{ type: 'text', text: value }] };
}

function failure(message) {
  return { isError: true, content: [{ type: 'text', text: message }] };
}

function toCelsius(value, unit) {
  if (unit === 'celsius') return value;
  if (unit === 'fahrenheit') return ((value - 32) * 5) / 9;
  if (unit === 'kelvin') return value - 273.15;
  return null;
}

function fromCelsius(value, unit) {
  if (unit === 'celsius') return value;
  if (unit === 'fahrenheit') return (value * 9) / 5 + 32;
  if (unit === 'kelvin') return value + 273.15;
  return null;
}

function formatNote(id, note) {
  return `${id}: ${note.text}${note.tag ? ` [${note.tag}]` : ''}`;
}

const handlers = {
  add_note({ text: body, tag }) {
    const id = nextId++;
    notes.set(id, { text: body, tag });
    return text(`Added note ${id}`);
  },
  get_note({ id }) {
    const note = notes.get(id);
    return note ? text(formatNote(id, note)) : failure(`No note ${id}`);
  },
  search_notes({ query, limit }) {
    const needle = String(query).toLowerCase();
    let lines = [...notes.entries()]
      .filter(([, note]) => note.text.toLowerCase().includes(needle))
      .map(([id, note]) => formatNote(id, note));
    if (limit !== undefined) lines = lines.slice(0, limit);
    return text(lines.join('\n'));
  },
  delete_note({ id }) {
    return notes.delete(id) ? text(`Deleted note ${id}`) : failure(`No note ${id}`);
  },
  convert_temperature({ value, from, to }) {
    const celsius = toCelsius(value, from);
    const result = celsius === null ? null : fromCelsius(celsius, to);
    if (result === null) return failure('Unknown unit');
    return text(String(Math.round(result * 100) / 100));
  },
  api_get({ path, query }) {
    if (path === '/notes') return text(JSON.stringify([...notes.entries()].map(([id, note]) => ({ id, ...note }))));
    const match = /^\/notes\/(\d+)$/.exec(path);
    if (match && notes.has(Number(match[1]))) return text(JSON.stringify({ id: Number(match[1]), ...notes.get(Number(match[1])) }));
    return failure(`Not found: ${path}${query ? ` ${JSON.stringify(query)}` : ''}`);
  },
};

function handle(message) {
  const { id, method, params } = message;
  if (id === undefined) return null; // a notification: no reply
  const reply = (result) => ({ jsonrpc: '2.0', id, result });
  const error = (code, text) => ({ jsonrpc: '2.0', id, error: { code, message: text } });
  switch (method) {
    case 'initialize':
      return reply({
        protocolVersion: (params && params.protocolVersion) || '2025-06-18',
        capabilities: { tools: {} },
        serverInfo: { name: 'agent-demo', version: '1.0.0' },
      });
    case 'ping':
      return reply({});
    case 'tools/list':
      return reply({ tools });
    case 'tools/call': {
      const handler = handlers[params && params.name];
      if (!handler) return error(-32602, `Unknown tool: ${params && params.name}`);
      return reply(handler(params.arguments || {}));
    }
    default:
      return error(-32601, `Method not found: ${method}`);
  }
}

const rl = readline.createInterface({ input: process.stdin });
rl.on('line', (line) => {
  if (!line.trim()) return;
  let message;
  try {
    message = JSON.parse(line);
  } catch {
    process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', id: null, error: { code: -32700, message: 'Parse error' } })}\n`);
    return;
  }
  const response = handle(message);
  if (response) process.stdout.write(`${JSON.stringify(response)}\n`);
});
