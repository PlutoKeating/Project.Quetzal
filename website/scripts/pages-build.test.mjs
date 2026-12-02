import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const output = new URL('../pages-build/client/', import.meta.url);
const read = (name) => readFileSync(new URL(name, output), 'utf8');
const canonical = 'https://quetzal.plutokeating.beer';

test('website scripts do not publish directly to Pages or Workers', () => {
  const { scripts } = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'));
  for (const command of Object.values(scripts)) assert.doesNotMatch(command, /\bwrangler\s+(?:pages\s+)?deploy\b/);
});

test('Git Pages serves the tracked installer with plaintext headers and permanent redirects', () => {
  assert.equal(read('install'), readFileSync(new URL('../../scripts/install.sh', import.meta.url), 'utf8'));
  assert.match(read('_headers'), /^\/install\n  Content-Type: text\/plain; charset=utf-8$/m);
  assert.match(read('_redirects'), /^\/docs\/advanced\/linux \/docs\/start\/install 301$/m);
});

test('download pages retain the canonical origin and permit requests to the release mirror', () => {
  for (const path of ['download', 'en/download']) {
    const html = read(`${path}/index.html`);
    assert.ok(html.includes(`<link rel="canonical" href="${canonical}/${path}">`));
    assert.ok(html.includes(`connect-src 'self' ${canonical}`));
  }
  assert.ok(read('_headers').includes(`connect-src 'self' ${canonical}`));
});
