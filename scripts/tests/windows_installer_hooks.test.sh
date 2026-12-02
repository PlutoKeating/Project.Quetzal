#!/usr/bin/env bash
# Windows 安装器的主程序必须在 WinUI/XAML 初始化之前执行 Velopack 的 --veloapp-* 钩子：
#   - x64 的 mainExe 是 GleanIt 外壳；Program.Main 先把全部参数交给同目录 qz.exe；
#   - arm64 的 mainExe 目前仍是 qz.exe，它自己实现钩子；
#   - CI 必须观察回执、登录任务与卸载清理，而不只看 Setup 退出码。
# 所有源码断言先去掉 C# 注释，避免注释里的字样让测试误通过。
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
WORKFLOW="$ROOT/.github/workflows/release.yml"
APP_DIR="$ROOT/surfaces/windows/src/Quetzalcoatl.App"
PROGRAM="$APP_DIR/Program.cs"
HOOKS="$APP_DIR/VelopackHooks.cs"
APP="$APP_DIR/App.xaml.cs"
CSPROJ="$APP_DIR/Quetzalcoatl.App.csproj"
QZ="$ROOT/crates/quetzalcoatl-daemon/src/bin/qz.rs"

fail() {
  printf 'FAIL: %s\n' "$*" >&2
  exit 1
}

strip_comments() {
  perl -0pe 's{/\*.*?\*/}{}gs; s{//[^\n]*}{}g' "$1"
}

[ -f "$WORKFLOW" ] || fail "missing release workflow"
[ -f "$PROGRAM" ] || fail "missing custom WinUI Main"
[ -f "$HOOKS" ] || fail "missing Velopack hook helper"
[ -f "$APP" ] || fail "missing WinUI app entry"
[ -f "$CSPROJ" ] || fail "missing WinUI csproj"
[ -f "$QZ" ] || fail "missing qz hook implementation"

PROGRAM_CODE=$(strip_comments "$PROGRAM")
HOOKS_CODE=$(strip_comments "$HOOKS")
APP_CODE=$(strip_comments "$APP")
QZ_CODE=$(strip_comments "$QZ")
CSPROJ_CODE=$(perl -0pe 's{<!--.*?-->}{}gs' "$CSPROJ")

grep -q 'DISABLE_XAML_GENERATED_MAIN' <<<"$CSPROJ_CODE" || fail "csproj does not disable the generated WinUI Main"
grep -q 'VelopackHooks.TryRun' <<<"$PROGRAM_CODE" || fail "Program.Main does not try the Velopack hook"
grep -q 'Application.Start' <<<"$PROGRAM_CODE" || fail "Program.Main does not start WinUI"
grep -q 'new App()' <<<"$PROGRAM_CODE" || fail "Program.Main does not create App"
grep -q 'return exitCode' <<<"$PROGRAM_CODE" || fail "Program.Main does not propagate the hook exit code"
grep -q 'static int Main(string\[\] args)' <<<"$PROGRAM_CODE" || fail "Program.Main has the wrong signature"
grep -q 'STAThread' <<<"$PROGRAM_CODE" || fail "Program.Main is not STAThread"

HOOK_LINE=$(printf '%s\n' "$PROGRAM_CODE" | grep -n 'VelopackHooks.TryRun' | head -n1 | cut -d: -f1)
START_LINE=$(printf '%s\n' "$PROGRAM_CODE" | grep -n 'Application.Start' | head -n1 | cut -d: -f1)
[ -n "$HOOK_LINE" ] && [ -n "$START_LINE" ] || fail "could not locate hook and Application.Start"
[ "$HOOK_LINE" -lt "$START_LINE" ] || fail "Velopack hook handling must run before Application.Start"

for flag in --veloapp-install --veloapp-uninstall --veloapp-updated --veloapp-obsolete; do
  grep -q -- "$flag" <<<"$HOOKS_CODE" || fail "the shell does not handle $flag"
  grep -q -- "$flag" <<<"$QZ_CODE" || fail "qz.exe does not implement $flag"
done
if grep -q -- '--veloapp' <<<"$APP_CODE"; then
  fail "App.xaml.cs still handles hooks after XAML initialization"
fi

grep -q 'qz.exe' <<<"$HOOKS_CODE" || fail "the shell does not forward to a sibling qz.exe"
grep -q 'LocalApplicationData' <<<"$HOOKS_CODE" || fail "hook log is not under LOCALAPPDATA"
grep -q 'velopack-hook.log' <<<"$HOOKS_CODE" || fail "hook log filename is missing"
grep -q 'TryOpenLog' <<<"$HOOKS_CODE" || fail "hook log is not best-effort"
grep -q '25_000' <<<"$HOOKS_CODE" || fail "install/uninstall wait is not bounded to 25s"
grep -q '10_000' <<<"$HOOKS_CODE" || fail "updated/obsolete wait is not bounded to 10s"
grep -q 'process.Kill' <<<"$HOOKS_CODE" || fail "hook does not kill qz.exe on timeout"
grep -q 'process.WaitForExit' <<<"$HOOKS_CODE" || fail "hook does not wait for qz.exe"

grep -q -- '--mainExe Quetzalcoatl.App.exe' "$WORKFLOW" || fail "x64 Setup does not launch the GleanIt shell"
grep -q -- '--mainExe qz.exe' "$WORKFLOW" || fail "arm64 Setup does not launch qz.exe"
grep -q -- '--packTitle GleanIt' "$WORKFLOW" || fail "Velopack packTitle is not GleanIt"
grep -q -- '--packAuthors GleanIt' "$WORKFLOW" || fail "Velopack packAuthors is not GleanIt"

grep -q 'QUETZALCOATL_HOME' "$WORKFLOW" || fail "CI does not isolate the install home"
grep -q 'install/receipt.json' "$WORKFLOW" || fail "CI does not assert the qz install receipt"
grep -F 'rm -f "$hook_log"' "$WORKFLOW" >/dev/null || fail "CI does not clear the stale hook log"
[ "$(grep -c 'MSYS_NO_PATHCONV=1 schtasks /Query /TN "Quetzalcoatl Daemon"' "$WORKFLOW")" -eq 2 ] \
  || fail "schtasks must use MSYS_NO_PATHCONV=1 in both install and uninstall checks"
if grep -qE '^[[:space:]]*schtasks /Query' "$WORKFLOW"; then
  fail "bare schtasks /Query still relies on MSYS path rewriting"
fi
grep -q -- '--veloapp-uninstall' "$WORKFLOW" || fail "CI does not exercise the uninstall hook"
grep -q 'velopack-hook.log' "$WORKFLOW" || fail "CI does not assert the hook log"
grep -q '"online": false' "$WORKFLOW" || fail "CI does not assert the daemon actually stopped"
if grep -q '"online": true' "$WORKFLOW"; then
  fail "CI still checks the nonexistent online=true field"
fi

[ "$(grep -cE '^[[:space:]]*rc=\$\?' "$WORKFLOW")" -eq 2 ] || fail "silent Setup exit codes are not captured"
[ "$(grep -c 'exit "\$rc"' "$WORKFLOW")" -eq 2 ] || fail "silent Setup failures do not fail CI"

printf 'windows installer hooks: ok\n'
