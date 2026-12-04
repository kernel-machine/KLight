// Decides whether a push to main makes a draft release (.github/workflows/tauri.yml).
//
//   node scripts/release-check.mjs <version> < published-tags
//
// stdin: the tags of the *published* releases (drafts excluded), one per line.
// Prints one of:
//   release    no published release of <version>: create its draft, or
//              replace the draft of that version that is already there
//   published  <version> is already published: nothing to release
// and exits 1 when <version> is lower than a published one (the version
// in src-tauri/tauri.conf.json must be raised).

import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const VERSION = /^(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$/;

/** Semantic version parts, or null if `text` is not one (an optional leading `v` is allowed). */
export function parseVersion(text) {
  const match = VERSION.exec(text.trim().replace(/^v/, ''));
  if (!match) return null;
  return {
    core: [Number(match[1]), Number(match[2]), Number(match[3])],
    pre: match[4] ? match[4].split('.') : [],
  };
}

/** < 0, 0, > 0 as `a` is lower than, equal to, higher than `b` (semver precedence). */
export function compareVersions(a, b) {
  for (let i = 0; i < 3; i++) {
    if (a.core[i] !== b.core[i]) return a.core[i] - b.core[i];
  }
  // A pre-release is lower than its release: 1.0.0-rc.1 < 1.0.0.
  if (a.pre.length === 0 || b.pre.length === 0) return b.pre.length - a.pre.length;
  for (let i = 0; i < Math.min(a.pre.length, b.pre.length); i++) {
    const x = a.pre[i];
    const y = b.pre[i];
    if (x === y) continue;
    const xn = /^\d+$/.test(x);
    const yn = /^\d+$/.test(y);
    if (xn && yn) return Number(x) - Number(y);
    if (xn !== yn) return xn ? -1 : 1; // numbers are lower than words
    return x < y ? -1 : 1;
  }
  return a.pre.length - b.pre.length;
}

/**
 * What a push of `version` does, given the tags of the published releases.
 * Tags that are not versions are ignored.
 */
export function releaseDecision(version, publishedTags) {
  const wanted = parseVersion(version);
  if (!wanted) return { kind: 'error', message: `'${version}' is not a version` };
  let highest = null;
  for (const tag of publishedTags) {
    const published = parseVersion(tag);
    if (!published) continue;
    if (compareVersions(published, wanted) === 0) return { kind: 'published' };
    if (!highest || compareVersions(published, highest.version) > 0) highest = { tag: tag.trim(), version: published };
  }
  if (highest && compareVersions(wanted, highest.version) < 0) {
    return {
      kind: 'error',
      message: `${version} is lower than the published ${highest.tag}: raise the version in src-tauri/tauri.conf.json`,
    };
  }
  return { kind: 'release' };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const version = process.argv[2] ?? '';
  const tags = readFileSync(0, 'utf8').split('\n').filter((line) => line.trim());
  const decision = releaseDecision(version, tags);
  if (decision.kind === 'error') {
    console.error(decision.message);
    process.exit(1);
  }
  console.log(decision.kind);
}
