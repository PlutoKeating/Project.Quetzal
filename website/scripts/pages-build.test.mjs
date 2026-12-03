import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import test from 'node:test';

const output = new URL('../pages-build/client/', import.meta.url);
const read = (name) => readFileSync(new URL(name, output), 'utf8');
const canonical = 'https://gleanit.plutokeating.beer';

test('the shipped styles contain only the explicit light palette and glyph override', () => {
  const css = readdirSync(new URL('assets/', output)).filter(f => f.endsWith('.css')).map(f => read(`assets/${f}`)).join('\n');
  assert.doesNotMatch(css, /morning|prefers-color-scheme/i);
  const rules = [...css.matchAll(/([^{}]*\[data-theme[^{}]*)\{([^{}]*)\}/g)];
  assert.ok(rules.length >= 2);
  for (const [, selector, declarations] of rules) {
    assert.match(selector.trim(), /^html\[data-theme=["']?light["']?\](?: \.site-theme-glyph)?$/);
    for (const declaration of declarations.split(';').filter(Boolean)) {
      // Lightning CSS emits these two inert sentinels for color-scheme:light.
      if (!selector.includes('glyph') && /^--lightningcss-(?:light:initial|dark: )$/.test(declaration)) continue;
      assert.match(declaration, selector.includes('glyph') ? /^d:/ : /^(?:color-scheme|--qz-(?:ink|void|line|glass|stage-glass|fill|surface|well|inline-code|hairline|border|ice|amber|focus|selection|scroll-thumb)[\w-]*):/);
    }
  }
});

test('footer destinations and highlights exist in the static output in both languages', () => {
  for (const prefix of ['', 'en/']) {
    const home = read(`${prefix}index.html`);
    assert.ok(home.includes('<section id="highlights"'));
    for (const slug of ['about', 'terms', 'privacy']) {
      const path = `${prefix}${slug}`;
      const html = read(`${path}/index.html`);
      assert.ok(html.includes(`<link rel="canonical" href="${canonical}/${path}">`));
      assert.ok(read('sitemap.xml').includes(`<loc>${canonical}/${path}</loc>`));
      assert.ok(home.split('<footer')[1].includes(`href="/${path}"`));
    }
  }
});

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
    assert.ok(html.includes(path.startsWith('en/') ? 'Stable (recommended)' : '稳定版（推荐）'));
    assert.ok(html.includes(path.startsWith('en/') ? 'Preview' : '预览版'));
  }
  assert.ok(read('_headers').includes(`connect-src 'self' ${canonical}`));
  const js = readdirSync(new URL('assets/', output)).filter(file => file.endsWith('.js')).map(file => read(`assets/${file}`)).join('\n');
  assert.doesNotMatch(js, /api\.github\.com|registry\.npmjs\.org|quetzal\.plutokeating\.beer\/api\/releases/);
});
