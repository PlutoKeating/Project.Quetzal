import { expect, test } from "@playwright/test";

test.use({ colorScheme: "light", reducedMotion: "reduce", viewport: { width: 320, height: 720 } });

test("设备深链离线用本地字体；晨光与深色都跨刷新保留", async ({ page, baseURL }, info) => {
  const foreign: string[] = [];
  const origin = new URL(baseURL!).origin;
  await page.route(/^https?:/, route => {
    if (new URL(route.request().url()).origin === origin) return route.continue();
    foreign.push(route.request().url());
    return route.abort();
  });
  await page.goto("/#/devices");
  const theme = page.getByRole("checkbox", { name: "晨光主题" });
  const body = page.locator("body");
  await expect(page.getByRole("heading", { name: "这台设备" })).toBeVisible();
  await expect(theme).not.toBeChecked();
  await expect(body).toHaveCSS("background-color", "rgb(0, 0, 0)");
  expect(await page.evaluate(async () => (await document.fonts.load('400 16px "Sora"', 'GleanIt')).length)).toBeGreaterThan(0);
  await info.attach("devices-dark", { body: await page.screenshot(), contentType: "image/png" });
  await theme.focus();
  await page.keyboard.press("Space");
  await page.emulateMedia({ colorScheme: "dark" });
  await page.reload();
  await expect(theme).toBeChecked();
  await expect(body).toHaveCSS("background-color", "rgb(255, 252, 247)");
  await expect(body).toHaveCSS("color", "rgb(40, 32, 57)");
  await expect(page.getByRole("heading", { name: "这台设备" })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(320);
  await info.attach("devices-morning", { body: await page.screenshot(), contentType: "image/png" });
  await theme.uncheck();
  await page.reload();
  await expect(theme).not.toBeChecked();
  await expect(body).toHaveCSS("background-color", "rgb(0, 0, 0)");
  expect(foreign).toEqual([]);
});

test("未知外观回深色，禁用持久化仍可手动切换", async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem("gleanit.theme", "unknown");
    Storage.prototype.setItem = () => { throw new DOMException("blocked", "SecurityError"); };
  });
  await page.goto("/#/devices");
  const theme = page.getByRole("checkbox", { name: "晨光主题" });
  await expect(theme).not.toBeChecked();
  await theme.check();
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(255, 252, 247)");
  await theme.uncheck();
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(0, 0, 0)");
});
