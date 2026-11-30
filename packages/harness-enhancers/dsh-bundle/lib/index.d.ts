import type { ChildProcess } from "node:child_process";
import type { Agent, Context, Json, UserMessage } from "./dsh-types.js";
export declare const name = "quetzalcoatl";
export declare const inject: string[];
type SpawnLike = (command: string, args: string[], options: object) => ChildProcess;
export interface HookOptions {
    readonly qzBin: string;
    readonly timeoutMs?: number;
    readonly spawnImpl?: SpawnLike;
}
/** 把一个事件交给 `qz hook`，拿回它的答复；超时、出错、没有答复都当作没有。 */
export declare function makeHook(options: HookOptions): (event: Json) => Promise<Json | null>;
export declare function additionalContext(reply: Json | null): string;
export declare function denialReason(reply: Json | null): string | null;
export declare function ownToolName(tool: string): string | null;
export declare function typedText(messages: readonly UserMessage[]): string;
export declare function isSubagent(agent: Agent): boolean;
export declare function apply(ctx: Context): void;
export {};
