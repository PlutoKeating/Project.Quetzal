export type Json = Record<string, unknown>;
export interface ContentBlock {
    readonly type: string;
    readonly text?: string;
}
export interface UserMessage {
    readonly content: readonly ContentBlock[];
    readonly source?: {
        readonly kind?: string;
    };
}
export interface SessionHeader {
    readonly id?: string;
    readonly cwd?: string;
    readonly origin?: string;
}
export interface Agent {
    readonly session?: {
        readonly header?: SessionHeader;
    };
    readonly delegationDepth?: number;
}
export interface PreStep {
    readonly agent: Agent;
    readonly messages: UserMessage[];
}
export interface ToolExecution {
    readonly name: string;
    readonly arguments: unknown;
    readonly agent?: Agent;
}
export type PreToolDecision = {
    kind: "allow";
} | {
    kind: "deny";
    reason: string;
};
export interface Disposer {
    (): void;
}
export interface McpServer {
    readonly serverName: string;
    readonly transport: "stdio";
    readonly command: string;
    readonly args: string[];
}
export interface Context {
    on(event: "agent/pre-step", listener: (payload: PreStep, next: () => Promise<unknown>) => Promise<unknown>): Disposer;
    on(event: "tools/pre-execute", listener: (exec: ToolExecution, next: () => Promise<PreToolDecision>) => Promise<PreToolDecision>): Disposer;
    on(event: "agent/turn-stopping", listener: (payload: {
        readonly agent: Agent;
    }) => Promise<void>): Disposer;
    readonly systemPrompt: {
        context(context: {
            name: string;
            order: number;
            interpolate: boolean;
            text: () => string;
        }): Disposer;
    };
    readonly mcpManager: {
        register(server: McpServer): Disposer;
    };
}
