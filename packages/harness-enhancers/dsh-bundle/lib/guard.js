// 宿主侧的守卫：子代理判断，以及挡住模型在命令行里调用只供宿主使用的入口。
//
// 守卫必须在守护进程不在时也成立，所以它是纯函数，不经过 `qz hook`。
// 这里只是第一道闸（挡住顺手而为的冒充），真正的限制仍由 `qz` 自己执行一次。
/** 只供宿主调用、不该由模型在命令行里调用的子命令。 */
const HOST_ONLY_SUBCOMMANDS = ["hook", "mcp", "statusline"];
/** 常见的包装命令：它们后面跟着的才是真正执行的命令。 */
const SHELL_WRAPPERS = [
    "sudo",
    "env",
    "exec",
    "command",
    "nohup",
    "time",
    "timeout",
    "xargs",
    "eval",
    "bash",
    "sh",
    "zsh",
    "dash",
    "pwsh",
    "powershell",
    "cmd",
];
/** 拒绝时的说明。 */
export const HOST_ONLY_DENIAL = "这些是宿主自己调用的入口，不能在命令行里调用。要记住、纠正或忘掉什么，请用对应的工具，并由用户亲口说出来。";
/** 我们自己的 MCP 工具名前缀：`mcp__quetzalcoatl__recall`。 */
const OWN_TOOL_PREFIX = "mcp__quetzalcoatl__";
/**
 * 子代理会话？子代理不注入核心、不登记钩子。
 * @param header dsh 会话头。
 * @returns 该会话是否由委派产生。
 */
export function isSubagentSession(header) {
    return header.origin === "subagent" || (header.delegationDepth ?? 0) > 0;
}
/**
 * 会话的真实工作目录。
 * @param header dsh 会话头。
 * @param fallback 宿主没有记录 cwd 时的兜底值。
 * @returns 会话创建时的绝对工作目录。
 */
export function sessionCwd(header, fallback) {
    const cwd = header.cwd;
    return typeof cwd === "string" && cwd !== "" ? cwd : fallback;
}
/**
 * 取出一次调用里真正会进 shell 的命令：`command`（字符串或参数组）。
 * @param args 工具参数，形状随宿主工具而定。
 * @returns 待检查的命令片段，按出现顺序。
 */
export function commandTargetsOf(args) {
    if (typeof args !== "object" || args === null)
        return [];
    const command = args["command"];
    if (typeof command === "string")
        return [command];
    if (Array.isArray(command)) {
        const parts = command.filter((part) => typeof part === "string");
        return parts.length > 0 ? [parts.join(" ")] : [];
    }
    return [];
}
/** `terminal_send` 把文字直接写进持久终端，同样可以打出 `qz hook`。 */
export function isTerminalSend(toolName) {
    return toolName === "terminal_send" || toolName.endsWith("__terminal_send");
}
/**
 * 一次调用里可以被用来冒充的入口：shell 命令，以及 `terminal_send` 的 text。
 * @param toolName 宿主看到的工具名。
 * @param args 工具参数。
 * @returns 待检查的文字片段。
 */
