// 宿主专用入口（hook / mcp / statusline）只能由 dsh 自己调用。
// 模型若在 shell 或 terminal_send 里调用它们，就能冒充宿主写记忆，必须在执行前拒绝。
const HOST_ONLY = new Set(["hook", "mcp", "statusline"]);
const WRAPPERS = new Set(["sudo", "env", "exec", "command", "nohup", "time", "timeout", "xargs", "eval", "bash", "sh", "zsh", "dash", "pwsh", "powershell", "cmd"]);
function segments(text) {
    return text
        .replace(/["'`()]/g, " ")
        .split(/[;|&\r\n]+/)
        .map((segment) => segment.split(/\s+/).map((part) => part.trim()).filter((part) => part !== ""))
        .filter((parts) => parts.length > 0);
}
function basename(token) {
    const parts = token.split(/[\\/]/);
    return (parts[parts.length - 1] ?? "").toLowerCase();
}
function isQz(token) {
    const name = basename(token);
    return name === "qz" || name === "qz.exe";
}
function isAssignment(token) {
    return /^[A-Za-z_][A-Za-z0-9_]*=/.test(token);
}
// 返回命中的原因；没有命中返回 null。
export function hostOnlyReason(text) {
    for (const parts of segments(text)) {
        let i = 0;
        while (i < parts.length && (isAssignment(parts[i] ?? "") || WRAPPERS.has(basename(parts[i] ?? "")))) {
            i += 1;
        }
        // 跳过包装器自己的选项（`bash -c`、`timeout 10` 之类）。
        while (i < parts.length && (/^-/.test(parts[i] ?? "") || /^\d+$/.test(parts[i] ?? ""))) {
            i += 1;
        }
        if (i >= parts.length || !isQz(parts[i] ?? ""))
            continue;
        for (let j = i + 1; j < parts.length; j += 1) {
            const sub = (parts[j] ?? "").toLowerCase();
            if (sub.startsWith("-"))
                continue;
            if (HOST_ONLY.has(sub)) {
                return `不能在命令行里调用 qz ${sub}：那是宿主自己调用的入口。`;
            }
            break;
        }
    }
    return null;
}
export function commandText(args) {
    if (typeof args !== "object" || args === null)
        return null;
    const record = args;
    const command = record["command"];
    if (typeof command === "string")
        return command;
    if (Array.isArray(command))
        return command.filter((p) => typeof p === "string").join(" ");
    // dsh 的 terminal_send 用 `text`，不是 `command`。
    const text = record["text"];
    return typeof text === "string" ? text : null;
}
