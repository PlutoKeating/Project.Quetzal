#!/usr/bin/env bash
# Windows 安装器的主程序必须能执行 Velopack 的 --veloapp-* 生命周期钩子：
#   - x64 的 mainExe 是 GleanIt 外壳；外壳把钩子参数原样转给同目录的 qz.exe；
#   - arm64 的 mainExe 目前仍是 qz.exe，它自己实现钩子；
#   - Setup.exe 静默安装的非零退出必须让 CI 失败，不能被 `set +e` 吞掉。
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
WORKFLOW="$ROOT/.github/workflows/release.yml"
APP="$ROOT/surfaces/windows/src/Quetzalcoatl.App/App.xaml.cs"
QZ="$ROOT/crates/quetzalcoatl-daemon/src/bin/qz.rs"

fail() {
  printf 'FAIL: %s\n' "$*" >&2
  exit 1
}

[ -f "$WORKFLOW" ] || fail "missing release workflow"
[ -f "$APP" ] || fail "missing WinUI app entry"
[ -f "$QZ" ] || fail "missing qz hook implementation"

for flag in --veloapp-install --veloapp-uninstall; do
  grep -q -- "$flag" "$QZ" || fail "qz.exe does not implement $flag"
  grep -q -- "$flag" "$APP" || fail "Quetzalcoatl.App.exe does not forward $flag"
done

grep -q -- '--mainExe Quetzalcoatl.App.exe' "$WORKFLOW" || fail "x64 Setup does not launch the GleanIt shell"
grep -q -- '--mainExe qz.exe' "$WORKFLOW" || fail "arm64 Setup does not launch qz.exe"
grep -q -- 'qz.exe' "$APP" || fail "the shell does not forward to a sibling qz.exe"
grep -q -- 'WaitForExit' "$APP" || fail "the shell does not wait for the hook to finish"
grep -q -- 'Environment.Exit' "$APP" || fail "the shell does not propagate the hook exit code"

grep -q -- '--packTitle GleanIt' "$WORKFLOW" || fail "Velopack packTitle is not GleanIt"
grep -q -- '--packAuthors GleanIt' "$WORKFLOW" || fail "Velopack packAuthors is not GleanIt"

[ "$(grep -c 'rc=\$?' "$WORKFLOW")" -eq 2 ] || fail "silent Setup exit codes are not captured"
[ "$(grep -c 'exit "\$rc"' "$WORKFLOW")" -eq 2 ] || fail "silent Setup failures do not fail CI"

printf 'windows installer hooks: ok\n'
