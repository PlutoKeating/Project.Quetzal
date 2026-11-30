/** 查找所需的宿主事实，测试可注入。 */
export interface LocateOptions {
    readonly env?: Readonly<Record<string, string | undefined>>;
    readonly platform?: string;
    readonly arch?: string;
    /** 平台子包能否被解析；默认用 `require.resolve`。 */
    readonly resolvePackage?: (name: string) => string | null;
}
/** 一次查找的结果。 */
export interface LocatedQz {
    /** `qz` 的绝对路径。 */
    readonly path: string;
    /** 命中的来源，写诊断用。 */
    readonly source: "env" | "receipt" | "platform-package" | "path";
}
/** Windows 上 `%LOCALAPPDATA%\Quetzalcoatl`，其余 `~/.quetzalcoatl`。 */
export declare function quetzalcoatlHome(env?: Readonly<Record<string, string | undefined>>): string;
/** `<QUETZALCOATL_HOME>/install/receipt.json`。 */
export declare function receiptPath(env?: Readonly<Record<string, string | undefined>>): string;
/**
 * 找到 `qz`。
 * @param options 可注入的环境与平台事实。
 * @returns 命中的路径与来源；找不到时为 null。
 */
export declare function locateQz(options?: LocateOptions): LocatedQz | null;
/**
 * 把找到的 `qz` 写回 receipt.json。只补齐已有回执，绝不新建半装状态。
 * @param qzPath 已找到的 `qz` 路径。
 * @param env 宿主环境。
 * @returns 是否真的写了文件。
 */
export declare function recordQzPath(qzPath: string, env?: Readonly<Record<string, string | undefined>>): boolean;
