#!/usr/bin/env bash
# 由维护者在本机发布 dsh 适配包。npm 登录或 Automation Token 由本机 npm 配置提供。
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT/packages/harness-enhancers/dsh-bundle"

npm whoami
npm install --no-audit --no-fund
npm run build
npm test
npm pack --dry-run
npm publish --access public "$@"
