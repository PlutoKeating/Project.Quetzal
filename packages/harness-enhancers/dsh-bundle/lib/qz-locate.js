import { createRequire } from "node:module";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { homedir } from "node:os";
// `qz` 可能来自三个地方，按可信度排序：显式环境变量、安装器写的回执、平台子包。
// 不依赖 PATH：dsh 以宿主用户身份运行时，PATH 未必含安装目录。
export function locateQz(env = process.env) {
    const explicit = env["QUETZALCOATL_QZ"];
    if (explicit !== undefined && explicit !== "")
        return explicit;
    const home = env["QUETZALCOATL_HOME"] ?? (process.platform === "win32"
        ? join(env["LOCALAPPDATA"] ?? join(homedir(), "AppData", "Local"), "Quetzalcoatl")
        : join(homedir(), ".quetzalcoatl"));
    const receipt = join(home, "install", "receipt.json");
    if (existsSync(receipt)) {
        try {
            const parsed = JSON.parse(readFileSync(receipt, "utf8"));
            if (typeof parsed === "object" && parsed !== null) {
                const qz = parsed["qz_bin"];
                if (typeof qz === "string" && qz !== "" && existsSync(qz))
                    return qz;
            }
        }
        catch {
            /* 回执坏了就继续找平台子包 */
        }
    }
    const suffix = process.platform === "win32" ? "qz.exe" : "qz";
    const platform = `${process.platform}-${process.arch}`;
    try {
        const require = createRequire(import.meta.url);
        const resolved = require.resolve(`@quetzalcoatl/dsh-bundle-${platform}/${suffix}`);
        if (existsSync(resolved))
            return resolved;
    }
    catch {
        /* 平台子包未安装：首启引导会给出明确状态 */
    }
    return null;
}
