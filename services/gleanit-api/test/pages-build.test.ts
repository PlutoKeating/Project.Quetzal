// Pages 产物：gleanit-web 直接上传 build/client；/install、_headers、_redirects 必须随构建产出。
// 测试只在 website 已构建时执行，避免单测顺序依赖；README 与 package.json 的部署配置始终检查。
import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath, URL } from "node:url";
import { describe, expect, it } from "vitest";

const build = fileURLToPath(new URL("../../../website/build/client", import.meta.url));
const built = existsSync(build);

describe("GleanIt Pages 部署配置", () => {
  it("website/package.json 提供 gleanit-web 的直接上传脚本", () => {
    const pkg = JSON.parse(readFileSync(fileURLToPath(new URL("../../../website/package.json", import.meta.url)), "utf8")) as {
      scripts?: Record<string, string>;
    };
    expect(pkg.scripts?.["deploy:pages"]).toBe("wrangler pages deploy build/client --project-name gleanit-web");
  });

  it("文档记录 Pages 项目、自定义域与 D1 id", () => {
    const api = readFileSync(fileURLToPath(new URL("../README.md", import.meta.url)), "utf8");
    expect(api).toContain("gleanit-web");
    expect(api).toContain("gleanit.plutokeating.beer");
    expect(api).toContain("681b6ae5-7874-4091-a39b-141efc817202");
    const site = readFileSync(fileURLToPath(new URL("../../../website/README.md", import.meta.url)), "utf8");
    expect(site).toContain("gleanit-web");
    expect(site).toContain("quetzalcoatl");
  });
});

describe.skipIf(!built)("Pages 构建产物", () => {
  it("包含 install、_headers、_redirects", () => {
    for (const name of ["install", "_headers", "_redirects"]) {
      expect(existsSync(`${build}/${name}`), name).toBe(true);
    }
    expect(readFileSync(`${build}/_headers`, "utf8")).toContain("/install");
    expect(readFileSync(`${build}/_redirects`, "utf8").length).toBeGreaterThan(0);
  });
});
