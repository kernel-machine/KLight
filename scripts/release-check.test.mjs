// node --test scripts/
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { compareVersions, parseVersion, releaseDecision } from './release-check.mjs';

const cmp = (a, b) => Math.sign(compareVersions(parseVersion(a), parseVersion(b)));

test('versions are ordered as semver orders them', () => {
  assert.equal(cmp('1.0.0', '1.0.0'), 0);
  assert.equal(cmp('1.0.1', '1.0.0'), 1);
  assert.equal(cmp('1.10.0', '1.9.0'), 1);
  assert.equal(cmp('2.0.0', '1.99.99'), 1);
  assert.equal(cmp('1.0.0-rc.1', '1.0.0'), -1);
  assert.equal(cmp('1.0.0-rc.2', '1.0.0-rc.10'), -1);
  assert.equal(cmp('1.0.0-alpha', '1.0.0-beta'), -1);
  assert.equal(cmp('1.0.0-1', '1.0.0-alpha'), -1);
  assert.equal(cmp('1.0.0-alpha', '1.0.0-alpha.1'), -1);
  assert.equal(parseVersion('v1.2.3')?.core.join('.'), '1.2.3');
  assert.equal(parseVersion('1.2'), null);
});

test('nothing published yet, or only a draft of it: the draft is (re)made', () => {
  assert.deepEqual(releaseDecision('1.0.0', []), { kind: 'release' });
  assert.deepEqual(releaseDecision('1.0.0', ['v0.9.0', 'not-a-version']), { kind: 'release' });
});

test('a published version is not released again', () => {
  assert.deepEqual(releaseDecision('1.0.0', ['v0.9.0', 'v1.0.0']), { kind: 'published' });
});

test('a version lower than a published one is refused', () => {
  const decision = releaseDecision('1.0.0', ['v1.0.1', 'v0.9.0']);
  assert.equal(decision.kind, 'error');
  assert.match(decision.message, /lower than the published v1\.0\.1/);
  assert.equal(releaseDecision('1.0.0-rc.1', ['v1.0.0']).kind, 'error');
  assert.equal(releaseDecision('1.1.0-rc.1', ['v1.0.0']).kind, 'release');
});

test('a version that is not one is refused', () => {
  assert.equal(releaseDecision('1.0', []).kind, 'error');
});
