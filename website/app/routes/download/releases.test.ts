import { afterEach, expect, it, vi } from "vitest";
import { loadReleases, offerFor } from "./route";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
});

it("only substitutes the same architecture and package purpose when stable omits it", () => {
  const s = { tag_name: "v2.1.5", assets: [{ name: "quetzalcoatl-2.1.5-windows-x64.zip" }] };
  const setup = { name: "quetzalcoatl-2.1.6-windows-x64-Setup.exe" };
  const p = { tag_name: "v2.1.6", assets: [setup] };
  expect(offerFor("windows-x64", "stable", s, p)).toEqual({ release: p, asset: setup, fallback: true });
  expect(offerFor("windows-arm64", "stable", s, p).asset).toBeUndefined();
  expect(offerFor("windows-x64", "preview", p, p)).toEqual({ release: p, asset: setup, fallback: false });
});

it("Pages reads only the release Worker even when it is unavailable", async () => {
  vi.stubEnv("VITE_GLEANIT_PAGES", "1");
  const get = vi.fn().mockResolvedValue(new Response(null, { status: 503 }));
  vi.stubGlobal("fetch", get);
  await expect(loadReleases()).rejects.toThrow();
  expect(get.mock.calls.map(([url]) => url)).toEqual(["https://gleanit.plutokeating.beer/api/releases"]);
});

it("both builds read the official release list", async () => {
  const get = vi.fn().mockResolvedValue(Response.json([]));
  vi.stubGlobal("fetch", get);
  expect(await loadReleases()).toEqual([]);
  expect(get.mock.calls.map(([url]) => url)).toEqual(["https://gleanit.plutokeating.beer/api/releases"]);
});

it("rejects the entire list if an old endpoint returns release metadata without channel authority", async () => {
  const tag = "v2.1.6";
  const assets = ["SHA256SUMS", "SHA256SUMS.sig", "quetzalcoatl-2.1.6-linux-arm64.tar.gz"].map((name) => ({
    name,
    browser_download_url: `https://gleanit.plutokeating.beer/dl/${tag}/${name}`,
  }));
  const get = vi.fn().mockResolvedValue(Response.json([{ tag_name: tag, assets }]));
  vi.stubGlobal("fetch", get);
  await expect(loadReleases()).rejects.toThrow();
  expect(get).toHaveBeenCalledTimes(1);
});