export function shellTargetsOf(toolName, args) {
    const targets = commandTargetsOf(args);
    if (!isTerminalSend(toolName))
        return targets;
    if (typeof args !== "object" || args === null)
        return targets;
    const text = args["text"];
    if (typeof text === "string")
        targets.push(text);
    return targets;
}
/** 把一条命令行切成真正会被执行的段。 */
function segments(text) {
    const normalized = text
        // Windows 路径用反斜杠；当路径分隔符处理，比当成转义更有用。
        .replace(/\\/g, "/")
        // 引号、反引号、括号与变量展开不改变「哪个词是命令」，先抹平。
        .replace(/['"`(){}]/g, " ");
    return normalized.split(/[;|&\n]/);
}
/** 一个词是不是环境变量赋值（`FOO=bar`）。 */
function isAssignment(word) {
    const at = word.indexOf("=");
    if (at <= 0)
        return false;
    const name = word.slice(0, at);
    return !name.includes("/");
}
/** 命令名：去掉目录部分，统一小写（Windows 不区分大小写）。 */
function commandName(word) {
    return (word.replace(/\\/g, "/").split("/").at(-1) ?? "").toLowerCase();
}
/** 从 `words[index]` 起找第一条非参数子命令。 */
function subcommandFrom(words, index) {
    let at = index;
    while (at < words.length) {
        const word = words[at];
        at += 1;
        if (word === undefined)
            continue;
        // `qz` 自己的全局参数里只有 `--home` 带一个值。
        if (word === "--home") {
            at += 1;
            continue;
        }
        if (!word.startsWith("-"))
            return word.toLowerCase();
    }
    return null;
}
/** 一段命令是否在调用 `qz` 的宿主专用子命令。 */
function segmentCallsHostOnlyEntry(segment) {
    const words = segment.split(/\s+/).filter((word) => word !== "");
    let index = 0;
    // 找到这一段真正执行的命令：跳过环境变量赋值、参数与常见的包装命令。
    let command;
    while (index < words.length) {
        const word = words[index];
        index += 1;
        if (word === undefined)
            break;
        if (isAssignment(word) || word.startsWith("-") || SHELL_WRAPPERS.includes(word.toLowerCase())) {
            continue;
        }
        command = word;
        break;
    }
    if (command === undefined)
        return false;
    const name = commandName(command);
    if (name !== "qz" && name !== "qz.exe")
        return false;
    const subcommand = subcommandFrom(words, index);
    return subcommand !== null && HOST_ONLY_SUBCOMMANDS.includes(subcommand);
}
/** 按引号切词并保留整段引号内容，路径里的空格不会被拆开。 */
function quotedWords(text) {
    const words = [];
    let current = "";
    let quote = null;
    for (const character of text) {
        if (quote !== null) {
            if (character === quote)
                quote = null;
            else
                current += character;
            continue;
        }
        if (character === '"' || character === "'" || character === "`") {
            quote = character;
            continue;
        }
        if (/\s/.test(character) || /[;|&]/.test(character)) {
            if (current !== "")
                words.push(current);
            current = "";
            continue;
        }
        current += character;
    }
    if (current !== "")
        words.push(current);
    return words;
}
/** 引号里的绝对路径（含空格）也要能认出来。 */
function quotedCallsHostOnlyEntry(text) {
    const words = quotedWords(text);
    for (let index = 0; index < words.length; index += 1) {
        const name = commandName(words[index] ?? "");
        if (name !== "qz" && name !== "qz.exe")
            continue;
        const subcommand = subcommandFrom(words, index + 1);
        if (subcommand !== null && HOST_ONLY_SUBCOMMANDS.includes(subcommand))
            return true;
    }
    return false;
}
/**
 * 一条命令行（或终端输入）是否在调用只供宿主使用的 `qz` 子命令。
 * @param text 命令行或终端要送出的文字。
 * @returns 命中时返回 true。
 */
export function callsHostOnlyEntry(text) {
    return segments(text).some(segmentCallsHostOnlyEntry) || quotedCallsHostOnlyEntry(text);
}
/**
 * 这次工具调用是否必须被拒。
 * @param toolName 宿主看到的工具名。
 * @param args 工具参数。
 * @returns 需要拒绝时返回说明，否则 null。
 */
export function denyReasonFor(toolName, args) {
    for (const target of shellTargetsOf(toolName, args)) {
        if (callsHostOnlyEntry(target))
            return HOST_ONLY_DENIAL;
    }
    // 名字本身撞上我们的入口（例如有人把命令塞进工具名）也一并挡住。
    return callsHostOnlyEntry(toolName) ? HOST_ONLY_DENIAL : null;
}
/**
 * 宿主的哪个工具是我们自己的 MCP 工具。
 * @param toolName 宿主看到的工具名。
 * @returns 去掉前缀后的工具名，或 null。
 */
export function ownToolName(toolName) {
    if (!toolName.startsWith(OWN_TOOL_PREFIX))
        return null;
    return toolName.length > OWN_TOOL_PREFIX.length ? toolName.slice(OWN_TOOL_PREFIX.length) : null;
}
/**
 * 从一次工具调用里取出钩子要用的会话。
 * @param exec 工具调用。
 * @param fallbackCwd 会话头没有 cwd 时的兜底目录。
 * @returns 会话 id 与实际工作目录，或 null。
 */
export function hookSessionOf(exec, fallbackCwd) {
    const session = exec.agent?.session;
    if (session === undefined)
        return null;
    const id = session.id ?? session.header.id;
    if (typeof id !== "string" || id === "")
        return null;
    return { id, cwd: sessionCwd(session.header, fallbackCwd) };
}
/**
 * 只认用户亲手打的字：来源是 `user` 的消息里的文字块。
 * @param messages 本步取出的消息。
 * @returns 拼好的提示词文本，可能为空串。
 */
export function typedText(messages) {
    return messages
        .filter((message) => message.source?.kind === "user")
        .flatMap((message) => message.content)
        .filter((block) => block.type === "text" && typeof block.text === "string")
        .map((block) => block.text ?? "")
        .join("\n")
        .trim();
}
