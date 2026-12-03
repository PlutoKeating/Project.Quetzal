// Run against a Pages preview or the public origin. Playwright is a QA tool only.
const { chromium } = require('playwright');
const { mkdirSync, writeFileSync } = require('node:fs');
const assert = require('node:assert/strict');
const [origin, output] = process.argv.slice(2);

function inspect() {
  const nodes = [...document.querySelectorAll('html,body,body *:not(script)')];
  return nodes.flatMap((el, index) => ['', '::before', '::after'].map(pseudo => {
    const css = getComputedStyle(el, pseudo || null);
    const entry = { node: `${index}:${el.localName}${pseudo}` };
    if (!pseudo && !el.matches('.site-theme-glyph')) entry.box = el.getBoundingClientRect().toJSON();
    for (const prop of css) {
      if (prop.startsWith('--') || /color|shadow/.test(prop) || ['fill', 'stroke', 'caret', 'accent-color'].includes(prop)) continue;
      if (prop === 'd' && el.matches('.site-theme-glyph')) continue;
      entry[prop] = css.getPropertyValue(prop).replace(/rgba?\([^)]*\)/g, '<color>');
    }
    return entry;
  }));
}

(async () => {
  mkdirSync(output, { recursive: true });
  const browser = await chromium.launch();
  try {
    const results = [];
    for (const width of [390, 1440]) {
      const context = await browser.newContext({ viewport: { width, height: 900 }, colorScheme: 'light' });
      const page = await context.newPage();
      for (const prefix of ['', '/en']) for (const path of ['/', '/download', '/docs/start/install', '/privacy']) {
        const url = `${origin}${prefix}${path === '/' && prefix ? '' : path}?qa=theme#reader`;
        await page.goto(url, { waitUntil: 'networkidle' });
        await page.evaluate(() => document.fonts.ready);
        const button = page.locator('button.site-theme');
        assert.equal(await button.getAttribute('aria-pressed'), 'false');
        const name = `${width}-${(prefix + path).replaceAll('/', '_')}`;
        await button.hover();
        await page.screenshot({ path: `${output}/${name}-dark.png`, fullPage: true });
        const read = () => page.evaluate(() => ({
          theme: document.documentElement.dataset.theme, url: location.href, y: scrollY,
          bg: getComputedStyle(document.body).backgroundColor, d: getComputedStyle(document.querySelector('.site-theme-glyph')).d,
          samples: [...document.querySelectorAll('main p,main code')].slice(0, 12).map(el => [el.tagName, getComputedStyle(el).font, getComputedStyle(el).color]),
        }));
        const dark = await read();
        // Keep both computed snapshots in Chromium; only differences leave the page.
        await page.evaluate(inspect.toString().replace(/^function inspect\(\)/, 'window.inspectTheme = function()'));
        await page.evaluate(() => { window.darkTheme = window.inspectTheme(); });
        await button.click();
        const light = await read();
        const diff = await page.evaluate(() => {
          const current = window.inspectTheme();
          const diffs = [];
          if (current.length !== window.darkTheme.length) diffs.push('node count');
          for (const [i, row] of current.entries()) for (const [key, value] of Object.entries(row)) {
            const prev = window.darkTheme[i]?.[key];
            if (JSON.stringify(prev) !== JSON.stringify(value) && diffs.length < 20) diffs.push([row.node, key, prev, value]);
          }
          return { rows: current.length, diffs };
        });
        assert.deepEqual(diff.diffs, [], `${name} ${JSON.stringify(diff.diffs)}`);
        assert.deepEqual([dark.theme, light.theme, light.url, light.y], ['dark', 'light', dark.url, dark.y]);
        assert.notEqual(light.bg, dark.bg);
        assert.notEqual(light.d, dark.d);
        await page.screenshot({ path: `${output}/${name}-light.png`, fullPage: true });
        await page.reload();
        assert.equal(await button.getAttribute('aria-pressed'), 'true');
        await page.goto(`${origin}/en/about`);
        assert.equal(await button.getAttribute('aria-pressed'), 'true');
        await button.focus();
        await button.press('Space');
        assert.equal(await button.getAttribute('aria-pressed'), 'false');
        assert.ok(await button.evaluate(el => el === document.activeElement));
        results.push({ name, compared: diff.rows, dark, light });
        console.log(name, diff.rows, 'computed snapshots match');
      }
      await page.evaluate(() => localStorage.setItem('gleanit.theme', 'morning'));
      await page.goto(`${origin}/docs/start/install`, { waitUntil: 'networkidle' });
      await page.evaluate(() => document.fonts.ready);
      assert.deepEqual(await page.evaluate(() => [document.documentElement.dataset.theme, localStorage.getItem('gleanit.theme')]), ['light', 'light']);
      // Current pages have no editable field; exercise the retained-focus/input contract explicitly.
      const before = await page.evaluate(() => {
        const input = document.createElement('input'); document.querySelector('main').append(input);
        input.value = 'reader draft'; input.focus({ preventScroll: true }); input.setSelectionRange(2, 6);
        window.scrollTo(0, 120); return scrollY;
      });
      assert.ok(before > 0);
      const box = await page.locator('button.site-theme').boundingBox();
      await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      assert.equal(await page.locator('button.site-theme').getAttribute('aria-pressed'), 'false');
      assert.deepEqual(await page.evaluate(() => [document.activeElement.value, document.activeElement.selectionStart, document.activeElement.selectionEnd, scrollY]), ['reader draft', 2, 6, before]);
      await context.close();
    }
    writeFileSync(`${output}/computed.json`, JSON.stringify(results, null, 2));
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
