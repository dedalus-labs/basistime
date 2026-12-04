//===----------------------------------------------------------------------===//
// Copyright (c) 2026 Dedalus Labs, Inc. and its contributors
// SPDX-License-Identifier: MIT
//===----------------------------------------------------------------------===//

// Reads the Assumed provider through the addon, so every CI runner can run it.

const assert = require('node:assert');
const test = require('node:test');

const basistime = require('..');

const ASSUMED = 'assumed,max_offset_us=5000';

test('the assumed interval spans twice the offset', () => {
  const interval = basistime.open(ASSUMED).now();
  assert.strictEqual(interval.provider, 'assumed');
  assert.ok(interval.halfWidthNs >= 5_000_000n && interval.halfWidthNs <= 5_001_000n);
});

test('a bad configuration throws ConfigError', () => {
  assert.throws(() => basistime.open('sundial'), {code: 'ConfigError'});
});

test('per-call cost', () => {
  const clock = basistime.open(ASSUMED);
  const calls = 200_000;
  const start = process.hrtime.bigint();
  for (let i = 0; i < calls; i++) clock.now();
  const nanos = Number(process.hrtime.bigint() - start) / calls;
  console.log(`node: ${nanos.toFixed(0)} ns per now()`);
});
