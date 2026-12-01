// 找到本机的 `qz`。
//
// 顺序（先到先得，全部失败才返回 null）：
//   1. `QUETZALCOATL_QZ` 环境变量——安装器或用户显式指定；
//   2. `<QUETZALCOATL_HOME>/install/receipt.json` 里记下的路径；
//   3. 平台子包 `quetzalcoatl-dsh-bundle-<os>-<arch>` 携带的 `qz`（`require.resolve`）；
//   4. PATH 里的 `qz` / `qz.exe`（最后兜底，不作为可靠依赖）。
//
// 找到之后把路径写回 receipt.json，让下一次启动不必再猜。写不进去也不影响启动。
import { createRequire } from "node:module";
import { existsSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
const requireFromHere = createRequire(import.meta.url);
/** Windows 上 `%LOCALAPPDATA%\Quetzalcoatl`，其余 `~/.quetzalcoatl`。 */
export function quetzalcoatlHome(env = process.env) {
    const explicit = env["QUETZALCOATL_HOME"];
    if (typeof explicit === "string" && explicit !== "")
        return explicit;
    if ((env["OS"] ?? "").toLowerCase().startsWith("windows")) {
        const localAppData = env["LOCALAPPDATA"];
        if (typeof localAppData === "string" && localAppData !== "") {
            return join(localAppData, "Quetzalcoatl");
        }
    }
    return join(homedir(), ".quetzalcoatl");
}
/** `<QUETZALCOATL_HOME>/install/receipt.json`。 */
export function receiptPath(env = process.env) {
    return join(quetzalcoatlHome(env), "install", "receipt.json");
}
function isFile(path) {
    try {
        return existsSync(path);
    }
    catch {
        return false;
    }
}
function readJson(path) {
    try {
        const parsed = JSON.parse(readFileSync(path, "utf8"));
        if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed))
            return null;
        return parsed;
    }
    catch {
        return null;
    }
}
function candidateNames(platform) {
    return platform === "win32" ? ["qz.exe", "qz"] : ["qz"];
}
/** 从 receipt 里读路径：显式字段优先，其次按安装布局推断。 */
function qzFromReceipt(receipt, platform) {
    for (const key of ["qz_bin", "qz_path", "qz", "qzPath"]) {
        const value = receipt[key];
        if (typeof value === "string" && value !== "" && isFile(value))
            return value;
    }
    const roots = [receipt["install_root"], receipt["program_root"], receipt["installRoot"]];
    const names = candidateNames(platform);
    for (const root of roots) {
        if (typeof root !== "string" || root === "")
            continue;
        for (const name of names) {
            for (const dir of ["bin", ".", "current"]) {
                const candidate = join(root, dir, name);
                if (isFile(candidate))
                    return candidate;
            }
        }
    }
    return null;
}
/** 平台子包里携带的 `qz`。 */
function qzFromPlatformPackage(platform, arch, resolvePackage) {
    const name = "quetzalcoatl-dsh-bundle-" + platform + "-" + arch;
    const manifest = resolvePackage(name + "/package.json");
    if (manifest === null)
        return null;
    const dir = dirname(manifest);
    for (const candidate of candidateNames(platform)) {
        const path = join(dir, candidate);
        if (isFile(path))
            return path;
    }
    return null;
}
/** PATH 里的 `qz`，最后兜底。 */
function qzFromPath(env, platform) {
    const raw = env["PATH"] ?? env["Path"] ?? "";
    if (raw === "")
        return null;
    const names = candidateNames(platform);
    for (const dir of raw.split(platform === "win32" ? ";" : ":")) {
        if (dir === "")
            continue;
        for (const name of names) {
            const candidate = join(dir, name);
            if (isFile(candidate))
                return candidate;
        }
    }
    return null;
}
/**
 * 找到 `qz`。
 * @param options 可注入的环境与平台事实。
 * @returns 命中的路径与来源；找不到时为 null。
 */
export function locateQz(options = {}) {
    const env = options.env ?? process.env;
    const platform = options.platform ?? process.platform;
    const arch = options.arch ?? process.arch;
    const resolvePackage = options.resolvePackage ??
        ((name) => {
            try {
                return requireFromHere.resolve(name);
            }
            catch {
                return null;
            }
        });
    const fromEnv = env["QUETZALCOATL_QZ"];
    if (typeof fromEnv === "string" && fromEnv !== "" && isFile(fromEnv)) {
        return { path: fromEnv, source: "env" };
    }
    const receipt = readJson(receiptPath(env));
    if (receipt !== null) {
        const fromReceipt = qzFromReceipt(receipt, platform);
        if (fromReceipt !== null)
            return { path: fromReceipt, source: "receipt" };
    }
    const fromPlatform = qzFromPlatformPackage(platform, arch, resolvePackage);
    if (fromPlatform !== null)
        return { path: fromPlatform, source: "platform-package" };
    const fromPath = qzFromPath(env, platform);
    if (fromPath !== null)
        return { path: fromPath, source: "path" };
    return null;
}
/**
 * 把找到的 `qz` 写回 receipt.json。只补齐已有回执，绝不新建半装状态。
 * @param qzPath 已找到的 `qz` 路径。
 * @param env 宿主环境。
 * @returns 是否真的写了文件。
 */
export function recordQzPath(qzPath, env = process.env) {
    const path = receiptPath(env);
    const receipt = readJson(path);
    if (receipt === null)
        return false;
    if (receipt["qz_path"] === qzPath)
        return false;
    const next = { ...receipt, qz_path: qzPath };
    const temp = path + ".tmp";
    try {
        writeFileSync(temp, JSON.stringify(next, null, 2) + "\n", "utf8");
        renameSync(temp, path);
        return true;
    }
    catch {
        return false;
    }
}
