import type { DshContext } from "./dsh-types.js";
import { type LocatedQz } from "./qz-locate.js";
/** Cordis 插件名；也用于诊断。 */
export declare const name = "quetzalcoatl";
/** 依赖的宿主服务：提示词与 MCP 管理。 */
export declare const inject: string[];
/** 调用方可注入的选项（测试与诊断）。 */
export interface ApplyOptions {
    /** 每次钩子的时限。 */
    readonly hookTimeoutMs?: number;
    /** 定位 `qz`；默认 {@link locateQz}。 */
    readonly locate?: () => LocatedQz | null;
    /** 会话头没有 cwd 时的兜底目录。 */
    readonly fallbackCwd?: string;
    /**
     * 找不到运行时时是否在后台拉取完整发布。默认开；环境变量 `QUETZALCOATL_DSH_NO_BOOTSTRAP=1`
     * 可以关掉（测试与离线的 CI 用）。
     */
    readonly autoBootstrap?: boolean;
}
/**
 * 挂上 Quetzalcoatl：登记 MCP、按会话注入核心与往事、守住 shell 冒充。
 * @param ctx 插件上下文。
 * @param options 可注入的时限与定位方式。
 */
export declare function apply(ctx: DshContext, options?: ApplyOptions): void;
