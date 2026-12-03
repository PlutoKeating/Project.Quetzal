import { expect, test } from "@playwright/test";

test.use({ colorScheme: "light", reducedMotion: "reduce", viewport: { width: 320, height: 720 } });

const SUN_PATH = "M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0ZM12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5";
const MOON_PATH = "M20.5 14.3A9 9 0 0 1 9.7 3.5a9 9 0 1 0 10.8 10.8Z";

test("设备深链离线用本地字体；日月按钮原页切换深浅色并跨刷新保留", async ({ page, baseURL }, info) => {
  const foreign: string[] = [];
  const origin = new URL(baseURL!).origin;
  await page.route(/^https?:/, route => {
    if (new URL(route.request().url()).origin === origin) return route.continue();
    foreign.push(route.request().url());
    return route.abort();
  });
  await page.goto("/#/devices");
  const theme = page.getByRole("button", { name: "浅色主题" });
  const glyph = theme.locator('[data-role="theme-glyph"]');
  const body = page.locator("body");
  await expect(page.getByRole("heading", { level: 2, name: "这台设备", exact: true })).toBeVisible();
  await expect(theme).toHaveAttribute("aria-pressed", "false");
  await expect(glyph).toHaveAttribute("d", SUN_PATH);
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await expect(body).toHaveCSS("background-color", "rgb(0, 0, 0)");
  expect(await page.evaluate(async () => (await document.fonts.load('400 16px "Sora"', 'GleanIt')).length)).toBeGreaterThan(0);
  await info.attach("devices-dark", { body: await page.screenshot(), contentType: "image/png" });
  await theme.click();
  await expect(theme).toHaveAttribute("aria-pressed", "true");
  await expect(glyph).toHaveAttribute("d", MOON_PATH);
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await expect(body).toHaveCSS("background-color", "rgb(255, 252, 247)");
  await expect(body).toHaveCSS("color", "rgb(40, 32, 57)");
  await page.emulateMedia({ colorScheme: "dark" });
  await page.reload();
  await expect(theme).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await expect(body).toHaveCSS("background-color", "rgb(255, 252, 247)");
  await expect(body).toHaveCSS("color", "rgb(40, 32, 57)");
  await expect(page.getByRole("heading", { level: 2, name: "这台设备", exact: true })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(320);
  await info.attach("devices-light", { body: await page.screenshot(), contentType: "image/png" });
  await theme.click();
  await expect(theme).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await page.reload();
  await expect(theme).toHaveAttribute("aria-pressed", "false");
  await expect(body).toHaveCSS("background-color", "rgb(0, 0, 0)");
  expect(foreign).toEqual([]);
});

test("未知外观回深色，禁用持久化仍可手动切换", async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem("gleanit.theme", "unknown");
    Storage.prototype.setItem = () => { throw new DOMException("blocked", "SecurityError"); };
  });
  await page.goto("/#/devices");
  const theme = page.getByRole("button", { name: "浅色主题" });
  await expect(theme).toHaveAttribute("aria-pressed", "false");
  await theme.click();
  await expect(theme).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(255, 252, 247)");
  await theme.click();
  await expect(theme).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(0, 0, 0)");
});

test("旧 morning 偏好首次读取即迁移为 light", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("gleanit.theme", "morning"));
  await page.goto("/#/devices");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await expect(page.getByRole("button", { name: "浅色主题" })).toHaveAttribute("aria-pressed", "true");
  expect(await page.evaluate(() => localStorage.getItem("gleanit.theme"))).toBe("light");
});

test("深浅主题之间只改变颜色、阴影与日月 glyph", async ({ page }) => {
  await page.goto("/#/devices");
  await page.evaluate(() => document.fonts.ready);
  const horizon = page.locator(".qz-optical-horizon");
  const darkHorizon = await horizon.evaluate((element) => getComputedStyle(element).backgroundImage);
  const inspect = () =>
    page.evaluate(() =>
      Array.from(document.querySelectorAll<HTMLElement>("html, body, body *")).map((element, index) => {
        const style = getComputedStyle(element);
        const stable: Record<string, string> = {};
        for (const property of style) {
          if (
            property.startsWith("--") ||
            /color|shadow|fill|stroke|filter/u.test(property) ||
            (property === "d" && element.matches('[data-role="theme-glyph"]'))
          ) {
            continue;
          }
          stable[property] = style.getPropertyValue(property).replace(/\b(?:rgba?|color)\([^)]*\)/gu, "<color>");
        }
        const { x, y, width, height } = element.getBoundingClientRect();
        return {
          node: `${index}:${element.localName}.${element.className}`,
          box: element.matches('[data-role="theme-glyph"]') ? "glyph" : { x, y, width, height },
          stable,
        };
      }),
    );

  const dark = await inspect();
  await page.getByRole("button", { name: "浅色主题" }).click();
  expect(await inspect()).toEqual(dark);
  await expect(horizon).not.toHaveCSS("background-image", darkHorizon);
});
