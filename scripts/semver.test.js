'use strict';

const { test } = require('node:test');
const assert = require('node:assert/strict');
const { compare, max, bump, parse, satisfies } = require('./semver.js');

test('orders the semver 2.0.0 spec example chain', () => {
  const chain = [
    '1.0.0-alpha',
    '1.0.0-alpha.1',
    '1.0.0-alpha.beta',
    '1.0.0-beta',
    '1.0.0-beta.2',
    '1.0.0-beta.11',
    '1.0.0-rc.1',
    '1.0.0',
  ];
  for (let i = 0; i < chain.length - 1; i++) {
    assert.equal(compare(chain[i], chain[i + 1]), -1, `${chain[i]} < ${chain[i + 1]}`);
    assert.equal(compare(chain[i + 1], chain[i]), 1);
  }
});

test('compares numbers numerically, not as text', () => {
  assert.equal(compare('0.2.0-alpha.10', '0.2.0-alpha.9'), 1);
  assert.equal(compare('0.10.0', '0.9.0'), 1);
  assert.equal(compare('0.2.0', '0.2.0-alpha.7'), 1);
  assert.equal(compare('1.0.0+build.1', '1.0.0+build.2'), 0);
});

test('max ignores tags that are not versions', () => {
  assert.equal(max(['0', '0.2.0-alpha.6', '0.2.0-alpha.10', 'latest', '', '0.2.0-alpha.9']), '0.2.0-alpha.10');
  assert.equal(max(['0.2.0-rc.1', '0.2.0']), '0.2.0');
  assert.equal(max([]), '');
});

test('rejects invalid versions', () => {
  assert.equal(parse('01.0.0'), null);
  assert.equal(parse('1.0'), null);
  assert.throws(() => compare('1.0', '1.0.0'));
});

test('bump follows npm semantics', () => {
  assert.equal(bump('0.2.0-alpha.7', 'patch'), '0.2.0');
  assert.equal(bump('0.2.0', 'patch'), '0.2.1');
  assert.equal(bump('0.2.0-alpha.7', 'minor'), '0.2.0');
  assert.equal(bump('0.2.3', 'minor'), '0.3.0');
  assert.equal(bump('0.2.0', 'major'), '1.0.0');
  assert.equal(bump('1.0.0-rc.1', 'major'), '1.0.0');
  assert.equal(bump('0.2.0-alpha.7', 'pre'), '0.2.0-alpha.8');
  assert.equal(bump('0.2.0-rc', 'pre'), '0.2.0-rc.1');
  assert.equal(bump('0.2.0', 'pre'), '0.2.1-alpha.1');
});

test('compares numeric identifiers beyond 2^53 exactly', () => {
  assert.equal(compare('1.0.0-9007199254740993', '1.0.0-9007199254740992'), 1);
  assert.equal(compare('9007199254740993.0.0', '9007199254740992.0.0'), 1);
  assert.equal(bump('1.0.0-alpha.9007199254740993', 'pre'), '1.0.0-alpha.9007199254740994');
  assert.equal(bump('9007199254740993.0.0', 'patch'), '9007199254740993.0.1');
});

test('satisfies checks every comparator of a range', () => {
  const range = '>=0.2.0-alpha.7 <1.0.0';
  assert.equal(satisfies('0.4.3', range), true);
  assert.equal(satisfies('0.2.0-alpha.7', range), true);
  assert.equal(satisfies('0.2.0-alpha.6', range), false);
  assert.equal(satisfies('0.99.99', range), true);
  assert.equal(satisfies('1.0.0', range), false);
  assert.equal(satisfies('1.0.0-rc.1', range), true);
  assert.equal(satisfies('2.3.4', range), false);
  assert.equal(satisfies('1.2.3', '1.2.3'), true);
  assert.equal(satisfies('1.2.4', '=1.2.3'), false);
  assert.equal(satisfies('1.2.3', '>1.2.3'), false);
  assert.equal(satisfies('1.2.3', '<=1.2.3'), true);
});

test('satisfies rejects input it cannot read', () => {
  assert.throws(() => satisfies('1.0', '>=1.0.0'));
  assert.throws(() => satisfies('1.0.0', ''));
  assert.throws(() => satisfies('1.0.0', '^1.0.0'));
  assert.throws(() => satisfies('1.0.0', '>=1.0.0 || <0.5.0'));
});
