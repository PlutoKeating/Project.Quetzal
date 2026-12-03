#!/usr/bin/env bash
# Final local gates for the integrated checkout. No cloud credentials or deployment.
set -euo pipefail
cd "$(dirname "$0")/../.."
case "${1:-}" in
  fixtures)
    python3 -B scripts/tests/release_producer_test.py -v
    python3 -B scripts/tests/public_release_archives_test.py -v
    (cd website && npm ci && npm run build:pages)
    cmp scripts/install.sh website/pages-build/client/install
    export GLEANIT_INSTALLER="$PWD/website/pages-build/client/install"
    (cd services/gleanit-api && npm ci && npm run build:worker)
    bash scripts/tests/install_network.test.sh
    ;;
  public)
    shift
    [ "$#" -eq 1 ] || { echo 'public needs one output directory' >&2; exit 2; }
    exec python3 -B scripts/tests/public_release_archives.py "$1"
    ;;
  archives)
    shift
    exec python3 scripts/tests/release_writer_archives.py "$@"
    ;;
  *) echo 'usage: official_release_final.sh fixtures | public OUTPUT | archives A_PLAN A_DIST B_PLAN B_DIST' >&2; exit 2 ;;
esac
