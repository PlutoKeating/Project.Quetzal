import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const patch = readFileSync(join(root, "cordis.patch.yml"), "utf8");
const manifest: Record<string, unknown> = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));

function sourceFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...sourceFiles(path));
    else if (entry.name.endsWith(".ts")) out.push(path);
  }
  return out;
}

const sources = sourceFiles(join(root, "src"));

test("没有占位符或机器相关路径", () => {
  for (const file of [patch, ...sources.map((path) => readFileSync(path, "utf8"))]) {
    assert.ok(!file.includes("{{"), "不得出现 {{ 占位符");
    assert.ok(!file.includes("}}"), "不得出现 }} 占位符");
    assert.ok(!file.includes("/home/"), "不得写死家目录路径");
    assert.ok(!file.includes("QZ_BIN_RAW"), "不得回到模板替换式路径");
  }
});

test("补丁插入一个带注入的宿主插件", () => {
  assert.match(patch, /^\s*-\s*insert:/m);
  assert.match(patch, /^\s*-\s*id:\s*quetzalcoatl\s*$/m);
  assert.match(patch, /^\s*name:\s*"\.\/lib\/index\.js"\s*$/m);
  assert.match(patch, /inject:\s*\[systemPrompt,\s*tools\]/);
  assert.ok(!patch.includes("mcpManager"), "不再依赖 0.2.2 才有的服务");
  assert.ok(!patch.includes("dsh-mcp-client"), "不使用带 peer 版本限制的客户端");
});

test("包清单与 dsh bundle 声明", () => {
  assert.equal(manifest["name"], "quetzalcoatl-dsh-bundle");
  assert.equal(manifest["version"], JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")).version);
  assert.equal(manifest["license"], "Apache-2.0");
  assert.equal(manifest["type"], "module");
  assert.equal(manifest["main"], "./lib/index.js");
  assert.deepEqual(manifest["files"], ["lib/", "cordis.patch.yml", "README.md", "LICENSE"]);
  assert.deepEqual(manifest["engines"], { dsh: ">=0.2.0 <0.3.0", node: ">=24.9.0" });
  assert.deepEqual(manifest["dsh"], {
    manifestVersion: 1,
    bundle: { patch: "./cordis.patch.yml" },
  });
});

test("安装期不跑任何脚本", () => {
  const scripts = (manifest["scripts"] ?? {}) as Record<string, string>;
  for (const forbidden of ["install", "postinstall", "prepare", "preinstall"]) {
    assert.equal(scripts[forbidden], undefined, `package.json 不得含 ${forbidden} 脚本`);
  }
  const dev = manifest["devDependencies"] as Record<string, string>;
  assert.match(dev["typescript"] ?? "", /^5\.9\.\d+$/);
  assert.match(dev["@types/node"] ?? "", /^24\.\d+\.\d+$/);
});

test("平台子包带 os/cpu 约束", () => {
  const expected: Record<string, { os: string[]; cpu: string[] }> = {
    "win32-x64": { os: ["win32"], cpu: ["x64"] },
    "linux-x64": { os: ["linux"], cpu: ["x64"] },
    "linux-arm64": { os: ["linux"], cpu: ["arm64"] },
  };
  for (const [dir, constraint] of Object.entries(expected)) {
    const child: Record<string, unknown> = JSON.parse(
      readFileSync(join(root, "platform", dir, "package.json"), "utf8"),
    );
    assert.equal(child["name"], `quetzalcoatl-dsh-bundle-${dir}`);
    assert.equal(child["version"], JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")).version);
    assert.equal(child["license"], "Apache-2.0");
    assert.deepEqual(child["os"], constraint.os);
    assert.deepEqual(child["cpu"], constraint.cpu);
  }
});
