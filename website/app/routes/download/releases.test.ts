import { afterEach, expect, it, vi } from "vitest";
import { loadReleases } from "./route";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
});

it("Pages reads only the release Worker even when it is unavailable", async () => {
  vi.stubEnv("VITE_GLEANIT_PAGES", "1");
  const get = vi.fn().mockResolvedValue(new Response(null, { status: 503 }));
  vi.stubGlobal("fetch", get);
  await expect(loadReleases()).rejects.toThrow();
  expect(get.mock.calls.map(([url]) => url)).toEqual(["https://quetzal.plutokeating.beer/api/releases"]);
});

it("the ordinary site reads its same-origin release list", async () => {
  const get = vi.fn().mockResolvedValue(Response.json([]));
  vi.stubGlobal("fetch", get);
  expect(await loadReleases()).toEqual([]);
  expect(get.mock.calls.map(([url]) => url)).toEqual(["/api/releases"]);
});
